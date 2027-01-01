use super::*;

#[doc = " A highlighted line range within a scrollable region."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HighlightRange {
    #[doc = " First line (0-based, relative to content top)."]
    pub start_line: usize,
    #[doc = " Number of lines in the range (1 = single line)."]
    pub line_count: usize,
}

impl HighlightRange {
    #[doc = " Create a single-line highlight at `line`."]
    pub fn line(line: usize) -> Self {
        Self {
            start_line: line,
            line_count: 1,
        }
    }

    #[doc = " Create a multi-line highlight starting at `start_line` covering `line_count` rows."]
    pub fn span(start_line: usize, line_count: usize) -> Self {
        Self {
            start_line,
            line_count: line_count.max(1),
        }
    }

    #[doc = " Check whether the given absolute line index falls within this range."]
    pub fn contains(&self, line: usize) -> bool {
        line >= self.start_line && line < self.start_line + self.line_count
    }
}

#[doc = " State for a scrollable container."]
#[derive(Debug)]
pub struct ScrollState {
    id: u64,
    #[doc = " Reveal newly focused children automatically. Defaults to `true`."]
    pub follow_focus: bool,
    #[doc = " Keep the visible content in place when content above the viewport"]
    #[doc = " changes height. Defaults to `true` (since 0.26)."]
    pub anchor: bool,
    #[doc = " Follow the end of the content while the view is at the bottom."]
    #[doc = " Defaults to `false`; see [`ScrollState::stick_to_bottom`] (the method)."]
    pub stick_to_bottom: bool,
    #[doc = " Current vertical scroll offset in rows."]
    pub offset: usize,
    #[doc = " Current horizontal scroll offset in columns (#247)."]
    pub offset_x: usize,
    #[doc = " Whether the scrollbar thumb is currently being dragged."]
    pub dragging: bool,
    content_height: u32,
    viewport_height: u32,
    content_width: u32,
    viewport_width: u32,
    max_offset_y: u32,
    max_offset_x: u32,
    highlights: Vec<HighlightRange>,
    current_highlight: Option<usize>,
}

