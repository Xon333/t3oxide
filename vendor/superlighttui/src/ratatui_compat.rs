use std::cell::RefCell;

use ratatui_core::buffer::{Buffer as RatBuffer, Cell as RatCell, CellDiffOption};
use ratatui_core::layout::Rect as RatRect;
use ratatui_core::style::{Color as RatColor, Modifier as RatModifier, Style as RatStyle};
use ratatui_core::widgets::Widget;

use crate::buffer::Buffer;
use crate::cell::Cell;
use crate::context::ContainerBuilder;
use crate::rect::Rect;
use crate::style::{Color, Modifiers, Style};

#[doc = " The `ratatui-core` crate this bridge is built against."]
pub use ratatui_core;

#[doc = " Upper bound on the scratch buffer rendered at the region's full logical"]
#[doc = " size. Larger regions are rendered at their visible size."]
pub const MAX_SCRATCH_CELLS: usize = crate::buffer::MAX_BUFFER_CELLS;

const RETAIN_SCRATCH_CELLS: usize = 65_536;

thread_local! {
    static SCRATCH: RefCell<Option<RatBuffer>> = const { RefCell::new(None) };
}

#[cfg_attr(docsrs, doc(cfg(feature = "ratatui")))]
impl ContainerBuilder<'_> {
    #[doc = " Finalize the builder as a region rendered by ratatui code."]
    pub fn ratatui(self, f: impl FnOnce(RatRect, &mut RatBuffer) + 'static) {
        self.draw(move |buf, rect| render_region(buf, rect, f));
    }

    #[doc = " Finalize the builder as a region rendered by one ratatui [`Widget`]."]
    pub fn ratatui_widget<W: Widget + 'static>(self, widget: W) {
        self.ratatui(move |area, buf| widget.render(area, buf));
    }
}

fn render_region(buf: &mut Buffer, rect: Rect, f: impl FnOnce(RatRect, &mut RatBuffer)) {
    if rect.width == 0 || rect.height == 0 {
        return;
    }
    let (left, top, logical_w, logical_h) = logical_geometry(buf, rect);
    let area = RatRect::new(0, 0, logical_w, logical_h);

    SCRATCH.with(|slot| {
        let mut fallback = None;
        let mut guard = slot.try_borrow_mut().ok();
        let scratch = match guard.as_deref_mut() {
            Some(slot) => slot.get_or_insert_with(|| RatBuffer::empty(RatRect::ZERO)),
            None => fallback.insert(RatBuffer::empty(RatRect::ZERO)),
        };
        scratch.resize(area);
        scratch.reset();

        prefill(scratch, buf, rect, left, top);
        f(area, scratch);
        copy_back(scratch, buf, rect, left, top);

        if scratch.content.len() > RETAIN_SCRATCH_CELLS
            && let Some(slot) = guard.as_deref_mut()
        {
            *slot = None;
        }
    });
}

fn logical_geometry(buf: &Buffer, rect: Rect) -> (u16, u16, u16, u16) {
    let (left, top) = buf.draw_source_offset();
    let original_w = buf
        .kitty_horizontal_clip_stack
        .last()
        .map_or(0, |clip| clip.original_width);
    let original_h = buf
        .current_kitty_clip()
        .map_or(0, |clip| clip.original_height);
    let full_w = original_w.max(left.saturating_add(rect.width));
    let full_h = original_h.max(top.saturating_add(rect.height));

    let fits = |v: u32| u16::try_from(v).ok();
    let cells = u64::from(full_w) * u64::from(full_h);
    if cells <= MAX_SCRATCH_CELLS as u64
        && let (Some(l), Some(t), Some(w), Some(h)) =
            (fits(left), fits(top), fits(full_w), fits(full_h))
    {
        return (l, t, w, h);
    }
    let visible_w = u16::try_from(rect.width).unwrap_or(u16::MAX);
    let visible_h = u16::try_from(rect.height).unwrap_or(u16::MAX);
    (0, 0, visible_w, visible_h)
}

fn copy_extent(scratch: &RatBuffer, rect: Rect, left: u16, top: u16) -> (u16, u16) {
    let w = scratch
        .area
        .width
        .saturating_sub(left)
        .min(u16::try_from(rect.width).unwrap_or(u16::MAX));
    let h = scratch
        .area
        .height
        .saturating_sub(top)
        .min(u16::try_from(rect.height).unwrap_or(u16::MAX));
    (w, h)
}

