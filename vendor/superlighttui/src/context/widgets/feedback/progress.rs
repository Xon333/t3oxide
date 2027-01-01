use super::*;

impl Context {
    #[doc = " Render a progress bar (20 chars wide). `ratio` is clamped to `0.0..=1.0`."]
    pub fn progress(&mut self, ratio: f64) -> ProgressBar<'_> {
        self.progress_bar(ratio, 20)
    }

    #[doc = " Render a progress bar with a custom character width."]
    pub fn progress_bar(&mut self, ratio: f64, width: u32) -> ProgressBar<'_> {
        let response = self.interaction();
        let clamped = ratio.clamp(0.0, 1.0);
        let filled = (clamped * width as f64).round() as u32;
        let empty = width.saturating_sub(filled);
        let mut bar = self.pooled_string(width as usize * 3);
        for _ in 0..filled {
            bar.push('█');
        }
        for _ in 0..empty {
            bar.push('░');
        }
        let color = self.theme.primary;
        self.styled(bar, Style::new().fg(color));
        let idx = self.commands.len() - 1;
        ProgressBar {
            ctx: self,
            response,
            idx,
        }
    }

    #[doc = " Render a progress bar with a custom fill color."]
    #[deprecated(
        since = "0.26.0",
        note = "use `ui.progress_bar(ratio, width).color(color)`"
    )]
    pub fn progress_bar_colored(&mut self, ratio: f64, width: u32, color: Color) -> Response {
        self.progress_bar(ratio, width).color(color).show()
    }
}

#[doc = " Scoped builder for one progress bar, returned by [`Context::progress`] and"]
#[doc = " [`Context::progress_bar`]."]
pub struct ProgressBar<'a> {
    ctx: &'a mut Context,
    response: Response,
    idx: usize,
}

#[expect(
    clippy::return_self_not_must_use,
    reason = "the widget call already recorded the element (or renders on drop); modifiers edit it in place, so a statement-terminated chain is the intended use"
)]
impl ProgressBar<'_> {
    #[doc = " Fill color of the bar."]
    #[inline]
    pub fn color(self, color: Color) -> Self {
        if let Some(Command::Text { style, .. }) = self.ctx.commands.get_mut(self.idx) {
            style.fg = Some(color);
        }
        self
    }

    #[doc = " Return the bar's [`Response`]."]
    #[inline]
    pub fn show(self) -> Response {
        self.response
    }
}

impl std::ops::Deref for ProgressBar<'_> {
    type Target = Response;

    #[inline]
    fn deref(&self) -> &Response {
        &self.response
    }
}
