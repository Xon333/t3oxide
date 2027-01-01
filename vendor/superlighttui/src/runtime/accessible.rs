#[cfg(any(feature = "crossterm", test))]
use std::io;

#[cfg(any(feature = "crossterm", test))]
use crate::width::UnicodeSegmentation;

#[cfg(any(feature = "crossterm", test))]
use super::FrameState;
use crate::Context;
#[cfg(any(feature = "crossterm", test))]
use crate::layout::{Command, Direction};

pub(crate) const A11Y_FRAME_KEY: &str = "__slt_a11y_frame";

pub(crate) const ACCESSIBLE_ENV: &str = "SLT_ACCESSIBLE";

pub(crate) fn accessible_from_env() -> bool {
    std::env::var(ACCESSIBLE_ENV).is_ok_and(|value| env_truthy(&value))
}

fn env_truthy(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum A11yRole {
    #[doc = " Single-line text input."]
    TextField,
    #[doc = " Masked single-line text input. Its value is never recorded."]
    Password,
    #[doc = " Multi-line text input."]
    TextArea,
    #[doc = " Dropdown select."]
    Select,
    #[doc = " Radio group."]
    Radio,
    #[doc = " Multi-select list."]
    MultiSelect,
    #[doc = " Checkbox."]
    CheckBox,
    #[doc = " On/off toggle switch."]
    Switch,
    #[doc = " Yes/No confirmation."]
    Confirm,
    #[doc = " Button."]
    Button,
}

#[cfg(any(feature = "crossterm", test))]
impl A11yRole {
    fn name(self) -> &'static str {
        match self {
            Self::TextField => "text field",
            Self::Password => "password field",
            Self::TextArea => "multi-line text field",
            Self::Select => "select",
            Self::Radio => "radio group",
            Self::MultiSelect => "multi-select list",
            Self::CheckBox => "check box",
            Self::Switch => "switch",
            Self::Confirm => "yes or no question",
            Self::Button => "button",
        }
    }
}

#[cfg_attr(
    not(any(feature = "crossterm", test)),
    expect(
        dead_code,
        reason = "only the native accessible session constructs answers"
    )
)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum A11yAnswer {
    #[doc = " Replace a text value and submit it."]
    Text(String),
    #[doc = " Submit a text field without changing its value."]
    Submit,
    #[doc = " Choose option `n` (zero-based) of a select or radio group."]
    Choice(usize),
    #[doc = " Toggle option `n` (zero-based) of a multi-select."]
    Toggle(usize),
    #[doc = " Set a checkbox, toggle or confirmation."]
    Bool(bool),
    #[doc = " Activate a button."]
    Activate,
}

#[cfg_attr(
    not(any(feature = "crossterm", test)),
    expect(
        dead_code,
        reason = "widgets record this everywhere; only the native accessible session reads it"
    )
)]
#[derive(Debug, Clone, Default)]
pub(crate) struct A11yInfo {
    #[doc = " Widget-intrinsic name (checkbox / button label, confirm question)."]
    pub label: Option<String>,
    pub placeholder: Option<String>,
    #[doc = " Current text value. `None` for masked inputs."]
    pub value: Option<String>,
    pub options: Vec<String>,
    pub selected: Vec<usize>,
    pub checked: Option<bool>,
    pub errors: Vec<String>,
    pub max_len: Option<usize>,
}

#[cfg_attr(
    not(any(feature = "crossterm", test)),
    expect(
        dead_code,
        reason = "widgets record this everywhere; only the native accessible session reads it"
    )
)]
#[derive(Debug, Clone)]
pub(crate) struct A11yNode {
    pub role: A11yRole,
    #[doc = " Focus slot, `None` when focus is suppressed (outside an open modal)."]
    pub slot: Option<usize>,
    pub focused: bool,
    #[doc = " Name set by [`Context::a11y_label`] or a form field label."]
    pub name: Option<String>,
    pub info: A11yInfo,
    #[doc = " Command range the widget emitted; kept out of the text stream."]
    pub start: usize,
    pub end: usize,
}

#[cfg(any(feature = "crossterm", test))]
impl A11yNode {
    fn display_name(&self) -> String {
        let name = self
            .name
            .as_deref()
            .or(self.info.label.as_deref())
            .or(self.info.placeholder.as_deref())
            .map(clean_label)
            .filter(|name| !name.is_empty());
        match name {
            Some(name) => name,
            None => match self.role {
                A11yRole::Password => "Password".to_string(),
                A11yRole::Confirm => "Confirm".to_string(),
                A11yRole::Button => "Button".to_string(),
                _ => "Input".to_string(),
            },
        }
    }

    fn same_widget(&self, other: &Self) -> bool {
        self.role == other.role && self.display_name() == other.display_name()
    }
}

