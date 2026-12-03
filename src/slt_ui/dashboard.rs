//! Launcher overview and source-bound navigation for an unattached pane.

use super::{
    Action, Context, KeyCode, KeyModifiers, SurfaceState, choice_row_content, control, ui,
};
use unicode_width::UnicodeWidthStr;

const WIDE: u32 = 76;
const MAX_WIDTH: u32 = 112;
const GUTTER: u32 = 3;
const PREVIEW_ROWS: usize = 3;
const PIN_PAGE: usize = 6;
const FOCUS: &str = "launcher-dashboard";
const FOOTER: [(&str, &str, &str); 4] = [
    ("/ Find", "Find", "switch"),
    ("? Help", "?", "help"),
    ("F1 Actions", "Actions", "palette"),
    ("F3 Browse", "Browse", "browse"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    Hubs,
    Pins,
    Active,
    Attention,
    Reviews,
    Failures,
    Merged,
    Schedules,
    PullRequests,
}

impl Section {
    const ALL: [Self; 4] = [Self::Hubs, Self::Pins, Self::Active, Self::Attention];

    fn title(self) -> &'static str {
        match self {
            Self::Hubs => "Hubs",
            Self::Pins => "Pins",
            Self::Active => "Active agents",
            Self::Attention => "Needs you",
            Self::PullRequests => "Pull requests",
            Self::Reviews => "Awaiting review",
            Self::Failures => "CI failures",
            Self::Merged => "Recently merged",
            Self::Schedules => "Schedules ON",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Hubs => "◆",
            Self::Pins => "◇",
            Self::Active => "◉",
            Self::Attention => "!",
            Self::PullRequests => "↳",
            Self::Schedules => "◷",
            _ => "·",
        }
    }

    fn noun(self) -> &'static str {
        match self {
            Self::Hubs => "hubs",
            Self::Pins => "pins",
            Self::Active => "agents",
            Self::Attention => "actions",
            Self::PullRequests | Self::Reviews | Self::Failures | Self::Merged => "PRs",
            Self::Schedules => "schedules",
        }
    }
}

// A thread can appear in both a shelf and a live section.
type Target = (Section, Option<String>);

/// Retains the launcher selection and open shelves across metadata refreshes.
#[derive(Debug, Default)]
pub(super) struct State {
    selected: Option<Target>,
    expanded: [bool; 8],
    pin_page: usize,
    merged_open: bool,
    top: usize,
    painted: Vec<(usize, usize, Target)>,
    geometry: Option<(u32, u32)>,
}

impl SurfaceState {
    pub(crate) fn launcher_target(&self) -> Option<&str> {
        let (section, key) = self.dashboard.selected.as_ref()?;
        Section::ALL
            .contains(section)
            .then_some(key.as_deref())
            .flatten()
            .filter(|key| !matches!(*key, "previous" | "next"))
    }
}

#[derive(Clone, Copy)]
enum Content<'a> {
    Heading,
    Bottom,
    Empty(&'a str),
    Queue(&'a ui::QueueRow),
    Page(bool),
    Drawer {
        count: usize,
        total: u64,
        open: bool,
    },
    Thread(&'a ui::ThreadView),
    Overflow {
        hidden: usize,
        expanded: bool,
    },
}

#[derive(Clone, Copy)]
struct Entry<'a> {
    section: Section,
    content: Content<'a>,
}

type Line<'a> = [Option<Entry<'a>>; 2];

impl Entry<'_> {
    fn target(&self) -> Option<(Section, Option<&str>)> {
        match self.content {
            Content::Heading | Content::Bottom | Content::Empty(_) => None,
            Content::Thread(row) => Some((self.section, Some(&row.key))),
            Content::Page(forward) => Some((
                self.section,
                Some(if forward { "next" } else { "previous" }),
            )),
            Content::Queue(row) => Some((self.section, Some(&row.key))),
            Content::Drawer { .. } | Content::Overflow { .. } => Some((self.section, None)),
        }
    }

    fn owned_target(&self) -> Option<Target> {
        self.target()
            .map(|(section, key)| (section, key.map(str::to_owned)))
    }
}

