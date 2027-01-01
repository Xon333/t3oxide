use std::cell::{Cell, OnceCell};
use std::ops::RangeInclusive;

use super::*;

impl Context {
    #[doc = " Horizontal slider for numeric values."]
    pub fn slider<'a>(
        &'a mut self,
        label: &'a str,
        value: &'a mut f64,
        range: RangeInclusive<f64>,
    ) -> Slider<'a> {
        Slider {
            parts: Cell::new(Some((self, value))),
            label,
            range,
            step: None,
            response: OnceCell::new(),
        }
    }

    #[doc = " Horizontal slider with options for label, range, and explicit step."]
    #[deprecated(
        since = "0.26.0",
        note = "use `ui.slider(label, &mut value, range).step(step)`"
    )]
    pub fn slider_with(&mut self, value: &mut f64, opts: crate::widgets::SliderOpts) -> Response {
        let step = slider_step(&opts.range, opts.step);
        self.slider_inner(&opts.label, value, opts.range, step)
    }

    #[doc = " Horizontal slider with an explicit step size."]
    #[deprecated(
        since = "0.23.0",
        note = "use `ui.slider(label, &mut value, range).step(step)`"
    )]
    pub fn slider_with_step(
        &mut self,
        label: &str,
        value: &mut f64,
        range: RangeInclusive<f64>,
        step: f64,
    ) -> Response {
        self.slider(label, value, range).step(step).show()
    }
}

fn slider_step(range: &RangeInclusive<f64>, step: Option<f64>) -> f64 {
    let (start, end) = crate::widgets::normalize_numeric_range(*range.start(), *range.end());
    let span = end - start;
    step.unwrap_or(if span > 0.0 { span / 20.0 } else { 0.0 })
}

#[doc = " Builder for one slider, returned by [`Context::slider`]."]
pub struct Slider<'a> {
    parts: Cell<Option<(&'a mut Context, &'a mut f64)>>,
    label: &'a str,
    range: RangeInclusive<f64>,
    step: Option<f64>,
    response: OnceCell<Response>,
}

#[expect(
    clippy::return_self_not_must_use,
    reason = "the widget call already recorded the element (or renders on drop); modifiers edit it in place, so a statement-terminated chain is the intended use"
)]
impl Slider<'_> {
    #[doc = " Keyboard step: each Left/Right moves the value by `step`. A"]
    #[doc = " non-finite or non-positive step disables keyboard stepping."]
    #[inline]
    pub fn step(mut self, step: f64) -> Self {
        self.step = Some(crate::widgets::normalize_numeric_step(step));
        self
    }

    #[doc = " Record the slider (if it is not yet) and return its [`Response`]."]
    #[inline]
    pub fn show(self) -> Response {
        *self.record()
    }

    fn record(&self) -> &Response {
        self.response.get_or_init(|| match self.parts.take() {
            Some((ctx, value)) => {
                let step = slider_step(&self.range, self.step);
                ctx.slider_inner(self.label, value, self.range.clone(), step)
            }
            None => Response::none(),
        })
    }
}

impl std::ops::Deref for Slider<'_> {
    type Target = Response;

    #[inline]
    fn deref(&self) -> &Response {
        self.record()
    }
}

impl Drop for Slider<'_> {
    fn drop(&mut self) {
        self.record();
    }
}
