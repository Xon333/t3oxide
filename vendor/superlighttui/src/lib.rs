#![doc = " SuperLightTUI (SLT) — an immediate-mode, flexbox-layout terminal UI"]
#![doc = " library. Small core. Zero `unsafe`."]
#![cfg_attr(not(test), forbid(unsafe_code))]
#![cfg_attr(test, deny(unsafe_code))]
#![warn(missing_docs)]
#![warn(unreachable_pub)]
#![deny(clippy::unwrap_in_result)]
#![warn(clippy::unwrap_used)]
#![warn(clippy::dbg_macro)]
#![warn(clippy::print_stdout)]
#![warn(clippy::print_stderr)]
#![warn(clippy::return_self_not_must_use)]
#![warn(clippy::missing_panics_doc)]
#![cfg_attr(docsrs, feature(doc_cfg))]

#[doc = " Animation primitives: tween, spring, keyframes, sequence, stagger."]
pub mod anim;
#[doc = " Double-buffered cell grid with clip stack and diff tracking."]
pub mod buffer;
#[doc = " Terminal cell representation."]
pub mod cell;
#[doc = " Chart and data visualization widgets."]
pub mod chart;
#[doc = " UI context, container builder, and widget rendering."]
pub mod context;
#[doc = " Input events (keyboard, mouse, resize, paste)."]
pub mod event;
#[doc = " Half-block image rendering."]
pub mod halfblock;
#[cfg(feature = "crossterm")]
mod iterm;
#[doc = " Keyboard shortcut mapping."]
pub mod keymap;
#[doc = " Flexbox layout engine and command tree."]
pub mod layout;
#[doc = " Color palettes (Tailwind-style)."]
pub mod palette;
#[cfg(feature = "ratatui")]
#[cfg_attr(docsrs, doc(cfg(feature = "ratatui")))]
pub mod ratatui_compat;
#[doc = " Rectangular region type used throughout SLT layout."]
pub mod rect;
#[cfg(feature = "crossterm")]
mod sixel;
#[doc = " Styling: colors, borders, padding, margins, themes, constraints."]
pub mod style;
#[doc = " Tree-sitter syntax highlighting integration."]
pub mod syntax;
#[cfg(feature = "crossterm")]
mod terminal;
#[doc = " Headless test utilities for unit-testing TUI closures."]
pub mod test_utils;
#[doc = " Widget state types (list, table, input, select, etc.)."]
pub mod widgets;
mod width;

use std::io;
use std::time::Duration;

mod clock;
mod runtime;

pub use context::PointerShape;
#[cfg(all(feature = "crossterm", feature = "async"))]
#[cfg_attr(docsrs, doc(cfg(all(feature = "crossterm", feature = "async"))))]
pub use runtime::{AsyncRunError, AsyncRunHandle, AsyncSender, run_async, run_async_with};
pub use runtime::{DebugLayer, MouseMode, RunConfig};
#[cfg(feature = "crossterm")]
#[cfg_attr(docsrs, doc(cfg(feature = "crossterm")))]
pub use runtime::{run, run_inline, run_inline_with, run_static, run_static_with, run_with};

#[cfg(all(test, feature = "crossterm"))]
pub(crate) use runtime::localize_inline_events;
#[cfg(feature = "crossterm")]
pub(crate) use runtime::sanitize_terminal_text;
#[cfg(feature = "async")]
pub(crate) use runtime::with_recoverable_panics;
pub(crate) use runtime::{
    DOUBLE_CLICK_WINDOW, FrameState, KEYMAP_REGISTRY_NAMED_STATE_KEY, LayoutFeedbackState,
    STATIC_LOG_NAMED_STATE_KEY, catch_recoverable_unwind, run_frame, run_frame_kernel,
};
#[cfg(test)]
pub(crate) use runtime::{clear_frame_layout_cache, input_frame};

#[doc = " Re-export of the [`crossterm`] crate (issue #278) so callers can name the"]
#[doc = " input type accepted by [`event::from_crossterm`] without depending on — and"]
#[doc = " risking a version mismatch against — crossterm directly."]
#[cfg(feature = "crossterm")]
#[cfg_attr(docsrs, doc(cfg(feature = "crossterm")))]
pub use crossterm;