fn section_entries<'a>(
    section: Section,
    rows: &[&'a ui::ThreadView],
    expanded: bool,
    keep: Option<&str>,
    pin_page: usize,
) -> Vec<Entry<'a>> {
    if rows.is_empty() {
        return Vec::new();
    }
    let entry = |content| Entry { section, content };
    let mut entries = vec![entry(Content::Heading)];
    let preview =
        if rows.len() == PREVIEW_ROWS + 1 && matches!(section, Section::Pins | Section::Hubs) {
            rows.len()
        } else {
            rows.len().min(PREVIEW_ROWS)
        };
    let retained = keep.and_then(|key| rows[preview..].iter().find(|row| row.key == key));
    let hidden = rows.len() - preview;
    entries.extend(rows[..preview].iter().enumerate().map(|(index, row)| {
        let row = if !expanded && index + 1 == preview {
            retained.unwrap_or(row)
        } else {
            row
        };
        entry(Content::Thread(row))
    }));
    if hidden > 0 {
        entries.push(entry(Content::Overflow { hidden, expanded }));
        if expanded {
            let remaining = &rows[preview..];
            let visible = if section == Section::Pins {
                let page = pin_page.min((remaining.len() - 1) / PIN_PAGE);
                if page > 0 {
                    entries.push(entry(Content::Page(false)));
                }
                let start = page * PIN_PAGE;
                &remaining[start..(start + PIN_PAGE).min(remaining.len())]
            } else {
                remaining
            };
            entries.extend(visible.iter().map(|row| entry(Content::Thread(row))));
            if section == Section::Pins && (pin_page + 1) * PIN_PAGE < remaining.len() {
                entries.push(entry(Content::Page(true)));
            }
        }
    }
    entries
}

fn panel_heading(entry: Entry<'_>) -> bool {
    matches!(entry.content, Content::Heading)
        && !matches!(entry.section, Section::Reviews | Section::Failures)
}

/// Closing rules occupy real layout rows so hit testing and scrolling use the same geometry.
fn frame_column(entries: Vec<Entry<'_>>) -> Vec<Entry<'_>> {
    let mut framed = Vec::new();
    let mut panel = None;
    for entry in entries {
        if panel_heading(entry)
            && let Some(section) = panel.replace(entry.section)
        {
            framed.push(Entry {
                section,
                content: Content::Bottom,
            });
        }
        framed.push(entry);
    }
    if let Some(section) = panel {
        framed.push(Entry {
            section,
            content: Content::Bottom,
        });
    }
    framed
}

fn layout<'a>(
    groups: &[Vec<&'a ui::ThreadView>; 4],
    wide: bool,
    state: &State,
    empty_queue: &'static str,
    queue: &'a ui::DashboardQueue,
) -> Vec<Line<'a>> {
    let selected = state.selected.as_ref().and_then(|(section, key)| {
        let key = key.as_deref()?;
        let preferred = *section as usize;
        let contains = |index: usize| {
            groups
                .get(index)
                .is_some_and(|group| group.iter().any(|row| row.key == key))
        };
        let index = if contains(preferred) {
            preferred
        } else {
            (0..groups.len()).find(|&index| contains(index))?
        };
        Some((index, key))
    });
    let [hubs, pins, active, mut attention] = Section::ALL.map(|section| {
        let index = section as usize;
        let keep = selected
            .filter(|(selected_index, _)| *selected_index == index)
            .map(|(_, key)| key);
        section_entries(
            section,
            &groups[index],
            state.expanded[index],
            keep,
            state.pin_page,
        )
    });
    if attention.is_empty() {
        attention.extend(
            [Content::Heading, Content::Empty(empty_queue)].map(|content| Entry {
                section: Section::Attention,
                content,
            }),
        );
    }
    if !queue.reviews.is_empty()
        || !queue.failures.is_empty()
        || queue.merged_total.is_some()
        || !queue.github_status.is_empty()
        || queue.review_count.is_some()
    {
        attention.push(Entry {
            section: Section::PullRequests,
            content: Content::Heading,
        });
        append_queue(&mut attention, Section::Reviews, &queue.reviews, state);
        append_queue(&mut attention, Section::Failures, &queue.failures, state);
        if let Some(total) = queue.merged_total {
            let section = Section::Merged;
            attention.push(Entry {
                section,
                content: Content::Drawer {
                    count: queue.merged.len(),
                    total,
                    open: state.merged_open,
                },
            });
            if state.merged_open {
                attention.extend(queue.merged.iter().map(|row| Entry {
                    section,
                    content: Content::Queue(row),
                }));
            }
        }
        if !queue.github_status.is_empty() {
            attention.push(Entry {
                section: Section::PullRequests,
                content: Content::Empty(&queue.github_status),
            });
        }
    }
    append_queue(&mut attention, Section::Schedules, &queue.schedules, state);
    if !queue.schedules_status.is_empty() {
        let section = Section::Schedules;
        if queue.schedules.is_empty() {
            attention.push(Entry {
                section,
                content: Content::Heading,
            });
        }
        attention.push(Entry {
            section,
            content: Content::Empty(&queue.schedules_status),
        });
    }
    let mut left = Vec::new();
    for section in [hubs, pins, active] {
        if !section.is_empty() {
            if !left.is_empty() {
                left.push(None);
            }
            left.extend(section.into_iter().map(Some));
        }
    }
    if wide {
        let left = frame_column(left.into_iter().flatten().collect());
        let attention = frame_column(attention);
        let count = left.len().max(attention.len());
        (0..count)
            .map(|index| [left.get(index).copied(), attention.get(index).copied()])
            .collect()
    } else {
        if !left.is_empty() {
            left.push(None);
        }
        left.extend(attention.into_iter().map(Some));
        left.into_iter().map(|entry| [entry, None]).collect()
    }
}

