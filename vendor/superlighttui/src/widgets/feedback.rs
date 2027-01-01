use super::*;

#[doc = " State for toast notification display."]
#[derive(Debug, Clone)]
pub struct ToastState {
    #[doc = " Active toast messages, ordered oldest-first."]
    pub messages: Vec<ToastMessage>,
}

#[doc = " A single toast notification message."]
#[derive(Debug, Clone)]
pub struct ToastMessage {
    #[doc = " The text content of the notification."]
    pub text: String,
    #[doc = " Severity level, used to choose the display color."]
    pub level: ToastLevel,
    #[doc = " The tick at which this message was created."]
    pub created_tick: u64,
    #[doc = " How many ticks the message remains visible."]
    pub duration_ticks: u64,
}

impl Default for ToastMessage {
    fn default() -> Self {
        Self {
            text: String::new(),
            level: ToastLevel::Info,
            created_tick: 0,
            duration_ticks: 30,
        }
    }
}

#[doc = " Severity level for a [`ToastMessage`]."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastLevel {
    #[doc = " Informational message (primary color)."]
    Info,
    #[doc = " Success message (success color)."]
    Success,
    #[doc = " Warning message (warning color)."]
    Warning,
    #[doc = " Error message (error color)."]
    Error,
}

#[doc = " Severity level for alert widgets."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertLevel {
    #[doc = " Informational alert."]
    Info,
    #[doc = " Success alert."]
    Success,
    #[doc = " Warning alert."]
    Warning,
    #[doc = " Error alert."]
    Error,
}

impl ToastState {
    #[doc = " Create an empty toast state with no messages."]
    pub fn new() -> Self {
        Self {
            messages: Vec::new(),
        }
    }

    #[doc = " Push an informational toast visible for 30 ticks."]
    pub fn info(&mut self, text: impl Into<String>, tick: u64) {
        self.push(text, ToastLevel::Info, tick, 30);
    }

    #[doc = " Push a success toast visible for 30 ticks."]
    pub fn success(&mut self, text: impl Into<String>, tick: u64) {
        self.push(text, ToastLevel::Success, tick, 30);
    }

    #[doc = " Push a warning toast visible for 50 ticks."]
    pub fn warning(&mut self, text: impl Into<String>, tick: u64) {
        self.push(text, ToastLevel::Warning, tick, 50);
    }

    #[doc = " Push an error toast visible for 80 ticks."]
    pub fn error(&mut self, text: impl Into<String>, tick: u64) {
        self.push(text, ToastLevel::Error, tick, 80);
    }

    #[doc = " Push a toast with a custom level and duration."]
    pub fn push(
        &mut self,
        text: impl Into<String>,
        level: ToastLevel,
        tick: u64,
        duration_ticks: u64,
    ) {
        self.messages.push(ToastMessage {
            text: text.into(),
            level,
            created_tick: tick,
            duration_ticks,
        });
    }

    #[doc = " Remove all messages whose display duration has elapsed."]
    pub fn cleanup(&mut self, current_tick: u64) {
        self.messages.retain(|message| {
            current_tick < message.created_tick.saturating_add(message.duration_ticks)
        });
    }
}

impl Default for ToastState {
    fn default() -> Self {
        Self::new()
    }
}

#[doc = " Named throbber preset for [`SpinnerState`]."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpinnerPreset {
    #[doc = " Braille dots: `⠋ ⠙ ⠹ ⠸ ⠼ ⠴ ⠦ ⠧ ⠇ ⠏`."]
    Dots,
    #[doc = " ASCII line: `| / - \\`."]
    Line,
    #[doc = " Moon phases: `🌑 🌒 🌓 🌔 🌕 🌖 🌗 🌘`."]
    Moon,
    #[doc = " Bouncing bar between brackets: `(●    )` … `(    ●)` and back."]
    Bounce,
    #[doc = " Quarter-circle arc: `◜ ◠ ◝ ◞ ◡ ◟`."]
    Circle,
    #[doc = " Travelling braille dot: `⠁ ⠂ ⠄ ⡀ ⢀ ⠠ ⠐ ⠈`."]
    Points,
    #[doc = " Half-circle arc: `◜ ◠ ◝ ◞ ◡ ◟`."]
    Arc,
    #[doc = " Toggle pulse: `⊶ ⊷`."]
    Toggle,
    #[doc = " Clockwise arrow: `← ↖ ↑ ↗ → ↘ ↓ ↙`."]
    Arrow,
}

#[doc = " State for an animated spinner widget."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpinnerState {
    chars: &'static [char],
}

