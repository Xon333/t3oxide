use crate::buffer::Buffer;
use crate::context::Context;
use crate::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, ModifierKey, MouseButton, MouseEvent,
    MouseKind,
};
use crate::rect::Rect;
use crate::style::Style;
use crate::{FrameState, RunConfig, run_frame_kernel};

#[doc = " Builder for constructing a sequence of input [`Event`]s."]
#[must_use = "EventBuilder does nothing until .build() is called"]
pub struct EventBuilder {
    events: Vec<Event>,
}

impl EventBuilder {
    #[doc = " Create an empty event builder."]
    pub fn new() -> Self {
        Self { events: Vec::new() }
    }

    #[doc = " Append a character key-press event."]
    pub fn key(mut self, c: char) -> Self {
        self.events.push(Event::Key(KeyEvent {
            code: KeyCode::Char(c),
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Press,
        }));
        self
    }

    #[doc = " Append a special key-press event (arrows, Enter, Esc, etc.)."]
    pub fn key_code(mut self, code: KeyCode) -> Self {
        self.events.push(Event::Key(KeyEvent {
            code,
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Press,
        }));
        self
    }

    #[doc = " Append a key-press event with modifier keys (Ctrl, Shift, Alt)."]
    pub fn key_with(mut self, code: KeyCode, modifiers: KeyModifiers) -> Self {
        self.events.push(Event::Key(KeyEvent {
            code,
            modifiers,
            kind: KeyEventKind::Press,
        }));
        self
    }

    #[doc = " Append a modifier-only key-press event (a bare Ctrl/Shift/Alt/Super"]
    #[doc = " press with no accompanying character)."]
    pub fn key_modifier(mut self, m: ModifierKey) -> Self {
        self.events.push(Event::Key(KeyEvent {
            code: KeyCode::Modifier(m),
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Press,
        }));
        self
    }

    #[doc = " Append a left mouse click at terminal position `(x, y)`."]
    pub fn click(mut self, x: u32, y: u32) -> Self {
        self.events.push(Event::Mouse(MouseEvent {
            kind: MouseKind::Down(MouseButton::Left),
            x,
            y,
            modifiers: KeyModifiers::NONE,
            pixel_x: None,
            pixel_y: None,
        }));
        self
    }

    #[doc = " Append a left-button press at `(x, y)` carrying the given modifiers."]
    pub fn click_with(mut self, x: u32, y: u32, modifiers: KeyModifiers) -> Self {
        self.events.push(Event::Mouse(MouseEvent {
            kind: MouseKind::Down(MouseButton::Left),
            x,
            y,
            modifiers,
            pixel_x: None,
            pixel_y: None,
        }));
        self
    }

    #[doc = " Append a left mouse button release at terminal position `(x, y)`."]
    pub fn mouse_up(mut self, x: u32, y: u32) -> Self {
        self.events.push(Event::mouse_up(x, y));
        self
    }

    #[doc = " Append pointer motion with no button held at `(x, y)` (hover)."]
    pub fn mouse_move(mut self, x: u32, y: u32) -> Self {
        self.events.push(Event::mouse_move(x, y));
        self
    }

    #[doc = " Append a hover at `(x, y)`: pointer motion with no button held."]
    pub fn hover(self, x: u32, y: u32) -> Self {
        self.mouse_move(x, y)
    }

    #[doc = " Append a mouse drag (movement with the left button held) at `(x, y)`."]
    pub fn drag(mut self, x: u32, y: u32) -> Self {
        self.events.push(Event::mouse_drag(x, y));
        self
    }

    #[doc = " Append a key-release event for character `c`."]
    pub fn key_release(mut self, c: char) -> Self {
        self.events.push(Event::key_release(c));
        self
    }

    #[doc = " Append a terminal focus-gained event."]
    pub fn focus_gained(mut self) -> Self {
        self.events.push(Event::FocusGained);
        self
    }

    #[doc = " Append a terminal focus-lost event."]
    pub fn focus_lost(mut self) -> Self {
        self.events.push(Event::FocusLost);
        self
    }

    #[doc = " Append a scroll-up event at `(x, y)`."]
    pub fn scroll_up(mut self, x: u32, y: u32) -> Self {
        self.events.push(Event::Mouse(MouseEvent {
            kind: MouseKind::ScrollUp,
            x,
            y,
            modifiers: KeyModifiers::NONE,
            pixel_x: None,
            pixel_y: None,
        }));
        self
    }

    #[doc = " Append a scroll-down event at `(x, y)`."]
    pub fn scroll_down(mut self, x: u32, y: u32) -> Self {
        self.events.push(Event::Mouse(MouseEvent {
            kind: MouseKind::ScrollDown,
            x,
            y,
            modifiers: KeyModifiers::NONE,
            pixel_x: None,
            pixel_y: None,
        }));
        self
    }

    #[doc = " Append a bracketed-paste event."]
    pub fn paste(mut self, text: impl Into<String>) -> Self {
        self.events.push(Event::Paste(text.into()));
        self
    }

    #[doc = " Append a terminal resize event."]
    pub fn resize(mut self, width: u32, height: u32) -> Self {
        self.events.push(Event::Resize(width, height));
        self
    }

    #[doc = " Consume the builder and return the event sequence."]
    pub fn build(self) -> Vec<Event> {
        self.events
    }
}

impl Default for EventBuilder {
    fn default() -> Self {
        Self::new()
    }
}

#[doc = " Headless rendering backend for tests."]
pub struct TestBackend {
    buffer: Buffer,
    width: u32,
    height: u32,
    frame_state: FrameState,
    frames: Option<Vec<FrameRecord>>,
    config: RunConfig,
}