#[doc(hidden)]
pub use layout::__bench_dim_buffer_around;
#[doc(hidden)]
pub use layout::__bench_wrap_segments;
#[cfg(feature = "crossterm")]
#[doc(hidden)]
pub use terminal::__bench_flush_buffer_diff;
#[cfg(feature = "crossterm")]
#[doc(hidden)]
pub use terminal::__bench_flush_buffer_diff_mut;
#[cfg(feature = "crossterm")]
#[doc(hidden)]
pub use terminal::__bench_flush_buffer_diff_mut_with_buf;
#[cfg(feature = "crossterm")]
#[doc(hidden)]
pub use terminal::__bench_flush_kitty;
#[cfg(feature = "crossterm")]
#[doc(hidden)]
pub use terminal::{__BenchKittyFixture, __bench_new_kitty_fixture};
#[cfg(feature = "crossterm")]
#[doc(hidden)]
pub use terminal::{__BenchSprixelFixture, __bench_flush_sprixels, __bench_new_sprixel_fixture};
#[doc = " Runtime terminal capability probe (issue #264): read-only [`Capabilities`]"]
#[doc = " snapshot plus the [`Blitter`] ladder it drives. Diagnostics-only — image"]
#[doc = " rendering routes through the ladder automatically."]
#[cfg(feature = "crossterm")]
#[cfg_attr(docsrs, doc(cfg(feature = "crossterm")))]
pub use terminal::{Blitter, BlitterSupport, Capabilities, capabilities};
#[cfg(feature = "crossterm")]
#[cfg_attr(docsrs, doc(cfg(feature = "crossterm")))]
pub use terminal::{ColorScheme, detect_color_scheme, read_clipboard};
#[doc = " Concrete crossterm terminal backends, exposed (issue #278) so external"]
#[doc = " integrations can drive SLT's render pipeline with their own event loop —"]
#[doc = " pair with [`event::from_crossterm`]. Most apps should use [`run`] /"]
#[doc = " [`run_inline`], which build and drive these internally."]
#[cfg(feature = "crossterm")]
#[cfg_attr(docsrs, doc(cfg(feature = "crossterm")))]
pub use terminal::{InlineTerminal, Terminal};

pub use crate::test_utils::{EventBuilder, FrameRecord, TestBackend, TestSequence};
#[doc = " PTY/sink test harness for end-to-end escape-byte assertions (issue #274)."]
#[doc = " Gated behind the dev-only `pty-test` feature; absent from default builds."]
#[cfg(feature = "pty-test")]
#[cfg_attr(docsrs, doc(cfg(feature = "pty-test")))]
pub use crate::test_utils::{PtyBackend, PtyFrame};
pub use anim::{Keyframes, LoopMode, Sequence, Spring, Stagger, Tween};
pub use buffer::Buffer;
pub use cell::Cell;
pub use chart::{Candle, ChartBuilder, ChartConfig, Dataset, LegendPosition, Marker};
pub use context::CodeEditor;
#[expect(
    deprecated,
    reason = "re-exports the deprecated ModalOptions alias for one release (#462)"
)]
pub use context::ModalOptions;
pub use context::ModalOpts;
pub use context::Placement;
pub use context::Text;
pub use context::{
    Anchor, Badge, Bar, BarChartConfig, BarDirection, BarGroup, Breadcrumb, Button, CanvasContext,
    CanvasError, CodeBlock, ContainerBuilder, Context, DiffView, Gauge, GutterOpts, Help,
    LineChart, LineGauge, Memo, ProgressBar, Response, Separator, Slider, Stat, State, TreemapItem,
    Widget,
};
pub use context::{
    ClipboardStatus, CursorShape, ProgramKind, ProgramState, ProgramStatus, Progress,
};
#[cfg(feature = "async")]
#[cfg_attr(docsrs, doc(cfg(feature = "async")))]
pub use context::{TaskHandle, TaskOutcome};
pub use event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, ModifierKey, MouseButton, MouseEvent,
    MouseKind,
};
pub use halfblock::HalfBlockImage;
pub use keymap::{Binding, KeyMap, PublishedKeymap, WidgetKeyHelp};
pub use layout::Direction;
pub use palette::Palette;
pub use rect::Rect;
#[cfg(feature = "theme-watch")]
#[cfg_attr(docsrs, doc(cfg(feature = "theme-watch")))]
pub use style::ThemeWatcher;
pub use style::{
    Align, Border, BorderSides, Breakpoint, Color, ColorDepth, ColorParseError, Constraints,
    ContainerStyle, HeightSpec, Justify, Margin, Modifiers, Padding, Spacing, Style, SyntaxPalette,
    Theme, ThemeBuilder, ThemeColor, UnderlineStyle, WidgetColors, WidgetTheme, WidthSpec,
};
#[cfg(feature = "serde")]
#[cfg_attr(docsrs, doc(cfg(feature = "serde")))]
pub use style::{ThemeFile, ThemeLoadError};
#[cfg(feature = "async")]
#[cfg_attr(docsrs, doc(cfg(feature = "async")))]
pub use widgets::AsyncValidation;
pub use widgets::CodeEditorState;
pub use widgets::validators;
pub use widgets::{
    AlertLevel, ApprovalAction, BreadcrumbResponse, ButtonVariant, CalDate, CalendarSelect,
    CalendarState, ChordState, ColorPickerState, CommandPaletteState, ContextItem,
    DEFAULT_CHORD_TIMEOUT_TICKS, DiffColors, DiffKeys, DiffLayout, DiffParseError, DiffResponse,
    DiffState, DirectoryTreeState, FileEntry, FilePickerScanError, FilePickerScanOperation,
    FilePickerScanStatus, FilePickerState, FormField, FormFieldResponse, FormState, GaugeResponse,
    GridColumn, GutterResponse, HighlightRange, HunkAction, HunkDecision, HunkId, ListResponse,
    ListState, MenuBarState, MenuItem, MenuState, ModeState, MultiSelectState, NumberInputState,
    PaginatorState, PaginatorStyle, PaletteCommand, PickerMode, PopoverResponse, RadioState,
    RichLogEntry, RichLogState, SchedulerState, ScreenState, ScrollState, SelectState, SliderOpts,
    SpinnerPreset, SpinnerState, SplitPaneResponse, SplitPaneState, StaticOutput,
    StreamingMarkdownState, StreamingTextState, TableColumn, TableState, TabsState, TextInputState,
    TextareaState, ToastLevel, ToastMessage, ToastState, ToolApprovalState, TreeNode, TreeState,
    Trend, ValidateTrigger, Validator,
};

