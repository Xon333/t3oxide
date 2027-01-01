use super::*;

const _ASSERT_LAYOUT_NODE_SIZE: () = assert!(std::mem::size_of::<LayoutNode>() <= 336);

const NO_MEMO: u32 = u32::MAX;

#[derive(Debug, Clone)]
pub(crate) struct OverlayLayer {
    pub(crate) node: LayoutNode,
    pub(crate) modal: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NodeKind {
    Text,
    Container(Direction),
    Spacer,
    RawDraw(usize),
}

#[derive(Debug, Clone, Default)]
pub(crate) struct TextNodeData {
    pub(crate) content: Option<String>,
    pub(crate) width: u32,
    pub(crate) cursor_offset: Option<usize>,
    pub(crate) cursor_masked: bool,
    pub(crate) cached_wrap_width: Option<u32>,
    pub(crate) cached_wrapped: Option<Vec<String>>,
    pub(crate) segments: Option<Vec<(String, Style)>>,
    pub(crate) segment_widths: Vec<u32>,
    pub(crate) cached_wrapped_segments: Option<Vec<Vec<(String, Style)>>>,
    pub(crate) link_url: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct LayoutNode {
    pub(crate) kind: NodeKind,
    pub(crate) text_data: Option<Box<TextNodeData>>,
    pub(crate) style: Style,
    pub(crate) grow: u16,
    pub(crate) shrink: bool,
    pub(crate) align: Align,
    pub(crate) align_self: Option<Align>,
    pub(crate) justify: Justify,
    pub(crate) wrap: bool,
    container_flags: u8,
    pub(crate) truncate: bool,
    pub(crate) gap: i32,
    pub(crate) cross_gap: i32,
    pub(crate) flex_basis_raw: u32,
    pub(crate) border: Option<Border>,
    pub(crate) border_sides: BorderSides,
    pub(crate) border_style: Style,
    pub(crate) bg_color: Option<Color>,
    pub(crate) padding: Padding,
    pub(crate) margin: Margin,
    pub(crate) constraints: Constraints,
    pub(crate) title: Option<(String, Style)>,
    pub(crate) children: Vec<LayoutNode>,
    pub(crate) pos: (u32, u32),
    pub(crate) size: (u32, u32),
    pub(crate) is_scrollable: bool,
    pub(crate) scroll_follow_focus: Option<bool>,
    pub(crate) scroll_state_id: u64,
    pub(crate) scroll_offset: u32,
    pub(crate) content_height: u32,
    pub(crate) scroll_offset_x: u32,
    pub(crate) content_width: u32,
    pub(crate) arena_slot: u32,
    pub(crate) focus_id: Option<usize>,
    pub(crate) interaction_id: Option<usize>,
    pub(crate) group_name: Option<std::sync::Arc<str>>,
    pub(crate) overlays: Vec<OverlayLayer>,
    pub(crate) cached_min_width: std::cell::Cell<u32>,
    pub(crate) cached_min_height: std::cell::Cell<u32>,
    pub(crate) cached_min_height_for_width: std::cell::Cell<(u32, u32)>,
}

#[derive(Debug, Clone)]
pub(crate) struct ContainerConfig {
    pub(crate) gap: i32,
    pub(crate) align: Align,
    pub(crate) align_self: Option<Align>,
    pub(crate) justify: Justify,
    pub(crate) border: Option<Border>,
    pub(crate) border_sides: BorderSides,
    pub(crate) border_style: Style,
    pub(crate) bg_color: Option<Color>,
    pub(crate) padding: Padding,
    pub(crate) margin: Margin,
    pub(crate) constraints: Constraints,
    pub(crate) title: Option<(String, Style)>,
    pub(crate) grow: u16,
}

#[inline]
fn text_width(text: &str) -> u32 {
    u32::try_from(crate::cell::display_width(text)).unwrap_or(u32::MAX)
}

impl LayoutNode {
    pub(crate) const NO_BASIS: u32 = u32::MAX;

    const WRAP_CHILDREN: u8 = 1 << 0;
    const CONTENT_BG: u8 = 1 << 1;

    pub(crate) fn wraps_children(&self) -> bool {
        self.container_flags & Self::WRAP_CHILDREN != 0
    }

    pub(crate) fn has_content_background(&self) -> bool {
        self.container_flags & Self::CONTENT_BG != 0
    }

    #[inline]
    pub(crate) fn flex_basis(&self) -> Option<u32> {
        if self.flex_basis_raw == Self::NO_BASIS {
            None
        } else {
            Some(self.flex_basis_raw)
        }
    }

    #[inline]
    pub(crate) fn text_data(&self) -> Option<&TextNodeData> {
        self.text_data.as_deref()
    }

    #[inline]
    pub(crate) fn text_data_mut(&mut self) -> &mut TextNodeData {
        self.text_data
            .as_deref_mut()
            .expect("text_data_mut called on non-text node")
    }

