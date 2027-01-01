use super::Context;

pub(crate) const TERMINAL_META_KEY: &str = "__slt_terminal_meta";
pub(crate) const CLIPBOARD_STATUS_KEY: &str = "__slt_clipboard_status";

#[doc = " Taskbar / tab progress indicator, reported through `OSC 9;4`."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Progress {
    #[doc = " Normal progress at the given fraction (`OSC 9;4;1;<percent>`)."]
    Normal(f32),
    #[doc = " Error state at the given fraction (`OSC 9;4;2;<percent>`)."]
    Error(f32),
    #[doc = " Busy without a known fraction (`OSC 9;4;3`)."]
    Indeterminate,
    #[doc = " Paused / warning state at the given fraction (`OSC 9;4;4;<percent>`)."]
    Paused(f32),
}

impl Progress {
    #[cfg(feature = "crossterm")]
    pub(crate) fn osc_params(self) -> (u8, u8) {
        fn percent(fraction: f32) -> u8 {
            let fraction = if fraction.is_nan() { 0.0 } else { fraction };
            (fraction.clamp(0.0, 1.0) * 100.0).round() as u8
        }
        match self {
            Progress::Normal(f) => (1, percent(f)),
            Progress::Error(f) => (2, percent(f)),
            Progress::Indeterminate => (3, 0),
            Progress::Paused(f) => (4, percent(f)),
        }
    }
}

#[doc = " Hardware cursor shape, set through DECSCUSR (`CSI <n> SP q`)."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CursorShape {
    #[doc = " The terminal's configured default shape (`CSI 0 SP q`)."]
    #[default]
    Default,
    #[doc = " Blinking block (`CSI 1 SP q`)."]
    BlinkingBlock,
    #[doc = " Steady block (`CSI 2 SP q`)."]
    SteadyBlock,
    #[doc = " Blinking underline (`CSI 3 SP q`)."]
    BlinkingUnderline,
    #[doc = " Steady underline (`CSI 4 SP q`)."]
    SteadyUnderline,
    #[doc = " Blinking vertical bar (`CSI 5 SP q`)."]
    BlinkingBar,
    #[doc = " Steady vertical bar (`CSI 6 SP q`)."]
    SteadyBar,
}

impl CursorShape {
    #[cfg(feature = "crossterm")]
    pub(crate) fn decscusr(self) -> u8 {
        match self {
            CursorShape::Default => 0,
            CursorShape::BlinkingBlock => 1,
            CursorShape::SteadyBlock => 2,
            CursorShape::BlinkingUnderline => 3,
            CursorShape::SteadyUnderline => 4,
            CursorShape::BlinkingBar => 5,
            CursorShape::SteadyBar => 6,
        }
    }
}

#[doc = " State reported through the program-status protocol (`OSC 7501`)."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProgramState {
    #[doc = " Waiting for input or work."]
    Idle,
    #[doc = " Actively working; may carry a progress percentage."]
    Working,
    #[doc = " Blocked on the user (permission, question, authentication)."]
    Blocked,
    #[doc = " Finished successfully. The terminal keeps this record after exit."]
    Done,
    #[doc = " Finished with an error. The terminal keeps this record after exit."]
    Error,
}

impl ProgramState {
    #[cfg(feature = "crossterm")]
    pub(crate) fn wire(self) -> &'static str {
        match self {
            ProgramState::Idle => "idle",
            ProgramState::Working => "working",
            ProgramState::Blocked => "blocked",
            ProgramState::Done => "done",
            ProgramState::Error => "error",
        }
    }
}

#[doc = " What the user needs to provide before a blocked program can continue."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProgramKind {
    #[doc = " Authorize an action."]
    Permission,
    #[doc = " Answer a question."]
    Question,
    #[doc = " Provide authentication."]
    Auth,
}

impl ProgramKind {
    #[cfg(feature = "crossterm")]
    pub(crate) fn wire(self) -> &'static str {
        match self {
            Self::Permission => "permission",
            Self::Question => "question",
            Self::Auth => "auth",
        }
    }
}