fn append_queue<'a>(
    entries: &mut Vec<Entry<'a>>,
    section: Section,
    rows: &'a [ui::QueueRow],
    state: &State,
) {
    if rows.is_empty() {
        return;
    }
    entries.push(Entry {
        section,
        content: Content::Heading,
    });
    let expanded = state.expanded[section as usize];
    let preview = rows.len().min(PREVIEW_ROWS);
    let queue_row = |row| Entry {
        section,
        content: Content::Queue(row),
    };
    entries.extend(rows[..preview].iter().map(queue_row));
    if rows.len() > preview {
        entries.push(Entry {
            section,
            content: Content::Overflow {
                hidden: rows.len() - preview,
                expanded,
            },
        });
        if expanded {
            entries.extend(rows[preview..].iter().map(queue_row));
        }
    }
}

/// Draw the launcher and emit the same source and command intents as Browse.
pub(super) fn draw(
    ctx: &mut Context,
    view: &ui::View,
    state: &mut SurfaceState,
    actions: &mut Vec<Action>,
) {
    let queue = &state.queue;
    let scratchpad = &mut state.scratchpad;
    let state = &mut state.dashboard;
    let (width, height) = (ctx.width(), ctx.height());
    let inset = if width >= 40 { 2 } else { 0 };
    let content_width = width.saturating_sub(2 * inset).clamp(1, MAX_WIDTH);
    let wide = content_width >= WIDE;
    let left_width = if wide {
        (content_width - GUTTER) / 2
    } else {
        content_width
    };
    let right_width = content_width.saturating_sub(left_width + GUTTER);
    let footer_rows = if content_width < footer_width() && height >= 4 {
        2
    } else {
        1
    };
    let header_rows = if height >= 8 {
        3
    } else {
        2.min(height.saturating_sub(footer_rows))
    };
    let notice = !view.notice.is_empty() && height >= 10;
    let page = height.saturating_sub(
        header_rows + footer_rows + super::scratchpad::MINI_HEIGHT + u32::from(notice),
    ) as usize;
    let geometry = (width, height);
    let resized = state.geometry != Some(geometry);

    let mut groups = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for row in view.rows.iter() {
        if row.hub {
            groups[Section::Hubs as usize].push(row);
        } else if row.pinned {
            groups[Section::Pins as usize].push(row);
        }
        if row.working {
            groups[Section::Active as usize].push(row);
        }
        if !row.action_label.is_empty() {
            groups[Section::Attention as usize].push(row);
        }
    }
    let empty_queue = if view.loading {
        "Checking for actions…"
    } else if view.browse_incomplete {
        "No loaded native requests"
    } else {
        "No native requests"
    };
    let lines = layout(&groups, wide, state, empty_queue, queue);
    let choices: Vec<_> = lines
        .iter()
        .enumerate()
        .flat_map(|(line, entries)| {
            entries
                .iter()
                .enumerate()
                .filter_map(move |(column, entry)| {
                    let entry = (*entry)?;
                    entry.target()?;
                    Some((line, column, entry))
                })
        })
        .collect();
    let previous = state
        .selected
        .as_ref()
        .map(|(section, key)| (*section, key.as_deref()));
    let same_section = choices
        .iter()
        .position(|(_, _, entry)| entry.target() == previous);
    let same_source = previous.and_then(|(_, key)| {
        let key = key?;
        choices.iter().position(|(_, _, entry)| {
            entry
                .target()
                .is_some_and(|(_, candidate)| candidate == Some(key))
        })
    });
    let retained = same_section.or(same_source);
    let mut selected = retained.unwrap_or(0);
    let had_selection = previous.is_some();
    let mut activated = None;
    ctx.container().px(inset).col(|ctx| {
        let focused = ctx.register_focusable_named(FOCUS);
        ctx.register_focusable();
        let mut consumed = Vec::new();
        for (index, key) in
            ctx.key_presses_when(!ctx.is_disabled() && !scratchpad.editor_focused(ctx))
        {
            let plain = key.modifiers == KeyModifiers::NONE;
            match key.code {
                KeyCode::Char('/') if plain => actions.push(Action::Command("switch".into())),
                KeyCode::Char('f') if key.modifiers == KeyModifiers::CONTROL => {
                    actions.push(Action::Command("switch".into()));
                }
                KeyCode::Char('?') if plain || key.modifiers == KeyModifiers::SHIFT => {
                    actions.push(Action::Command("help".into()));
                }
                _ if !focused || !plain || page == 0 || choices.is_empty() => continue,
                KeyCode::Up | KeyCode::Down => {
                    let column = choices[selected].1;
                    let next = if key.code == KeyCode::Up {
                        choices[..selected]
                            .iter()
                            .rposition(|choice| choice.1 == column)
                    } else {
                        choices
                            .iter()
                            .enumerate()
                            .skip(selected + 1)
                            .find(|(_, choice)| choice.1 == column)
                            .map(|(index, _)| index)
                    };
                    if let Some(next) = next {
                        selected = next;
                    }
                }
                KeyCode::Home => selected = 0,
                KeyCode::End => selected = choices.len() - 1,
                KeyCode::Left | KeyCode::Right if wide => {
                    let (line, column, _) = choices[selected];
                    let destination = usize::from(key.code == KeyCode::Right);
                    if destination != column
                        && let Some((index, _)) = choices
                            .iter()
                            .enumerate()
                            .filter(|(_, choice)| choice.1 == destination)
                            .min_by_key(|(_, choice)| choice.0.abs_diff(line))
                    {
                        selected = index;
                    }
                }
                KeyCode::Enter => {
                    // A refresh may move the selected row. It cannot replace its target.
                    if !resized && (retained.is_some() || !had_selection) {
                        activated = Some(choices[selected].2);
                    }
                }
                _ => continue,
            }
            consumed.push(index);
        }
        for index in consumed {
            ctx.consume_event(index);
        }

        let max_top = lines.len().saturating_sub(page);
        state.top = state.top.min(max_top);
        if page > 0
            && let Some((line, _, _)) = choices.get(selected)
        {
            state.top = state.top.max((line + 1).saturating_sub(page)).min(*line);
        }
        if !ctx.is_disabled()
            && ctx.mouse_pos().is_some_and(|(x, y)| {
                x >= inset
                    && x < inset + content_width
                    && y >= header_rows
                    && (y - header_rows) < page as u32
            })
        {
            if ctx.scroll_up() {
                state.top = state.top.saturating_sub(3);
            }
            if ctx.scroll_down() {
                state.top = (state.top + 3).min(max_top);
            }
            if let Some((line, _, _)) = choices.get(selected)
                && !(state.top..state.top + page).contains(line)
                && let Some(first) = choices
                    .iter()
                    .position(|(line, _, _)| (state.top..state.top + page).contains(line))
            {
                selected = first;
            }
        }

        let selected_entry = choices.get(selected).map(|(_, _, entry)| *entry);
        let mut clicked = None;
        let mut painted = Vec::new();
        header(ctx, view, header_rows, content_width, &groups, queue);
        if page > 0 {
            ctx.container().h(page as u32).w(content_width).col(|ctx| {
                for (y, line) in lines.iter().skip(state.top).take(page).enumerate() {
                    ctx.container()
                        .h(1)
                        .w(content_width)
                        .gap(GUTTER)
                        .row(|ctx| {
                            for (column, entry) in
                                line.iter().enumerate().take(if wide { 2 } else { 1 })
                            {
                                let cell_width = if column == 0 { left_width } else { right_width };
                                let Some(entry) = entry else {
                                    ctx.container().w(cell_width).h(1).col(|_| {});
                                    continue;
                                };
                                let selected = focused
                                    && entry.target().is_some()
                                    && selected_entry
                                        .is_some_and(|item| item.target() == entry.target());
                                let pressed =
                                    draw_panel_row(ctx, *entry, cell_width, selected, wide);
                                if let Some(target) = entry.owned_target() {
                                    let hit = (y, column, target);
                                    if pressed
                                        && !resized
                                        && state.painted.iter().any(|old| old == &hit)
                                    {
                                        clicked = Some(*entry);
                                    }
                                    painted.push(hit);
                                }
                            }
                        });
                }
            });
        }
        if notice {
            ctx.text(&view.notice).dim().w(content_width).truncate();
        }
        actions.extend(
            super::scratchpad::draw_mini(ctx, scratchpad, content_width)
                .into_iter()
                .map(Action::Scratchpad),
        );
        footer(ctx, content_width, footer_rows, actions);
        state.painted = painted;
        state.geometry = Some(geometry);
        state.selected = clicked
            .or(selected_entry)
            .and_then(|entry| entry.owned_target());
        if let Some(entry) = clicked.or(activated) {
            match entry.content {
                Content::Heading | Content::Bottom | Content::Empty(_) => {}
                Content::Thread(row) => actions.push(Action::OpenSource(row.source.clone())),
                Content::Queue(row) => {
                    actions.push(Action::QueueDetail(row.title.clone(), row.detail.clone()))
                }
                Content::Drawer { .. } => {
                    state.merged_open = !state.merged_open;
                    ctx.request_frame();
                }
                Content::Page(forward) => {
                    state.pin_page = if forward {
                        state.pin_page.saturating_add(1)
                    } else {
                        state.pin_page.saturating_sub(1)
                    };
                    // Move to the first pin on the new page. This also keeps it visible in a short pane.
                    if let Some(first) =
                        groups[Section::Pins as usize].get(PREVIEW_ROWS + state.pin_page * PIN_PAGE)
                    {
                        state.selected = Some((Section::Pins, Some(first.key.clone())));
                    }
                    ctx.request_frame();
                }
                Content::Overflow { .. } => {
                    if entry.section == Section::Pins {
                        state.pin_page = 0;
                    }
                    let expanded = &mut state.expanded[entry.section as usize];
                    *expanded = !*expanded;
                    ctx.request_frame();
                }
            }
        }
        if clicked.is_some() {
            ctx.focus_by_name(FOCUS);
            ctx.request_frame();
        }
    });
}