    fn blank(kind: NodeKind) -> Self {
        Self {
            kind,
            text_data: None,
            style: Style::new(),
            grow: 0,
            shrink: false,
            align: Align::Start,
            align_self: None,
            justify: Justify::Start,
            wrap: false,
            container_flags: 0,
            truncate: false,
            gap: 0,
            cross_gap: 0,
            flex_basis_raw: Self::NO_BASIS,
            border: None,
            border_sides: BorderSides::all(),
            border_style: Style::new(),
            bg_color: None,
            padding: Padding::default(),
            margin: Margin::default(),
            constraints: Constraints::default(),
            title: None,
            children: Vec::new(),
            pos: (0, 0),
            size: (0, 0),
            is_scrollable: false,
            scroll_follow_focus: None,
            scroll_state_id: 0,
            scroll_offset: 0,
            content_height: 0,
            scroll_offset_x: 0,
            content_width: 0,
            arena_slot: LayoutArena::NO_SLOT,
            focus_id: None,
            interaction_id: None,
            group_name: None,
            overlays: Vec::new(),
            cached_min_width: std::cell::Cell::new(NO_MEMO),
            cached_min_height: std::cell::Cell::new(NO_MEMO),
            cached_min_height_for_width: std::cell::Cell::new((NO_MEMO, 0)),
        }
    }

    #[cfg(test)]
    pub(crate) fn text(
        content: String,
        style: Style,
        grow: u16,
        align: Align,
        text_meta: (Option<usize>, bool, bool),
        margin: Margin,
        constraints: Constraints,
    ) -> Self {
        Self::text_in(
            Box::default(),
            content,
            style,
            grow,
            align,
            text_meta,
            margin,
            constraints,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "mirrors LayoutNode::text plus the recycled payload box"
    )]
    fn text_in(
        mut data: Box<TextNodeData>,
        content: String,
        style: Style,
        grow: u16,
        align: Align,
        text_meta: (Option<usize>, bool, bool),
        margin: Margin,
        constraints: Constraints,
    ) -> Self {
        let (cursor_offset, wrap, truncate) = text_meta;
        let width = text_width(&content);
        data.content = Some(content);
        data.width = width;
        data.cursor_offset = cursor_offset;
        let mut node = Self::blank(NodeKind::Text);
        node.text_data = Some(data);
        node.style = style;
        node.grow = grow;
        node.align = align;
        node.wrap = wrap;
        node.truncate = truncate;
        node.margin = margin;
        node.constraints = constraints;
        node.size = (width, 1);
        node
    }

    fn rich_text_in(
        mut data: Box<TextNodeData>,
        segments: Vec<(String, Style)>,
        wrap: bool,
        align: Align,
        margin: Margin,
        constraints: Constraints,
    ) -> Self {
        data.segment_widths.clear();
        data.segment_widths
            .extend(segments.iter().map(|(text, _)| text_width(text)));
        let width = data
            .segment_widths
            .iter()
            .fold(0u32, |total, &w| total.saturating_add(w));
        data.segments = Some(segments);
        data.width = width;
        let mut node = Self::blank(NodeKind::Text);
        node.text_data = Some(data);
        node.align = align;
        node.wrap = wrap;
        node.margin = margin;
        node.constraints = constraints;
        node.size = (width, 1);
        node
    }

    pub(crate) fn container(direction: Direction, config: ContainerConfig) -> Self {
        let mut node = Self::blank(NodeKind::Container(direction));
        node.grow = config.grow;
        node.align = config.align;
        node.align_self = config.align_self;
        node.justify = config.justify;
        node.gap = config.gap;
        node.border = config.border;
        node.border_sides = config.border_sides;
        node.border_style = config.border_style;
        node.bg_color = config.bg_color;
        node.padding = config.padding;
        node.margin = config.margin;
        node.constraints = config.constraints;
        node.title = config.title;
        node
    }

    pub(crate) fn raw_draw(
        draw_id: usize,
        constraints: Constraints,
        grow: u16,
        margin: Margin,
        focus_id: Option<usize>,
        interaction_id: Option<usize>,
    ) -> Self {
        let mut node = Self::blank(NodeKind::RawDraw(draw_id));
        node.grow = grow;
        node.margin = margin;
        node.constraints = constraints;
        node.size = (
            constraints.min_width().unwrap_or(0),
            constraints.min_height().unwrap_or(0),
        );
        node.focus_id = focus_id;
        node.interaction_id = interaction_id;
        node
    }

    pub(crate) fn spacer(grow: u16) -> Self {
        let mut node = Self::blank(NodeKind::Spacer);
        node.grow = grow;
        node
    }

    pub(crate) fn border_inset(&self) -> u32 {
        if self.border.is_some() { 1 } else { 0 }
    }

    pub(crate) fn border_left_inset(&self) -> u32 {
        if self.border.is_some() && self.border_sides.left {
            1
        } else {
            0
        }
    }

    pub(crate) fn border_right_inset(&self) -> u32 {
        if self.border.is_some() && self.border_sides.right {
            1
        } else {
            0
        }
    }

    pub(crate) fn border_top_inset(&self) -> u32 {
        if self.border.is_some() && self.border_sides.top {
            1
        } else {
            0
        }
    }

    pub(crate) fn border_bottom_inset(&self) -> u32 {
        if self.border.is_some() && self.border_sides.bottom {
            1
        } else {
            0
        }
    }

    pub(crate) fn frame_horizontal(&self) -> u32 {
        self.padding
            .left
            .saturating_add(self.padding.right)
            .saturating_add(self.border_left_inset())
            .saturating_add(self.border_right_inset())
    }

    pub(crate) fn frame_vertical(&self) -> u32 {
        self.padding
            .top
            .saturating_add(self.padding.bottom)
            .saturating_add(self.border_top_inset())
            .saturating_add(self.border_bottom_inset())
    }

    #[inline]
    pub(crate) fn margin_horizontal(&self) -> u32 {
        self.margin.left.saturating_add(self.margin.right)
    }

