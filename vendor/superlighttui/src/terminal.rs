use std::borrow::Cow;
use std::collections::HashMap;
use std::io::{self, BufWriter, IsTerminal, Stdout, Write};
use std::time::{Duration, Instant};

use crossterm::event::{
    DisableBracketedPaste, DisableFocusChange, EnableBracketedPaste, EnableFocusChange,
};
#[cfg(windows)]
use crossterm::event::{DisableMouseCapture, EnableMouseCapture};
use crossterm::style::{Attribute, Print, ResetColor, SetAttribute};
use crossterm::terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate};
use crossterm::{cursor, execute, queue, terminal};

#[cfg(test)]
use unicode_width::UnicodeWidthStr;

use crate::buffer::{Buffer, KittyPlacement};
use crate::rect::Rect;
use crate::style::{Color, ColorDepth, Modifiers, Style, UnderlineStyle};

#[inline]
fn sat_u16(v: u32) -> u16 {
    v.min(u16::MAX as u32) as u16
}
mod bench_hooks;
mod capabilities;
mod cell_pixel;
mod effects;
mod flush;
mod kitty;
mod osc;
mod query;
mod session;
mod sprixel;

pub use bench_hooks::{
    __BenchKittyFixture, __BenchSprixelFixture, __bench_flush_buffer_diff,
    __bench_flush_buffer_diff_mut, __bench_flush_buffer_diff_mut_with_buf, __bench_flush_kitty,
    __bench_flush_sprixels, __bench_new_kitty_fixture, __bench_new_sprixel_fixture,
};
pub use capabilities::{Blitter, BlitterSupport, Capabilities, capabilities};
pub use osc::{ColorScheme, detect_color_scheme, read_clipboard};

use capabilities::*;
pub(crate) use cell_pixel::*;
pub(crate) use effects::*;
use flush::*;
pub(crate) use kitty::*;
pub(crate) use osc::*;
#[cfg(unix)]
pub(crate) use query::read_pending_input;
use query::*;
pub(crate) use session::*;
pub(crate) use sprixel::*;

fn buffer_error(error: crate::buffer::BufferError) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, error)
}

fn try_buffer_pair(area: Rect) -> io::Result<(Buffer, Buffer)> {
    Buffer::validate_area(area).map_err(buffer_error)?;
    let current = Buffer::try_empty(area).map_err(buffer_error)?;
    let previous = Buffer::try_empty(area).map_err(buffer_error)?;
    Ok((current, previous))
}

fn reset_buffer_pair(current: &mut Buffer, previous: &mut Buffer, area: Rect) -> io::Result<()> {
    if current.area == area && previous.area == area {
        for buffer in [current, previous] {
            let len = buffer.content.len();
            buffer.content.clear();
            buffer.reset();
            buffer.content.resize(len, crate::Cell::default());
        }
    } else {
        let pair = try_buffer_pair(area)?;
        *current = pair.0;
        *previous = pair.1;
    }
    Ok(())
}

#[cfg(any(test, feature = "pty-test"))]
fn buffer_pair(area: Rect) -> (Buffer, Buffer) {
    try_buffer_pair(area)
        .unwrap_or_else(|error| panic!("terminal buffer pair for {area:?} failed: {error}"))
}

pub(crate) enum Sink {
    #[doc = " Production sink: buffered stdout."]
    Stdout(BufWriter<Stdout>),
    #[doc = " Test sink: in-process byte capture, used only by the PTY harness."]
    #[cfg(any(test, feature = "pty-test"))]
    Capture(Vec<u8>),
}

impl Write for Sink {
    #[inline]
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Sink::Stdout(w) => w.write(buf),
            #[cfg(any(test, feature = "pty-test"))]
            Sink::Capture(v) => v.write(buf),
        }
    }

    #[inline]
    fn flush(&mut self) -> io::Result<()> {
        match self {
            Sink::Stdout(w) => w.flush(),
            #[cfg(any(test, feature = "pty-test"))]
            Sink::Capture(v) => v.flush(),
        }
    }
}

