use super::{Action, SurfaceState, choice_row, control, reports, send_key, sync_editor, ui};
use nucleo_matcher::{
    Config, Matcher, Utf32Str,
    pattern::{AtomKind, CaseMatching, Normalization, Pattern},
};
use slt::{Context, KeyCode, KeyModifiers, ScrollState};
use std::cmp::Reverse;
use unicode_width::UnicodeWidthStr;

#[derive(Debug, Default)]
pub(super) struct Help {
    open: bool,
    resume_modal: bool,
    scroll: ScrollState,
}

impl Help {
    pub(super) fn open(&mut self) {
        self.open = true;
        self.resume_modal = true;
        self.scroll = ScrollState::new();
    }

    pub(super) fn close(&mut self) {
        self.open = false;
    }

    pub(super) fn take_resume(&mut self) -> bool {
        std::mem::take(&mut self.resume_modal)
    }

    pub(super) fn is_open(&self) -> bool {
        self.open
    }
}

pub(super) fn help_key(ctx: &mut Context, help: &mut Help) {
    if help.is_open() {
        return;
    }
    let indices: Vec<_> = ctx
        .key_presses_when(true)
        .filter(|(_, key)| key.code == KeyCode::F(8) && key.modifiers == KeyModifiers::NONE)
        .map(|(index, _)| index)
        .collect();
    if !indices.is_empty() {
        for index in indices {
            ctx.consume_event(index);
        }
        help.open();
        ctx.request_frame();
    }
}

pub(super) fn draw_help(ctx: &mut Context, help: &mut Help, composer: bool) {
    let width = ctx.width().saturating_sub(4).clamp(1, 48);
    let height = ctx.height().saturating_sub(2).clamp(1, 15);
    ctx.modal(|ctx| {
        super::floating_panel(ctx, "t3oxide.help", width)
            .max_h(height)
            .px(1)
            .col(|ctx| {
                ctx.row(|ctx| {
                    let accent = ctx.theme().primary;
                    ctx.text("Keyboard shortcuts")
                        .fg(accent)
                        .bold()
                        .truncate()
                        .grow(1);
                    if control(ctx, "×") {
                        help.close();
                    }
                });
                ctx.register_focusable_named("shortcut-help");
                scroll_keys(ctx, &mut help.scroll, true);
                let close = ctx
                    .key_presses_when(true)
                    .find(|(_, key)| {
                        key.code == KeyCode::F(8) && key.modifiers == KeyModifiers::NONE
                    })
                    .map(|(index, _)| index);
                if let Some(index) = close {
                    ctx.consume_event(index);
                    help.close();
                }
                ctx.scrollable(&mut help.scroll)
                    .max_h(height.saturating_sub(4).max(1))
                    .col(|ctx| {
                        for (keys, action) in [
                            ("? / F8", "Help (F8 while typing)"),
                            ("F1 / Ctrl+P", "Actions"),
                            ("Ctrl+F", "Switch conversations"),
                            ("F2 / F3", "Needs you / Threads"),
                            ("F4 / F5", "Details / Activity"),
                            ("Ctrl+R", "Refresh"),
                            ("Ctrl+S", "Stop"),
                            ("Tab / Shift+Tab", "Move focus"),
                            ("F6", "Toggle context on wide threads"),
                            ("↑↓ / Enter", "Move / select"),
                            ("Ctrl+Q", "Exit"),
                        ] {
                            shortcut(ctx, keys, action);
                        }
                        if composer {
                            ctx.text("Composer").bold();
                            for (keys, action) in [
                                ("Enter", "New line"),
                                ("Ctrl+Enter / Ctrl+]", "Send"),
                                ("Ctrl+A / Ctrl+C", "Select all / Copy"),
                                ("Ctrl+Alt+C", "Copy whole draft"),
                                ("Ctrl+G", "Attach image file"),
                                ("Ctrl+Alt+V", "Paste image on local macOS"),
                            ] {
                                shortcut(ctx, keys, action);
                            }
                            ctx.text("Transcript cards").bold();
                            for (keys, action) in [
                                ("← → / [ ]", "Select card"),
                                ("e", "Expand / fold tool"),
                                ("Enter", "Review request / toggle tool"),
                                ("r", "Review request"),
                            ] {
                                shortcut(ctx, keys, action);
                            }
                        }
                    });
                let footer = if help.scroll.max_offset() > 0 {
                    "↑↓ scroll · Esc or F8 close"
                } else {
                    "Esc or F8 close"
                };
                if ctx.measured_layout_rect("t3oxide.help").is_none() {
                    ctx.request_frame();
                }
                ctx.text(footer).dim().truncate();
            });
    });
}