#[doc = " Snapshot of a single rendered frame, captured by"]
#[doc = " [`TestBackend::record_frames`]."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameRecord {
    #[doc = " Styled snapshot of the buffer at this frame, in the stable"]
    #[doc = " [`Buffer::snapshot_format`] vocabulary."]
    pub snapshot: String,
    #[doc = " Plain-text view of each buffer row, trailing spaces trimmed."]
    #[doc = " Mirrors [`TestBackend::line`] for every row."]
    pub lines: Vec<String>,
}

impl FrameRecord {
    #[doc = " Return the frame as a multi-line string (rows joined with `\\n`,"]
    #[doc = " trailing empty rows preserved). Mirrors [`TestBackend::to_string_trimmed`]"]
    #[doc = " on the originating buffer."]
    pub fn to_string_trimmed(&self) -> String {
        let mut lines = self.lines.clone();
        while lines.last().is_some_and(|l| l.is_empty()) {
            lines.pop();
        }
        lines.join("\n")
    }

    #[doc = " Return the trimmed text of row `y` from this frame, or empty if `y`"]
    #[doc = " is past the buffer height."]
    pub fn line(&self, y: u32) -> &str {
        self.lines
            .get(y as usize)
            .map(|s| s.as_str())
            .unwrap_or_default()
    }

    #[doc = " Assert any row in this frame contains `expected`. Panics with a"]
    #[doc = " row-by-row dump on failure."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics when the assertion fails; that panic is the test failure report."]
    pub fn assert_contains(&self, expected: &str) {
        for line in &self.lines {
            if line.contains(expected) {
                return;
            }
        }
        let mut detail = String::new();
        for (y, line) in self.lines.iter().enumerate() {
            detail.push_str(&format!("  {y}: {line}\n"));
        }
        panic!("FrameRecord does not contain {expected:?}.\nFrame:\n{detail}");
    }
}

impl TestBackend {
    #[doc = " Create a test backend with the given terminal dimensions."]
    pub fn new(width: u32, height: u32) -> Self {
        let area = Rect::new(0, 0, width, height);
        Self {
            buffer: Buffer::empty(area),
            width,
            height,
            frame_state: FrameState::default(),
            frames: None,
            config: RunConfig::default(),
        }
    }

    #[doc = " Render every frame with `config` instead of `RunConfig::default()`."]
    #[must_use]
    pub fn with_run_config(mut self, config: RunConfig) -> Self {
        self.config = config;
        self
    }

    #[doc = " Enable frame recording."]
    #[must_use]
    pub fn record_frames(mut self) -> Self {
        if self.frames.is_none() {
            self.frames = Some(Vec::new());
        }
        self
    }

    #[doc = " Return all captured frame snapshots in chronological order."]
    pub fn frames(&self) -> &[FrameRecord] {
        self.frames.as_deref().unwrap_or(&[])
    }

    fn capture_frame(&mut self) {
        if let Some(frames) = self.frames.as_mut() {
            let snapshot = self.buffer.snapshot_format();
            let mut lines = Vec::with_capacity(self.height as usize);
            for y in 0..self.height {
                let mut s = String::new();
                for x in 0..self.width {
                    s.push_str(&self.buffer.get(x, y).symbol);
                }
                lines.push(s.trim_end().to_string());
            }
            frames.push(FrameRecord { snapshot, lines });
        }
    }

    fn render_frame(
        &mut self,
        events: Vec<Event>,
        setup_state: impl FnOnce(&mut FrameState),
        f: impl FnOnce(&mut Context),
    ) {
        setup_state(&mut self.frame_state);

        self.buffer.reset();
        let mut once = Some(f);
        let mut render = |ui: &mut Context| {
            if let Some(f) = once.take() {
                f(ui);
            } else {
                panic!("render closure called twice");
            }
        };
        let result = run_frame_kernel(
            &mut self.buffer,
            &mut self.frame_state,
            &self.config,
            (self.width, self.height),
            events,
            false,
            &mut render,
        );
        if !result.should_quit {
            self.frame_state.diagnostics.tick = self.frame_state.diagnostics.tick.wrapping_add(1);
        }
        self.capture_frame();
    }

    #[doc = " Run a UI closure for one frame and render to the internal buffer."]
    pub fn render(&mut self, f: impl FnOnce(&mut Context)) {
        self.render_frame(Vec::new(), |_| {}, f);
    }

    #[doc = " Whether a navigation boundary left input for a subsequent render call."]
    #[doc = " Mirrors [`AppState::has_pending_input`](crate::AppState::has_pending_input)."]
    pub fn has_pending_input(&self) -> bool {
        !self.frame_state.pending_input.is_empty()
    }