#[doc = " Fullscreen crossterm terminal backend: owns raw mode + the alternate"]
#[doc = " screen, double-buffers cells, and flushes only the diff each frame."]
pub struct Terminal {
    stdout: Sink,
    current: Buffer,
    previous: Buffer,
    cursor_visible: bool,
    session: TerminalSessionGuard,
    color_depth: ColorDepth,
    synchronized_output: bool,
    pub(crate) theme_bg: Option<Color>,
    kitty_mgr: KittyImageManager,
    graphics_support: GraphicsEmissionSupport,
    run_buf: String,
    effects: TerminalEffects,
    last_flush_changed: bool,
}

#[doc = " Inline crossterm terminal backend: renders into a fixed-height region"]
#[doc = " below the cursor instead of taking over the whole screen."]
pub struct InlineTerminal {
    stdout: Sink,
    current: Buffer,
    previous: Buffer,
    cursor_visible: bool,
    session: TerminalSessionGuard,
    height: u32,
    anchor_row: u16,
    start_row: u16,
    viewport_rows: u16,
    reserved: bool,
    color_depth: ColorDepth,
    synchronized_output: bool,
    pub(crate) theme_bg: Option<Color>,
    kitty_mgr: KittyImageManager,
    graphics_support: GraphicsEmissionSupport,
    run_buf: String,
    effects: TerminalEffects,
    last_flush_changed: bool,
}

fn screen_extras_changed(current: &Buffer, previous: &Buffer) -> bool {
    let kitty = |p: &crate::buffer::KittyPlacement| {
        (p.content_hash, p.x, p.y, p.cols, p.rows, p.crop_y, p.crop_h)
    };
    let sprixel = |p: &crate::buffer::SprixelPlacement| (p.content_hash, p.x, p.y, p.cols, p.rows);
    current.cursor_pos != previous.cursor_pos
        || current.raw_sequences != previous.raw_sequences
        || !current
            .kitty_placements
            .iter()
            .map(kitty)
            .eq(previous.kitty_placements.iter().map(kitty))
        || !current
            .sprixels
            .iter()
            .map(sprixel)
            .eq(previous.sprixels.iter().map(sprixel))
}

const RUN_BUF_INITIAL_CAPACITY: usize = 4096;

impl Terminal {
    #[doc = " Construct a fullscreen terminal backend; enters raw mode and the"]
    #[doc = " alternate screen and optionally enables mouse capture and the"]
    #[doc = " kitty keyboard protocol. When `report_all_keys` is set (and"]
    #[doc = " `kitty_keyboard` is too), bare modifier presses are reported."]
    pub fn new(
        mouse: impl Into<crate::MouseMode>,
        kitty_keyboard: bool,
        report_all_keys: bool,
        color_depth: ColorDepth,
    ) -> io::Result<Self> {
        let (cols, rows) = terminal::size()?;
        let area = Rect::new(0, 0, cols as u32, rows as u32);
        let (current, previous) = try_buffer_pair(area)?;

        let mut raw = io::stdout();
        let session = TerminalSessionGuard::enter(
            TerminalSessionMode::Fullscreen,
            &mut raw,
            mouse.into(),
            kitty_keyboard,
            report_all_keys,
        )?;
        let graphics_support = GraphicsEmissionSupport::detect(capabilities());
        let synchronized_output = should_emit_synchronized_update();

        let (cols, rows) = terminal::size()?;
        let actual = Rect::new(0, 0, u32::from(cols), u32::from(rows));
        let (current, previous) = if actual == area {
            (current, previous)
        } else {
            try_buffer_pair(actual)?
        };

        Ok(Self {
            stdout: Sink::Stdout(BufWriter::with_capacity(65536, raw)),
            current,
            previous,
            cursor_visible: false,
            session,
            color_depth,
            synchronized_output,
            theme_bg: None,
            kitty_mgr: KittyImageManager::new(),
            graphics_support,
            run_buf: String::with_capacity(RUN_BUF_INITIAL_CAPACITY),
            last_flush_changed: true,
            effects: TerminalEffects::detect(),
        })
    }