fn scroll_keys(ctx: &mut Context, scroll: &mut ScrollState, active: bool) {
    let keys: Vec<_> = ctx
        .key_presses_when(active)
        .filter(|(_, key)| key.modifiers == KeyModifiers::NONE)
        .map(|(index, key)| (index, key.code.clone()))
        .collect();
    for (index, key) in keys {
        match key {
            KeyCode::Up => scroll.scroll_up(1),
            KeyCode::Down => scroll.scroll_down(1),
            KeyCode::PageUp => scroll.scroll_up(5),
            KeyCode::PageDown => scroll.scroll_down(5),
            KeyCode::Home => scroll.set_offset(0),
            KeyCode::End => scroll.set_offset(scroll.max_offset()),
            _ => continue,
        }
        ctx.consume_event(index);
        ctx.request_frame();
    }
}

fn shortcut(ctx: &mut Context, keys: &str, action: &str) {
    ctx.container().gap(1).row(|ctx| {
        let color = ctx.theme().secondary;
        ctx.text(keys).fg(color).w(19).truncate().bold();
        ctx.text(action).truncate().grow(1);
    });
}

#[derive(Debug, Default)]
pub(super) struct MenuFilter {
    title: String,
    query: String,
    indices: Vec<usize>,
}

fn has_local_filter(modal: &ui::Modal) -> bool {
    !modal.editor && modal.items.len() > 6 && modal.detail.is_empty()
}

fn visible_choices(modal: &ui::Modal, query: &str) -> Vec<usize> {
    if query.trim().is_empty() {
        return (0..modal.items.len()).collect();
    }
    let pattern = Pattern::new(
        query,
        CaseMatching::Ignore,
        Normalization::Smart,
        AtomKind::Fuzzy,
    );
    let mut matcher = Matcher::new(Config::DEFAULT);
    let mut scratch = Vec::new();
    let mut scores: Vec<_> = modal
        .items
        .iter()
        .enumerate()
        .filter_map(|(index, item)| {
            let haystack = format!("{} {}", item.label, item.description);
            pattern
                .score(Utf32Str::new(&haystack, &mut scratch), &mut matcher)
                .map(|score| (Reverse(score), index))
        })
        .collect();
    scores.sort_unstable();
    scores.into_iter().map(|(_, index)| index).collect()
}