#[cfg(any(feature = "crossterm", test))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum A11yItem {
    Line(String),
    Node(usize),
}

#[derive(Debug, Default)]
pub(crate) struct A11yFrame {
    pub nodes: Vec<A11yNode>,
    pub pending_name: Option<String>,
    #[doc = " Answer for the widget in slot `.0`, taken by that widget."]
    pub answer: Option<(usize, A11yAnswer)>,
    #[cfg(any(feature = "crossterm", test))]
    pub items: Vec<A11yItem>,
}

#[derive(Debug)]
pub(crate) struct A11yBegin {
    start: usize,
    slot: Option<usize>,
    focused: bool,
    name: Option<String>,
    #[doc = " Answer addressed to this widget, if any. Widgets `take()` it."]
    pub answer: Option<A11yAnswer>,
}

impl Context {
    #[doc = " Whether this frame runs in accessible linear output mode."]
    pub fn is_accessible(&self) -> bool {
        self.accessible
    }

    #[doc = " Set the accessible name of the next interactive widget."]
    pub fn a11y_label(&mut self, label: impl Into<String>) -> &mut Self {
        if self.accessible
            && let Some(frame) = self.a11y_frame_mut()
        {
            frame.pending_name = Some(label.into());
        }
        self
    }

    fn a11y_frame_mut(&mut self) -> Option<&mut A11yFrame> {
        self.named_states
            .get_mut(A11Y_FRAME_KEY)
            .and_then(|boxed| boxed.downcast_mut::<A11yFrame>())
    }

    #[inline]
    pub(crate) fn a11y_begin(&mut self, focused: bool) -> Option<A11yBegin> {
        if !self.accessible {
            return None;
        }
        self.a11y_begin_slow(focused)
    }

    #[cold]
    fn a11y_begin_slow(&mut self, focused: bool) -> Option<A11yBegin> {
        let slot = self.rollback.last_focusable_id;
        let start = self.commands.len();
        let frame = self.a11y_frame_mut()?;
        let name = frame.pending_name.take();
        let addressed = focused
            && slot.is_some()
            && frame.answer.as_ref().map(|(target, _)| Some(*target)) == Some(slot);
        let answer = if addressed {
            frame.answer.take().map(|(_, answer)| answer)
        } else {
            None
        };
        Some(A11yBegin {
            start,
            slot,
            focused,
            name,
            answer,
        })
    }

    #[cold]
    pub(crate) fn a11y_end(&mut self, begin: A11yBegin, role: A11yRole, info: A11yInfo) {
        let end = self.commands.len();
        if let Some(frame) = self.a11y_frame_mut() {
            frame.nodes.push(A11yNode {
                role,
                slot: begin.slot,
                focused: begin.focused,
                name: begin.name,
                info,
                start: begin.start,
                end,
            });
        }
    }

    #[cold]
    pub(crate) fn a11y_default_name(&mut self, name: &str) {
        if let Some(frame) = self.a11y_frame_mut()
            && frame.pending_name.is_none()
        {
            frame.pending_name = Some(name.to_string());
        }
    }

    #[cold]
    pub(crate) fn a11y_extend_last(&mut self, start: usize, error: Option<&str>) {
        let end = self.commands.len();
        if let Some(frame) = self.a11y_frame_mut()
            && let Some(node) = frame.nodes.last_mut()
            && node.start >= start
        {
            node.start = start;
            node.end = node.end.max(end);
            if let Some(error) = error
                && !node.info.errors.iter().any(|known| known == error)
            {
                node.info.errors.push(error.to_string());
            }
        }
    }

    #[cfg(any(feature = "crossterm", test))]
    pub(crate) fn a11y_harvest(&mut self) {
        if !self.accessible {
            return;
        }
        let Some(frame) = self
            .named_states
            .get_mut(A11Y_FRAME_KEY)
            .and_then(|boxed| boxed.downcast_mut::<A11yFrame>())
        else {
            return;
        };
        harvest(&self.commands, frame);
        for (message, _, _) in &self.rollback.notification_queue {
            push_plain_lines(&mut frame.items, message);
        }
    }
}

impl Context {
    #[cold]
    pub(crate) fn a11y_end_text_input(
        &mut self,
        begin: A11yBegin,
        state: &crate::widgets::TextInputState,
    ) {
        let mut errors = state.errors().to_vec();
        if errors.is_empty()
            && let Some(error) = &state.validation_error
        {
            errors.push(error.clone());
        }
        let role = if state.masked {
            A11yRole::Password
        } else {
            A11yRole::TextField
        };
        let info = A11yInfo {
            placeholder: non_empty(&state.placeholder),
            value: (!state.masked).then(|| state.value.clone()),
            errors,
            max_len: state.max_length,
            ..A11yInfo::default()
        };
        self.a11y_end(begin, role, info);
    }