fn next_scroll_state_id() -> u64 {
    static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl Clone for ScrollState {
    fn clone(&self) -> Self {
        Self {
            id: next_scroll_state_id(),
            follow_focus: self.follow_focus,
            anchor: self.anchor,
            stick_to_bottom: self.stick_to_bottom,
            offset: self.offset,
            offset_x: self.offset_x,
            dragging: self.dragging,
            content_height: self.content_height,
            viewport_height: self.viewport_height,
            content_width: self.content_width,
            viewport_width: self.viewport_width,
            max_offset_y: self.max_offset_y,
            max_offset_x: self.max_offset_x,
            highlights: self.highlights.clone(),
            current_highlight: self.current_highlight,
        }
    }
}

impl ScrollState {
    #[doc = " Create scroll state starting at offset 0."]
    pub fn new() -> Self {
        Self {
            id: next_scroll_state_id(),
            follow_focus: true,
            anchor: true,
            stick_to_bottom: false,
            offset: 0,
            offset_x: 0,
            dragging: false,
            content_height: 0,
            viewport_height: 0,
            content_width: 0,
            viewport_width: 0,
            max_offset_y: 0,
            max_offset_x: 0,
            highlights: Vec::new(),
            current_highlight: None,
        }
    }

    pub(crate) fn id(&self) -> u64 {
        self.id
    }

    #[doc = " Builder: follow the end of the content while scrolled to the bottom,"]
    #[doc = " for logs, chat transcripts and streaming output."]
    #[must_use]
    pub fn stick_to_bottom(mut self, enabled: bool) -> Self {
        self.stick_to_bottom = enabled;
        self
    }

    #[doc = " Check if scrolling upward is possible (offset is greater than 0)."]
    pub fn can_scroll_up(&self) -> bool {
        self.offset > 0
    }

    #[doc = " Check if scrolling downward is possible (content extends below the viewport)."]
    pub fn can_scroll_down(&self) -> bool {
        self.offset < self.max_offset()
    }

    #[doc = " Get the total content height in rows."]
    pub fn content_height(&self) -> u32 {
        self.content_height
    }

    #[doc = " Get the viewport height in rows."]
    pub fn viewport_height(&self) -> u32 {
        self.viewport_height
    }

    #[doc = " Maximum vertical offset from the most recent viewport binding."]
    #[doc = " Accounts for leading clipping; it need not equal content minus visible height."]
    pub fn max_offset(&self) -> usize {
        self.max_offset_y as usize
    }

    #[doc = " Maximum horizontal offset from the most recent viewport binding."]
    pub fn max_offset_x(&self) -> usize {
        self.max_offset_x as usize
    }

    #[doc = " Get the scroll progress as a ratio in `[0.0, 1.0]`."]
    pub fn progress_ratio(&self) -> f64 {
        let max = self.max_offset();
        if max == 0 {
            0.0
        } else {
            self.offset.min(max) as f64 / max as f64
        }
    }

    #[doc = " Scroll up by the given number of rows, clamped to 0."]
    pub fn scroll_up(&mut self, amount: usize) {
        self.offset = self.offset.saturating_sub(amount);
    }

    #[doc = " Scroll down by the given number of rows, clamped to the maximum offset."]
    pub fn scroll_down(&mut self, amount: usize) {
        let max_offset = self.max_offset();
        self.offset = self.offset.saturating_add(amount).min(max_offset);
    }

    #[doc = " Set the absolute scroll offset, clamped to `[0, content - viewport]`."]
    pub fn set_offset(&mut self, offset: usize) {
        let max_offset = self.max_offset();
        self.offset = offset.min(max_offset);
    }

    pub(crate) fn set_bounds(&mut self, content_height: u32, viewport_height: u32) {
        self.content_height = content_height;
        self.viewport_height = viewport_height;
        self.max_offset_y = content_height.saturating_sub(viewport_height);
    }

    pub(crate) fn set_clipped_bounds(
        &mut self,
        content: u32,
        viewport: u32,
        max: u32,
        horizontal: bool,
    ) {
        if horizontal {
            self.set_bounds_x(content, viewport);
            self.max_offset_x = max;
        } else {
            self.set_bounds(content, viewport);
            self.max_offset_y = max;
        }
    }

    pub(crate) fn set_bounds_x(&mut self, content_width: u32, viewport_width: u32) {
        self.content_width = content_width;
        self.viewport_width = viewport_width;
        self.max_offset_x = content_width.saturating_sub(viewport_width);
    }

    #[doc = " Check if scrolling left is possible (`offset_x` is greater than 0, #247)."]
    pub fn can_scroll_left(&self) -> bool {
        self.offset_x > 0
    }

    #[doc = " Check if scrolling right is possible (content extends past the right"]
    #[doc = " edge of the viewport, #247)."]
    pub fn can_scroll_right(&self) -> bool {
        self.offset_x < self.max_offset_x()
    }

    #[doc = " Total horizontal content width in columns (#247)."]
    pub fn content_width(&self) -> u32 {
        self.content_width
    }

    #[doc = " Horizontal viewport width in columns (#247)."]
    pub fn viewport_width(&self) -> u32 {
        self.viewport_width
    }

    #[doc = " Horizontal scroll progress as a ratio in `[0.0, 1.0]` (#247)."]
    pub fn progress_x(&self) -> f64 {
        let max = self.max_offset_x();
        if max == 0 {
            0.0
        } else {
            self.offset_x.min(max) as f64 / max as f64
        }
    }

    #[doc = " Scroll left by the given number of columns, clamped to 0 (#247)."]
    pub fn scroll_left(&mut self, amount: usize) {
        self.offset_x = self.offset_x.saturating_sub(amount);
    }

    #[doc = " Scroll right by the given number of columns, clamped to the maximum"]
    #[doc = " horizontal offset (#247)."]
    pub fn scroll_right(&mut self, amount: usize) {
        let max_offset = self.max_offset_x();
        self.offset_x = self.offset_x.saturating_add(amount).min(max_offset);
    }

    #[doc = " Set the active highlight ranges. Replaces any previous highlights."]
    pub fn set_highlights(&mut self, ranges: &[HighlightRange]) {
        self.highlights.clear();
        self.highlights.extend_from_slice(ranges);
        self.current_highlight = if self.highlights.is_empty() {
            None
        } else {
            Some(0)
        };
    }

    #[doc = " Read-only access to the active highlight ranges."]
    pub fn highlights(&self) -> &[HighlightRange] {
        &self.highlights
    }

    #[doc = " Index of the currently focused highlight, if any."]
    pub fn current_highlight(&self) -> Option<usize> {
        self.current_highlight
    }

    #[doc = " Clear all highlights and reset the current index."]
    pub fn clear_highlights(&mut self) {
        self.highlights.clear();
        self.current_highlight = None;
    }

    #[doc = " Advance to the next highlight, scrolling the viewport to show it."]
    #[doc = " Wraps from last to first."]
    pub fn highlight_next(&mut self) {
        if self.highlights.is_empty() {
            return;
        }
        let next = match self.current_highlight {
            Some(i) => (i + 1) % self.highlights.len(),
            None => 0,
        };
        self.current_highlight = Some(next);
        self.scroll_to_current_highlight();
    }

    #[doc = " Move to the previous highlight, scrolling the viewport to show it."]
    #[doc = " Wraps from first to last."]
    pub fn highlight_previous(&mut self) {
        if self.highlights.is_empty() {
            return;
        }
        let next = match self.current_highlight {
            Some(i) => {
                if i == 0 {
                    self.highlights.len() - 1
                } else {
                    i - 1
                }
            }
            None => 0,
        };
        self.current_highlight = Some(next);
        self.scroll_to_current_highlight();
    }

    #[doc = " Scroll the viewport so the currently focused highlight is visible"]
    #[doc = " with one line of context above when possible."]
    pub fn scroll_to_current_highlight(&mut self) {
        let Some(idx) = self.current_highlight else {
            return;
        };
        let Some(range) = self.highlights.get(idx).copied() else {
            return;
        };
        let target = range.start_line;
        let viewport = self.viewport_height as usize;
        let max_offset = self.max_offset();
        if target < self.offset {
            self.offset = target.saturating_sub(1).min(max_offset);
        } else if viewport > 0 && target >= self.offset + viewport {
            let desired = target + 2;
            let new_offset = desired.saturating_sub(viewport);
            self.offset = new_offset.min(max_offset);
        } else if self.offset > max_offset {
            self.offset = max_offset;
        }
    }
}

impl Default for ScrollState {
    fn default() -> Self {
        Self::new()
    }
}

#[doc = " State for a [`crate::Context::split_pane`] /"]
#[doc = " [`crate::Context::vsplit_pane`] container."]
#[derive(Debug, Clone, PartialEq)]
pub struct SplitPaneState {
    #[doc = " Fraction of space given to the first pane. Clamped to"]
    #[doc = " `[min_ratio, 1.0 - min_ratio]`."]
    pub ratio: f64,
    #[doc = " Whether the handle is currently being dragged."]
    pub dragging: bool,
    #[doc = " Minimum fraction allocated to either pane. Default: `0.10`."]
    pub min_ratio: f64,
}

pub(crate) const DEFAULT_SPLIT_MIN_RATIO: f64 = 0.10;

impl SplitPaneState {
    #[doc = " Create split state with the given initial ratio, clamped to"]
    #[doc = " `[DEFAULT_SPLIT_MIN_RATIO, 1.0 - DEFAULT_SPLIT_MIN_RATIO]` (default"]
    #[doc = " `[0.10, 0.90]`)."]
    pub fn new(ratio: f64) -> Self {
        let min_ratio = DEFAULT_SPLIT_MIN_RATIO;
        let clamped = ratio.clamp(min_ratio, 1.0 - min_ratio);
        Self {
            ratio: clamped,
            dragging: false,
            min_ratio,
        }
    }

    #[doc = " Override the minimum ratio for either pane (clamped to `[0.0, 0.49]`)."]
    #[must_use]
    pub fn with_min_ratio(mut self, min: f64) -> Self {
        self.min_ratio = min.clamp(0.0, 0.49);
        self.ratio = self.ratio.clamp(self.min_ratio, 1.0 - self.min_ratio);
        self
    }

    #[doc = " Set the ratio, clamped to `[min_ratio, 1.0 - min_ratio]`."]
    pub fn set_ratio(&mut self, ratio: f64) {
        self.ratio = ratio.clamp(self.min_ratio, 1.0 - self.min_ratio);
    }
}

impl Default for SplitPaneState {
    fn default() -> Self {
        Self::new(0.5)
    }
}

#[doc = " Column specification for [`crate::Context::grid_with()`]."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GridColumn {
    #[doc = " Equal-width column with grow weight 1 (default `grid()` behavior)."]
    Auto,
    #[doc = " Fixed-width column in character cells. Does not grow or shrink."]
    Fixed(u32),
    #[doc = " Flexible column with a custom grow weight. Higher values take"]
    #[doc = " proportionally more space."]
    Grow(u16),
    #[doc = " Column sized as a percentage (1–100) of the grid width."]
    Percent(u8),
}

