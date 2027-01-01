use super::*;

impl Context {
    #[doc = " Render a help bar showing keybinding hints."]
    pub fn help(&mut self, bindings: &[(&str, &str)]) -> Help<'_> {
        if bindings.is_empty() {
            return Help {
                ctx: self,
                response: Response::none(),
                first: 0,
                len: 0,
            };
        }

        self.skip_interaction_slot();
        let help_gap = self.theme.spacing.sm();
        self.commands
            .push(Command::BeginContainer(BeginContainerArgs {
                direction: Direction::Row,
                gap: help_gap as i32,
                align: Align::Start,
                align_self: None,
                justify: Justify::Start,
                border: None,
                border_sides: BorderSides::all(),
                border_style: Style::new().fg(self.theme.border),
                bg_color: None,
                padding: Padding::default(),
                margin: Margin::default(),
                constraints: Constraints::default(),
                title: None,
                grow: 0,
                group_name: None,
            }));
        let first = self.commands.len();
        let key_style = Style::new().bold().fg(self.theme.primary);
        let text_style = Style::new().fg(self.theme.text_dim);
        for (idx, (key, action)) in bindings.iter().enumerate() {
            if idx > 0 {
                self.styled("·", text_style);
            }
            self.styled(*key, key_style);
            self.styled(*action, text_style);
        }
        let len = self.commands.len() - first;
        self.commands.push(Command::EndContainer);
        self.rollback.last_text_idx = None;

        Help {
            ctx: self,
            response: Response::none(),
            first,
            len,
        }
    }

    #[doc = " Render a help bar with custom key/description colors."]
    #[deprecated(
        since = "0.26.0",
        note = "use `ui.help(bindings).key_color(key).text_color(text)`"
    )]
    pub fn help_colored(
        &mut self,
        bindings: &[(&str, &str)],
        key_color: Color,
        text_color: Color,
    ) -> Response {
        self.help(bindings)
            .key_color(key_color)
            .text_color(text_color)
            .show()
    }

    #[doc = " Render a small badge (pill) with the theme's primary background."]
    pub fn badge(&mut self, label: &str) -> Badge<'_> {
        let color = self.theme.primary;
        let mut label_text = String::with_capacity(label.len() + 2);
        label_text.push(' ');
        label_text.push_str(label);
        label_text.push(' ');
        let response = self.interaction();
        self.text(label_text)
            .fg(Color::contrast_fg(color))
            .bg(color);
        let idx = self.commands.len() - 1;
        Badge {
            ctx: self,
            response,
            idx,
        }
    }

    #[doc = " Render a badge with a custom background color."]
    #[deprecated(since = "0.26.0", note = "use `ui.badge(label).color(color)`")]
    pub fn badge_colored(&mut self, label: &str, color: Color) -> Response {
        self.badge(label).color(color).show()
    }

    #[doc = " Render a label-value stat pair."]
    pub fn stat(&mut self, label: &str, value: &str) -> Stat<'_> {
        let mut value_idx = 0;
        let response = self.col(|ui| {
            ui.text(label).dim();
            ui.text(value).bold();
            value_idx = ui.commands.len() - 1;
        });
        Stat {
            ctx: self,
            response,
            value_idx,
        }
    }

    #[doc = " Render a stat pair with a custom value color."]
    #[deprecated(since = "0.26.0", note = "use `ui.stat(label, value).color(color)`")]
    pub fn stat_colored(&mut self, label: &str, value: &str, color: Color) -> Response {
        self.stat(label, value).color(color).show()
    }
}

#[doc = " Scoped builder for one help bar, returned by [`Context::help`]."]
pub struct Help<'a> {
    ctx: &'a mut Context,
    response: Response,
    first: usize,
    len: usize,
}

#[expect(
    clippy::return_self_not_must_use,
    reason = "the widget call already recorded the element (or renders on drop); modifiers edit it in place, so a statement-terminated chain is the intended use"
)]
impl Help<'_> {
    #[doc = " Color of the key labels (kept bold)."]
    #[inline]
    pub fn key_color(self, color: Color) -> Self {
        self.restyle(true, color)
    }

    #[doc = " Color of the action descriptions and the `·` separators."]
    #[inline]
    pub fn text_color(self, color: Color) -> Self {
        self.restyle(false, color)
    }

    #[doc = " Return the help bar's [`Response`]."]
    #[inline]
    pub fn show(self) -> Response {
        self.response
    }

    fn restyle(self, keys: bool, color: Color) -> Self {
        let end = self.first + self.len;
        for (pos, idx) in (self.first..end).enumerate() {
            let is_key = pos == 0 || (pos >= 2 && (pos - 2) % 3 == 1);
            if is_key == keys
                && let Some(Command::Text { style, .. }) = self.ctx.commands.get_mut(idx)
            {
                style.fg = Some(color);
            }
        }
        self
    }
}

impl std::ops::Deref for Help<'_> {
    type Target = Response;

    #[inline]
    fn deref(&self) -> &Response {
        &self.response
    }
}

#[doc = " Scoped builder for one badge, returned by [`Context::badge`]."]
pub struct Badge<'a> {
    ctx: &'a mut Context,
    response: Response,
    idx: usize,
}

#[expect(
    clippy::return_self_not_must_use,
    reason = "the widget call already recorded the element (or renders on drop); modifiers edit it in place, so a statement-terminated chain is the intended use"
)]
impl Badge<'_> {
    #[doc = " Background color; the foreground follows [`Color::contrast_fg`]."]
    #[inline]
    pub fn color(self, color: Color) -> Self {
        if let Some(Command::Text { style, .. }) = self.ctx.commands.get_mut(self.idx) {
            style.fg = Some(Color::contrast_fg(color));
            style.bg = Some(color);
        }
        self
    }

    #[doc = " Return the badge's [`Response`]."]
    #[inline]
    pub fn show(self) -> Response {
        self.response
    }
}

impl std::ops::Deref for Badge<'_> {
    type Target = Response;

    #[inline]
    fn deref(&self) -> &Response {
        &self.response
    }
}

#[doc = " Scoped builder for one stat pair, returned by [`Context::stat`]."]
pub struct Stat<'a> {
    ctx: &'a mut Context,
    response: Response,
    value_idx: usize,
}

#[expect(
    clippy::return_self_not_must_use,
    reason = "the widget call already recorded the element (or renders on drop); modifiers edit it in place, so a statement-terminated chain is the intended use"
)]
impl Stat<'_> {
    #[doc = " Color of the value line (kept bold)."]
    #[inline]
    pub fn color(self, color: Color) -> Self {
        if let Some(Command::Text { style, .. }) = self.ctx.commands.get_mut(self.value_idx) {
            style.fg = Some(color);
        }
        self
    }

    #[doc = " Return the stat's [`Response`]."]
    #[inline]
    pub fn show(self) -> Response {
        self.response
    }
}

impl std::ops::Deref for Stat<'_> {
    type Target = Response;

    #[inline]
    fn deref(&self) -> &Response {
        &self.response
    }
}
