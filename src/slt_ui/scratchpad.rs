//! Compact scratchpad editor and its expanded local backlog.

use crate::scratchpad::{EntryKind, Intent, Pointer, Session, parse};
use crate::state::{MAX_DRAFT_BYTES, MAX_EDITOR_LINES, State};
use crate::theme::surface_button;
use anyhow::Result;
use slt::{Border, Context, KeyCode, KeyModifiers, ScrollState, TextareaState};
use std::time::Duration;
use unicode_segmentation::UnicodeSegmentation;

pub(crate) const MINI_HEIGHT: u32 = 2;

#[derive(Debug)]
struct Staged {
    source: String,
    note: String,
    revision: u64,
}

#[derive(Debug)]
pub(crate) struct Surface {
    pub(crate) session: Session,
    editor: TextareaState,
    expanded: bool,
    pub(crate) float_available: bool,
    backlog: bool,
    staged: Option<Staged>,
    selected: Option<String>,
    list_scroll: ScrollState,
    detail_scroll: ScrollState,
    staged_scroll: ScrollState,
    feedback: Option<&'static str>,
}

impl Default for Surface {
    fn default() -> Self {
        Self {
            session: Session::default(),
            editor: TextareaState::new().with_text_limits(MAX_DRAFT_BYTES, MAX_EDITOR_LINES),
            expanded: false,
            float_available: false,
            backlog: false,
            staged: None,
            selected: None,
            list_scroll: ScrollState::new(),
            detail_scroll: ScrollState::new(),
            staged_scroll: ScrollState::new(),
            feedback: None,
        }
    }
}

impl Surface {
    pub fn expanded(&self) -> bool {
        self.expanded
    }

    pub fn editor_focused(&self, ctx: &Context) -> bool {
        ctx.focused_key() == Some(self.editor.focus_key())
    }

    pub fn tick(&mut self, state: &State) -> Result<Option<Duration>> {
        self.session.tick(state)
    }

    pub fn flush(&mut self, state: &State) -> Result<()> {
        self.session.flush(state)
    }

    /// Apply local editor and capture intents. Return pointers for controller routing.
    pub fn handle_local(&mut self, intent: Intent, state: &State) -> Result<Option<Intent>> {
        match intent {
            Intent::DraftChanged(text) => {
                if self
                    .staged
                    .as_ref()
                    .is_some_and(|staged| staged.source != text)
                {
                    self.staged = None;
                }
                self.session.edit(text);
            }
            Intent::Capture => {
                if let Some(staged) = &self.staged {
                    self.session
                        .capture(state, staged.revision, &staged.source, &staged.note)
                        .inspect_err(|_| {
                            self.feedback = Some("Capture failed · staged note kept here");
                        })?;
                    self.staged = None;
                    self.feedback = None;
                    self.backlog = true;
                    self.list_scroll = ScrollState::new();
                }
            }
            other => return Ok(Some(other)),
        }
        Ok(None)
    }
}

/// Render the two-row scratchpad at the foot of the dashboard.
pub(crate) fn draw_mini(ctx: &mut Context, surface: &mut Surface) -> Vec<Intent> {
    let mut intents = Vec::new();
    ctx.container().h(MINI_HEIGHT).col(|ctx| {
        let run = draw_editor(ctx, surface, 1, &mut intents);
        ctx.row(|ctx| {
            if button(ctx, "Scratchpad") {
                surface.expanded = true;
            }
            if button(ctx, "Run") || run {
                let text = surface.editor.value();
                surface.expanded |= activate(surface, text, &mut intents);
            }
            status(ctx, surface);
        });
    });
    intents
}

