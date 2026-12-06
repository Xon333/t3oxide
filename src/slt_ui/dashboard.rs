//! Launcher overview and source-bound navigation for an unattached pane.

use super::{
    Action, Context, KeyCode, KeyModifiers, SurfaceState, choice_row_content, control, ui,
};
use crate::domain::local_schedule_time;
use time::{Date, OffsetDateTime};
use unicode_width::UnicodeWidthStr;

const WIDE: u32 = 76;
const GUTTER: u32 = 3;
const PREVIEW_ROWS: usize = 3;
const PIN_PAGE: usize = 6;
const MERGED_PREVIEW: usize = 6;
const FOCUS: &str = "launcher-dashboard";
const FOOTER: [(&str, &str, &str); 4] = [
    ("/ Find", "Find", "switch"),
    ("? Help", "?", "help"),
    ("F1 Actions", "Actions", "palette"),
    ("F3 Threads", "Threads", "browse"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    Hubs,
    Pins,
    Active,
    Attention,
    Reviews,
    AuthoredOpen,
    Failures,
    Merged,
    Schedules,
    PullRequests,
    Snoozed,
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
            Self::AuthoredOpen => "Open PRs",
            Self::Failures => "CI failures",
            Self::Merged => "Recently merged",
            Self::Schedules => "Schedules ON",
            Self::Snoozed => "Snoozed",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Hubs => "◆",
            Self::Pins => "⌖",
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
            Self::PullRequests
            | Self::Reviews
            | Self::AuthoredOpen
            | Self::Failures
            | Self::Merged => "PRs",
            Self::Schedules => "schedules",
            Self::Snoozed => "snoozed threads",
        }
    }
}

// A thread can appear in both a shelf and a live section.
type Target = (Section, Option<String>);

/// Retains the launcher selection and open shelves across metadata refreshes.
#[derive(Debug, Default)]
pub(super) struct State {
    selected: Option<Target>,
    expanded: [bool; Section::Merged as usize + 1],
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

#[derive(Clone, Copy, Default)]
enum DayRuns {
    #[default]
    Empty,
    One(time::Time),
    Several(usize),
}

impl DayRuns {
    fn label(self, wide_cell: bool) -> String {
        match self {
            Self::Empty => "0".into(),
            Self::One(at) if wide_cell => format!("{:02}:{:02}", at.hour(), at.minute()),
            Self::One(_) => "1".into(),
            Self::Several(count) => count.to_string(),
        }
    }
}

#[derive(Clone, Copy)]
enum Content<'a> {
    Heading,
    Bottom,
    Empty(&'a str),
    Queue(&'a ui::QueueRow),
    Week {
        snoozed_count: usize,
    },
    WeekDays(Date),
    WeekRuns(Option<[DayRuns; 7]>),
    Snoozed(usize),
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
            Content::Drawer { .. }
            | Content::Week { .. }
            | Content::WeekDays(_)
            | Content::WeekRuns(_)
            | Content::Snoozed(_)
            | Content::Overflow { .. } => Some((self.section, None)),
        }
    }

    fn snoozed_control(self) -> Option<Self> {
        let Content::Week { snoozed_count } = self.content else {
            return None;
        };
        Some(Self {
            section: Section::Snoozed,
            content: Content::Snoozed(snoozed_count),
        })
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
    preview_rows: usize,
) -> Vec<Entry<'a>> {
    if rows.is_empty() {
        return Vec::new();
    }
    let entry = |content| Entry { section, content };
    let mut entries = vec![entry(Content::Heading)];
    let preview = rows.len().min(match section {
        Section::Pins => super::PIN_PREVIEW,
        Section::Hubs if rows.len() == preview_rows + 1 => rows.len(),
        _ => preview_rows,
    });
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
    matches!(entry.content, Content::Week { .. })
        || (matches!(entry.content, Content::Heading)
            && !matches!(
                entry.section,
                Section::Reviews | Section::AuthoredOpen | Section::Failures
            ))
}

