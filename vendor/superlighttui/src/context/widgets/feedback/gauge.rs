use super::*;

const DEFAULT_GAUGE_WIDTH: u32 = 20;

impl Context {
    #[doc = " Begin building a block-fill progress bar with optional centered label."]
    pub fn gauge(&mut self, ratio: f64) -> Gauge<'_> {
        Gauge::new(self, ratio)
    }

    #[doc = " Begin building a single-line gauge with configurable fill/empty chars."]
    pub fn line_gauge(&mut self, ratio: f64) -> LineGauge<'_> {
        LineGauge::new(self, ratio)
    }
}

#[doc = " Block-fill gauge builder. Auto-renders on `Drop`."]
pub struct Gauge<'a> {
    ctx: Option<&'a mut Context>,
    ratio: f64,
    label: Option<String>,
    width: Option<u32>,
    color: Option<Color>,
}

#[expect(
    clippy::return_self_not_must_use,
    reason = "the widget call already recorded the element (or renders on drop); modifiers edit it in place, so a statement-terminated chain is the intended use"
)]
impl<'a> Gauge<'a> {
    fn new(ctx: &'a mut Context, ratio: f64) -> Self {
        Self {
            ctx: Some(ctx),
            ratio,
            label: None,
            width: None,
            color: None,
        }
    }

    #[doc = " Set the centered inline label. Empty string is treated as \"no label\"."]
    pub fn label(mut self, label: impl Into<String>) -> Self {
        let label = label.into();
        if label.is_empty() {
            self.label = None;
        } else {
            self.label = Some(label);
        }
        self
    }

    #[doc = " Set the bar width in terminal cells (default: 20)."]
    pub fn width(mut self, w: u32) -> Self {
        self.width = Some(w);
        self
    }

    #[doc = " Override the auto-tiered color with a fixed color."]
    pub fn color(mut self, c: Color) -> Self {
        self.color = Some(c);
        self
    }

    #[doc = " Render now and return the [`GaugeResponse`]."]
    pub fn show(mut self) -> GaugeResponse {
        let Some(ctx) = self.ctx.take() else {
            return GaugeResponse::default();
        };
        render_gauge(
            ctx,
            self.ratio,
            self.width.unwrap_or(DEFAULT_GAUGE_WIDTH),
            self.label.as_deref().unwrap_or(""),
            self.color,
        )
    }
}

impl Drop for Gauge<'_> {
    fn drop(&mut self) {
        if let Some(ctx) = self.ctx.take() {
            let _ = render_gauge(
                ctx,
                self.ratio,
                self.width.unwrap_or(DEFAULT_GAUGE_WIDTH),
                self.label.as_deref().unwrap_or(""),
                self.color,
            );
        }
    }
}

#[doc = " Single-line gauge builder. Auto-renders on `Drop`."]
pub struct LineGauge<'a> {
    ctx: Option<&'a mut Context>,
    ratio: f64,
    label: Option<String>,
    width: Option<u32>,
    filled: char,
    empty: char,
}

#[expect(
    clippy::return_self_not_must_use,
    reason = "the widget call already recorded the element (or renders on drop); modifiers edit it in place, so a statement-terminated chain is the intended use"
)]
impl<'a> LineGauge<'a> {
    fn new(ctx: &'a mut Context, ratio: f64) -> Self {
        Self {
            ctx: Some(ctx),
            ratio,
            label: None,
            width: None,
            filled: '━',
            empty: '─',
        }
    }

    #[doc = " Set the trailing label, appended after the bar."]
    pub fn label(mut self, label: impl Into<String>) -> Self {
        let label = label.into();
        if label.is_empty() {
            self.label = None;
        } else {
            self.label = Some(label);
        }
        self
    }

    #[doc = " Set the bar width in terminal cells (default: 20)."]
    pub fn width(mut self, w: u32) -> Self {
        self.width = Some(w);
        self
    }

    #[doc = " Set the filled character (default: `'━'`)."]
    pub fn filled(mut self, ch: char) -> Self {
        self.filled = ch;
        self
    }

    #[doc = " Set the empty character (default: `'─'`)."]
    pub fn empty(mut self, ch: char) -> Self {
        self.empty = ch;
        self
    }

    #[doc = " Render now and return the [`GaugeResponse`]."]
    pub fn show(mut self) -> GaugeResponse {
        let Some(ctx) = self.ctx.take() else {
            return GaugeResponse::default();
        };
        render_line_gauge(
            ctx,
            self.ratio,
            self.width.unwrap_or(DEFAULT_GAUGE_WIDTH),
            self.filled,
            self.empty,
            self.label.as_deref(),
        )
    }
}

impl Drop for LineGauge<'_> {
    fn drop(&mut self) {
        if let Some(ctx) = self.ctx.take() {
            let _ = render_line_gauge(
                ctx,
                self.ratio,
                self.width.unwrap_or(DEFAULT_GAUGE_WIDTH),
                self.filled,
                self.empty,
                self.label.as_deref(),
            );
        }
    }
}

fn render_gauge(
    ctx: &mut Context,
    ratio: f64,
    width: u32,
    label: &str,
    color_override: Option<Color>,
) -> GaugeResponse {
    let response = ctx.interaction();
    let clamped = finite_gauge_ratio(ratio);
    let width = width.max(1);
    let bar = compose_block_bar(clamped, width, label);
    let color = color_override.unwrap_or_else(|| gauge_color_for(ctx, clamped));
    ctx.styled(bar, Style::new().fg(color));
    GaugeResponse {
        response,
        ratio: clamped,
    }
}