    #[cold]
    pub(crate) fn a11y_end_textarea(
        &mut self,
        begin: A11yBegin,
        state: &crate::widgets::TextareaState,
    ) {
        let info = A11yInfo {
            value: Some(state.lines.join("\n")),
            max_len: state.max_length,
            ..A11yInfo::default()
        };
        self.a11y_end(begin, A11yRole::TextArea, info);
    }

    #[cold]
    pub(crate) fn a11y_end_choice(
        &mut self,
        begin: A11yBegin,
        role: A11yRole,
        options: &[String],
        selected: Vec<usize>,
        placeholder: &str,
    ) {
        let info = A11yInfo {
            placeholder: non_empty(placeholder),
            options: options.to_vec(),
            selected,
            ..A11yInfo::default()
        };
        self.a11y_end(begin, role, info);
    }

    #[cold]
    pub(crate) fn a11y_end_labelled(
        &mut self,
        begin: A11yBegin,
        role: A11yRole,
        label: &str,
        checked: Option<bool>,
    ) {
        let info = A11yInfo {
            label: non_empty(label),
            checked,
            ..A11yInfo::default()
        };
        self.a11y_end(begin, role, info);
    }
}

fn non_empty(text: &str) -> Option<String> {
    (!text.trim().is_empty()).then(|| text.to_string())
}

impl A11yBegin {
    pub(crate) fn take_text(begin: Option<&mut Self>) -> Option<Option<String>> {
        match begin?.answer.take()? {
            A11yAnswer::Text(text) => Some(Some(text)),
            A11yAnswer::Submit => Some(None),
            _ => None,
        }
    }

    pub(crate) fn take_choice(begin: Option<&mut Self>) -> Option<usize> {
        match begin?.answer.take()? {
            A11yAnswer::Choice(index) => Some(index),
            _ => None,
        }
    }

    pub(crate) fn take_toggle(begin: Option<&mut Self>) -> Option<usize> {
        match begin?.answer.take()? {
            A11yAnswer::Toggle(index) => Some(index),
            _ => None,
        }
    }

    pub(crate) fn take_bool(begin: Option<&mut Self>) -> Option<bool> {
        match begin?.answer.take()? {
            A11yAnswer::Bool(value) => Some(value),
            _ => None,
        }
    }

    pub(crate) fn take_activate(begin: Option<&mut Self>) -> bool {
        begin.is_some_and(|begin| begin.answer.take() == Some(A11yAnswer::Activate))
    }
}

#[cfg(any(feature = "crossterm", test))]
fn clean_label(label: &str) -> String {
    label
        .trim()
        .trim_end_matches(':')
        .trim_end()
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect()
}

#[cfg(any(feature = "crossterm", test))]
pub(crate) fn plain_text(input: &str) -> String {
    input
        .chars()
        .map(|ch| {
            if ch.is_control() || ('\u{80}'..='\u{9f}').contains(&ch) {
                '?'
            } else {
                ch
            }
        })
        .collect()
}

#[cfg(any(feature = "crossterm", test))]
fn is_meaningful(line: &str) -> bool {
    line.chars().any(char::is_alphanumeric)
}

#[cfg(any(feature = "crossterm", test))]
fn push_plain_lines(items: &mut Vec<A11yItem>, text: &str) {
    for line in text.lines() {
        let line = plain_text(line.trim());
        if is_meaningful(&line) {
            items.push(A11yItem::Line(line));
        }
    }
}

#[cfg(any(feature = "crossterm", test))]
struct LineBuilder {
    rows: Vec<bool>,
    line: String,
}

#[cfg(any(feature = "crossterm", test))]
impl LineBuilder {
    fn in_row(&self) -> bool {
        self.rows.iter().any(|row| *row)
    }

    fn text(&mut self, items: &mut Vec<A11yItem>, text: &str) {
        if self.in_row() && !text.contains('\n') {
            let piece = text.trim();
            if piece.is_empty() {
                return;
            }
            if !self.line.is_empty() {
                self.line.push(' ');
            }
            self.line.push_str(piece);
        } else {
            self.flush(items);
            push_plain_lines(items, text);
        }
    }

    fn flush(&mut self, items: &mut Vec<A11yItem>) {
        if !self.line.is_empty() {
            let line = std::mem::take(&mut self.line);
            push_plain_lines(items, &line);
        }
    }

    fn open(&mut self, items: &mut Vec<A11yItem>, row: bool, title: Option<&str>) {
        if let Some(title) = title {
            self.flush(items);
            push_plain_lines(items, title);
        }
        self.rows.push(row);
    }

    fn close(&mut self, items: &mut Vec<A11yItem>) {
        self.rows.pop();
        if !self.in_row() {
            self.flush(items);
        }
    }
}

