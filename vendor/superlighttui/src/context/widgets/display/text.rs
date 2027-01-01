use super::*;
use crate::KeyMap;

#[doc = " Scoped builder for one text element."]
pub struct Text<'a> {
    ctx: &'a mut Context,
    response: Option<Response>,
}

#[expect(
    clippy::return_self_not_must_use,
    reason = "the widget call already recorded the element (or renders on drop); modifiers edit it in place, so a statement-terminated chain is the intended use"
)]
impl<'a> Text<'a> {
    #[inline]
    fn new(ctx: &'a mut Context, response: Option<Response>) -> Self {
        Self { ctx, response }
    }

    #[inline]
    fn idx(&self) -> usize {
        self.ctx.commands.len().saturating_sub(1)
    }

    #[inline]
    fn style(self, f: impl FnMut(&mut Style)) -> Self {
        let idx = self.idx();
        self.ctx.style_text_at(idx, f);
        self
    }

    #[doc = " Bold."]
    #[inline]
    pub fn bold(self) -> Self {
        self.style(|s| s.modifiers |= Modifiers::BOLD)
    }

    #[doc = " Dim. Also switches an inherited foreground to the theme's `text_dim`"]
    #[doc = " color; an explicit [`fg`](Self::fg) is kept."]
    #[inline]
    pub fn dim(self) -> Self {
        let idx = self.idx();
        self.ctx.dim_text_at(idx);
        self
    }

    #[doc = " Italic."]
    #[inline]
    pub fn italic(self) -> Self {
        self.style(|s| s.modifiers |= Modifiers::ITALIC)
    }

    #[doc = " Underline."]
    #[inline]
    pub fn underline(self) -> Self {
        self.style(|s| s.modifiers |= Modifiers::UNDERLINE)
    }

    #[doc = " Reverse video."]
    #[inline]
    pub fn reversed(self) -> Self {
        self.style(|s| s.modifiers |= Modifiers::REVERSED)
    }

    #[doc = " Strikethrough."]
    #[inline]
    pub fn strikethrough(self) -> Self {
        self.style(|s| s.modifiers |= Modifiers::STRIKETHROUGH)
    }

    #[doc = " Foreground color."]
    #[inline]
    pub fn fg(self, color: Color) -> Self {
        self.style(|s| s.fg = Some(color))
    }

    #[doc = " Background color."]
    #[inline]
    pub fn bg(self, color: Color) -> Self {
        self.style(|s| s.bg = Some(color))
    }

    #[doc = " Per-character foreground gradient from `from` to `to`."]
    #[inline]
    pub fn gradient(self, from: Color, to: Color) -> Self {
        let idx = self.idx();
        self.ctx
            .apply_char_gradient(idx, false, |t| to.blend_f64(from, t));
        self
    }

    #[doc = " Per-character multi-stop foreground gradient."]
    #[inline]
    pub fn gradient_stops_f64(self, stops: &[(f64, Color)]) -> Self {
        let idx = self.idx();
        self.ctx.gradient_stops_at(idx, false, stops);
        self
    }

    #[doc = " Per-character background gradient from `from` to `to`."]
    #[inline]
    pub fn bg_gradient(self, from: Color, to: Color) -> Self {
        let idx = self.idx();
        self.ctx
            .apply_char_gradient(idx, true, |t| to.blend_f64(from, t));
        self
    }

    #[doc = " Per-character multi-stop background gradient; stop handling matches"]
    #[doc = " [`gradient_stops_f64`](Self::gradient_stops_f64)."]
    #[inline]
    pub fn bg_gradient_stops_f64(self, stops: &[(f64, Color)]) -> Self {
        let idx = self.idx();
        self.ctx.gradient_stops_at(idx, true, stops);
        self
    }

    #[doc = " Foreground color applied while the enclosing"]
    #[doc = " [`group`](Context::group) is hovered or focused."]
    #[inline]
    pub fn group_hover_fg(self, color: Color) -> Self {
        if self.ctx.group_style_active() {
            self.fg(color)
        } else {
            self
        }
    }

    #[doc = " Background color applied while the enclosing"]
    #[doc = " [`group`](Context::group) is hovered or focused."]
    #[inline]
    pub fn group_hover_bg(self, color: Color) -> Self {
        if self.ctx.group_style_active() {
            self.bg(color)
        } else {
            self
        }
    }

    #[doc = " Wrap at word boundaries instead of overflowing."]
    #[inline]
    pub fn wrap(self) -> Self {
        let idx = self.idx();
        self.ctx.wrap_text_at(idx);
        self
    }

    #[doc = " Truncate with `…` when the text exceeds its allocated width. Use with"]
    #[doc = " [`w`](Self::w), or let the parent container constrain it."]
    #[inline]
    pub fn truncate(self) -> Self {
        let idx = self.idx();
        self.ctx.truncate_text_at(idx);
        self
    }

    #[doc = " Flex-grow factor; `1` fills the remaining main-axis space."]
    #[inline]
    pub fn grow(self, value: u16) -> Self {
        let idx = self.idx();
        self.ctx.grow_text_at(idx, value);
        self
    }

