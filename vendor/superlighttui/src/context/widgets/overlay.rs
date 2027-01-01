use super::*;

mod menu;
mod popover;
mod tooltip_wrap;

pub use popover::Placement;
pub(crate) use popover::place_popover;

pub(in crate::context) use tooltip_wrap::wrap_tooltip_text;

#[doc = " Options for [`Context::modal_with`]."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct ModalOpts {
    #[doc = " When `true`, Tab/Shift+Tab navigation cannot leave the modal's focus"]
    #[doc = " range, even if [`Context::set_focus_index`] or a mouse click moved"]
    #[doc = " focus outside."]
    pub tab_trap: bool,
    #[doc = " Where the modal content sits. `None` (default) centers the content in"]
    #[doc = " the terminal area; `Some(anchor)` pins it to one of the nine compass"]
    #[doc = " positions."]
    pub anchor: Option<Anchor>,
    #[doc = " Cell inset `(dx, dy)` from the anchored edge. Positive values move"]
    #[doc = " toward the center. Only used when [`anchor`](Self::anchor) is set."]
    pub offset: (i32, i32),
}

impl Default for ModalOpts {
    fn default() -> Self {
        Self {
            tab_trap: true,
            anchor: None,
            offset: (0, 0),
        }
    }
}

impl ModalOpts {
    #[doc = " Default options: focus trapped, content centered."]
    pub fn new() -> Self {
        Self::default()
    }

    #[doc = " Enable or disable focus trapping (default `true`)."]
    #[must_use]
    pub fn tab_trap(mut self, on: bool) -> Self {
        self.tab_trap = on;
        self
    }

    #[doc = " Pin the modal to `anchor` instead of centering it."]
    #[must_use]
    pub fn anchor(mut self, anchor: Anchor) -> Self {
        self.anchor = Some(anchor);
        self
    }

    #[doc = " Inset the anchored modal by `(dx, dy)` cells toward the center."]
    #[must_use]
    pub fn offset(mut self, dx: i32, dy: i32) -> Self {
        self.offset = (dx, dy);
        self
    }
}

#[doc = " Former name of [`ModalOpts`]."]
#[deprecated(
    since = "0.26.0",
    note = "renamed to `ModalOpts`; build it with `ModalOpts::new()`"
)]
pub type ModalOptions = ModalOpts;

#[doc = " Compass-rose anchor for [`Context::overlay_at`] / [`Context::modal_at`]."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    #[doc = " Top-left corner."]
    TopLeft,
    #[doc = " Top edge, horizontally centered."]
    TopCenter,
    #[doc = " Top-right corner."]
    TopRight,
    #[doc = " Left edge, vertically centered."]
    CenterLeft,
    #[doc = " Screen center."]
    Center,
    #[doc = " Right edge, vertically centered."]
    CenterRight,
    #[doc = " Bottom-left corner."]
    BottomLeft,
    #[doc = " Bottom edge, horizontally centered."]
    BottomCenter,
    #[doc = " Bottom-right corner."]
    BottomRight,
}

fn anchor_to_align_justify(anchor: Anchor) -> (Align, Justify) {
    match anchor {
        Anchor::TopLeft => (Align::Start, Justify::Start),
        Anchor::TopCenter => (Align::Center, Justify::Start),
        Anchor::TopRight => (Align::End, Justify::Start),
        Anchor::CenterLeft => (Align::Start, Justify::Center),
        Anchor::Center => (Align::Center, Justify::Center),
        Anchor::CenterRight => (Align::End, Justify::Center),
        Anchor::BottomLeft => (Align::Start, Justify::End),
        Anchor::BottomCenter => (Align::Center, Justify::End),
        Anchor::BottomRight => (Align::End, Justify::End),
    }
}