fn header(
    ctx: &mut Context,
    view: &ui::View,
    rows: u32,
    width: u32,
    groups: &[Vec<&ui::ThreadView>; 4],
    queue: &ui::DashboardQueue,
) {
    if rows == 0 {
        return;
    }
    let theme = *ctx.theme();
    let total = view.environments.len();
    let online = view
        .environments
        .iter()
        .filter(|(_, online)| *online)
        .count();
    ctx.container().w(width).h(1).gap(1).row(|ctx| {
        ctx.text(if width >= 32 {
            "▰ t3oxide / Launcher"
        } else {
            "Launcher"
        })
        .bold()
        .fg(theme.primary)
        .grow(1)
        .truncate();
        let connection = if total == 0 {
            "No environments".into()
        } else {
            format!("{online}/{total} online")
        };
        if width as usize >= connection.width() + 10 {
            ctx.text(&connection).fg(if online == 0 {
                theme.text_dim
            } else if online == total {
                theme.success
            } else {
                theme.warning
            });
        }
    });
    if rows >= 2 {
        let active = groups[Section::Active as usize].len();
        let requests = groups[Section::Attention as usize].len();
        let schedules = queue
            .schedule_count
            .map_or_else(|| "–".into(), |n| n.to_string());
        let reviews = queue
            .review_count
            .map_or_else(|| "–".into(), |n| n.to_string());
        let scope = if view.browse_incomplete {
            "Loaded · "
        } else {
            ""
        };
        let full = format!(
            "{scope}{active} running · Needs you {requests} · PRs waiting {reviews} · Schedules ON {schedules}"
        );
        let compact =
            format!("{scope}{active} run · {requests} act · {reviews} PR · {schedules} ON");
        ctx.text(if full.width() <= width as usize {
            full
        } else {
            compact
        })
        .fg(theme.secondary)
        .w(width)
        .truncate();
    }
    if rows >= 3 {
        ctx.container().w(width).h(1).gap(2).row(|ctx| {
            let mut remaining = width as usize;
            if view.environments.is_empty() {
                ctx.text("No environments").dim().truncate();
            }
            for (index, (label, online)) in view.environments.iter().enumerate() {
                let others = view.environments.len() - index - 1;
                let suffix_reserve = if others > 0 { 4 } else { 0 };
                if remaining <= suffix_reserve + 2 {
                    ctx.text(format!("+{}", others + 1)).dim().truncate();
                    break;
                }
                let status = if *online { "●" } else { "○" };
                let label = super::elide(label, remaining - suffix_reserve - 2);
                let text = format!("{status} {label}");
                let cells = text.width();
                ctx.text(text).w(cells as u32).fg(if *online {
                    theme.success
                } else {
                    theme.text_dim
                });
                remaining = remaining.saturating_sub(cells + 2);
            }
        });
    }
}