    #[doc = " Advance a deterministic frame clock without sleeping."]
    pub fn advance_time(&mut self, duration: std::time::Duration) -> std::io::Result<()> {
        let diagnostics = &mut self.frame_state.diagnostics;
        let current = diagnostics
            .clock_override
            .or(diagnostics.frame_started)
            .unwrap_or_else(crate::clock::Instant::now);
        let next = current.checked_add(duration).ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "test clock duration is out of range",
            )
        })?;
        diagnostics.clock_override = Some(next);
        Ok(())
    }

    #[doc = " Render with injected events and an explicit focus state."]
    pub fn render_with_events(
        &mut self,
        events: Vec<Event>,
        focus_index: usize,
        prev_focus_count: usize,
        f: impl FnOnce(&mut Context),
    ) {
        self.render_frame(
            events,
            |state| {
                state.focus.focus_index = focus_index;
                state.focus.prev_focus_count = prev_focus_count;
            },
            f,
        );
    }

    #[doc = " Render one frame with `events`, keeping the focus, hover and hook"]
    #[doc = " state carried from the previous frame."]
    pub fn run_with_events(&mut self, events: Vec<Event>, f: impl FnOnce(&mut crate::Context)) {
        self.render_frame(events, |_| {}, f);
    }

    #[doc = " Render one frame with `events`, keeping focus, hover and hook state"]
    #[doc = " from the previous frame, and return `self` for chaining."]
    pub fn step(&mut self, events: Vec<Event>, f: &mut impl FnMut(&mut Context)) -> &mut Self {
        self.render_frame(events, |_| {}, &mut *f);
        self
    }

    #[doc = " [`step`](Self::step) with a single key press (no modifiers)."]
    pub fn press(&mut self, code: KeyCode, f: &mut impl FnMut(&mut Context)) -> &mut Self {
        self.step(vec![Event::key(code)], f)
    }

    #[doc = " Type `s` one character per frame through [`step`](Self::step),"]
    #[doc = " keeping focus between characters."]
    pub fn type_text(&mut self, s: &str, f: &mut impl FnMut(&mut Context)) -> &mut Self {
        for ch in s.chars() {
            self.step(vec![Event::key(KeyCode::Char(ch))], f);
        }
        self
    }

    #[cfg(test)]
    pub(crate) fn scheduler_slot_count(&self) -> usize {
        self.frame_state.scheduler.slot_count()
    }

    #[cfg(all(test, feature = "async"))]
    pub(crate) fn set_async_runtime(&mut self, handle: tokio::runtime::Handle) {
        self.frame_state.async_tasks.set_runtime(handle);
    }

    #[doc = " Get the rendered text content of row y (trimmed trailing spaces)"]
    pub fn line(&self, y: u32) -> String {
        let mut s = String::new();
        for x in 0..self.width {
            s.push_str(&self.buffer.get(x, y).symbol);
        }
        s.trim_end().to_string()
    }

    #[doc = " Assert that row y equals `expected` (trailing spaces trimmed)."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics when the assertion fails; that panic is the test failure report."]
    pub fn assert_line(&self, y: u32, expected: &str) {
        let line = self.line(y);
        assert_eq!(
            line, expected,
            "Line {y}: expected {expected:?}, got {line:?}"
        );
    }

    #[doc = " Assert that row y contains `expected` as a substring"]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics when the assertion fails; that panic is the test failure report."]
    pub fn assert_line_contains(&self, y: u32, expected: &str) {
        let line = self.line(y);
        assert!(
            line.contains(expected),
            "Line {y}: expected to contain {expected:?}, got {line:?}"
        );
    }

    #[doc = " Assert that any line in the buffer contains `expected`"]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics when the assertion fails; that panic is the test failure report."]
    pub fn assert_contains(&self, expected: &str) {
        for y in 0..self.height {
            if self.line(y).contains(expected) {
                return;
            }
        }
        let mut all_lines = String::new();
        for y in 0..self.height {
            all_lines.push_str(&format!("{}: {}\n", y, self.line(y)));
        }
        panic!("Buffer does not contain {expected:?}.\nBuffer:\n{all_lines}");
    }

    #[doc = " Access the underlying render buffer."]
    pub fn buffer(&self) -> &Buffer {
        &self.buffer
    }

    #[doc = " Terminal width used for this backend."]
    pub fn width(&self) -> u32 {
        self.width
    }

    #[doc = " Terminal height used for this backend."]
    pub fn height(&self) -> u32 {
        self.height
    }

    #[doc = " Return the full rendered buffer as a multi-line string."]
    pub fn to_string_trimmed(&self) -> String {
        let mut lines = Vec::with_capacity(self.height as usize);
        for y in 0..self.height {
            lines.push(self.line(y));
        }
        while lines.last().is_some_and(|l| l.is_empty()) {
            lines.pop();
        }
        lines.join("\n")
    }

    #[doc = " Assert that no row in the buffer contains `expected` as a substring."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics when the assertion fails; that panic is the test failure report."]
    pub fn assert_not_contains(&self, expected: &str) {
        let mut offending: Vec<(u32, String)> = Vec::new();
        for y in 0..self.height {
            let line = self.line(y);
            if line.contains(expected) {
                offending.push((y, line));
            }
        }
        if !offending.is_empty() {
            let detail = offending
                .iter()
                .map(|(y, l)| format!("  row {y}: {l:?}"))
                .collect::<Vec<_>>()
                .join("\n");
            panic!("Buffer unexpectedly contains {expected:?}:\n{detail}");
        }
    }

    #[doc = " Assert that row `y` does NOT contain `expected` as a substring."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics when the assertion fails; that panic is the test failure report."]
    pub fn assert_line_not_contains(&self, y: u32, expected: &str) {
        let line = self.line(y);
        assert!(
            !line.contains(expected),
            "Line {y}: expected NOT to contain {expected:?}, but got {line:?}"
        );
    }

    #[doc = " Assert that row `y` is entirely blank (contains no non-space content)."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics when the assertion fails; that panic is the test failure report."]
    pub fn assert_empty_line(&self, y: u32) {
        let line = self.line(y);
        assert!(line.is_empty(), "Line {y}: expected empty, got {line:?}");
    }

    #[doc = " Assert that the cell at `(x, y)` carries exactly the `expected` style."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics when the assertion fails; that panic is the test failure report."]
    pub fn assert_style_at(&self, x: u32, y: u32, expected: Style) {
        let actual = self.buffer.get(x, y).style;
        assert_eq!(
            actual, expected,
            "Style mismatch at ({x}, {y}): expected {expected:?}, got {actual:?}"
        );
    }

    #[doc = " Find the first buffer position where `needle` begins in the rendered"]
    #[doc = " text grid, scanning rows top-to-bottom and columns left-to-right."]
    pub fn find_text(&self, needle: &str) -> Option<(u32, u32)> {
        if needle.is_empty() {
            return None;
        }
        for y in 0..self.height {
            let mut row = String::new();
            let mut col_at_byte: Vec<u32> = Vec::with_capacity(self.width as usize);
            for x in 0..self.width {
                let cell = self.buffer.get(x, y);
                let sym: &str = if cell.symbol.is_empty() {
                    " "
                } else {
                    cell.symbol.as_str()
                };
                for _ in 0..sym.len() {
                    col_at_byte.push(x);
                }
                row.push_str(sym);
            }
            if let Some(byte_idx) = row.find(needle) {
                let x = col_at_byte.get(byte_idx).copied().unwrap_or(0);
                return Some((x, y));
            }
        }
        None
    }

    #[doc = " Assert that the rectangular region anchored at `(x, y)` with width `w`"]
    #[doc = " and height `h` renders exactly `expected` (rows joined with `\\n`)."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics when the assertion fails; that panic is the test failure report."]
    pub fn assert_region(&self, x: u32, y: u32, w: u32, h: u32, expected: &str) {
        let actual = self.region(x, y, w, h);
        if actual != expected {
            panic!(
                "Region ({x}, {y}, {w}x{h}) mismatch.\n--- expected ---\n{expected}\n--- actual ---\n{actual}\n----------------"
            );
        }
    }

    #[doc = " Render the rectangular region anchored at `(x, y)` with width `w` and"]
    #[doc = " height `h` as a multi-line string (rows joined with `\\n`)."]
    pub fn region(&self, x: u32, y: u32, w: u32, h: u32) -> String {
        let mut rows = Vec::with_capacity(h as usize);
        for row in y..y.saturating_add(h) {
            let mut s = String::new();
            for col in x..x.saturating_add(w) {
                if row < self.height && col < self.width {
                    let cell = self.buffer.get(col, row);
                    if cell.symbol.is_empty() {
                        s.push(' ');
                    } else {
                        s.push_str(cell.symbol.as_str());
                    }
                } else {
                    s.push(' ');
                }
            }
            rows.push(s);
        }
        rows.join("\n")
    }

    #[doc = " Assert that `needle` is rendered somewhere in the buffer AND every cell"]
    #[doc = " of the matched run satisfies `predicate` (applied to each cell's"]
    #[doc = " [`Style`])."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics when the assertion fails; that panic is the test failure report."]
    pub fn assert_styled_contains(&self, needle: &str, predicate: impl Fn(&Style) -> bool) {
        let Some((x, y)) = self.find_text(needle) else {
            let mut all_lines = String::new();
            for row in 0..self.height {
                all_lines.push_str(&format!("{}: {}\n", row, self.line(row)));
            }
            panic!("Buffer does not contain {needle:?}.\nBuffer:\n{all_lines}");
        };
        let span = needle.chars().count() as u32;
        for offset in 0..span {
            let cx = x + offset;
            let style = self.buffer.get(cx, y).style;
            assert!(
                predicate(&style),
                "Style predicate failed for {needle:?} at cell ({cx}, {y}): style is {style:?}"
            );
        }
    }

    #[doc = " Produce a stable, plain-text snapshot of the whole buffer."]
    pub fn snapshot(&self) -> String {
        self.region(0, 0, self.width, self.height)
    }

    #[doc = " Assert the buffer [`snapshot`](TestBackend::snapshot) equals `expected`,"]
    #[doc = " panicking with a unified-diff-style report on mismatch."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics when the assertion fails; that panic is the test failure report."]
    pub fn assert_snapshot_eq(&self, expected: &str) {
        let actual = self.snapshot();
        let actual_rows: Vec<&str> = actual.lines().collect();
        let expected_rows: Vec<&str> = expected.lines().collect();
        let row_count = actual_rows.len().max(expected_rows.len());
        let mut mismatched = false;
        for i in 0..row_count {
            let a = actual_rows.get(i).copied().unwrap_or("");
            let e = expected_rows.get(i).copied().unwrap_or("");
            if a.trim_end() != e.trim_end() {
                mismatched = true;
                break;
            }
        }
        if mismatched {
            let mut diff = String::new();
            for i in 0..row_count {
                let a = actual_rows.get(i).copied().unwrap_or("");
                let e = expected_rows.get(i).copied().unwrap_or("");
                if a.trim_end() == e.trim_end() {
                    diff.push_str(&format!("  {}\n", a.trim_end()));
                } else {
                    diff.push_str(&format!("- {}\n", e.trim_end()));
                    diff.push_str(&format!("+ {}\n", a.trim_end()));
                }
            }
            panic!("Snapshot mismatch (- expected, + actual):\n{diff}");
        }
    }

    #[doc = " Begin building a multi-step interaction sequence."]
    pub fn sequence(&mut self) -> TestSequence<'_> {
        TestSequence {
            backend: self,
            steps: Vec::new(),
        }
    }

    #[doc = " Simulate typing `s` one character at a time, rendering with `render`"]
    #[doc = " between each character."]
    pub fn type_string(&mut self, s: &str, mut render: impl FnMut(&mut Context)) {
        for ch in s.chars() {
            let events = vec![Event::Key(KeyEvent {
                code: KeyCode::Char(ch),
                modifiers: KeyModifiers::NONE,
                kind: KeyEventKind::Press,
            })];
            self.render_frame(events, |_| {}, &mut render);
        }
    }
}