    #[doc = " Horizontal alignment within the element's width."]
    #[inline]
    pub fn align(self, align: Align) -> Self {
        let idx = self.idx();
        self.ctx.align_text_at(idx, align);
        self
    }

    #[doc = " Center horizontally; shorthand for `.align(Align::Center)`. Needs a"]
    #[doc = " width (via [`w`](Self::w) or the parent) to be visible."]
    #[inline]
    pub fn text_center(self) -> Self {
        self.align(Align::Center)
    }

    #[doc = " Right-align; shorthand for `.align(Align::End)`."]
    #[inline]
    pub fn text_right(self) -> Self {
        self.align(Align::End)
    }

    #[inline]
    fn constraints(self, f: impl FnOnce(&mut Constraints)) -> Self {
        let idx = self.idx();
        self.ctx.constraints_text_at(idx, f);
        self
    }

    #[inline]
    fn margin(self, f: impl FnOnce(&mut Margin)) -> Self {
        let idx = self.idx();
        self.ctx.margin_text_at(idx, f);
        self
    }

    #[doc = " Fixed width in columns (padded or truncated)."]
    #[inline]
    pub fn w(self, value: u32) -> Self {
        self.constraints(|c| *c = c.w(value))
    }

    #[doc = " Fixed height in rows."]
    #[inline]
    pub fn h(self, value: u32) -> Self {
        self.constraints(|c| *c = c.h(value))
    }

    #[doc = " Minimum width in columns."]
    #[inline]
    pub fn min_w(self, value: u32) -> Self {
        self.constraints(|c| c.set_min_width(Some(value)))
    }

    #[doc = " Maximum width in columns."]
    #[inline]
    pub fn max_w(self, value: u32) -> Self {
        self.constraints(|c| c.set_max_width(Some(value)))
    }

    #[doc = " Minimum height in rows."]
    #[inline]
    pub fn min_h(self, value: u32) -> Self {
        self.constraints(|c| c.set_min_height(Some(value)))
    }

    #[doc = " Maximum height in rows."]
    #[inline]
    pub fn max_h(self, value: u32) -> Self {
        self.constraints(|c| c.set_max_height(Some(value)))
    }

    #[doc = " Uniform margin on all sides."]
    #[inline]
    pub fn m(self, value: u32) -> Self {
        self.margin(|m| *m = Margin::all(value))
    }

    #[doc = " Horizontal margin (left and right)."]
    #[inline]
    pub fn mx(self, value: u32) -> Self {
        self.margin(|m| {
            m.left = value;
            m.right = value;
        })
    }

    #[doc = " Vertical margin (top and bottom)."]
    #[inline]
    pub fn my(self, value: u32) -> Self {
        self.margin(|m| {
            m.top = value;
            m.bottom = value;
        })
    }

    #[doc = " Top margin."]
    #[inline]
    pub fn mt(self, value: u32) -> Self {
        self.margin(|m| m.top = value)
    }

    #[doc = " Right margin."]
    #[inline]
    pub fn mr(self, value: u32) -> Self {
        self.margin(|m| m.right = value)
    }

    #[doc = " Bottom margin."]
    #[inline]
    pub fn mb(self, value: u32) -> Self {
        self.margin(|m| m.bottom = value)
    }

    #[doc = " Left margin."]
    #[inline]
    pub fn ml(self, value: u32) -> Self {
        self.margin(|m| m.left = value)
    }

    #[doc = " Apply `f` only if `cond` is true, keeping the chain intact."]
    #[inline]
    pub fn with_if(self, cond: bool, f: impl FnOnce(Text<'_>)) -> Self {
        if cond {
            f(Text::new(&mut *self.ctx, None));
        }
        self
    }

    #[doc = " Apply `f` unconditionally; useful for factoring out a block of"]
    #[doc = " modifiers."]
    #[inline]
    pub fn with(self, f: impl FnOnce(Text<'_>)) -> Self {
        self.with_if(true, f)
    }

    #[doc = " Finish the chain and return the element's [`Response`]."]
    #[must_use = "show() only returns the Response; drop the builder instead if you do not need it"]
    #[inline]
    pub fn show(self) -> Response {
        if let Some(response) = self.response {
            return response;
        }
        let ctx = self.ctx;
        let Some(command) = ctx.commands.pop() else {
            return Response::none();
        };
        let idx = ctx.commands.len();
        ctx.invalidate_geometry_cache_from(idx);
        let response = ctx.interaction();
        ctx.commands.push(command);
        if ctx.rollback.last_text_idx == Some(idx) {
            ctx.rollback.last_text_idx = Some(ctx.commands.len() - 1);
        }
        response
    }
}

impl Context {
    #[doc = " Render a text element and return its [`Text`] builder."]
    pub fn text(&mut self, s: impl Into<String>) -> Text<'_> {
        let content = s.into();
        let default_fg = self.inherited_text_fg();
        self.commands.push(Command::Text {
            content,
            cursor_offset: None,
            cursor_masked: false,
            style: Style::new().fg(default_fg),
            grow: 0,
            align: Align::Start,
            wrap: false,
            truncate: false,
            margin: Margin::default(),
            constraints: Constraints::default(),
        });
        self.rollback.last_text_idx = Some(self.commands.len() - 1);
        Text::new(self, None)
    }

    #[doc = " Route links with this scheme to the application for this frame."]
    #[doc = " The caller can drain activations after drawing its widgets."]
    pub fn capture_link_scheme(&mut self, scheme: &'static str) {
        self.app_link_scheme = Some(scheme);
    }

    #[doc = " Deliver every widget activation to the application, including file links."]
    #[doc = " The OSC 8 preview remains independent of the activation target."]
    pub fn capture_all_links(&mut self) {
        self.capture_all_links = true;
    }

    #[doc = " Use the same validated, terminal-safe opener as an ordinary link widget."]
    pub fn open_web_link(url: &str) -> Result<(), String> {
        open_url(url).map_err(|error| error.to_string())
    }

    #[doc = " Take the captured link activations from this frame."]
    pub fn take_activated_links(&mut self) -> Vec<String> {
        std::mem::take(&mut self.activated_links)
    }

    #[doc = " Render a clickable hyperlink and return its [`Text`] builder."]
    pub fn link(&mut self, text: impl Into<String>, url: impl Into<String>) -> Text<'_> {
        self.link_target(text, url.into(), None)
    }