    #[inline]
    pub(crate) fn margin_vertical(&self) -> u32 {
        self.margin.top.saturating_add(self.margin.bottom)
    }

    pub(crate) fn min_width(&self) -> u32 {
        let cached = self.cached_min_width.get();
        if cached != NO_MEMO {
            return cached;
        }
        let width = self.min_width_uncached();
        self.cached_min_width.set(width);
        width
    }

    pub(crate) fn min_width_for_parent(&self, parent_width: u32) -> u32 {
        let width = match self.constraints.width {
            WidthSpec::Pct(percent) => u64::from(parent_width) * u64::from(percent.min(100)) / 100,
            WidthSpec::Ratio(_, 0) => u64::from(parent_width),
            WidthSpec::Ratio(num, den) => u64::from(parent_width) * u64::from(num) / u64::from(den),
            _ => return self.min_width(),
        };
        u32::try_from(width)
            .unwrap_or(u32::MAX)
            .saturating_add(self.margin_horizontal())
    }

    pub(crate) fn column_outer_width(&self, parent_width: u32, align: Align) -> u32 {
        match self.constraints.width {
            WidthSpec::Pct(_) | WidthSpec::Ratio(_, _) => self.min_width_for_parent(parent_width),
            _ if self.align_self.unwrap_or(align) == Align::Start => parent_width,
            _ => self.min_width().min(parent_width),
        }
    }

    fn min_width_uncached(&self) -> u32 {
        let width = match self.kind {
            NodeKind::Text => self.size.0,
            NodeKind::Spacer | NodeKind::RawDraw(_) => 0,
            NodeKind::Container(Direction::Row) => {
                let gaps: i64 = if self.children.is_empty() {
                    0
                } else {
                    (self.children.len() as i64 - 1) * self.gap as i64
                };
                let children_width = self.children.iter().fold(0u64, |total, child| {
                    total.saturating_add(u64::from(child.min_width()))
                });
                (i128::from(children_width) + i128::from(gaps))
                    .clamp(0, i128::from(u32::MAX))
                    .try_into()
                    .unwrap_or(u32::MAX)
                    .saturating_add(self.frame_horizontal())
            }
            NodeKind::Container(Direction::Column) => self
                .children
                .iter()
                .map(|c| c.min_width())
                .max()
                .unwrap_or(0)
                .saturating_add(self.frame_horizontal()),
        };

        let width = width.max(self.constraints.min_width().unwrap_or(0));
        let width = match self.constraints.max_width() {
            Some(max_w) => width.min(max_w),
            None => width,
        };
        width.saturating_add(self.margin_horizontal())
    }

    #[inline]
    pub(crate) fn invalidate_size_cache(&self) {
        self.cached_min_width.set(NO_MEMO);
        self.cached_min_height.set(NO_MEMO);
        self.cached_min_height_for_width.set((NO_MEMO, 0));
    }

    pub(crate) fn min_height(&self) -> u32 {
        let cached = self.cached_min_height.get();
        if cached != NO_MEMO {
            return cached;
        }
        let height = self.min_height_uncached();
        self.cached_min_height.set(height);
        height
    }

    fn min_height_uncached(&self) -> u32 {
        let height = match self.kind {
            NodeKind::Text => 1,
            NodeKind::Spacer | NodeKind::RawDraw(_) => 0,
            NodeKind::Container(Direction::Row) => self
                .children
                .iter()
                .map(|c| c.min_height())
                .max()
                .unwrap_or(0)
                .saturating_add(self.frame_vertical()),
            NodeKind::Container(Direction::Column) => {
                let gaps: i64 = if self.children.is_empty() {
                    0
                } else {
                    (self.children.len() as i64 - 1) * self.gap as i64
                };
                let children_height = self.children.iter().fold(0u64, |total, child| {
                    total.saturating_add(u64::from(child.min_height()))
                });
                (i128::from(children_height) + i128::from(gaps))
                    .clamp(0, i128::from(u32::MAX))
                    .try_into()
                    .unwrap_or(u32::MAX)
                    .saturating_add(self.frame_vertical())
            }
        };

        self.constrain_outer_height(height)
    }

    fn constrain_outer_height(&self, height: u32) -> u32 {
        height
            .clamp(
                self.constraints.min_height().unwrap_or(0),
                self.constraints.max_height().unwrap_or(u32::MAX),
            )
            .saturating_add(self.margin_vertical())
    }

    pub(crate) fn ensure_wrapped_for_width(&mut self, available_width: u32) -> u32 {
        let td = self.text_data_mut();
        if td.cached_wrap_width == Some(available_width) {
            if let Some(ref segs) = td.cached_wrapped_segments {
                return segs.len().max(1) as u32;
            }
            if let Some(ref lines) = td.cached_wrapped {
                return lines.len().max(1) as u32;
            }
        }

        if let Some(ref segs) = td.segments {
            let wrapped = wrap_segments(segs, available_width);
            let line_count = wrapped.len().max(1) as u32;
            td.cached_wrap_width = Some(available_width);
            td.cached_wrapped_segments = Some(wrapped);
            td.cached_wrapped = None;
            line_count
        } else {
            let text = td.content.as_deref().unwrap_or("");
            let lines = wrap_lines(text, available_width);
            let line_count = lines.len().max(1) as u32;
            td.cached_wrap_width = Some(available_width);
            td.cached_wrapped = Some(lines);
            td.cached_wrapped_segments = None;
            line_count
        }
    }