#[cfg(any(feature = "crossterm", test))]
fn harvest(commands: &[Command], frame: &mut A11yFrame) {
    let items = &mut frame.items;
    items.clear();
    let mut order: Vec<usize> = (0..frame.nodes.len()).collect();
    order.sort_by_key(|&index| (frame.nodes[index].start, index));
    let mut next = 0;
    let mut builder = LineBuilder {
        rows: Vec::new(),
        line: String::new(),
    };
    let mut index = 0;
    while index <= commands.len() {
        let mut claimed = None;
        while next < order.len() && frame.nodes[order[next]].start <= index {
            let node = &frame.nodes[order[next]];
            if node.start == index {
                builder.flush(items);
                items.push(A11yItem::Node(order[next]));
                claimed = Some(claimed.map_or(node.end, |end: usize| end.max(node.end)));
            }
            next += 1;
        }
        if let Some(end) = claimed {
            index = end.max(index + 1);
            continue;
        }
        let Some(command) = commands.get(index) else {
            break;
        };
        match command {
            Command::Text { content, .. } => builder.text(items, content),
            Command::RichText { segments, .. } => {
                let joined: String = segments.iter().map(|(text, _)| text.as_str()).collect();
                builder.text(items, &joined);
            }
            Command::Link { text, .. } => builder.text(items, text),
            Command::BeginContainer(args) => builder.open(
                items,
                args.direction == Direction::Row,
                args.title.as_deref().map(|(title, _)| title.as_str()),
            ),
            Command::BeginScrollable(args) => builder.open(
                items,
                args.direction == Direction::Row,
                args.title.as_deref().map(|(title, _)| title.as_str()),
            ),
            Command::BeginOverlay { .. } => builder.open(items, false, None),
            Command::EndContainer | Command::EndOverlay => builder.close(items),
            _ => {}
        }
        index += 1;
    }
    builder.flush(items);
}

#[cfg(any(feature = "crossterm", test))]
pub(crate) trait A11yIo {
    #[doc = " Write `text` and flush."]
    fn write_str(&mut self, text: &str) -> io::Result<()>;
    #[doc = " Write `prompt`, then read one line without its terminator. `masked`"]
    #[doc = " input must not be echoed, so echo is switched off before the prompt"]
    #[doc = " appears. `None` ends the session (end of input or Ctrl+C)."]
    fn ask(&mut self, prompt: &str, masked: bool) -> io::Result<Option<String>>;
}

#[cfg(any(feature = "crossterm", test))]
pub(crate) use session::run_accessible_session;

#[cfg(any(feature = "crossterm", test))]
mod session {
    use super::*;
    use crate::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
    use crate::{Buffer, RunConfig};

    enum Outcome {
        #[doc = " Apply the answer; `advance` moves focus on once it settles."]
        Answer {
            answer: A11yAnswer,
            advance: bool,
            kept: bool,
        },
        #[doc = " Move to the next answerable widget without answering."]
        Skip,
        #[doc = " Invalid input, already explained; ask again."]
        Again,
        Quit,
    }