#[doc = " Program status record for the `OSC 7501` protocol"]
#[doc = " (<https://www.superlogical.com/rex/docs/build/program-status>)."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProgramStatus {
    #[doc = " Reported state."]
    pub state: ProgramState,
    #[doc = " Percentage `0..=100`, meaningful with [`ProgramState::Working`] and"]
    #[doc = " [`ProgramState::Blocked`]. `None` means indeterminate."]
    pub progress: Option<u8>,
    #[doc = " One human-readable line. Control characters are replaced and the text"]
    #[doc = " is truncated to the protocol's 2048-byte limit before encoding."]
    pub message: Option<String>,
    #[doc = " Stable program ID used by the terminal for grouping and display."]
    pub app: Option<String>,
    #[doc = " The required input when the program is blocked."]
    pub kind: Option<ProgramKind>,
}

impl ProgramStatus {
    #[doc = " Create a status record with no progress and no message."]
    pub fn new(state: ProgramState) -> Self {
        Self {
            state,
            progress: None,
            message: None,
            app: None,
            kind: None,
        }
    }

    #[doc = " Attach a progress percentage (clamped to `100`)."]
    #[must_use]
    pub fn progress(mut self, percent: u8) -> Self {
        self.progress = Some(percent.min(100));
        self
    }

    #[doc = " Attach a one-line message."]
    #[must_use]
    pub fn message(mut self, message: impl Into<String>) -> Self {
        self.message = Some(message.into());
        self
    }

    #[doc = " Set the program ID. The wire format accepts 1–32 ASCII alphanumeric or `_.+-` bytes."]
    #[must_use]
    pub fn app(mut self, app: impl Into<String>) -> Self {
        self.app = Some(app.into());
        self
    }

    #[doc = " Set the type of required input for a blocked program."]
    #[must_use]
    pub fn kind(mut self, kind: ProgramKind) -> Self {
        self.kind = Some(kind);
        self
    }
}

#[doc = " Outcome of the most recent clipboard write (`OSC 52`), visible for one"]
#[doc = " frame through [`Context::clipboard_status`]."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardStatus {
    #[doc = " The sequence was written and flushed."]
    Sent,
    #[doc = " The UTF-8 payload exceeded [`crate::RunConfig::clipboard_max_bytes`]"]
    #[doc = " and nothing was written."]
    TooLarge {
        #[doc = " Payload size in bytes."]
        bytes: usize,
        #[doc = " Configured limit in bytes."]
        max: usize,
    },
    #[doc = " Writing or flushing the sequence failed."]
    WriteFailed(std::io::ErrorKind),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct TerminalMeta {
    pub(crate) title: Option<String>,
    pub(crate) progress: Option<Progress>,
    pub(crate) status: Option<ProgramStatus>,
    pub(crate) cursor_shape: CursorShape,
    pub(crate) pointer_shape: Option<crate::PointerShape>,
}

type NamedStates = std::collections::HashMap<&'static str, Box<dyn std::any::Any>>;

pub(crate) fn terminal_meta(named_states: &NamedStates) -> Option<&TerminalMeta> {
    named_states
        .get(TERMINAL_META_KEY)
        .and_then(|boxed| boxed.downcast_ref::<TerminalMeta>())
}

pub(crate) fn store_clipboard_status(
    named_states: &mut NamedStates,
    status: Option<ClipboardStatus>,
) {
    match status {
        Some(status) => {
            named_states.insert(CLIPBOARD_STATUS_KEY, Box::new(status));
        }
        None => {
            named_states.remove(CLIPBOARD_STATUS_KEY);
        }
    }
}

impl Context {
    fn terminal_meta_mut(&mut self) -> &mut TerminalMeta {
        let entry = self
            .named_states
            .entry(TERMINAL_META_KEY)
            .or_insert_with(|| Box::new(TerminalMeta::default()) as Box<dyn std::any::Any>);
        if !entry.is::<TerminalMeta>() {
            *entry = Box::new(TerminalMeta::default());
        }
        entry
            .downcast_mut::<TerminalMeta>()
            .expect("terminal meta slot holds TerminalMeta")
    }

