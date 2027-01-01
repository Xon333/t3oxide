use super::*;

#[doc = " Mouse pointer shape requested with [`ContainerBuilder::pointer_shape`]."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PointerShape {
    #[doc = " The terminal's default pointer."]
    Default,
    #[doc = " A pointing hand, for clickable things (CSS `pointer`)."]
    Pointer,
    #[doc = " An I-beam over selectable or editable text."]
    Text,
    #[doc = " An open hand over something that can be dragged."]
    Grab,
    #[doc = " A closed hand while dragging."]
    Grabbing,
    #[doc = " The action is not available."]
    NotAllowed,
    #[doc = " Horizontal resize handle (vertical split divider)."]
    ColResize,
    #[doc = " Vertical resize handle (horizontal split divider)."]
    RowResize,
    #[doc = " Precise selection."]
    Crosshair,
    #[doc = " Busy."]
    Wait,
    #[doc = " Help is available."]
    Help,
    #[doc = " Something can be moved."]
    Move,
}

impl PointerShape {
    #[cfg(feature = "crossterm")]
    pub(crate) fn css_name(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Pointer => "pointer",
            Self::Text => "text",
            Self::Grab => "grab",
            Self::Grabbing => "grabbing",
            Self::NotAllowed => "not-allowed",
            Self::ColResize => "col-resize",
            Self::RowResize => "row-resize",
            Self::Crosshair => "crosshair",
            Self::Wait => "wait",
            Self::Help => "help",
            Self::Move => "move",
        }
    }
}

impl ContainerBuilder<'_> {
    #[doc = " Show `shape` as the mouse pointer while this container is the"]
    #[doc = " innermost hovered slot (descendants without a shape inherit it, like"]
    #[doc = " CSS `cursor`)."]
    pub fn pointer_shape(mut self, shape: PointerShape) -> Self {
        self.pointer_shape = Some(shape);
        self
    }
}
