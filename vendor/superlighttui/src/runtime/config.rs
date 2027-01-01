use std::time::Duration;

use crate::{ColorDepth, Theme, style};

#[doc = " How much pointer activity the terminal reports to the app."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseMode {
    #[doc = " No mouse reporting."]
    Off,
    #[doc = " Button presses, releases and wheel events."]
    Click,
    #[doc = " `Click` plus motion while a button is held: drags, split handles,"]
    #[doc = " scrollbar thumbs and the built-in text selection."]
    Drag,
    #[doc = " `Drag` plus every pointer move: hover styling and tooltips. Every"]
    #[doc = " move produces an event and a frame, which costs the most over SSH."]
    Hover,
}

impl From<bool> for MouseMode {
    fn from(enabled: bool) -> Self {
        if enabled { Self::Hover } else { Self::Off }
    }
}

impl MouseMode {
    #[cfg(feature = "crossterm")]
    pub(crate) fn admits(self, event: &crate::Event) -> bool {
        use crate::event::MouseKind;
        let crate::Event::Mouse(mouse) = event else {
            return true;
        };
        match self {
            Self::Off => false,
            Self::Click => !matches!(mouse.kind, MouseKind::Moved | MouseKind::Drag(_)),
            Self::Drag => !matches!(mouse.kind, MouseKind::Moved),
            Self::Hover => true,
        }
    }
}

pub(crate) fn resolve_mouse_mode(explicit: Option<MouseMode>, remote: bool) -> MouseMode {
    match explicit {
        Some(mode) => mode,
        None if remote => MouseMode::Click,
        None => MouseMode::Drag,
    }
}

#[doc = " Configuration for a TUI run loop."]
#[non_exhaustive]
#[must_use = "configure loop behavior before passing to run_with or run_inline_with"]
pub struct RunConfig {
    #[doc = " Isolate Enter, Escape, function/Control/Super keys and pointer activations."]
    pub activation_boundaries: bool,
    #[doc = " How long to wait for input before triggering a tick with no events."]
    pub tick_rate: Duration,
    #[doc = " Mouse reporting mode, or `None` for the automatic default."]
    pub mouse_mode: Option<MouseMode>,
    #[doc = " Whether to enable the Kitty keyboard protocol for enhanced input."]
    pub kitty_keyboard: bool,
    #[doc = " Whether to request modifier-only key events (bare Ctrl/Shift/Alt/Super"]
    #[doc = " presses and releases, with no accompanying character)."]
    pub report_all_keys: bool,
    #[doc = " The color theme applied to all widgets automatically."]
    pub theme: Theme,
    #[doc = " Color depth override."]
    pub color_depth: Option<ColorDepth>,
    #[doc = " Optional maximum frame rate."]
    pub max_fps: Option<u32>,
    #[doc = " Lines scrolled per mouse scroll event. Defaults to 1."]
    pub scroll_speed: u32,
    #[doc = " Optional terminal window title (set via OSC 2)."]
    pub title: Option<String>,
    #[doc = " Default colors applied to all instances of each widget type."]
    pub widget_theme: style::WidgetTheme,
    #[doc = " Whether the runtime intercepts Ctrl+C and exits the loop cleanly."]
    pub handle_ctrl_c: bool,
    #[doc = " Whether the runtime restores the terminal on Ctrl+Z (`SIGTSTP`) and"]
    #[doc = " re-enters it on resume (`SIGCONT`)."]
    pub handle_suspend: bool,
    #[doc = " Maximum number of external async messages delivered to one frame."]
    pub async_message_budget: usize,
    #[doc = " Whether [`Response::clicked`](crate::Response::clicked) fires on the"]
    #[doc = " mouse release instead of the press."]
    pub click_on_release: bool,
    #[doc = " Whether SLT's built-in text selection is active while the mouse is"]
    #[doc = " captured."]
    pub text_selection: bool,
    #[doc = " How long the pointer must rest on a widget before its hover tooltip"]
    #[doc = " ([`Context::tooltip`](crate::Context::tooltip),"]
    #[doc = " [`Response::on_hover`](crate::Response::on_hover)) appears."]
    pub tooltip_delay: Duration,
    #[doc = " Clear the hover state after the pointer has not moved for this long."]
    pub hover_timeout: Option<Duration>,
    #[doc = " Whether [`ContainerBuilder::pointer_shape`](crate::ContainerBuilder::pointer_shape)"]
    #[doc = " requests are written as OSC 22 pointer-shape escapes."]
    pub pointer_shapes: bool,
    #[doc = " Wrap `OSC 52` clipboard writes for tmux / GNU screen passthrough."]
    pub clipboard_passthrough: bool,
    #[doc = " Largest UTF-8 payload, in bytes, sent through `OSC 52`."]
    pub clipboard_max_bytes: usize,
    #[doc = " Treat East Asian Ambiguous characters (`→`, `±`, `①`) as two columns."]
    pub ambiguous_wide: bool,
    #[doc = " Width-conservative flushing for emoji clusters terminals measure"]
    #[doc = " differently. `None` (the default) enables it automatically under"]
    #[doc = " tmux, GNU screen and zellij, or after a width probe mismatch."]
    pub width_conservative: Option<bool>,
    #[doc = " Measure representative emoji clusters with a startup cursor-position"]
    #[doc = " probe. See [`width_probe`](Self::width_probe). Defaults to `false`."]
    pub width_probe: bool,
    #[doc = " Accessible linear output mode for screen readers and pipelines."]
    pub accessible: bool,
    #[doc = " Whether the loop runs a frame on every tick even when nothing changed."]
    pub idle_redraw: bool,
}