fn draw_panel_row(
    ctx: &mut Context,
    entry: Entry<'_>,
    width: u32,
    selected: bool,
    framed: bool,
) -> bool {
    if !framed {
        return draw_entry(ctx, entry, width, selected);
    }
    let border = ctx.theme().border;
    if matches!(entry.content, Content::Bottom) {
        ctx.text(format!(
            "╰{}╯",
            "─".repeat(width.saturating_sub(2) as usize)
        ))
        .fg(border)
        .w(width);
        return false;
    }
    let heading = panel_heading(entry);
    let mut pressed = false;
    ctx.container().w(width).h(1).row(|ctx| {
        ctx.text(if heading { "╭─ " } else { "│  " }).fg(border);
        pressed = draw_entry(ctx, entry, width.saturating_sub(5), selected);
        ctx.text(if heading { "─╮" } else { " │" }).fg(border);
    });
    pressed
}

fn draw_entry(ctx: &mut Context, entry: Entry<'_>, width: u32, selected: bool) -> bool {
    let theme = *ctx.theme();
    match entry.content {
        Content::Bottom => false,
        Content::Heading => {
            let section = entry.section;
            let title = section.title();
            if matches!(section, Section::Reviews | Section::Failures) {
                ctx.text(format!("  {title}"))
                    .w(width)
                    .fg(theme.secondary)
                    .truncate();
                return false;
            }
            ctx.container().w(width).h(1).gap(1).row(|ctx| {
                ctx.text(section.icon()).fg(match section {
                    Section::Active => theme.success,
                    Section::Attention => theme.warning,
                    _ => theme.primary,
                });
                ctx.text(title).bold().truncate().grow(1);
                let rule = width.saturating_sub(title.width() as u32 + 3);
                if rule > 0 {
                    ctx.text("─".repeat(rule as usize)).fg(theme.border);
                }
            });
            false
        }
        Content::Empty(message) => {
            ctx.text(message).w(width).dim().truncate();
            false
        }
        Content::Queue(row) => choice_row_content(
            ctx,
            &format!("queue:{}:{}", entry.section.title(), row.key),
            width,
            selected,
            |ctx| {
                ctx.text(&row.title).grow(1).truncate();
                if width >= 24 {
                    ctx.text(super::elide(&row.meta, (width / 2) as usize))
                        .dim()
                        .truncate();
                }
            },
        ),
        Content::Drawer { count, total, open } => {
            let arrow = if open { "▾" } else { "▸" };
            let count = if count as u64 == total {
                count.to_string()
            } else {
                format!("{count} of {total}")
            };
            super::choice_row(
                ctx,
                "queue:merged",
                &format!("{arrow} Recently merged ({count})"),
                width,
                selected,
            )
        }
        Content::Page(forward) => {
            let label = if forward {
                "Next pins ›"
            } else {
                "‹ Previous pins"
            };
            super::choice_row(ctx, label, label, width, selected)
        }
        Content::Overflow { hidden, expanded } => {
            let name = entry.section.noun();
            let id = format!("launcher:{name}:overflow");
            let label = if expanded {
                format!("▾ Fewer {name}")
            } else {
                format!("▸ {hidden} more {name}")
            };
            choice_row_content(ctx, &id, width, selected, |ctx| {
                ctx.text(label).grow(1).dim().truncate();
            })
        }
        Content::Thread(row) => {
            let id = format!("launcher:{}:{}", entry.section.noun(), row.key);
            choice_row_content(ctx, &id, width, selected, |ctx| {
                if entry.section == Section::Active && width >= 8 {
                    ctx.text("◉ ").fg(theme.success);
                }
                ctx.text(&row.title).grow(1).truncate().fg(if selected {
                    theme.selected_fg
                } else {
                    theme.text
                });
                if entry.section == Section::Attention && width >= 16 {
                    let label = super::elide(&row.action_label, (width / 3) as usize);
                    ctx.text(format!("  {label}"))
                        .w(label.width() as u32 + 2)
                        .fg(theme.warning);
                }
                let active = entry.section == Section::Active;
                if (active || row.host_badge || entry.section == Section::Hubs)
                    && width >= 16
                    && !row.source.environment_label.is_empty()
                {
                    let label = super::elide(&row.source.environment_label, (width / 4) as usize);
                    ctx.text(format!(" {label} "))
                        .w(label.width() as u32 + 2)
                        .fg(if active {
                            theme.secondary
                        } else {
                            theme.text_dim
                        })
                        .bg(theme.surface);
                }
            })
        }
    }
}