fn anchor_offset_to_margin(anchor: Anchor, dx: i32, dy: i32) -> Margin {
    let mut margin = Margin::default();

    let h_anchor = match anchor {
        Anchor::TopLeft | Anchor::CenterLeft | Anchor::BottomLeft => HSide::Left,
        Anchor::TopRight | Anchor::CenterRight | Anchor::BottomRight => HSide::Right,
        Anchor::TopCenter | Anchor::Center | Anchor::BottomCenter => HSide::Center,
    };
    match h_anchor {
        HSide::Left => {
            if dx > 0 {
                margin.left = dx as u32;
            }
        }
        HSide::Right => {
            if dx > 0 {
                margin.right = dx as u32;
            }
        }
        HSide::Center => {
            if dx > 0 {
                margin.left = dx as u32;
            } else if dx < 0 {
                margin.right = dx.unsigned_abs();
            }
        }
    }

    let v_anchor = match anchor {
        Anchor::TopLeft | Anchor::TopCenter | Anchor::TopRight => VSide::Top,
        Anchor::BottomLeft | Anchor::BottomCenter | Anchor::BottomRight => VSide::Bottom,
        Anchor::CenterLeft | Anchor::Center | Anchor::CenterRight => VSide::Center,
    };
    match v_anchor {
        VSide::Top => {
            if dy > 0 {
                margin.top = dy as u32;
            }
        }
        VSide::Bottom => {
            if dy > 0 {
                margin.bottom = dy as u32;
            }
        }
        VSide::Center => {
            if dy > 0 {
                margin.top = dy as u32;
            } else if dy < 0 {
                margin.bottom = dy.unsigned_abs();
            }
        }
    }

    margin
}

enum HSide {
    Left,
    Right,
    Center,
}

enum VSide {
    Top,
    Bottom,
    Center,
}

impl Context {
    #[doc = " Render content in a modal overlay with dimmed background."]
    pub fn modal(&mut self, f: impl FnOnce(&mut Context)) -> Response {
        self.modal_with(ModalOpts::default(), f)
    }

    #[doc = " Render content in a modal overlay with configurable options."]
    pub fn modal_with(&mut self, opts: ModalOpts, f: impl FnOnce(&mut Context)) -> Response {
        match opts.anchor {
            None => self.modal_layer(opts.tab_trap, true, f),
            Some(anchor) => {
                let (dx, dy) = opts.offset;
                self.modal_layer(opts.tab_trap, true, |ui| {
                    let (align, justify) = anchor_to_align_justify(anchor);
                    let margin = anchor_offset_to_margin(anchor, dx, dy);
                    let _ = ui
                        .container()
                        .grow(1)
                        .align(align)
                        .justify(justify)
                        .margin(margin)
                        .hit_passthrough()
                        .col(f);
                })
            }
        }
    }

