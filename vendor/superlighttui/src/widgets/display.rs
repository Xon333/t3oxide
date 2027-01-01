use super::*;

#[doc = " Direction indicator for stat widgets."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trend {
    #[doc = " Positive movement."]
    Up,
    #[doc = " Negative movement."]
    Down,
}

#[doc = " Response from [`Context::breadcrumb`](crate::Context::breadcrumb)."]
#[derive(Debug, Clone, Default)]
#[must_use = "BreadcrumbResponse contains interaction state — check .clicked_segment, .hovered, or .rect"]
pub struct BreadcrumbResponse {
    #[doc = " The row-level interaction response (hover, rect, focus)."]
    pub response: Response,
    #[doc = " Index of the clicked segment, if any."]
    pub clicked_segment: Option<usize>,
}

impl std::ops::Deref for BreadcrumbResponse {
    type Target = Response;
    fn deref(&self) -> &Response {
        &self.response
    }
}