    pub(crate) fn min_height_for_width(&mut self, available_width: u32) -> u32 {
        let width = available_width
            .saturating_sub(self.margin_horizontal())
            .clamp(
                self.constraints.min_width().unwrap_or(0),
                self.constraints.max_width().unwrap_or(u32::MAX),
            );
        if matches!(self.kind, NodeKind::Text) && self.wrap {
            let lines = self.ensure_wrapped_for_width(width);
            return self.constrain_outer_height(lines);
        }
        let (memo_width, memo_height) = self.cached_min_height_for_width.get();
        if memo_width != NO_MEMO && memo_width == available_width {
            return memo_height;
        }
        let inner_width = width.saturating_sub(self.frame_horizontal());
        let content_height = match self.kind {
            NodeKind::Container(Direction::Column) => {
                let mut total = 0u64;
                for child in &mut self.children {
                    let width = child.column_outer_width(inner_width, self.align);
                    total = total.saturating_add(u64::from(child.min_height_for_width(width)));
                }
                let gaps = self.children.len().saturating_sub(1) as i128 * i128::from(self.gap);
                (i128::from(total) + gaps).clamp(0, i128::from(u32::MAX)) as u32
            }
            NodeKind::Container(Direction::Row) if self.wraps_children() => {
                let ranges = super::flexbox::row_ranges(&self.children, inner_width, self.gap);
                let mut total = 0u64;
                for &(start, end) in &ranges {
                    total = total.saturating_add(u64::from(super::flexbox::row_line_height(
                        &mut self.children[start..end],
                        inner_width,
                        self.gap,
                    )));
                }
                let gaps = ranges.len().saturating_sub(1) as i128 * i128::from(self.cross_gap);
                (i128::from(total) + gaps).clamp(0, i128::from(u32::MAX)) as u32
            }
            NodeKind::Container(Direction::Row) => {
                let width = if self.is_scrollable {
                    self.min_width()
                        .saturating_sub(self.margin_horizontal())
                        .saturating_sub(self.frame_horizontal())
                        .max(inner_width)
                } else {
                    inner_width
                };
                super::flexbox::row_line_height(&mut self.children, width, self.gap)
            }
            _ => return self.min_height(),
        };
        let height =
            self.constrain_outer_height(content_height.saturating_add(self.frame_vertical()));
        self.cached_min_height_for_width
            .set((available_width, height));
        height
    }
}

pub(crate) fn wrap_lines(text: &str, max_width: u32) -> Vec<String> {
    if text.is_empty() {
        return vec![String::new()];
    }
    if max_width == 0 {
        return text
            .split('\n')
            .map(|p| p.strip_suffix('\r').unwrap_or(p).to_string())
            .collect();
    }

    fn split_long_word(
        text: &str,
        word_start: usize,
        word_end: usize,
        max_width: u32,
        out: &mut Vec<((usize, usize), u32)>,
    ) {
        out.clear();
        let slice = &text[word_start..word_end];
        let mut chunk_start = word_start;
        let mut chunk_end = word_start;
        let mut chunk_width: u32 = 0;

        for (rel_i, g) in slice.grapheme_indices(true) {
            let abs_i = word_start + rel_i;
            let ch_width = crate::cell::display_width(g) as u32;
            let ch_len = g.len();

            if chunk_end == chunk_start {
                if ch_width > max_width {
                    out.push(((abs_i, abs_i + ch_len), ch_width));
                    chunk_start = abs_i + ch_len;
                    chunk_end = abs_i + ch_len;
                    chunk_width = 0;
                } else {
                    chunk_start = abs_i;
                    chunk_end = abs_i + ch_len;
                    chunk_width = ch_width;
                }
                continue;
            }

            if chunk_width.saturating_add(ch_width) > max_width {
                out.push(((chunk_start, chunk_end), chunk_width));
                if ch_width > max_width {
                    out.push(((abs_i, abs_i + ch_len), ch_width));
                    chunk_start = abs_i + ch_len;
                    chunk_end = abs_i + ch_len;
                    chunk_width = 0;
                } else {
                    chunk_start = abs_i;
                    chunk_end = abs_i + ch_len;
                    chunk_width = ch_width;
                }
            } else {
                chunk_end = abs_i + ch_len;
                chunk_width = chunk_width.saturating_add(ch_width);
            }
        }

        if chunk_end > chunk_start {
            out.push(((chunk_start, chunk_end), chunk_width));
        }
    }

    fn flush_line(
        text: &str,
        lines: &mut Vec<String>,
        current_line_words: &mut Vec<(usize, usize)>,
    ) {
        if current_line_words.is_empty() {
            return;
        }
        let n = current_line_words.len();
        let mut total_bytes = n - 1;
        for &(start, end) in current_line_words.iter() {
            total_bytes += end - start;
        }
        let mut s = String::with_capacity(total_bytes);
        for (i, &(start, end)) in current_line_words.iter().enumerate() {
            if i > 0 {
                s.push(' ');
            }
            s.push_str(&text[start..end]);
        }
        lines.push(s);
        current_line_words.clear();
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "wrap kernel threads line buffers and running widths without allocation"
    )]
    fn append_fitting_word(
        text: &str,
        lines: &mut Vec<String>,
        current_line_words: &mut Vec<(usize, usize)>,
        current_width: &mut u32,
        word_start: usize,
        word_end: usize,
        word_width: u32,
        max_width: u32,
    ) {
        if current_line_words.is_empty() {
            current_line_words.push((word_start, word_end));
            *current_width = word_width;
        } else if current_width.saturating_add(1).saturating_add(word_width) <= max_width {
            current_line_words.push((word_start, word_end));
            *current_width = current_width.saturating_add(1).saturating_add(word_width);
        } else {
            flush_line(text, lines, current_line_words);
            current_line_words.push((word_start, word_end));
            *current_width = word_width;
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "wrap kernel threads line buffers and running widths without allocation"
    )]
    fn push_word(
        text: &str,
        lines: &mut Vec<String>,
        current_line_words: &mut Vec<(usize, usize)>,
        current_width: &mut u32,
        chunk_buf: &mut Vec<((usize, usize), u32)>,
        word_start: usize,
        word_end: usize,
        word_width: u32,
        max_width: u32,
    ) {
        if word_start == word_end {
            return;
        }
        if word_width > max_width {
            split_long_word(text, word_start, word_end, max_width, chunk_buf);
            for &((cs, ce), cw) in chunk_buf.iter() {
                append_fitting_word(
                    text,
                    lines,
                    current_line_words,
                    current_width,
                    cs,
                    ce,
                    cw,
                    max_width,
                );
            }
            return;
        }
        append_fitting_word(
            text,
            lines,
            current_line_words,
            current_width,
            word_start,
            word_end,
            word_width,
            max_width,
        );
    }