#[doc = " Hook handle returned by [`Context::use_state`] and"]
#[doc = " [`Context::use_state_keyed`]."]
pub type StateHandle<T> = State<T>;

#[doc = " The common imports for an SLT app: `use slt::prelude::*;`."]
pub mod prelude {
    pub use crate::{
        Align, Border, Button, ButtonVariant, Color, ContainerBuilder, Context, Justify, KeyCode,
        KeyModifiers, Modifiers, MouseMode, Padding, Response, RunConfig, State, StateHandle,
        Style, Text, Theme, WidgetColors,
    };
    pub use crate::{
        CalendarState, CommandPaletteState, FormField, FormState, ListState, MultiSelectState,
        RadioState, ScrollState, SelectState, SpinnerState, SplitPaneState, TableState, TabsState,
        TextInputState, TextareaState, ToastLevel, ToastState, TreeState,
    };
    #[cfg(feature = "crossterm")]
    pub use crate::{run, run_with};
}

#[doc = " Rendering backend for SLT."]
pub trait Backend {
    #[doc = " Returns the current display size as `(width, height)` in cells."]
    fn size(&self) -> (u32, u32);

    #[doc = " Returns a mutable reference to the display buffer."]
    fn buffer_mut(&mut self) -> &mut Buffer;

    #[doc = " Flush the buffer contents to the display."]
    fn flush(&mut self) -> io::Result<()>;

    #[doc = " Returns whether this backend owns a real terminal-style session."]
    #[doc(hidden)]
    fn owns_terminal_session(&self) -> bool {
        false
    }
}

#[doc = " Opaque per-session state that persists between frames."]
pub struct AppState {
    pub(crate) inner: FrameState,
}

impl AppState {
    #[doc = " Create a new empty application state."]
    pub fn new() -> Self {
        Self {
            inner: FrameState::default(),
        }
    }

    #[doc = " Returns the current frame tick count (increments each frame)."]
    pub fn tick(&self) -> u64 {
        self.inner.diagnostics.tick
    }

    #[doc = " Whether input after a focus-navigation boundary awaits the next frame."]
    pub fn has_pending_input(&self) -> bool {
        !self.inner.pending_input.is_empty()
    }

    #[doc = " Returns the smoothed FPS estimate (exponential moving average)."]
    pub fn fps_f64(&self) -> f64 {
        f64::from(self.inner.diagnostics.fps_ema)
    }

    #[doc = " Wall-clock interval between the starts of the two latest frames."]
    pub fn frame_interval(&self) -> Duration {
        self.inner.diagnostics.frame_interval
    }

    #[doc = " Time spent building, laying out and rendering the latest frame."]
    pub fn render_duration(&self) -> Duration {
        self.inner.diagnostics.render_duration
    }

    #[doc = " Time spent presenting the latest frame through the backend."]
    pub fn flush_duration(&self) -> Duration {
        self.inner.diagnostics.flush_duration
    }

    #[doc = " Toggle the debug overlay (same as pressing F12)."]
    pub fn set_debug(&mut self, enabled: bool) {
        self.inner.diagnostics.debug_mode = enabled;
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

#[doc = " Process a single UI frame with a custom [`Backend`]."]
pub fn frame(
    backend: &mut impl Backend,
    state: &mut AppState,
    config: &RunConfig,
    events: &[Event],
    f: &mut impl FnMut(&mut Context),
) -> io::Result<bool> {
    frame_owned(backend, state, config, events.to_vec(), f)
}

#[doc = " Process a single UI frame, taking ownership of the events `Vec` (zero-copy)."]
pub fn frame_owned(
    backend: &mut impl Backend,
    state: &mut AppState,
    config: &RunConfig,
    events: Vec<Event>,
    f: &mut impl FnMut(&mut Context),
) -> io::Result<bool> {
    let terminal_side_effects = backend.owns_terminal_session();
    run_frame(
        backend,
        &mut state.inner,
        config,
        events,
        terminal_side_effects,
        f,
    )
}