    #[doc = " Return the fullscreen terminal's current `(cols, rows)`."]
    pub fn size(&self) -> (u32, u32) {
        (self.current.area.width, self.current.area.height)
    }

    #[doc = " Mutable access to the back buffer used by the next render pass."]
    pub fn buffer_mut(&mut self) -> &mut Buffer {
        &mut self.current
    }

    #[doc = " Diff the back buffer against the front buffer, write the changed"]
    #[doc = " cells to stdout under a synchronized-output guard, then swap"]
    #[doc = " front and back buffers."]
    pub fn flush(&mut self) -> io::Result<()> {
        if self.current.area.width < self.previous.area.width {
            execute!(self.stdout, terminal::Clear(terminal::ClearType::All))?;
        }

        let sync_guard = self.synchronized_output;
        if sync_guard {
            queue!(self.stdout, BeginSynchronizedUpdate)?;
        }
        let graphics = graphics_passes();
        let redrawn_sprixel_rows = graphics.map_or_else(RedrawnRows::new, |passes| {
            (passes.redrawn_rows)(&self.current, &self.previous, self.graphics_support)
        });
        let width_policy = self.width_policy();
        let cells_changed = flush_buffer_diff_rows(
            &mut self.stdout,
            &self.current,
            &self.previous,
            self.color_depth,
            0,
            &mut self.run_buf,
            &redrawn_sprixel_rows,
            width_policy,
        )?;

        if let Some(passes) = graphics
            && self.graphics_support.should_emit_kitty()
        {
            (passes.kitty)(
                &mut self.kitty_mgr,
                &mut self.stdout,
                &self.current.kitty_placements,
                0,
            )?;
        }

        flush_raw_sequences(&mut self.stdout, &self.current, &self.previous, 0)?;

        if let Some(passes) = graphics {
            (passes.sprixels)(
                &mut self.stdout,
                &self.current,
                &self.previous,
                0,
                self.graphics_support,
                &redrawn_sprixel_rows,
            )?;
        }

        if sync_guard {
            queue!(self.stdout, EndSynchronizedUpdate)?;
        }
        flush_cursor(
            &mut self.stdout,
            &mut self.cursor_visible,
            self.current.cursor_pos(),
            0,
            None,
        )?;
        let staged = self.effects.emit_meta(&mut self.stdout)?;

        self.stdout.flush()?;
        if let Some(staged) = staged {
            self.effects.deliver_clipboard(&mut self.stdout, &staged);
        }

        self.last_flush_changed =
            cells_changed || screen_extras_changed(&self.current, &self.previous);
        std::mem::swap(&mut self.current, &mut self.previous);
        if let Some(bg) = self.theme_bg {
            self.current.reset_with_bg(bg);
        } else {
            self.current.reset();
        }
        Ok(())
    }

    pub(crate) fn apply_run_config(&mut self, config: &crate::RunConfig) {
        self.color_depth = crate::style::effective_color_depth(config.color_depth, || {
            ColorDepth::resolve(&capabilities())
        });
        self.effects.configure_width(config, true);
    }

    pub(crate) fn last_flush_changed(&self) -> bool {
        self.last_flush_changed
    }

    pub(crate) fn width_policy(&self) -> WidthPolicy {
        self.effects.width
    }