struct TestStep<'a> {
    events: Vec<Event>,
    render: Box<dyn FnOnce(&mut Context) + 'a>,
}

#[doc = " Builder returned by [`TestBackend::sequence`]."]
pub struct TestSequence<'a> {
    backend: &'a mut TestBackend,
    steps: Vec<TestStep<'a>>,
}

impl<'a> TestSequence<'a> {
    #[doc = " Append a step that renders without injecting any events."]
    #[must_use]
    pub fn tick(mut self, f: impl FnOnce(&mut Context) + 'a) -> Self {
        self.steps.push(TestStep {
            events: Vec::new(),
            render: Box::new(f),
        });
        self
    }

    #[doc = " Append a step that fires a single key-press event with no modifiers."]
    #[must_use]
    pub fn key(mut self, code: KeyCode, f: impl FnOnce(&mut Context) + 'a) -> Self {
        let events = vec![Event::Key(KeyEvent {
            code,
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Press,
        })];
        self.steps.push(TestStep {
            events,
            render: Box::new(f),
        });
        self
    }

    #[doc = " Append a step that types `s` as a sequence of `KeyCode::Char` events"]
    #[doc = " **before** invoking `render`."]
    #[must_use]
    pub fn type_string(mut self, s: &str, f: impl FnOnce(&mut Context) + 'a) -> Self {
        let events = s
            .chars()
            .map(|c| {
                Event::Key(KeyEvent {
                    code: KeyCode::Char(c),
                    modifiers: KeyModifiers::NONE,
                    kind: KeyEventKind::Press,
                })
            })
            .collect();
        self.steps.push(TestStep {
            events,
            render: Box::new(f),
        });
        self
    }