    #[doc = " Render a link whose terminal hyperlink differs from its widget target."]
    pub fn link_with_preview(
        &mut self,
        text: impl Into<String>,
        target: &str,
        preview: &str,
    ) -> Text<'_> {
        self.link_target(text, preview.to_owned(), Some(target))
    }

    fn link_target(
        &mut self,
        text: impl Into<String>,
        url: String,
        activation: Option<&str>,
    ) -> Text<'_> {
        let target = activation.unwrap_or(&url);
        let focused = self.register_focusable();
        let (_interaction_id, mut response) = self.begin_widget_interaction(focused);

        let activated = response.clicked || self.consume_activation_keys(focused);
        response.clicked = activated;

        if activated {
            if self.capture_all_links
                || target
                    .split_once(':')
                    .is_some_and(|(scheme, _)| Some(scheme) == self.app_link_scheme)
            {
                self.activated_links.push(target.to_owned());
            } else if let Err(e) = open_url(target) {
                self.notify(&format!("Could not open link: {e}"), ToastLevel::Warning);
            }
        }

        let style = if focused {
            Style::new()
                .fg(self.theme.primary)
                .bg(self.theme.surface_hover)
                .underline()
                .bold()
        } else if response.hovered {
            Style::new()
                .fg(self.theme.accent)
                .bg(self.theme.surface_hover)
                .underline()
        } else {
            Style::new().fg(self.theme.primary).underline()
        };

        self.commands.push(Command::Link {
            text: text.into(),
            url,
            style,
            wrap: false,
            margin: Margin::default(),
            constraints: Constraints::default(),
        });
        self.rollback.last_text_idx = Some(self.commands.len() - 1);
        Text::new(self, Some(response))
    }

    #[doc = " Render an elapsed time display and return its [`Text`] builder."]
    pub fn timer_display(&mut self, elapsed: std::time::Duration) -> Text<'_> {
        let total_centis = elapsed.as_millis() / 10;
        let centis = total_centis % 100;
        let total_seconds = total_centis / 100;
        let seconds = total_seconds % 60;
        let minutes = (total_seconds / 60) % 60;
        let hours = total_seconds / 3600;

        let content = if hours > 0 {
            format!("{hours:02}:{minutes:02}:{seconds:02}.{centis:02}")
        } else {
            format!("{minutes:02}:{seconds:02}.{centis:02}")
        };

        self.commands.push(Command::Text {
            content,
            cursor_offset: None,
            cursor_masked: false,
            style: Style::new().fg(self.theme.text),
            grow: 0,
            align: Align::Start,
            wrap: false,
            truncate: false,
            margin: Margin::default(),
            constraints: Constraints::default(),
        });
        self.rollback.last_text_idx = Some(self.commands.len() - 1);
        Text::new(self, None)
    }

    #[doc = " Render help bar from a KeyMap. Shows visible bindings as key-description pairs."]
    pub fn help_from_keymap(&mut self, keymap: &KeyMap) -> Response {
        let pairs: Vec<(&str, &str)> = keymap
            .visible_bindings()
            .map(|binding| (binding.display.as_str(), binding.description.as_str()))
            .collect();
        self.help(&pairs).show()
    }

    #[doc = " Render a text element with an explicit [`Style`] and return its"]
    #[doc = " [`Text`] builder."]
    pub fn styled(&mut self, s: impl Into<String>, style: Style) -> Text<'_> {
        self.styled_with_cursor(s, style, None);
        Text::new(self, None)
    }

    pub(crate) fn styled_with_cursor(
        &mut self,
        s: impl Into<String>,
        style: Style,
        cursor_offset: Option<usize>,
    ) -> &mut Self {
        self.styled_with_cursor_privacy(s, style, cursor_offset, false)
    }

    pub(crate) fn styled_with_cursor_privacy(
        &mut self,
        s: impl Into<String>,
        style: Style,
        cursor_offset: Option<usize>,
        cursor_masked: bool,
    ) -> &mut Self {
        self.commands.push(Command::Text {
            content: s.into(),
            cursor_offset,
            cursor_masked,
            style,
            grow: 0,
            align: Align::Start,
            wrap: false,
            truncate: false,
            margin: Margin::default(),
            constraints: Constraints::default(),
        });
        self.rollback.last_text_idx = Some(self.commands.len() - 1);
        self
    }

    #[doc = " Render an invisible spacer that expands to fill available space."]
    pub fn spacer(&mut self) -> &mut Self {
        self.commands.push(Command::Spacer { grow: 1 });
        self.rollback.last_text_idx = None;
        self
    }

    fn inherited_text_fg(&self) -> Color {
        self.rollback
            .text_color_stack
            .iter()
            .rev()
            .find_map(|color| *color)
            .unwrap_or(self.theme.text)
    }

    fn style_text_at(&mut self, idx: usize, mut f: impl FnMut(&mut Style)) {
        match self.commands.get_mut(idx) {
            Some(Command::Text { style, .. } | Command::Link { style, .. }) => f(style),
            Some(Command::RichText { segments, .. }) => {
                for (_, style) in segments {
                    f(style);
                }
            }
            _ => {}
        }
    }

    fn dim_text_at(&mut self, idx: usize) {
        let text_dim = self.theme.text_dim;
        let inherited_fg = self.inherited_text_fg();
        match self.commands.get_mut(idx) {
            Some(Command::Text { style, .. }) => {
                style.modifiers |= Modifiers::DIM;
                if style.fg.is_none() || style.fg == Some(inherited_fg) {
                    style.fg = Some(text_dim);
                }
            }
            Some(Command::Link { style, .. }) => {
                style.modifiers |= Modifiers::DIM;
            }
            Some(Command::RichText { segments, .. }) => {
                let all_inherited = segments
                    .iter()
                    .all(|(_, style)| style.fg.is_none() || style.fg == Some(inherited_fg));
                for (_, style) in segments {
                    style.modifiers |= Modifiers::DIM;
                    if all_inherited {
                        style.fg = Some(text_dim);
                    }
                }
            }
            _ => {}
        }
    }

    fn wrap_text_at(&mut self, idx: usize) {
        if let Some(
            Command::Text { wrap, .. }
            | Command::Link { wrap, .. }
            | Command::RichText { wrap, .. },
        ) = self.commands.get_mut(idx)
        {
            *wrap = true;
        }
    }

    fn truncate_text_at(&mut self, idx: usize) {
        if let Some(Command::Text { truncate, .. }) = self.commands.get_mut(idx) {
            *truncate = true;
        }
    }

    fn grow_text_at(&mut self, idx: usize, value: u16) {
        if let Some(Command::Text { grow, .. }) = self.commands.get_mut(idx) {
            *grow = value;
        }
    }

    fn align_text_at(&mut self, idx: usize, align: Align) {
        if let Some(
            Command::Text {
                align: text_align, ..
            }
            | Command::RichText {
                align: text_align, ..
            },
        ) = self.commands.get_mut(idx)
        {
            *text_align = align;
        }
    }

    fn constraints_text_at(&mut self, idx: usize, f: impl FnOnce(&mut Constraints)) {
        if let Some(
            Command::Text { constraints, .. }
            | Command::Link { constraints, .. }
            | Command::RichText { constraints, .. },
        ) = self.commands.get_mut(idx)
        {
            f(constraints);
        }
    }

    fn margin_text_at(&mut self, idx: usize, f: impl FnOnce(&mut Margin)) {
        if let Some(
            Command::Text { margin, .. }
            | Command::Link { margin, .. }
            | Command::RichText { margin, .. },
        ) = self.commands.get_mut(idx)
        {
            f(margin);
        }
    }

    fn group_style_active(&self) -> bool {
        self.rollback
            .group_stack
            .last()
            .map(|name| self.is_group_hovered(name) || self.is_group_focused(name))
            .unwrap_or(false)
    }

    fn gradient_stops_at(&mut self, idx: usize, is_bg: bool, stops: &[(f64, Color)]) {
        if stops.is_empty() {
            return;
        }
        let sorted = Self::sorted_gradient_stops(stops);
        self.apply_char_gradient(idx, is_bg, |t| Self::sample_gradient_stops(&sorted, t));
    }

    fn sorted_gradient_stops(stops: &[(f64, Color)]) -> Vec<(f64, Color)> {
        let mut sorted: Vec<(f64, Color)> = stops
            .iter()
            .map(|(pos, color)| {
                let pos = if pos.is_finite() {
                    pos.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                (pos, *color)
            })
            .collect();
        sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
        sorted
    }

    fn sample_gradient_stops(stops: &[(f64, Color)], t: f64) -> Color {
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let first = match stops.first() {
            Some(stop) => *stop,
            None => return Color::Rgb(0, 0, 0),
        };
        let last = *stops.last().unwrap_or(&first);
        if t <= first.0 {
            return first.1;
        }
        if t >= last.0 {
            return last.1;
        }
        for window in stops.windows(2) {
            let (p0, c0) = window[0];
            let (p1, c1) = window[1];
            if t >= p0 && t <= p1 {
                let span = p1 - p0;
                if span <= f64::EPSILON {
                    return c1;
                }
                let local = (t - p0) / span;
                return c1.blend_f64(c0, local);
            }
        }
        last.1
    }

    fn apply_char_gradient(&mut self, idx: usize, is_bg: bool, color_at: impl Fn(f64) -> Color) {
        let replacement = match self.commands.get(idx) {
            Some(Command::Text {
                content,
                style,
                wrap,
                align,
                margin,
                constraints,
                ..
            }) => {
                let graphemes: Vec<&str> = content.graphemes(true).collect();
                let last_start = graphemes
                    .iter()
                    .take(graphemes.len().saturating_sub(1))
                    .map(|grapheme| crate::width::str_width(grapheme))
                    .sum::<usize>();
                let denom = last_start.max(1) as f64;
                let mut cell = 0usize;
                let segments = graphemes
                    .into_iter()
                    .map(|grapheme| {
                        let mut seg_style = *style;
                        let color = color_at(cell as f64 / denom);
                        if is_bg {
                            seg_style.bg = Some(color);
                        } else {
                            seg_style.fg = Some(color);
                        }
                        cell = cell.saturating_add(crate::width::str_width(grapheme));
                        (grapheme.to_string(), seg_style)
                    })
                    .collect();

                Some(Command::RichText {
                    segments,
                    wrap: *wrap,
                    align: *align,
                    margin: *margin,
                    constraints: *constraints,
                })
            }
            _ => None,
        };

        if let Some(command) = replacement {
            self.commands[idx] = command;
        }
    }
}

