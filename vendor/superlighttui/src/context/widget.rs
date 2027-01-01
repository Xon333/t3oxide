use super::*;

#[doc = " Trait for creating custom widgets."]
pub trait Widget {
    #[doc = " The value returned after rendering. Use `()` for widgets with no return,"]
    #[doc = " `bool` for widgets that report changes, or [`Response`] for click/hover."]
    type Response;

    #[doc = " Render the widget into the given context."]
    fn ui(&mut self, ctx: &mut Context) -> Self::Response;
}