pub(super) fn draw_modal(
    ctx: &mut Context,
    modal: &ui::Modal,
    text: &mut String,
    state: &mut SurfaceState,
    actions: &mut Vec<Action>,
) {
    let local_picker = has_local_filter(modal);
    let mut filter = state
        .menu_filter
        .take()
        .filter(|filter| local_picker && filter.title == modal.title)
        .unwrap_or_default();
    let layout_changed = state.modal_stamp != Some(modal.action_stamp);
    let mut indices = if local_picker && !layout_changed {
        std::mem::take(&mut filter.indices)
    } else {
        visible_choices(modal, &filter.query)
    };
    let text = if local_picker {
        &mut filter.query
    } else {
        text
    };
    sync_editor(&mut state.modal_editor, text);
    let resuming = state.help.take_resume();
    let dismissing = ctx
        .key_presses_when(true)
        .any(|(_, key)| key.code == KeyCode::Esc);
    let query_refresh = state.picker_query_refresh.take().as_deref() == Some(&modal.title);
    let ready = !layout_changed && !resuming && !dismissing;
    // A queued Enter following a query edit needs the freshly ranked results.
    // A replacement from any other source must paint before it can activate.
    let picker_key_ready = (!layout_changed || query_refresh) && !resuming && !dismissing;
    if layout_changed {
        state.modal_selected = indices
            .iter()
            .position(|&index| index == modal.selected)
            .unwrap_or(0);
        state.modal_guidance_scroll = ScrollState::new();
        state.modal_scroll = ScrollState::new();
        state.modal_scroll.offset = modal.scroll;
        ctx.request_frame();
    }
    let searchable = local_picker
        || (modal.editor
            && matches!(
                modal.title.as_str(),
                "Actions" | "Switch" | "Commands" | "Conversations"
            ));
    let has_editor = modal.editor || local_picker;
    let single_line = !modal.multiline;
    let (max_width, max_height) = if searchable {
        (54, 12)
    } else if !modal.detail.is_empty() {
        (68, 20)
    } else {
        (58, 15)
    };
    let preferred_width = if searchable || modal.editor {
        max_width
    } else {
        let widest_label = modal
            .items
            .iter()
            .map(|item| item.label.width())
            .max()
            .unwrap_or(0);
        let widest_line = modal
            .description
            .lines()
            .map(UnicodeWidthStr::width)
            .max()
            .unwrap_or(0);
        let content = (modal.title.width() + 8)
            .max(
                modal
                    .detail
                    .lines()
                    .map(UnicodeWidthStr::width)
                    .max()
                    .unwrap_or(0)
                    + 4,
            )
            .max(widest_label + 8)
            .max(widest_line.min(44) + 4)
            .max(modal.footer.width() + 4);
        (content as u32).clamp(24, max_width)
    };
    let width = ctx.width().saturating_sub(4).clamp(1, preferred_width);
    let height = ctx.height().saturating_sub(2).clamp(1, max_height);
    let editor_rows = if single_line {
        1
    } else {
        3.min(height.saturating_sub(6).max(1))
    };
    let reserved = 4 + if has_editor {
        editor_rows + u32::from(!searchable)
    } else {
        0
    };
    let guide_overflows = modal.description.contains('\n')
        || modal.description.width() > width.saturating_sub(4) as usize;
    let guide_rows = if local_picker && !modal.description.is_empty() && height >= 8 {
        if guide_overflows && height >= 10 {
            2
        } else {
            1
        }
    } else {
        0
    };
    // A long detail title must stay readable after the launcher shortens it.
    let title_in_body = !has_editor
        && !modal.detail.is_empty()
        && modal.title.width() > width.saturating_sub(7) as usize;
    let body_height = height.saturating_sub(reserved + guide_rows).max(1);
    let mut activation = None;
    ctx.modal(|ctx| {
        let theme = crate::theme::floating_card_theme(*ctx.theme());
        super::floating_panel(ctx, "t3oxide.modal", width)
            .max_h(height)
            .px(1)
            .col(|ctx| {
                ctx.row(|ctx| {
                    let title = if title_in_body {
                        "Details"
                    } else {
                        &modal.title
                    };
                    ctx.text(title).fg(theme.primary).bold().truncate().grow(1);
                    if control(ctx, "×") && ready {
                        actions.push(Action::CloseModal);
                    }
                });
                if guide_rows > 0 {
                    if guide_overflows {
                        let focused = ctx.register_focusable_named("modal-guidance");
                        scroll_keys(ctx, &mut state.modal_guidance_scroll, focused && ready);
                    }
                    ctx.scrollable(&mut state.modal_guidance_scroll)
                        .max_h(guide_rows)
                        .col(|ctx| {
                            ctx.text(&modal.description).dim().wrap();
                        });
                }
                let mut query_changed = false;
                if has_editor {
                    let focused = ctx.register_focusable_named("modal-editor");
                    if ready || searchable {
                        let mut selected = state.modal_selected;
                        let choice = modal_editor_keys(
                            ctx,
                            focused,
                            searchable,
                            indices.len(),
                            &mut selected,
                        );
                        if ready || (searchable && picker_key_ready) {
                            activation = choice;
                            state.modal_selected = selected;
                        }
                    }
                    if single_line && !searchable && ready {
                        let submits: Vec<_> = ctx
                            .key_presses_when(focused)
                            .filter(|(_, key)| {
                                key.code == KeyCode::Enter && key.modifiers == KeyModifiers::NONE
                            })
                            .map(|(i, _)| i)
                            .collect();
                        for i in submits {
                            ctx.consume_event(i);
                            activation.get_or_insert(Action::ModalSubmit);
                        }
                    }
                    let changed = if searchable {
                        let mut changed = false;
                        ctx.container().gap(1).row(|ctx| {
                            ctx.text("Search ›").dim();
                            ctx.container().grow(1).col(|ctx| {
                                changed = edit(ctx, state, text, !resuming, editor_rows, actions);
                            });
                        });
                        changed
                    } else {
                        edit(ctx, state, text, ready, editor_rows, actions)
                    };
                    if changed && !local_picker {
                        actions.push(Action::ModalEditChanged);
                        if searchable && activation.is_none() {
                            state.picker_query_refresh = Some(modal.title.clone());
                        }
                    }
                    if changed && searchable {
                        query_changed = true;
                        state.modal_selected = 0;
                        if let Some(Action::ModalChoice(index)) = &mut activation {
                            *index = 0;
                        }
                        if local_picker {
                            indices = visible_choices(modal, text);
                            ctx.request_frame();
                        }
                    }
                    if local_picker && let Some(Action::ModalChoice(index)) = activation {
                        // Only the original controller index can dispatch a choice.
                        activation = indices.get(index).copied().map(Action::ModalChoice);
                    }
                }
                let body_focused = ctx.register_focusable_named("modal-body");
                ctx.register_focusable();
                state.modal_scroll.follow_focus = !body_focused;
                let selection_before = state.modal_selected;
                let activate = (!has_editor && ready)
                    .then(|| modal_menu_keys(ctx, modal, state))
                    .flatten();
                let selection_moved = selection_before != state.modal_selected;
                ctx.scrollable(&mut state.modal_scroll)
                    .max_h(body_height)
                    .col(|ctx| {
                        if title_in_body {
                            ctx.text(&modal.title).bold().wrap();
                        }
                        if !searchable && !modal.description.is_empty() {
                            let prompt = ctx.text(&modal.description).wrap();
                            if modal.question {
                                prompt.fg(theme.surface_text).bold();
                                ctx.container().h(1).col(|_| {});
                            } else {
                                prompt.dim();
                            }
                        }
                        if !modal.detail.is_empty() {
                            reports::draw_markdown(ctx, &modal.detail, width.saturating_sub(4));
                        }
                        let limit = if searchable {
                            body_height.saturating_sub(1).clamp(1, 6) as usize
                        } else {
                            modal.items.len()
                        };
                        let start = if searchable {
                            state
                                .modal_selected
                                .saturating_sub(limit / 2)
                                .min(indices.len().saturating_sub(limit))
                        } else {
                            0
                        };
                        for (rank, &index) in indices.iter().enumerate().skip(start).take(limit) {
                            let item = &modal.items[index];
                            let name = format!("modal-choice:{}:{index}", modal.action_stamp);
                            if !searchable {
                                let focused = ctx.register_focusable_named(&name);
                                ctx.register_focusable();
                                if focused && !selection_moved {
                                    state.modal_selected = index;
                                }
                            }
                            let selected = rank == state.modal_selected;
                            let label = if item.checked {
                                format!("✓ {}", item.label)
                            } else {
                                item.label.clone()
                            };
                            if choice_row(ctx, &name, &label, width.saturating_sub(4), selected)
                                && ready
                                && !query_changed
                            {
                                activation.get_or_insert(Action::ModalChoice(index));
                            }
                            if modal.question
                                && selected
                                && item.label.width() > width.saturating_sub(6) as usize
                            {
                                ctx.container().pl(2).col(|ctx| {
                                    ctx.text(&item.label).wrap();
                                });
                            }
                            if !searchable && selected && !item.description.is_empty() {
                                if modal.question {
                                    ctx.container().pl(2).col(|ctx| {
                                        ctx.text(&item.description).dim().wrap();
                                    });
                                } else {
                                    ctx.text(&item.description).dim().truncate();
                                }
                            }
                        }
                        if searchable && indices.is_empty() {
                            ctx.text("No matches").dim();
                        }
                        if searchable
                            && let Some(&index) = indices.get(state.modal_selected)
                            && let Some(item) = modal.items.get(index)
                            && !item.description.is_empty()
                        {
                            ctx.text(&item.description).dim().truncate();
                        }
                    });
                if let Some(index) = activate {
                    activation.get_or_insert(Action::ModalChoice(index));
                }
                if modal.editor && !searchable && control(ctx, "Continue") && ready {
                    activation.get_or_insert(Action::ModalSubmit);
                }
                if let Some(close_hint) = modal.footer.strip_prefix("↑↓ scroll · ") {
                    let measured = !layout_changed
                        && !resuming
                        && ctx.measured_layout_rect("t3oxide.modal").is_some();
                    if !measured {
                        ctx.request_frame();
                    }
                    let footer = if measured && state.modal_scroll.max_offset() > 0 {
                        &modal.footer
                    } else {
                        close_hint
                    };
                    ctx.text(footer).dim().truncate();
                } else if !modal.footer.is_empty() {
                    ctx.text(&modal.footer).dim().truncate();
                }
            });
    });
    if local_picker {
        filter.title.clone_from(&modal.title);
        filter.indices = indices;
        state.menu_filter = Some(filter);
    }
    if !actions.iter().any(|a| matches!(a, Action::CloseModal)) {
        actions.extend(activation);
    }
    if layout_changed || resuming {
        let target = if resuming && !layout_changed {
            state.modal_focus.clone()
        } else {
            None
        };
        let target = target.unwrap_or_else(|| {
            if has_editor {
                "modal-editor".into()
            } else if modal.items.is_empty() {
                "modal-body".into()
            } else {
                format!(
                    "modal-choice:{}:{}",
                    modal.action_stamp, state.modal_selected
                )
            }
        });
        ctx.focus_by_name(&target);
        state.modal_stamp = Some(modal.action_stamp);
        state.modal_focus = Some(target);
        ctx.request_frame();
    } else {
        state.modal_focus = ctx.focused_name().map(str::to_owned);
    }
}