impl Context {
    fn last_text(&self) -> Option<usize> {
        self.rollback.last_text_idx
    }

    #[doc = " Apply bold to the last rendered text element."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).bold()`"
    )]
    pub fn bold(&mut self) -> &mut Self {
        if let Some(idx) = self.last_text() {
            self.style_text_at(idx, |s| s.modifiers |= Modifiers::BOLD);
        }
        self
    }

    #[doc = " Apply dim styling to the last rendered text element."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).dim()`"
    )]
    pub fn dim(&mut self) -> &mut Self {
        if let Some(idx) = self.last_text() {
            self.dim_text_at(idx);
        }
        self
    }

    #[doc = " Apply italic to the last rendered text element."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).italic()`"
    )]
    pub fn italic(&mut self) -> &mut Self {
        if let Some(idx) = self.last_text() {
            self.style_text_at(idx, |s| s.modifiers |= Modifiers::ITALIC);
        }
        self
    }

    #[doc = " Apply underline to the last rendered text element."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).underline()`"
    )]
    pub fn underline(&mut self) -> &mut Self {
        if let Some(idx) = self.last_text() {
            self.style_text_at(idx, |s| s.modifiers |= Modifiers::UNDERLINE);
        }
        self
    }

    #[doc = " Apply reverse-video to the last rendered text element."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).reversed()`"
    )]
    pub fn reversed(&mut self) -> &mut Self {
        if let Some(idx) = self.last_text() {
            self.style_text_at(idx, |s| s.modifiers |= Modifiers::REVERSED);
        }
        self
    }

    #[doc = " Apply strikethrough to the last rendered text element."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).strikethrough()`"
    )]
    pub fn strikethrough(&mut self) -> &mut Self {
        if let Some(idx) = self.last_text() {
            self.style_text_at(idx, |s| s.modifiers |= Modifiers::STRIKETHROUGH);
        }
        self
    }

    #[doc = " Set the foreground color of the last rendered text element."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).fg(color)`"
    )]
    pub fn fg(&mut self, color: Color) -> &mut Self {
        if let Some(idx) = self.last_text() {
            self.style_text_at(idx, |s| s.fg = Some(color));
        }
        self
    }

    #[doc = " Set the background color of the last rendered text element."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).bg(color)`"
    )]
    pub fn bg(&mut self, color: Color) -> &mut Self {
        if let Some(idx) = self.last_text() {
            self.style_text_at(idx, |s| s.bg = Some(color));
        }
        self
    }

    #[doc = " Apply a per-character foreground gradient to the last rendered text."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).gradient(from, to)`"
    )]
    pub fn gradient(&mut self, from: Color, to: Color) -> &mut Self {
        if let Some(idx) = self.last_text() {
            self.apply_char_gradient(idx, false, |t| to.blend_f64(from, t));
        }
        self
    }

    #[doc = " Apply a per-character multi-stop foreground gradient to the last text."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).gradient_stops_f64(stops)`"
    )]
    pub fn gradient_stops_f64(&mut self, stops: &[(f64, Color)]) -> &mut Self {
        if let Some(idx) = self.last_text() {
            self.gradient_stops_at(idx, false, stops);
        }
        self
    }

    #[doc = " Apply a per-character background gradient to the last rendered text."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).bg_gradient(from, to)`"
    )]
    pub fn bg_gradient(&mut self, from: Color, to: Color) -> &mut Self {
        if let Some(idx) = self.last_text() {
            self.apply_char_gradient(idx, true, |t| to.blend_f64(from, t));
        }
        self
    }

    #[doc = " Apply a per-character multi-stop background gradient to the last text."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).bg_gradient_stops_f64(stops)`"
    )]
    pub fn bg_gradient_stops_f64(&mut self, stops: &[(f64, Color)]) -> &mut Self {
        if let Some(idx) = self.last_text() {
            self.gradient_stops_at(idx, true, stops);
        }
        self
    }

    #[doc = " Set foreground color when the current group is hovered or focused."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).group_hover_fg(color)`"
    )]
    pub fn group_hover_fg(&mut self, color: Color) -> &mut Self {
        if self.group_style_active()
            && let Some(idx) = self.last_text()
        {
            self.style_text_at(idx, |s| s.fg = Some(color));
        }
        self
    }

    #[doc = " Set background color when the current group is hovered or focused."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).group_hover_bg(color)`"
    )]
    pub fn group_hover_bg(&mut self, color: Color) -> &mut Self {
        if self.group_style_active()
            && let Some(idx) = self.last_text()
        {
            self.style_text_at(idx, |s| s.bg = Some(color));
        }
        self
    }

    #[doc = " Enable word-boundary wrapping on the last rendered text element."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).wrap()`"
    )]
    pub fn wrap(&mut self) -> &mut Self {
        if let Some(idx) = self.last_text() {
            self.wrap_text_at(idx);
        }
        self
    }

    #[doc = " Truncate the last rendered text with `…` when it exceeds its width."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).truncate()`"
    )]
    pub fn truncate(&mut self) -> &mut Self {
        if let Some(idx) = self.last_text() {
            self.truncate_text_at(idx);
        }
        self
    }

    #[doc = " Set the flex-grow factor of the last rendered text element."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).grow(n)`"
    )]
    pub fn grow(&mut self, value: u16) -> &mut Self {
        if let Some(idx) = self.last_text() {
            self.grow_text_at(idx, value);
        }
        self
    }

    #[doc = " Set the text alignment of the last rendered text element."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).align(a)`"
    )]
    pub fn align(&mut self, align: Align) -> &mut Self {
        if let Some(idx) = self.last_text() {
            self.align_text_at(idx, align);
        }
        self
    }

    #[doc = " Center-align the last rendered text element horizontally."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).text_center()`"
    )]
    pub fn text_center(&mut self) -> &mut Self {
        if let Some(idx) = self.last_text() {
            self.align_text_at(idx, Align::Center);
        }
        self
    }

    #[doc = " Right-align the last rendered text element horizontally."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).text_right()`"
    )]
    pub fn text_right(&mut self) -> &mut Self {
        if let Some(idx) = self.last_text() {
            self.align_text_at(idx, Align::End);
        }
        self
    }

    fn last_constraints(&mut self, f: impl FnOnce(&mut Constraints)) -> &mut Self {
        if let Some(idx) = self.last_text() {
            self.constraints_text_at(idx, f);
        }
        self
    }

    fn last_margin(&mut self, f: impl FnOnce(&mut Margin)) -> &mut Self {
        if let Some(idx) = self.last_text() {
            self.margin_text_at(idx, f);
        }
        self
    }

    #[doc = " Set a fixed width on the last rendered text or link element."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).w(n)`"
    )]
    pub fn w(&mut self, value: u32) -> &mut Self {
        self.last_constraints(|c| *c = c.w(value))
    }

    #[doc = " Set a fixed height on the last rendered text or link element."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).h(n)`"
    )]
    pub fn h(&mut self, value: u32) -> &mut Self {
        self.last_constraints(|c| *c = c.h(value))
    }

    #[doc = " Set the minimum width on the last rendered text or link element."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).min_w(n)`"
    )]
    pub fn min_w(&mut self, value: u32) -> &mut Self {
        self.last_constraints(|c| c.set_min_width(Some(value)))
    }

    #[doc = " Set the maximum width on the last rendered text or link element."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).max_w(n)`"
    )]
    pub fn max_w(&mut self, value: u32) -> &mut Self {
        self.last_constraints(|c| c.set_max_width(Some(value)))
    }

    #[doc = " Set the minimum height on the last rendered text or link element."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).min_h(n)`"
    )]
    pub fn min_h(&mut self, value: u32) -> &mut Self {
        self.last_constraints(|c| c.set_min_height(Some(value)))
    }

    #[doc = " Set the maximum height on the last rendered text or link element."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).max_h(n)`"
    )]
    pub fn max_h(&mut self, value: u32) -> &mut Self {
        self.last_constraints(|c| c.set_max_height(Some(value)))
    }

    #[doc = " Set uniform margin on all sides of the last rendered text or link."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).m(n)`"
    )]
    pub fn m(&mut self, value: u32) -> &mut Self {
        self.last_margin(|m| *m = Margin::all(value))
    }

    #[doc = " Set horizontal margin (left + right) on the last rendered text or link."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).mx(n)`"
    )]
    pub fn mx(&mut self, value: u32) -> &mut Self {
        self.last_margin(|m| {
            m.left = value;
            m.right = value;
        })
    }

    #[doc = " Set vertical margin (top + bottom) on the last rendered text or link."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).my(n)`"
    )]
    pub fn my(&mut self, value: u32) -> &mut Self {
        self.last_margin(|m| {
            m.top = value;
            m.bottom = value;
        })
    }

    #[doc = " Set top margin on the last rendered text or link element."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).mt(n)`"
    )]
    pub fn mt(&mut self, value: u32) -> &mut Self {
        self.last_margin(|m| m.top = value)
    }

    #[doc = " Set right margin on the last rendered text or link element."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).mr(n)`"
    )]
    pub fn mr(&mut self, value: u32) -> &mut Self {
        self.last_margin(|m| m.right = value)
    }

    #[doc = " Set bottom margin on the last rendered text or link element."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).mb(n)`"
    )]
    pub fn mb(&mut self, value: u32) -> &mut Self {
        self.last_margin(|m| m.bottom = value)
    }

    #[doc = " Set left margin on the last rendered text or link element."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).ml(n)`"
    )]
    pub fn ml(&mut self, value: u32) -> &mut Self {
        self.last_margin(|m| m.left = value)
    }

    #[doc = " Apply `f` only if `cond` is true. Returns `self` so chaining continues."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).with_if(cond, |t| { t.bold(); })`"
    )]
    pub fn with_if(&mut self, cond: bool, f: impl FnOnce(&mut Self)) -> &mut Self {
        if cond {
            f(self);
        }
        self
    }

    #[doc = " Apply `f` unconditionally."]
    #[deprecated(
        since = "0.26.0",
        note = "chain on the Text returned by text(): `ui.text(..).with(|t| { t.bold(); })`"
    )]
    pub fn with(&mut self, f: impl FnOnce(&mut Self)) -> &mut Self {
        f(self);
        self
    }
}