/// Closing rules occupy real layout rows so hit testing and scrolling use the same geometry.
fn frame_column(entries: Vec<Entry<'_>>, page: usize) -> Vec<Entry<'_>> {
    let panels = entries
        .iter()
        .filter(|entry| panel_heading(**entry))
        .count();
    let spare = page.saturating_sub(entries.len() + panels);
    let pad = panels > 0 && spare >= panels * 2;
    let airy = pad && spare >= entries.len() + panels * 2;
    let mut framed = Vec::new();
    let mut panel = None;
    for entry in entries {
        let heading = panel_heading(entry);
        if heading && let Some(section) = panel.replace(entry.section) {
            if pad {
                framed.push(Entry {
                    section,
                    content: Content::Empty(""),
                });
            }
            framed.push(Entry {
                section,
                content: Content::Bottom,
            });
        }
        framed.push(entry);
        if (heading && pad)
            || (airy && matches!(entry.content, Content::Thread(_) | Content::Queue(_)))
        {
            framed.push(Entry {
                section: entry.section,
                content: Content::Empty(""),
            });
        }
    }
    if let Some(section) = panel {
        if pad {
            framed.push(Entry {
                section,
                content: Content::Empty(""),
            });
        }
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
    week_rows: [Content<'a>; 3],
    page: usize,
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
    // Spend extra height on real queue rows before adding space inside the frames.
    let preview_rows = PREVIEW_ROWS + page.saturating_sub(24) / 5;
    let [hubs, mut pins, active, mut attention] = Section::ALL.map(|section| {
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
            preview_rows,
        )
    });
    if wide && pins.is_empty() {
        pins.extend(
            [
                Content::Heading,
                Content::Empty("Pin a thread to keep it here"),
            ]
            .map(|content| Entry {
                section: Section::Pins,
                content,
            }),
        );
    }
    if attention.is_empty() {
        attention.extend(
            [Content::Heading, Content::Empty(empty_queue)].map(|content| Entry {
                section: Section::Attention,
                content,
            }),
        );
    }
    if !queue.reviews.is_empty()
        || !queue.authored_open.is_empty()
        || !queue.failures.is_empty()
        || queue.authored_open_count.is_some()
        || queue.merged_total.is_some()
        || !queue.github_status.is_empty()
        || queue.review_count.is_some()
    {
        attention.push(Entry {
            section: Section::PullRequests,
            content: Content::Heading,
        });
        append_queue(
            &mut attention,
            Section::Reviews,
            queue.reviews.iter(),
            state,
            preview_rows,
        );
        append_queue(
            &mut attention,
            Section::AuthoredOpen,
            queue.authored_open.iter(),
            state,
            preview_rows,
        );
        if queue.authored_open_count == Some(0) {
            attention.push(Entry {
                section: Section::AuthoredOpen,
                content: Content::Empty("Open PRs (0)"),
            });
        }
        // Preserve the failure search when a failing PR lies outside the authored page.
        let other_failures = queue
            .failures
            .iter()
            .filter(|row| !queue.authored_open.iter().any(|open| open.key == row.key));
        append_queue(
            &mut attention,
            Section::Failures,
            other_failures,
            state,
            preview_rows,
        );
        if let Some(total) = queue.merged_total {
            let section = Section::Merged;
            attention.push(Entry {
                section,
                content: Content::Drawer {
                    count: queue.merged.len().min(MERGED_PREVIEW),
                    total,
                    open: state.merged_open,
                },
            });
            if state.merged_open {
                attention.extend(queue.merged.iter().take(MERGED_PREVIEW).map(|row| Entry {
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
    attention.extend(week_rows.map(|content| Entry {
        section: Section::Schedules,
        content,
    }));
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
        let left = frame_column(left.into_iter().flatten().collect(), page);
        let attention = frame_column(attention, page);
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
    rows: impl Iterator<Item = &'a ui::QueueRow>,
    state: &State,
    preview_rows: usize,
) {
    let rows: Vec<_> = rows.collect();
    if rows.is_empty() {
        return;
    }
    entries.push(Entry {
        section,
        content: Content::Heading,
    });
    let expanded = state.expanded[section as usize];
    let preview = rows.len().min(preview_rows);
    let queue_row = |row| Entry {
        section,
        content: Content::Queue(row),
    };
    entries.extend(rows[..preview].iter().copied().map(queue_row));
    if rows.len() > preview {
        entries.push(Entry {
            section,
            content: Content::Overflow {
                hidden: rows.len() - preview,
                expanded,
            },
        });
        if expanded {
            entries.extend(rows[preview..].iter().copied().map(queue_row));
        }
    }
}

fn week_runs(
    schedules: &[ui::ScheduleRow],
    now: OffsetDateTime,
    local_time: impl Fn(OffsetDateTime) -> OffsetDateTime,
) -> [DayRuns; 7] {
    let mut days = [DayRuns::Empty; 7];
    let today = local_time(now).date();
    for at in schedules
        .iter()
        .filter_map(|row| row.next_run_at)
        .filter(|&at| at >= now)
    {
        let at = local_time(at);
        let day = (at.date() - today).whole_days();
        if (0..7).contains(&day) {
            let cell = &mut days[day as usize];
            *cell = match *cell {
                DayRuns::Empty => DayRuns::One(at.time()),
                DayRuns::One(_) => DayRuns::Several(2),
                DayRuns::Several(n) => DayRuns::Several(n + 1),
            };
        }
    }
    days
}

fn week(queue: &ui::DashboardQueue, snoozed_count: usize, now: OffsetDateTime) -> [Content<'_>; 3] {
    let local_time = |at| local_schedule_time(at).unwrap_or(at);
    let counts = (queue.schedule_count.is_some() || !queue.schedules.is_empty())
        .then(|| week_runs(&queue.schedules, now, local_time));
    [
        Content::Week { snoozed_count },
        Content::WeekDays(local_time(now).date()),
        Content::WeekRuns(counts),
    ]
}

fn schedule_report(queue: &ui::DashboardQueue) -> String {
    let mut sections: Vec<_> = queue
        .schedules
        .iter()
        .map(|task| task.row.detail.as_str())
        .collect();
    if queue.schedules.is_empty() {
        sections.push(if queue.schedule_count == Some(0) {
            "No enabled schedules"
        } else {
            "No loaded schedules"
        });
    }
    if !queue.schedules_status.is_empty() {
        sections.push(&queue.schedules_status);
    }
    sections.join("\n\n")
}

fn snooze_countdown(remaining: time::Duration) -> String {
    let minutes = remaining.whole_minutes();
    match minutes {
        0 => "<1m".into(),
        1..60 => format!("{minutes}m"),
        60..1440 => format!("{}h", (minutes + 59) / 60),
        _ => format!("{}d", (minutes + 1439) / 1440),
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
    let content_width = width.saturating_sub(2 * inset).max(1);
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
    let now = OffsetDateTime::now_utc();
    let mut snoozed = Vec::new();
    for row in view.rows.iter() {
        if row.snooze_wake_at.is_some_and(|at| at > now) {
            snoozed.push(row);
        } else if row.hub {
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
    snoozed.sort_by_key(|row| (row.snooze_wake_at, row.key.as_str()));
    let lines = layout(
        &groups,
        wide,
        state,
        empty_queue,
        queue,
        week(queue, snoozed.len(), now),
        page,
    );
    let choices: Vec<_> = lines
        .iter()
        .enumerate()
        .flat_map(|(line, entries)| {
            entries.iter().enumerate().flat_map(move |(column, entry)| {
                let entry = entry.filter(|entry| {
                    entry.target().is_some()
                        && !matches!(entry.content, Content::WeekDays(_) | Content::WeekRuns(_))
                });
                [entry, entry.and_then(Entry::snoozed_control)]
                    .into_iter()
                    .flatten()
                    .map(move |entry| (line, column, entry))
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
                KeyCode::Left | KeyCode::Right => {
                    let (line, column, entry) = choices[selected];
                    if key.code == KeyCode::Right && matches!(entry.content, Content::Week { .. }) {
                        selected += 1;
                    } else if key.code == KeyCode::Left
                        && matches!(entry.content, Content::Snoozed(_))
                    {
                        selected -= 1;
                    } else if wide {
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
                                let selected = selected_entry.filter(|_| focused);
                                let pressed =
                                    draw_panel_row(ctx, *entry, cell_width, selected, wide);
                                for entry in [Some(*entry), entry.snoozed_control()]
                                    .into_iter()
                                    .flatten()
                                {
                                    if let Some(target) = entry.owned_target() {
                                        let hit = (y, column, target);
                                        if pressed.is_some_and(|item| item.section == entry.section)
                                            && !resized
                                            && state.painted.iter().any(|old| old == &hit)
                                        {
                                            clicked = Some(entry);
                                        }
                                        painted.push(hit);
                                    }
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
                Content::Week { .. } | Content::WeekDays(_) | Content::WeekRuns(_) => {
                    actions.push(Action::QueueDetail(
                        "Schedules ON".into(),
                        schedule_report(queue),
                    ));
                }
                Content::Thread(row) => actions.push(Action::OpenSource(row.source.clone())),
                Content::Queue(row) if row.pr.is_some() => actions.push(Action::PrDetail(
                    row.title.clone(),
                    row.detail.clone(),
                    row.key.clone(),
                )),
                Content::Queue(row) => {
                    actions.push(Action::QueueDetail(row.title.clone(), row.detail.clone()))
                }
                Content::Snoozed(_) => {
                    actions.push(Action::Snoozed(
                        snoozed
                            .iter()
                            .filter_map(|row| {
                                let remaining = row.snooze_wake_at? - now;
                                Some((
                                    row.source.clone(),
                                    format!("{} · {}", row.title, snooze_countdown(remaining)),
                                ))
                            })
                            .collect(),
                    ));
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
                    if let Some(first) = groups[Section::Pins as usize]
                        .get(super::PIN_PREVIEW + state.pin_page * PIN_PAGE)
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
    let online = view.environments.iter().filter(|env| env.online).count();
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
        let count = |n: Option<u64>| n.map_or_else(|| "–".into(), |n| n.to_string());
        let reviews = count(queue.review_count);
        let schedules = count(queue.schedule_count.map(|n| n as u64));
        let metrics = [
            (
                format!("{active} running"),
                format!("{active} run"),
                active > 0,
                theme.success,
            ),
            (
                format!("Needs you {requests}"),
                format!("{requests} act"),
                requests > 0,
                theme.warning,
            ),
            (
                format!("PRs waiting {reviews}"),
                format!("{reviews} PR"),
                queue.review_count.unwrap_or(0) > 0,
                theme.success,
            ),
            (
                format!("Schedules ON {schedules}"),
                format!("{schedules} ON"),
                queue.schedule_count.unwrap_or(0) > 0,
                theme.secondary,
            ),
        ];
        let full_width = metrics
            .iter()
            .map(|(label, ..)| label.width())
            .sum::<usize>()
            + 9;
        ctx.container().w(width).h(1).row(|ctx| {
            for (index, (full, short, active, color)) in metrics.into_iter().enumerate() {
                if index > 0 {
                    ctx.text(" · ").fg(theme.text_dim).dim();
                }
                let label = if full_width <= width as usize {
                    full
                } else {
                    short
                };
                let text = ctx.text(label).truncate();
                if active {
                    text.fg(color);
                } else {
                    text.fg(theme.text_dim).dim();
                }
            }
        });
    }
    if rows >= 3 {
        ctx.container().w(width).h(1).gap(2).row(|ctx| {
            let mut remaining = width as usize;
            if view.environments.is_empty() {
                ctx.text("No environments").dim().truncate();
            }
            for (index, env) in view.environments.iter().enumerate() {
                let others = view.environments.len() - index - 1;
                let suffix_reserve = if others > 0 { 4 } else { 0 };
                if remaining <= suffix_reserve + 2 {
                    ctx.text(format!("+{}", others + 1)).dim().truncate();
                    break;
                }
                let icon = &env.badge;
                let label = super::elide(
                    &env.label,
                    remaining.saturating_sub(suffix_reserve + icon.width() + 3),
                );
                let cells = icon.width() + label.width() + 3;
                ctx.container().w(cells as u32).gap(0).row(|ctx| {
                    ctx.text("[").fg(theme.border);
                    ctx.text(icon).fg(if env.online {
                        theme.success
                    } else {
                        theme.border
                    });
                    ctx.text(format!(" {label}"))
                        .fg(if env.online {
                            theme.text
                        } else {
                            theme.text_dim
                        })
                        .with_if(!env.online, |text| {
                            text.dim();
                        });
                    ctx.text("]").fg(theme.border);
                });
                remaining = remaining.saturating_sub(cells + 2);
            }
        });
    }
}

fn draw_panel_row<'a>(
    ctx: &mut Context,
    entry: Entry<'a>,
    width: u32,
    selection: Option<Entry<'_>>,
    framed: bool,
) -> Option<Entry<'a>> {
    let draw = |ctx: &mut Context, width: u32| {
        let selected =
            |entry: Entry<'_>| selection.is_some_and(|item| item.target() == entry.target());
        if let Some(moon) = entry.snoozed_control() {
            let moon_width = 9.min(width.saturating_sub(6));
            let mut pressed = None;
            ctx.container().w(width).h(1).row(|ctx| {
                if draw_entry(ctx, entry, width - moon_width, selected(entry)) {
                    pressed = Some(entry);
                }
                if moon_width > 0 && draw_entry(ctx, moon, moon_width, selected(moon)) {
                    pressed = Some(moon);
                }
            });
            pressed
        } else {
            draw_entry(ctx, entry, width, selected(entry)).then_some(entry)
        }
    };
    if !framed {
        return draw(ctx, width);
    }
    let border = ctx.theme().border;
    if matches!(entry.content, Content::Bottom) {
        ctx.text(format!(
            "╰{}╯",
            "─".repeat(width.saturating_sub(2) as usize)
        ))
        .fg(border)
        .w(width);
        return None;
    }
    let heading = panel_heading(entry);
    let mut pressed = None;
    ctx.container().w(width).h(1).row(|ctx| {
        ctx.text(if heading { "╭─ " } else { "│  " }).fg(border);
        pressed = draw(ctx, width.saturating_sub(5));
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
            if matches!(
                section,
                Section::Reviews | Section::AuthoredOpen | Section::Failures
            ) {
                ctx.text(format!("  {title}"))
                    .w(width)
                    .fg(if section == Section::AuthoredOpen {
                        theme.success
                    } else {
                        theme.secondary
                    })
                    .truncate();
                return false;
            }
            ctx.container().w(width).h(1).gap(1).row(|ctx| {
                ctx.text(section.icon()).fg(match section {
                    Section::Active => theme.success,
                    Section::Attention => theme.warning,
                    Section::Pins => theme.accent,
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
        Content::Week { .. } => choice_row_content(ctx, "launcher:week", width, selected, |ctx| {
            ctx.text("WEEK").bold().fg(theme.primary).truncate();
            if width >= 18 {
                ctx.text(" · next runs").fg(theme.text_dim);
            }
        }),
        Content::WeekDays(start) => {
            let weekdays = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
            let first = start.weekday().number_days_from_monday() as usize;
            let letters = if width >= 14 { 2 } else { 1 };
            draw_week_grid(
                ctx,
                "launcher:week:days",
                width,
                std::array::from_fn(|day| weekdays[(first + day) % 7][..letters].to_owned()),
                theme.text_dim,
            )
        }
        Content::WeekRuns(counts) => draw_week_grid(
            ctx,
            "launcher:week:runs",
            width,
            std::array::from_fn(|day| {
                counts.map_or_else(
                    || "–".to_owned(),
                    |counts| counts[day].label(width >= 7 * 5 + 6),
                )
            }),
            theme.secondary,
        ),
        Content::Snoozed(count) => super::choice_row(
            ctx,
            "launcher:snoozed",
            &format!("☾ {count}"),
            width,
            selected,
        ),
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
                if let Some(pr) = &row.pr {
                    draw_pr_row(ctx, entry.section, pr, &row.title, width.saturating_sub(2));
                    return;
                }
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
            choice_row_content(ctx, "queue:merged", width, selected, |ctx| {
                ctx.text(format!("{arrow} ")).fg(slt::Color::LightMagenta);
                ctx.text(format!("Recently merged ({count})"))
                    .grow(1)
                    .truncate();
            })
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
                if entry.section == Section::Attention {
                    let (icon, color) = match row.action_label.as_str() {
                        "Approval" => ("▣", theme.warning),
                        "Secret" => ("⚿", theme.accent),
                        "Child request" => ("↳", theme.secondary),
                        "Plan review" => ("≡", theme.secondary),
                        _ => ("◈", theme.primary),
                    };
                    ctx.text(format!("{icon} ")).fg(color);
                }
                ctx.text(&row.title).grow(1).truncate().fg(if selected {
                    theme.selected_fg
                } else {
                    theme.text
                });
                let active = entry.section == Section::Active;
                if active && width >= 16 && row.subagent_count > 0 {
                    let badge = format!("  ↳ {}", row.subagent_count);
                    ctx.text(&badge).w(badge.width() as u32).dim().truncate();
                }
                if (active || row.host_badge || entry.section == Section::Hubs)
                    && width >= 16
                    && !row.source.environment_badge.is_empty()
                {
                    let label = &row.source.environment_badge;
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

fn draw_week_grid(
    ctx: &mut Context,
    id: &str,
    width: u32,
    cells: [String; 7],
    color: slt::Color,
) -> bool {
    let theme = *ctx.theme();
    let separator = u32::from(width >= 20);
    let available = width - 6 * separator;
    ctx.group(id)
        .w(width)
        .h(1)
        .hover_bg(theme.surface_hover)
        .row(|ctx| {
            for (index, label) in cells.iter().enumerate() {
                let index = index as u32;
                if index > 0 && separator > 0 {
                    ctx.text("│").fg(theme.border);
                }
                let cells = available / 7 + u32::from(index < available % 7);
                if cells > 0 {
                    ctx.text(label).w(cells).fg(color).truncate();
                }
            }
        })
        .clicked
}

fn draw_pr_row(
    ctx: &mut Context,
    section: Section,
    pr: &ui::PullRequestRow,
    title: &str,
    width: u32,
) {
    use crate::github_queue::CiStatus;

    let theme = *ctx.theme();
    let marker_color = match section {
        Section::Reviews | Section::AuthoredOpen | Section::Failures => theme.success,
        Section::Merged => slt::Color::LightMagenta,
        _ => theme.secondary,
    };
    ctx.text("● ").w(2).fg(marker_color);
    let (ci, color) = match pr.ci {
        Some(CiStatus::Passed) => ("✓ ", theme.success),
        Some(CiStatus::Failed) => ("× ", theme.error),
        Some(CiStatus::Pending) => ("◷ ", theme.warning),
        Some(CiStatus::NoChecks) => ("— ", theme.text_dim),
        Some(CiStatus::Unknown) => ("· ", theme.text_dim),
        None => ("  ", theme.text_dim),
    };
    ctx.text(ci).w(2).fg(color);
    let number = format!("#{}", pr.number);
    let available = width.saturating_sub(4) as usize;
    let repo = pr.repository.rsplit('/').next().unwrap_or(&pr.repository);
    // Keep room for the title when a repository name is unusually long.
    let repo_width = (available / 2).saturating_sub(number.width() + 1);
    let identity = if repo_width > 1 {
        format!("{}{number}", super::elide(repo, repo_width))
    } else {
        number
    };
    let title_width = available.saturating_sub(identity.width() + 1);
    ctx.text(format!("{identity} "))
        .fg(theme.secondary)
        .truncate();
    if title_width > 0 {
        ctx.text(pr_title(title, title_width)).grow(1).truncate();
    }
}

fn pr_title(title: &str, width: usize) -> String {
    if title.width() <= width {
        return title.to_owned();
    }

    let mut result = String::new();
    let mut used = 0;
    for word in title.split_whitespace() {
        let separator = usize::from(!result.is_empty());
        let next = used + separator + word.width();
        if next + 1 > width {
            break;
        }
        if separator > 0 {
            result.push(' ');
        }
        result.push_str(word);
        used = next;
    }
    if result.is_empty() {
        return super::elide(title, width);
    }
    result.push('…');
    result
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
                environment_badge: if environment == "Remote" {
                    "\u{f17c}"
                } else {
                    "\u{f179}"
                }
                .into(),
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
    fn active_agent_shows_its_direct_subagent_count() {
        let view = ui::View {
            rows: vec![
                ui::ThreadView {
                    working: true,
                    subagent_count: 7,
                    ..thread("Desk", "root", "Active parent")
                },
                ui::ThreadView {
                    working: true,
                    ..thread("Desk", "solo", "Active without children")
                },
            ]
            .into(),
            ..Default::default()
        };
        let mut state = SurfaceState::new();
        let mut backend = TestBackend::new(100, 24);
        settle(&mut backend, &view, &mut state);
        backend.assert_contains("Active parent");
        backend.assert_contains("↳ 7");
        backend.assert_not_contains("↳ 0");
    }

    #[test]
    fn launcher_uses_two_columns_and_only_shows_project_threads_with_a_role() {
        let view = ui::View {
            environments: vec![
                ui::EnvironmentStatus {
                    label: "Desk".into(),
                    badge: "\u{f179}".into(),
                    online: true,
                },
                ui::EnvironmentStatus {
                    label: "Remote".into(),
                    badge: "\u{f17c}".into(),
                    online: false,
                },
            ],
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
        backend.assert_contains("\u{f179} Desk");
        backend.assert_contains("\u{f17c} Remote");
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
        backend.assert_contains("▣ Publish");
        let theme = backend.buffer();
        assert_eq!(theme.get(agent_x - 2, agent_y).symbol, "◉");
        let (env_x, env_y) = backend.find_text("Remote").expect("environment legend");
        assert!(env_y < agent_y);
        assert!(env_x > 0);
        let agent_badge: String = (agent_x..50)
            .map(|x| theme.get(x, agent_y).symbol.as_str())
            .collect();
        assert!(
            agent_badge.contains("\u{f17c}") && !agent_badge.contains("Remote"),
            "active row carries its own environment label"
        );
        assert!(backend.find_text("Old request").is_none());
        assert!(backend.find_text("Ordinary thread").is_none());

        let mut actions = Vec::new();
        for code in [
            KeyCode::Down,
            KeyCode::Enter,
            KeyCode::Home,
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
            agent_x == request_x && request_y > agent_y,
            "stacked activity"
        );
        backend.assert_contains("/ Find");
        backend.assert_contains("Actions");
        backend.assert_contains("Threads");
    }

    #[test]
    fn wide_launcher_uses_the_right_edge_and_metrics_do_not_open_cards() {
        let view = ui::View::default();
        for width in [96, 180] {
            let mut backend = TestBackend::new(width, 32);
            let mut state = SurfaceState::new();
            settle(&mut backend, &view, &mut state);
            let (_, header) = backend.find_text("WEEK").unwrap();
            assert_eq!(backend.buffer().get(width - 3, header).symbol, "╮");
            for label in ["0 running", "Needs you 0", "PRs waiting", "Schedules ON"] {
                let (x, y) = backend.find_text(label).unwrap();
                let mut actions = Vec::new();
                backend.run_with_events(EventBuilder::new().click(x, y).build(), |ctx| {
                    draw(ctx, &view, &mut state, &mut actions);
                });
                assert!(actions.is_empty(), "{label} is telemetry");
            }
        }
    }

    #[test]
    fn recent_merges_stay_in_pull_requests_on_wide_and_compact_launchers() {
        let queue_row = |title: &str| ui::QueueRow {
            key: title.into(),
            title: title.into(),
            meta: "fixture".into(),
            detail: title.into(),
            pr: None,
        };
        let view = ui::View::default();
        for width in [40, 100] {
            let mut state = SurfaceState::new();
            state.queue = ui::DashboardQueue {
                reviews: vec![queue_row("Review queue item")],
                authored_open: vec![queue_row("My open PR")],
                merged: vec![queue_row("Merged item")],
                schedules: vec![ui::ScheduleRow {
                    row: queue_row("Nightly check"),
                    next_run_at: Some(OffsetDateTime::now_utc() + time::Duration::hours(1)),
                }],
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
            assert_eq!(
                backend.buffer().get(x - 2, merge_y).style.fg,
                Some(slt::Color::LightMagenta)
            );
            let (_, schedule_y) = backend.find_text("WEEK").expect("schedule panel");
            assert!(
                needs_y < pr_y && pr_y < review_y && review_y < merge_y && merge_y < schedule_y
            );
            backend.assert_not_contains("Merged item");
            backend.run_with_events(EventBuilder::new().click(x, merge_y).build(), |ctx| {
                draw(ctx, &view, &mut state, &mut Vec::new());
            });
            settle(&mut backend, &view, &mut state);
            let (_, item_y) = backend.find_text("Merged item").expect("opened drawer");
            let (_, schedule_y) = backend.find_text("WEEK").expect("separate schedule panel");
            assert!(item_y < schedule_y);
        }
    }

    #[test]
    fn open_pr_rows_show_short_identity_and_ci_with_no_waiting_reviews() {
        use crate::github_queue::CiStatus;

        let pr = |number, title: &str, ci| {
            let key = format!("https://github.com/acme/app/pull/{number}");
            ui::QueueRow {
                detail: key.clone(),
                key,
                title: title.into(),
                meta: format!("acme/app#{number}"),
                pr: Some(ui::PullRequestRow {
                    number,
                    repository: "acme/app".into(),
                    ci: Some(ci),
                }),
            }
        };
        let view = ui::View::default();
        let long_title = "Fix bug Supercalifragilisticexpialidocious".to_owned() + &"x".repeat(60);
        for width in [40, 100] {
            let mut state = SurfaceState::new();
            state.queue = ui::DashboardQueue {
                authored_open: vec![
                    pr(8, &long_title, CiStatus::Failed),
                    pr(123, "Read docs", CiStatus::Passed),
                    pr(256, "No checks", CiStatus::NoChecks),
                ],
                review_count: Some(0),
                authored_open_count: Some(3),
                ..Default::default()
            };
            let mut backend = TestBackend::new(width, 18);
            settle(&mut backend, &view, &mut state);
            let (x, y) = backend.find_text("app#8").expect("short PR identity");
            let (next_x, next_y) = backend.find_text("app#123").expect("longer PR identity");
            assert_eq!(x, next_x);
            let (title_x, title_y) = backend.find_text("Fix bug…").expect("word-aware title");
            let (no_checks_x, no_checks_y) =
                backend.find_text("app#256").expect("third PR identity");
            let buffer = backend.buffer();
            let theme = slt::RunConfig::default().theme;
            assert_eq!(buffer.get(x - 4, y).symbol, "●");
            assert_eq!(buffer.get(x - 4, y).style.fg, Some(theme.success));
            assert_eq!(buffer.get(x - 2, y).symbol, "×");
            assert_eq!(buffer.get(x - 2, y).style.fg, Some(theme.error));
            assert_eq!(buffer.get(next_x - 2, next_y).symbol, "✓");
            assert_eq!(buffer.get(next_x - 2, next_y).style.fg, Some(theme.success));
            assert_eq!(buffer.get(no_checks_x - 2, no_checks_y).symbol, "—");
            backend.assert_not_contains("acme/app");

            let mut actions = Vec::new();
            backend.run_with_events(EventBuilder::new().click(title_x, title_y).build(), |ctx| {
                draw(ctx, &view, &mut state, &mut actions);
            });
            assert!(matches!(
                actions.as_slice(),
                [Action::PrDetail(title, detail, url)]
                    if url == detail && title == &long_title && detail == "https://github.com/acme/app/pull/8"
            ));
        }
    }

    #[test]
    fn pr_titles_keep_complete_words_within_the_terminal_width() {
        assert_eq!(pr_title("Fix delayed status", 13), "Fix delayed…");
        assert_eq!(pr_title("修正 delayed status", 11), "修正…");
        assert_eq!(pr_title("Fix status", 10), "Fix status");
        assert_eq!(pr_title("Unbreakable", 4), "Unb…");
    }

    #[test]
    fn expanded_merges_show_at_most_six_rows() {
        let state = State {
            merged_open: true,
            ..Default::default()
        };
        let queue = ui::DashboardQueue {
            merged: (1..=7)
                .map(|number| ui::QueueRow {
                    key: format!("https://github.com/acme/app/pull/{number}"),
                    title: format!("Merged PR {number}"),
                    meta: String::new(),
                    detail: String::new(),
                    pr: Some(ui::PullRequestRow {
                        number,
                        repository: "acme/app".into(),
                        ci: None,
                    }),
                })
                .collect(),
            merged_total: Some(7),
            ..Default::default()
        };
        for wide in [false, true] {
            let rows = layout(
                &Default::default(),
                wide,
                &state,
                "Empty",
                &queue,
                week(&queue, 0, OffsetDateTime::UNIX_EPOCH),
                16,
            );
            let visible: Vec<_> = rows
                .iter()
                .flatten()
                .flatten()
                .filter_map(|entry| match (entry.section, entry.content) {
                    (Section::Merged, Content::Queue(row)) => Some(row.key.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(visible.len(), 6);
            assert_eq!(visible[5], "https://github.com/acme/app/pull/6");
        }
    }

    fn schedule(title: &str, next_run_at: Option<OffsetDateTime>) -> ui::ScheduleRow {
        ui::ScheduleRow {
            next_run_at,
            row: ui::QueueRow {
                key: title.into(),
                title: title.into(),
                meta: String::new(),
                detail: title.into(),
                pr: None,
            },
        }
    }

    #[test]
    fn schedule_grid_counts_local_days_across_midnight_and_a_dst_change() {
        let parse =
            |at| OffsetDateTime::parse(at, &time::format_description::well_known::Rfc3339).unwrap();
        let change = parse("2026-03-29T01:00:00Z");
        let local_time = |at: OffsetDateTime| {
            let offset = time::UtcOffset::from_hms(if at < change { 1 } else { 2 }, 0, 0).unwrap();
            at.to_offset(offset)
        };
        let now = parse("2026-03-28T22:30:00Z");
        let queue = ui::DashboardQueue {
            schedules: [
                ("Already ran", Some("2026-03-28T22:00:00Z")),
                ("Today", Some("2026-03-28T22:45:00Z")),
                ("Before change", Some("2026-03-28T23:30:00Z")),
                ("After change", Some("2026-03-29T21:30:00Z")),
                ("Monday", Some("2026-03-29T22:15:00Z")),
                ("Last day", Some("2026-04-03T21:59:00Z")),
                ("Outside window", Some("2026-04-03T22:00:00Z")),
                ("Blocked", None),
            ]
            .into_iter()
            .map(|(title, at)| schedule(title, at.map(parse)))
            .collect(),
            ..Default::default()
        };
        assert_eq!(
            week_runs(&queue.schedules, now, local_time).map(|day| day.label(true)),
            ["23:45", "2", "00:15", "0", "0", "0", "23:59"]
        );
    }

    #[test]
    fn week_opens_the_full_schedule_report_by_click_and_keyboard() {
        let view = ui::View::default();
        for width in [40, 100] {
            let mut state = SurfaceState::new();
            let now = OffsetDateTime::now_utc();
            state.queue = ui::DashboardQueue {
                schedules: vec![
                    schedule("Upcoming run", Some(now + time::Duration::minutes(20))),
                    schedule("Later run", Some(now + time::Duration::days(10))),
                    schedule("Blocked run", None),
                ],
                schedule_count: Some(3),
                schedules_status: "Remote · schedules unsupported".into(),
                ..Default::default()
            };
            let mut backend = TestBackend::new(width, 24);
            settle(&mut backend, &view, &mut state);
            let (_, y) = backend.find_text("WEEK").expect("schedule grid");
            backend.assert_not_contains("Upcoming run");
            let (x, day_y) = backend.find_text("Mo").expect("Monday column");
            assert!(day_y > y);
            let mut actions = Vec::new();
            backend.run_with_events(EventBuilder::new().click(x, day_y).build(), |ctx| {
                draw(ctx, &view, &mut state, &mut actions);
            });
            backend.run_with_events(
                EventBuilder::new().key_code(KeyCode::Enter).build(),
                |ctx| {
                    draw(ctx, &view, &mut state, &mut actions);
                },
            );
            let expected =
                "Upcoming run\n\nLater run\n\nBlocked run\n\nRemote · schedules unsupported";
            assert!(
                matches!(actions.as_slice(), [Action::QueueDetail(clicked, click_text), Action::QueueDetail(keyed, key_text)]
                    if clicked == "Schedules ON" && keyed == clicked
                        && click_text == expected && key_text == expected),
                "{actions:?}"
            );
        }
    }

    #[test]
    fn week_and_snoozed_keep_separate_targets_for_mouse_and_keyboard() {
        let now = OffsetDateTime::now_utc();
        let wake = now + time::Duration::seconds(2_730);
        let sleeper = ui::ThreadView {
            snooze_wake_at: Some(wake),
            pinned: true,
            ..thread("Remote", "same", "Sleeping pin")
        };
        let ready = ui::ThreadView {
            pinned: true,
            ..thread("Desk", "same", "Ready pin")
        };
        let view = ui::View {
            rows: vec![sleeper.clone(), ready].into(),
            ..Default::default()
        };
        for width in [40, 100] {
            let mut state = SurfaceState::new();
            state.queue.schedules = vec![schedule("Upcoming run", Some(wake))];
            let mut backend = TestBackend::new(width, 24);
            settle(&mut backend, &view, &mut state);
            backend.assert_contains("Ready pin");
            backend.assert_not_contains("Sleeping pin");
            let (x, y) = backend.find_text("☾ 1").expect("moon control");
            let (week_x, week_y) = backend.find_text("WEEK").expect("schedule grid");
            assert!(x > week_x && y == week_y);
            let mut actions = Vec::new();
            for input in [
                EventBuilder::new().click(x, y),
                EventBuilder::new().key_code(KeyCode::Left),
                EventBuilder::new().key_code(KeyCode::Enter),
                EventBuilder::new().key_code(KeyCode::Right),
                EventBuilder::new().key_code(KeyCode::Enter),
            ] {
                backend.run_with_events(input.build(), |ctx| {
                    draw(ctx, &view, &mut state, &mut actions);
                });
            }
            assert!(
                matches!(actions.as_slice(),
                [Action::Snoozed(clicked), Action::QueueDetail(week, report), Action::Snoozed(keyed)]
                if week == "Schedules ON" && report == "Upcoming run"
                && [clicked, keyed].iter().all(|rows| rows.len() == 1
                    && rows[0].0 == sleeper.source && rows[0].1.starts_with("Sleeping pin · "))),
                "width {width}: {actions:?}"
            );
        }
        assert_eq!(snooze_countdown(time::Duration::seconds(2_730)), "45m");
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
        backend.assert_contains("Pin 0");
        backend.assert_contains("0 run · 0 act · – PR · – ON");
        // Below the folded pin shelf the queue remains reachable by scrolling.
        assert!(backend.find_text("Pin 8").is_none());

        let mut actions = Vec::new();
        for code in std::iter::repeat_n(KeyCode::Down, super::super::PIN_PREVIEW)
            .chain([KeyCode::Enter, KeyCode::Down])
        {
            backend.run_with_events(EventBuilder::new().key_code(code).build(), |ctx| {
                draw(ctx, &view, &mut state, &mut actions);
            });
        }
        backend.assert_contains("Fewer pins");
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
