use super::*;

#[inline]
fn saturating_gap(value: u32) -> i32 {
    value.min(i32::MAX as u32) as i32
}

#[inline]
fn saturating_overlap(overlap: u32) -> i32 {
    -saturating_gap(overlap)
}

#[doc = " Fluent builder for configuring containers before calling `.col()` or `.row()`."]
#[must_use = "ContainerBuilder does nothing until .col(), .row(), .line(), or .draw() is called"]
pub struct ContainerBuilder<'a> {
    pub(crate) ctx: &'a mut Context,
    pub(crate) gap: i32,
    pub(crate) row_gap: Option<u32>,
    pub(crate) col_gap: Option<u32>,
    pub(crate) align: Align,
    pub(crate) align_self_value: Option<Align>,
    pub(crate) justify: Justify,
    pub(crate) border: Option<Border>,
    pub(crate) border_sides: BorderSides,
    pub(crate) border_style: Style,
    pub(crate) bg: Option<Color>,
    pub(crate) content_bg: bool,
    pub(crate) text_color: Option<Color>,
    pub(crate) dark_bg: Option<Color>,
    pub(crate) dark_border_style: Option<Style>,
    pub(crate) group_hover_bg: Option<Color>,
    pub(crate) group_hover_border_style: Option<Style>,
    pub(crate) group_name: Option<std::sync::Arc<str>>,
    pub(crate) padding: Padding,
    pub(crate) margin: Margin,
    pub(crate) constraints: Constraints,
    pub(crate) title: Option<(String, Style)>,
    pub(crate) grow: u16,
    pub(crate) shrink_flag: bool,
    pub(crate) wrap_flag: bool,
    pub(crate) basis: Option<u32>,
    pub(crate) scroll_offset: Option<u32>,
    pub(crate) scroll_offset_x: Option<u32>,
    pub(crate) scroll_follow_focus: Option<bool>,
    pub(crate) scroll_state_id: u64,
    pub(crate) theme_override: Option<Theme>,
    pub(crate) pointer_flags: u8,
    pub(crate) pointer_shape: Option<crate::PointerShape>,
    pub(crate) state_styles: StateStyles,
}

#[derive(Debug, Clone, Copy)]
struct CanvasPixel {
    bits: u32,
    color: Color,
}

#[derive(Debug, Clone)]
struct CanvasLabel {
    x: usize,
    y: usize,
    text: String,
    color: Color,
}

#[derive(Debug, Clone)]
struct CanvasLayer {
    grid: Vec<CanvasPixel>,
    labels: Vec<CanvasLabel>,
}

#[doc = " A rejected Canvas backing-storage request."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasError {
    #[doc = " The requested cell dimensions exceed the canvas geometry budget."]
    GeometryBudgetExceeded,
    #[doc = " The requested layer exceeds the layer count or aggregate cell budget."]
    LayerBudgetExceeded,
    #[doc = " The requested label exceeds the text byte or label count budget."]
    LabelBudgetExceeded,
    #[doc = " The allocator rejected a bounded backing-storage request."]
    AllocationFailed,
}

impl std::fmt::Display for CanvasError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::GeometryBudgetExceeded => "canvas geometry exceeds the cell budget",
            Self::LayerBudgetExceeded => "canvas layers exceed the layer budget",
            Self::LabelBudgetExceeded => "canvas labels exceed the text budget",
            Self::AllocationFailed => "canvas backing-storage allocation failed",
        })
    }
}

impl std::error::Error for CanvasError {}

#[doc = " Drawing context for the canvas widget, with bounded backing storage."]
pub struct CanvasContext {
    layers: Vec<CanvasLayer>,
    active_layers: usize,
    label_bytes: usize,
    cols: usize,
    rows: usize,
    px_w: usize,
    px_h: usize,
    current_color: Color,
    scratch_pixels: Vec<CanvasPixel>,
    scratch_labels: Vec<Option<(String, Color)>>,
}

#[inline]
fn isqrt_i64(n: i64) -> isize {
    u64::try_from(n).map_or(0, |value| value.isqrt() as isize)
}

impl CanvasContext {
    #[doc = " Maximum cells in a single layer, or in either dimension (262,144)."]
    #[doc = " Each cell represents eight pixels, for at most 2,097,152 pixels."]
    pub const MAX_CELLS: usize = 262_144;
    #[doc = " Maximum active or retained layers in one canvas."]
    pub const MAX_LAYERS: usize = 32;
    #[doc = " Maximum aggregate cells across all retained layer grids."]
    pub const MAX_LAYER_CELLS: usize = crate::buffer::MAX_BUFFER_CELLS;
    #[doc = " Maximum UTF-8 bytes owned by labels in one frame."]
    pub const MAX_LABEL_BYTES: usize = 1_048_576;
    #[doc = " Maximum total label slots retained across all layers."]
    pub const MAX_LABELS: usize = 16_384;

    #[cfg(test)]
    fn new(cols: u32, rows: u32) -> Self {
        Self::try_new(cols, rows).expect("valid test canvas")
    }

    #[doc = " Allocate a canvas in terminal-cell dimensions."]
    pub fn try_new(cols: u32, rows: u32) -> Result<Self, CanvasError> {
        let count = u64::from(cols) * u64::from(rows);
        if count > Self::MAX_CELLS as u64
            || u64::from(cols) > Self::MAX_CELLS as u64
            || u64::from(rows) > Self::MAX_CELLS as u64
        {
            return Err(CanvasError::GeometryBudgetExceeded);
        }
        let (cols, rows, cell_count) = (cols as usize, rows as usize, count as usize);
        let mut layers = Vec::new();
        layers
            .try_reserve_exact(1)
            .map_err(|_| CanvasError::AllocationFailed)?;
        layers.push(Self::new_layer(cell_count)?);
        Ok(Self {
            layers,
            active_layers: 1,
            label_bytes: 0,
            cols,
            rows,
            px_w: cols * 2,
            px_h: rows * 4,
            current_color: Color::Reset,
            scratch_pixels: Self::filled_storage(cell_count, Self::empty_pixel())?,
            scratch_labels: Self::filled_storage(cell_count, None)?,
        })
    }

    fn empty_pixel() -> CanvasPixel {
        CanvasPixel {
            bits: 0,
            color: Color::Reset,
        }
    }

    fn filled_storage<T: Clone>(count: usize, value: T) -> Result<Vec<T>, CanvasError> {
        let mut storage = Vec::new();
        storage
            .try_reserve_exact(count)
            .map_err(|_| CanvasError::AllocationFailed)?;
        storage.resize(count, value);
        Ok(storage)
    }

    fn new_layer(cell_count: usize) -> Result<CanvasLayer, CanvasError> {
        Ok(CanvasLayer {
            grid: Self::filled_storage(cell_count, Self::empty_pixel())?,
            labels: Vec::new(),
        })
    }

    fn current_layer_mut(&mut self) -> Option<&mut CanvasLayer> {
        self.layers.get_mut(self.active_layers - 1)
    }

    fn dot_with_color(&mut self, x: usize, y: usize, color: Color) {
        if x >= self.px_w || y >= self.px_h {
            return;
        }

        let char_col = x / 2;
        let char_row = y / 4;
        let sub_col = x % 2;
        let sub_row = y % 4;
        const LEFT_BITS: [u32; 4] = [0x01, 0x02, 0x04, 0x40];
        const RIGHT_BITS: [u32; 4] = [0x08, 0x10, 0x20, 0x80];

        let bit = if sub_col == 0 {
            LEFT_BITS[sub_row]
        } else {
            RIGHT_BITS[sub_row]
        };

        let index = char_row * self.cols + char_col;
        if let Some(layer) = self.current_layer_mut() {
            let cell = &mut layer.grid[index];
            let new_bits = cell.bits | bit;
            if new_bits != cell.bits {
                cell.bits = new_bits;
                cell.color = color;
            }
        }
    }

    fn dot_isize(&mut self, x: isize, y: isize) {
        if x >= 0 && y >= 0 {
            self.dot(x as usize, y as usize);
        }
    }

    #[doc = " Get the pixel width of the canvas."]
    pub fn width(&self) -> usize {
        self.px_w
    }

    #[doc = " Get the pixel height of the canvas."]
    pub fn height(&self) -> usize {
        self.px_h
    }

    #[doc = " Set a single pixel at `(x, y)`."]
    pub fn dot(&mut self, x: usize, y: usize) {
        self.dot_with_color(x, y, self.current_color);
    }