#[cfg(test)]
mod gradient_tests {
    use super::*;
    use crate::TestBackend;

    #[test]
    fn gradient_stops_interpolates_fg_across_columns() {
        let red = Color::Rgb(255, 0, 0);
        let blue = Color::Rgb(0, 0, 255);
        let mut backend = TestBackend::new(20, 4);
        backend.render(|ui| {
            ui.text("ABC")
                .gradient_stops_f64(&[(0.0, red), (1.0, blue)]);
        });

        let buf = backend.buffer();
        assert_eq!(
            buf.get(0, 0).style.fg,
            Some(red),
            "first column should be red"
        );
        assert_eq!(
            buf.get(1, 0).style.fg,
            Some(Color::Rgb(128, 0, 128)),
            "middle column should be the halfway blend"
        );
        assert_eq!(
            buf.get(2, 0).style.fg,
            Some(blue),
            "last column should be blue"
        );
    }

    #[test]
    fn two_stop_gradient_uses_documented_endpoint_order() {
        let red = Color::Rgb(255, 0, 0);
        let blue = Color::Rgb(0, 0, 255);
        let mut backend = TestBackend::new(20, 4);
        backend.render(|ui| {
            ui.text("ABC").gradient(red, blue);
        });

        let buf = backend.buffer();
        assert_eq!(buf.get(0, 0).style.fg, Some(red));
        assert_eq!(buf.get(1, 0).style.fg, Some(Color::Rgb(128, 0, 128)));
        assert_eq!(buf.get(2, 0).style.fg, Some(blue));
    }