    #[doc = " Re-query the terminal size and resize the front and back buffers"]
    #[doc = " to match. Called from the SIGWINCH handler."]
    pub fn handle_resize(&mut self) -> io::Result<()> {
        let (cols, rows) = terminal::size()?;
        let area = Rect::new(0, 0, cols as u32, rows as u32);
        reset_buffer_pair(&mut self.current, &mut self.previous, area)?;
        invalidate_cell_pixel_size();
        if self.graphics_support.should_emit_kitty() {
            self.kitty_mgr.delete_all(&mut self.stdout)?;
        }
        execute!(
            self.stdout,
            terminal::Clear(terminal::ClearType::All),
            cursor::MoveTo(0, 0)
        )?;
        Ok(())
    }
}

#[cfg(any(test, feature = "pty-test"))]
impl Terminal {
    pub(crate) fn with_sink(width: u32, height: u32, color_depth: ColorDepth) -> Self {
        #[cfg(test)]
        enable_graphics_passes();
        let area = Rect::new(0, 0, width, height);
        let (current, previous) = buffer_pair(area);
        Self {
            stdout: Sink::Capture(Vec::new()),
            current,
            previous,
            cursor_visible: false,
            session: TerminalSessionGuard {
                mode: TerminalSessionMode::Fullscreen,
                mouse_mode: crate::MouseMode::Off,
                kitty_keyboard: false,
                report_all_keys: false,
                raw_mode_owned: false,
                registry_id: None,
                restored: std::sync::atomic::AtomicBool::new(false),
                harness: true,
            },
            color_depth,
            synchronized_output: true,
            theme_bg: None,
            kitty_mgr: KittyImageManager::new(),
            graphics_support: GraphicsEmissionSupport::capture(),
            run_buf: String::with_capacity(RUN_BUF_INITIAL_CAPACITY),
            last_flush_changed: true,
            effects: TerminalEffects::capture(),
        }
    }

    pub(crate) fn take_sink_bytes(&mut self) -> Vec<u8> {
        match &mut self.stdout {
            Sink::Capture(v) => std::mem::take(v),
            Sink::Stdout(_) => panic!("take_sink_bytes called on a non-capture Terminal"),
        }
    }
}

impl crate::Backend for Terminal {
    fn size(&self) -> (u32, u32) {
        Terminal::size(self)
    }

    fn buffer_mut(&mut self) -> &mut Buffer {
        Terminal::buffer_mut(self)
    }

    fn flush(&mut self) -> io::Result<()> {
        Terminal::flush(self)
    }

    fn owns_terminal_session(&self) -> bool {
        true
    }
}

impl InlineTerminal {
    pub(crate) fn origin_row(&self) -> u32 {
        u32::from(self.start_row)
    }

    pub(crate) fn localize_mouse(
        &self,
        mut event: crate::event::MouseEvent,
    ) -> Option<crate::event::MouseEvent> {
        let visible_rows = self
            .height
            .min(u32::from(self.viewport_rows).saturating_sub(self.origin_row()));
        event.y = event.y.checked_sub(self.origin_row())?;
        (event.x < self.current.area.width && event.y < visible_rows).then_some(event)
    }