/// Render the full editor and local notes in a float or expanded dashboard.
pub(crate) fn draw_dedicated(ctx: &mut Context, surface: &mut Surface) -> Vec<Intent> {
    let mut intents = Vec::new();
    let height = ctx.height();
    ctx.container().px(1).col(|ctx| {
        ctx.row(|ctx| {
            ctx.text("Scratchpad").bold().grow(1);
            if surface.expanded && button(ctx, "Dashboard") {
                surface.expanded = false;
            }
            if surface.expanded && surface.float_available && button(ctx, "Float") {
                intents.push(Intent::Float);
            }
            if button(ctx, "?") {
                intents.push(Intent::Help);
            }
        });
        let rows = height.saturating_sub(9).clamp(1, 5);
        let run = draw_editor(ctx, surface, rows, &mut intents);
        ctx.row(|ctx| {
            if button(ctx, "Run") || run {
                let text = surface.editor.value();
                activate(surface, text, &mut intents);
            }
            if button(ctx, "Backlog") {
                surface.backlog = surface.staged.take().is_some() || !surface.backlog;
                surface.feedback = None;
            }
            if surface.staged.is_some() && button(ctx, "Capture locally") {
                intents.push(Intent::Capture);
            }
            status(ctx, surface);
        });
        let remaining = height.saturating_sub(rows + 4);
        if let Some(staged) = &surface.staged {
            ctx.scrollable(&mut surface.staged_scroll)
                .max_h(remaining.max(1))
                .col(|ctx| {
                    ctx.text(&staged.note).wrap();
                });
        } else if surface.backlog {
            draw_backlog(ctx, surface, remaining);
        }
    });
    intents
}

fn draw_editor(
    ctx: &mut Context,
    surface: &mut Surface,
    rows: u32,
    intents: &mut Vec<Intent>,
) -> bool {
    let text = surface.session.text();
    if !surface
        .editor
        .lines
        .iter()
        .map(String::as_str)
        .eq(text.split('\n'))
    {
        surface.editor.set_value(text);
        surface.editor.cursor_row = surface.editor.lines.len().saturating_sub(1);
        surface.editor.cursor_col = surface.editor.lines[surface.editor.cursor_row]
            .graphemes(true)
            .count();
    }
    let width = ctx.width().saturating_sub(4).max(1);
    surface.editor.wrap_width = Some(width);
    let mut run = false;
    ctx.container()
        .border(Border::Rounded)
        .border_sides(slt::BorderSides::vertical())
        .px(1)
        .col(|ctx| {
            let focused = surface.editor_focused(ctx);
            let activate = ctx
                .key_presses_when(focused)
                .find(|(_, key)| {
                    key.modifiers == KeyModifiers::CONTROL
                        && matches!(key.code, KeyCode::Enter | KeyCode::Char(']'))
                })
                .map(|(index, _)| index);
            if let Some(index) = activate {
                ctx.consume_event(index);
                run = true;
            }
            if ctx.textarea(&mut surface.editor, rows).changed {
                surface.feedback = None;
                intents.push(Intent::DraftChanged(surface.editor.value()));
            }
            if surface.editor.take_limit_rejection() {
                intents.push(Intent::EditorLimitReached);
            }
        });
    run
}

fn activate(surface: &mut Surface, text: String, intents: &mut Vec<Intent>) -> bool {
    surface.feedback = None;
    match parse(&text) {
        Pointer::Backlog => {
            surface.staged = None;
            surface.backlog = true;
            return true;
        }
        Pointer::Note(note) => {
            surface.staged = Some(Staged {
                note: note.to_owned(),
                source: text,
                revision: surface.session.snapshot.draft.revision,
            });
            surface.staged_scroll = ScrollState::new();
            return true;
        }
        Pointer::Intent(intent) => intents.push(intent),
        Pointer::Unknown => {
            surface.feedback = Some("Unknown pointer · use /backlog, /pr, /find or /open")
        }
        Pointer::Empty => {}
    }
    false
}

fn status(ctx: &mut Context, surface: &Surface) {
    let status = surface
        .feedback
        .or(surface
            .staged
            .as_ref()
            .map(|_| "Review and capture to Backlog"))
        .or(surface.session.status);
    ctx.text(status.unwrap_or("/backlog · /pr · /find · /open · Ctrl+Enter run"))
        .dim()
        .truncate()
        .grow(1);
}