impl Default for RunConfig {
    fn default() -> Self {
        Self {
            activation_boundaries: false,
            tick_rate: Duration::from_millis(16),
            mouse_mode: None,
            kitty_keyboard: false,
            report_all_keys: false,
            theme: Theme::dark(),
            color_depth: None,
            max_fps: Some(60),
            scroll_speed: 1,
            title: None,
            widget_theme: style::WidgetTheme::new(),
            handle_ctrl_c: true,
            handle_suspend: true,
            async_message_budget: 100,
            click_on_release: false,
            text_selection: true,
            tooltip_delay: Duration::from_millis(500),
            hover_timeout: None,
            pointer_shapes: false,
            clipboard_passthrough: false,
            clipboard_max_bytes: Self::DEFAULT_CLIPBOARD_MAX_BYTES,
            ambiguous_wide: false,
            width_conservative: None,
            width_probe: false,
            accessible: super::accessible::accessible_from_env(),
            idle_redraw: true,
        }
    }
}

impl RunConfig {
    #[doc = " Enable ordered activation frames without taking ownership of terminal input."]
    pub fn activation_boundaries(mut self, enabled: bool) -> Self {
        self.activation_boundaries = enabled;
        self
    }

    #[doc = " Default [`clipboard_max_bytes`](Self::clipboard_max_bytes): 74,994"]
    #[doc = " bytes, which keeps the base64 payload under 100,000 bytes, the limit"]
    #[doc = " hterm and common OSC 52 helpers enforce."]
    pub const DEFAULT_CLIPBOARD_MAX_BYTES: usize = 74_994;

    #[doc = " Set the tick rate (input polling interval)."]
    pub fn tick_rate(mut self, rate: Duration) -> Self {
        self.tick_rate = rate;
        self
    }

    #[doc = " Shorthand for [`mouse_mode`](Self::mouse_mode): `true` selects"]
    #[doc = " [`MouseMode::Hover`] (every pointer move, as before 0.26) and `false`"]
    #[doc = " selects [`MouseMode::Off`]."]
    pub fn mouse(mut self, enabled: bool) -> Self {
        self.mouse_mode = Some(MouseMode::from(enabled));
        self
    }

    #[doc = " Choose the mouse reporting mode explicitly. See [`MouseMode`]."]
    pub fn mouse_mode(mut self, mode: MouseMode) -> Self {
        self.mouse_mode = Some(mode);
        self
    }

    #[doc = " The mode a fullscreen run loop will request: the explicit"]
    #[doc = " [`mouse_mode`](Self::mouse_mode), else [`MouseMode::Drag`] locally and"]
    #[doc = " [`MouseMode::Click`] in an SSH or mosh session. Inline and static runs"]
    #[doc = " use the explicit mode or [`MouseMode::Off`]; see"]
    #[doc = " [`effective_inline_mouse_mode`](Self::effective_inline_mouse_mode)."]
    pub fn effective_mouse_mode(&self) -> MouseMode {
        static REMOTE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        resolve_mouse_mode(
            self.mouse_mode,
            *REMOTE.get_or_init(crate::context::session_is_remote),
        )
    }

    #[doc = " The mode an inline or static run loop will request: the explicit"]
    #[doc = " [`mouse_mode`](Self::mouse_mode), else [`MouseMode::Off`] so the"]
    #[doc = " terminal keeps its scrollback wheel and native selection. Since 0.26.0."]
    pub fn effective_inline_mouse_mode(&self) -> MouseMode {
        self.mouse_mode.unwrap_or(MouseMode::Off)
    }

    #[doc = " Enable or disable Kitty keyboard protocol."]
    pub fn kitty_keyboard(mut self, enabled: bool) -> Self {
        self.kitty_keyboard = enabled;
        self
    }