    let mut lines: Vec<String> = Vec::new();
    let mut chunk_buf: Vec<((usize, usize), u32)> = Vec::new();

    for raw_paragraph in text.split('\n') {
        let paragraph = raw_paragraph.strip_suffix('\r').unwrap_or(raw_paragraph);
        let lines_before = lines.len();

        let mut current_line_words: Vec<(usize, usize)> = Vec::new();
        let mut current_width: u32 = 0;
        let mut word_start: usize = 0;
        let mut word_width: u32 = 0;

        for (i, g) in paragraph.grapheme_indices(true) {
            if g == " " {
                push_word(
                    paragraph,
                    &mut lines,
                    &mut current_line_words,
                    &mut current_width,
                    &mut chunk_buf,
                    word_start,
                    i,
                    word_width,
                    max_width,
                );
                word_start = i + 1;
                word_width = 0;
                continue;
            }
            word_width = word_width
                .saturating_add(u32::try_from(crate::cell::display_width(g)).unwrap_or(u32::MAX));
        }

        push_word(
            paragraph,
            &mut lines,
            &mut current_line_words,
            &mut current_width,
            &mut chunk_buf,
            word_start,
            paragraph.len(),
            word_width,
            max_width,
        );

        flush_line(paragraph, &mut lines, &mut current_line_words);

        if lines.len() == lines_before {
            lines.push(String::new());
        }
    }