    #[doc = " Set the terminal window / tab title (`OSC 2`)."]
    pub fn set_title(&mut self, title: impl Into<String>) {
        let title = title.into();
        let meta = self.terminal_meta_mut();
        if meta.title.as_deref() != Some(title.as_str()) {
            meta.title = Some(title);
        }
    }

    #[doc = " Set or clear the taskbar / tab progress indicator (`OSC 9;4`)."]
    pub fn set_progress(&mut self, progress: Option<Progress>) {
        self.terminal_meta_mut().progress = progress;
    }

    #[doc = " Set or clear the program status record (`OSC 7501`)."]
    pub fn set_status(&mut self, status: Option<ProgramStatus>) {
        let meta = self.terminal_meta_mut();
        if meta.status != status {
            meta.status = status;
        }
    }

    #[doc = " Set the hardware cursor shape (DECSCUSR)."]
    pub fn set_cursor_shape(&mut self, shape: CursorShape) {
        self.terminal_meta_mut().cursor_shape = shape;
    }

    #[doc = " Title recorded by [`set_title`](Self::set_title), if any."]
    pub fn terminal_title(&self) -> Option<&str> {
        terminal_meta(&self.named_states).and_then(|meta| meta.title.as_deref())
    }

    #[doc = " Progress recorded by [`set_progress`](Self::set_progress)."]
    pub fn terminal_progress(&self) -> Option<Progress> {
        terminal_meta(&self.named_states).and_then(|meta| meta.progress)
    }

    #[doc = " Status recorded by [`set_status`](Self::set_status)."]
    pub fn program_status(&self) -> Option<&ProgramStatus> {
        terminal_meta(&self.named_states).and_then(|meta| meta.status.as_ref())
    }

    #[doc = " Cursor shape recorded by [`set_cursor_shape`](Self::set_cursor_shape)."]
    pub fn cursor_shape(&self) -> CursorShape {
        terminal_meta(&self.named_states)
            .map(|meta| meta.cursor_shape)
            .unwrap_or_default()
    }

    #[doc = " Outcome of the clipboard write performed after the previous frame."]
    pub fn clipboard_status(&self) -> Option<ClipboardStatus> {
        self.named_states
            .get(CLIPBOARD_STATUS_KEY)
            .and_then(|boxed| boxed.downcast_ref::<ClipboardStatus>())
            .copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TestBackend;

    #[test]
    fn issue_468_setters_are_observable_on_test_backend() {
        let mut tb = TestBackend::new(10, 2);
        tb.render(|ui| {
            assert_eq!(ui.terminal_title(), None);
            assert_eq!(ui.cursor_shape(), CursorShape::Default);
            ui.set_title("one");
            ui.set_progress(Some(Progress::Normal(0.4)));
            ui.set_status(Some(ProgramStatus::new(ProgramState::Working).progress(7)));
            ui.set_cursor_shape(CursorShape::SteadyBar);
        });
        tb.render(|ui| {
            assert_eq!(ui.terminal_title(), Some("one"));
            assert_eq!(ui.terminal_progress(), Some(Progress::Normal(0.4)));
            assert_eq!(
                ui.program_status().map(|s| (s.state, s.progress)),
                Some((ProgramState::Working, Some(7)))
            );
            assert_eq!(ui.cursor_shape(), CursorShape::SteadyBar);
            assert_eq!(ui.clipboard_status(), None);
            ui.set_progress(None);
            ui.set_status(None);
        });
        tb.render(|ui| {
            assert_eq!(ui.terminal_progress(), None);
            assert!(ui.program_status().is_none());
        });
    }

    #[cfg(feature = "crossterm")]
    #[test]
    fn issue_468_progress_params_clamp_and_round() {
        assert_eq!(Progress::Normal(0.4).osc_params(), (1, 40));
        assert_eq!(Progress::Error(2.0).osc_params(), (2, 100));
        assert_eq!(Progress::Paused(-1.0).osc_params(), (4, 0));
        assert_eq!(Progress::Normal(f32::NAN).osc_params(), (1, 0));
        assert_eq!(Progress::Indeterminate.osc_params(), (3, 0));
        assert_eq!(
            ProgramStatus::new(ProgramState::Idle)
                .progress(250)
                .progress,
            Some(100)
        );
    }
}