    #[doc = " Construct an inline terminal backend that renders `height` rows"]
    #[doc = " below the current cursor without entering the alternate screen."]
    #[doc = " Optionally enables mouse capture and the kitty keyboard protocol."]
    #[doc = " When `report_all_keys` is set (and `kitty_keyboard` is too), bare"]
    #[doc = " modifier presses are reported."]
    pub fn new(
        height: u32,
        mouse: impl Into<crate::MouseMode>,
        kitty_keyboard: bool,
        report_all_keys: bool,
        color_depth: ColorDepth,
    ) -> io::Result<Self> {
        let (cols, _rows) = terminal::size()?;
        let area = Rect::new(0, 0, cols as u32, height);
        let (current, previous) = try_buffer_pair(area)?;

        let mut raw = io::stdout();
        let session = TerminalSessionGuard::enter(
            TerminalSessionMode::Inline,
            &mut raw,
            mouse.into(),
            kitty_keyboard,
            report_all_keys,
        )?;
        let graphics_support = GraphicsEmissionSupport::detect(capabilities());
        let synchronized_output = should_emit_synchronized_update();

        if graphics_support.should_emit_kitty()
            || graphics_support.should_emit_sprixel(SprixelProtocol::Sixel)
            || graphics_support.should_emit_sprixel(SprixelProtocol::Iterm2)
        {
            let _ = cell_pixel_size();
        }
        let (_, cursor_row) = match crate::event::reply::cursor_position() {
            Ok(pos) => pos,
            Err(err) => {
                session.restore(&mut raw, false);
                return Err(err);
            }
        };
        let (cols, rows) = terminal::size()?;
        let actual = Rect::new(0, 0, u32::from(cols), height);
        let (current, previous) = if actual == area {
            (current, previous)
        } else {
            try_buffer_pair(actual)?
        };
        Ok(Self {
            stdout: Sink::Stdout(BufWriter::with_capacity(65536, raw)),
            current,
            previous,
            cursor_visible: false,
            session,
            height,
            anchor_row: cursor_row,
            start_row: cursor_row,
            viewport_rows: rows,
            reserved: false,
            color_depth,
            synchronized_output,
            theme_bg: None,
            kitty_mgr: KittyImageManager::new(),
            graphics_support,
            run_buf: String::with_capacity(RUN_BUF_INITIAL_CAPACITY),
            last_flush_changed: true,
            effects: TerminalEffects::detect(),
        })
    }

    pub(crate) fn apply_run_config(&mut self, config: &crate::RunConfig) {
        self.color_depth = crate::style::effective_color_depth(config.color_depth, || {
            ColorDepth::resolve(&capabilities())
        });
        self.effects.configure_width(config, false);
    }

    pub(crate) fn last_flush_changed(&self) -> bool {
        self.last_flush_changed
    }

    pub(crate) fn width_policy(&self) -> WidthPolicy {
        self.effects.width
    }

    #[doc = " Return the inline terminal's current `(cols, rows)`."]
    pub fn size(&self) -> (u32, u32) {
        (self.current.area.width, self.current.area.height)
    }

    #[doc = " Mutable access to the back buffer used by the next render pass."]
    pub fn buffer_mut(&mut self) -> &mut Buffer {
        &mut self.current
    }

    #[doc = " Diff the back buffer against the front buffer, write changed"]
    #[doc = " cells to stdout under a synchronized-output guard at the"]
    #[doc = " inline rows reserved below the cursor, then swap buffers."]
    pub fn flush(&mut self) -> io::Result<()> {
        if self.current.area.width < self.previous.area.width {
            execute!(self.stdout, terminal::Clear(terminal::ClearType::All))?;
        }

        let sync_guard = self.synchronized_output;
        if sync_guard {
            queue!(self.stdout, BeginSynchronizedUpdate)?;
        }

        if !self.reserved {
            queue!(self.stdout, cursor::MoveToColumn(0))?;
            for _ in 0..self.height {
                queue!(self.stdout, Print("\n"))?;
            }
            self.reserved = true;

            let (_, rows) = terminal::size()?;
            self.viewport_rows = rows;
            self.start_row = self
                .anchor_row
                .min(rows.saturating_sub(sat_u16(self.height)));
        }
        let row_offset = self.start_row as u32;
        let graphics = graphics_passes();
        let redrawn_sprixel_rows = graphics.map_or_else(RedrawnRows::new, |passes| {
            (passes.redrawn_rows)(&self.current, &self.previous, self.graphics_support)
        });
        let width_policy = self.width_policy();
        let cells_changed = flush_buffer_diff_rows(
            &mut self.stdout,
            &self.current,
            &self.previous,
            self.color_depth,
            row_offset,
            &mut self.run_buf,
            &redrawn_sprixel_rows,
            width_policy,
        )?;

        if let Some(passes) = graphics
            && self.graphics_support.should_emit_kitty()
        {
            (passes.kitty)(
                &mut self.kitty_mgr,
                &mut self.stdout,
                &self.current.kitty_placements,
                row_offset,
            )?;
        }

        flush_raw_sequences(&mut self.stdout, &self.current, &self.previous, row_offset)?;

        if let Some(passes) = graphics {
            (passes.sprixels)(
                &mut self.stdout,
                &self.current,
                &self.previous,
                row_offset,
                self.graphics_support,
                &redrawn_sprixel_rows,
            )?;
        }

        if sync_guard {
            queue!(self.stdout, EndSynchronizedUpdate)?;
        }
        let fallback_row = row_offset + self.height.saturating_sub(1);
        flush_cursor(
            &mut self.stdout,
            &mut self.cursor_visible,
            self.current.cursor_pos(),
            row_offset,
            Some(fallback_row),
        )?;
        let staged = self.effects.emit_meta(&mut self.stdout)?;

        self.stdout.flush()?;
        if let Some(staged) = staged {
            self.effects.deliver_clipboard(&mut self.stdout, &staged);
        }

        self.last_flush_changed =
            cells_changed || screen_extras_changed(&self.current, &self.previous);
        std::mem::swap(&mut self.current, &mut self.previous);
        reset_current_buffer(&mut self.current, self.theme_bg);
        Ok(())
    }