    lines
}

fn split_segments_on_newline(segments: &[(String, Style)]) -> Vec<Vec<(String, Style)>> {
    let mut groups: Vec<Vec<(String, Style)>> = Vec::new();
    let mut cur: Vec<(String, Style)> = Vec::new();
    for (text, style) in segments {
        let pieces: Vec<&str> = text.split('\n').collect();
        let last_idx = pieces.len() - 1;
        for (idx, piece) in pieces.iter().enumerate() {
            let piece = piece.strip_suffix('\r').unwrap_or(piece);
            if !piece.is_empty() {
                cur.push((piece.to_string(), *style));
            }
            if idx < last_idx {
                groups.push(std::mem::take(&mut cur));
            }
        }
    }
    groups.push(cur);
    groups
}

pub(crate) fn wrap_segments(
    segments: &[(String, Style)],
    max_width: u32,
) -> Vec<Vec<(String, Style)>> {
    if max_width == 0 || segments.is_empty() {
        return vec![vec![]];
    }
    if !segments.iter().any(|(seg_text, _)| !seg_text.is_empty()) {
        return vec![vec![]];
    }

    if !segments.iter().any(|(seg_text, _)| seg_text.contains('\n')) {
        return wrap_segments_paragraph(segments, max_width);
    }

    let mut lines: Vec<Vec<(String, Style)>> = Vec::new();
    for group in split_segments_on_newline(segments) {
        lines.extend(wrap_segments_paragraph(&group, max_width));
    }
    if lines.is_empty() {
        vec![vec![]]
    } else {
        lines
    }
}

#[doc = " Word-wrap a single newline-free styled-segment paragraph to `max_width`."]
pub fn wrap_segments_paragraph<T: Copy + PartialEq>(
    segments: &[(String, T)],
    max_width: u32,
) -> Vec<Vec<(String, T)>> {
    if max_width == 0 || segments.is_empty() {
        return vec![vec![]];
    }

    if !segments.iter().any(|(seg_text, _)| !seg_text.is_empty()) {
        return vec![vec![]];
    }

    fn advance_past_empty<T>(segments: &[(String, T)], cur_seg: &mut usize, cur_off: &mut usize) {
        while *cur_seg < segments.len() && *cur_off >= segments[*cur_seg].0.len() {
            *cur_seg += 1;
            *cur_off = 0;
        }
    }

    let mut lines: Vec<Vec<(String, T)>> = Vec::new();

    let mut cur_seg: usize = 0;
    let mut cur_off: usize = 0;
    advance_past_empty(segments, &mut cur_seg, &mut cur_off);

    let scratch_hint = segments.len().min(16);
    let mut line_segs: Vec<(String, T)> = Vec::with_capacity(scratch_hint);

    while cur_seg < segments.len() {
        if !lines.is_empty() {
            loop {
                advance_past_empty(segments, &mut cur_seg, &mut cur_off);
                if cur_seg >= segments.len() {
                    break;
                }
                let s = segments[cur_seg].0.as_str();
                let g = s[cur_off..]
                    .graphemes(true)
                    .next()
                    .expect("advance_past_empty guarantees cur_off < s.len() with a valid cluster");
                if g == " " {
                    cur_off += 1;
                    continue;
                }
                break;
            }
            if cur_seg >= segments.len() {
                break;
            }
        }

        debug_assert!(line_segs.is_empty());
        let mut line_width: u32 = 0;
        let mut last_space_break: Option<(usize, usize, u32, usize, usize)> = None;

        loop {
            advance_past_empty(segments, &mut cur_seg, &mut cur_off);
            if cur_seg >= segments.len() {
                break;
            }
            let s = segments[cur_seg].0.as_str();
            let style = segments[cur_seg].1;
            let g = s[cur_off..]
                .graphemes(true)
                .next()
                .expect("advance_past_empty guarantees cur_off < s.len() with a valid cluster");
            let ch_len = g.len();
            let ch_width = crate::cell::display_width(g) as u32;

            if line_width + ch_width > max_width && line_width > 0 {
                if g == " " {
                    cur_off += ch_len;
                    break;
                }
                if let Some((segs_len, last_byte_len, _w, sp_seg, sp_off)) = last_space_break {
                    line_segs.truncate(segs_len);
                    if let Some(last) = line_segs.last_mut() {
                        last.0.truncate(last_byte_len);
                    }
                    cur_seg = sp_seg;
                    cur_off = sp_off + 1;
                }
                break;
            }

            if g == " " {
                let segs_len = line_segs.len();
                let last_byte_len = line_segs.last().map(|(text, _)| text.len()).unwrap_or(0);
                last_space_break = Some((segs_len, last_byte_len, line_width, cur_seg, cur_off));
            }

            let segment_remaining = segments[cur_seg].0.len().saturating_sub(cur_off);
            let cap = segment_remaining
                .min((max_width as usize).saturating_mul(4))
                .max(1);
            if let Some(last) = line_segs.last_mut() {
                if last.1 == style {
                    last.0.push_str(g);
                } else {
                    let mut nw = String::with_capacity(cap);
                    nw.push_str(g);
                    line_segs.push((nw, style));
                }
            } else {
                let mut nw = String::with_capacity(cap);
                nw.push_str(g);
                line_segs.push((nw, style));
            }
            line_width = line_width.saturating_add(ch_width);
            cur_off += ch_len;
        }

        let cascade = if let Some(last) = line_segs.last_mut() {
            let trimmed_len = last.0.trim_end().len();
            if trimmed_len == 0 {
                true
            } else {
                last.0.truncate(trimmed_len);
                false
            }
        } else {
            false
        };
        if cascade {
            line_segs.pop();
            if let Some(last) = line_segs.last_mut() {
                let trimmed_len = last.0.trim_end().len();
                if trimmed_len == 0 {
                    line_segs.pop();
                } else {
                    last.0.truncate(trimmed_len);
                }
            }
        }

        let line = std::mem::replace(&mut line_segs, Vec::with_capacity(scratch_hint));
        lines.push(line);
    }

    if lines.is_empty() {
        vec![vec![]]
    } else {
        lines
    }
}

pub(crate) const MAX_LAYOUT_DEPTH: usize = 512;

#[derive(Debug, Default)]
pub(crate) struct LayoutArena {
    child_vecs: Vec<Vec<LayoutNode>>,
    used_slots: usize,
    #[expect(
        clippy::vec_box,
        reason = "the boxes are the recycled allocations a LayoutNode holds"
    )]
    text_pool: Vec<Box<TextNodeData>>,
    used_text: usize,
    overlays: Vec<OverlayLayer>,
    strings: StringPool,
    oversized_frames: u32,
}

impl LayoutArena {
    pub(crate) const NO_SLOT: u32 = u32::MAX;

    pub(crate) const TRIM_AFTER_FRAMES: u32 = 120;

    const SLACK: usize = 64;

    fn attach_children(&mut self, node: &mut LayoutNode) {
        let slot = self.used_slots;
        let Ok(slot_id) = u32::try_from(slot) else {
            return;
        };
        if slot_id == Self::NO_SLOT {
            return;
        }
        self.used_slots += 1;
        node.arena_slot = slot_id;
        match self.child_vecs.get_mut(slot) {
            Some(children) => node.children = std::mem::take(children),
            None => self.child_vecs.push(Vec::new()),
        }
    }

    pub(crate) fn take_strings(&mut self) -> StringPool {
        std::mem::take(&mut self.strings)
    }

    pub(crate) fn restore_strings(&mut self, strings: StringPool) {
        self.strings = strings;
    }

    fn take_text(&mut self) -> Box<TextNodeData> {
        self.used_text += 1;
        self.text_pool.pop().unwrap_or_default()
    }