#[doc = " Response from [`Context::split_pane`](crate::Context::split_pane) and"]
#[doc = " [`Context::vsplit_pane`](crate::Context::vsplit_pane)."]
#[derive(Debug, Clone, Default)]
#[must_use = "SplitPaneResponse contains interaction state — check .ratio, .drag_active, or .hovered"]
pub struct SplitPaneResponse {
    #[doc = " The row/column-level interaction response."]
    pub response: Response,
    #[doc = " Current ratio after this frame's interaction (mirrors `state.ratio`)."]
    pub ratio: f64,
    #[doc = " Whether the handle was actively being dragged this frame."]
    pub drag_active: bool,
}

impl std::ops::Deref for SplitPaneResponse {
    type Target = Response;
    fn deref(&self) -> &Response {
        &self.response
    }
}

#[doc = " Response from [`Context::scrollable_with_gutter`](crate::Context::scrollable_with_gutter)."]
#[derive(Debug, Clone, Default)]
#[must_use = "GutterResponse contains interaction state — check .current_highlight or .hovered"]
pub struct GutterResponse {
    #[doc = " The scrollable region's interaction response."]
    pub response: Response,
    #[doc = " Index of the currently focused highlight, if any."]
    pub current_highlight: Option<usize>,
    #[doc = " Total number of active highlights."]
    pub total_highlights: usize,
}