fn footer_width() -> u32 {
    (FOOTER
        .iter()
        .map(|(label, _, _)| super::surface_button_width(label))
        .sum::<usize>()
        + FOOTER.len()
        - 1) as u32
}

fn footer(ctx: &mut Context, width: u32, rows: u32, actions: &mut Vec<Action>) {
    for row in FOOTER.chunks(if rows == 2 { 2 } else { FOOTER.len() }) {
        let full_width = row
            .iter()
            .map(|(label, _, _)| super::surface_button_width(label))
            .sum::<usize>()
            + row.len()
            - 1;
        ctx.container().w(width).h(1).gap(1).row(|ctx| {
            for &(full, compact, command) in row {
                let label = if full_width <= width as usize {
                    full
                } else {
                    compact
                };
                if control(ctx, label) {
                    actions.push(Action::Command(command.to_owned()));
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slt::{EventBuilder, TestBackend};

    fn thread(environment: &str, id: &str, title: &str) -> ui::ThreadView {
        ui::ThreadView {
            key: format!("{environment}\0{id}"),
            title: title.into(),
            source: ui::Source {
                environment: environment.into(),
                environment_label: environment.into(),
                thread: id.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    fn settle(backend: &mut TestBackend, view: &ui::View, state: &mut SurfaceState) {
        for _ in 0..2 {
            backend.render(|ctx| draw(ctx, view, state, &mut Vec::new()));
        }
    }

    #[test]
    fn launcher_uses_two_columns_and_only_shows_project_threads_with_a_role() {
        let view = ui::View {
            environments: vec![("Desk".into(), true), ("Remote".into(), false)],
            rows: vec![
                ui::ThreadView {
                    hub: true,
                    ..thread("Desk", "hub", "Build hub")
                },
                ui::ThreadView {
                    pinned: true,
                    ..thread("Desk", "pin", "Release notes")
                },
                ui::ThreadView {
                    working: true,
                    ..thread("Remote", "running", "Compile")
                },
                ui::ThreadView {
                    action_label: "Approval".into(),
                    ..thread("Desk", "request", "Publish")
                },
                ui::ThreadView {
                    needs_you: true,
                    ..thread("Remote", "stale", "Old request")
                },
                thread("Desk", "plain", "Ordinary thread"),
            ]
            .into(),
            ..Default::default()
        };
        let mut state = SurfaceState::new();
        let mut backend = TestBackend::new(100, 24);
        settle(&mut backend, &view, &mut state);
        backend.assert_contains("1 running · Needs you 1 · PRs waiting – · Schedules ON –");
        backend.assert_contains("1/2 online");
        backend.assert_contains("Desk");
        backend.assert_contains("Remote");
        let (hub_x, hub_y) = backend.find_text("Build hub").expect("visible hub");
        let (pin_x, pin_y) = backend.find_text("Release notes").expect("visible pin");
        let (agent_x, agent_y) = backend.find_text("Compile").expect("visible active agent");
        let (request_x, request_y) = backend.find_text("Publish").expect("visible request");
        assert!(
            pin_x == hub_x && agent_x == hub_x + 2 && hub_y < pin_y && pin_y < agent_y,
            "hub, pin and active agent stack on the left"
        );
        assert!(
            request_x > hub_x && request_y == hub_y,
            "queue starts at the top of the right column"
        );
        backend.assert_contains("Approval");
        let theme = backend.buffer();
        assert_eq!(theme.get(agent_x - 2, agent_y).symbol, "◉");
        let (env_x, env_y) = backend.find_text("Remote").expect("environment legend");
        assert!(env_y < agent_y);
        assert!(env_x > 0);
        let agent_badge: String = (agent_x..50)
            .map(|x| theme.get(x, agent_y).symbol.as_str())
            .collect();
        assert!(
            agent_badge.contains("Remote"),
            "active row carries its own environment label"
        );
        assert!(backend.find_text("Old request").is_none());
        assert!(backend.find_text("Ordinary thread").is_none());

        let mut actions = Vec::new();
        for code in [
            KeyCode::Down,
            KeyCode::Enter,
            KeyCode::Right,
            KeyCode::Enter,
        ] {
            backend.run_with_events(EventBuilder::new().key_code(code).build(), |ctx| {
                draw(ctx, &view, &mut state, &mut actions);
            });
        }
        assert!(
            matches!(actions.as_slice(), [Action::OpenSource(pin), Action::OpenSource(request)]
                if pin == &view.rows[1].source && request == &view.rows[3].source),
            "vertical movement stays in the column and horizontal movement reaches the queue"
        );

        let mut backend = TestBackend::new(40, 16);
        settle(&mut backend, &view, &mut state);
        let (agent_x, agent_y) = backend.find_text("Compile").expect("visible active agent");
        let (request_x, request_y) = backend.find_text("Publish").expect("visible request");
        assert!(
            agent_x == request_x + 2 && request_y > agent_y,
            "stacked activity"
        );
        backend.assert_contains("/ Find");
        backend.assert_contains("Actions");
        backend.assert_contains("Browse");
    }

    #[test]
    fn recent_merges_stay_in_pull_requests_on_wide_and_compact_launchers() {
        let queue_row = |title: &str| ui::QueueRow {
            key: title.into(),
            title: title.into(),
            meta: "fixture".into(),
            detail: title.into(),
        };
        let view = ui::View::default();
        for width in [40, 100] {
            let mut state = SurfaceState::new();
            state.queue = ui::DashboardQueue {
                reviews: vec![queue_row("Review queue item")],
                failures: vec![queue_row("Failed check")],
                merged: vec![queue_row("Merged item")],
                schedules: vec![queue_row("Nightly check")],
                review_count: Some(1),
                merged_total: Some(5),
                schedule_count: Some(1),
                ..Default::default()
            };
            let mut backend = TestBackend::new(width, 18);
            settle(&mut backend, &view, &mut state);
            let (_, needs_y) = backend
                .find_text("Needs you")
                .expect("native request panel");
            let (_, pr_y) = backend.find_text("Pull requests").expect("PR panel");
            let (_, review_y) = backend
                .find_text("Review queue item")
                .expect("review request");
            let (x, merge_y) = backend
                .find_text("Recently merged (1 of 5)")
                .expect("merged drawer");
            let (_, schedule_y) = backend.find_text("Schedules ON ─").expect("schedule panel");
            assert!(
                needs_y < pr_y && pr_y < review_y && review_y < merge_y && merge_y < schedule_y
            );
            backend.assert_not_contains("Merged item");
            backend.run_with_events(EventBuilder::new().click(x, merge_y).build(), |ctx| {
                draw(ctx, &view, &mut state, &mut Vec::new());
            });
            settle(&mut backend, &view, &mut state);
            let (_, item_y) = backend.find_text("Merged item").expect("opened drawer");
            let (_, schedule_y) = backend
                .find_text("Schedules ON ─")
                .expect("separate schedule panel");
            assert!(item_y < schedule_y);
        }
    }

    #[test]
    fn refresh_retains_the_exact_selected_source_and_rejects_stale_clicks() {
        let first = ui::ThreadView {
            hub: true,
            ..thread("Desk", "same", "First hub")
        };
        let second = ui::ThreadView {
            hub: true,
            ..thread("Remote", "same", "Second hub")
        };
        let mut view = ui::View {
            rows: vec![first.clone(), second.clone()].into(),
            ..Default::default()
        };
        let mut state = SurfaceState::new();
        let mut backend = TestBackend::new(80, 16);
        settle(&mut backend, &view, &mut state);
        let (x, y) = backend.find_text("First hub").expect("first hub painted");
        view.rows = vec![second, first.clone()].into();
        let mut actions = Vec::new();
        backend.run_with_events(EventBuilder::new().click(x, y).build(), |ctx| {
            draw(ctx, &view, &mut state, &mut actions);
        });
        assert!(
            actions.is_empty(),
            "old click cannot open the replacement source"
        );
        backend.run_with_events(
            EventBuilder::new().key_code(KeyCode::Enter).build(),
            |ctx| {
                draw(ctx, &view, &mut state, &mut actions);
            },
        );
        assert!(
            matches!(actions.as_slice(), [Action::OpenSource(source)] if source == &first.source),
            "Enter keeps the source with the same environment and native thread ID"
        );
        let (x, y) = backend.find_text("First hub").expect("moved hub painted");
        actions.clear();
        backend.run_with_events(EventBuilder::new().click(x, y).build(), |ctx| {
            draw(ctx, &view, &mut state, &mut actions);
        });
        assert!(
            matches!(actions.as_slice(), [Action::OpenSource(source)] if source == &first.source)
        );
    }

    #[test]
    fn overflow_and_commands_are_reachable_in_a_short_terminal() {
        let view = ui::View {
            browse_incomplete: true,
            rows: (0..9)
                .map(|index| ui::ThreadView {
                    pinned: true,
                    ..thread("Desk", &index.to_string(), &format!("Pin {index}"))
                })
                .collect::<Vec<_>>()
                .into(),
            ..Default::default()
        };
        let mut state = SurfaceState::new();
        let mut backend = TestBackend::new(40, 12);
        settle(&mut backend, &view, &mut state);
        backend.assert_contains("6 more pins");
        backend.assert_contains("Loaded · 0 run · 0 act · – PR · – ON");
        // Below the folded pin shelf the queue remains reachable by scrolling.
        assert!(backend.find_text("Pin 8").is_none());

        let mut actions = Vec::new();
        for code in [KeyCode::End, KeyCode::Enter] {
            backend.run_with_events(EventBuilder::new().key_code(code).build(), |ctx| {
                draw(ctx, &view, &mut state, &mut actions);
            });
        }
        settle(&mut backend, &view, &mut state);
        backend.assert_contains("Fewer pins");
        backend.run_with_events(EventBuilder::new().key_code(KeyCode::End).build(), |ctx| {
            draw(ctx, &view, &mut state, &mut actions);
        });
        backend.assert_contains("Pin 8");
        backend.run_with_events(
            EventBuilder::new().key_code(KeyCode::Enter).build(),
            |ctx| {
                draw(ctx, &view, &mut state, &mut actions);
            },
        );
        assert!(
            matches!(actions.as_slice(), [Action::OpenSource(source)] if source == &view.rows[8].source),
            "keyboard can open the final pin"
        );
        actions.clear();
        for code in [KeyCode::Char('/'), KeyCode::Char('?')] {
            backend.run_with_events(EventBuilder::new().key_code(code).build(), |ctx| {
                draw(ctx, &view, &mut state, &mut actions);
            });
        }
        assert!(
            matches!(actions.as_slice(), [Action::Command(find), Action::Command(help)] if find == "switch" && help == "help")
        );
    }
}