    #[test]
    fn gradient_stops_unsorted_input_is_sorted() {
        let red = Color::Rgb(255, 0, 0);
        let blue = Color::Rgb(0, 0, 255);
        let mut backend = TestBackend::new(20, 4);
        backend.render(|ui| {
            ui.text("ABC")
                .gradient_stops_f64(&[(1.0, blue), (0.0, red)]);
        });

        let buf = backend.buffer();
        assert_eq!(buf.get(0, 0).style.fg, Some(red));
        assert_eq!(buf.get(2, 0).style.fg, Some(blue));
    }

    #[test]
    fn gradient_stops_multi_stop_hits_middle_stop_exactly() {
        let red = Color::Rgb(255, 0, 0);
        let green = Color::Rgb(0, 255, 0);
        let blue = Color::Rgb(0, 0, 255);
        let mut backend = TestBackend::new(20, 4);
        backend.render(|ui| {
            ui.text("ABC")
                .gradient_stops_f64(&[(0.0, red), (0.5, green), (1.0, blue)]);
        });

        let buf = backend.buffer();
        assert_eq!(buf.get(0, 0).style.fg, Some(red), "t=0 → first stop");
        assert_eq!(
            buf.get(1, 0).style.fg,
            Some(green),
            "t=0.5 → middle stop exactly"
        );
        assert_eq!(buf.get(2, 0).style.fg, Some(blue), "t=1 → last stop");
    }