    #[doc = " Draw a line from `(x0, y0)` to `(x1, y1)` using Bresenham's algorithm."]
    pub fn line(&mut self, x0: usize, y0: usize, x1: usize, y1: usize) {
        let (mut x, mut y) = (x0 as isize, y0 as isize);
        let (x1, y1) = (x1 as isize, y1 as isize);
        let dx = (x1 - x).abs();
        let dy = -(y1 - y).abs();
        let sx = if x < x1 { 1 } else { -1 };
        let sy = if y < y1 { 1 } else { -1 };
        let mut err = dx + dy;

        loop {
            self.dot_isize(x, y);
            if x == x1 && y == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }

    #[doc = " Draw a rectangle outline from `(x, y)` with `w` width and `h` height."]
    pub fn rect(&mut self, x: usize, y: usize, w: usize, h: usize) {
        if w == 0 || h == 0 {
            return;
        }

        self.line(x, y, x + w.saturating_sub(1), y);
        self.line(
            x + w.saturating_sub(1),
            y,
            x + w.saturating_sub(1),
            y + h.saturating_sub(1),
        );
        self.line(
            x + w.saturating_sub(1),
            y + h.saturating_sub(1),
            x,
            y + h.saturating_sub(1),
        );
        self.line(x, y + h.saturating_sub(1), x, y);
    }

    #[doc = " Draw a circle outline centered at `(cx, cy)` with radius `r`."]
    pub fn circle(&mut self, cx: usize, cy: usize, r: usize) {
        let mut x = r as isize;
        let mut y: isize = 0;
        let mut err: isize = 1 - x;
        let (cx, cy) = (cx as isize, cy as isize);

        while x >= y {
            for &(dx, dy) in &[
                (x, y),
                (y, x),
                (-x, y),
                (-y, x),
                (x, -y),
                (y, -x),
                (-x, -y),
                (-y, -x),
            ] {
                let px = cx + dx;
                let py = cy + dy;
                self.dot_isize(px, py);
            }

            y += 1;
            if err < 0 {
                err += 2 * y + 1;
            } else {
                x -= 1;
                err += 2 * (y - x) + 1;
            }
        }
    }

    #[doc = " Set the drawing color for subsequent shapes."]
    pub fn set_color(&mut self, color: Color) {
        self.current_color = color;
    }

    #[doc = " Get the current drawing color."]
    pub fn color(&self) -> Color {
        self.current_color
    }

    #[doc = " Draw a filled rectangle."]
    pub fn filled_rect(&mut self, x: usize, y: usize, w: usize, h: usize) {
        if w == 0 || h == 0 {
            return;
        }

        let x_end = x.saturating_add(w).min(self.px_w);
        let y_end = y.saturating_add(h).min(self.px_h);
        if x >= x_end || y >= y_end {
            return;
        }

        for yy in y..y_end {
            self.line(x, yy, x_end.saturating_sub(1), yy);
        }
    }

    #[doc = " Draw a filled circle."]
    pub fn filled_circle(&mut self, cx: usize, cy: usize, r: usize) {
        let (cx, cy, r) = (cx as isize, cy as isize, r as isize);
        for y in (cy - r)..=(cy + r) {
            let dy = y - cy;
            let span_sq = (r * r - dy * dy).max(0);
            let dx = isqrt_i64(span_sq as i64);
            for x in (cx - dx)..=(cx + dx) {
                self.dot_isize(x, y);
            }
        }
    }

    #[doc = " Draw a triangle outline."]
    pub fn triangle(&mut self, x0: usize, y0: usize, x1: usize, y1: usize, x2: usize, y2: usize) {
        self.line(x0, y0, x1, y1);
        self.line(x1, y1, x2, y2);
        self.line(x2, y2, x0, y0);
    }

    #[doc = " Draw a filled triangle."]
    pub fn filled_triangle(
        &mut self,
        x0: usize,
        y0: usize,
        x1: usize,
        y1: usize,
        x2: usize,
        y2: usize,
    ) {
        let vertices = [
            (x0 as isize, y0 as isize),
            (x1 as isize, y1 as isize),
            (x2 as isize, y2 as isize),
        ];
        let min_y = vertices.iter().map(|(_, y)| *y).min().unwrap_or(0);
        let max_y = vertices.iter().map(|(_, y)| *y).max().unwrap_or(-1);

        for y in min_y..=max_y {
            let mut intersections = [0.0f64; 4];
            let mut isect_count = 0usize;

            for edge in [(0usize, 1usize), (1usize, 2usize), (2usize, 0usize)] {
                let (x_a, y_a) = vertices[edge.0];
                let (x_b, y_b) = vertices[edge.1];
                if y_a == y_b {
                    continue;
                }

                let (x_start, y_start, x_end, y_end) = if y_a < y_b {
                    (x_a, y_a, x_b, y_b)
                } else {
                    (x_b, y_b, x_a, y_a)
                };

                if y < y_start || y >= y_end {
                    continue;
                }

                let t = (y - y_start) as f64 / (y_end - y_start) as f64;
                if isect_count < intersections.len() {
                    intersections[isect_count] = x_start as f64 + t * (x_end - x_start) as f64;
                    isect_count += 1;
                }
            }

            intersections[..isect_count].sort_by(|a, b| a.total_cmp(b));
            let mut i = 0usize;
            while i + 1 < isect_count {
                let x_start = intersections[i].ceil() as isize;
                let x_end = intersections[i + 1].floor() as isize;
                for x in x_start..=x_end {
                    self.dot_isize(x, y);
                }
                i += 2;
            }
        }

        self.triangle(x0, y0, x1, y1, x2, y2);
    }

    #[doc = " Draw multiple points at once."]
    pub fn points(&mut self, pts: &[(usize, usize)]) {
        for &(x, y) in pts {
            self.dot(x, y);
        }
    }

    #[doc = " Draw a polyline connecting the given points in order."]
    pub fn polyline(&mut self, pts: &[(usize, usize)]) {
        for window in pts.windows(2) {
            if let [(x0, y0), (x1, y1)] = window {
                self.line(*x0, *y0, *x1, *y1);
            }
        }
    }

    #[doc = " Place a text label at pixel position `(x, y)`."]
    #[doc = " Text is rendered in regular characters overlaying the braille grid."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = " Panics on a rejected label allocation. Use [`Self::try_print`] to"]
    #[doc = " handle the error. Empty and off-canvas labels are ignored."]
    pub fn print(&mut self, x: usize, y: usize, text: &str) {
        self.try_print(x, y, text)
            .expect("canvas label allocation failed");
    }

    #[doc = " Place a label, reporting bounded-storage failures without changing it."]
    pub fn try_print(&mut self, x: usize, y: usize, text: &str) -> Result<(), CanvasError> {
        if text.is_empty() || x >= self.px_w || y >= self.px_h {
            return Ok(());
        }
        if text.len() > Self::MAX_LABEL_BYTES.saturating_sub(self.label_bytes) {
            return Err(CanvasError::LabelBudgetExceeded);
        }
        let reserved: usize = self
            .layers
            .iter()
            .map(|layer| layer.labels.capacity())
            .sum();
        let layer = &self.layers[self.active_layers - 1];
        let extra = if layer.labels.len() == layer.labels.capacity() {
            (Self::MAX_LABELS.saturating_sub(reserved)).min(layer.labels.capacity().max(4))
        } else {
            0
        };
        if layer.labels.len() == layer.labels.capacity() && extra == 0 {
            return Err(CanvasError::LabelBudgetExceeded);
        }
        let color = self.current_color;
        let mut owned = String::new();
        owned
            .try_reserve_exact(text.len())
            .map_err(|_| CanvasError::AllocationFailed)?;
        owned.push_str(text);
        if let Some(layer) = self.current_layer_mut() {
            if extra > 0 {
                layer
                    .labels
                    .try_reserve_exact(extra)
                    .map_err(|_| CanvasError::AllocationFailed)?;
            }
            layer.labels.push(CanvasLabel {
                x,
                y,
                text: owned,
                color,
            });
        }
        self.label_bytes += text.len();
        Ok(())
    }

    #[doc = " Start a new drawing layer. Shapes on later layers overlay earlier ones."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = " Panics when the layer budget or allocation fails. Use [`Self::try_layer`]"]
    #[doc = " to handle the failure without changing the current layer."]
    pub fn layer(&mut self) {
        self.try_layer().expect("canvas layer allocation failed");
    }

    #[doc = " Start a new layer, reusing a retained grid when possible."]
    pub fn try_layer(&mut self) -> Result<(), CanvasError> {
        let next = self.active_layers + 1;
        let cell_count = self.cols * self.rows;
        if next > Self::MAX_LAYERS || next * cell_count > Self::MAX_LAYER_CELLS {
            return Err(CanvasError::LayerBudgetExceeded);
        }
        if self.active_layers == self.layers.len() {
            let layer = Self::new_layer(cell_count)?;
            self.layers
                .try_reserve_exact(1)
                .map_err(|_| CanvasError::AllocationFailed)?;
            self.layers.push(layer);
        }
        self.active_layers = next;
        Ok(())
    }

    #[doc = " Clear drawing content and color while retaining grids and scratch."]
    #[doc = " The next draw begins on the first layer; extra layers stay inactive."]
    pub fn clear(&mut self) {
        for layer in &mut self.layers {
            layer.grid.fill(Self::empty_pixel());
            layer.labels.clear();
        }
        self.active_layers = 1;
        self.label_bytes = 0;
        self.current_color = Color::Reset;
        self.scratch_labels.fill(None);
    }

    pub(crate) fn render(&mut self) -> Vec<Vec<(String, Color)>> {
        self.scratch_pixels.fill(Self::empty_pixel());
        self.scratch_labels.fill(None);

        let cols = self.cols;
        let rows = self.rows;

        for layer in &self.layers[..self.active_layers] {
            for (dst, src) in self.scratch_pixels.iter_mut().zip(&layer.grid) {
                if src.bits == 0 {
                    continue;
                }
                let merged = dst.bits | src.bits;
                if merged != dst.bits {
                    dst.bits = merged;
                    dst.color = src.color;
                }
            }

            for label in &layer.labels {
                let row = label.y / 4;
                if row >= rows {
                    continue;
                }
                let mut col = label.x / 2;
                let row_offset = row * cols;
                for grapheme in label.text.graphemes(true) {
                    if col >= cols {
                        break;
                    }
                    let width = crate::width::str_width(grapheme).max(1);
                    if width > cols - col {
                        break;
                    }
                    self.scratch_labels[row_offset + col] =
                        Some((grapheme.to_string(), label.color));
                    for continuation in 1..width {
                        self.scratch_labels[row_offset + col + continuation] =
                            Some((String::new(), label.color));
                    }
                    col += width;
                }
            }
        }

        let mut lines: Vec<Vec<(String, Color)>> = Vec::with_capacity(rows);
        for row in 0..rows {
            let row_offset = row * cols;
            let mut segments: Vec<(String, Color)> = Vec::new();
            let mut current_color: Option<Color> = None;
            let mut current_text = String::new();

            for col in 0..cols {
                let idx = row_offset + col;
                let (label, pixel_ch, color) =
                    if let Some((label, label_color)) = &self.scratch_labels[idx] {
                        if label.is_empty() {
                            continue;
                        }
                        (Some(label.as_str()), None, *label_color)
                    } else {
                        let pixel = self.scratch_pixels[idx];
                        let ch = char::from_u32(0x2800 + pixel.bits).unwrap_or(' ');
                        (None, Some(ch), pixel.color)
                    };
                let append_symbol = |text: &mut String| {
                    if let Some(label) = label {
                        text.push_str(label);
                    } else if let Some(ch) = pixel_ch {
                        text.push(ch);
                    }
                };

                match current_color {
                    Some(c) if c == color => {
                        append_symbol(&mut current_text);
                    }
                    Some(c) => {
                        segments.push((std::mem::take(&mut current_text), c));
                        append_symbol(&mut current_text);
                        current_color = Some(color);
                    }
                    None => {
                        append_symbol(&mut current_text);
                        current_color = Some(color);
                    }
                }
            }

            if let Some(color) = current_color {
                segments.push((current_text, color));
            }
            lines.push(segments);
        }

        lines
    }
}

#[cfg(test)]
mod canvas_budget_tests {
    use super::*;

