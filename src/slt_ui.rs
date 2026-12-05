//! SLT owns active terminal rendering, widget focus and editor input (A1–A5, B1–B3).
//! Controller actions retain native source identities; a widget never acknowledges a write.

mod dashboard;
pub(crate) mod files;

const PIN_PREVIEW: usize = 8;
mod navigation;
mod overlays;
pub(crate) mod scratchpad;
mod transcript;

use crate::state::{MAX_DRAFT_BYTES, MAX_EDITOR_LINES};
use crate::{
    domain, reports,
    theme::{surface_button, surface_button_width},
    ui::{self, Source},
};
use serde_json::Value;
use slt::{
    Anchor, Border, BorderSides, Context, KeyCode, KeyModifiers, ListState, ScrollState,
    SpinnerState, TextareaState,
};
use std::collections::HashMap;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

const PROMPT_GLYPH: &str = "❯";
const COMPOSER_GUTTER: u32 = 2;
const TRANSCRIPT_INSET: u32 = 4;
const MESSAGE_INSET: u32 = 2;
const CARD_RIGHT_PADDING: u32 = 1;
const MESSAGE_WIDTH: u32 = 86;
const RAIL_WIDTH: u32 = 32;
const RAIL_BREAKPOINT: u32 =
    TRANSCRIPT_INSET + MESSAGE_INSET + MESSAGE_WIDTH + CARD_RIGHT_PADDING + RAIL_WIDTH;
const COMPLETION_PANEL: &str = "t3oxide.composer-completion";

/// Source-qualified native question; reports and diagrams are supporting content only.
#[derive(Clone, Debug, Default)]
pub struct AttentionItem {
    pub key: String,
    pub source: Source,
    pub title: String,
    pub summary: String,
    pub supporting_markdown: String,
    pub supporting_source_key: String,
    pub supporting_revision: String,
    pub(crate) supporting_links: reports::LinkContext,
    pub supporting_truncated: bool,
    pub request: Value,
}

/// UI intent. Only the controller may dispatch or acknowledge native operations.
#[derive(Clone, Debug)]
pub enum Action {
    Highlight(Source),
    OpenSource(Source),
    OpenLink(String),
    Command(String),
    ReviewRequest(String),
    Answer(AttentionItem),
    InspectQuestion(AttentionItem),
    Send,
    Stop,
    DraftChanged,
    ModalEditChanged,
    EditorLimitReached,
    ModalChoice(usize),
    ModalSubmit,
    CloseModal,
    CopyId,
    Scratchpad(crate::scratchpad::Intent),
    QueueDetail(String, String),
    PrDetail(String, String, String),
    TranscriptReview(String),
    TranscriptItem(String, String),
    ToggleRail,
    LinkedPr(String, String),
    Snoozed(Vec<(Source, String)>),
}

/// Presentation state survives mode switches; native and durable state stays elsewhere.
#[derive(Debug, Default)]
pub struct SurfaceState {
    pub active_key: String,
    pub source: Option<Source>,
    pub projects: Vec<Source>,
    pub questions: Vec<AttentionItem>,
    pub attention_mode: bool,
    pub(crate) images: Vec<(String, String)>,
    pub composer_model: String,
    pub composer_effort: String,
    pub composer_override: bool,
    pub(crate) delivery: String,
    pub program_status: Option<::slt::ProgramStatus>,
    navigation: navigation::State,
    dashboard: dashboard::State,
    pub(crate) queue: ui::DashboardQueue,
    pub(crate) scratchpad: scratchpad::Surface,
    cards: transcript::CardState,
    pub browse_open: bool,
    pub details_open: bool,
    pub(crate) rail_collapsed: bool,
    rail_scroll: ScrollState,
    pub pane: crate::rex::PaneView,
    pub writable: bool,
    pub action_context: domain::ActionContext,
    pub navigator_shown: bool,
    pub(crate) focus: Option<ui::Focus>,
    pub selected_project: Option<String>,
    pub selected_question: Option<String>,
    pub projects_global: bool,
    composer: TextareaState,
    composer_key: String,
    tab_editors: HashMap<String, TextareaState>,
    modal_editor: TextareaState,
    modal_stamp: Option<u64>,
    modal_selected: usize,
    modal_focus: Option<String>,
    menu_filter: Option<overlays::MenuFilter>,
    picker_query_refresh: Option<String>,
    help: overlays::Help,
    transcript: ScrollState,
    pub(crate) transcript_layout: Option<ui::TranscriptLayout>,
    pub(crate) transcript_jump: Option<(String, String, usize)>,
    controller_scroll: Option<(usize, bool)>,
    viewport: Option<(u32, u32, u32, bool)>,
    focused_control: Option<String>,
    restore_modal_focus: bool,
    overlay_open: bool,
    pending_transcript_down: Option<usize>,
    modal_scroll: ScrollState,
    modal_guidance_scroll: ScrollState,
    context_scroll: ScrollState,
    pub(crate) files: files::FilePopup,
    command_selected: usize,
    command_escape: Option<String>,
    command_open: bool,
    pub retained_question: Option<AttentionItem>,
    pub loading_question: Option<String>,
    reports: reports::Cache,
    spinner: SpinnerState,
}

impl SurfaceState {
    pub fn new() -> Self {
        Self {
            writable: true,
            projects_global: true,
            transcript: ScrollState::new().stick_to_bottom(true),
            composer: bounded_editor(),
            modal_editor: bounded_editor(),
            ..Self::default()
        }
    }

    /// Open the local keyboard reference without replacing the controller dialog.
    pub(crate) fn show_help(&mut self) {
        self.help.open();
    }

    pub(crate) fn modal_read_offset(&self) -> Option<usize> {
        (self.modal_stamp.is_some() && self.modal_scroll.viewport_height() > 0)
            .then_some(self.modal_scroll.offset)
    }
    #[cfg(test)]
    pub(crate) fn composer_cursor(&self) -> (usize, usize) {
        (self.composer.cursor_row, self.composer.cursor_col)
    }
}

fn bounded_editor() -> TextareaState {
    TextareaState::new().with_text_limits(MAX_DRAFT_BYTES, MAX_EDITOR_LINES)
}

/// Render a frame and return source-bound actions without dispatching native writes.
pub fn draw(
    ctx: &mut Context,
    view: &ui::View,
    composer: &mut String,
    modal_editor: &mut String,
    modal: Option<&ui::Modal>,
    state: &mut SurfaceState,
) -> Vec<Action> {
    let mut actions = Vec::new();
    ctx.capture_all_links();
    ctx.set_status(state.program_status.clone());
    state.transcript_layout = None;
    let source_changed = state.composer_key != state.active_key;
    if source_changed {
        if !state.composer_key.is_empty() {
            if state.tab_editors.len() >= 32 {
                state.tab_editors.clear();
            }
            state.tab_editors.insert(
                state.composer_key.clone(),
                std::mem::take(&mut state.composer),
            );
        }
        state.composer = state
            .tab_editors
            .remove(&state.active_key)
            .unwrap_or_else(bounded_editor);
        state.composer_key = state.active_key.clone();
        state.transcript = ScrollState::new().stick_to_bottom(true);
        state.controller_scroll = None;
        state.pending_transcript_down = None;
        state.command_escape = None;
        state.command_open = false;
        state.files.dismiss();
        state.rail_scroll = ScrollState::new();
        state.browse_open = false;
        state.help = overlays::Help::default();
        state.modal_focus = None;
        state.menu_filter = None;
        state.picker_query_refresh = None;
        ctx.focus_by_name("composer");
        ctx.request_frame();
    }
    let dashboard = state.pane == crate::rex::PaneView::Conversation
        && state.active_key.is_empty()
        && view.lane == "Browse";
    let has_composer =
        state.pane == crate::rex::PaneView::Conversation && state.writable && !dashboard;
    overlays::help_key(ctx, &mut state.help);
    let showing_help = state.help.is_open();
    sync_editor(&mut state.composer, composer);
    if modal.is_none() && !state.active_key.is_empty() {
        let copy_draft = KeyModifiers(KeyModifiers::CONTROL.0 | KeyModifiers::ALT.0);
        let presses: Vec<_> = ctx
            .key_presses_when(true)
            .filter(|(_, key)| key.code == KeyCode::Char('c') && key.modifiers == copy_draft)
            .map(|(index, _)| index)
            .collect();
        for index in presses {
            // Claim the whole draft before textarea's selection-copy handler.
            ctx.consume_event(index);
            ctx.copy_to_clipboard(state.composer.value());
        }
    }
    let width = ctx.width();
    let height = ctx.height();
    state.navigator_shown = width >= 65
        && state.browse_open
        && state.pane == crate::rex::PaneView::Conversation
        && !state.active_key.is_empty();
    let browse_sheet = state.browse_open && !state.navigator_shown;
    state.composer.wrap_width = Some(
        pane_width(width, state)
            .saturating_sub(3 + COMPOSER_GUTTER)
            .max(1),
    );
    let conversation_height =
        height.saturating_sub(3 + u32::from(height >= 12) + u32::from(!view.notice.is_empty()));
    let rows = editor_rows(&mut state.composer, conversation_height);
    // Leave room for both composer borders, the footer and the popup border.
    let completion_bottom = rows + 3 + u32::from(!view.notice.is_empty());
    let completion_limit = height.saturating_sub(completion_bottom + 3).min(4) as usize;
    let geometry = (
        pane_width(width, state),
        height,
        rows,
        state.navigator_shown,
    );
    let resized = state
        .viewport
        .replace(geometry)
        .is_some_and(|old| old != geometry);
    let overlay = showing_help
        || modal.is_some()
        || browse_sheet
        || state.details_open
        || state.attention_mode;
    let closed_modal = std::mem::replace(&mut state.overlay_open, overlay) && !overlay;
    let modal_focus_ready = std::mem::replace(&mut state.restore_modal_focus, closed_modal);
    let restore_focus = ((resized || modal_focus_ready) && !source_changed)
        .then(|| state.focused_control.clone())
        .flatten();
    if resized {
        // Fresh SLT bounds must rebind the controller's follow/manual intent.
        state.controller_scroll = None;
        state.pending_transcript_down = None;
    }
    use crate::rex::PaneView;
    ctx.disabled(overlay, |ctx| {
        let background = ctx.theme().bg;
        let layout = ctx.container().w(width).h(height).bg(background);
        layout.col(|ctx| {
            match state.pane {
                PaneView::Scratchpad => {
                    let intents = scratchpad::draw_dedicated(ctx, &mut state.scratchpad);
                    actions.extend(intents.into_iter().map(Action::Scratchpad));
                }
                PaneView::Conversation if dashboard && state.scratchpad.expanded() => {
                    let intents = scratchpad::draw_dedicated(ctx, &mut state.scratchpad);
                    actions.extend(intents.into_iter().map(Action::Scratchpad));
                }
                PaneView::Conversation if dashboard => {
                    dashboard::draw(ctx, view, state, &mut actions);
                }
                PaneView::Browse => {
                    navigation::draw_navigator(ctx, view, state, width, height, &mut actions)
                }
                PaneView::Details => draw_details(ctx, view, state, &mut actions),
                PaneView::Activity => {
                    ctx.text("Activity").bold();
                    ctx.text(&view.title).truncate();
                    ctx.text(&view.status).dim().truncate();
                }
                PaneView::Conversation => {
                    ctx.container().w(width).grow(1).row(|ctx| {
                        if state.navigator_shown {
                            navigation::draw_navigator(
                                ctx,
                                view,
                                state,
                                sidebar_width(width),
                                height,
                                &mut actions,
                            );
                        }
                        ctx.container()
                            .w(pane_width(width, state))
                            .grow(1)
                            .col(|ctx| {
                                ctx.container().px(1).gap(1).row(|ctx| {
                                    let accent = ctx.theme().primary;
                                    ctx.text(&view.title).fg(accent).bold().truncate().grow(1);
                                    let browse_label = if state.navigator_shown {
                                        "F3 Hide Threads"
                                    } else {
                                        "F3 Threads"
                                    };
                                    if control(ctx, browse_label) {
                                        actions.push(Action::Command("browse".into()));
                                    }
                                    if rail_available(width, state)
                                        && control(
                                            ctx,
                                            if state.rail_collapsed {
                                                "F6 Show context"
                                            } else {
                                                "F6 Hide context"
                                            },
                                        )
                                    {
                                        actions.push(Action::ToggleRail);
                                    }
                                    if control(ctx, "F1 Actions") {
                                        actions.push(Action::Command("palette".into()));
                                    }
                                });
                                transcript::draw_transcript(ctx, view, state, &mut actions);
                                if state.writable {
                                    if let Some((generation, label)) = state.images.first() {
                                        ctx.container().h(1).gap(1).row(|ctx| {
                                            if control(ctx, "Remove") {
                                                actions.push(Action::Command(format!(
                                                    "remove-image {generation}"
                                                )));
                                            }
                                            if state.images.len() > 1
                                                && control(
                                                    ctx,
                                                    &format!("+{}", state.images.len() - 1),
                                                )
                                            {
                                                actions
                                                    .push(Action::Command("remove-image".into()));
                                            }
                                            ctx.text(label).truncate();
                                        });
                                    } else if height >= 12 {
                                        ctx.container().h(1).col(|_| {});
                                    }
                                    draw_composer(
                                        ctx,
                                        composer,
                                        state,
                                        rows,
                                        completion_limit > 0,
                                        &mut actions,
                                    );
                                }
                            });
                        if rail_shown(width, state) {
                            draw_rail(ctx, view, state, &mut actions);
                        }
                    });
                    if !view.notice.is_empty() {
                        ctx.text(&view.notice).dim().truncate();
                    }
                    if state.writable {
                        // Keep the footer fixed while a full-width notice appears or clears.
                        ctx.row(|ctx| {
                            if state.navigator_shown {
                                ctx.container().w(sidebar_width(width)).h(1).row(|ctx| {
                                    if control(ctx, "? Help") {
                                        actions.push(Action::Command("help".into()));
                                    }
                                });
                            }
                            draw_composer_footer(ctx, view, composer, state, &mut actions);
                        });
                    }
                }
            };
            if state.pane != PaneView::Conversation && !view.notice.is_empty() {
                ctx.text(&view.notice).dim().truncate();
            }
        });
    });
    if has_composer && !overlay && !state.help.is_open() {
        draw_completion(
            ctx,
            state,
            composer,
            completion_bottom,
            completion_limit,
            &mut actions,
        );
    } else {
        state.files.dismiss();
    }
    if showing_help {
        overlays::draw_help(ctx, &mut state.help, has_composer);
    } else if let Some(modal) = modal {
        overlays::draw_modal(ctx, modal, modal_editor, state, &mut actions);
    } else {
        let resume_sheet = state.help.take_resume() && state.modal_stamp.is_none();
        let sheet_focus = state.modal_focus.take();
        state.menu_filter = None;
        state.picker_query_refresh = None;
        state.modal_stamp = None;
        if browse_sheet {
            ctx.modal(|ctx| {
                let w = ctx.width().saturating_sub(4).min(72);
                let h = ctx.height().saturating_sub(4);
                sheet(ctx, w, h, |ctx| {
                    navigation::draw_navigator(
                        ctx,
                        view,
                        state,
                        w.saturating_sub(2),
                        h,
                        &mut actions,
                    )
                });
                ctx.focus_by_name("navigator");
            });
        } else if state.details_open {
            ctx.modal(|ctx| {
                sheet(
                    ctx,
                    width.saturating_sub(4).min(84),
                    height.saturating_sub(4),
                    |ctx| {
                        draw_details(ctx, view, state, &mut actions);
                    },
                );
            });
        } else if state.attention_mode {
            ctx.modal(|ctx| {
                sheet(ctx, width, height.saturating_sub(2), |ctx| {
                    navigation::draw_attention(ctx, state, height, &mut actions);
                });
            });
        }
        if overlay {
            if let Some(name) = sheet_focus.filter(|name| {
                resume_sheet
                    && match name.as_str() {
                        "navigator" => state.browse_open,
                        "details" => state.details_open,
                        "attention-list" | "attention-content" => state.attention_mode,
                        _ => false,
                    }
            }) {
                ctx.focus_by_name(&name);
                ctx.request_frame();
            }
            state.modal_focus = ctx.focused_name().map(str::to_owned);
        }
    }
    let browse_can_close =
        browse_sheet && modal.is_none() && !state.details_open && !state.attention_mode;
    global_actions(
        ctx,
        overlay,
        browse_can_close,
        showing_help,
        state,
        &mut actions,
    );
    if showing_help && !state.help.is_open() {
        ctx.request_frame();
    }
    if !overlay {
        if source_changed && state.pane == crate::rex::PaneView::Conversation {
            ctx.focus_by_name("composer");
            ctx.request_frame();
        }
        if closed_modal {
            ctx.request_frame();
        } else {
            if let Some(name) = restore_focus {
                if !ctx.focus_by_name(&name) && !ctx.focus_by_name("composer") {
                    ctx.focus_by_name("navigator");
                }
                ctx.request_frame();
            }
            state.focused_control = ctx.focused_name().map(str::to_owned);
            state.focus = Some(match ctx.focused_name() {
                Some("navigator") => ui::Focus::Navigator,
                Some("transcript") => ui::Focus::Transcript,
                _ => ui::Focus::Composer,
            });
        }
    }
    actions.extend(ctx.take_activated_links().into_iter().map(Action::OpenLink));
    actions
}