    pub(crate) fn write_scrollback(&mut self, lines: &[String]) -> io::Result<()> {
        if lines.is_empty() {
            return Ok(());
        }

        if self.graphics_support.should_emit_kitty() {
            self.kitty_mgr.delete_all(&mut self.stdout)?;
        }
        queue!(
            self.stdout,
            cursor::MoveTo(0, self.start_row),
            terminal::Clear(terminal::ClearType::FromCursorDown)
        )?;
        let width = self.current.area.width.max(1);
        let mut physical_rows = 0u32;
        for line in lines {
            let safe = crate::sanitize_terminal_text(line);
            for row in scrollback_rows(&safe, width) {
                queue!(self.stdout, Print(row), Print("\r\n"))?;
                physical_rows = physical_rows.saturating_add(1);
            }
        }
        for _ in 0..self.height.saturating_sub(1) {
            queue!(self.stdout, Print("\r\n"))?;
        }
        self.stdout.flush()?;

        self.start_row = self
            .start_row
            .saturating_add(sat_u16(physical_rows))
            .min(self.viewport_rows.saturating_sub(sat_u16(self.height)));
        self.anchor_row = self.start_row;
        self.reserved = true;
        self.previous.reset();
        self.cursor_visible = false;
        Ok(())
    }

    #[doc = " Re-query both terminal dimensions and preserve the inline anchor."]
    pub fn handle_resize(&mut self) -> io::Result<()> {
        let (cols, rows) = terminal::size()?;
        self.handle_resize_to(cols, rows)
    }

    fn handle_resize_to(&mut self, cols: u16, rows: u16) -> io::Result<()> {
        let previous_start_row = self.start_row;
        let start_row = self
            .anchor_row
            .min(rows.saturating_sub(sat_u16(self.height)));
        let area = Rect::new(0, 0, cols as u32, self.height);
        reset_buffer_pair(&mut self.current, &mut self.previous, area)?;
        invalidate_cell_pixel_size();
        self.viewport_rows = rows;
        self.start_row = start_row;
        if self.graphics_support.should_emit_kitty() {
            self.kitty_mgr.delete_all(&mut self.stdout)?;
        }
        self.cursor_visible = false;
        for row in 0..rows {
            if (row >= previous_start_row && u32::from(row - previous_start_row) < self.height)
                || (row >= self.start_row && u32::from(row - self.start_row) < self.height)
            {
                queue!(
                    self.stdout,
                    cursor::MoveTo(0, row),
                    terminal::Clear(terminal::ClearType::CurrentLine)
                )?;
            }
        }
        execute!(self.stdout, cursor::MoveTo(0, self.start_row))?;
        Ok(())
    }
}