    pub(crate) fn modal_layer(
        &mut self,
        tab_trap: bool,
        dim: bool,
        f: impl FnOnce(&mut Context),
    ) -> Response {
        let interaction_id = self.next_interaction_id();
        self.mark_hit_flags(interaction_id, HIT_PASSTHROUGH);
        let modal_id = self.rollback.modal_count;
        self.rollback.modal_count += 1;
        self.commands.push(Command::BeginOverlay { modal: dim });
        self.rollback.overlay_depth += 1;
        if !self.prev_modal_active && !self.rollback.modal_active {
            self.rollback.modal_restore_index = Some(self.focus_index);
        }
        self.rollback.modal_active = true;
        let previous_owner = self.rollback.current_modal_id.replace(modal_id);
        self.rollback.modal_id = Some(modal_id);
        let modal_focus_start = self.rollback.focus_count;
        self.rollback.modal_focus_start = modal_focus_start;
        let previous_start = self.prev_modal_focus_start;
        let previous_count = self.prev_focus_count;
        let previous_focus_index = self.prev_focus_index;
        let requested_focus = self.focus_index;
        if self.prev_modal_active && self.prev_modal_focus_count > 0 {
            let local = *self.rollback.modal_request_local.get_or_insert_with(|| {
                self.focus_index.saturating_sub(previous_start) % self.prev_modal_focus_count
            });
            self.focus_index = modal_focus_start.saturating_add(local);
            self.prev_modal_focus_start = modal_focus_start;
            if let Some(previous) = self.prev_focus_index
                && previous >= previous_start
                && previous - previous_start < self.prev_modal_focus_count
            {
                self.prev_focus_index =
                    Some(modal_focus_start.saturating_add(previous - previous_start));
            }
        } else {
            self.focus_index = modal_focus_start;
            self.prev_focus_count = 0;
        }

        let rendered_request = self.focus_index;
        f(self);
        let requested_in_body = self.focus_index != rendered_request;
        let modal_focus_count = self.rollback.focus_count.saturating_sub(modal_focus_start);
        if self.rollback.modal_id == Some(modal_id) {
            self.rollback.modal_focus_count = modal_focus_count;
        }

        if tab_trap && modal_focus_count > 0 && self.rollback.modal_id == Some(modal_id) {
            let lo = modal_focus_start;
            let hi = lo.saturating_add(modal_focus_count);
            if self.focus_index < lo || self.focus_index >= hi {
                self.focus_index = lo;
            }
            let disabled = |index: usize| {
                self.focus_identity
                    .slots
                    .get(index)
                    .is_some_and(|slot| slot.disabled)
            };
            if disabled(self.focus_index)
                && let Some(enabled) = (self.focus_index..hi)
                    .chain(lo..self.focus_index)
                    .find(|&index| !disabled(index))
            {
                self.focus_index = enabled;
            }
        }

        if self.rollback.modal_id == Some(modal_id) {
            let resolved = if modal_focus_count > 0 {
                modal_focus_start
                    + self.focus_index.saturating_sub(modal_focus_start) % modal_focus_count
            } else {
                self.focus_index
            };
            if !tab_trap && !requested_in_body {
                self.focus_index = requested_focus;
            }
            self.rollback.modal_focus_rebase = Some((self.focus_index, resolved));
        }

        self.prev_modal_focus_start = previous_start;
        self.prev_focus_count = previous_count;
        self.prev_focus_index = previous_focus_index;
        self.rollback.current_modal_id = previous_owner;
        self.rollback.overlay_depth = self.rollback.overlay_depth.saturating_sub(1);
        self.commands.push(Command::EndOverlay);
        self.rollback.last_text_idx = None;
        self.response_for(interaction_id)
    }

    #[doc = " Render floating content without dimming the background."]
    pub fn overlay(&mut self, f: impl FnOnce(&mut Context)) -> Response {
        let interaction_id = self.next_interaction_id();
        self.mark_hit_flags(interaction_id, HIT_PASSTHROUGH);
        self.commands.push(Command::BeginOverlay { modal: false });
        self.rollback.overlay_depth += 1;
        f(self);
        self.rollback.overlay_depth = self.rollback.overlay_depth.saturating_sub(1);
        self.commands.push(Command::EndOverlay);
        self.rollback.last_text_idx = None;
        self.response_for(interaction_id)
    }

    #[doc = " Render floating content anchored to one of the 9 compass positions."]
    pub fn overlay_at(&mut self, anchor: Anchor, f: impl FnOnce(&mut Context)) -> Response {
        self.overlay(|ui| {
            let (align, justify) = anchor_to_align_justify(anchor);
            let _ = ui
                .container()
                .grow(1)
                .align(align)
                .justify(justify)
                .hit_passthrough()
                .col(f);
        })
    }

