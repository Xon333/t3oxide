use super::*;

impl Context {
    #[doc = " Render a horizontal divider line."]
    pub fn separator(&mut self) -> Separator<'_> {
        let response = self.interaction();
        let line = sep_line();
        let mut content = self.pooled_string(line.len());
        content.push_str(line);
        self.commands.push(Command::Text {
            content,
            cursor_offset: None,
            cursor_masked: false,
            style: Style::new().fg(self.theme.border).dim(),
            grow: 0,
            align: Align::Start,
            wrap: false,
            truncate: false,
            margin: Margin::default(),
            constraints: Constraints::default(),
        });
        let idx = self.commands.len() - 1;
        self.rollback.last_text_idx = Some(idx);
        Separator {
            ctx: self,
            response,
            idx,
        }
    }

    #[doc = " Render a horizontal separator line with a custom color."]
    #[deprecated(since = "0.26.0", note = "use `ui.separator().color(color)`")]
    pub fn separator_colored(&mut self, color: Color) -> Response {
        self.separator().color(color).show()
    }
}

#[doc = " Scoped builder for one divider, returned by [`Context::separator`]."]
pub struct Separator<'a> {
    ctx: &'a mut Context,
    response: Response,
    idx: usize,
}

#[expect(
    clippy::return_self_not_must_use,
    reason = "the widget call already recorded the element (or renders on drop); modifiers edit it in place, so a statement-terminated chain is the intended use"
)]
impl Separator<'_> {
    #[doc = " Draw the line in `color` at full intensity (drops the default dim)."]
    #[inline]
    pub fn color(self, color: Color) -> Self {
        if let Some(Command::Text { style, .. }) = self.ctx.commands.get_mut(self.idx) {
            *style = Style::new().fg(color);
        }
        self
    }

    #[doc = " Return the divider's [`Response`]."]
    #[inline]
    pub fn show(self) -> Response {
        self.response
    }
}

impl std::ops::Deref for Separator<'_> {
    type Target = Response;

    #[inline]
    fn deref(&self) -> &Response {
        &self.response
    }
}