    #[test]
    fn gradient_stops_single_stop_is_solid() {
        let cyan = Color::Rgb(0, 200, 200);
        let mut backend = TestBackend::new(20, 4);
        backend.render(|ui| {
            ui.text("ABCD").gradient_stops_f64(&[(0.0, cyan)]);
        });

        let buf = backend.buffer();
        for x in 0..4 {
            assert_eq!(
                buf.get(x, 0).style.fg,
                Some(cyan),
                "every column should be the single solid stop"
            );
        }
    }

    #[test]
    fn gradient_stops_empty_is_noop() {
        let mut backend = TestBackend::new(20, 4);
        backend.render(|ui| {
            ui.text("HELLO").gradient_stops_f64(&[]);
        });

        backend.assert_contains("HELLO");
    }

    #[test]
    fn bg_gradient_applies_to_background() {
        let red = Color::Rgb(255, 0, 0);
        let blue = Color::Rgb(0, 0, 255);
        let mut backend = TestBackend::new(20, 4);
        backend.render(|ui| {
            ui.text("ABC").bg_gradient(red, blue);
        });

        let buf = backend.buffer();
        assert_eq!(buf.get(0, 0).style.bg, Some(red), "first column bg = from");
        assert_eq!(buf.get(2, 0).style.bg, Some(blue), "last column bg = to");
        assert_eq!(
            buf.get(1, 0).style.bg,
            Some(Color::Rgb(128, 0, 128)),
            "middle column bg = halfway blend"
        );
    }