fn edit(
    ctx: &mut Context,
    state: &mut SurfaceState,
    text: &mut String,
    ready: bool,
    rows: u32,
    actions: &mut Vec<Action>,
) -> bool {
    let changed = ctx
        .disabled(!ready, |ctx| ctx.textarea(&mut state.modal_editor, rows))
        .changed;
    if changed {
        *text = state.modal_editor.value();
    }
    if state.modal_editor.take_limit_rejection() {
        actions.push(Action::EditorLimitReached);
    }
    changed
}

fn modal_menu_keys(
    ctx: &mut Context,
    modal: &ui::Modal,
    state: &mut SurfaceState,
) -> Option<usize> {
    let mut activate = None;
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
            KeyCode::Enter if !modal.items.is_empty() => {
                activate.get_or_insert(state.modal_selected);
            }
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

fn modal_editor_keys(
    ctx: &mut Context,
    focused: bool,
    searchable: bool,
    result_count: usize,
    selected: &mut usize,
) -> Option<Action> {
    let mut activate = None;
    let mut consumed = Vec::new();
    for (index, key) in ctx.key_presses_when(focused) {
        if searchable && key.modifiers == KeyModifiers::NONE {
            match key.code {
                KeyCode::Enter => {
                    activate.get_or_insert(Action::ModalChoice(*selected));
                }
                KeyCode::Up => *selected = selected.saturating_sub(1),
                KeyCode::Down => {
                    *selected = (*selected + 1).min(result_count.saturating_sub(1));
                }
                _ => continue,
            }
        } else if !searchable && send_key(&key.code, key.modifiers) {
            activate.get_or_insert(Action::ModalSubmit);
        } else {
            continue;
        }
        consumed.push(index);
    }
    for index in consumed {
        ctx.consume_event(index);
    }
    activate
}

#[cfg(test)]
mod tests {
    use super::{Help, SurfaceState, draw_help, draw_modal, ui};
    use slt::{EventBuilder, KeyCode, TestBackend};

    #[test]
    fn detail_scroll_hint_tracks_wrapped_content_in_wide_and_compact_terminals() {
        let mut wide = TestBackend::new(80, 24);
        let mut compact = TestBackend::new(40, 12);
        let mut state = SurfaceState::new();
        let modal = ui::Modal {
            title: "Pull request with a title that wraps here".into(),
            detail: "Read the migration guide before applying these changes. ".repeat(9)
                + "\n\nEnd of detail",
            footer: "↑↓ scroll · Esc close".into(),
            ..Default::default()
        };
        let mut draw = |ctx: &mut slt::Context| {
            draw_modal(ctx, &modal, &mut String::new(), &mut state, &mut Vec::new());
        };

        wide.render(&mut draw);
        wide.render(&mut draw);
        wide.assert_contains("Esc close");
        wide.assert_not_contains("↑↓ scroll");
        wide.assert_contains("End of detail");

        compact.render(&mut draw);
        compact.render(&mut draw);
        compact.assert_contains("wraps here");
        compact.assert_contains("↑↓ scroll · Esc close");
        compact.assert_not_contains("End of detail");

        compact.run_with_events(
            EventBuilder::new().key_code(KeyCode::End).build(),
            &mut draw,
        );
        compact.assert_contains("End of detail");
    }

    #[test]
    fn help_scroll_hint_only_appears_when_shortcuts_overflow() {
        let mut backend = TestBackend::new(60, 18);
        let mut help = Help::default();
        help.open();

        for _ in 0..2 {
            backend.render(|ctx| draw_help(ctx, &mut help, false));
        }
        backend.assert_contains("Esc or F8 close");
        backend.assert_not_contains("↑↓ scroll");

        let mut compact = TestBackend::new(60, 10);
        help.open();
        for _ in 0..2 {
            compact.render(|ctx| draw_help(ctx, &mut help, false));
        }
        compact.assert_contains("↑↓ scroll · Esc or F8 close");
    }
}