fn floating_panel<'a>(ctx: &'a mut Context, id: &str, width: u32) -> slt::ContainerBuilder<'a> {
    let theme = crate::theme::floating_card_theme(*ctx.theme());
    ctx.group(id)
        .theme(theme)
        .w(width)
        .fg(theme.text)
        .bg(theme.surface)
        .border(Border::Rounded)
        .border_fg(theme.border)
}

fn sheet(ctx: &mut Context, width: u32, height: u32, draw: impl FnOnce(&mut Context)) {
    floating_panel(ctx, "t3oxide.sheet", width.max(1))
        .h(height.max(1))
        .px(1)
        .col(draw);
}

fn draw_details(
    ctx: &mut Context,
    view: &ui::View,
    state: &mut SurfaceState,
    actions: &mut Vec<Action>,
) {
    ctx.row(|ctx| {
        ctx.text("Details").bold().grow(1);
        if !state.active_key.is_empty() && control(ctx, "Copy details") {
            actions.push(Action::CopyId);
        }
    });
    ctx.register_focusable_named("details");
    ctx.scrollable(&mut state.context_scroll)
        .grow(1)
        .col(|ctx| {
            for (label, value) in &view.inspector {
                if !value.is_empty() {
                    ctx.text(label).dim();
                    ctx.text(value).wrap();
                }
            }
        });
}

fn control(ctx: &mut Context, label: &str) -> bool {
    surface_button(ctx, label, ctx.theme().primary)
}

fn choice_row(ctx: &mut Context, key: &str, label: &str, width: u32, selected: bool) -> bool {
    let theme = *ctx.theme();
    choice_row_content(ctx, key, width, selected, |ctx| {
        let label = ctx.text(label).truncate().grow(1);
        if selected {
            label.fg(theme.selected_fg);
        } else {
            label.fg(theme.text_dim).dim();
        }
    })
}

// Adapted selection layout from Codex OSS TUI list_selection_view.rs (Apache-2.0).
// SLT owns hit testing and paints the full-width terminal-native row.
fn choice_row_content(
    ctx: &mut Context,
    key: &str,
    width: u32,
    selected: bool,
    draw: impl FnOnce(&mut Context),
) -> bool {
    let theme = *ctx.theme();
    let mut row = ctx
        .group(key)
        .h(1)
        .w(width.max(1))
        .hover_bg(theme.surface_hover);
    if selected {
        row = row.bg(theme.selected_bg);
    }
    row.row(|ctx| {
        ctx.text(if selected { "▎ " } else { "  " })
            .w(2)
            .fg(theme.primary);
        draw(ctx);
    })
    .clicked
}

// Adapted from t1code responsiveLayout.ts (MIT). Preserve conversation space first.
fn sidebar_width(width: u32) -> u32 {
    match width {
        140.. => 34,
        110.. => 30,
        _ => 22,
    }
}

fn thread_width(width: u32, state: &SurfaceState) -> u32 {
    width.saturating_sub(if state.navigator_shown {
        sidebar_width(width)
    } else {
        0
    })
}

fn rail_available(width: u32, state: &SurfaceState) -> bool {
    state.pane == crate::rex::PaneView::Conversation
        && !state.active_key.is_empty()
        && thread_width(width, state) >= RAIL_BREAKPOINT
}

fn rail_shown(width: u32, state: &SurfaceState) -> bool {
    !state.rail_collapsed && rail_available(width, state)
}

fn pane_width(width: u32, state: &SurfaceState) -> u32 {
    thread_width(width, state)
        - if rail_shown(width, state) {
            RAIL_WIDTH
        } else {
            0
        }
}

fn draw_rail(
    ctx: &mut Context,
    view: &ui::View,
    state: &mut SurfaceState,
    actions: &mut Vec<Action>,
) {
    ctx.container()
        .w(RAIL_WIDTH)
        .border(Border::Rounded)
        .border_sides(BorderSides {
            left: true,
            ..BorderSides::none()
        })
        .px(1)
        .col(|ctx| {
            ctx.text("Thread context").bold();
            ctx.scrollable(&mut state.rail_scroll)
                .grow(1)
                .gap(1)
                .col(|ctx| {
                    if view.context.is_empty() {
                        ctx.text("No thread context yet").dim();
                    }
                    for item in view.context.iter() {
                        ctx.container().col(|ctx| {
                            let accent = ctx.theme().primary;
                            ctx.text(item.heading).fg(accent);
                            ctx.text(&item.summary).wrap();
                            for (label, action) in &item.actions {
                                if ctx.button(*label).clicked {
                                    actions.push(action.clone());
                                }
                            }
                        });
                    }
                });
        });
}

fn editor_rows(editor: &mut TextareaState, height: u32) -> u32 {
    let lines = u32::try_from(editor.visual_line_count()).unwrap_or(u32::MAX);
    let max = height
        .saturating_sub(7)
        .min((height / 3).clamp(1, 12))
        .max(1);
    lines.clamp(1, max)
}

fn draw_composer(
    ctx: &mut Context,
    text: &mut String,
    state: &mut SurfaceState,
    rows: u32,
    completion_visible: bool,
    actions: &mut Vec<Action>,
) {
    let focused = ctx.register_focusable_named("composer");
    let typed_slash = ctx
        .key_presses_when(focused)
        .any(|(_, key)| key.code == KeyCode::Char('/') && key.modifiers == KeyModifiers::NONE);
    let paste = ctx.paste();
    let pasted = paste.is_some();
    if focused
        && paste == Some("")
        && !ctx
            .events()
            .any(|event| matches!(event, slt::Event::Paste(text) if !text.is_empty()))
    {
        actions.push(Action::Command("paste-image".into()));
    }
    let editing = ctx.key_presses_when(focused).any(|(_, k)| {
        matches!(
            k.code,
            KeyCode::Char(_)
                | KeyCode::Backspace
                | KeyCode::Delete
                | KeyCode::Left
                | KeyCode::Right
        )
    });
    if pasted || !focused {
        state.files.dismiss();
    } else if editing {
        state.files.armed = true;
    }
    state.files.update(&state.composer);
    let accepted = file_keys(ctx, focused, completion_visible, state, actions);
    if accepted {
        *text = state.composer.value();
    }
    composer_keys(ctx, focused, state, actions, pasted);
    let theme = *ctx.theme();
    let width = pane_width(ctx.width(), state);
    let edge = if focused { theme.primary } else { theme.border };
    ctx.container()
        .w(width)
        .border(Border::Rounded)
        .border_fg(edge)
        .row(|ctx| {
            ctx.text(PROMPT_GLYPH).fg(edge).w(COMPOSER_GUTTER);
            if ctx.textarea(&mut state.composer, rows).changed {
                *text = state.composer.value();
                state.command_selected = 0;
                if typed_slash && state.composer.value().starts_with('/') {
                    state.command_open = true;
                    state.command_escape = None;
                }
                actions.push(Action::DraftChanged);
            }
            if state.composer.take_limit_rejection() {
                actions.push(Action::EditorLimitReached);
            }
        });
}