    #[doc = " Enable or disable modifier-only key reporting (Kitty"]
    #[doc = " `REPORT_ALL_KEYS_AS_ESCAPE_CODES`)."]
    pub fn report_all_keys(mut self, enabled: bool) -> Self {
        self.report_all_keys = enabled;
        self
    }

    #[doc = " Set the color theme."]
    pub fn theme(mut self, theme: Theme) -> Self {
        self.theme = theme;
        self
    }

    #[doc = " Override the color depth."]
    pub fn color_depth(mut self, depth: ColorDepth) -> Self {
        self.color_depth = Some(depth);
        self
    }

    #[doc = " Set the maximum frame rate."]
    pub fn max_fps(mut self, fps: u32) -> Self {
        self.max_fps = Some(fps);
        self
    }

    #[doc = " Disable the frame rate cap (unlimited FPS)."]
    pub fn no_fps_cap(mut self) -> Self {
        self.max_fps = None;
        self
    }

    #[doc = " Set the maximum number of external async messages delivered per frame."]
    pub fn async_message_budget(mut self, messages: usize) -> Self {
        self.async_message_budget = messages.max(1);
        self
    }

    #[doc = " Set the scroll speed (lines per scroll event)."]
    pub fn scroll_speed(mut self, lines: u32) -> Self {
        self.scroll_speed = lines.max(1);
        self
    }

    #[doc = " Set the terminal window title."]
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    #[doc = " Set default widget colors for all widget types."]
    pub fn widget_theme(mut self, widget_theme: style::WidgetTheme) -> Self {
        self.widget_theme = widget_theme;
        self
    }

    #[doc = " Configure whether the runtime auto-exits on Ctrl+C."]
    pub fn handle_ctrl_c(mut self, enabled: bool) -> Self {
        self.handle_ctrl_c = enabled;
        self
    }

    #[doc = " Configure whether the runtime restores the terminal on Ctrl+Z"]
    #[doc = " (`SIGTSTP`) and re-enters it on resume (`SIGCONT`)."]
    pub fn handle_suspend(mut self, enabled: bool) -> Self {
        self.handle_suspend = enabled;
        self
    }

    #[doc = " Choose whether mouse clicks activate on release instead of press."]
    pub fn click_on_release(mut self, enabled: bool) -> Self {
        self.click_on_release = enabled;
        self
    }

    #[doc = " Enable or disable SLT's built-in text selection and copy-on-release."]
    pub fn text_selection(mut self, enabled: bool) -> Self {
        self.text_selection = enabled;
        self
    }

    #[doc = " Set how long the pointer must rest before a hover tooltip appears."]
    pub fn tooltip_delay(mut self, delay: Duration) -> Self {
        self.tooltip_delay = delay;
        self
    }

    #[doc = " Clear the hover state after `timeout` without pointer motion, or never"]
    #[doc = " with `None`. See [`RunConfig::hover_timeout`]. Since 0.26.0."]
    pub fn hover_timeout(mut self, timeout: Option<Duration>) -> Self {
        self.hover_timeout = timeout;
        self
    }

    #[doc = " Opt in to OSC 22 pointer-shape escapes. See"]
    #[doc = " [`RunConfig::pointer_shapes`]. Since 0.26.0."]
    pub fn pointer_shapes(mut self, enabled: bool) -> Self {
        self.pointer_shapes = enabled;
        self
    }

    #[doc = " Wrap `OSC 52` clipboard writes so they pass through a multiplexer."]
    pub fn clipboard_passthrough(mut self, enabled: bool) -> Self {
        self.clipboard_passthrough = enabled;
        self
    }

    #[doc = " Set the largest UTF-8 payload, in bytes, sent through `OSC 52`."]
    pub fn clipboard_max_bytes(mut self, bytes: usize) -> Self {
        self.clipboard_max_bytes = bytes;
        self
    }

    #[doc = " Treat East Asian Ambiguous characters as two columns wide."]
    pub fn ambiguous_wide(mut self, enabled: bool) -> Self {
        self.ambiguous_wide = enabled;
        self
    }

    #[doc = " Force width-conservative flushing on or off."]
    pub fn width_conservative(mut self, enabled: bool) -> Self {
        self.width_conservative = Some(enabled);
        self
    }

    #[doc = " Measure emoji cluster widths at startup."]
    pub fn width_probe(mut self, enabled: bool) -> Self {
        self.width_probe = enabled;
        self
    }

    #[doc = " Run in accessible linear output mode (issue #469)."]
    pub fn accessible(mut self, enabled: bool) -> Self {
        self.accessible = enabled;
        self
    }
    #[doc = " Choose whether idle ticks still run the frame pipeline (issue #490)."]
    pub fn idle_redraw(mut self, enabled: bool) -> Self {
        self.idle_redraw = enabled;
        self
    }
}