static DOTS_CHARS: &[char] = &['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];

static LINE_CHARS: &[char] = &['|', '/', '-', '\\'];

static MOON_CHARS: &[char] = &['🌑', '🌒', '🌓', '🌔', '🌕', '🌖', '🌗', '🌘'];

static BOUNCE_CHARS: &[char] = &['⠁', '⠂', '⠄', '⠂'];

static CIRCLE_CHARS: &[char] = &['◜', '◠', '◝', '◞', '◡', '◟'];

static POINTS_CHARS: &[char] = &['⠁', '⠂', '⠄', '⡀', '⢀', '⠠', '⠐', '⠈'];

static ARC_CHARS: &[char] = &['◜', '◠', '◝', '◞', '◡', '◟'];

static TOGGLE_CHARS: &[char] = &['⊶', '⊷'];

static ARROW_CHARS: &[char] = &['←', '↖', '↑', '↗', '→', '↘', '↓', '↙'];

impl SpinnerState {
    #[doc = " Create a dots-style spinner using braille characters."]
    pub fn dots() -> Self {
        Self { chars: DOTS_CHARS }
    }

    #[doc = " Create a line-style spinner using ASCII characters."]
    pub fn line() -> Self {
        Self { chars: LINE_CHARS }
    }

    #[doc = " Create a moon-phase spinner."]
    pub fn moon() -> Self {
        Self { chars: MOON_CHARS }
    }

    #[doc = " Create a bouncing single-dot spinner."]
    pub fn bounce() -> Self {
        Self {
            chars: BOUNCE_CHARS,
        }
    }

    #[doc = " Create a quarter-circle arc spinner."]
    pub fn circle() -> Self {
        Self {
            chars: CIRCLE_CHARS,
        }
    }

    #[doc = " Create a travelling braille-dot (\"points\") spinner."]
    pub fn points() -> Self {
        Self {
            chars: POINTS_CHARS,
        }
    }

    #[doc = " Create a half-circle arc spinner."]
    pub fn arc() -> Self {
        Self { chars: ARC_CHARS }
    }

    #[doc = " Create a two-frame toggle/pulse spinner."]
    pub fn toggle() -> Self {
        Self {
            chars: TOGGLE_CHARS,
        }
    }

    #[doc = " Create a rotating-arrow spinner."]
    pub fn arrow() -> Self {
        Self { chars: ARROW_CHARS }
    }

    #[doc = " Create a spinner from a named [`SpinnerPreset`]."]
    pub fn preset(preset: SpinnerPreset) -> Self {
        match preset {
            SpinnerPreset::Dots => Self::dots(),
            SpinnerPreset::Line => Self::line(),
            SpinnerPreset::Moon => Self::moon(),
            SpinnerPreset::Bounce => Self::bounce(),
            SpinnerPreset::Circle => Self::circle(),
            SpinnerPreset::Points => Self::points(),
            SpinnerPreset::Arc => Self::arc(),
            SpinnerPreset::Toggle => Self::toggle(),
            SpinnerPreset::Arrow => Self::arrow(),
        }
    }

    #[doc = " Number of distinct frames in this spinner's cycle."]
    pub fn frame_count(&self) -> usize {
        self.chars.len()
    }

    #[doc = " Return the spinner character for the given tick."]
    pub fn frame(&self, tick: u64) -> char {
        if self.chars.is_empty() {
            return ' ';
        }
        self.chars[tick as usize % self.chars.len()]
    }
}

impl Default for SpinnerState {
    fn default() -> Self {
        Self::dots()
    }
}

#[doc = " Optional configuration for [`Context::slider_with`](crate::Context::slider_with)."]
#[derive(Debug, Clone)]
pub struct SliderOpts {
    pub(crate) label: String,
    pub(crate) range: std::ops::RangeInclusive<f64>,
    pub(crate) step: Option<f64>,
}

impl SliderOpts {
    #[doc = " Create slider options with an automatic step of one twentieth of the span."]
    pub fn new(label: impl Into<String>, range: std::ops::RangeInclusive<f64>) -> Self {
        Self {
            label: label.into(),
            range,
            step: None,
        }
    }

    #[doc = " Set an explicit finite positive keyboard step."]
    #[must_use]
    pub fn step(mut self, step: f64) -> Self {
        self.step = Some(normalize_numeric_step(step));
        self
    }
}

#[cfg(test)]
mod spinner_tests {
    use super::{SpinnerPreset, SpinnerState};

    fn cycle(s: &SpinnerState) -> Vec<char> {
        (0..s.frame_count() as u64).map(|t| s.frame(t)).collect()
    }

    #[test]
    fn existing_presets_unchanged() {
        assert_eq!(
            cycle(&SpinnerState::dots()),
            vec!['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏']
        );
        assert_eq!(cycle(&SpinnerState::line()), vec!['|', '/', '-', '\\']);
        assert_eq!(SpinnerState::default(), SpinnerState::dots());
    }

    #[test]
    fn new_presets_have_expected_lengths() {
        assert_eq!(SpinnerState::dots().frame_count(), 10);
        assert_eq!(SpinnerState::line().frame_count(), 4);
        assert_eq!(SpinnerState::moon().frame_count(), 8);
        assert_eq!(SpinnerState::bounce().frame_count(), 4);
        assert_eq!(SpinnerState::circle().frame_count(), 6);
        assert_eq!(SpinnerState::points().frame_count(), 8);
        assert_eq!(SpinnerState::arc().frame_count(), 6);
        assert_eq!(SpinnerState::toggle().frame_count(), 2);
        assert_eq!(SpinnerState::arrow().frame_count(), 8);
    }

    #[test]
    fn new_presets_yield_expected_sequences() {
        assert_eq!(
            cycle(&SpinnerState::moon()),
            vec!['🌑', '🌒', '🌓', '🌔', '🌕', '🌖', '🌗', '🌘']
        );
        assert_eq!(cycle(&SpinnerState::bounce()), vec!['⠁', '⠂', '⠄', '⠂']);
        assert_eq!(
            cycle(&SpinnerState::circle()),
            vec!['◜', '◠', '◝', '◞', '◡', '◟']
        );
        assert_eq!(
            cycle(&SpinnerState::points()),
            vec!['⠁', '⠂', '⠄', '⡀', '⢀', '⠠', '⠐', '⠈']
        );
        assert_eq!(
            cycle(&SpinnerState::arc()),
            vec!['◜', '◠', '◝', '◞', '◡', '◟']
        );
        assert_eq!(cycle(&SpinnerState::toggle()), vec!['⊶', '⊷']);
        assert_eq!(
            cycle(&SpinnerState::arrow()),
            vec!['←', '↖', '↑', '↗', '→', '↘', '↓', '↙']
        );
    }

    #[test]
    fn frame_cycles_modulo_length() {
        let s = SpinnerState::arrow();
        let n = s.frame_count() as u64;
        assert_eq!(s.frame(0), s.frame(n));
        assert_eq!(s.frame(1), s.frame(n + 1));
        assert_eq!(s.frame(n - 1), '↙');
        assert_eq!(s.frame(n), '←');
    }

    #[test]
    fn frame_advances_through_sequence() {
        let s = SpinnerState::toggle();
        assert_eq!(s.frame(0), '⊶');
        assert_eq!(s.frame(1), '⊷');
        assert_eq!(s.frame(2), '⊶');
        assert_eq!(s.frame(3), '⊷');
    }

    #[test]
    fn preset_matches_named_constructor() {
        let cases = [
            (SpinnerPreset::Dots, SpinnerState::dots()),
            (SpinnerPreset::Line, SpinnerState::line()),
            (SpinnerPreset::Moon, SpinnerState::moon()),
            (SpinnerPreset::Bounce, SpinnerState::bounce()),
            (SpinnerPreset::Circle, SpinnerState::circle()),
            (SpinnerPreset::Points, SpinnerState::points()),
            (SpinnerPreset::Arc, SpinnerState::arc()),
            (SpinnerPreset::Toggle, SpinnerState::toggle()),
            (SpinnerPreset::Arrow, SpinnerState::arrow()),
        ];
        for (preset, expected) in cases {
            assert_eq!(SpinnerState::preset(preset), expected);
        }
    }

    #[test]
    fn frame_handles_large_tick_without_panicking() {
        let s = SpinnerState::moon();
        let n = s.frame_count() as u64;
        assert_eq!(s.frame(u64::MAX), s.frame(u64::MAX % n));
    }
}

#[doc = " Response from [`Context::gauge`](crate::Context::gauge) and"]
#[doc = " [`Context::line_gauge`](crate::Context::line_gauge)."]
#[derive(Debug, Clone, Default)]
#[must_use = "GaugeResponse contains interaction state — check .hovered or .ratio"]
pub struct GaugeResponse {
    #[doc = " The row-level interaction response."]
    pub response: Response,
    #[doc = " The clamped ratio that was rendered (always `0.0..=1.0`)."]
    pub ratio: f64,
}

impl std::ops::Deref for GaugeResponse {
    type Target = Response;
    fn deref(&self) -> &Response {
        &self.response
    }
}