impl std::ops::Deref for GutterResponse {
    type Target = Response;
    fn deref(&self) -> &Response {
        &self.response
    }
}

#[cfg(test)]
mod scroll_state_progress_tests {
    use super::ScrollState;

    fn scrolled(content_height: u32, viewport_height: u32, offset: usize) -> ScrollState {
        let mut state = ScrollState::new();
        state.set_bounds(content_height, viewport_height);
        state.offset = offset;
        state
    }

    #[test]
    fn progress_ratio_returns_f64_in_unit_range() {
        let top = scrolled(100, 20, 0);
        let ratio: f64 = top.progress_ratio();
        assert_eq!(ratio, 0.0);

        let mid = scrolled(100, 20, 40);
        assert_eq!(mid.progress_ratio(), 0.5);

        let bottom = scrolled(100, 20, 80);
        assert_eq!(bottom.progress_ratio(), 1.0);
    }

    #[test]
    fn progress_ratio_is_zero_when_content_fits_viewport() {
        let fits = scrolled(20, 20, 0);
        assert_eq!(fits.progress_ratio(), 0.0);

        let smaller = scrolled(10, 20, 5);
        assert_eq!(smaller.progress_ratio(), 0.0);
    }

    #[test]
    fn progress_ratio_preserves_f64_precision() {
        let third = scrolled(40, 10, 10);
        let ratio = third.progress_ratio();
        assert!((ratio - 1.0 / 3.0).abs() < 1e-12);
    }
}
