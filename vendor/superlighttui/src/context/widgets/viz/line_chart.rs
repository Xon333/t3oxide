use std::cell::{Cell, OnceCell};

use super::*;

impl Context {
    #[doc = " Render a multi-row line chart using braille characters."]
    pub fn line_chart<'a>(&'a mut self, data: &'a [f64], width: u32, height: u32) -> LineChart<'a> {
        LineChart::new(self, data, width, height, false)
    }

    #[doc = " Render a multi-row area chart (the line chart filled down to its"]
    #[doc = " baseline) using the primary theme color; chain"]
    #[doc = " [`color`](LineChart::color) for another."]
    pub fn area_chart<'a>(&'a mut self, data: &'a [f64], width: u32, height: u32) -> LineChart<'a> {
        LineChart::new(self, data, width, height, true)
    }

    #[doc = " Render a multi-row line chart using a custom color."]
    #[deprecated(
        since = "0.26.0",
        note = "use `ui.line_chart(data, width, height).color(color)`"
    )]
    pub fn line_chart_colored(
        &mut self,
        data: &[f64],
        width: u32,
        height: u32,
        color: Color,
    ) -> Response {
        self.render_line_chart_internal(data, width, height, color, false)
    }

    #[doc = " Render a multi-row area chart using a custom color."]
    #[deprecated(
        since = "0.26.0",
        note = "use `ui.area_chart(data, width, height).color(color)`"
    )]
    pub fn area_chart_colored(
        &mut self,
        data: &[f64],
        width: u32,
        height: u32,
        color: Color,
    ) -> Response {
        self.render_line_chart_internal(data, width, height, color, true)
    }
}

#[doc = " Builder for one line or area chart, returned by [`Context::line_chart`]"]
#[doc = " and [`Context::area_chart`]."]
pub struct LineChart<'a> {
    ctx: Cell<Option<&'a mut Context>>,
    data: &'a [f64],
    width: u32,
    height: u32,
    fill: bool,
    color: Option<Color>,
    response: OnceCell<Response>,
}

#[expect(
    clippy::return_self_not_must_use,
    reason = "the widget call already recorded the element (or renders on drop); modifiers edit it in place, so a statement-terminated chain is the intended use"
)]
impl<'a> LineChart<'a> {
    fn new(ctx: &'a mut Context, data: &'a [f64], width: u32, height: u32, fill: bool) -> Self {
        Self {
            ctx: Cell::new(Some(ctx)),
            data,
            width,
            height,
            fill,
            color: None,
            response: OnceCell::new(),
        }
    }

    #[doc = " Line (and fill) color; defaults to the theme's primary color."]
    #[inline]
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    #[doc = " Record the chart (if it is not yet) and return its [`Response`]."]
    #[inline]
    pub fn show(self) -> Response {
        *self.record()
    }

    fn record(&self) -> &Response {
        self.response.get_or_init(|| match self.ctx.take() {
            Some(ctx) => {
                let color = self.color.unwrap_or(ctx.theme.primary);
                ctx.render_line_chart_internal(self.data, self.width, self.height, color, self.fill)
            }
            None => Response::none(),
        })
    }
}

impl std::ops::Deref for LineChart<'_> {
    type Target = Response;

    #[inline]
    fn deref(&self) -> &Response {
        self.record()
    }
}

impl Drop for LineChart<'_> {
    fn drop(&mut self) {
        self.record();
    }
}