    struct Session<'a, I: A11yIo, F: FnMut(&mut Context)> {
        io: &'a mut I,
        config: &'a RunConfig,
        f: F,
        state: FrameState,
        buffer: Buffer,
        size: (u32, u32),
        printed: Vec<String>,
        announced: Option<(Option<usize>, A11yRole, String)>,
        raw_notice: bool,
        repeat: bool,
    }

    pub(crate) fn run_accessible_session<I: A11yIo>(
        io: &mut I,
        config: &RunConfig,
        size: (u32, u32),
        f: impl FnMut(&mut Context),
        extra_lines: &mut dyn FnMut() -> Vec<String>,
    ) -> io::Result<()> {
        let state = FrameState {
            accessible: true,
            ..FrameState::default()
        };
        let size = (size.0.max(1), size.1.max(1));
        let mut session = Session {
            io,
            config,
            f,
            state,
            buffer: Buffer::empty(crate::rect::Rect::new(0, 0, size.0, size.1)),
            size,
            printed: Vec::new(),
            announced: None,
            raw_notice: false,
            repeat: false,
        };
        session.run(extra_lines)
    }

    impl<I: A11yIo, F: FnMut(&mut Context)> Session<'_, I, F> {
        fn run(&mut self, extra: &mut dyn FnMut() -> Vec<String>) -> io::Result<()> {
            let Some(mut frame) = self.render(Vec::new(), None, extra)? else {
                return Ok(());
            };
            let mut retargets = 0;
            loop {
                let focused = frame
                    .nodes
                    .iter()
                    .position(|node| node.focused && node.slot.is_some());
                let Some(index) = focused else {
                    if retargets < 2
                        && let Some(slot) = next_slot(&frame.nodes, self.focus_slot(), true)
                    {
                        retargets += 1;
                        self.set_focus(slot);
                        match self.render(Vec::new(), None, extra)? {
                            Some(next) => frame = next,
                            None => return Ok(()),
                        }
                        continue;
                    }
                    match self.raw_keys(extra)? {
                        Some(next) => frame = next,
                        None => return Ok(()),
                    }
                    retargets = 0;
                    continue;
                };
                retargets = 0;
                self.raw_notice = false;
                let node = labelled(&frame, index);
                self.announce(&node)?;
                let slot = node.slot.unwrap_or_default();
                let outcome = self.prompt(&node)?;
                self.repeat = matches!(outcome, Outcome::Again);
                match outcome {
                    Outcome::Quit => return Ok(()),
                    Outcome::Again => continue,
                    Outcome::Skip => {
                        if let Some(next) = next_slot(&frame.nodes, slot, false) {
                            self.set_focus(next);
                        }
                        match self.render(Vec::new(), None, extra)? {
                            Some(next) => frame = next,
                            None => return Ok(()),
                        }
                    }
                    Outcome::Answer {
                        answer,
                        advance,
                        kept,
                    } => {
                        let focus_before = self.state.focus.focus_index;
                        if self
                            .render(Vec::new(), Some((slot, answer)), extra)?
                            .is_none()
                        {
                            return Ok(());
                        }
                        let Some(settled) = self.render(Vec::new(), None, extra)? else {
                            return Ok(());
                        };
                        frame = settled;
                        let same = frame
                            .nodes
                            .iter()
                            .position(|candidate| candidate.slot == Some(slot))
                            .map(|at| labelled(&frame, at))
                            .filter(|candidate| candidate.same_widget(&node));
                        let Some(current) = same else {
                            continue;
                        };
                        if self.state.focus.focus_index != focus_before {
                            continue;
                        }
                        if !current.info.errors.is_empty() {
                            for error in &current.info.errors {
                                self.line(&format!("Error: {}", plain_text(error)))?;
                            }
                            if !kept {
                                continue;
                            }
                        }
                        if !advance {
                            continue;
                        }
                        if let Some(next) = next_slot(&frame.nodes, slot, false) {
                            self.set_focus(next);
                            match self.render(Vec::new(), None, extra)? {
                                Some(next) => frame = next,
                                None => return Ok(()),
                            }
                        }
                    }
                }
            }
        }

        fn focus_slot(&self) -> usize {
            let count = self.state.focus.prev_focus_count.max(1);
            self.state.focus.focus_index % count
        }

        fn set_focus(&mut self, slot: usize) {
            self.state.focus.focus_index = slot;
        }

        fn line(&mut self, text: &str) -> io::Result<()> {
            let mut out = String::with_capacity(text.len() + 1);
            out.push_str(text);
            out.push('\n');
            self.io.write_str(&out)
        }

        fn render(
            &mut self,
            events: Vec<Event>,
            answer: Option<(usize, A11yAnswer)>,
            extra: &mut dyn FnMut() -> Vec<String>,
        ) -> io::Result<Option<A11yFrame>> {
            for line in extra() {
                self.line(&plain_text(&line))?;
            }
            self.state.named_states.insert(
                A11Y_FRAME_KEY,
                Box::new(A11yFrame {
                    answer,
                    ..A11yFrame::default()
                }),
            );
            self.buffer.reset();
            let f = &mut self.f;
            let result = crate::runtime::run_frame_kernel(
                &mut self.buffer,
                &mut self.state,
                self.config,
                self.size,
                events,
                false,
                &mut |ui: &mut Context| {
                    f(ui);
                    ui.a11y_harvest();
                },
            );
            self.state.diagnostics.tick = self.state.diagnostics.tick.wrapping_add(1);
            let frame = self
                .state
                .named_states
                .remove(A11Y_FRAME_KEY)
                .and_then(|boxed| boxed.downcast::<A11yFrame>().ok())
                .map(|boxed| *boxed)
                .unwrap_or_default();
            for line in self.take_static_log() {
                self.line(&plain_text(&line))?;
            }
            self.print_lines(&frame)?;
            if result.should_quit {
                return Ok(None);
            }
            Ok(Some(frame))
        }

        fn take_static_log(&mut self) -> Vec<String> {
            self.state
                .named_states
                .get_mut(crate::runtime::STATIC_LOG_NAMED_STATE_KEY)
                .and_then(|boxed| boxed.downcast_mut::<Vec<String>>())
                .map(std::mem::take)
                .unwrap_or_default()
        }

        fn print_lines(&mut self, frame: &A11yFrame) -> io::Result<()> {
            let lines = visible_lines(frame);
            let mut previous = std::mem::take(&mut self.printed);
            for line in &lines {
                if let Some(at) = previous.iter().position(|seen| seen == line) {
                    previous.swap_remove(at);
                } else {
                    self.line(line)?;
                }
            }
            self.printed = lines;
            Ok(())
        }

        fn announce(&mut self, node: &A11yNode) -> io::Result<()> {
            let name = node.display_name();
            let key = (node.slot, node.role, name.clone());
            if self.announced.as_ref() == Some(&key) {
                return Ok(());
            }
            self.announced = Some(key);
            let detail = match node.role {
                A11yRole::Select | A11yRole::Radio | A11yRole::MultiSelect => {
                    let count = node.info.options.len();
                    let noun = if count == 1 { "option" } else { "options" };
                    format!(", {count} {noun}")
                }
                A11yRole::CheckBox => {
                    if node.info.checked == Some(true) {
                        ", checked".to_string()
                    } else {
                        ", not checked".to_string()
                    }
                }
                A11yRole::Switch => {
                    if node.info.checked == Some(true) {
                        ", on".to_string()
                    } else {
                        ", off".to_string()
                    }
                }
                _ => String::new(),
            };
            self.line(&format!("Focused: {name}, {}{detail}", node.role.name()))?;
            for error in &node.info.errors {
                self.line(&format!("Error: {}", plain_text(error)))?;
            }
            Ok(())
        }

        fn ask(&mut self, prompt: &str, masked: bool) -> io::Result<Option<String>> {
            self.io.ask(prompt, masked)
        }

        fn prompt(&mut self, node: &A11yNode) -> io::Result<Outcome> {
            let name = node.display_name();
            match node.role {
                A11yRole::TextField | A11yRole::Password => {
                    let masked = node.role == A11yRole::Password;
                    let current = node.info.value.as_deref().unwrap_or_default();
                    let prompt = if masked {
                        format!("{name} (hidden): ")
                    } else if current.is_empty() {
                        format!("{name}: ")
                    } else {
                        format!("{name} [{}]: ", plain_text(current))
                    };
                    let Some(answer) = self.ask(&prompt, masked)? else {
                        return Ok(Outcome::Quit);
                    };
                    if answer.is_empty() {
                        return Ok(Outcome::Answer {
                            answer: A11yAnswer::Submit,
                            advance: true,
                            kept: true,
                        });
                    }
                    if let Some(max) = node.info.max_len
                        && answer.graphemes(true).count() > max
                    {
                        self.line(&format!("Invalid: must be at most {max} characters"))?;
                        return Ok(Outcome::Again);
                    }
                    Ok(Outcome::Answer {
                        answer: A11yAnswer::Text(answer),
                        advance: true,
                        kept: false,
                    })
                }
                A11yRole::TextArea => {
                    let Some(first) =
                        self.ask(&format!("{name} (end with an empty line): "), false)?
                    else {
                        return Ok(Outcome::Quit);
                    };
                    if first.is_empty() {
                        return Ok(Outcome::Answer {
                            answer: A11yAnswer::Submit,
                            advance: true,
                            kept: true,
                        });
                    }
                    let mut lines = vec![first];
                    while let Some(more) = self.ask("> ", false)? {
                        if more.is_empty() {
                            break;
                        }
                        lines.push(more);
                    }
                    let text = lines.join("\n");
                    if let Some(max) = node.info.max_len
                        && text.graphemes(true).count() > max
                    {
                        self.line(&format!("Invalid: must be at most {max} characters"))?;
                        return Ok(Outcome::Again);
                    }
                    Ok(Outcome::Answer {
                        answer: A11yAnswer::Text(text),
                        advance: true,
                        kept: false,
                    })
                }
                A11yRole::Select | A11yRole::Radio => self.prompt_choice(node),
                A11yRole::MultiSelect => self.prompt_multi(node),
                A11yRole::CheckBox | A11yRole::Switch | A11yRole::Confirm => {
                    let current = node.info.checked.unwrap_or(false);
                    let hint = if current { "[Y/n]" } else { "[y/N]" };
                    let Some(answer) = self.ask(&format!("{name} {hint}: "), false)? else {
                        return Ok(Outcome::Quit);
                    };
                    let value = match answer.trim().to_ascii_lowercase().as_str() {
                        "" => current,
                        "y" | "yes" => true,
                        "n" | "no" => false,
                        _ => {
                            self.line("Invalid: please answer y or n")?;
                            return Ok(Outcome::Again);
                        }
                    };
                    let state = match (node.role, value) {
                        (A11yRole::CheckBox, true) => Some("checked"),
                        (A11yRole::CheckBox, false) => Some("not checked"),
                        (A11yRole::Switch, true) => Some("on"),
                        (A11yRole::Switch, false) => Some("off"),
                        _ => None,
                    };
                    if let Some(state) = state {
                        self.line(&format!("{name}: {state}"))?;
                    }
                    Ok(Outcome::Answer {
                        answer: A11yAnswer::Bool(value),
                        advance: true,
                        kept: false,
                    })
                }
                A11yRole::Button => {
                    let Some(answer) = self.ask(
                        &format!("Press Enter to activate {name}, or type s to skip: "),
                        false,
                    )?
                    else {
                        return Ok(Outcome::Quit);
                    };
                    match answer.trim().to_ascii_lowercase().as_str() {
                        "" => Ok(Outcome::Answer {
                            answer: A11yAnswer::Activate,
                            advance: true,
                            kept: false,
                        }),
                        "s" | "skip" => Ok(Outcome::Skip),
                        _ => {
                            self.line("Invalid: press Enter to activate, or type s to skip")?;
                            Ok(Outcome::Again)
                        }
                    }
                }
            }
        }

        fn print_options(&mut self, node: &A11yNode) -> io::Result<()> {
            if self.repeat {
                return Ok(());
            }
            for (index, option) in node.info.options.iter().enumerate() {
                let marker = if node.info.selected.contains(&index) {
                    " (selected)"
                } else {
                    ""
                };
                self.line(&format!("{}. {}{marker}", index + 1, plain_text(option)))?;
            }
            Ok(())
        }

        fn prompt_choice(&mut self, node: &A11yNode) -> io::Result<Outcome> {
            let count = node.info.options.len();
            if count == 0 {
                self.line("No options available.")?;
                return Ok(Outcome::Skip);
            }
            self.print_options(node)?;
            let current = node
                .info
                .selected
                .first()
                .copied()
                .unwrap_or(0)
                .min(count - 1);
            let prompt = if count == 1 {
                format!("There is only one option; enter 1 [{}]: ", current + 1)
            } else {
                format!("Enter a number between 1 and {count} [{}]: ", current + 1)
            };
            let Some(answer) = self.ask(&prompt, false)? else {
                return Ok(Outcome::Quit);
            };
            let trimmed = answer.trim();
            let choice = if trimmed.is_empty() {
                current
            } else {
                match trimmed.parse::<usize>() {
                    Ok(number) if (1..=count).contains(&number) => number - 1,
                    _ => {
                        self.line(&format!("Invalid: must be a number between 1 and {count}"))?;
                        return Ok(Outcome::Again);
                    }
                }
            };
            self.line(&format!(
                "Selected: {}",
                plain_text(&node.info.options[choice])
            ))?;
            Ok(Outcome::Answer {
                answer: A11yAnswer::Choice(choice),
                advance: true,
                kept: false,
            })
        }

        fn prompt_multi(&mut self, node: &A11yNode) -> io::Result<Outcome> {
            let count = node.info.options.len();
            if !self.repeat {
                self.print_options(node)?;
                self.line("0. Done")?;
            }
            let prompt = format!("Enter a number between 0 and {count} to toggle, 0 when done: ");
            let Some(answer) = self.ask(&prompt, false)? else {
                return Ok(Outcome::Quit);
            };
            let trimmed = answer.trim();
            if trimmed.is_empty() || trimmed == "0" {
                return Ok(Outcome::Skip);
            }
            match trimmed.parse::<usize>() {
                Ok(number) if (1..=count).contains(&number) => Ok(Outcome::Answer {
                    answer: A11yAnswer::Toggle(number - 1),
                    advance: false,
                    kept: false,
                }),
                _ => {
                    self.line(&format!("Invalid: must be a number between 0 and {count}"))?;
                    Ok(Outcome::Again)
                }
            }
        }

        fn raw_keys(
            &mut self,
            extra: &mut dyn FnMut() -> Vec<String>,
        ) -> io::Result<Option<A11yFrame>> {
            if !self.raw_notice {
                self.raw_notice = true;
                self.announced = None;
                self.line(
                    "No prompt is active. Type keys and press Enter to send them; \
                     an empty line sends Enter. End input to quit.",
                )?;
            }
            let Some(line) = self.ask("> ", false)? else {
                return Ok(None);
            };
            let key = |code| {
                Event::Key(KeyEvent {
                    code,
                    modifiers: KeyModifiers::NONE,
                    kind: KeyEventKind::Press,
                })
            };
            let events = if line.is_empty() {
                vec![key(KeyCode::Enter)]
            } else {
                line.chars()
                    .map(|ch| match ch {
                        '\t' => key(KeyCode::Tab),
                        ch => key(KeyCode::Char(ch)),
                    })
                    .collect()
            };
            self.render(events, None, extra)
        }
    }

    fn labelled(frame: &A11yFrame, index: usize) -> A11yNode {
        let mut node = frame.nodes[index].clone();
        if node.name.is_none()
            && node.info.label.is_none()
            && let Some(line) = preceding_line(frame, index)
        {
            node.name = Some(line.to_string());
        }
        node
    }

    fn preceding_line(frame: &A11yFrame, index: usize) -> Option<&str> {
        let at = frame
            .items
            .iter()
            .position(|item| *item == A11yItem::Node(index))?;
        match frame.items.get(at.checked_sub(1)?)? {
            A11yItem::Line(line) => Some(line.as_str()),
            A11yItem::Node(_) => None,
        }
    }

    fn visible_lines(frame: &A11yFrame) -> Vec<String> {
        let mut lines = Vec::new();
        for (at, item) in frame.items.iter().enumerate() {
            let A11yItem::Line(line) = item else {
                continue;
            };
            let names_next = matches!(
                frame.items.get(at + 1),
                Some(A11yItem::Node(index))
                    if frame.nodes[*index].name.is_none() && frame.nodes[*index].info.label.is_none()
            );
            if !names_next {
                lines.push(line.clone());
            }
        }
        lines
    }

    fn next_slot(nodes: &[A11yNode], slot: usize, inclusive: bool) -> Option<usize> {
        let mut slots: Vec<usize> = nodes.iter().filter_map(|node| node.slot).collect();
        slots.sort_unstable();
        slots.dedup();
        slots
            .iter()
            .copied()
            .find(|&candidate| candidate > slot || (inclusive && candidate == slot))
            .or_else(|| slots.first().copied())
    }
}