fn scrollback_rows(text: &str, width: u32) -> Vec<String> {
    use crate::width::UnicodeSegmentation;
    let width = width.max(1) as usize;
    let mut rows = Vec::new();
    let mut row = String::new();
    let mut used = 0;
    for grapheme in text.graphemes(true) {
        let cells = crate::width::unicode_width(grapheme);
        if used > 0 && used + cells > width {
            rows.push(std::mem::take(&mut row));
            used = 0;
        }
        if cells > width {
            row.push('?');
            used += 1;
        } else {
            row.push_str(grapheme);
            used += cells;
        }
    }
    rows.push(row);
    rows
}

#[cfg(test)]
impl InlineTerminal {
    fn with_sink(width: u16, viewport_rows: u16, height: u32, anchor_row: u16) -> Self {
        enable_graphics_passes();
        let area = Rect::new(0, 0, width as u32, height);
        let (current, previous) = buffer_pair(area);
        let start_row = anchor_row.min(viewport_rows.saturating_sub(sat_u16(height)));
        Self {
            stdout: Sink::Capture(Vec::new()),
            current,
            previous,
            cursor_visible: false,
            session: TerminalSessionGuard {
                mode: TerminalSessionMode::Inline,
                mouse_mode: crate::MouseMode::Off,
                kitty_keyboard: false,
                report_all_keys: false,
                raw_mode_owned: false,
                registry_id: None,
                restored: std::sync::atomic::AtomicBool::new(false),
                harness: true,
            },
            height,
            anchor_row,
            start_row,
            viewport_rows,
            reserved: false,
            color_depth: ColorDepth::TrueColor,
            synchronized_output: true,
            theme_bg: None,
            kitty_mgr: KittyImageManager::new(),
            graphics_support: GraphicsEmissionSupport {
                real_terminal: false,
                capabilities: Capabilities::default(),
                force_kitty: false,
                force_sixel: false,
                force_iterm: false,
            },
            run_buf: String::with_capacity(RUN_BUF_INITIAL_CAPACITY),
            last_flush_changed: true,
            effects: TerminalEffects::capture(),
        }
    }

    fn take_sink_bytes(&mut self) -> Vec<u8> {
        match &mut self.stdout {
            Sink::Capture(bytes) => std::mem::take(bytes),
            Sink::Stdout(_) => unreachable!("test inline terminal always captures"),
        }
    }
}

impl crate::Backend for InlineTerminal {
    fn size(&self) -> (u32, u32) {
        InlineTerminal::size(self)
    }

    fn buffer_mut(&mut self) -> &mut Buffer {
        InlineTerminal::buffer_mut(self)
    }

    fn flush(&mut self) -> io::Result<()> {
        InlineTerminal::flush(self)
    }

    fn owns_terminal_session(&self) -> bool {
        true
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        if self.graphics_support.should_emit_kitty() {
            let _ = self.kitty_mgr.delete_all(&mut self.stdout);
        }
        let _ = self.stdout.flush();
        self.session.restore(&mut self.stdout, false);
    }
}

impl Drop for InlineTerminal {
    fn drop(&mut self) {
        if self.graphics_support.should_emit_kitty() {
            let _ = self.kitty_mgr.delete_all(&mut self.stdout);
        }
        let _ = self.stdout.flush();
        self.session.restore(&mut self.stdout, self.reserved);
    }
}

mod selection;
pub(crate) use selection::{
    ScrollView, SelectionState, apply_selection_overlay_in, extract_selection_text_in,
    track_selection,
};
#[cfg(test)]
pub(crate) use selection::{apply_selection_overlay, extract_selection_text};
#[cfg(test)]
pub(crate) use selection::{find_innermost_rect, normalize_selection};

#[cfg(test)]
mod tests;