    pub(crate) fn recycle(&mut self, mut root: LayoutNode) {
        let trim = self.oversized_frames >= Self::TRIM_AFTER_FRAMES;
        let mut overlays = std::mem::take(&mut root.overlays);
        let mut used_nodes = overlays.len();
        for layer in &mut overlays {
            used_nodes = used_nodes.saturating_add(self.harvest(&mut layer.node, trim));
        }
        overlays.clear();
        self.overlays = overlays;
        used_nodes = used_nodes.saturating_add(self.harvest(&mut root, trim));

        if trim {
            self.child_vecs.truncate(self.used_slots);
            self.child_vecs.shrink_to(self.used_slots.saturating_mul(2));
            self.text_pool.truncate(self.used_text);
            self.text_pool.shrink_to(self.used_text.saturating_mul(2));
            self.oversized_frames = 0;
        } else {
            let retained_nodes = self.child_vecs.iter().fold(0usize, |total, children| {
                total.saturating_add(children.capacity())
            });
            let oversized = self.child_vecs.len() > self.used_slots.saturating_mul(2) + Self::SLACK
                || self.text_pool.len() > self.used_text.saturating_mul(2) + Self::SLACK
                || retained_nodes > used_nodes.saturating_mul(4) + Self::SLACK;
            self.oversized_frames = if oversized {
                self.oversized_frames.saturating_add(1)
            } else {
                0
            };
        }
        self.used_slots = 0;
        self.used_text = 0;
    }

    #[cfg(test)]
    pub(crate) fn retained(&self) -> (usize, usize, usize) {
        let capacity = self
            .child_vecs
            .iter()
            .map(|children| children.capacity())
            .sum();
        (self.child_vecs.len(), self.text_pool.len(), capacity)
    }

    fn harvest(&mut self, node: &mut LayoutNode, trim: bool) -> usize {
        if let Some((title, _)) = node.title.take() {
            self.strings.put(title);
        }
        if let Some(mut data) = node.text_data.take() {
            if let Some(content) = data.content.take() {
                self.strings.put(content);
            }
            if let Some(url) = data.link_url.take() {
                self.strings.put(url);
            }
            if let Some(segments) = data.segments.take() {
                for (text, _) in segments {
                    self.strings.put(text);
                }
            }
            let mut segment_widths = std::mem::take(&mut data.segment_widths);
            segment_widths.clear();
            if trim && segment_widths.capacity() > Self::SLACK {
                segment_widths = Vec::new();
            }
            *data = TextNodeData::default();
            data.segment_widths = segment_widths;
            self.text_pool.push(data);
        }
        let mut count = node.children.len();
        for child in &mut node.children {
            count = count.saturating_add(self.harvest(child, trim));
        }
        let slot = node.arena_slot as usize;
        if let Some(entry) = self.child_vecs.get_mut(slot)
            && entry.capacity() == 0
        {
            let len = node.children.len();
            let mut children = std::mem::take(&mut node.children);
            children.clear();
            if trim && children.capacity() > len.saturating_mul(4).max(Self::SLACK) {
                children.shrink_to(len.saturating_mul(2));
            }
            *entry = children;
        }
        count
    }
}

pub(crate) fn build_tree(commands: &mut Vec<Command>) -> LayoutNode {
    build_tree_in(commands, &mut LayoutArena::default())
}

pub(crate) fn build_tree_in(commands: &mut Vec<Command>, arena: &mut LayoutArena) -> LayoutNode {
    arena.used_slots = 0;
    arena.used_text = 0;
    let mut root = LayoutNode::container(Direction::Column, default_container_config());
    arena.attach_children(&mut root);
    let mut overlays = std::mem::take(&mut arena.overlays);
    overlays.clear();
    let mut iter = commands.drain(..);
    build_children(&mut root, &mut iter, &mut overlays, arena, false, 0);
    root.overlays = overlays;
    root
}

pub(crate) fn default_container_config() -> ContainerConfig {
    ContainerConfig {
        gap: 0,
        align: Align::Start,
        align_self: None,
        justify: Justify::Start,
        border: None,
        border_sides: BorderSides::all(),
        border_style: Style::new(),
        bg_color: None,
        padding: Padding::default(),
        margin: Margin::default(),
        constraints: Constraints::default(),
        title: None,
        grow: 0,
    }
}

