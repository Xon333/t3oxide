use super::*;

#[doc = " Direction for bar chart rendering."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarDirection {
    #[doc = " Bars grow horizontally (default, current behavior)."]
    Horizontal,
    #[doc = " Bars grow vertically from bottom to top."]
    Vertical,
}

#[doc = " A single bar in a styled bar chart."]
#[derive(Debug, Clone)]
pub struct Bar {
    #[doc = " Display label for this bar."]
    pub label: String,
    #[doc = " Numeric value."]
    pub value: f64,
    #[doc = " Bar color. If None, uses theme.primary."]
    pub color: Option<Color>,
    #[doc = " Optional text label displayed on the bar."]
    pub text_value: Option<String>,
    #[doc = " Optional style for the value text."]
    pub value_style: Option<Style>,
}

impl Bar {
    #[doc = " Create a new bar with a label and value."]
    pub fn new(label: impl Into<String>, value: f64) -> Self {
        Self {
            label: label.into(),
            value,
            color: None,
            text_value: None,
            value_style: None,
        }
    }

    #[doc = " Set the bar color."]
    #[must_use]
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    #[doc = " Set the display text for this bar's value."]
    #[must_use]
    pub fn text_value(mut self, text: impl Into<String>) -> Self {
        self.text_value = Some(text.into());
        self
    }

    #[doc = " Set the style for the value text."]
    #[must_use]
    pub fn value_style(mut self, style: Style) -> Self {
        self.value_style = Some(style);
        self
    }
}

#[doc = " Configuration for bar chart rendering."]
#[derive(Debug, Clone, Copy)]
pub struct BarChartConfig {
    #[doc = " Bar direction (horizontal or vertical)."]
    pub direction: BarDirection,
    #[doc = " Width of each bar in cells."]
    pub bar_width: u16,
    #[doc = " Gap between bars in the same group."]
    pub bar_gap: u16,
    #[doc = " Gap between bar groups."]
    pub group_gap: u16,
    #[doc = " Optional maximum value for scaling."]
    pub max_value: Option<f64>,
}

impl Default for BarChartConfig {
    fn default() -> Self {
        Self {
            direction: BarDirection::Horizontal,
            bar_width: 1,
            bar_gap: 0,
            group_gap: 2,
            max_value: None,
        }
    }
}

impl BarChartConfig {
    #[doc = " Set the bar direction."]
    pub fn direction(&mut self, direction: BarDirection) -> &mut Self {
        self.direction = direction;
        self
    }

    #[doc = " Set the width of each bar in cells."]
    pub fn bar_width(&mut self, bar_width: u16) -> &mut Self {
        self.bar_width = bar_width.max(1);
        self
    }

    #[doc = " Set the gap between bars."]
    pub fn bar_gap(&mut self, bar_gap: u16) -> &mut Self {
        self.bar_gap = bar_gap;
        self
    }

    #[doc = " Set the gap between bar groups."]
    pub fn group_gap(&mut self, group_gap: u16) -> &mut Self {
        self.group_gap = group_gap;
        self
    }

    #[doc = " Set the maximum value for bar scaling."]
    pub fn max_value(&mut self, max_value: f64) -> &mut Self {
        self.max_value = Some(max_value);
        self
    }
}

#[doc = " A group of bars rendered together (for grouped bar charts)."]
#[derive(Debug, Clone)]
pub struct BarGroup {
    #[doc = " Group label displayed below the bars."]
    pub label: String,
    #[doc = " Bars in this group."]
    pub bars: Vec<Bar>,
}

impl BarGroup {
    #[doc = " Create a new bar group with a label and bars."]
    pub fn new(label: impl Into<String>, bars: Vec<Bar>) -> Self {
        Self {
            label: label.into(),
            bars,
        }
    }
}