    #[test]
    fn bg_gradient_stops_interpolates_background() {
        let red = Color::Rgb(255, 0, 0);
        let blue = Color::Rgb(0, 0, 255);
        let mut backend = TestBackend::new(20, 4);
        backend.render(|ui| {
            ui.text("ABC")
                .bg_gradient_stops_f64(&[(0.0, red), (1.0, blue)]);
        });

        let buf = backend.buffer();
        assert_eq!(buf.get(0, 0).style.bg, Some(red), "first column bg = red");
        assert_eq!(
            buf.get(1, 0).style.bg,
            Some(Color::Rgb(128, 0, 128)),
            "middle column bg = halfway blend"
        );
        assert_eq!(buf.get(2, 0).style.bg, Some(blue), "last column bg = blue");
    }

    #[test]
    fn bg_gradient_stops_empty_is_noop() {
        let mut backend = TestBackend::new(20, 4);
        backend.render(|ui| {
            ui.text("WORLD").bg_gradient_stops_f64(&[]);
        });

        backend.assert_contains("WORLD");
    }

    #[test]
    fn style_and_constraints_after_gradient_update_rich_text() {
        let mut backend = TestBackend::new(20, 4);
        backend.render(|ui| {
            ui.text("ABC")
                .gradient(Color::Red, Color::Blue)
                .bold()
                .fg(Color::Green)
                .bg(Color::Black)
                .w(8)
                .m(1)
                .align(Align::End);
        });

        let buf = backend.buffer();
        let (start_x, y) = backend.find_text("ABC").expect("rendered gradient text");
        for x in start_x..start_x + 3 {
            let cell = buf.get(x, y);
            assert_eq!(cell.style.fg, Some(Color::Green));
            assert_eq!(cell.style.bg, Some(Color::Black));
            assert!(cell.style.modifiers.contains(Modifiers::BOLD));
        }
    }

    #[test]
    fn dim_uses_theme_color_only_for_inherited_foreground() {
        let theme = Theme::dark();
        let mut backend = TestBackend::new(20, 4);
        backend.render(|ui| {
            ui.set_theme(theme);
            ui.text("inherited").dim();
            ui.text("explicit").fg(Color::Red).dim();
        });

        let buf = backend.buffer();
        assert_eq!(buf.get(0, 0).style.fg, Some(theme.text_dim));
        assert_eq!(buf.get(0, 1).style.fg, Some(Color::Red));
        assert!(buf.get(0, 0).style.modifiers.contains(Modifiers::DIM));
        assert!(buf.get(0, 1).style.modifiers.contains(Modifiers::DIM));
    }

    #[test]
    fn gradient_positions_follow_grapheme_cell_width() {
        let mut backend = TestBackend::new(20, 4);
        backend.render(|ui| {
            ui.text("界A").gradient(Color::Red, Color::Blue);
        });

        let buf = backend.buffer();
        assert_eq!(buf.get(0, 0).style.fg, Some(Color::Red));
        assert_eq!(buf.get(2, 0).style.fg, Some(Color::Blue));
    }
}