    #[doc = " Append a step with an arbitrary event batch."]
    #[must_use]
    pub fn events(mut self, events: Vec<Event>, f: impl FnOnce(&mut Context) + 'a) -> Self {
        self.steps.push(TestStep {
            events,
            render: Box::new(f),
        });
        self
    }

    #[doc = " Execute every queued step in order. Returns control to the caller"]
    #[doc = " (the [`TestBackend`] is borrowed mutably for the lifetime of the"]
    #[doc = " sequence builder). Use [`TestBackend::buffer`] / `.frames()` /"]
    #[doc = " `.assert_*` after `run()` returns."]
    pub fn run(self) {
        let backend = self.backend;
        for step in self.steps {
            let TestStep { events, render } = step;
            let mut once = Some(render);
            let f = move |ui: &mut Context| {
                if let Some(f) = once.take() {
                    f(ui);
                }
            };
            backend.render_frame(events, |_| {}, f);
        }
    }
}

impl std::fmt::Display for TestBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.to_string_trimmed())
    }
}

#[doc = " Raw bytes emitted for a single rendered frame by [`PtyBackend`]."]
#[cfg(feature = "pty-test")]
#[cfg_attr(docsrs, doc(cfg(feature = "pty-test")))]
#[derive(Clone, Debug)]
pub struct PtyFrame {
    #[doc = " Raw bytes emitted for this frame (SGR runs, OSC 8, Sixel, Kitty)."]
    pub raw: Vec<u8>,
}

#[doc = " Drives the *real* [`crate::run`] flush pipeline into an in-process byte"]
#[doc = " sink, so escape-code / color-depth / image-protocol output is asserted"]
#[doc = " end-to-end — the byte/protocol tier that [`TestBackend`]'s buffer-only"]
#[doc = " model deliberately cannot reach (see `tests/visual_snapshots.rs`)."]
#[cfg(feature = "pty-test")]
#[cfg_attr(docsrs, doc(cfg(feature = "pty-test")))]
pub struct PtyBackend {
    width: u32,
    height: u32,
    color_depth: crate::style::ColorDepth,
    state: crate::AppState,
    config: RunConfig,
    frames: Vec<PtyFrame>,
}