fn build_children(
    parent: &mut LayoutNode,
    commands: &mut std::vec::Drain<'_, Command>,
    overlays: &mut Vec<OverlayLayer>,
    arena: &mut LayoutArena,
    stop_on_end_overlay: bool,
    depth: usize,
) {
    if depth > MAX_LAYOUT_DEPTH {
        panic!(
            "layout tree depth exceeds {MAX_LAYOUT_DEPTH}: \
             check for recursive container nesting"
        );
    }
    let mut pending_focus_id: Option<usize> = None;
    let mut pending_interaction_id: Option<usize> = None;
    let mut pending_shrink: bool = false;
    let mut pending_wrap: Option<i32> = None;
    let mut pending_basis: Option<u32> = None;
    let mut pending_content_bg = false;
    while let Some(command) = commands.next() {
        match command {
            Command::FocusMarker(id) => pending_focus_id = Some(id),
            Command::InteractionMarker(id) => pending_interaction_id = Some(id),
            Command::ShrinkMarker => pending_shrink = true,
            Command::WrapMarker(cross_gap) => pending_wrap = Some(cross_gap),
            Command::BasisMarker(basis) => pending_basis = Some(basis),
            Command::ContentBackgroundMarker => pending_content_bg = true,
            Command::Text {
                content,
                cursor_offset,
                cursor_masked,
                style,
                grow,
                align,
                wrap,
                truncate,
                margin,
                constraints,
            } => {
                let mut node = LayoutNode::text_in(
                    arena.take_text(),
                    content,
                    style,
                    grow,
                    align,
                    (cursor_offset, wrap, truncate),
                    margin,
                    constraints,
                );
                node.text_data_mut().cursor_masked = cursor_masked;
                node.focus_id = pending_focus_id.take();
                node.interaction_id = pending_interaction_id.take();
                parent.children.push(node);
            }
            Command::RichText {
                segments,
                wrap,
                align,
                margin,
                constraints,
            } => {
                let mut node = LayoutNode::rich_text_in(
                    arena.take_text(),
                    segments,
                    wrap,
                    align,
                    margin,
                    constraints,
                );
                node.focus_id = pending_focus_id.take();
                node.interaction_id = pending_interaction_id.take();
                parent.children.push(node);
            }
            Command::Link {
                text,
                url,
                style,
                wrap,
                margin,
                constraints,
            } => {
                let mut node = LayoutNode::text_in(
                    arena.take_text(),
                    text,
                    style,
                    0,
                    Align::Start,
                    (None, wrap, false),
                    margin,
                    constraints,
                );
                node.text_data_mut().link_url = Some(url);
                node.focus_id = pending_focus_id.take();
                node.interaction_id = pending_interaction_id.take();
                parent.children.push(node);
            }
            Command::BeginContainer(args) => {
                let BeginContainerArgs {
                    direction,
                    gap,
                    align,
                    align_self,
                    justify,
                    border,
                    border_sides,
                    border_style,
                    bg_color,
                    padding,
                    margin,
                    constraints,
                    title,
                    grow,
                    group_name,
                } = args;
                let mut node = LayoutNode::container(
                    direction,
                    ContainerConfig {
                        gap,
                        align,
                        align_self,
                        justify,
                        border,
                        border_sides,
                        border_style,
                        bg_color,
                        padding,
                        margin,
                        constraints,
                        title: title.map(|title| *title),
                        grow,
                    },
                );
                node.focus_id = pending_focus_id.take();
                node.interaction_id = pending_interaction_id.take();
                node.group_name = group_name;
                if std::mem::take(&mut pending_content_bg) {
                    node.container_flags |= LayoutNode::CONTENT_BG;
                }
                if pending_shrink {
                    node.shrink = true;
                    pending_shrink = false;
                }
                if let Some(cross_gap) = pending_wrap.take() {
                    node.container_flags |= LayoutNode::WRAP_CHILDREN;
                    node.cross_gap = cross_gap;
                }
                if let Some(basis) = pending_basis.take() {
                    node.flex_basis_raw = basis;
                }
                arena.attach_children(&mut node);
                build_children(&mut node, commands, overlays, arena, false, depth + 1);
                parent.children.push(node);
            }
            Command::BeginScrollable(args) => {
                let BeginScrollableArgs {
                    grow,
                    direction,
                    border,
                    border_sides,
                    border_style,
                    bg_color,
                    align,
                    align_self,
                    justify,
                    gap,
                    padding,
                    margin,
                    constraints,
                    title,
                    scroll_offset,
                    scroll_offset_x,
                    scroll_follow_focus,
                    scroll_state_id,
                    group_name,
                } = args;
                let mut node = LayoutNode::container(
                    direction,
                    ContainerConfig {
                        gap,
                        align,
                        align_self,
                        justify,
                        border,
                        border_sides,
                        border_style,
                        bg_color,
                        padding,
                        margin,
                        constraints,
                        title: title.map(|title| *title),
                        grow,
                    },
                );
                node.is_scrollable = true;
                node.scroll_follow_focus = scroll_follow_focus;
                node.scroll_state_id = scroll_state_id;
                match direction {
                    Direction::Column => node.scroll_offset = scroll_offset,
                    Direction::Row => node.scroll_offset_x = scroll_offset_x,
                }
                node.focus_id = pending_focus_id.take();
                node.interaction_id = pending_interaction_id.take();
                node.group_name = group_name;
                if std::mem::take(&mut pending_content_bg) {
                    node.container_flags |= LayoutNode::CONTENT_BG;
                }
                if pending_shrink {
                    node.shrink = true;
                    pending_shrink = false;
                }
                if let Some(cross_gap) = pending_wrap.take() {
                    node.container_flags |= LayoutNode::WRAP_CHILDREN;
                    node.cross_gap = cross_gap;
                }
                if let Some(basis) = pending_basis.take() {
                    node.flex_basis_raw = basis;
                }
                arena.attach_children(&mut node);
                build_children(&mut node, commands, overlays, arena, false, depth + 1);
                parent.children.push(node);
            }
            Command::BeginOverlay { modal } => {
                let mut overlay_node =
                    LayoutNode::container(Direction::Column, default_container_config());
                arena.attach_children(&mut overlay_node);
                overlay_node.interaction_id = pending_interaction_id.take();
                let slot = overlays.len();
                overlays.push(OverlayLayer {
                    node: LayoutNode::container(Direction::Column, default_container_config()),
                    modal,
                });
                build_children(
                    &mut overlay_node,
                    commands,
                    overlays,
                    arena,
                    true,
                    depth + 1,
                );
                overlays[slot].node = overlay_node;
            }
            Command::Spacer { grow } => parent.children.push(LayoutNode::spacer(grow)),
            Command::RawDraw {
                draw_id,
                constraints,
                grow,
                margin,
            } => {
                let node = LayoutNode::raw_draw(
                    draw_id,
                    constraints,
                    grow,
                    margin,
                    pending_focus_id.take(),
                    pending_interaction_id.take(),
                );
                parent.children.push(node);
            }
            Command::EndContainer => return,
            Command::EndOverlay => {
                if stop_on_end_overlay {
                    return;
                }
            }
        }
    }
}