    #[doc = " Render a modal overlay anchored to one of the 9 compass positions."]
    #[deprecated(
        since = "0.26.0",
        note = "use `modal_with(ModalOpts::new().anchor(anchor), f)`"
    )]
    pub fn modal_at(&mut self, anchor: Anchor, f: impl FnOnce(&mut Context)) -> Response {
        self.modal_with(ModalOpts::new().anchor(anchor), f)
    }

    #[doc = " Render `f` at `anchor` with cell offset `(dx, dy)` from the anchored edge."]
    pub fn overlay_at_offset(
        &mut self,
        anchor: Anchor,
        dx: i32,
        dy: i32,
        f: impl FnOnce(&mut Context),
    ) -> Response {
        self.overlay(|ui| {
            let (align, justify) = anchor_to_align_justify(anchor);
            let margin = anchor_offset_to_margin(anchor, dx, dy);
            let _ = ui
                .container()
                .grow(1)
                .align(align)
                .justify(justify)
                .margin(margin)
                .hit_passthrough()
                .col(f);
        })
    }

    #[doc = " Modal variant of [`overlay_at_offset`](Self::overlay_at_offset)."]
    #[deprecated(
        since = "0.26.0",
        note = "use `modal_with(ModalOpts::new().anchor(anchor).offset(dx, dy), f)`"
    )]
    pub fn modal_at_offset(
        &mut self,
        anchor: Anchor,
        dx: i32,
        dy: i32,
        f: impl FnOnce(&mut Context),
    ) -> Response {
        self.modal_with(ModalOpts::new().anchor(anchor).offset(dx, dy), f)
    }

    #[doc = " Render a hover tooltip for the previously rendered interactive widget."]
    pub fn tooltip(&mut self, text: impl Into<String>) {
        let tooltip_text = text.into();
        if tooltip_text.is_empty() {
            return;
        }
        let last_interaction_id = self.rollback.interaction_count.saturating_sub(1);
        let last_response = self.response_for(last_interaction_id);
        if !last_response.hovered
            || last_response.rect.width == 0
            || last_response.rect.height == 0
            || !self.tooltip_ready()
        {
            return;
        }
        let lines = wrap_tooltip_text(&tooltip_text, 38);
        self.pending_tooltips.push(PendingTooltip {
            anchor_rect: last_response.rect,
            lines,
        });
    }

    pub(crate) fn emit_pending_tooltips(&mut self) {
        let tooltips = std::mem::take(&mut self.pending_tooltips);
        if tooltips.is_empty() {
            return;
        }
        let area_w = self.area_width;
        let area_h = self.area_height;
        let surface = self.theme.surface;
        let border_color = self.theme.border;
        let text_color = self.theme.surface_text;

        self.pointer.passthrough_depth += 1;
        for tooltip in tooltips {
            let content_w = tooltip
                .lines
                .iter()
                .map(|l| crate::width::unicode_width(l.as_str()) as u32)
                .max()
                .unwrap_or(0);
            let box_w = content_w.saturating_add(4).min(area_w);
            let box_h = (tooltip.lines.len() as u32).saturating_add(4).min(area_h);

            let tooltip_x = tooltip.anchor_rect.x.min(area_w.saturating_sub(box_w));
            let below_y = tooltip.anchor_rect.bottom();
            let tooltip_y = if below_y.saturating_add(box_h) <= area_h {
                below_y
            } else {
                tooltip.anchor_rect.y.saturating_sub(box_h)
            };

            let lines = tooltip.lines;
            let pad = self.theme.spacing.xs();
            let _ = self.overlay(|ui| {
                let _ = ui.container().w(area_w).h(area_h).col(|ui| {
                    let _ = ui
                        .container()
                        .ml(tooltip_x)
                        .mt(tooltip_y)
                        .max_w(box_w)
                        .border(Border::Rounded)
                        .border_fg(border_color)
                        .bg(surface)
                        .p(pad)
                        .col(|ui| {
                            for line in &lines {
                                ui.text(line.as_str()).fg(text_color);
                            }
                        });
                });
            });
        }
        self.pointer.passthrough_depth = self.pointer.passthrough_depth.saturating_sub(1);
    }
}
