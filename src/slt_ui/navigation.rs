//! Compact source-qualified conversation and native-question navigation.
use super::{
    Action, AttentionItem, Border, Context, KeyCode, ListState, ScrollState, SurfaceState,
    choice_row, control, reports, ui,
};
use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
};

#[derive(Debug, Default)]
pub(super) struct State {
    collapsed: BTreeSet<String>,
    list: ListState,
    keys: Vec<String>,
    displayed: Option<(String, String, String, String)>,
    content_geometry: Option<(u32, u32)>,
    list_scroll: ScrollState,
    content_scroll: ScrollState,
}

#[derive(Debug, PartialEq, Eq)]
enum Entry {
    Heading(&'static str),
    Project { key: String, title: String },
    Thread(usize),
}

fn entries(view: &ui::View, state: &SurfaceState) -> Vec<Entry> {
    let mut groups: Vec<(String, String, Vec<usize>)> = Vec::new();
    let mut positions = BTreeMap::new();
    let mut pinned_hubs = Vec::new();
    let mut needs_you = Vec::new();
    for (index, row) in view.rows.iter().enumerate() {
        if row.hub {
            pinned_hubs.push(Entry::Thread(index));
            continue;
        }
        if row.needs_you {
            needs_you.push(Entry::Thread(index));
            continue;
        }
        let key = row.source.project_key();
        let position = *positions.entry(key.clone()).or_insert_with(|| {
            let mut title = if row.source.project.is_empty() {
                "Conversations".to_owned()
            } else {
                row.source.project.clone()
            };
            if row.project_host_badge {
                title.push_str(" · ");
                title.push_str(&row.source.environment_label);
            }
            groups.push((key, title, Vec::new()));
            groups.len() - 1
        });
        groups[position].2.push(index);
    }
    let mut entries = Vec::new();
    if !pinned_hubs.is_empty() {
        entries.push(Entry::Heading("Pinned hubs"));
        entries.extend(pinned_hubs);
    }
    if !needs_you.is_empty() {
        entries.push(Entry::Heading("Needs you"));
        entries.extend(needs_you);
    }
    for (key, title, indices) in groups {
        let collapsed = state.navigation.collapsed.contains(&key);
        entries.push(Entry::Project { key, title });
        if !collapsed {
            entries.extend(indices.into_iter().map(Entry::Thread));
        }
    }
    entries
}

fn entry_key(entry: &Entry, view: &ui::View) -> String {
    match entry {
        Entry::Heading(title) => format!("section:{title}"),
        Entry::Project { key, .. } => format!("project:{key}"),
        Entry::Thread(index) => format!("thread:{}", view.rows[*index].key),
    }
}

fn toggle_project(state: &mut State, key: &str) {
    if !state.collapsed.remove(key) {
        state.collapsed.insert(key.to_owned());
    }
}

pub(super) fn draw_navigator(
    ctx: &mut Context,
    view: &ui::View,
    state: &mut SurfaceState,
    width: u32,
    height: u32,
    actions: &mut Vec<Action>,
) {
    ctx.container().w(width).col(|ctx| {
        ctx.row(|ctx| {
            ctx.text("Browse").bold().grow(1);
            if !view.lane.is_empty() && view.lane != "Browse" {
                ctx.text(&view.lane).dim().truncate();
            }
        });
        let entries = entries(view, state);
        let keys: Vec<_> = entries.iter().map(|entry| entry_key(entry, view)).collect();
        let layout_changed = keys != state.navigation.keys;
        if layout_changed {
            let previous = state
                .navigation
                .list
                .selected_index()
                .and_then(|index| state.navigation.keys.get(index));
            let selected = previous
                .and_then(|key| keys.iter().position(|item| item == key))
                .or_else(|| {
                    view.rows.get(view.selected).and_then(|row| {
                        keys.iter().position(|key| {
                            key == &format!("thread:{}", row.key)
                                || key == &format!("project:{}", row.source.project_key())
                        })
                    })
                });
            state.navigation.list.set_items(keys.clone());
            state.navigation.list.set_item_heights(vec![1; keys.len()]);
            state.navigation.keys = keys;
            if let Some(index) = selected {
                state.navigation.list.set_selected_index(index);
            }
        }
        let clicked = Cell::new(None);
        let selected = state.navigation.list.selected_index();
        let collapsed = &state.navigation.collapsed;
        ctx.register_focusable_named("navigator");
        let response = ctx.virtual_list_variable(
            &mut state.navigation.list,
            height.saturating_sub(5).max(1),
            |ctx, index| {
                let label = match &entries[index] {
                    Entry::Heading(title) => {
                        ctx.text(*title).dim().bold();
                        return;
                    }
                    Entry::Project { key, title } => format!(
                        "{} {title}",
                        if collapsed.contains(key) {
                            "▸"
                        } else {
                            "▾"
                        },
                    ),
                    Entry::Thread(row) => {
                        let row = &view.rows[*row];
                        let marker = match row.status.as_str() {
                            "failed" => "!",
                            "running" | "starting" | "preparing" => "·",
                            _ if row.pinned => "◆",
                            _ if row.section == "Unread" => "●",
                            _ => " ",
                        };
                        let title = if row.host_badge {
                            // Keep the disambiguating host visible when the title clips.
                            let host = &row.source.environment_label;
                            let allowed = (width as usize).saturating_sub(
                                unicode_width::UnicodeWidthStr::width(host.as_str()) + 7,
                            );
                            format!("{} · {host}", super::elide(&row.title, allowed.max(3)))
                        } else {
                            row.title.clone()
                        };
                        format!("{marker} {title}")
                    }
                };
                if choice_row(
                    ctx,
                    &state.navigation.keys[index],
                    &label,
                    width,
                    selected == Some(index),
                ) && !layout_changed
                {
                    clicked.set(Some(index));
                }
            },
        );
        if response.changed
            && let Some(index) = state.navigation.list.selected_index()
            && let Entry::Thread(source) = entries[index]
        {
            actions.push(Action::Highlight(view.rows[source].source.clone()));
            ctx.request_frame();
        }
        let activated = clicked.get().or_else(|| {
            (!layout_changed && response.focused && ctx.consume_key_code(KeyCode::Enter))
                .then(|| state.navigation.list.selected_index())
                .flatten()
        });
        if let Some(index) = activated {
            state.navigation.list.set_selected_index(index);
            match &entries[index] {
                Entry::Heading(_) => {}
                Entry::Project { key, .. } => {
                    toggle_project(&mut state.navigation, key);
                    ctx.request_frame();
                }
                Entry::Thread(source) => {
                    actions.push(Action::OpenSource(view.rows[*source].source.clone()))
                }
            }
        }
        if view.rows.is_empty() {
            ctx.text(if view.loading {
                "Loading conversations…"
            } else {
                "No conversations"
            })
            .dim();
        }
    });
}

pub(super) fn draw_attention(
    ctx: &mut Context,
    state: &mut SurfaceState,
    height: u32,
    actions: &mut Vec<Action>,
) {
    let mut projects: BTreeMap<String, (String, Vec<&AttentionItem>)> = BTreeMap::new();
    for question in &state.questions {
        projects
            .entry(question.source.project_key())
            .or_insert_with(|| (question.source.project.clone(), Vec::new()))
            .1
            .push(question);
    }
    if state.retained_question.as_ref().map(|q| &q.key) != state.selected_question.as_ref() {
        state.retained_question = state
            .selected_question
            .as_deref()
            .and_then(|key| state.questions.iter().find(|q| q.key == key))
            .cloned();
    }
    let visible: Vec<_> = projects
        .iter()
        .filter(|(key, _)| {
            !state
                .navigation
                .collapsed
                .contains(&format!("questions:{key}"))
        })
        .flat_map(|(_, (_, questions))| questions.iter().copied())
        .collect();
    let width = ctx.width();
    let rail_width = if width >= 90 { 28 } else { 22.min(width / 3) };
    let content_rows = height.saturating_sub(11).max(1);
    let content_width = width.saturating_sub(rail_width + 4).max(1);
    ctx.container().w(width).grow(1).row(|ctx| {
        ctx.scrollable(&mut state.navigation.list_scroll)
            .w(rail_width)
            .grow(1)
            .border(Border::Rounded)
            .title("Needs you")
            .col(|ctx| {
                let focused = ctx.register_focusable_named("attention-list");
                ctx.register_focusable();
                let selection = state
                    .selected_question
                    .as_ref()
                    .and_then(|key| visible.iter().position(|question| &question.key == key))
                    .unwrap_or(0);
                let mut next = selection;
                let mut activate = false;
                let mut consumed = Vec::new();
                for (index, key) in ctx.key_presses_when(focused) {
                    if key.modifiers != super::KeyModifiers::NONE {
                        continue;
                    }
                    match key.code {
                        KeyCode::Up => next = next.saturating_sub(1),
                        KeyCode::Down => next = (next + 1).min(visible.len().saturating_sub(1)),
                        KeyCode::Enter => activate = true,
                        _ => continue,
                    }
                    consumed.push(index);
                }
                for index in consumed {
                    ctx.consume_event(index);
                }
                if (next != selection || activate)
                    && let Some(question) = visible.get(next)
                {
                    state.selected_project = Some(question.source.project_key());
                    state.selected_question = Some(question.key.clone());
                    state.retained_question = Some((**question).clone());
                    actions.push(Action::InspectQuestion((**question).clone()));
                }
                for (project, (name, questions)) in &projects {
                    let collapse_key = format!("questions:{project}");
                    let collapsed = state.navigation.collapsed.contains(&collapse_key);
                    let label = format!("{} {name}", if collapsed { "▸" } else { "▾" });
                    if choice_row(
                        ctx,
                        &collapse_key,
                        &label,
                        rail_width.saturating_sub(2),
                        false,
                    ) {
                        toggle_project(&mut state.navigation, &collapse_key);
                    }
                    if collapsed {
                        continue;
                    }
                    for question in questions {
                        if choice_row(
                            ctx,
                            &question.key,
                            &question.title,
                            rail_width.saturating_sub(2),
                            state.selected_question.as_deref() == Some(&question.key),
                        ) {
                            state.selected_project = Some(project.clone());
                            state.selected_question = Some(question.key.clone());
                            state.retained_question = Some((*question).clone());
                            actions.push(Action::InspectQuestion((*question).clone()));
                        }
                    }
                }
                if state.questions.is_empty() {
                    ctx.text("No questions waiting").dim();
                }
            });
        ctx.container()
            .w(width.saturating_sub(rail_width))
            .grow(1)
            .border(Border::Rounded)
            .p(1)
            .col(|ctx| {
                if let Some(question) = &state.retained_question {
                    let current = state.questions.iter().find(|live| live.key == question.key);
                    let unchanged = current.is_some_and(|live| {
                        live.request == question.request && live.source == question.source
                    });
                    let content_rows = content_rows.saturating_sub(u32::from(!unchanged)).max(1);
                    let geometry = reports::Geometry {
                        width: content_width,
                        height: content_rows,
                    };
                    let displayed = (
                        question.key.clone(),
                        question.request["revision"].to_string(),
                        question.supporting_source_key.clone(),
                        question.supporting_revision.clone(),
                    );
                    let source_changed = state.navigation.displayed.as_ref() != Some(&displayed);
                    if source_changed {
                        state.navigation.content_scroll = ScrollState::default();
                        state.navigation.displayed = Some(displayed);
                    }
                    let current_geometry = (content_width, content_rows);
                    let geometry_changed =
                        state.navigation.content_geometry != Some(current_geometry);
                    state.navigation.content_geometry = Some(current_geometry);
                    ctx.text(&question.title).bold().truncate();
                    if !unchanged {
                        let warning = ctx.theme().warning;
                        ctx.text(if current.is_some() {
                            "Question changed · select again"
                        } else {
                            "Source unavailable"
                        })
                        .fg(warning)
                        .truncate();
                    }
                    content_keys(
                        ctx,
                        &mut state.navigation.content_scroll,
                        !source_changed && !geometry_changed,
                        content_rows,
                    );
                    ctx.scrollable(&mut state.navigation.content_scroll)
                        .h(content_rows)
                        .col(|ctx| {
                            if !question.summary.is_empty() && question.summary != question.title {
                                ctx.text(&question.summary).wrap();
                            }
                            if !question.supporting_markdown.is_empty()
                                && question.supporting_markdown.trim() != question.summary.trim()
                            {
                                ctx.separator();
                                if question.supporting_truncated {
                                    ctx.text("Excerpt").dim();
                                }
                                state.reports.draw(
                                    ctx,
                                    &question.supporting_source_key,
                                    &question.supporting_revision,
                                    &question.supporting_markdown,
                                    geometry,
                                );
                            }
                        });
                    ctx.row(|ctx| {
                        if ctx.disabled(!unchanged, |ctx| control(ctx, "Answer")) {
                            actions.push(Action::Answer(question.clone()));
                        }
                        if control(ctx, "Conversation") {
                            actions.push(Action::OpenSource(question.source.clone()));
                            state.attention_mode = false;
                        }
                    });
                } else {
                    ctx.text("Choose a question").dim();
                }
            });
    });
}

fn content_keys(ctx: &mut Context, scroll: &mut ScrollState, current: bool, page: u32) {
    let focused = ctx.register_focusable_named("attention-content");
    ctx.register_focusable();
    scroll.follow_focus = false;
    if !focused || !current || scroll.viewport_height() == 0 {
        return;
    }
    let mut consumed = Vec::new();
    for (index, key) in ctx.key_presses_when(focused) {
        if key.modifiers != super::KeyModifiers::NONE {
            continue;
        }
        match key.code {
            KeyCode::Up => scroll.scroll_up(1),
            KeyCode::Down => scroll.scroll_down(1),
            KeyCode::PageUp => scroll.scroll_up(page.saturating_sub(1).max(1) as usize),
            KeyCode::PageDown => scroll.scroll_down(page.saturating_sub(1).max(1) as usize),
            KeyCode::Home => scroll.offset = 0,
            KeyCode::End => scroll.offset = scroll.max_offset(),
            _ => continue,
        }
        consumed.push(index);
    }
    for index in consumed {
        ctx.consume_event(index);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::Source;

    #[test]
    fn collapse_preserves_source_indices_and_distinct_environment_projects() {
        let mut state = SurfaceState::new();
        let view = ui::View {
            rows: [
                ("0\0first", "a", "First"),
                ("1\0same", "b", "Remote"),
                ("0\0second", "a", "Second"),
            ]
            .into_iter()
            .map(|(key, env, title)| ui::ThreadView {
                key: key.into(),
                title: title.into(),
                source: Source {
                    environment: env.into(),
                    project_id: "same".into(),
                    project: "Project".into(),
                    ..Default::default()
                },
                ..Default::default()
            })
            .collect(),
            ..Default::default()
        };
        let before = entries(&view, &state);
        assert_eq!(
            before
                .iter()
                .filter(|entry| matches!(entry, Entry::Project { .. }))
                .count(),
            2
        );
        assert_eq!(
            before
                .iter()
                .filter_map(|entry| if let Entry::Thread(index) = entry {
                    Some(*index)
                } else {
                    None
                })
                .collect::<Vec<_>>(),
            vec![0, 2, 1]
        );
        toggle_project(&mut state.navigation, "a\0same");
        let collapsed = entries(&view, &state);
        assert_eq!(
            collapsed
                .iter()
                .filter_map(|entry| if let Entry::Thread(index) = entry {
                    Some(*index)
                } else {
                    None
                })
                .collect::<Vec<_>>(),
            vec![1]
        );
        toggle_project(&mut state.navigation, "a\0same");
        assert_eq!(entries(&view, &state), before);
    }
    #[test]
    fn question_reading_resets_by_source_revision_and_owns_only_plain_keys() {
        use slt::{EventBuilder, KeyModifiers, TestBackend};
        let mut backend = TestBackend::new(100, 28);
        let mut state = SurfaceState::new();
        let first = AttentionItem {
            key: "source-a".into(),
            title: "Question".into(),
            summary: (0..60)
                .map(|index| format!("Summary row {index}\n"))
                .collect(),
            supporting_revision: "revision-a".into(),
            source: Source {
                environment: "a".into(),
                project_id: "same".into(),
                project: "Project".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        state.questions = vec![first.clone()];
        state.selected_question = Some(first.key.clone());
        state.retained_question = Some(first.clone());
        for _ in 0..3 {
            backend.render(|ctx| {
                draw_attention(ctx, &mut state, 28, &mut Vec::new());
                ctx.focus_by_name("attention-content");
            });
        }
        backend.run_with_events(
            EventBuilder::new().key_code(KeyCode::PageDown).build(),
            |ctx| {
                draw_attention(ctx, &mut state, 28, &mut Vec::new());
            },
        );
        let offset = state.navigation.content_scroll.offset;
        assert!(
            offset > 0,
            "focused question content pages through long summaries"
        );
        backend.run_with_events(
            EventBuilder::new()
                .key_with(KeyCode::Home, KeyModifiers::SHIFT)
                .build(),
            |ctx| {
                draw_attention(ctx, &mut state, 28, &mut Vec::new());
            },
        );
        assert_eq!(
            state.navigation.content_scroll.offset, offset,
            "modified keys remain available to their owner"
        );
        let revised = AttentionItem {
            request: serde_json::json!({"revision":"changed-native-offer"}),
            ..first
        };
        state.questions = vec![revised.clone()];
        state.retained_question = Some(revised);
        backend.render(|ctx| {
            draw_attention(ctx, &mut state, 28, &mut Vec::new());
        });
        assert_eq!(
            state.navigation.content_scroll.offset, 0,
            "new content revision starts at the beginning"
        );
        assert!(!state.navigation.content_scroll.follow_focus);
    }
}
