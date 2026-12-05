//! Compact scratchpad editor and its expanded local backlog.

use crate::scratchpad::{EntryKind, Intent, Pointer, Session, parse};
use crate::state::{MAX_DRAFT_BYTES, MAX_EDITOR_LINES, State};
use crate::theme::{surface_button, surface_button_width};
use anyhow::Result;
use slt::{Align, Border, Context, KeyCode, KeyModifiers, ScrollState, Style, TextareaState};
use std::time::Duration;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

pub(crate) const MINI_HEIGHT: u32 = 2;
const RUN: &str = "^⏎ Run";
const HINT: &str = "/backlog · /board · /pr · /find · /open";
const BACKDROP: [&str; 3] = [r"   /\", r" _/ /\", r" \_/_/"];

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
    pub(super) fn collapse(&mut self) {
        self.expanded = false;
    }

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
pub(crate) fn draw_mini(ctx: &mut Context, surface: &mut Surface, width: u32) -> Vec<Intent> {
    let mut intents = Vec::new();
    ctx.container().w(width).h(MINI_HEIGHT).col(|ctx| {
        let run = draw_editor(ctx, surface, width, 1, &mut intents);
        ctx.container().gap(1).row(|ctx| {
            let open_label = if width >= 23 { "Scratchpad" } else { "Pad" };
            if button(ctx, open_label) {
                if surface.float_available {
                    intents.push(Intent::Float);
                } else {
                    surface.expanded = true;
                    ctx.request_frame();
                }
            }
            let run_label = if width >= 23 { RUN } else { "Run" };
            if button(ctx, run_label) || run {
                let text = surface.editor.value();
                if activate(surface, text, &mut intents) {
                    surface.expanded = true;
                    ctx.request_frame();
                }
            }
            let controls = surface_button_width(open_label) + surface_button_width(run_label) + 2;
            status(ctx, surface, (width as usize).saturating_sub(controls));
        });
    });
    intents
}

/// Render the full editor and local notes in a float or expanded dashboard.
pub(crate) fn draw_dedicated(ctx: &mut Context, surface: &mut Surface) -> Vec<Intent> {
    let was_expanded = surface.expanded;
    let mut intents = Vec::new();
    let height = ctx.height();
    let width = ctx.width();
    let theme = *ctx.theme();
    let framed = width >= 24 && height >= 8;
    let inset = u32::from(width >= 24);
    let inner_width = width.saturating_sub(2 * (inset + u32::from(framed)));
    let inner_height = height.saturating_sub(2 * u32::from(framed));
    // Rex can forward Cmd+B as a Kitty keyboard shortcut. Consume it before the editor.
    let backlog_key = ctx
        .key_presses_when(!ctx.is_disabled())
        .find_map(|(i, key)| {
            (key.modifiers == KeyModifiers::SUPER && key.code == KeyCode::Char('b')).then_some(i)
        });
    if let Some(i) = backlog_key {
        ctx.consume_event(i);
    }
    let frame = ctx
        .container()
        .w(width)
        .h(height)
        .px(inset)
        .bg(theme.surface);
    let frame = if framed {
        frame
            .border(Border::Rounded)
            .border_style(Style::new().fg(theme.border))
    } else {
        frame
    };
    const TITLE: &str = "Scratchpad";
    const HELP: &str = "? Help";
    let close = if was_expanded {
        "Esc Dashboard"
    } else {
        "Esc close"
    };
    let close_width = |label: &str| {
        if was_expanded {
            surface_button_width(label)
        } else {
            label.width()
        }
    };
    let help_width = surface_button_width(HELP);
    let close = if inner_width as usize >= TITLE.width() + close_width(close) + help_width + 2 {
        Some(close)
    } else if inner_width as usize > close_width("Esc") + help_width + 2 {
        Some("Esc")
    } else {
        None
    };
    frame.col(|ctx| {
        ctx.container().w(inner_width).gap(1).row(|ctx| {
            ctx.text(TITLE).bold().fg(theme.primary).truncate().grow(1);
            if let Some(close) = close {
                if was_expanded {
                    if button(ctx, close) {
                        surface.expanded = false;
                        ctx.request_frame();
                    }
                } else {
                    ctx.text(close).fg(theme.text_dim);
                }
            }
            if inner_width as usize > help_width && button(ctx, HELP) {
                intents.push(Intent::Help);
            }
        });
        let count = format!("({})", surface.session.snapshot.entries.len());
        let count_color = if surface.session.snapshot.entries.is_empty() {
            theme.text_dim
        } else {
            theme.primary
        };
        let narrow_capture = inner_width < 26 + count.width() as u32;
        let rows = inner_height.saturating_sub(7).clamp(1, 5);
        let run = draw_editor(ctx, surface, inner_width, rows, &mut intents);
        ctx.container().gap(1).row(|ctx| {
            if button(ctx, if inner_width >= 30 { RUN } else { "Run" }) || run {
                let text = surface.editor.value();
                activate(surface, text, &mut intents);
            }
            let backlog_label = if inner_width >= 42 + count.width() as u32 {
                "⌘B Backlog"
            } else {
                "Backlog"
            };
            if ctx
                .inline_button(backlog_label, &count, count_color)
                .clicked
                || backlog_key.is_some()
            {
                surface.backlog = surface.staged.take().is_some() || !surface.backlog;
                surface.feedback = None;
            }
            let capture = if inner_width >= 37 {
                "Capture locally"
            } else {
                "Capture"
            };
            if !narrow_capture && surface.staged.is_some() && button(ctx, capture) {
                intents.push(Intent::Capture);
            }
        });
        let capture_row = narrow_capture && surface.staged.is_some();
        if capture_row {
            ctx.row(|ctx| {
                if button(ctx, "Capture") {
                    intents.push(Intent::Capture);
                }
            });
        }
        let status_row = inner_height > rows + 2 + u32::from(capture_row);
        if status_row {
            ctx.container()
                .h(1)
                .row(|ctx| status(ctx, surface, inner_width as usize));
        }
        let remaining =
            inner_height.saturating_sub(rows + 2 + u32::from(capture_row) + u32::from(status_row));
        if let Some(staged) = &surface.staged {
            ctx.scrollable(&mut surface.staged_scroll)
                .max_h(remaining.max(1))
                .col(|ctx| {
                    ctx.text(&staged.note).wrap();
                });
        } else if surface.backlog {
            draw_backlog(ctx, surface, inner_width, remaining);
        } else if !was_expanded
            && surface.editor.lines == [""]
            && inner_width >= 36
            && remaining > BACKDROP.len() as u32
        {
            // Use only idle body rows, with a blank row below the status.
            ctx.container().w(inner_width).pt(1).pr(2).col(|ctx| {
                for line in BACKDROP {
                    ctx.text(line)
                        .w(inner_width - 2)
                        .align(Align::End)
                        .dim()
                        .fg(theme.border);
                }
            });
        }
    });
    intents
}

fn draw_editor(
    ctx: &mut Context,
    surface: &mut Surface,
    width: u32,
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
    let theme = *ctx.theme();
    let focused = surface.editor_focused(ctx);
    surface.editor.wrap_width = Some(width.saturating_sub(4).max(1));
    let mut run = false;
    ctx.container()
        .border(Border::Rounded)
        .border_sides(slt::BorderSides::vertical())
        .border_style(Style::new().fg(if focused { theme.primary } else { theme.border }))
        .px(1)
        .col(|ctx| {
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
        Pointer::Unknown => surface.feedback = Some("Unknown pointer · use ? for commands"),
        Pointer::Empty => {}
    }
    false
}

fn status(ctx: &mut Context, surface: &Surface, width: usize) {
    let status = surface
        .feedback
        .or(surface
            .staged
            .as_ref()
            .map(|_| "Review and capture to Backlog"))
        .or(surface.session.status);
    let hint = if !ctx.is_disabled() && surface.editor_focused(ctx) {
        if width >= HINT.width() {
            HINT
        } else {
            "/backlog"
        }
    } else {
        ""
    };
    ctx.text(status.unwrap_or(hint)).dim().truncate().grow(1);
}

fn draw_backlog(ctx: &mut Context, surface: &mut Surface, width: u32, height: u32) {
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
                draw_mini(ctx, &mut surface, 72);
            });
        }
        backend.run_with_events(EventBuilder::new().paste("/find fixture").build(), |ctx| {
            intents = draw_mini(ctx, &mut surface, 72);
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
                intents = draw_mini(ctx, &mut surface, 72);
            },
        );
        assert_eq!(intents, vec![Intent::Find("fixture".into())]);
        surface.flush(&state).unwrap();
        assert_eq!(state.scratchpad().unwrap().draft.text, "/find fixture");
    }

    #[test]
    fn scratchpad_focus_hints_follow_the_editor_in_both_sizes() {
        for dedicated in [false, true] {
            let width = if dedicated { 34 } else { 42 };
            let mut backend = TestBackend::new(width, 9);
            let mut surface = Surface::default();
            surface.session.edit("/find needle".into());
            let mut draw = |ctx: &mut Context| {
                if dedicated {
                    draw_dedicated(ctx, &mut surface)
                } else {
                    draw_mini(ctx, &mut surface, width)
                }
            };
            for _ in 0..2 {
                backend.render(|ctx| {
                    draw(ctx);
                });
            }
            if dedicated {
                backend.assert_contains("╭");
                backend.assert_contains("Backlog");
            }
            let (x, y) = backend
                .find_text("/find needle")
                .expect("draft editor remains visible");
            backend.run_with_events(EventBuilder::new().click(x, y).build(), |ctx| {
                assert!(draw(ctx).is_empty());
            });
            backend.render(|ctx| {
                draw(ctx);
            });
            backend.assert_contains("/backlog");
            let mut intents = Vec::new();
            backend.run_with_events(
                EventBuilder::new()
                    .key_with(KeyCode::Char(']'), KeyModifiers::CONTROL)
                    .build(),
                |ctx| {
                    intents = draw(ctx);
                },
            );
            assert_eq!(intents, vec![Intent::Find("needle".into())]);
            let (x, y) = backend.find_text("Run").expect("run remains reachable");
            backend.run_with_events(EventBuilder::new().click(x, y).build(), |ctx| {
                intents = draw(ctx);
            });
            assert_eq!(intents, vec![Intent::Find("needle".into())]);
            backend.render(|ctx| {
                draw(ctx);
            });
            backend.assert_not_contains("/backlog");
        }
    }

    #[test]
    fn compact_scratchpad_keeps_hints_inside_a_clean_float() {
        for width in [16, 24, 34] {
            let mut backend = TestBackend::new(width, 12);
            let mut surface = Surface::default();
            for _ in 0..2 {
                backend.render(|ctx| {
                    draw_dedicated(ctx, &mut surface);
                });
            }
            let (x, y) = backend.find_text("? Help").expect("full help hint");
            let inset = if width >= 24 { 2 } else { 0 };
            assert!(
                x + surface_button_width("? Help") as u32 - 1 <= width - inset,
                "help button fits inside the {width}-column frame"
            );
            backend.assert_contains("Esc");
            backend.assert_not_contains("/");
            backend.assert_not_contains("\\");
            if width >= 24 {
                backend.assert_contains("Run");
                backend.assert_contains("Backlog (0)");
            }
            backend.run_with_events(EventBuilder::new().click(x, y).build(), |ctx| {
                assert_eq!(draw_dedicated(ctx, &mut surface), vec![Intent::Help]);
            });
        }
    }

    #[test]
    fn idle_scratchpad_draws_one_shard_in_the_theme_border_color() {
        let native = crate::theme::Selection::default().colors;
        let light = slt::Theme::builder_from(native)
            .border(slt::Color::Rgb(208, 208, 208))
            .surface(slt::Color::Rgb(247, 247, 247))
            .build();
        for theme in [native, light] {
            let mut backend = TestBackend::new(40, 12);
            let mut surface = Surface::default();
            backend.render(|ctx| {
                ctx.set_theme(theme);
                assert!(draw_dedicated(ctx, &mut surface).is_empty());
            });
            let (_, run_y) = backend.find_text("Run").expect("visible Run button");
            let (_, shard_y) = backend.find_text(BACKDROP[0]).expect("visible shard");
            assert!(shard_y > run_y + 1, "shard clears the controls and status");
            for (row, line) in BACKDROP.iter().enumerate() {
                backend.assert_line_contains(shard_y + row as u32, line);
                backend.assert_styled_contains(line.trim_start(), |style| {
                    style.fg == Some(theme.border) && style.modifiers.contains(slt::Modifiers::DIM)
                });
            }
        }
    }

    #[test]
    fn scratchpad_hides_the_shard_when_narrow_or_short() {
        for (width, height) in [(39, 12), (40, 9)] {
            let mut backend = TestBackend::new(width, height);
            let mut surface = Surface::default();
            backend.render(|ctx| {
                draw_dedicated(ctx, &mut surface);
            });
            backend.assert_contains("Run");
            backend.assert_not_contains(BACKDROP[2].trim_start());
        }
    }

    #[test]
    fn scratchpad_hides_the_shard_when_busy_or_expanded_from_the_dashboard() {
        let mut backend = TestBackend::new(40, 12);
        let mut surface = Surface::default();
        let mut assert_active = |surface: &mut Surface, content| {
            backend.render(|ctx| {
                draw_dedicated(ctx, surface);
            });
            backend.assert_contains(content);
            backend.assert_not_contains(BACKDROP[2].trim_start());
        };
        surface.session.edit("/find needle".into());
        assert_active(&mut surface, "/find needle");
        surface.session.edit(String::new());
        assert!(activate(
            &mut surface,
            "note to keep".into(),
            &mut Vec::new()
        ));
        assert_active(&mut surface, "note to keep");
        surface.staged = None;
        surface.backlog = true;
        assert_active(&mut surface, "Backlog is empty");
        surface.backlog = false;
        surface.expanded = true;
        assert_active(&mut surface, "Esc Dashboard");
    }

    #[test]
    fn closing_expanded_scratchpad_keeps_the_shard_hidden() {
        let mut backend = TestBackend::new(40, 12);
        let mut state = crate::slt_ui::SurfaceState::new();
        state.scratchpad.expanded = true;
        let view = crate::ui::View {
            lane: "Browse".into(),
            ..Default::default()
        };
        let mut composer = String::new();
        let mut modal_editor = String::new();
        let mut draw = |ctx: &mut Context| {
            crate::slt_ui::draw(
                ctx,
                &view,
                &mut composer,
                &mut modal_editor,
                None,
                &mut state,
            );
        };

        backend.render(&mut draw);
        let (x, y) = backend
            .find_text("Esc Dashboard")
            .expect("visible dashboard button");
        backend.run_with_events(EventBuilder::new().click(x, y).build(), &mut draw);
        backend.assert_contains("Esc Dashboard");
        backend.assert_not_contains(BACKDROP[2].trim_start());

        backend.render(&mut draw);
        backend.assert_contains("Launcher");
        backend.assert_not_contains("Esc Dashboard");
        backend.assert_not_contains(BACKDROP[2].trim_start());
    }

    #[test]
    fn narrow_scratchpad_keeps_staged_capture_reachable() {
        let mut backend = TestBackend::new(24, 9);
        let mut surface = Surface::default();
        assert!(activate(
            &mut surface,
            "/backlog keep this note".into(),
            &mut Vec::new()
        ));
        for _ in 0..2 {
            backend.render(|ctx| {
                draw_dedicated(ctx, &mut surface);
            });
        }
        let (x, y) = backend
            .find_text("Capture")
            .expect("visible capture button");
        let (_, backlog_y) = backend
            .find_text("Backlog")
            .expect("visible backlog button");
        assert_eq!(y, backlog_y + 1);
        backend.run_with_events(EventBuilder::new().click(x, y).build(), |ctx| {
            assert_eq!(draw_dedicated(ctx, &mut surface), vec![Intent::Capture]);
        });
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