fn file_keys(
    ctx: &mut Context,
    focused: bool,
    completion_visible: bool,
    state: &mut SurfaceState,
    actions: &mut Vec<Action>,
) -> bool {
    let Some(q) = &mut state.files.query else {
        return false;
    };
    let Some((index, code)) = ctx
        .key_presses_when(focused)
        .filter(|(_, key)| key.modifiers == KeyModifiers::NONE)
        .find_map(|(i, k)| {
            (k.code == KeyCode::Esc
                || completion_visible
                    && !q.paths.is_empty()
                    && matches!(k.code, KeyCode::Up | KeyCode::Down | KeyCode::Enter))
            .then(|| (i, k.code.clone()))
        })
    else {
        return false;
    };
    ctx.consume_event(index);
    ctx.request_frame();
    match code {
        KeyCode::Esc => state.files.dismiss(),
        KeyCode::Up => q.selected = q.selected.saturating_sub(1),
        KeyCode::Down => q.selected = (q.selected + 1).min(q.paths.len() - 1),
        _ => {
            let selected = q.selected;
            actions.extend(state.files.accept(&mut state.composer, selected));
            return true;
        }
    }
    false
}

fn draw_completion(
    ctx: &mut Context,
    state: &mut SurfaceState,
    composer: &mut String,
    bottom: u32,
    limit: usize,
    actions: &mut Vec<Action>,
) {
    state.files.update(&state.composer);
    let file_count = state.files.query.as_ref().map_or(0, |q| q.paths.len());
    if !state.command_open && file_count == 0 {
        return;
    }
    let indices = completion_indices(
        &state.composer.value(),
        state.command_escape.as_deref(),
        state.action_context,
    );
    if (indices.is_empty() && file_count == 0) || limit == 0 {
        return;
    }
    let selected = state.command_selected.min(indices.len().saturating_sub(1));
    let width = pane_width(ctx.width(), state);
    let x = ctx.width() - thread_width(ctx.width(), state);
    ctx.overlay_at_offset(Anchor::BottomLeft, x as i32, bottom as i32, |ctx| {
        floating_panel(ctx, COMPLETION_PANEL, width).col(|ctx| {
            if let Some(q) = &state.files.query
                && file_count > 0
            {
                let mut clicked = None;
                for (i, path) in q
                    .paths
                    .iter()
                    .enumerate()
                    .skip(q.selected.saturating_sub(limit - 1))
                    .take(limit)
                {
                    if choice_row(
                        ctx,
                        &format!("file-{}-{i}", q.id),
                        path,
                        width.saturating_sub(2),
                        i == q.selected,
                    ) {
                        clicked = Some(i);
                    }
                }
                if let Some(i) = clicked {
                    actions.extend(state.files.accept(&mut state.composer, i));
                    *composer = state.composer.value();
                    ctx.request_frame();
                }
                return;
            }
            for (position, &index) in indices
                .iter()
                .enumerate()
                .skip(selected.saturating_sub(limit - 1))
                .take(limit)
            {
                let action = &domain::ACTIONS[index];
                let label = format!("/{}  {}", action.name, action.label);
                if choice_row(
                    ctx,
                    action.name,
                    &label,
                    width.saturating_sub(2),
                    position == selected,
                ) {
                    actions.push(Action::Command(action.name.into()));
                    state.command_escape = Some(state.composer.value());
                    state.command_open = false;
                    ctx.request_frame();
                }
            }
        });
    });
}

fn draw_composer_footer(
    ctx: &mut Context,
    view: &ui::View,
    text: &str,
    state: &SurfaceState,
    actions: &mut Vec<Action>,
) {
    let width = pane_width(ctx.width(), state) as usize;
    let theme = *ctx.theme();
    let running = state
        .program_status
        .as_ref()
        .is_some_and(|status| status.state == slt::ProgramState::Working);
    let stop = running || state.action_context.running;
    let show_send_hint = !stop
        && (!text.is_empty() || !state.images.is_empty())
        && width >= 41
        && view.requests == 0;
    let reserved = 1
        + usize::from(!state.navigator_shown) * chip_width("? Help")
        + usize::from(running) * 2
        + usize::from(view.requests > 0) * chip_width("Needs you")
        + usize::from(view.pending > 0) * chip_width("Recovery")
        + usize::from(stop) * chip_width("Stop")
        + usize::from(show_send_hint) * 16;
    ctx.container().w(width as u32).gap(1).row(|ctx| {
        if running && !ctx.is_disabled() {
            ctx.text(state.spinner.frame(ctx.tick() / 8).to_string())
                .fg(theme.success);
            ctx.request_frame_after(std::time::Duration::from_millis(120));
        }
        if !state.active_key.is_empty() {
            draw_composer_settings(ctx, state, width, width.saturating_sub(reserved), actions);
        }
        if view.requests > 0 && surface_button(ctx, "Needs you", theme.warning) {
            actions.push(Action::Command("requests".into()));
        }
        if view.pending > 0 && surface_button(ctx, "Recovery", theme.warning) {
            actions.push(Action::Command("recover".into()));
        }
        ctx.spacer();
        if !state.navigator_shown && control(ctx, "? Help") {
            actions.push(Action::Command("help".into()));
        }
        if stop {
            ctx.register_focusable_named("stop");
            if surface_button(ctx, "Stop", theme.error) {
                actions.push(Action::Stop);
            }
        } else if show_send_hint {
            ctx.text("Ctrl+Enter send").dim();
        }
    });
}

fn chip_width(label: &str) -> usize {
    surface_button_width(label) + 1
}

fn draw_composer_settings(
    ctx: &mut Context,
    state: &SurfaceState,
    pane_width: usize,
    mut available: usize,
    actions: &mut Vec<Action>,
) {
    if available < chip_width("Model") {
        return;
    }
    let theme = *ctx.theme();
    let model = if state.composer_model.is_empty() {
        "Model"
    } else {
        &state.composer_model
    };
    let label = if state.composer_override {
        format!("Next · {model}")
    } else {
        model.to_owned()
    };
    let label = elide(
        &label,
        (pane_width / 3).max(10).min(available - chip_width("")),
    );
    if surface_button(ctx, &label, theme.accent) {
        actions.push(Action::Command(
            if state.composer_override {
                "model next"
            } else {
                "model"
            }
            .into(),
        ));
    }
    available -= chip_width(&label);
    let effort = &state.composer_effort;
    if !effort.is_empty() && chip_width(effort) <= available {
        if surface_button(ctx, effort, theme.secondary) {
            actions.push(Action::Command(
                if state.composer_override {
                    "effort next"
                } else {
                    "effort"
                }
                .into(),
            ));
        }
        available -= chip_width(effort);
    }
    let mode = match state.delivery.as_str() {
        "queue" => "Delivery · Queue",
        "steer" => "Delivery · Steer",
        _ => "Delivery · Auto",
    };
    if chip_width(mode) <= available && surface_button(ctx, mode, theme.secondary) {
        actions.push(Action::Command("delivery".into()));
    }
}

fn elide(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_owned();
    }
    let mut out = String::new();
    for grapheme in text.graphemes(true) {
        if out.width() + grapheme.width() >= width {
            break;
        }
        out.push_str(grapheme);
    }
    out.push('…');
    out
}

// The focused widget owns this key layer before textarea's editing handler.
fn composer_keys(
    ctx: &mut Context,
    focused: bool,
    state: &mut SurfaceState,
    actions: &mut Vec<Action>,
    pasted: bool,
) {
    let value = state.composer.value();
    if !value.is_empty() && !value.starts_with('/') {
        state.command_open = false;
    }
    if value.is_empty()
        && ctx
            .key_presses_when(focused)
            .any(|(_, key)| key.code == KeyCode::Char('/') && key.modifiers == KeyModifiers::NONE)
    {
        state.command_open = true;
        state.command_escape = None;
    }
    let completion = if state.command_open {
        completion_indices(
            &value,
            state.command_escape.as_deref(),
            state.action_context,
        )
    } else {
        Vec::new()
    };
    let mut consumed = Vec::new();
    for (index, key) in ctx.key_presses_when(focused) {
        if key.code == KeyCode::Char('g') && key.modifiers == KeyModifiers::CONTROL {
            actions.push(Action::Command("attach-image".into()));
            consumed.push(index);
        } else if key.code == KeyCode::Char('v')
            && key.modifiers == KeyModifiers(KeyModifiers::CONTROL.0 | KeyModifiers::ALT.0)
        {
            if !pasted {
                actions.push(Action::Command("paste-image".into()));
            }
            consumed.push(index);
        } else if send_key(&key.code, key.modifiers)
            && !(key.code == KeyCode::Enter && !completion.is_empty())
        {
            actions.push(Action::Send);
            consumed.push(index);
        } else if !completion.is_empty() {
            match key.code {
                KeyCode::Enter => {
                    let choice = completion[state.command_selected.min(completion.len() - 1)];
                    actions.push(Action::Command(domain::ACTIONS[choice].name.into()));
                    state.command_escape = Some(state.composer.value());
                    state.command_open = false;
                    consumed.push(index);
                }
                KeyCode::Up => {
                    state.command_selected = state.command_selected.saturating_sub(1);
                    consumed.push(index);
                }
                KeyCode::Down => {
                    state.command_selected = (state.command_selected + 1).min(completion.len() - 1);
                    consumed.push(index);
                }
                KeyCode::Esc => {
                    state.command_escape = Some(state.composer.value());
                    state.command_open = false;
                    consumed.push(index);
                }
                _ => {}
            }
        }
    }
    for index in consumed {
        ctx.consume_event(index);
        ctx.request_frame();
    }
}

fn global_actions(
    ctx: &mut Context,
    modal: bool,
    browse_can_close: bool,
    showing_help: bool,
    state: &mut SurfaceState,
    actions: &mut Vec<Action>,
) {
    let mut consumed = Vec::new();
    let keys: Vec<_> = ctx
        .key_presses_when(true)
        .map(|(index, key)| (index, key.clone()))
        .collect();
    for (index, key) in keys {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let command = control || key.modifiers.contains(KeyModifiers::SUPER);
        let action = match key.code {
            KeyCode::Char('s') if control => Some(Action::Stop),
            KeyCode::Char('q') | KeyCode::Char('w') if command => {
                Some(Action::Command("quit".into()))
            }
            KeyCode::Esc if showing_help => {
                state.help.close();
                consumed.push(index);
                continue;
            }
            _ if showing_help => continue,
            KeyCode::Char('?')
                if matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT)
                    && !state.scratchpad.editor_focused(ctx)
                    && !matches!(ctx.focused_name(), Some("composer" | "modal-editor")) =>
            {
                state.show_help();
                ctx.request_frame();
                consumed.push(index);
                continue;
            }
            KeyCode::Char('p') if command => Some(Action::Command("palette".into())),
            KeyCode::Char('f') if command => Some(Action::Command("search".into())),
            KeyCode::Char('r') if control => Some(Action::Command("refresh".into())),
            KeyCode::Char('y') if control => Some(Action::Command("requests".into())),
            KeyCode::Char('i') if command => Some(Action::Command("details".into())),
            KeyCode::Char('t') if control => Some(Action::Command("reviewed".into())),
            KeyCode::F(1) => Some(Action::Command("palette".into())),
            KeyCode::F(2) if !modal => Some(Action::Command("needs-you".into())),
            KeyCode::F(3) if !modal || browse_can_close => Some(Action::Command("browse".into())),
            KeyCode::F(4) if !modal => Some(Action::Command("details".into())),
            KeyCode::F(6) if !modal && rail_available(ctx.width(), state) => {
                Some(Action::ToggleRail)
            }
            KeyCode::F(5) if !modal => Some(Action::Command("activity".into())),
            KeyCode::PageUp if key.modifiers.contains(KeyModifiers::ALT) => {
                Some(Action::Command("earlier".into()))
            }
            KeyCode::End if key.modifiers.contains(KeyModifiers::ALT) => {
                Some(Action::Command("latest".into()))
            }
            KeyCode::Esc if modal => Some(Action::CloseModal),
            KeyCode::Esc if state.scratchpad.expanded() => {
                state.scratchpad.collapse();
                ctx.request_frame();
                consumed.push(index);
                continue;
            }
            KeyCode::Esc if state.pane != crate::rex::PaneView::Conversation => {
                Some(Action::Command("quit".into()))
            }
            _ => None,
        };
        if let Some(action) = action {
            actions.push(action);
            consumed.push(index);
        }
    }
    for index in consumed {
        ctx.consume_event(index);
    }
}