#[cfg(feature = "pty-test")]
impl PtyBackend {
    #[doc = " Create a PTY capture backend with the given terminal dimensions."]
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            color_depth: crate::style::ColorDepth::TrueColor,
            state: crate::AppState::new(),
            config: RunConfig::default(),
            frames: Vec::new(),
        }
    }

    #[doc = " Render every frame with `config` instead of `RunConfig::default()`,"]
    #[doc = " e.g. to enable [`RunConfig::pointer_shapes`]. Session-level settings"]
    #[doc = " (mouse mode, kitty keyboard) do not apply: the capture terminal never"]
    #[doc = " writes session enter/exit sequences. Since 0.26.0."]
    #[must_use]
    pub fn with_run_config(mut self, config: RunConfig) -> Self {
        self.config = config;
        self
    }

    #[doc = " Set the [`ColorDepth`](crate::ColorDepth) the flush pipeline encodes"]
    #[doc = " SGR colors with (e.g. truecolor vs 256-color). Returns `self` for"]
    #[doc = " chaining."]
    #[must_use]
    pub fn with_color_depth(mut self, depth: crate::style::ColorDepth) -> Self {
        self.color_depth = depth;
        self
    }

    #[doc = " Render one frame through the real `Terminal` flush pipeline, capturing"]
    #[doc = " the emitted bytes. Returns the just-captured [`PtyFrame`]."]
    pub fn render(&mut self, f: impl FnOnce(&mut Context)) -> &PtyFrame {
        self.render_with_events(Vec::new(), f)
    }

    #[doc = " Render one frame with injected input `events`, capturing the emitted"]
    #[doc = " bytes. Returns the just-captured [`PtyFrame`]."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics only if an internal invariant is broken: the frame was pushed just before it is returned."]
    pub fn render_with_events(
        &mut self,
        events: Vec<Event>,
        f: impl FnOnce(&mut Context),
    ) -> &PtyFrame {
        let mut term =
            crate::terminal::Terminal::with_sink(self.width, self.height, self.color_depth);
        let mut once = Some(f);
        let mut render = move |ui: &mut Context| {
            if let Some(f) = once.take() {
                f(ui);
            }
        };
        let _ = crate::frame_owned(
            &mut term,
            &mut self.state,
            &self.config,
            events,
            &mut render,
        );
        let raw = term.take_sink_bytes();
        self.frames.push(PtyFrame { raw });
        self.frames.last().expect("frame just pushed")
    }

    #[doc = " Iterate the raw byte stream of every captured frame, oldest first."]
    pub fn frames_raw(&self) -> impl Iterator<Item = &[u8]> {
        self.frames.iter().map(|f| f.raw.as_slice())
    }

    #[doc = " Raw bytes of the most recently rendered frame."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics if no frame has been rendered yet."]
    pub fn last_raw(&self) -> &[u8] {
        &self.frames.last().expect("no frame rendered").raw
    }

    #[doc = " Assert the last frame's byte stream contains `needle`."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics when the assertion fails; that panic is the test failure report."]
    pub fn assert_emits(&self, needle: &str) {
        let raw = self.last_raw();
        if find_subslice(raw, needle.as_bytes()).is_none() {
            panic!(
                "PtyBackend frame does not emit {:?}.\nEmitted ({} bytes):\n  escaped: {}\n  hex: {}",
                needle,
                raw.len(),
                escape_bytes(raw),
                hex_bytes(raw),
            );
        }
    }

    #[doc = " Assert the last frame's byte stream does **not** contain `needle`."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics when the assertion fails; that panic is the test failure report."]
    pub fn assert_not_emits(&self, needle: &str) {
        let raw = self.last_raw();
        if find_subslice(raw, needle.as_bytes()).is_some() {
            panic!(
                "PtyBackend frame unexpectedly emits {:?}.\nEmitted ({} bytes):\n  escaped: {}\n  hex: {}",
                needle,
                raw.len(),
                escape_bytes(raw),
                hex_bytes(raw),
            );
        }
    }
}

#[cfg(feature = "pty-test")]
fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

#[cfg(feature = "pty-test")]
fn escape_bytes(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len());
    for &b in bytes {
        match b {
            0x1b => s.push_str("\\x1b"),
            0x20..=0x7e => s.push(b as char),
            b'\n' => s.push_str("\\n"),
            b'\r' => s.push_str("\\r"),
            b'\t' => s.push_str("\\t"),
            _ => s.push_str(&format!("\\x{b:02x}")),
        }
    }
    s
}