fn draw_backlog(ctx: &mut Context, surface: &mut Surface, height: u32) {
    let entries = &surface.session.snapshot.entries;
    if entries.is_empty() || height < 2 {
        ctx.text(if entries.is_empty() {
            "Backlog is empty"
        } else {
            "Resize to inspect Backlog"
        })
        .dim()
        .truncate();
        return;
    }
    let list_height = (height / 2).min(5).min(entries.len() as u32);
    ctx.scrollable(&mut surface.list_scroll)
        .max_h(list_height)
        .col(|ctx| {
            for entry in entries.iter().rev() {
                let summary = if entry.text.is_empty() {
                    "(empty draft)"
                } else {
                    entry.text.trim_start().lines().next().unwrap_or("")
                };
                let label = match entry.kind {
                    EntryKind::Note => format!("Note · {summary}"),
                    EntryKind::RecoveredDraft => format!("Recovered draft · {summary}"),
                };
                let width = ctx.width();
                if super::choice_row(
                    ctx,
                    &entry.id,
                    &label,
                    width,
                    surface.selected.as_deref() == Some(&entry.id),
                ) {
                    surface.selected = Some(entry.id.clone());
                    surface.detail_scroll = ScrollState::new();
                }
            }
        });
    if let Some(entry) = entries
        .iter()
        .find(|entry| surface.selected.as_deref() == Some(&entry.id))
    {
        ctx.scrollable(&mut surface.detail_scroll)
            .max_h(height.saturating_sub(list_height).max(1))
            .col(|ctx| {
                ctx.text(&entry.text).wrap();
            });
    }
}

fn button(ctx: &mut Context, label: &str) -> bool {
    surface_button(ctx, label, ctx.theme().primary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use slt::{EventBuilder, TestBackend};

    #[test]
    fn scratchpad_paste_stays_local_until_explicit_run() {
        let directory = tempfile::tempdir().unwrap();
        let state = State::open(&directory.path().join("rust-state.json")).unwrap();
        let mut surface = Surface::default();
        let mut backend = TestBackend::new(72, 12);
        let mut intents = Vec::new();
        for _ in 0..2 {
            backend.render(|ctx| {
                draw_mini(ctx, &mut surface);
            });
        }
        backend.run_with_events(EventBuilder::new().paste("/find fixture").build(), |ctx| {
            intents = draw_mini(ctx, &mut surface);
        });
        assert_eq!(intents, vec![Intent::DraftChanged("/find fixture".into())]);
        for intent in intents.drain(..) {
            assert_eq!(surface.handle_local(intent, &state).unwrap(), None);
        }
        backend.run_with_events(
            EventBuilder::new()
                .key_with(KeyCode::Enter, KeyModifiers::CONTROL)
                .build(),
            |ctx| {
                intents = draw_mini(ctx, &mut surface);
            },
        );
        assert_eq!(intents, vec![Intent::Find("fixture".into())]);
        surface.flush(&state).unwrap();
        assert_eq!(state.scratchpad().unwrap().draft.text, "/find fixture");
    }

    #[test]
    fn scratchpad_capture_clears_its_own_debounced_draft() {
        let directory = tempfile::tempdir().unwrap();
        let state = State::open(&directory.path().join("rust-state.json")).unwrap();
        let mut surface = Surface::default();
        let text = "/backlog note  \n";
        surface
            .handle_local(Intent::DraftChanged(text.into()), &state)
            .unwrap();
        assert!(activate(&mut surface, text.into(), &mut Vec::new()));
        surface.flush(&state).unwrap();
        surface.handle_local(Intent::Capture, &state).unwrap();
        let snapshot = state.scratchpad().unwrap();
        assert_eq!(snapshot.entries[0].text, "note  \n");
        assert!(snapshot.draft.text.is_empty());
    }
}