fn prefill(scratch: &mut RatBuffer, buf: &Buffer, rect: Rect, left: u16, top: u16) {
    let (w, h) = copy_extent(scratch, rect, left, top);
    for dy in 0..h {
        for dx in 0..w {
            let Some(cell) = buf.try_get(rect.x + u32::from(dx), rect.y + u32::from(dy)) else {
                continue;
            };
            if let Some(target) = scratch.cell_mut((left + dx, top + dy)) {
                *target = cell_to_ratatui(cell);
            }
        }
    }
}

fn copy_back(scratch: &RatBuffer, buf: &mut Buffer, rect: Rect, left: u16, top: u16) {
    let (w, h) = copy_extent(scratch, rect, left, top);
    for dy in 0..h {
        let y = rect.y + u32::from(dy);
        let mut dx: u16 = 0;
        if let Some((hidden, style)) = hidden_by_clipped_wide(scratch, left, top + dy) {
            let hidden = hidden.min(w);
            buf.set_string(rect.x, y, &" ".repeat(usize::from(hidden)), style);
            dx = hidden;
        }
        while dx < w {
            let x = rect.x + u32::from(dx);
            let Some(src) = scratch.cell((left + dx, top + dy)) else {
                break;
            };
            let always_update = match diff_option(src) {
                CellDiffOption::Skip => {
                    dx += 1;
                    continue;
                }
                CellDiffOption::ForcedWidth(forced) => {
                    dx = dx.saturating_add(forced.get());
                    continue;
                }
                CellDiffOption::AlwaysUpdate => true,
                CellDiffOption::None => false,
            };

            let symbol = src.symbol();
            let width = symbol_width(src);
            let unchanged = !always_update
                && buf
                    .try_get(x, y)
                    .is_some_and(|dest| cell_to_ratatui(dest) == *src);
            if !unchanged {
                let style = cell_style_to_slt(src);
                let remaining = w - dx;
                if width > remaining || src.modifier.contains(RatModifier::HIDDEN) {
                    let blanks = " ".repeat(usize::from(width.min(remaining)));
                    buf.set_string(x, y, &blanks, style);
                } else {
                    buf.set_string(x, y, symbol, style);
                }
            }
            dx = dx.saturating_add(width);
        }
    }
}

fn symbol_width(cell: &RatCell) -> u16 {
    u16::try_from(crate::width::unicode_width(cell.symbol()))
        .unwrap_or(u16::MAX)
        .max(1)
}

fn hidden_by_clipped_wide(scratch: &RatBuffer, left: u16, y: u16) -> Option<(u16, Style)> {
    let mut covered: u16 = 0;
    let mut style = Style::new();
    for x in 0..left {
        let cell = scratch.cell((x, y))?;
        if covered > 0 {
            covered -= 1;
            continue;
        }
        let width = match diff_option(cell) {
            CellDiffOption::ForcedWidth(forced) => forced.get(),
            _ => symbol_width(cell),
        };
        covered = width - 1;
        style = cell_style_to_slt(cell);
    }
    (covered > 0).then_some((covered, style))
}

#[expect(
    deprecated,
    reason = "Cell::skip is deprecated since ratatui-core 0.30.1 but older widgets still set it"
)]
fn diff_option(cell: &RatCell) -> CellDiffOption {
    if cell.skip {
        CellDiffOption::Skip
    } else {
        cell.diff_option
    }
}

fn cell_to_ratatui(cell: &Cell) -> RatCell {
    let mut out = RatCell::EMPTY;
    if !cell.is_continuation() {
        out.set_symbol(cell.symbol.as_str());
    }
    out.fg = cell.style.fg.map_or(RatColor::Reset, RatColor::from);
    out.bg = cell.style.bg.map_or(RatColor::Reset, RatColor::from);
    out.underline_color = cell
        .style
        .underline_color
        .map_or(RatColor::Reset, RatColor::from);
    out.modifier = RatModifier::from(cell.style.modifiers);
    out
}

fn cell_style_to_slt(cell: &RatCell) -> Style {
    let opt = |c: RatColor| (c != RatColor::Reset).then(|| Color::from(c));
    let mut style = Style::new();
    style.fg = opt(cell.fg);
    style.bg = opt(cell.bg);
    style.underline_color = opt(cell.underline_color);
    style.modifiers = Modifiers::from(cell.modifier);
    style
}

