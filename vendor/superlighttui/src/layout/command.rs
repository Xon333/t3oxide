use super::*;

#[doc = " Main axis direction for a container's children."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    #[doc = " Lay out children horizontally (left to right)."]
    Row,
    #[doc = " Lay out children vertically (top to bottom)."]
    Column,
}

#[derive(Debug, Clone)]
pub(crate) struct BeginContainerArgs {
    pub direction: Direction,
    #[doc = " Signed inter-child gap (negative = overlap). See"]
    #[doc = " [`crate::ContainerBuilder::gap_overlap`] (#222)."]
    pub gap: i32,
    pub align: Align,
    pub align_self: Option<Align>,
    pub justify: Justify,
    pub border: Option<Border>,
    pub border_sides: BorderSides,
    pub border_style: Style,
    pub bg_color: Option<Color>,
    pub padding: Padding,
    pub margin: Margin,
    pub constraints: Constraints,
    #[doc = " Boxed: titles are rare, and inline they would add 32 bytes to every"]
    #[doc = " `Command`. A titled container already allocates its `String`."]
    pub title: Option<Box<(String, Style)>>,
    pub grow: u16,
    pub group_name: Option<std::sync::Arc<str>>,
}

#[derive(Debug, Clone)]
pub(crate) struct BeginScrollableArgs {
    pub grow: u16,
    #[doc = " Scroll axis: `Column` => vertical scroll, `Row` => horizontal (#247)."]
    pub direction: Direction,
    pub border: Option<Border>,
    pub border_sides: BorderSides,
    pub border_style: Style,
    #[doc = " Background color (dark-mode resolved). Fixes #142."]
    pub bg_color: Option<Color>,
    #[doc = " Main-axis child alignment. Fixes #142."]
    pub align: Align,
    #[doc = " Cross-axis self alignment. Fixes #142."]
    pub align_self: Option<Align>,
    #[doc = " Main-axis justification. Fixes #142."]
    pub justify: Justify,
    #[doc = " Signed gap between children in cells (negative = overlap, #222)."]
    #[doc = " Fixes #142."]
    pub gap: i32,
    pub padding: Padding,
    pub margin: Margin,
    pub constraints: Constraints,
    #[doc = " Boxed: titles are rare, and inline they would add 32 bytes to every"]
    #[doc = " `Command`. A titled container already allocates its `String`."]
    pub title: Option<Box<(String, Style)>>,
    #[doc = " Vertical scroll offset in rows (used when `direction == Column`)."]
    pub scroll_offset: u32,
    #[doc = " Horizontal scroll offset in columns (used when `direction == Row`, #247)."]
    pub scroll_offset_x: u32,
    pub scroll_follow_focus: Option<bool>,
    pub scroll_state_id: u64,
    #[doc = " Group name for hover/focus registration. Fixes #141."]
    pub group_name: Option<std::sync::Arc<str>>,
}

#[derive(Debug, Clone)]
pub(crate) enum Command {
    Text {
        content: String,
        #[doc = " Grapheme index of the visible caret marker in `content`."]
        cursor_offset: Option<usize>,
        cursor_masked: bool,
        style: Style,
        grow: u16,
        align: Align,
        wrap: bool,
        truncate: bool,
        margin: Margin,
        constraints: Constraints,
    },
    BeginContainer(BeginContainerArgs),
    BeginScrollable(BeginScrollableArgs),
    Link {
        text: String,
        url: String,
        style: Style,
        wrap: bool,
        margin: Margin,
        constraints: Constraints,
    },
    RichText {
        segments: Vec<(String, Style)>,
        wrap: bool,
        align: Align,
        margin: Margin,
        constraints: Constraints,
    },
    EndContainer,
    BeginOverlay {
        modal: bool,
    },
    EndOverlay,
    Spacer {
        grow: u16,
    },
    FocusMarker(usize),
    InteractionMarker(usize),
    #[doc = " Marks the next container / scrollable as opt-in flex-shrink."]
    ShrinkMarker,
    #[doc = " Marks the next container as a wrapping (multi-line) row, carrying the"]
    #[doc = " signed cross-axis (between-line) gap."]
    WrapMarker(i32),
    #[doc = " Sets the flex-basis (initial main-axis size, in cells) on the next"]
    #[doc = " container."]
    BasisMarker(u32),
    #[doc = " Restrict the next container background to its content plus right padding."]
    ContentBackgroundMarker,
    RawDraw {
        draw_id: usize,
        constraints: Constraints,
        grow: u16,
        margin: Margin,
    },
}

#[cfg(test)]
mod size_tests {
    use super::Command;

    #[test]
    fn command_enum_size_is_bounded() {
        const MAX_BYTES: usize = 136;
        let actual = std::mem::size_of::<Command>();
        assert!(
            actual <= MAX_BYTES,
            "Command enum grew to {actual} bytes (limit {MAX_BYTES}); \
             consider boxing the new fat variant"
        );
    }
}