#[cfg(feature = "crossterm")]
pub(crate) struct StdA11yIo {
    stdin_is_terminal: bool,
}

#[cfg(feature = "crossterm")]
impl StdA11yIo {
    pub(crate) fn new() -> Self {
        use std::io::IsTerminal;
        Self {
            stdin_is_terminal: io::stdin().is_terminal(),
        }
    }
}

#[cfg(feature = "crossterm")]
impl A11yIo for StdA11yIo {
    fn write_str(&mut self, text: &str) -> io::Result<()> {
        use std::io::Write;
        let mut out = io::stdout().lock();
        out.write_all(text.as_bytes())?;
        out.flush()
    }

    fn ask(&mut self, prompt: &str, masked: bool) -> io::Result<Option<String>> {
        use std::io::BufRead;
        if masked && self.stdin_is_terminal {
            let answer = read_masked_line(|| self.write_str(prompt))?;
            self.write_str("\n")?;
            return Ok(answer);
        }
        self.write_str(prompt)?;
        let mut line = String::new();
        if io::stdin().lock().read_line(&mut line)? == 0 {
            return Ok(None);
        }
        while line.ends_with(['\n', '\r']) {
            line.pop();
        }
        Ok(Some(line))
    }
}

#[cfg(feature = "crossterm")]
fn read_masked_line(prompt: impl FnOnce() -> io::Result<()>) -> io::Result<Option<String>> {
    use std::io::Read;

    struct RawGuard;
    impl Drop for RawGuard {
        fn drop(&mut self) {
            let _ = crossterm::terminal::disable_raw_mode();
        }
    }

    crossterm::terminal::enable_raw_mode()?;
    let _guard = RawGuard;
    prompt()?;
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let mut bytes: Vec<u8> = Vec::new();
    let mut byte = [0_u8; 1];
    loop {
        if input.read(&mut byte)? == 0 {
            if bytes.is_empty() {
                return Ok(None);
            }
            break;
        }
        match byte[0] {
            b'\r' | b'\n' => break,
            0x03 => return Ok(None),
            0x04 if bytes.is_empty() => return Ok(None),
            0x08 | 0x7f => {
                while let Some(last) = bytes.pop() {
                    if last & 0xC0 != 0x80 {
                        break;
                    }
                }
            }
            0x15 => bytes.clear(),
            control if control < 0x20 => {}
            other => bytes.push(other),
        }
    }
    Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
}

#[cfg(feature = "crossterm")]
pub(crate) fn run_accessible(
    config: &crate::RunConfig,
    f: impl FnMut(&mut Context),
    extra_lines: &mut dyn FnMut() -> Vec<String>,
) -> io::Result<()> {
    use std::io::IsTerminal;
    const FALLBACK_SIZE: (u32, u32) = (80, 24);
    let size = if io::stdout().is_terminal() {
        crossterm::terminal::size()
            .map(|(w, h)| (u32::from(w), u32::from(h)))
            .ok()
            .filter(|(w, h)| *w > 0 && *h > 0)
            .unwrap_or(FALLBACK_SIZE)
    } else {
        FALLBACK_SIZE
    };
    let mut io = StdA11yIo::new();
    run_accessible_session(&mut io, config, size, f, extra_lines)
}

#[cfg(test)]
mod tests;