fn sync_editor(editor: &mut TextareaState, text: &str) {
    if !editor.lines.iter().map(String::as_str).eq(text.split('\n')) {
        editor.set_value(text);
        editor.cursor_row = editor.lines.len().saturating_sub(1);
        editor.cursor_col = editor.lines[editor.cursor_row].graphemes(true).count();
    }
}

fn completion_indices(
    text: &str,
    escaped: Option<&str>,
    context: domain::ActionContext,
) -> Vec<usize> {
    if escaped == Some(text)
        || !text.starts_with('/')
        || text.starts_with("//")
        || text.contains('\n')
    {
        return Vec::new();
    }
    let query = text[1..].to_ascii_lowercase();
    if query.contains(char::is_whitespace) {
        return Vec::new();
    }
    domain::slash_actions(&query, context)
}

fn send_key(code: &KeyCode, modifiers: KeyModifiers) -> bool {
    let control = modifiers.contains(KeyModifiers::CONTROL);
    matches!(code, KeyCode::Enter)
        && (control
            || modifiers.contains(KeyModifiers::SUPER)
            || modifiers.contains(KeyModifiers::SHIFT))
        || control && matches!(code, KeyCode::Char(']' | '\\' | '5' | '4'))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    struct Cells(slt::Buffer);

    impl slt::Backend for Cells {
        fn size(&self) -> (u32, u32) {
            (self.0.area.width, self.0.area.height)
        }
        fn buffer_mut(&mut self) -> &mut slt::Buffer {
            &mut self.0
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// The public SLT frame path with a real geometry change and retained focus/layout state.
    pub(crate) struct ResizableBackend {
        cells: Cells,
        state: slt::AppState,
        config: slt::RunConfig,
    }

    impl ResizableBackend {
        pub(crate) fn new(width: u32, height: u32) -> Self {
            Self {
                cells: Cells(slt::Buffer::empty(slt::Rect::new(0, 0, width, height))),
                state: slt::AppState::new(),
                config: slt::RunConfig::default(),
            }
        }
        pub(crate) fn with_activation_boundaries(mut self) -> Self {
            self.config = self.config.activation_boundaries(true);
            self
        }
        pub(crate) fn render(&mut self, draw: impl FnMut(&mut Context)) {
            self.run_with_events(Vec::new(), draw);
        }
        pub(crate) fn run_with_events(
            &mut self,
            events: Vec<slt::Event>,
            mut draw: impl FnMut(&mut Context),
        ) {
            for event in &events {
                if let slt::Event::Resize(width, height) = *event {
                    self.cells.0.resize(slt::Rect::new(0, 0, width, height));
                }
            }
            self.cells.0.reset();
            slt::frame_owned(
                &mut self.cells,
                &mut self.state,
                &self.config,
                events,
                &mut draw,
            )
            .unwrap();
        }
        fn line(&self, y: u32) -> String {
            (0..self.cells.0.area.width)
                .map(|x| self.cells.0.get(x, y).symbol.as_str())
                .collect()
        }
        pub(crate) fn text(&self) -> String {
            (0..self.cells.0.area.height)
                .map(|y| self.line(y))
                .collect::<Vec<_>>()
                .join("\n")
        }
        pub(crate) fn find_text(&self, expected: &str) -> Option<(u32, u32)> {
            (0..self.cells.0.area.height).find_map(|y| {
                let line = self.line(y);
                line.find(expected).map(|byte| {
                    (
                        unicode_width::UnicodeWidthStr::width(&line[..byte]) as u32,
                        y,
                    )
                })
            })
        }
        pub(crate) fn assert_contains(&self, expected: &str) {
            assert!(
                self.find_text(expected).is_some(),
                "missing {expected:?}:\n{}",
                self.text()
            );
        }
    }

    #[test]
    fn composer_only_requests_a_bitmap_for_empty_paste_or_explicit_shortcut() {
        let shortcut = KeyModifiers(KeyModifiers::CONTROL.0 | KeyModifiers::ALT.0);
        for (events, draft, requests_image) in [
            (slt::EventBuilder::new().paste(""), "", true),
            (
                slt::EventBuilder::new().key_with(KeyCode::Char('v'), shortcut),
                "",
                true,
            ),
            (slt::EventBuilder::new().paste(" "), " ", false),
            (
                slt::EventBuilder::new().paste("").paste("/paste-image"),
                "/paste-image",
                false,
            ),
            (
                slt::EventBuilder::new()
                    .key_with(KeyCode::Char('v'), shortcut)
                    .paste("日本語"),
                "日本語",
                false,
            ),
        ] {
            let mut backend = slt::TestBackend::new(86, 31);
            let mut state = SurfaceState::new();
            state.active_key = "env/thread".into();
            let view = ui::View::default();
            let mut editor = String::new();
            let mut modal = String::new();
            for _ in 0..4 {
                backend.render(|ctx| {
                    draw(ctx, &view, &mut editor, &mut modal, None, &mut state);
                });
            }
            backend.run_with_events(events.build(), |ctx| {
                let actions = draw(ctx, &view, &mut editor, &mut modal, None, &mut state);
                let image_requests = actions
                    .iter()
                    .filter(
                        |action| matches!(action, Action::Command(name) if name == "paste-image"),
                    )
                    .count();
                assert_eq!(image_requests, usize::from(requests_image), "{draft:?}");
            });
            assert_eq!(editor, draft);
        }
    }

    #[test]
    fn oversized_paste_preserves_exact_draft_and_selection() {
        for paste in [
            "界".repeat(MAX_DRAFT_BYTES / 3 + 1),
            "\n".repeat(MAX_EDITOR_LINES),
        ] {
            let original = "keep 日本語\nsecond line";
            let mut editor = original.to_owned();
            let mut modal_editor = String::new();
            let mut state = SurfaceState::new();
            state.active_key = "env/thread".into();
            let mut backend = slt::TestBackend::new(86, 31);
            let view = ui::View::default();
            for _ in 0..4 {
                backend.render(|ctx| {
                    draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
                });
            }
            let mut actions = Vec::new();
            backend.run_with_events(
                slt::EventBuilder::new()
                    .key_with(KeyCode::Char('a'), KeyModifiers::CONTROL)
                    .paste(paste)
                    .build(),
                |ctx| {
                    actions = draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
                },
            );
            assert_eq!(editor.len(), original.len());
            assert_eq!(editor, original);
            assert_eq!(state.composer.selected_text().as_deref(), Some(original));
            assert!(matches!(actions.as_slice(), [Action::EditorLimitReached]));
        }
    }

    #[test]
    fn growing_composer_measures_shared_rows_and_keeps_the_draft_through_reflow() {
        let mut backend = ResizableBackend::new(86, 31);
        let mut state = SurfaceState::new();
        state.active_key = "env/thread".into();
        let view = ui::View::default();
        let mut editor = String::new();
        let mut modal_editor = String::new();
        for _ in 0..3 {
            backend.render(|ctx| {
                draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            });
        }
        assert_eq!(editor_rows(&mut state.composer, 28), 1);
        let draft = "café 日本語 e\u{301} 👩\u{200d}💻  \n".repeat(20);
        backend.run_with_events(slt::EventBuilder::new().paste(&draft).build(), |ctx| {
            draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
        });
        for _ in 0..3 {
            backend.render(|ctx| {
                draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            });
        }
        assert_eq!(editor, draft);
        assert_eq!(editor_rows(&mut state.composer, 28), 9);
        let cursor = (state.composer.cursor_row, state.composer.cursor_col);
        for (width, height) in [(140, 50), (65, 22), (86, 31)] {
            backend.run_with_events(
                slt::EventBuilder::new().resize(width, height).build(),
                |ctx| {
                    draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
                },
            );
            for _ in 0..3 {
                backend.render(|ctx| {
                    draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
                });
            }
            assert_eq!(editor, draft);
            assert_eq!(
                (state.composer.cursor_row, state.composer.cursor_col),
                cursor
            );
            assert_eq!(
                state.composer.wrap_width,
                Some(pane_width(width, &state) - 3 - COMPOSER_GUTTER)
            );
            let rows = editor_rows(&mut state.composer, height - 3);
            assert!(rows <= 12 && rows <= (height - 3) / 3);
            assert!(
                state.composer.scroll_offset > 0,
                "overflow keeps the caret in the bounded viewport"
            );
        }
    }

    #[test]
    fn completion_is_above_the_prompt_and_whole_copy_preserves_editor_ownership() {
        let mut backend = slt::TestBackend::new(110, 38);
        let mut state = SurfaceState::new();
        state.active_key = "environment/current-thread".into();
        let view = ui::View::default();
        let mut editor = String::new();
        let mut modal_editor = String::new();
        for _ in 0..3 {
            backend.render(|ctx| {
                draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            });
        }
        backend.run_with_events(slt::EventBuilder::new().key('/').build(), |ctx| {
            draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
        });
        for _ in 0..3 {
            backend.render(|ctx| {
                draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            });
        }
        backend.run_with_events(
            slt::EventBuilder::new()
                .key('m')
                .key('o')
                .key('d')
                .key('e')
                .key('l')
                .build(),
            |ctx| {
                draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            },
        );
        for _ in 0..3 {
            backend.render(|ctx| {
                draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            });
        }
        assert_eq!(editor, "/model", "completion controls retain editor typing");
        let completion = backend
            .find_text("/model")
            .expect("slash completion visible");
        let quill = backend.find_text(PROMPT_GLYPH).expect("composer visible");
        let composer_top = quill.1 - 1;
        assert_eq!(backend.buffer().get(0, composer_top).symbol.as_str(), "╭");
        assert_eq!(
            backend.buffer().get(0, composer_top - 1).symbol.as_str(),
            "╰"
        );
        assert!(
            completion.1 < composer_top - 1,
            "completion stays inside the popup"
        );
        backend.run_with_events(
            slt::EventBuilder::new().key_code(KeyCode::Enter).build(),
            |ctx| {
                let actions = draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
                assert!(
                    actions
                        .iter()
                        .any(|a| matches!(a, Action::Command(name) if name == "model"))
                );
                assert!(!actions.iter().any(|a| matches!(a, Action::Send)));
            },
        );
        let draft = "café 日本語 e\u{301} 👩\u{200d}💻  \nsecond line  ";
        editor = draft.to_owned();
        for _ in 0..3 {
            backend.render(|ctx| {
                draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            });
        }
        backend.run_with_events(
            slt::EventBuilder::new().key_code(KeyCode::Left).build(),
            |ctx| {
                draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            },
        );
        let caret = (state.composer.cursor_row, state.composer.cursor_col);
        let modifiers = KeyModifiers(KeyModifiers::CONTROL.0 | KeyModifiers::ALT.0);
        backend.run_with_events(
            slt::EventBuilder::new()
                .key_with(KeyCode::Char('c'), modifiers)
                .build(),
            |ctx| {
                let actions = draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
                assert!(
                    !ctx.key_mod('c', modifiers),
                    "whole-draft copy claims the chord"
                );
                assert!(actions.is_empty());
            },
        );
        assert_eq!(editor, draft);
        assert_eq!(
            (state.composer.cursor_row, state.composer.cursor_col),
            caret
        );
        assert_eq!(state.active_key, "environment/current-thread");
        assert!(state.composer.selected_text().is_none());
        let modal = ui::Modal {
            title: "Write answer".into(),
            editor: true,
            action_stamp: 7,
            ..ui::Modal::default()
        };
        for _ in 0..3 {
            backend.render(|ctx| {
                draw(
                    ctx,
                    &view,
                    &mut editor,
                    &mut modal_editor,
                    Some(&modal),
                    &mut state,
                );
            });
        }
        backend.run_with_events(
            slt::EventBuilder::new()
                .key_with(KeyCode::Char('c'), modifiers)
                .build(),
            |ctx| {
                draw(
                    ctx,
                    &view,
                    &mut editor,
                    &mut modal_editor,
                    Some(&modal),
                    &mut state,
                );
                assert!(ctx.raw_events().any(|event| matches!(event, slt::Event::Key(key) if key.code == KeyCode::Char('c') && key.modifiers == modifiers)), "a modal excludes whole-draft copy");
            },
        );
        assert_eq!(editor, draft);
        assert_eq!(
            (state.composer.cursor_row, state.composer.cursor_col),
            caret
        );
    }

    #[test]
    fn source_switch_with_a_growing_draft_returns_focus_to_the_composer() {
        let mut backend = slt::TestBackend::new(110, 38);
        let mut state = SurfaceState::new();
        state.active_key = "env/first".into();
        let view = ui::View::default();
        let mut editor = String::new();
        let mut modal_editor = String::new();
        for _ in 0..3 {
            backend.render(|ctx| {
                draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            });
        }
        backend.render(|ctx| {
            ctx.focus_by_name("transcript");
            draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
        });
        backend.render(|ctx| {
            draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
        });
        assert_eq!(state.focused_control.as_deref(), Some("transcript"));
        state.active_key = "env/second".into();
        editor = "Different source draft\n".repeat(10);
        for _ in 0..3 {
            backend.render(|ctx| {
                draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            });
        }
        assert_eq!(state.focused_control.as_deref(), Some("composer"));
        backend.run_with_events(slt::EventBuilder::new().key('X').build(), |ctx| {
            draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
        });
        assert!(editor.ends_with('X'));
        assert_eq!(state.active_key, "env/second");
    }

    #[test]
    fn modal_open_requests_layout_and_focus_before_typing() {
        let mut backend = slt::TestBackend::new(140, 38);
        let mut state = SurfaceState::new();
        state.active_key = "env/thread".into();
        let view = ui::View::default();
        let mut editor = "draft".to_owned();
        let mut modal_editor = String::new();
        for _ in 0..3 {
            backend.render(|ctx| {
                draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            });
        }
        let modal = ui::Modal {
            title: "Commands".into(),
            editor: true,
            action_stamp: 1,
            ..ui::Modal::default()
        };
        for _ in 0..3 {
            backend.render(|ctx| {
                draw(
                    ctx,
                    &view,
                    &mut editor,
                    &mut modal_editor,
                    Some(&modal),
                    &mut state,
                );
            });
        }
        backend.run_with_events(slt::EventBuilder::new().paste("command").build(), |ctx| {
            draw(
                ctx,
                &view,
                &mut editor,
                &mut modal_editor,
                Some(&modal),
                &mut state,
            );
        });
        assert_eq!(modal_editor, "command");
    }

    #[test]
    fn focused_composer_selects_and_consumes_copy_without_an_app_action() {
        for modifiers in [KeyModifiers::CONTROL, KeyModifiers::SUPER] {
            let mut backend = slt::TestBackend::new(86, 31);
            let mut state = SurfaceState::new();
            state.active_key = "env/thread".into();
            let view = ui::View::default();
            let mut editor = "café 日本語\nnext line".to_owned();
            let mut modal_editor = String::new();
            for _ in 0..3 {
                backend.render(|ctx| {
                    draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
                });
            }
            let mut actions = Vec::new();
            backend.run_with_events(
                slt::EventBuilder::new()
                    .key_with(KeyCode::Char('c'), modifiers)
                    .build(),
                |ctx| {
                    actions = draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
                    assert!(
                        ctx.key_mod('c', modifiers),
                        "no selection leaves copy unclaimed"
                    );
                },
            );
            assert!(state.composer.selected_text().is_none());
            assert!(actions.is_empty());
            backend.run_with_events(
                slt::EventBuilder::new()
                    .key_with(KeyCode::Char('a'), modifiers)
                    .key_with(KeyCode::Char('c'), modifiers)
                    .build(),
                |ctx| {
                    actions = draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
                    assert!(!ctx.key_mod('a', modifiers));
                    assert!(
                        !ctx.key_mod('c', modifiers),
                        "selected focused editor owns copy"
                    );
                },
            );
            assert_eq!(
                state.composer.selected_text().as_deref(),
                Some("café 日本語\nnext line")
            );
            assert_eq!(editor, "café 日本語\nnext line");
            assert!(actions.is_empty());
            backend.render(|ctx| {
                ctx.focus_by_name("transcript");
                draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            });
            backend.run_with_events(
                slt::EventBuilder::new()
                    .key_with(KeyCode::Char('c'), modifiers)
                    .build(),
                |ctx| {
                    draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
                    assert!(
                        ctx.key_mod('c', modifiers),
                        "an unfocused selection cannot claim copy"
                    );
                },
            );
        }
    }

    #[test]
    fn you_card_surface_follows_the_longest_rendered_line() {
        let theme = crate::theme::Selection::default().colors;
        let mut state = SurfaceState::new();
        for (text, pane_width, longest) in [
            (
                "Tiny\nA **longer** [行](https://example.test/long-destination)",
                40,
                11,
            ),
            ("hello world cats", 15, 11),
        ] {
            let mut backend = slt::TestBackend::new(pane_width, 8);
            let message = ui::MessageView {
                key: "you".into(),
                role: "You".into(),
                text: text.into(),
                ..Default::default()
            };
            backend.render(|ctx| {
                ctx.set_theme(theme);
                transcript::draw_message(
                    ctx,
                    &message,
                    true,
                    &mut state,
                    reports::Geometry {
                        width: pane_width - MESSAGE_INSET,
                        prose_width: pane_width - MESSAGE_INSET,
                        height: 8,
                    },
                    pane_width,
                );
            });
            let pad = MESSAGE_INSET + longest;
            for y in 0..3 {
                let rail = backend.buffer().get(0, y);
                assert_eq!(rail.symbol.as_str(), "▎", "rail on row {y} of {text:?}");
                assert_eq!(rail.style.fg, Some(theme.primary));
                let padding = backend.buffer().get(pad, y);
                assert_eq!(padding.symbol.as_str(), " ");
                assert_eq!(
                    padding.style.bg,
                    Some(theme.surface),
                    "right padding on row {y} of {text:?}"
                );
                assert_eq!(
                    backend.buffer().get(pad + 1, y).style.bg,
                    None,
                    "canvas beyond the card on row {y} of {text:?}"
                );
            }
        }
    }

    #[test]
    fn rail_breakpoints_preserve_the_scrolled_item_with_and_without_navigation() {
        let mut backend = ResizableBackend::new(170, 24);
        let mut state = SurfaceState::new();
        state.active_key = "env/thread".into();
        let mut view = ui::View {
            messages: (0..20)
                .map(|i| ui::MessageView {
                    key: format!("item-{i}"),
                    role: "Agent".into(),
                    text: format!("Item {i}\n\n```diff\n+{}\n```", "text ".repeat(24)).into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let mut draft = "Retained draft · 日本語".to_owned();
        let mut modal = String::new();
        for (width, nav, expected_rail) in [
            (170, false, true),
            (124, false, false),
            (125, false, true),
            (158, true, false),
            (159, true, true),
            (150, true, false),
            (150, false, true),
        ] {
            state.browse_open = nav;
            for step in 0..5 {
                let events = if step == 0 {
                    vec![slt::Event::Resize(width, 24)]
                } else {
                    vec![]
                };
                backend.run_with_events(events, |ctx| {
                    draw(ctx, &view, &mut draft, &mut modal, None, &mut state);
                });
                if let Some(layout) = &state.transcript_layout {
                    view.transcript_scroll = layout.top;
                    view.follow = layout.follow;
                }
            }
            assert_eq!(
                backend.find_text("Thread context").is_some(),
                expected_rail,
                "{width}, nav {nav}"
            );
            let layout = state.transcript_layout.as_ref().unwrap();
            if width == 170 {
                view.transcript_scroll = layout.item_offset("item-5").unwrap() + 1;
                view.follow = false;
                for _ in 0..2 {
                    backend.render(|ctx| {
                        draw(ctx, &view, &mut draft, &mut modal, None, &mut state);
                    });
                }
            }
            let layout = state.transcript_layout.as_ref().unwrap();
            assert_eq!(
                layout.item_at(layout.top),
                Some(("item-5", 1)),
                "{width}, nav {nav}"
            );
            assert_eq!(draft, "Retained draft · 日本語");
        }
    }

    #[test]
    fn opening_the_rail_at_the_same_pane_width_preserves_the_diff_anchor() {
        let mut backend = ResizableBackend::new(100, 24);
        let mut state = SurfaceState::new();
        state.active_key = "env/thread".into();
        let mut view = ui::View {
            messages: (0..20)
                .map(|i| ui::MessageView {
                    key: format!("item-{i}"),
                    role: "Agent".into(),
                    text: format!("Item {i}\n\n```diff\n+{}\n```", "x".repeat(90)).into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let mut draft = String::new();
        let mut modal = String::new();
        let mut frame = |events, requested: Option<usize>| {
            if let Some(top) = requested {
                view.transcript_scroll = top;
            }
            backend.run_with_events(events, |ctx| {
                draw(ctx, &view, &mut draft, &mut modal, None, &mut state);
            });
            if let Some(layout) = &state.transcript_layout {
                view.transcript_scroll = layout.top;
                view.follow = layout.follow;
            }
            state.transcript_layout.clone()
        };

        frame(vec![], None);
        let wide = frame(vec![], None).unwrap();
        let top = wide.item_offset("item-12").unwrap() + 1;
        let before = frame(vec![], Some(top)).unwrap();
        assert_eq!(before.item_at(before.top), Some(("item-12", 1)));

        assert!(frame(vec![slt::Event::Resize(132, 24)], None).is_none());
        frame(vec![], None);
        let after = frame(vec![], None).unwrap();
        assert_eq!(after.width, before.width);
        assert!(after.top > before.top, "diff lines wrap with the rail open");
        assert_eq!(after.item_at(after.top), Some(("item-12", 1)));
        backend.assert_contains("Thread context");
    }

    #[test]
    fn closing_the_rail_widens_tables_and_diffs_and_keeps_prose_wrapped() {
        let mut backend = ResizableBackend::new(158, 36);
        let mut state = SurfaceState::new();
        state.active_key = "env/thread".into();
        let view = ui::View { messages: vec![ui::MessageView {
            key: "wide".into(), role: "Agent".into(),
            text: format!("{}ProseTail\n\n| Header | Value |\n|---|---|\n| {} | TableTail |\n\n```diff\n+{}DiffTail\n```", "word ".repeat(20), "column ".repeat(13), "a".repeat(103)).into(),
            ..Default::default()
        }].into(), ..Default::default() };
        for collapsed in [false, true] {
            state.rail_collapsed = collapsed;
            for _ in 0..4 {
                backend.render(|ctx| {
                    draw(
                        ctx,
                        &view,
                        &mut String::new(),
                        &mut String::new(),
                        None,
                        &mut state,
                    );
                });
            }
            let x = |word| {
                backend
                    .find_text(word)
                    .unwrap_or_else(|| panic!("missing {word}\n{}", backend.text()))
                    .0
            };
            assert!(x("ProseTail") < MESSAGE_WIDTH);
            assert_eq!(x("DiffTail") > MESSAGE_WIDTH, collapsed);
            assert_eq!(x("TableTail") > MESSAGE_WIDTH, collapsed);
        }
    }

    #[test]
    fn responsive_primary_controls_are_visible_and_addressable() {
        for (width, height) in [(48, 20), (60, 20), (65, 22), (110, 31), (140, 38)] {
            let mut backend = slt::TestBackend::new(width, height);
            let mut state = SurfaceState::new();
            state.active_key = "env/thread".into();
            let view = ui::View::default();
            let mut editor = "retained draft".to_owned();
            let mut modal_editor = String::new();
            for _ in 0..3 {
                backend.render(|ctx| {
                    draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
                });
            }
            for label in [
                "Threads",
                "Actions",
                PROMPT_GLYPH,
                "Model",
                "retained draft",
            ] {
                backend.assert_contains(label);
            }
            backend.assert_contains(" Model ");
            backend.assert_contains(" ? ");
            backend.assert_not_contains("[ Model ]");
            backend.assert_not_contains("Stop");
            assert!(
                !state.navigator_shown,
                "Browse starts closed at {width} columns"
            );
            let (x, y) = backend
                .find_text("Actions")
                .expect("actions control visible");
            let mut actions = Vec::new();
            backend.run_with_events(slt::EventBuilder::new().click(x, y).build(), |ctx| {
                actions = draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            });
            assert!(
                actions.iter().any(
                    |action| matches!(action, Action::Command(command) if command == "palette")
                )
            );
            backend.run_with_events(
                slt::EventBuilder::new().resize(width, height).build(),
                |ctx| {
                    draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
                },
            );
            assert_eq!(editor, "retained draft");
        }
    }

    #[test]
    fn source_qualified_jump_uses_full_slt_measurements_after_layout_and_resize() {
        let mut backend = slt::TestBackend::new(110, 38);
        let mut state = SurfaceState::new();
        state.active_key = "env/thread".into();
        let mut view = ui::View {
            follow: true,
            ..ui::View::default()
        };
        view.messages = (0..12)
            .map(|index| ui::MessageView {
                key: format!("env/thread/generation/item-{index}"),
                text: format!("Message {index}\n\n{}", "Paragraph\n\n".repeat(6)).into(),
                ..ui::MessageView::default()
            })
            .collect();
        let mut editor = String::new();
        let mut modal_editor = String::new();
        for _ in 0..3 {
            backend.render(|ctx| {
                draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            });
        }
        let layout = state.transcript_layout.as_ref().unwrap();
        assert_eq!(
            layout.items.len(),
            12,
            "offscreen messages retain full measurements"
        );
        assert!(layout.max > 0);
        let expected = layout.items[5].1;
        assert!(expected > 0 && expected < layout.max);
        view.follow = false;
        let target = &view.messages[5];
        state.transcript_jump = Some((
            target.key.clone(),
            reports::content_revision(&target.text),
            0,
        ));
        backend.render(|ctx| {
            draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
        });
        assert!(state.transcript_jump.is_none());
        assert_eq!(state.transcript_layout.as_ref().unwrap().top, expected);
        backend.assert_contains("Message 5");
        view.transcript_scroll = expected;
        state.transcript_jump = Some((
            target.key.clone(),
            reports::content_revision(&target.text),
            1,
        ));
        backend.run_with_events(slt::EventBuilder::new().resize(110, 38).build(), |ctx| {
            draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
        });
        assert!(
            state.transcript_jump.is_some(),
            "resize invalidates previous geometry without discarding the jump"
        );
        backend.render(|ctx| {
            draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
        });
        assert!(state.transcript_jump.is_none());
        assert_eq!(state.transcript_layout.as_ref().unwrap().top, expected + 1);
    }

    #[test]
    fn modal_save_chord_submits_only_the_focused_settled_editor() {
        let mut backend = slt::TestBackend::new(110, 38);
        let mut state = SurfaceState::new();
        let view = ui::View::default();
        let modal = ui::Modal {
            title: "Find in loaded messages".into(),
            editor: true,
            action_stamp: 1,
            ..ui::Modal::default()
        };
        let mut editor = "draft".to_owned();
        let mut modal_editor = "match".to_owned();
        for _ in 0..3 {
            backend.render(|ctx| {
                draw(
                    ctx,
                    &view,
                    &mut editor,
                    &mut modal_editor,
                    Some(&modal),
                    &mut state,
                );
            });
        }
        let mut actions = Vec::new();
        backend.run_with_events(
            slt::EventBuilder::new()
                .key_with(KeyCode::Char(']'), KeyModifiers::CONTROL)
                .build(),
            |ctx| {
                actions = draw(
                    ctx,
                    &view,
                    &mut editor,
                    &mut modal_editor,
                    Some(&modal),
                    &mut state,
                );
            },
        );
        assert_eq!(modal_editor, "match");
        assert_eq!(editor, "draft");
        assert_eq!(
            actions
                .iter()
                .filter(|action| matches!(action, Action::ModalSubmit))
                .count(),
            1
        );
        assert!(actions.iter().all(|action| !matches!(action, Action::Send)));
    }

    #[test]
    fn overlays_mask_their_exact_sheet_and_keep_the_backdrop_visible() {
        for (width, height) in [(40, 12), (65, 16), (120, 35)] {
            let mut backend = slt::TestBackend::new(width, height);
            let mut state = SurfaceState::new();
            let fill = "▒".repeat(width as usize);
            let backdrop_color = slt::Color::Rgb(45, 28, 58);
            let backdrop = |ctx: &mut Context| {
                ctx.container()
                    .w(width)
                    .h(height)
                    .bg(backdrop_color)
                    .col(|ctx| {
                        for _ in 0..height {
                            ctx.text(&fill);
                        }
                    });
            };
            let mut modal_editor = String::new();
            for (title, editor_open, has_choices) in [
                ("Actions", true, true),
                ("Choose model", false, true),
                ("Confirm change", false, true),
                ("Review detail", false, false),
                ("Keyboard shortcuts", false, false),
            ] {
                let help = title == "Keyboard shortcuts";
                let modal = ui::Modal {
                    title: title.into(),
                    editor: editor_open,
                    action_stamp: u64::from(editor_open) + 1,
                    description: "Review the selected source.".into(),
                    items: if has_choices {
                        vec![
                            ui::ModalItem {
                                label: "First choice".into(),
                                ..Default::default()
                            },
                            ui::ModalItem {
                                label: "Second choice".into(),
                                ..Default::default()
                            },
                        ]
                    } else {
                        Vec::new()
                    },
                    ..ui::Modal::default()
                };
                if help {
                    state.show_help();
                }
                let mut rect = None;
                for _ in 0..3 {
                    backend.render(|ctx| {
                        backdrop(ctx);
                        if help {
                            overlays::draw_help(ctx, &mut state.help, false);
                        } else {
                            overlays::draw_modal(
                                ctx,
                                &modal,
                                &mut modal_editor,
                                &mut state,
                                &mut Vec::new(),
                            );
                        }
                        rect = ctx.measured_layout_rect(if help {
                            "t3oxide.help"
                        } else {
                            "t3oxide.modal"
                        });
                    });
                }
                let rect = rect.expect("overlay has settled geometry");
                if title == "Actions" {
                    for (label, muted) in [("First choice", false), ("Second choice", true)] {
                        let (x, y) = backend.find_text(label).expect("picker choice visible");
                        let style = backend.buffer().get(x, y).style;
                        assert_eq!(style.modifiers.contains(slt::Modifiers::DIM), muted);
                    }
                }
                if title == "Confirm change" && width == 120 {
                    assert!(rect.width < 40, "short confirmation should fit its content");
                }
                let mut outside_glyphs = 0;
                for y in 0..height {
                    for x in 0..width {
                        let cell = backend.buffer().get(x, y);
                        let glyph = cell.symbol.as_str();
                        if rect.contains(x, y) {
                            assert_ne!(glyph, "▒", "underlay inside {title} at {x},{y}");
                        } else {
                            assert_eq!(glyph, "▒", "missing backdrop outside {title} at {x},{y}");
                            assert_eq!(
                                cell.style.bg,
                                Some(backdrop_color),
                                "background overflow outside {title} at {x},{y}"
                            );
                            outside_glyphs += 1;
                        }
                    }
                }
                assert!(outside_glyphs > 0, "{title} obscures {width}×{height}");
            }
        }
    }

    #[test]
    fn help_preserves_draft_and_picker_caret() {
        let mut backend = slt::TestBackend::new(78, 20);
        let mut state = SurfaceState::new();
        state.active_key = "env/thread".into();
        let view = ui::View::default();
        let mut editor = "draft".to_owned();
        let mut modal_editor = "filter".to_owned();
        let modal = ui::Modal {
            title: "Switch".into(),
            editor: true,
            action_stamp: 1,
            ..ui::Modal::default()
        };
        let mut frame = |ctx: &mut Context, dialog| {
            draw(
                ctx,
                &view,
                &mut editor,
                &mut modal_editor,
                dialog,
                &mut state,
            )
        };
        for _ in 0..4 {
            backend.render(|ctx| {
                ctx.focus_by_name("composer");
                frame(ctx, None);
            });
        }
        backend.run_with_events(slt::EventBuilder::new().key('?').build(), |ctx| {
            assert!(matches!(
                frame(ctx, None).as_slice(),
                [Action::DraftChanged]
            ));
        });
        for _ in 0..4 {
            backend.render(|ctx| {
                frame(ctx, Some(&modal));
            });
        }
        backend.run_with_events(
            slt::EventBuilder::new().key_code(KeyCode::Left).build(),
            |ctx| {
                frame(ctx, Some(&modal));
            },
        );
        backend.run_with_events(
            slt::EventBuilder::new().key_code(KeyCode::F(8)).build(),
            |ctx| {
                assert!(frame(ctx, Some(&modal)).is_empty());
            },
        );
        backend.assert_contains("Keyboard shortcuts");
        backend.run_with_events(
            slt::EventBuilder::new()
                .key_with(KeyCode::Char('s'), KeyModifiers::CONTROL)
                .build(),
            |ctx| {
                assert!(matches!(
                    frame(ctx, Some(&modal)).as_slice(),
                    [Action::Stop]
                ));
            },
        );
        backend.run_with_events(
            slt::EventBuilder::new().key_code(KeyCode::Esc).build(),
            |ctx| {
                assert!(frame(ctx, Some(&modal)).is_empty());
            },
        );
        for _ in 0..4 {
            backend.render(|ctx| {
                frame(ctx, Some(&modal));
            });
        }
        backend.run_with_events(slt::EventBuilder::new().key('?').build(), |ctx| {
            assert!(matches!(
                frame(ctx, Some(&modal)).as_slice(),
                [Action::ModalEditChanged]
            ));
        });
        assert_eq!(editor, "draft?");
        assert_eq!(modal_editor, "filte?r");
    }

    #[test]
    fn changed_picker_results_wait_for_their_new_geometry() {
        let mut backend = slt::TestBackend::new(78, 20);
        let mut state = SurfaceState::new();
        let view = ui::View::default();
        let mut editor = String::new();
        let mut modal_editor = String::new();
        let mut modal = ui::Modal {
            title: "Switch".into(),
            editor: true,
            action_stamp: 1,
            items: vec![ui::ModalItem {
                label: "Original source".into(),
                ..Default::default()
            }],
            ..ui::Modal::default()
        };
        for _ in 0..3 {
            backend.render(|ctx| {
                draw(
                    ctx,
                    &view,
                    &mut editor,
                    &mut modal_editor,
                    Some(&modal),
                    &mut state,
                );
            });
        }
        modal.action_stamp += 1;
        modal.items[0].label = "Replacement source".into();
        backend.run_with_events(
            slt::EventBuilder::new().key_code(KeyCode::Enter).build(),
            |ctx| {
                let actions = draw(
                    ctx,
                    &view,
                    &mut editor,
                    &mut modal_editor,
                    Some(&modal),
                    &mut state,
                );
                assert!(actions.iter().all(|action| !matches!(
                    action,
                    Action::ModalChoice(_) | Action::ModalEditChanged
                )));
            },
        );
    }

    #[test]
    fn queued_picker_enter_uses_its_own_query_refresh() {
        let mut backend = slt::TestBackend::new(78, 20);
        let mut state = SurfaceState::new();
        let mut query = String::new();
        let mut modal = ui::Modal {
            title: "Actions".into(),
            editor: true,
            action_stamp: 1,
            items: vec![ui::ModalItem {
                label: "Previous option".into(),
                ..Default::default()
            }],
            ..ui::Modal::default()
        };
        for _ in 0..3 {
            backend.render(|ctx| {
                overlays::draw_modal(ctx, &modal, &mut query, &mut state, &mut Vec::new());
            });
        }
        backend.run_with_events(slt::EventBuilder::new().key('c').build(), |ctx| {
            let mut actions = Vec::new();
            overlays::draw_modal(ctx, &modal, &mut query, &mut state, &mut actions);
            assert!(matches!(actions.as_slice(), [Action::ModalEditChanged]));
        });
        modal.action_stamp += 1;
        modal.items[0].label = "Current option".into();
        backend.run_with_events(
            slt::EventBuilder::new().key_code(KeyCode::Enter).build(),
            |ctx| {
                let mut actions = Vec::new();
                overlays::draw_modal(ctx, &modal, &mut query, &mut state, &mut actions);
                assert!(matches!(actions.as_slice(), [Action::ModalChoice(0)]));
            },
        );
        assert_eq!(query, "c");
    }

    #[test]
    fn local_menu_search_dispatches_the_original_choice_index_once() {
        let mut backend = slt::TestBackend::new(78, 20);
        let mut state = SurfaceState::new();
        let mut editor = "retained form".to_owned();
        let modal = ui::Modal {
            title: "Choose an environment".into(),
            description: "Select a configured source.".into(),
            action_stamp: 1,
            items: [
                "Alpha", "Beta", "Gamma", "Delta", "Epsilon", "Zeta", "Azure",
            ]
            .into_iter()
            .map(|label| ui::ModalItem {
                label: label.into(),
                ..Default::default()
            })
            .collect(),
            ..ui::Modal::default()
        };
        for _ in 0..3 {
            backend.render(|ctx| {
                overlays::draw_modal(ctx, &modal, &mut editor, &mut state, &mut Vec::new());
            });
        }
        backend.run_with_events(
            slt::EventBuilder::new()
                .key('a')
                .key('z')
                .key('r')
                .key_code(KeyCode::Enter)
                .key_code(KeyCode::Enter)
                .build(),
            |ctx| {
                let mut actions = Vec::new();
                overlays::draw_modal(ctx, &modal, &mut editor, &mut state, &mut actions);
                assert!(matches!(actions.as_slice(), [Action::ModalChoice(6)]));
            },
        );
        assert_eq!(editor, "retained form");
        backend.assert_contains("Azure");
    }

    #[test]
    fn project_list_navigation_retains_content_and_exact_source() {
        use slt::{EventBuilder, TestBackend};
        let mut state = SurfaceState::new();
        state.attention_mode = true;
        let source = Source {
            profile: 2,
            thread: "source-thread".into(),
            environment: "native-environment".into(),
            environment_label: "Environment".into(),
            environment_badge: "▣".into(),
            project_id: "project-id".into(),
            project: "Project".into(),
        };
        state.questions.push(AttentionItem {
            key: "source/revision/question".into(),
            source: source.clone(),
            title: "Choose target".into(),
            summary: "Where should the build run?".into(),
            supporting_markdown: "# Evidence\n- Scoped native request".into(),
            request: serde_json::json!({"id":"request","revision":"exact"}),
            ..AttentionItem::default()
        });
        state.questions.push(AttentionItem {
            key: "remote/question".into(),
            source: Source {
                environment: "remote-environment".into(),
                environment_label: "Remote".into(),
                ..source.clone()
            },
            title: "Remote target".into(),
            ..AttentionItem::default()
        });
        let mut backend = TestBackend::new(110, 38);
        let view = ui::View::default();
        let mut editor = String::new();
        let mut modal_editor = String::new();
        for _ in 0..2 {
            backend.render(|ctx| {
                draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            });
        }
        backend.assert_contains("Remote");
        let (x, y) = backend
            .find_text("Choose target")
            .expect("native question is visible");
        backend.run_with_events(EventBuilder::new().click(x, y).build(), |ctx| {
            draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
        });
        let (x, y) = backend
            .find_text("▾ Project")
            .expect("project group header");
        backend.run_with_events(EventBuilder::new().click(x, y).build(), |ctx| {
            draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
        });
        backend.render(|ctx| {
            draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
        });
        backend.assert_contains("Evidence");
        assert_eq!(
            state.selected_project.as_deref(),
            Some(source.project_key().as_str())
        );
        assert_eq!(
            state.selected_question.as_deref(),
            Some("source/revision/question")
        );
        backend.render(|ctx| {
            draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
        });
        backend.assert_contains("Evidence");
        let (x, y) = backend
            .find_text("Conversation")
            .expect("source action visible beside supporting content");
        let mut actions = Vec::new();
        backend.run_with_events(EventBuilder::new().click(x, y).build(), |ctx| {
            actions = draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
        });
        assert!(
            actions
                .iter()
                .any(|action| matches!(action, Action::OpenSource(actual) if actual == &source))
        );
        assert!(!state.attention_mode);
    }

    #[test]
    fn narrow_conversation_and_question_sheet_keep_primary_controls_visible() {
        use slt::TestBackend;
        let mut backend = TestBackend::new(60, 16);
        let mut state = SurfaceState::new();
        state.active_key = "environment/thread".into();
        let view = ui::View::default();
        let mut editor = "draft".to_owned();
        let mut modal_editor = String::new();
        for _ in 0..2 {
            backend.render(|ctx| {
                draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            });
        }
        backend.assert_contains(PROMPT_GLYPH);
        backend.assert_contains("Threads");
        backend.assert_contains("Ctrl+Enter send");
        state.attention_mode = true;
        state.questions.push(AttentionItem {
            key: "question".into(),
            source: Source {
                project_id: "project".into(),
                project: "Project".into(),
                environment: "environment".into(),
                environment_label: "Env".into(),
                ..Source::default()
            },
            title: "Native question".into(),
            summary: "Choose a build target".into(),
            ..AttentionItem::default()
        });
        state.selected_question = Some("question".into());
        for _ in 0..2 {
            backend.render(|ctx| {
                draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            });
        }
        backend.assert_contains("Needs you");
        backend.assert_contains("Project");
        backend.assert_contains("Answer");
        backend.assert_contains("Conversation");
    }

    #[test]
    fn changed_or_removed_question_retains_context_without_answering() {
        use slt::{EventBuilder, TestBackend};
        let question = AttentionItem {
            key: "env/thread/request".into(),
            source: Source {
                environment: "env".into(),
                thread: "thread".into(),
                project_id: "project".into(),
                project: "Project".into(),
                ..Source::default()
            },
            title: "Choose target".into(),
            summary: "Original question wording".into(),
            supporting_markdown: "Retained native evidence".into(),
            supporting_source_key: "env/thread/item".into(),
            supporting_links: Default::default(),
            supporting_revision: "item-revision".into(),
            supporting_truncated: true,
            request: serde_json::json!({"id":"request", "question":"Original question wording"}),
        };
        let mut state = SurfaceState::new();
        state.attention_mode = true;
        state.projects.push(Source {
            project_id: "idle".into(),
            project: "Idle project".into(),
            environment: "env".into(),
            ..Source::default()
        });
        state.questions.push(question.clone());
        state.selected_question = Some(question.key.clone());
        let mut backend = TestBackend::new(110, 38);
        let view = ui::View::default();
        let mut editor = String::new();
        let mut modal_editor = String::new();
        for _ in 0..2 {
            backend.render(|ctx| {
                draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            });
        }
        backend.assert_contains("Choose target");
        state.questions[0].summary = "Changed question wording".into();
        state.questions[0].request["question"] = Value::String("Changed question wording".into());
        for _ in 0..2 {
            backend.render(|ctx| {
                draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            });
        }
        backend.assert_contains("Question changed");
        backend.assert_contains("Original question wording");
        backend.assert_contains("Retained native evidence");
        backend.assert_contains("…");
        let (x, y) = backend
            .find_text("Answer")
            .expect("disabled answer stays visible");
        let mut actions = Vec::new();
        backend.run_with_events(EventBuilder::new().click(x, y).build(), |ctx| {
            actions = draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
        });
        assert!(
            actions
                .iter()
                .all(|action| !matches!(action, Action::Answer(_)))
        );
        state.questions.clear();
        for _ in 0..2 {
            backend.render(|ctx| {
                draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            });
        }
        backend.assert_contains("Source unavailable");
        backend.assert_contains("Retained native evidence");
        let (x, y) = backend
            .find_text("Conversation")
            .expect("retained source remains openable");
        backend.run_with_events(EventBuilder::new().click(x, y).build(), |ctx| {
            actions = draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
        });
        assert!(actions.iter().any(
            |action| matches!(action, Action::OpenSource(source) if source == &question.source)
        ));
    }

    #[test]
    fn enter_edits_the_draft_when_the_file_popup_is_too_short_to_render() {
        let mut backend = ResizableBackend::new(100, 8);
        let mut state = SurfaceState::new();
        state.active_key = "env/thread".into();
        state.files.set_scope(Some(files::FileScope {
            environment: "env".into(),
            thread: "thread".into(),
            root: "/fixture/worktree".into(),
            generation: 1,
        }));
        let view = ui::View::default();
        let mut editor = "@file".to_owned();
        let mut modal_editor = String::new();
        backend.render(|ctx| {
            draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            ctx.focus_by_name("composer");
        });
        state.files.armed = true;
        state.files.update(&state.composer);
        let id = state.files.query.as_ref().unwrap().id.clone();
        state.files.receive(&id, vec!["file-result.md".into()]);
        backend.render(|ctx| {
            draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
        });
        backend.assert_contains("file-result.md");

        backend.run_with_events(vec![slt::Event::Resize(100, 7)], |ctx| {
            draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
        });
        assert!(backend.find_text("file-result.md").is_none());
        assert_eq!(state.files.query.as_ref().unwrap().paths.len(), 1);
        backend.run_with_events(
            slt::EventBuilder::new().key_code(KeyCode::Enter).build(),
            |ctx| {
                draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            },
        );
        assert_eq!(editor, "@file\n");
    }

    #[test]
    fn editor_owns_enter_completion_and_send_across_settled_frames() {
        use slt::{EventBuilder, TestBackend};
        let mut backend = TestBackend::new(110, 38);
        let mut state = SurfaceState::new();
        state.active_key = "environment/thread".into();
        let view = ui::View::default();
        let mut editor = "draft".to_owned();
        let mut modal_editor = String::new();
        backend.render(|ctx| {
            draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
        });
        backend.render(|ctx| {
            ctx.focus_by_name("composer");
            draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
        });
        let mut actions = Vec::new();
        backend.run_with_events(
            EventBuilder::new().key_code(KeyCode::Enter).build(),
            |ctx| {
                actions = draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            },
        );
        assert_eq!(editor, "draft\n");
        assert!(actions.iter().all(|action| !matches!(action, Action::Send)));
        for (code, modifiers) in [
            (KeyCode::Enter, KeyModifiers::SUPER),
            (KeyCode::Enter, KeyModifiers::CONTROL),
            (KeyCode::Enter, KeyModifiers::SHIFT),
            (
                KeyCode::Enter,
                KeyModifiers(KeyModifiers::SUPER.0 | KeyModifiers::SHIFT.0),
            ),
            (KeyCode::Char(']'), KeyModifiers::CONTROL),
            (KeyCode::Char('\\'), KeyModifiers::CONTROL),
            (KeyCode::Char('5'), KeyModifiers::CONTROL),
            (KeyCode::Char('4'), KeyModifiers::CONTROL),
        ] {
            backend.run_with_events(
                EventBuilder::new()
                    .key_with(code.clone(), modifiers)
                    .build(),
                |ctx| {
                    actions = draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
                },
            );
            assert_eq!(editor, "draft\n", "{code:?} {modifiers:?} inserted text");
            assert_eq!(
                actions
                    .iter()
                    .filter(|action| matches!(action, Action::Send))
                    .count(),
                1,
                "{code:?} {modifiers:?}"
            );
        }
        backend.run_with_events(
            EventBuilder::new()
                .key_with(KeyCode::Char('s'), KeyModifiers::CONTROL)
                .build(),
            |ctx| {
                actions = draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            },
        );
        assert!(actions.iter().any(|action| matches!(action, Action::Stop)));
        assert!(actions.iter().all(|action| !matches!(action, Action::Send)));
        editor = String::new();
        backend.render(|ctx| {
            draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
        });
        backend.run_with_events(EventBuilder::new().key('/').build(), |ctx| {
            draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
        });
        backend.run_with_events(
            EventBuilder::new()
                .key('m')
                .key('o')
                .key('d')
                .key('e')
                .key('l')
                .build(),
            |ctx| {
                draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            },
        );
        backend.run_with_events(
            EventBuilder::new().key_code(KeyCode::Enter).build(),
            |ctx| {
                actions = draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            },
        );
        assert_eq!(editor, "/model");
        assert!(
            actions
                .iter()
                .any(|action| matches!(action, Action::Command(command) if command == "model"))
        );
        assert!(actions.iter().all(|action| !matches!(action, Action::Send)));
        editor = String::new();
        backend.render(|ctx| {
            draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
        });
        backend.run_with_events(EventBuilder::new().paste("/model").build(), |ctx| {
            draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
        });
        backend.run_with_events(
            EventBuilder::new().key_code(KeyCode::Enter).build(),
            |ctx| {
                actions = draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            },
        );
        assert_eq!(editor, "/model\n");
        assert!(
            actions
                .iter()
                .all(|action| !matches!(action, Action::Command(_) | Action::Send))
        );
    }
    #[test]
    fn compact_commands_keep_editor_choices_and_close_reachable() {
        let mut backend = slt::TestBackend::new(65, 12);
        let mut state = SurfaceState::new();
        state.active_key = "env/thread".into();
        let view = ui::View::default();
        let mut editor = "keep my draft".to_owned();
        let mut modal_editor = String::new();
        let modal = ui::Modal {
            title: "Actions".into(),
            editor: true,
            action_stamp: 20,
            description: "Long guidance ".repeat(30),
            items: vec![
                ui::ModalItem {
                    label: "First".into(),
                    ..Default::default()
                },
                ui::ModalItem {
                    label: "Second".into(),
                    ..Default::default()
                },
            ],
            footer: "↑↓ choose · Enter run · Esc close".into(),
            ..Default::default()
        };
        for _ in 0..4 {
            backend.render(|ctx| {
                draw(
                    ctx,
                    &view,
                    &mut editor,
                    &mut modal_editor,
                    Some(&modal),
                    &mut state,
                );
            });
        }
        backend.assert_contains("Actions");
        let (left, top) = backend.find_text("╭").expect("rounded top border");
        assert_eq!(backend.find_text("×").unwrap().1, top + 1);
        assert_eq!(backend.buffer().get(left, top + 1).symbol, "│");
        backend.assert_contains("×");
        backend.assert_contains("Esc close");
        let mut actions = Vec::new();
        backend.run_with_events(
            slt::EventBuilder::new()
                .key_code(KeyCode::Down)
                .key_code(KeyCode::Enter)
                .build(),
            |ctx| {
                actions = draw(
                    ctx,
                    &view,
                    &mut editor,
                    &mut modal_editor,
                    Some(&modal),
                    &mut state,
                );
            },
        );
        assert!(
            actions
                .iter()
                .any(|action| matches!(action, Action::ModalChoice(1)))
        );
        assert_eq!(editor, "keep my draft");
        assert_eq!(modal_editor, "");
    }

    #[test]
    fn menu_arrows_select_once_and_multiline_answers_keep_enter() {
        let mut backend = slt::TestBackend::new(70, 22);
        let mut state = SurfaceState::new();
        let view = ui::View::default();
        let mut editor = "draft".to_owned();
        let mut modal_editor = String::new();
        let modal = ui::Modal {
            title: "Effort".into(),
            action_stamp: 21,
            items: vec![
                ui::ModalItem {
                    label: "Low".into(),
                    ..Default::default()
                },
                ui::ModalItem {
                    label: "High".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        for _ in 0..4 {
            backend.render(|ctx| {
                draw(
                    ctx,
                    &view,
                    &mut editor,
                    &mut modal_editor,
                    Some(&modal),
                    &mut state,
                );
            });
        }
        let mut actions = Vec::new();
        backend.run_with_events(
            slt::EventBuilder::new()
                .key_code(KeyCode::Down)
                .key_code(KeyCode::Enter)
                .build(),
            |ctx| {
                actions = draw(
                    ctx,
                    &view,
                    &mut editor,
                    &mut modal_editor,
                    Some(&modal),
                    &mut state,
                );
            },
        );
        assert_eq!(
            actions
                .iter()
                .filter(|action| matches!(action, Action::ModalChoice(1)))
                .count(),
            1
        );
        assert!(actions.iter().all(|action| !matches!(action, Action::Send)));
        let custom = ui::Modal {
            title: "Decision".into(),
            editor: true,
            multiline: true,
            action_stamp: 22,
            ..Default::default()
        };
        for _ in 0..4 {
            backend.render(|ctx| {
                draw(
                    ctx,
                    &view,
                    &mut editor,
                    &mut modal_editor,
                    Some(&custom),
                    &mut state,
                );
            });
        }
        backend.run_with_events(
            slt::EventBuilder::new().key_code(KeyCode::Enter).build(),
            |ctx| {
                actions = draw(
                    ctx,
                    &view,
                    &mut editor,
                    &mut modal_editor,
                    Some(&custom),
                    &mut state,
                );
            },
        );
        assert_eq!(modal_editor, "\n");
        assert!(
            actions
                .iter()
                .all(|action| !matches!(action, Action::ModalSubmit | Action::Send))
        );
    }
    #[test]
    fn recovery_body_pages_without_activating_its_submit_choice() {
        let mut backend = slt::TestBackend::new(60, 18);
        let mut state = SurfaceState::new();
        let view = ui::View::default();
        let mut editor = "draft".to_owned();
        let mut modal_editor = String::new();
        let modal = ui::Modal {
            title: "Review answers".into(),
            action_stamp: 25,
            detail: (0..70)
                .map(|i| format!("Answer row {i}\n\n"))
                .collect::<String>(),
            items: vec![ui::ModalItem {
                label: "Submit answers".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        for _ in 0..4 {
            backend.render(|ctx| {
                draw(
                    ctx,
                    &view,
                    &mut editor,
                    &mut modal_editor,
                    Some(&modal),
                    &mut state,
                );
            });
        }
        let mut actions = Vec::new();
        backend.run_with_events(
            slt::EventBuilder::new()
                .key_code(KeyCode::PageDown)
                .key_code(KeyCode::Enter)
                .build(),
            |ctx| {
                actions = draw(
                    ctx,
                    &view,
                    &mut editor,
                    &mut modal_editor,
                    Some(&modal),
                    &mut state,
                );
            },
        );
        assert!(state.modal_scroll.offset > 0);
        backend.run_with_events(
            slt::EventBuilder::new()
                .key_code(KeyCode::End)
                .key_code(KeyCode::Enter)
                .build(),
            |ctx| {
                actions.extend(draw(
                    ctx,
                    &view,
                    &mut editor,
                    &mut modal_editor,
                    Some(&modal),
                    &mut state,
                ));
            },
        );
        assert!(
            actions
                .iter()
                .all(|a| !matches!(a, Action::ModalChoice(_) | Action::ModalSubmit))
        );
        for _ in 0..3 {
            backend.render(|ctx| {
                draw(
                    ctx,
                    &view,
                    &mut editor,
                    &mut modal_editor,
                    Some(&modal),
                    &mut state,
                );
            });
        }
        backend.assert_contains("Answer row 69");
        assert_eq!(editor, "draft");
    }

    #[test]
    fn narrow_browse_sheet_can_close_with_f3() {
        let mut backend = slt::TestBackend::new(54, 23);
        let mut state = SurfaceState::new();
        state.active_key = "env/thread".into();
        let mut editor = String::new();
        let mut modal_editor = String::new();
        let view = ui::View::default();
        for expected_open in [true, false] {
            for _ in 0..3 {
                backend.render(|ctx| {
                    draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
                });
            }
            backend.run_with_events(
                slt::EventBuilder::new().key_code(KeyCode::F(3)).build(),
                |ctx| {
                    let actions =
                        draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
                    assert!(
                        matches!(actions.as_slice(), [Action::Command(name)] if name == "browse")
                    );
                    state.browse_open = !state.browse_open;
                },
            );
            assert_eq!(state.browse_open, expected_open);
            assert!(!state.navigator_shown);
        }
    }

    #[test]
    fn question_modal_masks_the_transcript_and_highlights_the_prompt() {
        let mut backend = slt::TestBackend::new(54, 23);
        let mut state = SurfaceState::new();
        let mut modal_editor = String::new();
        let modal = ui::Modal {
            title: "Question 1 / 1 · Checks".into(),
            description: "Run the checks?".into(),
            question: true,
            items: vec![
                ui::ModalItem {
                    label: "1.  Approve".into(),
                    ..Default::default()
                },
                ui::ModalItem {
                    label: "2.  Decline".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let theme = slt::Theme::nord();
        for _ in 0..3 {
            backend.render(|ctx| {
                ctx.set_theme(theme);
                for _ in 0..ctx.height() {
                    ctx.text("X".repeat(ctx.width() as usize));
                }
                overlays::draw_modal(ctx, &modal, &mut modal_editor, &mut state, &mut Vec::new());
            });
        }
        let (x, y) = backend
            .find_text("Run the checks?")
            .expect("question prompt");
        let prompt = backend.buffer().get(x, y);
        assert!(prompt.style.modifiers.contains(slt::Modifiers::BOLD));
        let blank = backend.buffer().get(x, y + 1);
        assert_eq!(blank.symbol.as_str(), " ");
        assert_eq!(blank.style.bg, Some(theme.surface));
        backend.assert_contains("1.  Approve");
        backend.assert_contains("2.  Decline");
    }

    #[test]
    fn toggling_browse_reflows_real_transcript_and_composer_width() {
        let mut backend = slt::TestBackend::new(86, 31);
        let mut state = SurfaceState::new();
        state.active_key = "env/thread".into();
        let view = ui::View {
            messages: vec![ui::MessageView {
                key: "message".into(),
                text: "word ".repeat(60).into(),
                ..Default::default()
            }]
            .into(),
            ..Default::default()
        };
        let mut editor = "some wrapped draft ".repeat(8);
        let mut modal_editor = String::new();
        for _ in 0..4 {
            backend.render(|ctx| {
                draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            });
        }
        let before = state.transcript_layout.as_ref().unwrap().width;
        let draft = editor.clone();
        state.browse_open = true;
        for _ in 0..4 {
            backend.render(|ctx| {
                draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            });
        }
        assert_eq!(
            state.transcript_layout.as_ref().unwrap().width,
            before - sidebar_width(86) as u16
        );
        assert_eq!(
            state.composer.wrap_width,
            Some(86 - sidebar_width(86) - 3 - COMPOSER_GUTTER)
        );
        state.active_key = "env/restored-thread".into();
        for _ in 0..4 {
            backend.render(|ctx| {
                draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            });
        }
        assert!(!state.browse_open);
        assert_eq!(state.transcript_layout.as_ref().unwrap().width, before);
        assert_eq!(editor, draft);
    }
}
