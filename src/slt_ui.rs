//! SLT owns active terminal rendering, widget focus and editor input (A1–A5, B1–B3).
//! Controller actions retain native source identities; a widget never acknowledges a write.

mod navigation;

use crate::state::{MAX_DRAFT_BYTES, MAX_EDITOR_LINES};
use crate::{
    domain, reports,
    theme::surface_button,
    ui::{self, Source},
};
use serde_json::Value;
use slt::{
    Border, BorderSides, Context, KeyCode, KeyModifiers, ListState, ScrollState, SpinnerState,
    TextareaState,
};
use std::collections::HashMap;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

const QUILL: &str = "✒";
const COMPOSER_GUTTER: u32 = 2;
const TRANSCRIPT_INSET: u32 = 4;
const MESSAGE_INSET: u32 = 2;
const CARD_RIGHT_PADDING: u32 = 1;
const MESSAGE_WIDTH: u32 = 86;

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
    pub supporting_truncated: bool,
    pub request: Value,
}

/// UI intent. Only the controller may dispatch or acknowledge native operations.
#[derive(Clone, Debug)]
pub enum Action {
    Highlight(Source),
    OpenSource(Source),
    OpenThreadLink(String),
    Command(String),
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
}

/// Presentation state survives mode switches; native and durable state stays elsewhere.
#[derive(Debug, Default)]
pub struct SurfaceState {
    pub active_key: String,
    pub source: Option<Source>,
    pub projects: Vec<Source>,
    pub questions: Vec<AttentionItem>,
    pub attention_mode: bool,
    pub composer_model: String,
    pub composer_effort: String,
    pub composer_override: bool,
    pub(crate) delivery: String,
    pub program_status: Option<::slt::ProgramStatus>,
    navigation: navigation::State,
    pub browse_open: bool,
    pub details_open: bool,
    pub pane: crate::rex::PaneView,
    pub writable: bool,
    pub action_context: domain::ActionContext,
    pub navigator_visible: Option<bool>,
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
    transcript: ScrollState,
    pub(crate) transcript_layout: Option<ui::TranscriptLayout>,
    pub(crate) transcript_jump: Option<(String, String, usize)>,
    controller_scroll: Option<(usize, bool)>,
    viewport: Option<(u32, u32, u32, u32, bool)>,
    focused_control: Option<String>,
    restore_modal_focus: bool,
    overlay_open: bool,
    pending_transcript_down: Option<usize>,
    modal_scroll: ScrollState,
    context_scroll: ScrollState,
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
    ctx.capture_link_scheme("t3-thread");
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
        ctx.focus_by_name("composer");
        ctx.request_frame();
    }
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
    state.navigator_shown = width >= 65 && state.navigator_visible.unwrap_or(true);
    state.composer.wrap_width = Some(
        pane_width(width, state)
            .saturating_sub(3 + COMPOSER_GUTTER)
            .max(1),
    );
    let conversation_height =
        height.saturating_sub(3 + u32::from(height >= 12) + u32::from(!view.notice.is_empty()));
    let rows = editor_rows(&mut state.composer, conversation_height);
    let completion_rows = if state.command_open {
        completion_indices(
            &state.composer.value(),
            state.command_escape.as_deref(),
            state.action_context,
        )
        .len()
        .min(4) as u32
    } else {
        0
    };
    let geometry = (width, height, rows, completion_rows, state.navigator_shown);
    let resized = state
        .viewport
        .replace(geometry)
        .is_some_and(|old| old != geometry);
    let overlay =
        modal.is_some() || state.browse_open || state.details_open || state.attention_mode;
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
                                    ctx.text(&view.title).bold().truncate().grow(1);
                                    if !state.navigator_shown && control(ctx, "Browse") {
                                        actions.push(Action::Command("browse".into()));
                                    }
                                    if control(ctx, "Actions") {
                                        actions.push(Action::Command("palette".into()));
                                    }
                                });
                                draw_transcript(ctx, view, state);
                                if state.writable {
                                    if height >= 12 {
                                        ctx.container().h(1).col(|_| {});
                                    }
                                    draw_composer(ctx, composer, state, rows, &mut actions);
                                }
                            });
                    });
                    if !view.notice.is_empty() {
                        ctx.text(&view.notice).dim().truncate();
                    }
                    if state.writable {
                        // Keep the footer fixed while a full-width notice appears or clears.
                        ctx.row(|ctx| {
                            if state.navigator_shown {
                                ctx.container().w(sidebar_width(width)).h(1).col(|_| {});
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
    if let Some(modal) = modal {
        draw_modal(ctx, modal, modal_editor, state, &mut actions);
    } else {
        state.modal_stamp = None;
        if state.browse_open {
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
    }
    global_actions(ctx, overlay, state, &mut actions);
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
    actions.extend(
        ctx.take_activated_links()
            .into_iter()
            .map(Action::OpenThreadLink),
    );
    actions
}

fn sheet(ctx: &mut Context, width: u32, height: u32, draw: impl FnOnce(&mut Context)) {
    let background = ctx.theme().bg;
    ctx.container()
        .w(width.max(1))
        .h(height.max(1))
        .bg(background)
        .border(Border::Rounded)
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
        ctx.text(label).truncate().grow(1).fg(if selected {
            theme.selected_fg
        } else {
            theme.text
        });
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
        .hover_bg(theme.surface_hover)
        .hover_fg(theme.primary);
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

fn draw_transcript(ctx: &mut Context, view: &ui::View, state: &mut SurfaceState) {
    let pane_inner_width = pane_width(ctx.width(), state).saturating_sub(TRANSCRIPT_INSET);
    let geometry = reports::Geometry {
        width: pane_inner_width
            .saturating_sub(MESSAGE_INSET)
            .clamp(1, MESSAGE_WIDTH),
        height: ctx.height().saturating_sub(14).max(3),
    };
    if view.messages.is_empty() {
        ctx.container().grow(1).px(1).col(|ctx| {
            ctx.register_focusable_named("transcript");
            ctx.register_focusable();
            if state.active_key.is_empty() {
                ctx.text("Open a conversation to start.").dim();
            } else if view.status.is_empty() {
                ctx.text("No messages yet").dim();
            } else {
                ctx.text(&view.status).dim().truncate();
            }
        });
        return;
    }
    if state.controller_scroll != Some((view.transcript_scroll, view.follow)) {
        state.transcript.offset = if view.follow {
            usize::MAX
        } else {
            view.transcript_scroll
        };
    }
    let group = format!("t3oxide.transcript:{}", state.active_key);
    let measured = ctx.measured_layout_rect(&group);
    let same_width = measured.is_some_and(|rect| rect.width == pane_width(ctx.width(), state));
    let items: Option<Vec<_>> = measured.and_then(|viewport| {
        view.messages
            .iter()
            .map(|message| {
                let rect = ctx.measured_layout_rect(&transcript_message_group(message))?;
                Some((
                    message.key.clone(),
                    rect.y.saturating_sub(viewport.y + 1) as usize,
                    rect.height as usize,
                ))
            })
            .collect()
    });
    let jump = state
        .transcript_jump
        .as_ref()
        .and_then(|(key, revision, inner)| {
            let message = view.messages.iter().find(|message| {
                &message.key == key && message_revision(message).as_ref() == revision
            })?;
            let (_, offset, height) = items
                .as_ref()?
                .iter()
                .find(|(id, _, _)| id == &message.key)?;
            Some(offset.saturating_add((*inner).min(height.saturating_sub(1))))
        });
    let mut jumped = false;
    let mut keyboard_scrolled = false;
    let mut keyboard_down = false;
    let before_binding = state.transcript.offset;
    let wheel_down = !ctx.is_disabled()
        && state.controller_scroll.is_some()
        && measured.is_some_and(|rect| {
            ctx.events().any(|event| {
                matches!(event,
                slt::Event::Mouse(mouse) if mouse.kind == slt::MouseKind::ScrollDown
                    && rect.contains(mouse.x, mouse.y))
            })
        });
    let down_origin = if wheel_down {
        Some(before_binding)
    } else {
        state.pending_transcript_down.take()
    };
    state.transcript.follow_focus = false;
    state.transcript.stick_to_bottom = view.follow && state.transcript_jump.is_none();
    ctx.group(&group).grow(1).col(|ctx| {
        let focused = ctx.register_focusable_named("transcript");
        // An old focus slot cannot scroll a replacement source or stale geometry.
        let keys: Vec<_> = ctx
            .key_presses_when(focused && state.controller_scroll.is_some())
            .filter(|(_, key)| {
                key.modifiers == KeyModifiers::NONE
                    && matches!(
                        key.code,
                        KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown
                    )
            })
            .map(|(index, key)| (index, key.code.clone()))
            .collect();
        for (index, code) in keys {
            state.transcript.offset = state.transcript.offset.min(state.transcript.max_offset());
            let page = (state.transcript.viewport_height() as usize).max(1);
            match code {
                KeyCode::Up => state.transcript.scroll_up(1),
                KeyCode::Down => state.transcript.scroll_down(1),
                KeyCode::PageUp => state.transcript.scroll_up(page),
                KeyCode::PageDown => state.transcript.scroll_down(page),
                _ => unreachable!("filtered transcript navigation key"),
            }
            keyboard_scrolled = true;
            keyboard_down = matches!(code, KeyCode::Down | KeyCode::PageDown);
            state.transcript.stick_to_bottom = false;
            ctx.consume_event(index);
            ctx.request_frame();
        }
        let mut viewport = ctx.scrollable(&mut state.transcript);
        // Bind first so SLT can accept deferred adjustments and fresh bounds.
        // Then the explicit, source-qualified jump overrides that accepted offset.
        if let Some(target) = jump
            && state.transcript.viewport_height() > 0
        {
            state.transcript.offset = target.min(state.transcript.max_offset());
            viewport = viewport.scroll_offset(state.transcript.offset as u32);
            jumped = true;
        }
        // Preserve measured row heights for offscreen items. Two viewports
        // of overscan cover wheel and page-key changes while SLT binds the
        // new scroll offset. Width changes and exact reading jumps reflow.
        let visible = state.transcript.viewport_height() as usize;
        let offset = state.transcript.offset.min(state.transcript.max_offset());
        let head = offset.saturating_sub(visible.saturating_mul(2));
        let tail = offset.saturating_add(visible.saturating_mul(3));
        let may_skip = same_width && visible > 0 && state.transcript_jump.is_none();
        viewport
            .grow(1)
            .border(Border::Single)
            .border_sides(BorderSides {
                top: true,
                ..BorderSides::none()
            })
            .px(TRANSCRIPT_INSET / 2)
            .col(|ctx| {
                let mut last_role = None;
                for message in view.messages.iter() {
                    let group = transcript_message_group(message);
                    let starts_turn = last_role != Some(message.role.as_str());
                    let turn_gap = starts_turn && last_role.is_some();
                    last_role = Some(&message.role);
                    if may_skip
                        && let Some(viewport) = measured
                        && let Some(rect) = ctx.measured_layout_rect(&group)
                    {
                        let top = rect.y.saturating_sub(viewport.y + 1) as usize;
                        if top.saturating_add(rect.height as usize) <= head || top >= tail {
                            ctx.group(&group).h(rect.height).col(|_| {});
                            continue;
                        }
                    }
                    ctx.group(&group).col(|ctx| {
                        if turn_gap {
                            ctx.text(" ");
                        }
                        draw_message(ctx, message, starts_turn, state, geometry, pane_inner_width);
                    });
                }
            });
    });
    if let (Some(items), Some(rect)) = (items, measured)
        && state.transcript.viewport_height() > 0
    {
        let top = state.transcript.offset;
        let max = state.transcript.max_offset();
        let followed_down =
            keyboard_down && top > before_binding || down_origin.is_some_and(|origin| top > origin);
        let follow = !jumped
            && state.transcript_jump.is_none()
            && top == max
            && (view.follow && !keyboard_scrolled || followed_down);
        state.pending_transcript_down = if wheel_down && top == before_binding {
            Some(before_binding)
        } else {
            None
        };
        // Feedback describes accepted state, so the next controller frame does
        // not rewrite SLT's pending adjustment with its previous input tuple.
        state.controller_scroll = Some((top, follow));
        state.transcript_layout = Some(ui::TranscriptLayout {
            items,
            top,
            follow,
            #[cfg(test)]
            visible: state.transcript.viewport_height() as usize,
            max,
            width: u16::try_from(rect.width.saturating_sub(TRANSCRIPT_INSET)).unwrap_or(u16::MAX),
        });
        if jumped {
            state.transcript_jump = None;
            ctx.request_frame();
        }
    } else {
        ctx.request_frame();
    }
}

fn draw_message(
    ctx: &mut Context,
    message: &ui::MessageView,
    starts_turn: bool,
    state: &mut SurfaceState,
    mut geometry: reports::Geometry,
    pane_inner_width: u32,
) {
    let mut theme = *ctx.theme();
    let you = message.role == "You";
    let role_color = match message.role.as_str() {
        "You" => theme.primary,
        "Agent" | "Agent · fork" | "Subagent" => theme.accent,
        _ => theme.text_dim,
    };
    let mut frame = ctx
        .container()
        .w(geometry.width + MESSAGE_INSET)
        .border(if you { Border::Inset } else { Border::Thick })
        .border_sides(BorderSides {
            left: true,
            ..BorderSides::none()
        })
        .border_fg(role_color)
        .pl(1);
    if you {
        let card_width =
            (geometry.width + MESSAGE_INSET + CARD_RIGHT_PADDING).min(pane_inner_width);
        geometry.width = card_width
            .saturating_sub(MESSAGE_INSET + CARD_RIGHT_PADDING)
            .max(1);
        theme.text = theme.surface_text;
        frame = frame
            .w(card_width)
            .pr(CARD_RIGHT_PADDING)
            .content_bg(theme.surface)
            .theme(theme);
    }
    frame.col(|ctx| {
        if starts_turn || message.time.is_some() {
            ctx.row(|ctx| {
                if starts_turn {
                    ctx.text(&message.role).fg(role_color).bold();
                }
                if let Some(time) = &message.time {
                    ctx.text(format!(" {time}")).fg(theme.text_dim).dim();
                }
            });
        }
        let revision = message_revision(message);
        state
            .reports
            .draw(ctx, &message.key, &revision, &message.text, geometry);
        if message.truncated {
            ctx.text("Excerpt").dim();
        }
        if message.streaming {
            ctx.spinner(&state.spinner);
        }
    });
}

fn message_revision(message: &ui::MessageView) -> std::borrow::Cow<'_, str> {
    if message.revision.is_empty() {
        // Small standalone render fixtures can omit the controller's cached revision.
        std::borrow::Cow::Owned(reports::content_revision(&message.text))
    } else {
        std::borrow::Cow::Borrowed(&message.revision)
    }
}

fn transcript_message_group(message: &ui::MessageView) -> String {
    format!(
        "t3oxide.message:{}:{}",
        message.key,
        message_revision(message)
    )
}

// Adapted from t1code responsiveLayout.ts (MIT). Preserve conversation space first.
fn sidebar_width(width: u32) -> u32 {
    match width {
        140.. => 34,
        110.. => 30,
        _ => 22,
    }
}

fn pane_width(width: u32, state: &SurfaceState) -> u32 {
    width.saturating_sub(if state.navigator_shown {
        sidebar_width(width)
    } else {
        0
    })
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
    actions: &mut Vec<Action>,
) {
    let indices = if state.command_open {
        completion_indices(
            &state.composer.value(),
            state.command_escape.as_deref(),
            state.action_context,
        )
    } else {
        Vec::new()
    };
    if !indices.is_empty() {
        let width = pane_width(ctx.width(), state);
        for (position, index) in indices
            .iter()
            .enumerate()
            .skip(state.command_selected.saturating_sub(3))
            .take(4)
        {
            let action = &domain::ACTIONS[*index];
            let label = format!("/{}  {}", action.name, action.label);
            if choice_row(
                ctx,
                action.name,
                &label,
                width,
                position == state.command_selected,
            ) {
                actions.push(Action::Command(action.name.into()));
                state.command_escape = Some(state.composer.value());
                state.command_open = false;
            }
        }
    }
    let focused = ctx.register_focusable_named("composer");
    let typed_slash = ctx
        .key_presses_when(focused)
        .any(|(_, key)| key.code == KeyCode::Char('/') && key.modifiers == KeyModifiers::NONE);
    composer_keys(ctx, focused, state, actions);
    let theme = *ctx.theme();
    let width = pane_width(ctx.width(), state);
    let edge = if focused { theme.primary } else { theme.border };
    ctx.container()
        .w(width)
        .border(Border::Rounded)
        .border_fg(edge)
        .row(|ctx| {
            ctx.text(QUILL).fg(edge).w(COMPOSER_GUTTER);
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
    let show_send_hint = !stop && !text.is_empty() && width >= 41 && view.requests == 0;
    let reserved = 1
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
    // SLT's filled button adds a space on each side, plus one layout gap.
    label.width() + 3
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

fn draw_modal(
    ctx: &mut Context,
    modal: &ui::Modal,
    text: &mut String,
    state: &mut SurfaceState,
    actions: &mut Vec<Action>,
) {
    sync_editor(&mut state.modal_editor, text);
    let layout_changed = state.modal_stamp != Some(modal.action_stamp);
    if layout_changed {
        state.modal_selected = modal.selected.min(modal.items.len().saturating_sub(1));
        state.modal_scroll = ScrollState::new();
        state.modal_scroll.offset = modal.scroll;
        ctx.request_frame();
    }
    let searchable = modal.editor
        && matches!(
            modal.title.as_str(),
            "Actions" | "Switch" | "Commands" | "Conversations"
        );
    let single_line = !modal.multiline;
    // Codex OSS TUI uses a fixed result budget with a full-width selected row.
    let width = ctx
        .width()
        .saturating_sub(4)
        .clamp(1, if searchable { 88 } else { 76 });
    let height = ctx.height().saturating_sub(2).max(1);
    let editor_rows = if single_line {
        1
    } else {
        3.min(height.saturating_sub(6).max(1))
    };
    let reserved = 4 + if modal.editor {
        editor_rows + u32::from(!searchable)
    } else {
        0
    };
    let body_height = height.saturating_sub(reserved).max(1);
    ctx.modal(|ctx| {
        let background = ctx.theme().bg;
        ctx.group("t3oxide.modal")
            .bg(background)
            .w(width)
            .max_h(height)
            .border(Border::Rounded)
            .px(1)
            .col(|ctx| {
                ctx.row(|ctx| {
                    ctx.text(&modal.title).bold().grow(1);
                    if control(ctx, "×") && !layout_changed {
                        actions.push(Action::CloseModal);
                    }
                });
                if modal.editor {
                    let focused = ctx.register_focusable_named("modal-editor");
                    let mut editor_actions = Vec::new();
                    palette_keys(
                        ctx,
                        focused && (!layout_changed || searchable),
                        searchable,
                        modal,
                        state,
                        &mut editor_actions,
                    );
                    if single_line && !searchable && !layout_changed {
                        let submits: Vec<_> = ctx
                            .key_presses_when(focused)
                            .filter(|(_, key)| {
                                key.code == KeyCode::Enter && key.modifiers == KeyModifiers::NONE
                            })
                            .map(|(i, _)| i)
                            .collect();
                        for i in submits {
                            ctx.consume_event(i);
                            actions.push(Action::ModalSubmit);
                        }
                    }
                    if ctx
                        .disabled(layout_changed && !searchable, |ctx| {
                            ctx.textarea(&mut state.modal_editor, editor_rows)
                        })
                        .changed
                    {
                        *text = state.modal_editor.value();
                        actions.push(Action::ModalEditChanged);
                        if searchable {
                            state.modal_selected = 0;
                            for action in &mut editor_actions {
                                if let Action::ModalChoice(index) = action {
                                    *index = 0;
                                }
                            }
                        }
                    }
                    if state.modal_editor.take_limit_rejection() {
                        actions.push(Action::EditorLimitReached);
                    }
                    actions.extend(editor_actions);
                }
                let body_focused = ctx.register_focusable_named("modal-body");
                ctx.register_focusable();
                state.modal_scroll.follow_focus = !body_focused;
                let selection_before = state.modal_selected;
                let activate =
                    !modal.editor && !layout_changed && modal_menu_keys(ctx, modal, state);
                let selection_moved = selection_before != state.modal_selected;
                ctx.scrollable(&mut state.modal_scroll)
                    .max_h(body_height)
                    .col(|ctx| {
                        if !modal.description.is_empty() {
                            ctx.text(&modal.description).wrap().dim();
                        }
                        if !modal.detail.is_empty() {
                            reports::draw_markdown(ctx, &modal.detail, width.saturating_sub(4));
                        }
                        let limit = if searchable {
                            body_height.saturating_sub(1).clamp(1, 8) as usize
                        } else {
                            modal.items.len()
                        };
                        let start = if searchable {
                            state.modal_selected.saturating_add(1).saturating_sub(limit)
                        } else {
                            0
                        };
                        for (index, item) in modal.items.iter().enumerate().skip(start).take(limit)
                        {
                            let name = format!("modal-choice:{}:{index}", modal.action_stamp);
                            if !searchable {
                                let focused = ctx.register_focusable_named(&name);
                                ctx.register_focusable();
                                if focused && !selection_moved {
                                    state.modal_selected = index;
                                }
                            }
                            let selected = index == state.modal_selected;
                            let label = if item.checked {
                                format!("✓ {}", item.label)
                            } else {
                                item.label.clone()
                            };
                            if choice_row(ctx, &name, &label, width.saturating_sub(4), selected)
                                && !layout_changed
                            {
                                actions.push(Action::ModalChoice(index));
                            }
                            if selected && !item.description.is_empty() {
                                ctx.text(&item.description).dim().truncate();
                            }
                        }
                        if searchable && modal.items.is_empty() {
                            ctx.text("No matches").dim();
                        }
                    });
                if activate {
                    actions.push(Action::ModalChoice(state.modal_selected));
                }
                if modal.editor && !searchable && control(ctx, "Continue") && !layout_changed {
                    actions.push(Action::ModalSubmit);
                }
                if !modal.footer.is_empty() {
                    ctx.text(&modal.footer).dim().truncate();
                }
            });
    });
    if layout_changed {
        state.modal_stamp = Some(modal.action_stamp);
        if modal.editor {
            ctx.focus_by_name("modal-editor");
        } else if modal.items.is_empty() {
            ctx.focus_by_name("modal-body");
        } else {
            ctx.focus_by_name(&format!(
                "modal-choice:{}:{}",
                modal.action_stamp, state.modal_selected
            ));
        }
    }
}

fn modal_menu_keys(ctx: &mut Context, modal: &ui::Modal, state: &mut SurfaceState) -> bool {
    let mut activate = false;
    let mut consumed = Vec::new();
    let old = state.modal_selected;
    let reading = modal.items.is_empty() || ctx.focused_name() == Some("modal-body");
    let mut read = false;
    for (index, key) in ctx.key_presses_when(true) {
        if key.modifiers != KeyModifiers::NONE {
            continue;
        }
        match key.code {
            KeyCode::Up if reading => {
                state.modal_scroll.scroll_up(1);
                read = true;
            }
            KeyCode::Down if reading => {
                state.modal_scroll.scroll_down(1);
                read = true;
            }
            KeyCode::Up => state.modal_selected = state.modal_selected.saturating_sub(1),
            KeyCode::Down => {
                state.modal_selected =
                    (state.modal_selected + 1).min(modal.items.len().saturating_sub(1))
            }
            KeyCode::Home if reading => {
                state.modal_scroll.set_offset(0);
                read = true;
            }
            KeyCode::End if reading => {
                state
                    .modal_scroll
                    .set_offset(state.modal_scroll.max_offset());
                read = true;
            }
            KeyCode::Home if !modal.items.is_empty() => state.modal_selected = 0,
            KeyCode::End if !modal.items.is_empty() => state.modal_selected = modal.items.len() - 1,
            KeyCode::PageUp => {
                state.modal_scroll.scroll_up(5);
                read = true;
            }
            KeyCode::PageDown => {
                state.modal_scroll.scroll_down(5);
                read = true;
            }
            KeyCode::Enter if reading || read => {}
            KeyCode::Enter if !modal.items.is_empty() => activate = true,
            _ => continue,
        }
        consumed.push(index);
    }
    for index in consumed {
        ctx.consume_event(index);
    }
    if read {
        ctx.focus_by_name("modal-body");
        state.modal_scroll.follow_focus = false;
        ctx.request_frame();
    }
    if old != state.modal_selected {
        ctx.focus_by_name(&format!(
            "modal-choice:{}:{}",
            modal.action_stamp, state.modal_selected
        ));
        ctx.request_frame();
    }
    activate
}

// The focused widget owns this key layer before textarea's editing handler.
fn composer_keys(
    ctx: &mut Context,
    focused: bool,
    state: &mut SurfaceState,
    actions: &mut Vec<Action>,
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
        if send_key(&key.code, key.modifiers)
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
    }
}

fn palette_keys(
    ctx: &mut Context,
    focused: bool,
    palette: bool,
    modal: &ui::Modal,
    state: &mut SurfaceState,
    actions: &mut Vec<Action>,
) {
    if focused && !palette {
        let submit: Vec<_> = ctx
            .key_presses_when(true)
            .filter(|(_, key)| send_key(&key.code, key.modifiers))
            .map(|(index, _)| index)
            .collect();
        for index in submit {
            ctx.consume_event(index);
            actions.push(Action::ModalSubmit);
        }
    }
    if palette && focused {
        let mut consumed = Vec::new();
        for (index, key) in ctx.key_presses_when(focused) {
            match key.code {
                KeyCode::Enter => {
                    actions.push(Action::ModalChoice(
                        state
                            .modal_selected
                            .min(modal.items.len().saturating_sub(1)),
                    ));
                    consumed.push(index);
                }
                KeyCode::Up => {
                    state.modal_selected = state.modal_selected.saturating_sub(1);
                    consumed.push(index);
                }
                KeyCode::Down => {
                    state.modal_selected =
                        (state.modal_selected + 1).min(modal.items.len().saturating_sub(1));
                    consumed.push(index);
                }
                _ => {}
            }
        }
        for index in consumed {
            ctx.consume_event(index);
        }
    }
}

fn global_actions(
    ctx: &mut Context,
    modal: bool,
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
            KeyCode::Char('q') if command => Some(Action::Command("quit".into())),
            KeyCode::Char('p') if command => Some(Action::Command("palette".into())),
            KeyCode::Char('f') if command => Some(Action::Command("search".into())),
            KeyCode::Char('r') if control => Some(Action::Command("refresh".into())),
            KeyCode::Char('y') if control => Some(Action::Command("requests".into())),
            KeyCode::Char('i') if command => Some(Action::Command("details".into())),
            KeyCode::Char('w') if command => Some(Action::Command("quit".into())),
            KeyCode::Char('t') if control => Some(Action::Command("reviewed".into())),
            KeyCode::F(1) => Some(Action::Command("palette".into())),
            KeyCode::F(2) if !modal => Some(Action::Command("needs-you".into())),
            KeyCode::F(3) if !modal => Some(Action::Command("browse".into())),
            KeyCode::F(4) if !modal => Some(Action::Command("details".into())),
            KeyCode::F(5) if !modal => Some(Action::Command("activity".into())),
            KeyCode::PageUp if key.modifiers.contains(KeyModifiers::ALT) => {
                Some(Action::Command("earlier".into()))
            }
            KeyCode::End if key.modifiers.contains(KeyModifiers::ALT) => {
                Some(Action::Command("latest".into()))
            }
            KeyCode::Esc if modal => Some(Action::CloseModal),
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
        let quill = backend.find_text(QUILL).expect("composer visible");
        assert!(
            completion.1 < quill.1,
            "completion stays above the editable prompt"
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
                ctx.focus_by_name("navigator");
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
                draw_message(
                    ctx,
                    &message,
                    true,
                    &mut state,
                    reports::Geometry {
                        width: pane_width - MESSAGE_INSET,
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
            for label in ["Browse", "Actions", QUILL, "Model", "retained draft"] {
                backend.assert_contains(label);
            }
            backend.assert_contains(" Model ");
            backend.assert_not_contains("[ Model ]");
            backend.assert_not_contains("Stop");
            assert_eq!(state.navigator_shown, width >= 65);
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
    fn modal_clears_underlying_transcript_in_its_entire_rectangle() {
        let mut backend = slt::TestBackend::new(110, 38);
        let mut state = SurfaceState::new();
        let view = ui::View {
            messages: vec![ui::MessageView {
                key: "underlay".into(),
                text: (0..40)
                    .map(|_| "▒".repeat(90))
                    .collect::<Vec<_>>()
                    .join("\n")
                    .into(),
                ..ui::MessageView::default()
            }]
            .into(),
            ..ui::View::default()
        };
        let modal = ui::Modal {
            title: "Opaque modal".into(),
            detail: "Visible controls".into(),
            ..ui::Modal::default()
        };
        let mut editor = String::new();
        let mut modal_editor = String::new();
        let mut rect = None;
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
                rect = ctx.measured_layout_rect("t3oxide.modal");
            });
        }
        let rect = rect.expect("modal has settled geometry");
        for y in rect.y..rect.y + rect.height {
            for x in rect.x..rect.x + rect.width {
                assert_ne!(
                    backend.buffer().get(x, y).symbol.as_str(),
                    "▒",
                    "underlay at {x},{y}"
                );
            }
        }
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
        backend.assert_contains(QUILL);
        backend.assert_contains("Browse");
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
        backend.assert_contains("Excerpt");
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
    fn hiding_navigator_reflows_real_transcript_and_composer_width() {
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
        state.navigator_visible = Some(false);
        for _ in 0..4 {
            backend.render(|ctx| {
                draw(ctx, &view, &mut editor, &mut modal_editor, None, &mut state);
            });
        }
        assert_eq!(
            state.transcript_layout.as_ref().unwrap().width,
            before + sidebar_width(86) as u16
        );
        assert_eq!(state.composer.wrap_width, Some(86 - 3 - COMPOSER_GUTTER));
        assert_eq!(editor, draft);
    }
}