    #[test]
    fn aggregate_layer_budget_rejects_before_allocating_another_grid() {
        let mut canvas = CanvasContext::try_new(512, 512).unwrap();
        for _ in 1..4 {
            canvas.try_layer().unwrap();
        }
        let count = canvas.layers.len();
        assert_eq!(canvas.try_layer(), Err(CanvasError::LayerBudgetExceeded));
        assert_eq!(canvas.layers.len(), count);
        assert_eq!(canvas.active_layers, count);
    }

    #[test]
    fn clear_retains_grids_and_scratch_and_reuses_extra_layers() {
        let mut canvas = CanvasContext::try_new(8, 4).unwrap();
        canvas.try_layer().unwrap();
        canvas.print(0, 0, "LABEL");
        let grid = canvas.layers[1].grid.as_ptr();
        let scratch = canvas.scratch_pixels.as_ptr();
        canvas.clear();
        canvas.try_layer().unwrap();
        assert_eq!(canvas.layers[1].grid.as_ptr(), grid);
        assert_eq!(canvas.scratch_pixels.as_ptr(), scratch);
        assert!(canvas.layers[1].labels.is_empty());
        assert_eq!(canvas.label_bytes, 0);
    }

    #[test]
    fn label_slot_and_byte_budgets_are_bounded_across_retained_layers() {
        let mut canvas = CanvasContext::try_new(2, 1).unwrap();
        for _ in 0..CanvasContext::MAX_LABELS {
            canvas.try_print(0, 0, "a").unwrap();
        }
        assert_eq!(
            canvas.try_print(0, 0, "b"),
            Err(CanvasError::LabelBudgetExceeded)
        );
        canvas.clear();
        let text = "x".repeat(CanvasContext::MAX_LABEL_BYTES);
        canvas.try_print(0, 0, &text).unwrap();
        assert_eq!(
            canvas.try_print(0, 0, "x"),
            Err(CanvasError::LabelBudgetExceeded)
        );
    }
}

macro_rules! define_breakpoint_methods {
    (
        base = $base:ident,
        arg = $arg:ident : $arg_ty:ty,
        xs = $xs_fn:ident => [$( $xs_doc:literal ),* $(,)?],
        sm = $sm_fn:ident => [$( $sm_doc:literal ),* $(,)?],
        md = $md_fn:ident => [$( $md_doc:literal ),* $(,)?],
        lg = $lg_fn:ident => [$( $lg_doc:literal ),* $(,)?],
        xl = $xl_fn:ident => [$( $xl_doc:literal ),* $(,)?],
        at = $at_fn:ident => [$( $at_doc:literal ),* $(,)?]
    ) => {
        $(#[doc = $xs_doc])*
        pub fn $xs_fn(self, $arg: $arg_ty) -> Self {
            if self.ctx.breakpoint() == Breakpoint::Xs {
                self.$base($arg)
            } else {
                self
            }
        }

        $(#[doc = $sm_doc])*
        pub fn $sm_fn(self, $arg: $arg_ty) -> Self {
            if self.ctx.breakpoint() == Breakpoint::Sm {
                self.$base($arg)
            } else {
                self
            }
        }

        $(#[doc = $md_doc])*
        pub fn $md_fn(self, $arg: $arg_ty) -> Self {
            if self.ctx.breakpoint() == Breakpoint::Md {
                self.$base($arg)
            } else {
                self
            }
        }

        $(#[doc = $lg_doc])*
        pub fn $lg_fn(self, $arg: $arg_ty) -> Self {
            if self.ctx.breakpoint() == Breakpoint::Lg {
                self.$base($arg)
            } else {
                self
            }
        }

        $(#[doc = $xl_doc])*
        pub fn $xl_fn(self, $arg: $arg_ty) -> Self {
            if self.ctx.breakpoint() == Breakpoint::Xl {
                self.$base($arg)
            } else {
                self
            }
        }

        $(#[doc = $at_doc])*
        pub fn $at_fn(self, bp: Breakpoint, $arg: $arg_ty) -> Self {
            if self.ctx.breakpoint() == bp {
                self.$base($arg)
            } else {
                self
            }
        }
    };
}

impl<'a> ContainerBuilder<'a> {
    #[doc = " Apply a reusable [`ContainerStyle`] recipe. Only set fields override"]
    #[doc = " the builder's current values. Chain multiple `.apply()` calls to compose."]
    pub fn apply(mut self, style: &ContainerStyle) -> Self {
        if let Some(base) = style.extends {
            self = self.apply(base);
        }
        if let Some(v) = style.border {
            self.border = Some(v);
        }
        if let Some(v) = style.border_sides {
            self.border_sides = v;
        }
        if let Some(v) = style.border_style {
            self.border_style = v;
        }
        if let Some(v) = style.bg {
            self.bg = Some(v);
        }
        if let Some(v) = style.dark_bg {
            self.dark_bg = Some(v);
        }
        if let Some(v) = style.dark_border_style {
            self.dark_border_style = Some(v);
        }
        if let Some(v) = style.padding {
            self.padding = v;
        }
        if let Some(v) = style.margin {
            self.margin = v;
        }
        if let Some(v) = style.gap {
            self.gap = saturating_gap(v);
        }
        if let Some(v) = style.row_gap {
            self.row_gap = Some(v);
        }
        if let Some(v) = style.col_gap {
            self.col_gap = Some(v);
        }
        if let Some(v) = style.grow {
            self.grow = v;
        }
        if let Some(v) = style.align {
            self.align = v;
        }
        if let Some(v) = style.align_self {
            self.align_self_value = Some(v);
        }
        if let Some(v) = style.justify {
            self.justify = v;
        }
        if let Some(v) = style.text_color {
            self.text_color = Some(v);
        }
        if let Some(w) = style.w {
            self.constraints = self.constraints.w(w);
        }
        if let Some(h) = style.h {
            self.constraints = self.constraints.h(h);
        }
        if let Some(v) = style.min_w {
            self.constraints.set_min_width(Some(v));
        }
        if let Some(v) = style.max_w {
            self.constraints.set_max_width(Some(v));
        }
        if let Some(v) = style.min_h {
            self.constraints.set_min_height(Some(v));
        }
        if let Some(v) = style.max_h {
            self.constraints.set_max_height(Some(v));
        }
        if let Some(v) = style.w_pct {
            self.constraints.set_width_pct(Some(v));
        }
        if let Some(v) = style.h_pct {
            self.constraints.set_height_pct(Some(v));
        }
        if let Some(tc) = style.theme_bg {
            self.bg = Some(self.ctx.theme.resolve(tc));
        }
        if let Some(tc) = style.theme_text_color {
            self.text_color = Some(self.ctx.theme.resolve(tc));
        }
        if let Some(tc) = style.theme_border_fg {
            let color = self.ctx.theme.resolve(tc);
            self.border_style = Style::new().fg(color);
        }
        let states = &mut self.state_styles;
        for (slot, value) in [
            (&mut states.hover_bg, style.hover_bg),
            (&mut states.hover_fg, style.hover_fg),
            (&mut states.hover_border_fg, style.hover_border_fg),
            (&mut states.focus_bg, style.focus_bg),
            (&mut states.focus_fg, style.focus_fg),
            (&mut states.focus_border_fg, style.focus_border_fg),
            (&mut states.focus_within_bg, style.focus_within_bg),
            (
                &mut states.focus_within_border_fg,
                style.focus_within_border_fg,
            ),
            (&mut states.active_bg, style.active_bg),
            (&mut states.active_fg, style.active_fg),
            (&mut states.active_border_fg, style.active_border_fg),
        ] {
            if value.is_some() {
                *slot = value;
            }
        }
        self
    }

    #[doc = " Set the border style."]
    pub fn border(mut self, border: Border) -> Self {
        self.border = Some(border);
        self
    }

    #[doc = " Show or hide the top border."]
    pub fn border_top(mut self, show: bool) -> Self {
        self.border_sides.top = show;
        self
    }

    #[doc = " Show or hide the right border."]
    pub fn border_right(mut self, show: bool) -> Self {
        self.border_sides.right = show;
        self
    }

    #[doc = " Show or hide the bottom border."]
    pub fn border_bottom(mut self, show: bool) -> Self {
        self.border_sides.bottom = show;
        self
    }

    #[doc = " Show or hide the left border."]
    pub fn border_left(mut self, show: bool) -> Self {
        self.border_sides.left = show;
        self
    }

    #[doc = " Set which border sides are visible."]
    pub fn border_sides(mut self, sides: BorderSides) -> Self {
        self.border_sides = sides;
        self
    }

    #[doc = " Show only left and right borders. Shorthand for horizontal border sides."]
    pub fn border_x(self) -> Self {
        self.border_sides(BorderSides {
            top: false,
            right: true,
            bottom: false,
            left: true,
        })
    }

    #[doc = " Show only top and bottom borders. Shorthand for vertical border sides."]
    pub fn border_y(self) -> Self {
        self.border_sides(BorderSides {
            top: true,
            right: false,
            bottom: true,
            left: false,
        })
    }

    #[doc = " Set rounded border style. Shorthand for `.border(Border::Rounded)`."]
    pub fn rounded(self) -> Self {
        self.border(Border::Rounded)
    }

    #[doc = " Set the style applied to the border characters."]
    pub fn border_style(mut self, style: Style) -> Self {
        self.border_style = style;
        self
    }

    #[doc = " Set the border foreground color."]
    pub fn border_fg(mut self, color: Color) -> Self {
        self.border_style = self.border_style.fg(color);
        self
    }

    #[doc = " Border style used when dark mode is active."]
    pub fn dark_border_style(mut self, style: Style) -> Self {
        self.dark_border_style = Some(style);
        self
    }

    #[doc = " Set the background color."]
    pub fn bg(mut self, color: Color) -> Self {
        self.bg = Some(color);
        self.content_bg = false;
        self
    }

    #[doc = " Paint the background through the last occupied content column, plus the container's right padding."]
    pub fn content_bg(mut self, color: Color) -> Self {
        self.bg = Some(color);
        self.content_bg = true;
        self
    }

    #[doc = " Set the default text color for all child text elements in this container."]
    #[doc = " Individual `.fg()` calls on text elements will still override this."]
    pub fn text_color(mut self, color: Color) -> Self {
        self.text_color = Some(color);
        self
    }

    #[doc = " Set the default foreground (text) color for child text elements."]
    pub fn fg(self, color: Color) -> Self {
        self.text_color(color)
    }

    #[doc = " Background color used when dark mode is active."]
    pub fn dark_bg(mut self, color: Color) -> Self {
        self.dark_bg = Some(color);
        self
    }

    #[doc = " Background color applied while the pointer is over the enclosing"]
    #[doc = " [`group`](Context::group) container (or this container, when it is the"]
    #[doc = " group)."]
    pub fn group_hover_bg(mut self, color: Color) -> Self {
        self.group_hover_bg = Some(color);
        self
    }

    #[doc = " Border style applied while the pointer is over the enclosing group"]
    #[doc = " instance. See [`group_hover_bg`](Self::group_hover_bg)."]
    pub fn group_hover_border_style(mut self, style: Style) -> Self {
        self.group_hover_border_style = Some(style);
        self
    }

    #[doc = " Background while the pointer is over this container (CSS `:hover`)."]
    pub fn hover_bg(mut self, color: Color) -> Self {
        self.state_styles.hover_bg = Some(color);
        self
    }

    #[doc = " Default text color for children while hovered (CSS `:hover { color }`)."]
    #[doc = " Explicit text colors on children still win."]
    pub fn hover_fg(mut self, color: Color) -> Self {
        self.state_styles.hover_fg = Some(color);
        self
    }

    #[doc = " Border color while hovered."]
    pub fn hover_border_fg(mut self, color: Color) -> Self {
        self.state_styles.hover_border_fg = Some(color);
        self
    }

    #[doc = " Background while this container is the focused slot (CSS `:focus`):"]
    #[doc = " the focusable registered right before it, e.g. with"]
    #[doc = " [`register_focusable`](Context::register_focusable), holds focus."]
    pub fn focus_bg(mut self, color: Color) -> Self {
        self.state_styles.focus_bg = Some(color);
        self
    }

    #[doc = " Default text color for children while this container is focused."]
    pub fn focus_fg(mut self, color: Color) -> Self {
        self.state_styles.focus_fg = Some(color);
        self
    }

    #[doc = " Border color while this container is focused."]
    pub fn focus_border_fg(mut self, color: Color) -> Self {
        self.state_styles.focus_border_fg = Some(color);
        self
    }

    #[doc = " Background while focus is inside this container: on itself or on any"]
    #[doc = " widget rendered in its closure (CSS `:focus-within`)."]
    pub fn focus_within_bg(mut self, color: Color) -> Self {
        self.state_styles.focus_within_bg = Some(color);
        self
    }

    #[doc = " Border color while focus is inside this container (CSS"]
    #[doc = " `:focus-within`), e.g. to outline a form section being edited."]
    pub fn focus_within_border_fg(mut self, color: Color) -> Self {
        self.state_styles.focus_within_border_fg = Some(color);
        self
    }

    #[doc = " Background while the left mouse button is held after pressing this"]
    #[doc = " container, until it is released (CSS `:active`)."]
    pub fn active_bg(mut self, color: Color) -> Self {
        self.state_styles.active_bg = Some(color);
        self
    }

    #[doc = " Default text color for children while pressed (CSS `:active`)."]
    pub fn active_fg(mut self, color: Color) -> Self {
        self.state_styles.active_fg = Some(color);
        self
    }

    #[doc = " Border color while pressed (CSS `:active`)."]
    pub fn active_border_fg(mut self, color: Color) -> Self {
        self.state_styles.active_border_fg = Some(color);
        self
    }

    #[doc = " Set uniform padding on all sides."]
    pub fn p(mut self, value: u32) -> Self {
        self.padding = Padding::all(value);
        self
    }

    #[doc = " Set horizontal padding (left and right)."]
    pub fn px(mut self, value: u32) -> Self {
        self.padding.left = value;
        self.padding.right = value;
        self
    }

    #[doc = " Set vertical padding (top and bottom)."]
    pub fn py(mut self, value: u32) -> Self {
        self.padding.top = value;
        self.padding.bottom = value;
        self
    }

    #[doc = " Set top padding."]
    pub fn pt(mut self, value: u32) -> Self {
        self.padding.top = value;
        self
    }

    #[doc = " Set right padding."]
    pub fn pr(mut self, value: u32) -> Self {
        self.padding.right = value;
        self
    }

    #[doc = " Set bottom padding."]
    pub fn pb(mut self, value: u32) -> Self {
        self.padding.bottom = value;
        self
    }

    #[doc = " Set left padding."]
    pub fn pl(mut self, value: u32) -> Self {
        self.padding.left = value;
        self
    }

    #[doc = " Set per-side padding using a [`Padding`] value."]
    pub fn padding(mut self, padding: Padding) -> Self {
        self.padding = padding;
        self
    }

    #[doc = " Set uniform margin on all sides."]
    pub fn m(mut self, value: u32) -> Self {
        self.margin = Margin::all(value);
        self
    }

    #[doc = " Set horizontal margin (left and right)."]
    pub fn mx(mut self, value: u32) -> Self {
        self.margin.left = value;
        self.margin.right = value;
        self
    }

    #[doc = " Set vertical margin (top and bottom)."]
    pub fn my(mut self, value: u32) -> Self {
        self.margin.top = value;
        self.margin.bottom = value;
        self
    }

    #[doc = " Set top margin."]
    pub fn mt(mut self, value: u32) -> Self {
        self.margin.top = value;
        self
    }

    #[doc = " Set right margin."]
    pub fn mr(mut self, value: u32) -> Self {
        self.margin.right = value;
        self
    }

    #[doc = " Set bottom margin."]
    pub fn mb(mut self, value: u32) -> Self {
        self.margin.bottom = value;
        self
    }

    #[doc = " Set left margin."]
    pub fn ml(mut self, value: u32) -> Self {
        self.margin.left = value;
        self
    }

    #[doc = " Set per-side margin using a [`Margin`] value."]
    pub fn margin(mut self, margin: Margin) -> Self {
        self.margin = margin;
        self
    }

    #[doc = " Set a fixed width (sets both min and max width)."]
    pub fn w(mut self, value: u32) -> Self {
        self.constraints = self.constraints.w(value);
        self
    }

    define_breakpoint_methods!(
        base = w,
        arg = value: u32,
        xs = xs_w => [
            "Width applied only at Xs breakpoint (< 40 cols).",
            "",
            "# Example",
            "```ignore",
            "ui.container().w(20).md_w(40).lg_w(60).col(|ui| { ... });",
            "```"
        ],
        sm = sm_w => ["Width applied only at Sm breakpoint (40-79 cols)."],
        md = md_w => ["Width applied only at Md breakpoint (80-119 cols)."],
        lg = lg_w => ["Width applied only at Lg breakpoint (120-159 cols)."],
        xl = xl_w => ["Width applied only at Xl breakpoint (>= 160 cols)."],
        at = w_at => ["Width applied only at the given breakpoint."]
    );

    #[doc = " Set a fixed height (sets both min and max height)."]
    pub fn h(mut self, value: u32) -> Self {
        self.constraints = self.constraints.h(value);
        self
    }

    define_breakpoint_methods!(
        base = h,
        arg = value: u32,
        xs = xs_h => ["Height applied only at Xs breakpoint (< 40 cols)."],
        sm = sm_h => ["Height applied only at Sm breakpoint (40-79 cols)."],
        md = md_h => ["Height applied only at Md breakpoint (80-119 cols)."],
        lg = lg_h => ["Height applied only at Lg breakpoint (120-159 cols)."],
        xl = xl_h => ["Height applied only at Xl breakpoint (>= 160 cols)."],
        at = h_at => ["Height applied only at the given breakpoint."]
    );

    #[doc = " Set the minimum width constraint."]
    pub fn min_w(mut self, value: u32) -> Self {
        self.constraints.set_min_width(Some(value));
        self
    }

    define_breakpoint_methods!(
        base = min_w,
        arg = value: u32,
        xs = xs_min_w => ["Minimum width applied only at Xs breakpoint (< 40 cols)."],
        sm = sm_min_w => ["Minimum width applied only at Sm breakpoint (40-79 cols)."],
        md = md_min_w => ["Minimum width applied only at Md breakpoint (80-119 cols)."],
        lg = lg_min_w => ["Minimum width applied only at Lg breakpoint (120-159 cols)."],
        xl = xl_min_w => ["Minimum width applied only at Xl breakpoint (>= 160 cols)."],
        at = min_w_at => ["Minimum width applied only at the given breakpoint."]
    );

    #[doc = " Set the maximum width constraint."]
    pub fn max_w(mut self, value: u32) -> Self {
        self.constraints.set_max_width(Some(value));
        self
    }

    define_breakpoint_methods!(
        base = max_w,
        arg = value: u32,
        xs = xs_max_w => ["Maximum width applied only at Xs breakpoint (< 40 cols)."],
        sm = sm_max_w => ["Maximum width applied only at Sm breakpoint (40-79 cols)."],
        md = md_max_w => ["Maximum width applied only at Md breakpoint (80-119 cols)."],
        lg = lg_max_w => ["Maximum width applied only at Lg breakpoint (120-159 cols)."],
        xl = xl_max_w => ["Maximum width applied only at Xl breakpoint (>= 160 cols)."],
        at = max_w_at => ["Maximum width applied only at the given breakpoint."]
    );

    #[doc = " Set the minimum height constraint."]
    pub fn min_h(mut self, value: u32) -> Self {
        self.constraints.set_min_height(Some(value));
        self
    }

    define_breakpoint_methods!(
        base = min_h,
        arg = value: u32,
        xs = xs_min_h => ["Minimum height applied only at Xs breakpoint (< 40 cols)."],
        sm = sm_min_h => ["Minimum height applied only at Sm breakpoint (40-79 cols)."],
        md = md_min_h => ["Minimum height applied only at Md breakpoint (80-119 cols)."],
        lg = lg_min_h => ["Minimum height applied only at Lg breakpoint (120-159 cols)."],
        xl = xl_min_h => ["Minimum height applied only at Xl breakpoint (>= 160 cols)."],
        at = min_h_at => ["Minimum height applied only at the given breakpoint."]
    );

    #[doc = " Set the maximum height constraint."]
    pub fn max_h(mut self, value: u32) -> Self {
        self.constraints.set_max_height(Some(value));
        self
    }

    define_breakpoint_methods!(
        base = max_h,
        arg = value: u32,
        xs = xs_max_h => ["Maximum height applied only at Xs breakpoint (< 40 cols)."],
        sm = sm_max_h => ["Maximum height applied only at Sm breakpoint (40-79 cols)."],
        md = md_max_h => ["Maximum height applied only at Md breakpoint (80-119 cols)."],
        lg = lg_max_h => ["Maximum height applied only at Lg breakpoint (120-159 cols)."],
        xl = xl_max_h => ["Maximum height applied only at Xl breakpoint (>= 160 cols)."],
        at = max_h_at => ["Maximum height applied only at the given breakpoint."]
    );

    #[doc = " Set width as a percentage (1-100) of the parent container."]
    pub fn w_pct(mut self, pct: u8) -> Self {
        self.constraints.set_width_pct(Some(pct.min(100)));
        self
    }

    #[doc = " Set height as a percentage (1-100) of the parent container."]
    pub fn h_pct(mut self, pct: u8) -> Self {
        self.constraints.set_height_pct(Some(pct.min(100)));
        self
    }

    #[doc = " Set width as the fraction `num / den` of the parent container."]
    pub fn w_ratio(mut self, num: u16, den: u16) -> Self {
        self.constraints = self.constraints.w_ratio(num, den);
        self
    }

    #[doc = " Set height as the fraction `num / den` of the parent container."]
    pub fn h_ratio(mut self, num: u16, den: u16) -> Self {
        self.constraints = self.constraints.h_ratio(num, den);
        self
    }

    #[doc = " Set all size constraints at once using a [`Constraints`] value."]
    pub fn constraints(mut self, constraints: Constraints) -> Self {
        self.constraints = constraints;
        self
    }

    #[doc = " Set the gap (in cells) between child elements."]
    pub fn gap(mut self, gap: u32) -> Self {
        self.gap = saturating_gap(gap);
        self
    }

    #[doc = " Set a *negative* gap, causing adjacent children to overlap by `overlap`"]
    #[doc = " cells on the main axis."]
    pub fn gap_overlap(mut self, overlap: u32) -> Self {
        self.gap = saturating_overlap(overlap);
        self
    }

    #[doc = " Set the gap between children for column layouts (vertical spacing)."]
    #[doc = " Overrides `.gap()` when finalized with `.col()`."]
    pub fn row_gap(mut self, value: u32) -> Self {
        self.row_gap = Some(value);
        self
    }

    #[doc = " Set the gap between children for row layouts (horizontal spacing)."]
    #[doc = " Overrides `.gap()` when finalized with `.row()`."]
    pub fn col_gap(mut self, value: u32) -> Self {
        self.col_gap = Some(value);
        self
    }

    define_breakpoint_methods!(
        base = gap,
        arg = value: u32,
        xs = xs_gap => ["Gap applied only at Xs breakpoint (< 40 cols)."],
        sm = sm_gap => ["Gap applied only at Sm breakpoint (40-79 cols)."],
        md = md_gap => [
            "Gap applied only at Md breakpoint (80-119 cols).",
            "",
            "# Example",
            "```ignore",
            "ui.container().gap(0).md_gap(2).col(|ui| { ... });",
            "```"
        ],
        lg = lg_gap => ["Gap applied only at Lg breakpoint (120-159 cols)."],
        xl = xl_gap => ["Gap applied only at Xl breakpoint (>= 160 cols)."],
        at = gap_at => ["Gap applied only at the given breakpoint."]
    );

    #[doc = " Set the flex-grow factor. `1` means the container expands to fill available space."]
    pub fn grow(mut self, grow: u16) -> Self {
        self.grow = grow;
        self
    }

    #[doc = " Expand to fill remaining space on the main axis. Shorthand for"]
    #[doc = " [`grow(1)`](Self::grow)."]
    pub fn fill(self) -> Self {
        self.grow(1)
    }

    #[doc = " Opt this container into proportional flex-shrink."]
    pub fn shrink(mut self) -> Self {
        self.shrink_flag = true;
        self
    }

    #[doc = " Allow row children to wrap onto subsequent lines on main-axis overflow."]
    #[doc(alias = "flex-wrap")]
    pub fn wrap(mut self) -> Self {
        self.wrap_flag = true;
        self
    }

    #[doc = " Set the flex-basis: the initial main-axis size (in cells) that `grow`"]
    #[doc = " grows from and `shrink` (#161) shrinks from."]
    #[doc(alias = "flex-basis")]
    pub fn basis(mut self, cells: u32) -> Self {
        self.basis = Some(cells);
        self
    }

    define_breakpoint_methods!(
        base = grow,
        arg = value: u16,
        xs = xs_grow => ["Grow factor applied only at Xs breakpoint (< 40 cols)."],
        sm = sm_grow => ["Grow factor applied only at Sm breakpoint (40-79 cols)."],
        md = md_grow => ["Grow factor applied only at Md breakpoint (80-119 cols)."],
        lg = lg_grow => ["Grow factor applied only at Lg breakpoint (120-159 cols)."],
        xl = xl_grow => ["Grow factor applied only at Xl breakpoint (>= 160 cols)."],
        at = grow_at => ["Grow factor applied only at the given breakpoint."]
    );

    define_breakpoint_methods!(
        base = p,
        arg = value: u32,
        xs = xs_p => ["Uniform padding applied only at Xs breakpoint (< 40 cols)."],
        sm = sm_p => ["Uniform padding applied only at Sm breakpoint (40-79 cols)."],
        md = md_p => ["Uniform padding applied only at Md breakpoint (80-119 cols)."],
        lg = lg_p => ["Uniform padding applied only at Lg breakpoint (120-159 cols)."],
        xl = xl_p => ["Uniform padding applied only at Xl breakpoint (>= 160 cols)."],
        at = p_at => ["Padding applied only at the given breakpoint."]
    );

    #[doc = " Set the cross-axis alignment of child elements."]
    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    #[doc = " Center children on the cross axis. Shorthand for `.align(Align::Center)`."]
    pub fn center(self) -> Self {
        self.align(Align::Center)
    }

    #[doc = " Set the main-axis content distribution mode."]
    pub fn justify(mut self, justify: Justify) -> Self {
        self.justify = justify;
        self
    }

    #[doc = " Distribute children with equal space between; first at start, last at end."]
    pub fn space_between(self) -> Self {
        self.justify(Justify::SpaceBetween)
    }

    #[doc = " Distribute children with equal space around each child."]
    pub fn space_around(self) -> Self {
        self.justify(Justify::SpaceAround)
    }

    #[doc = " Distribute children with equal space between all children and edges."]
    pub fn space_evenly(self) -> Self {
        self.justify(Justify::SpaceEvenly)
    }

    #[doc = " Center children on both axes. Shorthand for `.justify(Justify::Center).align(Align::Center)`."]
    pub fn flex_center(self) -> Self {
        self.justify(Justify::Center).align(Align::Center)
    }

    #[doc = " Override the parent's cross-axis alignment for this container only."]
    #[doc = " Like CSS `align-self`."]
    pub fn align_self(mut self, align: Align) -> Self {
        self.align_self_value = Some(align);
        self
    }

    #[doc = " Set a plain-text title rendered in the top border."]
    pub fn title(self, title: impl Into<String>) -> Self {
        self.title_styled(title, Style::new())
    }

    #[doc = " Set a styled title rendered in the top border."]
    pub fn title_styled(mut self, title: impl Into<String>, style: Style) -> Self {
        self.title = Some((title.into(), style));
        self
    }

    #[doc = " Apply `f` only if `cond` is true. Returns the builder for chaining."]
    pub fn with_if(self, cond: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if cond { f(self) } else { self }
    }

    #[doc = " Override the active theme for all widgets rendered inside this container."]
    pub fn theme(mut self, theme: Theme) -> Self {
        self.theme_override = Some(theme);
        self
    }

    #[doc = " Apply `f` unconditionally. Useful for factoring out a block of builder"]
    #[doc = " modifier calls while keeping the fluent chain intact."]
    pub fn with(self, f: impl FnOnce(Self) -> Self) -> Self {
        f(self)
    }

    #[doc = " Opt-in: declare a subtree **stable** when `version_key` is unchanged"]
    #[doc = " from the previous frame at this call site."]
    pub fn cached(self, version_key: u64, f: impl FnOnce(&mut Context)) -> Response {
        let _hit = self.ctx.record_cached_region(version_key);
        self.col(f)
    }

    #[doc = " Set the vertical scroll offset in rows. Used internally by [`Context::scrollable`]."]
    #[doc(hidden)]
    pub fn scroll_offset(mut self, offset: u32) -> Self {
        self.scroll_offset = Some(offset);
        self
    }

    pub(crate) fn group_name_arc(mut self, name: std::sync::Arc<str>) -> Self {
        self.group_name = Some(name);
        self
    }

    #[doc = " Finalize the builder as a vertical (column) container."]
    pub fn col(self, f: impl FnOnce(&mut Context)) -> Response {
        self.finish(Direction::Column, f)
    }

    #[doc = " Finalize the builder as a horizontal (row) container."]
    pub fn row(self, f: impl FnOnce(&mut Context)) -> Response {
        self.finish(Direction::Row, f)
    }

    #[doc = " Finalize the builder as an inline text line."]
    pub fn line(mut self, f: impl FnOnce(&mut Context)) -> Response {
        self.gap = 0;
        self.finish(Direction::Row, f)
    }

    #[doc = " Finalize the builder as a raw-draw region with direct buffer access."]
    pub fn draw(self, f: impl FnOnce(&mut crate::buffer::Buffer, Rect) + 'static) {
        let draw_id = self.ctx.deferred_draws.len();
        self.ctx.deferred_draws.push(Some(Box::new(f)));
        self.ctx.skip_interaction_slot();
        self.ctx.commands.push(Command::RawDraw {
            draw_id,
            constraints: self.constraints,
            grow: self.grow,
            margin: self.margin,
        });
    }

    #[doc = " Like [`draw`](Self::draw), but carries owned per-frame `data` through"]
    #[doc = " to the deferred closure as a borrow."]
    pub fn draw_with<D: 'static>(
        self,
        data: D,
        f: impl FnOnce(&mut crate::buffer::Buffer, Rect, &D) + 'static,
    ) {
        let draw_id = self.ctx.deferred_draws.len();
        self.ctx
            .deferred_draws
            .push(Some(Box::new(move |buf, rect| f(buf, rect, &data))));
        self.ctx.skip_interaction_slot();
        self.ctx.commands.push(Command::RawDraw {
            draw_id,
            constraints: self.constraints,
            grow: self.grow,
            margin: self.margin,
        });
    }

    #[doc = " Execute a borrowed-data draw closure immediately, then composite its"]
    #[doc = " owned cell snapshot after layout."]
    pub fn draw_precomputed(
        self,
        width: u32,
        height: u32,
        f: impl FnOnce(&mut crate::buffer::Buffer, Rect),
    ) -> Result<(), crate::buffer::BufferError> {
        let source_rect = Rect::new(0, 0, width, height);
        let mut source = crate::buffer::Buffer::try_empty(source_rect)?;
        f(&mut source, source_rect);
        self.draw(move |destination, rect| {
            let (left, top) = destination.draw_source_offset();
            let copy_width = source.area.width.saturating_sub(left).min(rect.width);
            let copy_height = source.area.height.saturating_sub(top).min(rect.height);
            for dy in 0..copy_height {
                for dx in 0..copy_width {
                    let source_x = left + dx;
                    let source_y = top + dy;
                    let Some(cell) = source.try_get(source_x, source_y) else {
                        continue;
                    };
                    if cell.is_continuation() {
                        continue;
                    }
                    let symbol = cell.normalized_symbol();
                    if crate::width::str_width(symbol.as_str()) as u32 > copy_width - dx {
                        continue;
                    }
                    let x = rect.x.saturating_add(dx);
                    let y = rect.y.saturating_add(dy);
                    destination.set_grapheme_visual(
                        x,
                        y,
                        &symbol,
                        cell.style,
                        cell.hyperlink
                            .as_ref()
                            .filter(|url| crate::buffer::is_valid_osc8_url(url)),
                    );
                }
            }
        });
        Ok(())
    }

    #[doc = " Finalize a raw-draw region with a render-stage panic fallback."]
    pub fn draw_with_fallback(
        self,
        draw: impl FnOnce(&mut crate::buffer::Buffer, Rect) + 'static,
        fallback: impl FnOnce(&mut crate::buffer::Buffer, Rect, &str) + 'static,
    ) {
        self.draw(move |buffer, rect| {
            let result = crate::catch_recoverable_unwind(|| {
                draw(buffer, rect);
            });
            if let Err(payload) = result {
                let message = if let Some(message) = payload.downcast_ref::<&str>() {
                    (*message).to_owned()
                } else if let Some(message) = payload.downcast_ref::<String>() {
                    message.clone()
                } else {
                    "draw callback panicked with a non-string payload".to_owned()
                };
                fallback(buffer, rect, &message);
            }
        });
    }

    #[doc = " Custom drawing with click and hover detection."]
    pub fn draw_interactive(
        self,
        f: impl FnOnce(&mut crate::buffer::Buffer, Rect) + 'static,
    ) -> Response {
        let draw_id = self.ctx.deferred_draws.len();
        self.ctx.deferred_draws.push(Some(Box::new(f)));
        let interaction_id = self.ctx.next_interaction_id();
        self.ctx.commands.push(Command::RawDraw {
            draw_id,
            constraints: self.constraints,
            grow: self.grow,
            margin: self.margin,
        });
        self.ctx.response_for(interaction_id)
    }

    fn finish(self, direction: Direction, f: impl FnOnce(&mut Context)) -> Response {
        let mut f = Some(f);
        self.finish_dyn(direction, &mut |ui: &mut Context| {
            if let Some(f) = f.take() {
                f(ui);
            }
        })
    }

    fn finish_dyn(mut self, direction: Direction, f: &mut dyn FnMut(&mut Context)) -> Response {
        if self.ctx.pointer.pending_key.is_none()
            && let Some(name) = self.group_name.as_deref()
        {
            self.ctx.pointer.pending_key =
                Some(crate::runtime::hashed_focus_key(("slt-group", name)));
        }
        let focused_self = match self.ctx.commands.last() {
            Some(Command::FocusMarker(id)) => self.ctx.rollback.focused_widget_id == Some(*id),
            _ => false,
        };
        let interaction_id = self.ctx.next_interaction_id();
        self.ctx.mark_pointer_flags(
            interaction_id,
            self.pointer_flags,
            self.scroll_state_id,
            self.pointer_shape,
        );
        let resolved_gap: i32 = match direction {
            Direction::Column => self.row_gap.map(saturating_gap).unwrap_or(self.gap),
            Direction::Row => self.col_gap.map(saturating_gap).unwrap_or(self.gap),
        };
        let resolved_cross_gap: i32 = self.row_gap.map(saturating_gap).unwrap_or(self.gap);

        let group_name = self.group_name.take();
        let is_group_container = group_name.is_some();
        let states = self.state_styles;
        let (hovered, active) = if states.uses_pointer() || is_group_container {
            (
                self.ctx.response_for(interaction_id).hovered,
                states.uses_active() && self.ctx.slot_active(interaction_id),
            )
        } else {
            (false, false)
        };
        let in_hovered_group = if is_group_container {
            hovered
        } else if self.ctx.rollback.group_stack.is_empty() {
            false
        } else {
            self.ctx
                .rollback
                .group_hover_stack
                .last()
                .copied()
                .unwrap_or(false)
        };

        let resolved_bg = if self.ctx.rollback.dark_mode {
            self.dark_bg.or(self.bg)
        } else {
            self.bg
        };
        let resolved_border_style = if self.ctx.rollback.dark_mode {
            self.dark_border_style.unwrap_or(self.border_style)
        } else {
            self.border_style
        };
        let group_bg = if in_hovered_group {
            self.group_hover_bg.or(resolved_bg)
        } else {
            resolved_bg
        };
        let group_border_style = if in_hovered_group {
            self.group_hover_border_style
                .unwrap_or(resolved_border_style)
        } else {
            resolved_border_style
        };
        let pre_closure = StateFlags {
            hovered,
            focus_within: focused_self,
            focused: focused_self,
            active,
        };
        let (bg_color, border_style, text_color) =
            states.resolve(pre_closure, group_bg, group_border_style, self.text_color);
        self.text_color = text_color;
        if is_group_container {
            self.ctx.rollback.group_hover_stack.push(hovered);
        }
        let focus_start = self.ctx.rollback.focus_count;

        if self.shrink_flag {
            self.ctx.commands.push(Command::ShrinkMarker);
        }

        if self.wrap_flag {
            self.ctx
                .commands
                .push(Command::WrapMarker(resolved_cross_gap));
        }
        if let Some(basis) = self.basis {
            self.ctx.commands.push(Command::BasisMarker(basis));
        }

        if self.content_bg {
            self.ctx.commands.push(Command::ContentBackgroundMarker);
        }

        let begin_index = self.ctx.commands.len();
        if let Some(scroll_offset) = self.scroll_offset {
            self.ctx
                .commands
                .push(Command::BeginScrollable(BeginScrollableArgs {
                    grow: self.grow,
                    direction,
                    border: self.border,
                    border_sides: self.border_sides,
                    border_style,
                    bg_color,
                    align: self.align,
                    align_self: self.align_self_value,
                    justify: self.justify,
                    gap: resolved_gap,
                    padding: self.padding,
                    margin: self.margin,
                    constraints: self.constraints,
                    title: self.title.map(Box::new),
                    scroll_offset,
                    scroll_offset_x: self.scroll_offset_x.unwrap_or(0),
                    scroll_follow_focus: self.scroll_follow_focus,
                    scroll_state_id: self.scroll_state_id,
                    group_name,
                }));
        } else {
            self.ctx
                .commands
                .push(Command::BeginContainer(BeginContainerArgs {
                    direction,
                    gap: resolved_gap,
                    align: self.align,
                    align_self: self.align_self_value,
                    justify: self.justify,
                    border: self.border,
                    border_sides: self.border_sides,
                    border_style,
                    bg_color,
                    padding: self.padding,
                    margin: self.margin,
                    constraints: self.constraints,
                    title: self.title.map(Box::new),
                    grow: self.grow,
                    group_name,
                }));
        }
        self.ctx.rollback.text_color_stack.push(self.text_color);
        let theme_save = self.theme_override.map(|t| {
            let prev = self.ctx.theme;
            self.ctx.theme = t;
            self.ctx.rollback.dark_mode = t.is_dark;
            (prev, prev.is_dark)
        });
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(self.ctx)));
        if let Some((prev, prev_dark)) = theme_save {
            self.ctx.theme = prev;
            self.ctx.rollback.dark_mode = prev_dark;
        }
        self.ctx.rollback.text_color_stack.pop();
        self.ctx.commands.push(Command::EndContainer);
        self.ctx.rollback.last_text_idx = None;
        if let Err(panic) = result {
            std::panic::resume_unwind(panic);
        }

        if states.uses_focus_within() && !focused_self {
            let focus_end = self.ctx.rollback.focus_count;
            let within = self
                .ctx
                .rollback
                .focused_widget_id
                .is_some_and(|id| id >= focus_start && id < focus_end);
            if within {
                let flags = StateFlags {
                    focus_within: true,
                    ..pre_closure
                };
                let (bg, border, _) = states.resolve(flags, group_bg, group_border_style, None);
                match self.ctx.commands.get_mut(begin_index) {
                    Some(Command::BeginContainer(args)) => {
                        args.bg_color = bg;
                        args.border_style = border;
                    }
                    Some(Command::BeginScrollable(args)) => {
                        args.bg_color = bg;
                        args.border_style = border;
                    }
                    _ => {}
                }
            }
        }

        if is_group_container {
            self.ctx.rollback.group_stack.pop();
            self.ctx.rollback.group_hover_stack.pop();
            self.ctx.rollback.group_count = self.ctx.rollback.group_count.saturating_sub(1);
        }

        self.ctx.response_for(interaction_id)
    }
}

impl Context {
    #[doc = " Render `f` with every widget inside disabled when `disabled` is"]
    #[doc = " `true` (HTML `<fieldset disabled>` / the `disabled` attribute)."]
    pub fn disabled<R>(&mut self, disabled: bool, f: impl FnOnce(&mut Context) -> R) -> R {
        if !disabled {
            return f(self);
        }
        let start = self.commands.len();
        self.rollback.disabled_depth += 1;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(self)));
        self.rollback.disabled_depth = self.rollback.disabled_depth.saturating_sub(1);
        let out = match result {
            Ok(out) => out,
            Err(panic) => std::panic::resume_unwind(panic),
        };
        let dim = self.theme.text_dim;
        for command in &mut self.commands[start..] {
            match command {
                Command::Text { style, .. } | Command::Link { style, .. } => style.fg = Some(dim),
                Command::RichText { segments, .. } => {
                    for (_, style) in segments {
                        style.fg = Some(dim);
                    }
                }
                Command::BeginContainer(args) if args.border.is_some() => {
                    args.border_style.fg = Some(dim);
                }
                Command::BeginScrollable(args) if args.border.is_some() => {
                    args.border_style.fg = Some(dim);
                }
                _ => {}
            }
        }
        out
    }

    #[doc = " Whether widgets rendered now are inside a [`disabled`](Self::disabled)"]
    #[doc = " scope. Use it in custom widgets to skip input handling."]
    pub fn is_disabled(&self) -> bool {
        self.rollback.disabled_depth > 0
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct StateFlags {
    hovered: bool,
    focus_within: bool,
    focused: bool,
    active: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct StateStyles {
    pub(crate) hover_bg: Option<Color>,
    pub(crate) hover_fg: Option<Color>,
    pub(crate) hover_border_fg: Option<Color>,
    pub(crate) focus_bg: Option<Color>,
    pub(crate) focus_fg: Option<Color>,
    pub(crate) focus_border_fg: Option<Color>,
    pub(crate) focus_within_bg: Option<Color>,
    pub(crate) focus_within_border_fg: Option<Color>,
    pub(crate) active_bg: Option<Color>,
    pub(crate) active_fg: Option<Color>,
    pub(crate) active_border_fg: Option<Color>,
}

impl StateStyles {
    fn uses_hover(&self) -> bool {
        self.hover_bg.is_some() || self.hover_fg.is_some() || self.hover_border_fg.is_some()
    }

    fn uses_active(&self) -> bool {
        self.active_bg.is_some() || self.active_fg.is_some() || self.active_border_fg.is_some()
    }

    fn uses_pointer(&self) -> bool {
        self.uses_hover() || self.uses_active()
    }

    fn uses_focus_within(&self) -> bool {
        self.focus_within_bg.is_some() || self.focus_within_border_fg.is_some()
    }

    fn resolve(
        &self,
        flags: StateFlags,
        bg: Option<Color>,
        border: Style,
        fg: Option<Color>,
    ) -> (Option<Color>, Style, Option<Color>) {
        let mut bg = bg;
        let mut border = border;
        let mut fg = fg;
        let mut layer = |on: bool,
                         layer_bg: Option<Color>,
                         layer_fg: Option<Color>,
                         layer_border: Option<Color>| {
            if !on {
                return;
            }
            bg = layer_bg.or(bg);
            fg = layer_fg.or(fg);
            if let Some(color) = layer_border {
                border.fg = Some(color);
            }
        };
        layer(
            flags.hovered,
            self.hover_bg,
            self.hover_fg,
            self.hover_border_fg,
        );
        layer(
            flags.focus_within,
            self.focus_within_bg,
            None,
            self.focus_within_border_fg,
        );
        layer(
            flags.focused,
            self.focus_bg,
            self.focus_fg,
            self.focus_border_fg,
        );
        layer(
            flags.active,
            self.active_bg,
            self.active_fg,
            self.active_border_fg,
        );
        (bg, border, fg)
    }
}

#[cfg(test)]
mod canvas_geometry_tests {

    use super::*;

    #[test]
    fn filled_triangle_paints_expected_interior() {
        let mut canvas = CanvasContext::new(20, 20);
        canvas.filled_triangle(2, 2, 18, 4, 6, 18);

        let lines = canvas.render();
        let inside_row = 8 / 4;
        let outside_row = 0;
        assert!(lines.len() > inside_row);
        assert!(lines.len() > outside_row);

        let inside: String = lines[inside_row].iter().map(|(s, _)| s.as_str()).collect();
        assert!(
            inside.chars().any(|c| c != '\u{2800}' && c != ' '),
            "expected filled glyphs inside triangle, got: {inside:?}"
        );
    }

    #[test]
    fn filled_triangle_handles_tall_triangle_without_panic() {
        let mut canvas = CanvasContext::new(8, 50);
        canvas.filled_triangle(0, 0, 15, 0, 8, 199);
        let lines = canvas.render();
        assert_eq!(lines.len(), 50);
    }

    #[test]
    fn filled_triangle_degenerate_horizontal_is_safe() {
        let mut canvas = CanvasContext::new(20, 20);
        canvas.filled_triangle(0, 0, 10, 0, 19, 0);
        let _ = canvas.render();
    }

    #[test]
    fn isqrt_i64_matches_floor_sqrt_for_small_values() {
        for n in 0i64..=10_000 {
            let expected = (n as f64).sqrt().floor() as isize;
            assert_eq!(isqrt_i64(n), expected, "mismatch at n={n}");
        }
    }

    #[test]
    fn isqrt_i64_handles_perfect_squares_and_boundaries() {
        for k in 0i64..=4096 {
            assert_eq!(isqrt_i64(k * k), k as isize);
            if k > 0 {
                assert_eq!(isqrt_i64(k * k - 1), (k - 1) as isize);
            }
        }
    }

    #[test]
    fn isqrt_i64_clamps_non_positive_to_zero() {
        assert_eq!(isqrt_i64(0), 0);
        assert_eq!(isqrt_i64(-1), 0);
        assert_eq!(isqrt_i64(i64::MIN), 0);
    }

    #[test]
    fn filled_circle_renders_without_panic_and_is_non_empty() {
        let mut canvas = CanvasContext::new(20, 20);
        canvas.filled_circle(10, 10, 6);
        let lines = canvas.render();
        let any_filled = lines
            .iter()
            .flatten()
            .any(|(s, _)| s.chars().any(|c| c != '\u{2800}' && c != ' '));
        assert!(any_filled, "filled_circle produced empty output");
    }

    #[test]
    fn canvas_labels_respect_grapheme_cell_width() {
        let mut canvas = CanvasContext::new(4, 1);
        canvas.print(0, 0, "界A");

        let lines = canvas.render();
        let rendered: String = lines[0].iter().map(|(text, _)| text.as_str()).collect();
        assert_eq!(rendered, "界A\u{2800}");
        assert_eq!(UnicodeWidthStr::width(rendered.as_str()), 4);
    }

    #[test]
    fn canvas_labels_do_not_render_partial_wide_graphemes() {
        let mut canvas = CanvasContext::new(2, 1);
        canvas.print(2, 0, "A界");

        let lines = canvas.render();
        let rendered: String = lines[0].iter().map(|(text, _)| text.as_str()).collect();
        assert_eq!(rendered, "\u{2800}A");
        assert_eq!(UnicodeWidthStr::width(rendered.as_str()), 2);
    }

    #[test]
    fn scroll_offset_is_crate_internal_api() {
        let _ = ContainerBuilder::scroll_offset;
    }

    #[test]
    fn draw_precomputed_accepts_borrowed_local_data() {
        let label = String::from("borrowed");
        let mut backend = crate::TestBackend::new(20, 3);
        backend.render(|ui| {
            ui.container()
                .w(8)
                .h(1)
                .draw_precomputed(8, 1, |buffer, rect| {
                    buffer.set_string(rect.x, rect.y, &label, crate::Style::new());
                })
                .expect("small snapshot geometry is valid");
        });
        backend.assert_contains("borrowed");
    }

    #[test]
    fn draw_precomputed_rejects_pathological_source_geometry() {
        let mut state = crate::FrameState::default();
        let mut ui = crate::Context::new(Vec::new(), 20, 3, &mut state, crate::Theme::dark());
        let result = ui
            .container()
            .draw_precomputed(u32::MAX, u32::MAX, |_, _| {});
        assert!(result.is_err());
    }

    #[test]
    fn draw_with_fallback_recovers_inside_the_raw_region() {
        let mut backend = crate::TestBackend::new(24, 3);
        backend.render(|ui| {
            ui.container().w(20).h(1).draw_with_fallback(
                |_, _| panic!("raw draw failed"),
                |buffer, rect, message| {
                    buffer.set_string(rect.x, rect.y, message, crate::Style::new());
                },
            );
        });
        backend.assert_contains("raw draw failed");
    }
}

#[cfg(test)]
mod flex_wrap_tests {

    use crate::test_utils::TestBackend;

    #[test]
    fn wrap_row_flows_overflow_to_second_line() {
        let mut tb = TestBackend::new(12, 4);
        tb.render(|ui| {
            let _ = ui.container().wrap().col_gap(1).row(|ui| {
                ui.text("alpha");
                ui.text("bravo");
                ui.text("gamma");
            });
        });

        tb.assert_line_contains(0, "alpha");
        tb.assert_line_contains(0, "bravo");
        tb.assert_line_contains(1, "gamma");
    }

    #[test]
    fn no_wrap_row_keeps_single_line() {
        let mut tb = TestBackend::new(12, 4);
        tb.render(|ui| {
            let _ = ui.container().col_gap(1).row(|ui| {
                ui.text("alpha");
                ui.text("bravo");
                ui.text("gamma");
            });
        });

        tb.assert_line_contains(0, "alpha");
        assert_eq!(tb.line(1), "");
    }
}

#[cfg(test)]
mod cached_region_tests {

    use crate::event::Event;
    use crate::test_utils::{EventBuilder, TestBackend};
    use std::cell::Cell;

    #[test]
    fn cached_region_byte_identical_on_first_frame() {
        let mut cached = TestBackend::new(40, 6);
        cached.render(|ui| {
            let _ = ui.container().cached(7, |ui| {
                ui.text("static chrome line one");
                ui.text("static chrome line two");
            });
        });

        let mut plain = TestBackend::new(40, 6);
        plain.render(|ui| {
            let _ = ui.container().col(|ui| {
                ui.text("static chrome line one");
                ui.text("static chrome line two");
            });
        });

        assert_eq!(
            cached.buffer().snapshot_format(),
            plain.buffer().snapshot_format(),
            "cached region must render byte-identically to an uncached container"
        );
    }

    #[test]
    fn cached_region_hit_on_unchanged_key_body_still_runs() {
        let mut tb = TestBackend::new(40, 4);
        let runs = Cell::new(0u32);
        let hits = Cell::new(0u32);
        let misses = Cell::new(0u32);

        let frame = |tb: &mut TestBackend| {
            tb.render(|ui| {
                let _ = ui.container().cached(99, |ui| {
                    runs.set(runs.get() + 1);
                    ui.text("stable");
                });
                hits.set(ui.region_cache_hits());
                misses.set(ui.region_cache_misses());
            });
        };

        frame(&mut tb);
        assert_eq!(runs.get(), 1, "first frame runs the body");
        assert_eq!(misses.get(), 1, "first frame is a miss");
        assert_eq!(hits.get(), 0);
        tb.assert_contains("stable");

        frame(&mut tb);
        assert_eq!(runs.get(), 2, "body re-runs every frame regardless of hit");
        assert_eq!(hits.get(), 1, "unchanged key on the second frame is a hit");
        assert_eq!(misses.get(), 0);
        tb.assert_contains("stable");
    }

    #[test]
    fn cached_region_miss_on_key_change() {
        let mut tb = TestBackend::new(40, 4);
        let hits = Cell::new(0u32);
        let misses = Cell::new(0u32);

        tb.render(|ui| {
            let _ = ui.container().cached(1, |ui| {
                ui.text("first");
            });
            hits.set(ui.region_cache_hits());
            misses.set(ui.region_cache_misses());
        });
        assert_eq!(misses.get(), 1);
        tb.assert_contains("first");

        tb.render(|ui| {
            let _ = ui.container().cached(2, |ui| {
                ui.text("second");
            });
            hits.set(ui.region_cache_hits());
            misses.set(ui.region_cache_misses());
        });
        assert_eq!(hits.get(), 0, "changed key is not a hit");
        assert_eq!(misses.get(), 1, "changed key is a miss");
        tb.assert_contains("second");
    }

    #[test]
    fn cached_region_invalidates_on_resize() {
        let mut tb = TestBackend::new(40, 4);
        let hits = Cell::new(0u32);

        tb.render(|ui| {
            let _ = ui.container().cached(5, |ui| {
                ui.text("body");
            });
        });
        tb.render(|ui| {
            let _ = ui.container().cached(5, |ui| {
                ui.text("body");
            });
            hits.set(ui.region_cache_hits());
        });
        assert_eq!(hits.get(), 1, "same key without resize is a hit");

        tb.render_with_events(vec![Event::Resize(60, 8)], 0, 0, |ui| {
            let _ = ui.container().cached(5, |ui| {
                ui.text("body");
            });
            hits.set(ui.region_cache_hits());
        });
        assert_eq!(hits.get(), 0, "resize forces a cache miss for all regions");
    }

    #[test]
    fn cached_region_preserves_focus_and_hit_map() {
        let mut tb = TestBackend::new(30, 5);
        let clicked = Cell::new(false);

        tb.render(|ui| {
            let _ = ui.container().cached(3, |ui| {
                let _ = ui.button("Go");
            });
        });

        tb.render_with_events(EventBuilder::new().click(2, 0).build(), 0, 1, |ui| {
            let _ = ui.container().cached(3, |ui| {
                let resp = ui.button("Go");
                if resp.clicked {
                    clicked.set(true);
                }
            });
        });
        assert!(
            clicked.get(),
            "button inside a cached region must still receive clicks across hit frames"
        );
    }

    #[test]
    fn cached_region_raw_draw_replays() {
        let mut tb = TestBackend::new(20, 3);

        let frame = |tb: &mut TestBackend| {
            tb.render(|ui| {
                let _ = ui.container().cached(8, |ui| {
                    ui.container().w(5).h(1).draw(|buf, rect| {
                        buf.set_string(rect.x, rect.y, "XXXXX", crate::style::Style::new());
                    });
                });
            });
        };

        frame(&mut tb);
        tb.assert_contains("XXXXX");

        frame(&mut tb);
        tb.assert_contains("XXXXX");
    }

    #[test]
    fn cached_regions_do_not_collide_per_call_site() {
        let mut tb = TestBackend::new(40, 6);
        let hits = Cell::new(0u32);
        let misses = Cell::new(0u32);

        tb.render(|ui| {
            let _ = ui.container().cached(10, |ui| {
                ui.text("region A");
            });
            let _ = ui.container().cached(20, |ui| {
                ui.text("region B");
            });
        });

        tb.render(|ui| {
            let _ = ui.container().cached(10, |ui| {
                ui.text("region A");
            });
            let _ = ui.container().cached(21, |ui| {
                ui.text("region B2");
            });
            hits.set(ui.region_cache_hits());
            misses.set(ui.region_cache_misses());
        });
        assert_eq!(hits.get(), 1, "region A unchanged → exactly one hit");
        assert_eq!(misses.get(), 1, "region B changed → exactly one miss");
        tb.assert_contains("region A");
        tb.assert_contains("region B2");
    }
}

#[cfg(test)]
mod gap_saturation_tests {
    use super::*;
    use crate::test_utils::TestBackend;
    use proptest::prelude::*;

    #[test]
    fn every_public_gap_boundary_saturates() {
        let mut state = FrameState::default();
        let mut ui = Context::new(Vec::new(), 20, 5, &mut state, Theme::dark());

        assert_eq!(ui.container().gap(u32::MAX).gap, i32::MAX);
        assert_eq!(ui.container().gap_overlap(u32::MAX).gap, -i32::MAX);
        assert_eq!(ui.container().xs_gap(u32::MAX).gap, i32::MAX);

        let _ = ui.container().row_gap(u32::MAX).col(|_| {});
        let _ = ui.container().col_gap(u32::MAX).row(|_| {});
        let begin_gaps: Vec<i32> = ui
            .commands
            .iter()
            .filter_map(|command| match command {
                Command::BeginContainer(args) => Some(args.gap),
                _ => None,
            })
            .collect();
        assert_eq!(begin_gaps, vec![i32::MAX, i32::MAX]);
    }

    proptest! {
        #[test]
        fn public_and_breakpoint_gaps_never_flip_sign(value in any::<u32>()) {
            let mut state = FrameState::default();
            let mut ui = Context::new(Vec::new(), 20, 5, &mut state, Theme::dark());
            let public = ui.container().gap(value).gap;
            let breakpoint = ui.container().xs_gap(value).gap;

            prop_assert!(public >= 0);
            prop_assert_eq!(public, breakpoint);
            prop_assert_eq!(public, value.min(i32::MAX as u32) as i32);
            prop_assert_eq!(saturating_overlap(value), -public);
        }

        #[test]
        fn arbitrary_large_overlaps_render_without_panicking(value in any::<u32>()) {
            let mut tb = TestBackend::new(8, 2);
            tb.render(|ui| {
                let _ = ui.container().gap_overlap(value).row(|ui| {
                    let _ = ui.container().w(4).col(|ui| { ui.text("left"); });
                    let _ = ui.container().w(4).col(|ui| { ui.text("right"); });
                });
            });
        }
    }
}