fn render_line_gauge(
    ctx: &mut Context,
    ratio: f64,
    width: u32,
    filled: char,
    empty: char,
    label: Option<&str>,
) -> GaugeResponse {
    let response = ctx.interaction();
    let clamped = finite_gauge_ratio(ratio);
    let width = width.max(1);
    let bar = compose_line_bar(clamped, width, filled, empty, label);
    let color = gauge_color_for(ctx, clamped);
    ctx.styled(bar, Style::new().fg(color));
    GaugeResponse {
        response,
        ratio: clamped,
    }
}

fn finite_gauge_ratio(ratio: f64) -> f64 {
    if ratio.is_finite() {
        ratio.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn gauge_color_for(ctx: &Context, ratio: f64) -> Color {
    if ratio >= 0.80 {
        ctx.theme.error
    } else if ratio >= 0.50 {
        ctx.theme.warning
    } else {
        ctx.theme.success
    }
}

enum LabelMode<'a> {
    #[doc = " Overlay the label on top of the bar, centered. If the bar is too narrow"]
    #[doc = " to fit `label_w + 2`, the label is omitted entirely (not truncated)."]
    Centered(&'a str),
    #[doc = " Append the label after the bar, separated by a single space. Empty or"]
    #[doc = " missing labels emit nothing."]
    Trailing(Option<&'a str>),
}

fn filled_cells(ratio: f64, width: u32) -> u32 {
    let count = (ratio * f64::from(width)).round() as u32;
    count.min(width)
}

fn compose_bar(
    ratio: f64,
    width: u32,
    fill_ch: char,
    empty_ch: char,
    mode: LabelMode<'_>,
) -> String {
    let width_usize = width as usize;
    let filled = filled_cells(ratio, width);

    if let LabelMode::Centered(label) = mode
        && !label.is_empty()
    {
        let label_w = crate::width::unicode_width(label);
        if label_w + 2 <= width_usize {
            let mut cells: Vec<String> = Vec::with_capacity(width_usize);
            for i in 0..width {
                cells.push(if i < filled {
                    fill_ch.to_string()
                } else {
                    empty_ch.to_string()
                });
            }
            let label_start = (width_usize.saturating_sub(label_w)) / 2;
            crate::chart::write_text_cells(&mut cells, label_start, label);
            return cells.concat();
        }
    }

    let trailing = match mode {
        LabelMode::Trailing(Some(lbl)) if !lbl.is_empty() => Some(lbl),
        _ => None,
    };
    let mut out = String::with_capacity(
        width_usize * fill_ch.len_utf8().max(empty_ch.len_utf8())
            + trailing.map_or(0, |s| s.len() + 1),
    );
    for _ in 0..filled {
        out.push(fill_ch);
    }
    for _ in 0..width.saturating_sub(filled) {
        out.push(empty_ch);
    }
    if let Some(lbl) = trailing {
        out.push(' ');
        out.push_str(lbl);
    }
    out
}

fn compose_block_bar(ratio: f64, width: u32, label: &str) -> String {
    compose_bar(ratio, width, '█', '░', LabelMode::Centered(label))
}

fn compose_line_bar(
    ratio: f64,
    width: u32,
    filled: char,
    empty: char,
    label: Option<&str>,
) -> String {
    compose_bar(ratio, width, filled, empty, LabelMode::Trailing(label))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_bar_no_label() {
        let bar = compose_block_bar(0.5, 10, "");
        assert_eq!(bar, "█████░░░░░");
    }

    #[test]
    fn block_bar_with_label() {
        let bar = compose_block_bar(0.5, 12, "50%");
        assert!(bar.contains("50%"), "label visible: {bar}");
        assert_eq!(UnicodeWidthStr::width(bar.as_str()), 12);
    }

    #[test]
    fn block_bar_cjk_label_keeps_exact_cell_width() {
        let bar = compose_block_bar(0.5, 12, "한글");
        assert!(bar.contains("한글"));
        assert_eq!(UnicodeWidthStr::width(bar.as_str()), 12);
    }

    #[test]
    fn block_bar_omits_label_when_too_narrow() {
        let bar = compose_block_bar(0.5, 6, "12345");
        assert!(!bar.contains("12345"));
        assert_eq!(UnicodeWidthStr::width(bar.as_str()), 6);
    }

    #[test]
    fn line_bar_default_chars() {
        let bar = compose_line_bar(0.5, 10, '━', '─', None);
        assert_eq!(bar, "━━━━━─────");
    }

    #[test]
    fn line_bar_appends_label() {
        let bar = compose_line_bar(1.0, 4, '#', '.', Some("done"));
        assert_eq!(bar, "#### done");
    }

    #[test]
    fn block_bar_f64_precision() {
        let bar = compose_block_bar(1.0 / 3.0, 30, "");
        let filled = bar.chars().filter(|&c| c == '█').count();
        assert_eq!(filled, 10);
    }

    #[test]
    fn non_finite_gauge_ratios_resolve_to_zero_in_response() {
        let mut backend = crate::TestBackend::new(30, 4);
        let mut gauge_ratio = 1.0;
        let mut line_ratio = 1.0;
        backend.render(|ui| {
            gauge_ratio = ui.gauge(f64::NAN).show().ratio;
            line_ratio = ui.line_gauge(f64::INFINITY).show().ratio;
        });
        assert_eq!(gauge_ratio, 0.0);
        assert_eq!(line_ratio, 0.0);
    }
}