impl From<RatColor> for Color {
    fn from(color: RatColor) -> Self {
        match color {
            RatColor::Reset => Color::Reset,
            RatColor::Black => Color::Black,
            RatColor::Red => Color::Red,
            RatColor::Green => Color::Green,
            RatColor::Yellow => Color::Yellow,
            RatColor::Blue => Color::Blue,
            RatColor::Magenta => Color::Magenta,
            RatColor::Cyan => Color::Cyan,
            RatColor::Gray => Color::White,
            RatColor::DarkGray => Color::DarkGray,
            RatColor::LightRed => Color::LightRed,
            RatColor::LightGreen => Color::LightGreen,
            RatColor::LightYellow => Color::LightYellow,
            RatColor::LightBlue => Color::LightBlue,
            RatColor::LightMagenta => Color::LightMagenta,
            RatColor::LightCyan => Color::LightCyan,
            RatColor::White => Color::LightWhite,
            RatColor::Rgb(r, g, b) => Color::Rgb(r, g, b),
            RatColor::Indexed(i) => Color::Indexed(i),
        }
    }
}

impl From<Color> for RatColor {
    fn from(color: Color) -> Self {
        match color {
            Color::Reset => RatColor::Reset,
            Color::Black => RatColor::Black,
            Color::Red => RatColor::Red,
            Color::Green => RatColor::Green,
            Color::Yellow => RatColor::Yellow,
            Color::Blue => RatColor::Blue,
            Color::Magenta => RatColor::Magenta,
            Color::Cyan => RatColor::Cyan,
            Color::White => RatColor::Gray,
            Color::DarkGray => RatColor::DarkGray,
            Color::LightRed => RatColor::LightRed,
            Color::LightGreen => RatColor::LightGreen,
            Color::LightYellow => RatColor::LightYellow,
            Color::LightBlue => RatColor::LightBlue,
            Color::LightMagenta => RatColor::LightMagenta,
            Color::LightCyan => RatColor::LightCyan,
            Color::LightWhite => RatColor::White,
            Color::Rgb(r, g, b) => RatColor::Rgb(r, g, b),
            Color::Indexed(i) => RatColor::Indexed(i),
        }
    }
}

const MODIFIER_PAIRS: [(RatModifier, Modifiers); 6] = [
    (RatModifier::BOLD, Modifiers::BOLD),
    (RatModifier::DIM, Modifiers::DIM),
    (RatModifier::ITALIC, Modifiers::ITALIC),
    (RatModifier::UNDERLINED, Modifiers::UNDERLINE),
    (RatModifier::REVERSED, Modifiers::REVERSED),
    (RatModifier::CROSSED_OUT, Modifiers::STRIKETHROUGH),
];

impl From<RatModifier> for Modifiers {
    fn from(modifier: RatModifier) -> Self {
        let mut out = Modifiers::NONE;
        for (rat, slt) in MODIFIER_PAIRS {
            if modifier.contains(rat) {
                out.insert(slt);
            }
        }
        if modifier.intersects(RatModifier::SLOW_BLINK | RatModifier::RAPID_BLINK) {
            out.insert(Modifiers::BLINK);
        }
        out
    }
}

impl From<Modifiers> for RatModifier {
    fn from(modifiers: Modifiers) -> Self {
        let mut out = RatModifier::empty();
        for (rat, slt) in MODIFIER_PAIRS {
            if modifiers.contains(slt) {
                out.insert(rat);
            }
        }
        if modifiers.contains(Modifiers::BLINK) {
            out.insert(RatModifier::SLOW_BLINK);
        }
        out
    }
}

impl From<RatStyle> for Style {
    fn from(style: RatStyle) -> Self {
        let mut out = Style::new();
        out.fg = style.fg.map(Color::from);
        out.bg = style.bg.map(Color::from);
        out.underline_color = style.underline_color.map(Color::from);
        out.modifiers = Modifiers::from(style.add_modifier);
        out
    }
}

impl From<Style> for RatStyle {
    fn from(style: Style) -> Self {
        let mut out = RatStyle::new();
        out.fg = style.fg.map(RatColor::from);
        out.bg = style.bg.map(RatColor::from);
        out.underline_color = style.underline_color.map(RatColor::from);
        out.add_modifier = RatModifier::from(style.modifiers);
        out
    }
}