#[cfg(feature = "pty-test")]
fn hex_bytes(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{KeyEventKind, MouseKind};

    #[test]
    fn event_builder_mouse_up_produces_up_event() {
        let events = EventBuilder::new().mouse_up(5, 3).build();
        assert_eq!(events.len(), 1);
        match &events[0] {
            Event::Mouse(m) => {
                assert!(matches!(m.kind, MouseKind::Up(MouseButton::Left)));
                assert_eq!(m.x, 5);
                assert_eq!(m.y, 3);
            }
            _ => panic!("expected mouse event"),
        }
    }

    #[test]
    fn event_builder_drag_produces_drag_event() {
        let events = EventBuilder::new().drag(10, 5).build();
        assert_eq!(events.len(), 1);
        match &events[0] {
            Event::Mouse(m) => {
                assert!(matches!(m.kind, MouseKind::Drag(MouseButton::Left)));
                assert_eq!(m.x, 10);
                assert_eq!(m.y, 5);
            }
            _ => panic!("expected mouse event"),
        }
    }

    #[test]
    fn event_builder_key_release_produces_release_event() {
        let events = EventBuilder::new().key_release('a').build();
        assert_eq!(events.len(), 1);
        match &events[0] {
            Event::Key(k) => {
                assert_eq!(k.code, KeyCode::Char('a'));
                assert!(matches!(k.kind, KeyEventKind::Release));
            }
            _ => panic!("expected key event"),
        }
    }

    #[test]
    fn event_builder_focus_events_chaining() {
        let events = EventBuilder::new().focus_lost().focus_gained().build();
        assert_eq!(events, vec![Event::FocusLost, Event::FocusGained]);
    }

    #[test]
    fn event_builder_key_modifier_produces_modifier_event() {
        let events = EventBuilder::new()
            .key_modifier(ModifierKey::LeftSuper)
            .build();
        assert_eq!(events.len(), 1);
        match &events[0] {
            Event::Key(k) => {
                assert_eq!(k.code, KeyCode::Modifier(ModifierKey::LeftSuper));
                assert_eq!(k.modifiers, KeyModifiers::NONE);
                assert!(matches!(k.kind, KeyEventKind::Press));
            }
            _ => panic!("expected key event"),
        }
    }

    #[test]
    fn modifier_key_event_reaches_frame_closure() {
        let mut tb = TestBackend::new(20, 2);
        let events = EventBuilder::new()
            .key_modifier(ModifierKey::LeftCtrl)
            .build();
        tb.sequence()
            .events(events, |ui| {
                if ui.key_code(KeyCode::Modifier(ModifierKey::LeftCtrl)) {
                    ui.text("ctrl-down");
                } else {
                    ui.text("idle");
                }
            })
            .run();
        tb.assert_contains("ctrl-down");
    }

    #[test]
    fn record_frames_disabled_returns_empty_slice() {
        let mut tb = TestBackend::new(10, 2);
        tb.render(|ui| {
            ui.text("hi");
        });
        assert!(tb.frames().is_empty());
    }

    #[test]
    fn record_frames_captures_each_render() {
        let mut tb = TestBackend::new(20, 2).record_frames();
        for n in 0..3 {
            tb.render(|ui| {
                ui.text(format!("frame {n}"));
            });
        }
        assert_eq!(tb.frames().len(), 3);
        tb.frames()[0].assert_contains("frame 0");
        tb.frames()[1].assert_contains("frame 1");
        tb.frames()[2].assert_contains("frame 2");
    }

    #[test]
    fn record_frames_stores_styled_snapshot() {
        let mut tb = TestBackend::new(10, 1).record_frames();
        tb.render(|ui| {
            ui.text("hi").bold();
        });
        let frame = &tb.frames()[0];
        assert!(
            frame.snapshot.contains("bold"),
            "snapshot missing bold marker: {:?}",
            frame.snapshot
        );
    }

    #[test]
    fn record_frames_idempotent_when_called_twice() {
        let tb = TestBackend::new(10, 1).record_frames();
        let mut tb = tb.record_frames();
        tb.render(|ui| {
            ui.text("a");
        });
        assert_eq!(tb.frames().len(), 1);
    }

    #[test]
    fn frame_record_to_string_trimmed_drops_trailing_blank_rows() {
        let mut tb = TestBackend::new(10, 4).record_frames();
        tb.render(|ui| {
            ui.text("hello");
        });
        let frame = &tb.frames()[0];
        assert_eq!(frame.lines.len(), 4);
        let s = frame.to_string_trimmed();
        assert!(!s.ends_with('\n'));
        assert!(s.starts_with("hello"));
    }

    #[test]
    fn sequence_runs_multiple_steps_in_order() {
        let mut tb = TestBackend::new(20, 2).record_frames();
        tb.sequence()
            .tick(|ui| {
                ui.text("step-1");
            })
            .tick(|ui| {
                ui.text("step-2");
            })
            .tick(|ui| {
                ui.text("step-3");
            })
            .run();
        assert_eq!(tb.frames().len(), 3);
        tb.frames()[0].assert_contains("step-1");
        tb.frames()[1].assert_contains("step-2");
        tb.frames()[2].assert_contains("step-3");
    }

    #[test]
    fn sequence_key_step_injects_event() {
        let mut tb = TestBackend::new(20, 2);
        tb.sequence()
            .key(KeyCode::Esc, |ui| {
                ui.text("after-esc");
            })
            .run();
        tb.assert_contains("after-esc");
    }

    #[test]
    fn sequence_type_string_collapses_into_single_step() {
        let mut tb = TestBackend::new(20, 2).record_frames();
        tb.sequence()
            .type_string("abc", |ui| {
                ui.text("done");
            })
            .run();
        assert_eq!(tb.frames().len(), 1);
        tb.frames()[0].assert_contains("done");
    }

    #[test]
    fn sequence_events_step_takes_arbitrary_batch() {
        let mut tb = TestBackend::new(20, 2);
        let events = EventBuilder::new()
            .key('a')
            .key_code(KeyCode::Enter)
            .build();
        tb.sequence()
            .events(events, |ui| {
                ui.text("ran");
            })
            .run();
        tb.assert_contains("ran");
    }

    #[test]
    fn type_string_renders_one_frame_per_char() {
        let mut tb = TestBackend::new(20, 2).record_frames();
        tb.type_string("abc", |ui| {
            ui.text("char");
        });
        assert_eq!(tb.frames().len(), 3);
    }

    #[test]
    fn type_string_handles_empty_input() {
        let mut tb = TestBackend::new(20, 2).record_frames();
        tb.type_string("", |ui| {
            ui.text("never-called");
        });
        assert_eq!(tb.frames().len(), 0);
    }

    #[test]
    fn assert_not_contains_passes_when_absent() {
        let mut tb = TestBackend::new(20, 2);
        tb.render(|ui| {
            ui.text("hello world");
        });
        tb.assert_not_contains("error");
    }

    #[test]
    #[should_panic(expected = "Buffer unexpectedly contains")]
    fn assert_not_contains_panics_when_present() {
        let mut tb = TestBackend::new(20, 2);
        tb.render(|ui| {
            ui.text("error: fail");
        });
        tb.assert_not_contains("error");
    }

    #[test]
    fn assert_line_not_contains_passes_when_other_row_has_substring() {
        let mut tb = TestBackend::new(20, 3);
        tb.render(|ui| {
            let _ = ui.col(|ui| {
                ui.text("first");
                ui.text("second");
            });
        });
        tb.assert_line_not_contains(0, "second");
    }

    #[test]
    #[should_panic(expected = "Line 0: expected NOT to contain")]
    fn assert_line_not_contains_panics_when_present() {
        let mut tb = TestBackend::new(20, 1);
        tb.render(|ui| {
            ui.text("hello");
        });
        tb.assert_line_not_contains(0, "ello");
    }

    #[test]
    fn assert_empty_line_passes_for_blank_row() {
        let mut tb = TestBackend::new(20, 2);
        tb.render(|ui| {
            ui.text("only-row-0");
        });
        tb.assert_empty_line(1);
    }

    #[test]
    #[should_panic(expected = "Line 0: expected empty")]
    fn assert_empty_line_panics_when_non_blank() {
        let mut tb = TestBackend::new(20, 2);
        tb.render(|ui| {
            ui.text("not-empty");
        });
        tb.assert_empty_line(0);
    }

    #[test]
    fn assert_style_at_passes_for_matching_style() {
        use crate::style::{Color, Modifiers};
        let mut tb = TestBackend::new(10, 1);
        tb.render(|ui| {
            ui.text("x").fg(Color::Red);
        });
        let expected = Style {
            fg: Some(Color::Red),
            bg: None,
            modifiers: Modifiers::NONE,
            ..Style::new()
        };
        tb.assert_style_at(0, 0, expected);
    }

    #[test]
    #[should_panic(expected = "Style mismatch")]
    fn assert_style_at_panics_on_mismatch() {
        use crate::style::Color;
        let mut tb = TestBackend::new(10, 1);
        tb.render(|ui| {
            ui.text("x").fg(Color::Red);
        });
        let expected = Style::new().fg(Color::Blue);
        tb.assert_style_at(0, 0, expected);
    }

    #[test]
    fn find_text_returns_first_match_position() {
        let mut tb = TestBackend::new(20, 2);
        tb.render(|ui| {
            ui.text("  hello");
        });
        assert_eq!(tb.find_text("hello"), Some((2, 0)));
    }

    #[test]
    fn find_text_scans_rows_top_to_bottom() {
        let mut tb = TestBackend::new(20, 3);
        tb.render(|ui| {
            let _ = ui.col(|ui| {
                ui.text("alpha");
                ui.text("beta");
            });
        });
        assert_eq!(tb.find_text("beta"), Some((0, 1)));
    }

    #[test]
    fn find_text_returns_none_when_absent() {
        let mut tb = TestBackend::new(10, 1);
        tb.render(|ui| {
            ui.text("present");
        });
        assert_eq!(tb.find_text("missing"), None);
    }

    #[test]
    fn find_text_empty_needle_is_none() {
        let mut tb = TestBackend::new(10, 1);
        tb.render(|ui| {
            ui.text("x");
        });
        assert_eq!(tb.find_text(""), None);
    }

    #[test]
    fn region_returns_padded_rectangle() {
        let mut tb = TestBackend::new(10, 3);
        tb.render(|ui| {
            let _ = ui.col(|ui| {
                ui.text("ab");
                ui.text("cd");
            });
        });
        assert_eq!(tb.region(0, 0, 3, 2), "ab \ncd ");
    }

    #[test]
    fn region_out_of_bounds_blank_fills() {
        let mut tb = TestBackend::new(2, 1);
        tb.render(|ui| {
            ui.text("z");
        });
        assert_eq!(tb.region(0, 0, 4, 2), "z   \n    ");
    }

    #[test]
    fn assert_region_passes_for_match() {
        let mut tb = TestBackend::new(10, 3);
        tb.render(|ui| {
            let _ = ui.col(|ui| {
                ui.text("ab");
                ui.text("cd");
            });
        });
        tb.assert_region(0, 0, 2, 2, "ab\ncd");
    }

    #[test]
    #[should_panic(expected = "Region (0, 0, 2x2) mismatch")]
    fn assert_region_panics_on_mismatch() {
        let mut tb = TestBackend::new(10, 3);
        tb.render(|ui| {
            let _ = ui.col(|ui| {
                ui.text("ab");
                ui.text("cd");
            });
        });
        tb.assert_region(0, 0, 2, 2, "ab\nXY");
    }

    #[test]
    fn assert_styled_contains_passes_for_styled_run() {
        use crate::style::{Color, Modifiers};
        let mut tb = TestBackend::new(20, 1);
        tb.render(|ui| {
            ui.text("hi").fg(Color::Red).bold();
        });
        tb.assert_styled_contains("hi", |s| {
            s.fg == Some(Color::Red) && s.modifiers.contains(Modifiers::BOLD)
        });
    }

    #[test]
    #[should_panic(expected = "Style predicate failed")]
    fn assert_styled_contains_panics_on_style_mismatch() {
        use crate::style::Color;
        let mut tb = TestBackend::new(20, 1);
        tb.render(|ui| {
            ui.text("hi").fg(Color::Red);
        });
        tb.assert_styled_contains("hi", |s| s.fg == Some(Color::Blue));
    }

    #[test]
    #[should_panic(expected = "Buffer does not contain")]
    fn assert_styled_contains_panics_when_absent() {
        let mut tb = TestBackend::new(20, 1);
        tb.render(|ui| {
            ui.text("hi");
        });
        tb.assert_styled_contains("bye", |_| true);
    }

    #[test]
    fn snapshot_is_full_width_and_height() {
        let mut tb = TestBackend::new(3, 2);
        tb.render(|ui| {
            ui.text("ab");
        });
        assert_eq!(tb.snapshot(), "ab \n   ");
    }

    #[test]
    fn assert_snapshot_eq_passes_ignoring_trailing_ws() {
        let mut tb = TestBackend::new(5, 2);
        tb.render(|ui| {
            ui.text("hi");
        });
        tb.assert_snapshot_eq("hi\n");
    }

    #[test]
    #[should_panic(expected = "Snapshot mismatch")]
    fn assert_snapshot_eq_panics_with_diff() {
        let mut tb = TestBackend::new(5, 1);
        tb.render(|ui| {
            ui.text("hi");
        });
        tb.assert_snapshot_eq("bye");
    }

    #[test]
    fn assert_snapshot_eq_diff_marks_offending_row() {
        let mut tb = TestBackend::new(5, 2);
        tb.render(|ui| {
            let _ = ui.col(|ui| {
                ui.text("ok");
                ui.text("bad");
            });
        });
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            tb.assert_snapshot_eq("ok\nXXX");
        }));
        let err = result.expect_err("expected snapshot assertion to panic");
        let msg = err
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| err.downcast_ref::<&str>().copied())
            .unwrap_or("");
        assert!(
            msg.contains("- XXX"),
            "diff should mark expected row: {msg}"
        );
        assert!(msg.contains("+ bad"), "diff should mark actual row: {msg}");
        assert!(msg.contains("  ok"), "diff should echo matching row: {msg}");
    }
}
