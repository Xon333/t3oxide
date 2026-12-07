use super::{
    Action, CARD_RIGHT_PADDING, MESSAGE_INSET, MESSAGE_WIDTH, SurfaceState, TRANSCRIPT_INSET,
    pane_width,
};
use crate::{reports, ui};
use slt::{Border, BorderSides, Context, KeyCode, KeyModifiers};
use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};

/// Local transcript selection and expansion, scoped to the currently loaded page.
#[derive(Debug, Default)]
pub(super) struct CardState {
    source: String,
    selected: Option<String>,
    expanded: HashSet<String>,
    previous_groups: Vec<String>,
    previous_widths: Option<LayoutWidths>,
    last_position: Option<ReadingPosition>,
    restore: Option<(String, Anchor)>,
    min_content_height: u32,
}

#[derive(Clone, Copy, Debug)]
enum Anchor {
    Line(usize),
    CardRow { inner: usize, viewport_row: usize },
}

#[derive(Debug)]
struct ReadingPosition {
    key: String,
    inner: usize,
    top: usize,
    widths: LayoutWidths,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LayoutWidths {
    pane: u32,
    report: u32,
    prose: u32,
}

struct Row<'a> {
    message: &'a ui::MessageView,
    tools: &'a [ui::MessageView],
    group: String,
    expanded: bool,
    starts_turn: bool,
    turn_gap: bool,
}

impl Row<'_> {
    fn hidden(&self) -> &[ui::MessageView] {
        if self.expanded {
            &[]
        } else {
            self.tools.get(1..).unwrap_or_default()
        }
    }

    fn request_id(&self) -> Option<&str> {
        if !self.tools.is_empty() && !self.expanded {
            return None;
        }
        self.message.card.as_ref()?.request_id.as_deref()
    }

    fn header_group(&self) -> String {
        format!("{}.header", self.group)
    }

    fn toggle_group(&self) -> String {
        format!("{}.toggle", self.group)
    }

    fn review_group(&self) -> String {
        format!("{}.review", self.group)
    }

    fn is_reviewable_question(&self) -> bool {
        self.message.card.as_ref().is_some_and(|card| {
            card.kind == ui::CardKind::Request
                && card.title == "Question"
                && card.request_id.is_some()
        })
    }

    fn header_offset(&self) -> usize {
        usize::from(self.turn_gap)
            + usize::from(
                self.message
                    .card
                    .as_ref()
                    .is_some_and(|card| card.kind == ui::CardKind::Request),
            )
    }

    fn summary_link(&self) -> Option<&str> {
        let summary = self.message.card.as_ref()?.summary.trim();
        if !(summary.starts_with("https://") || summary.starts_with("http://"))
            || summary.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return None;
        }
        Some(summary)
    }

    fn can_toggle(&self) -> bool {
        if !self.tools.is_empty() {
            return true;
        }
        if self.message.card.is_none() || is_tool(self.message) || self.is_reviewable_question() {
            return false;
        }
        let link = self.summary_link();
        self.message
            .text
            .lines()
            .map(str::trim)
            .any(|line| !line.is_empty() && line != "…" && Some(line) != link)
    }
}

fn is_tool(message: &ui::MessageView) -> bool {
    message
        .card
        .as_ref()
        .is_some_and(|card| matches!(card.kind, ui::CardKind::Tool))
}

fn same_tool_run(first: &ui::NativeCard, other: &ui::MessageView) -> bool {
    other.card.as_ref().is_some_and(|card| {
        matches!(card.kind, ui::CardKind::Tool)
            && card.source == first.source
            && card.run == first.run
    })
}

fn transcript_rows<'a>(messages: &'a [ui::MessageView], cards: &CardState) -> Vec<Row<'a>> {
    let mut rows = Vec::with_capacity(messages.len());
    let mut last_role = None;
    let mut after_card = false;
    let mut remaining = messages;
    let mut tool_members = 0;
    while let Some((message, rest)) = remaining.split_first() {
        let card = message.card.as_ref();
        let mut tool_count = 0;
        if tool_members == 0
            && let Some(tool) = card.filter(|card| matches!(card.kind, ui::CardKind::Tool))
        {
            tool_members = rest
                .iter()
                .take_while(|row| same_tool_run(tool, row))
                .count()
                + 1;
            tool_count = tool_members;
        }
        let tools = &remaining[..tool_count];
        let expanded = (tool_members > 0 && tool_count == 0)
            || cards.expanded.contains(&message.key)
            || tools.iter().any(|tool| cards.expanded.contains(&tool.key));
        let hidden_count = if expanded {
            0
        } else {
            tool_count.saturating_sub(1)
        };
        let starts_turn = card.is_none() && last_role != Some(message.role.as_str());
        let turn_gap = last_role.is_some() && (starts_turn || after_card != card.is_some());
        if card.is_none() {
            last_role = Some(message.role.as_str());
        }
        after_card = card.is_some();

        // Geometry keys include the presentation that was actually measured.
        let mut shape = DefaultHasher::new();
        message.role.hash(&mut shape);
        message.time.hash(&mut shape);
        message.truncated.hash(&mut shape);
        message.streaming.hash(&mut shape);
        starts_turn.hash(&mut shape);
        turn_gap.hash(&mut shape);
        if let Some(card) = card {
            std::mem::discriminant(&card.kind).hash(&mut shape);
            card.title.hash(&mut shape);
            card.badge.hash(&mut shape);
            card.summary.hash(&mut shape);
        }
        message.review_label.hash(&mut shape);
        let request_id = card.and_then(|card| card.request_id.as_deref());
        let group = format!(
            "t3oxide.message:{:?}:{:?}:{request_id:?}:{tool_count}:{expanded}:{:x}",
            message.key,
            message_revision(message),
            shape.finish()
        );
        rows.push(Row {
            message,
            tools,
            group,
            expanded,
            starts_turn,
            turn_gap,
        });
        remaining = &rest[hidden_count..];
        tool_members = tool_members.saturating_sub(hidden_count + 1);
    }
    rows
}

/// Draw the conversation and emit intents for its exact native cards.
pub(super) fn draw_transcript(
    ctx: &mut Context,
    view: &ui::View,
    state: &mut SurfaceState,
    actions: &mut Vec<Action>,
) {
    if state.cards.source != state.active_key {
        state.cards = CardState {
            source: state.active_key.clone(),
            ..CardState::default()
        };
    }
    let width = pane_width(ctx.width(), state);
    let pane_inner_width = width.saturating_sub(TRANSCRIPT_INSET);
    let geometry = reports::Geometry {
        width: if super::rail_shown(ctx.width(), state) {
            MESSAGE_WIDTH
        } else {
            pane_inner_width.saturating_sub(MESSAGE_INSET).max(1)
        },
        prose_width: pane_inner_width
            .saturating_sub(MESSAGE_INSET)
            .clamp(1, MESSAGE_WIDTH),
        height: ctx.height().saturating_sub(14).max(3),
    };
    let widths = LayoutWidths {
        pane: width,
        report: geometry.width,
        prose: geometry.prose_width,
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
        state.cards.min_content_height = 0;
        state.transcript.offset = if view.follow {
            usize::MAX
        } else {
            view.transcript_scroll
        };
    }

    let keys: HashSet<_> = view
        .messages
        .iter()
        .map(|message| message.key.as_str())
        .collect();
    state
        .cards
        .expanded
        .retain(|key| keys.contains(key.as_str()));
    let mut rows = transcript_rows(&view.messages, &state.cards);
    let jump = state
        .transcript_jump
        .as_ref()
        .and_then(|(key, revision, inner)| {
            let row = rows.iter().find(|row| {
                std::iter::once(row.message)
                    .chain(row.hidden())
                    .any(|message| {
                        &message.key == key && message_revision(message).as_ref() == revision
                    })
            })?;
            Some((key.as_str(), *inner, row))
        });
    let jump_coordinate = jump
        .as_ref()
        .map(|(key, inner, _)| (*key, Anchor::Line(*inner)));
    if let Some((_, _, row)) = jump.as_ref()
        && row.can_toggle()
        && !row.expanded
    {
        state.cards.expanded.insert(row.message.key.clone());
        rows = transcript_rows(&view.messages, &state.cards);
    }
    if let Some(key) = &state.cards.selected
        && !rows
            .iter()
            .any(|row| &row.message.key == key && row.message.card.is_some())
    {
        state.cards.selected = None;
    }
    if !view.follow
        && state.cards.restore.is_none()
        && let Some(position) = &state.cards.last_position
        && position.widths != widths
        && position.top == view.transcript_scroll
    {
        state.cards.restore = Some((position.key.clone(), Anchor::Line(position.inner)));
    }
    if state.transcript_jump.is_some() || view.follow {
        state.cards.restore = None;
        state.cards.min_content_height = 0;
    }

    let group = format!("t3oxide.transcript:{}", state.active_key);
    let measured = ctx.measured_layout_rect(&group);
    let same_widths = state.cards.previous_widths == Some(widths)
        && measured.is_some_and(|rect| rect.width == width);
    let settled = same_widths
        && state
            .cards
            .previous_groups
            .iter()
            .map(String::as_str)
            .eq(rows.iter().map(|row| row.group.as_str()));
    let items = measured
        .filter(|_| settled)
        .and_then(|viewport| measured_items(ctx, &rows, viewport));
    let coordinate = jump_coordinate.or_else(|| {
        state
            .cards
            .restore
            .as_ref()
            .map(|(key, inner)| (key.as_str(), *inner))
    });
    let target = coordinate.and_then(|(key, anchor)| {
        let (_, start, height) = items.as_ref()?.iter().find(|(id, _, _)| id == key)?;
        Some(match anchor {
            Anchor::Line(inner) => start.saturating_add(inner.min(height.saturating_sub(1))),
            Anchor::CardRow {
                inner,
                viewport_row,
            } => start.saturating_add(inner).saturating_sub(viewport_row),
        })
    });

    let reflowing = coordinate.is_some();
    let mut jumped = false;
    let mut keyboard_scrolled = false;
    let mut keyboard_down = false;
    let mut card_input = None;
    let before_binding = state.transcript.offset;
    let wheel = (!ctx.is_disabled() && state.controller_scroll.is_some())
        .then(|| {
            let rect = measured?;
            ctx.events().find_map(|event| match event {
                slt::Event::Mouse(mouse)
                    if matches!(
                        mouse.kind,
                        slt::MouseKind::ScrollDown | slt::MouseKind::ScrollUp
                    ) && rect.contains(mouse.x, mouse.y) =>
                {
                    Some(matches!(mouse.kind, slt::MouseKind::ScrollDown))
                }
                _ => None,
            })
        })
        .flatten();
    let wheel_down = wheel == Some(true);
    let down_origin = if wheel_down {
        Some(before_binding)
    } else {
        state.pending_transcript_down.take()
    };
    if wheel.is_some() {
        state.cards.min_content_height = 0;
    }
    state.transcript.anchor = state.cards.restore.is_none();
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
            state.cards.min_content_height = 0;
            keyboard_down = matches!(code, KeyCode::Down | KeyCode::PageDown);
            state.transcript.stick_to_bottom = false;
            ctx.consume_event(index);
            ctx.request_frame();
        }

        if settled
            && items.is_some()
            && state.controller_scroll.is_some()
            && state.transcript_jump.is_none()
            && state.cards.restore.is_none()
            && !ctx.is_disabled()
            && !keyboard_scrolled
            && wheel.is_none()
        {
            card_input = card_input_for_frame(ctx, &rows, &mut state.cards, focused);
        }

        let mut viewport = ctx.scrollable(&mut state.transcript);
        // Bind before overriding SLT's accepted offset.
        if let Some(target) = target
            && state.transcript.viewport_height() > 0
        {
            state.transcript.offset = target.min(state.transcript.max_offset());
            viewport = viewport.scroll_offset(state.transcript.offset as u32);
            jumped = state.transcript_jump.is_some();
            state.cards.restore = None;
        } else if items.is_some() && state.cards.restore.is_some() && target.is_none() {
            state.cards.restore = None;
        } else if let Some((row, CardIntent::Navigate)) = card_input
            && let Some((_, start, _)) = items
                .as_ref()
                .and_then(|items| items.iter().find(|(key, _, _)| key == &row.message.key))
        {
            let top = state.transcript.offset;
            let visible = state.transcript.viewport_height() as usize;
            let header = start + row.header_offset();
            if header < top || header >= top.saturating_add(visible) {
                state.cards.min_content_height = 0;
                state.transcript.set_offset(header);
                viewport = viewport.scroll_offset(state.transcript.offset as u32);
                keyboard_scrolled = true;
            }
        }

        // Preserve measured row heights for offscreen items. Two viewports
        // of overscan cover wheel and page keys while SLT binds the new offset.
        let visible = state.transcript.viewport_height() as usize;
        let offset = state.transcript.offset.min(state.transcript.max_offset());
        let head = offset.saturating_sub(visible.saturating_mul(2));
        let tail = offset.saturating_add(visible.saturating_mul(3));
        let may_skip = same_widths && visible > 0 && !reflowing;
        let viewport = viewport
            .grow(1)
            .border(Border::Single)
            .border_sides(BorderSides {
                top: true,
                ..BorderSides::none()
            })
            .px(TRANSCRIPT_INSET / 2);
        viewport.col(|ctx| {
            ctx.container()
                .min_h(state.cards.min_content_height)
                .col(|ctx| {
                    for row in &rows {
                        if may_skip
                            && let Some(viewport) = measured
                            && let Some(rect) = ctx.measured_layout_rect(&row.group)
                        {
                            let top = rect.y.saturating_sub(viewport.y + 1) as usize;
                            if top.saturating_add(rect.height as usize) <= head || top >= tail {
                                ctx.group(&row.group).h(rect.height).col(|_| {});
                                continue;
                            }
                        }
                        ctx.group(&row.group).col(|ctx| {
                            if row.turn_gap {
                                ctx.text(" ");
                            }
                            if let Some(card) = &row.message.card {
                                let selected = focused
                                    && state.cards.selected.as_ref() == Some(&row.message.key);
                                draw_card(ctx, row, card, geometry, selected);
                            } else {
                                draw_message(
                                    ctx,
                                    row.message,
                                    row.starts_turn,
                                    state,
                                    geometry,
                                    pane_inner_width,
                                );
                            }
                            if let Some(label) = row.message.review_label
                                && ctx.button(label).clicked
                            {
                                actions.push(Action::TranscriptReview(row.message.key.clone()));
                            }
                        });
                    }
                });
        });
    });

    if let (Some(items), Some(rect)) = (items, measured)
        && state.transcript.viewport_height() > 0
    {
        let top = state.transcript.offset;
        let max = state.transcript.max_offset();
        let mut follow = !jumped
            && state.transcript_jump.is_none()
            && top == max
            && (view.follow && !keyboard_scrolled
                || keyboard_down && top > before_binding
                || down_origin.is_some_and(|origin| top > origin));
        let layout = ui::TranscriptLayout {
            items,
            top,
            follow,
            #[cfg(test)]
            visible: state.transcript.viewport_height() as usize,
            max,
            width: u16::try_from(rect.width.saturating_sub(TRANSCRIPT_INSET)).unwrap_or(u16::MAX),
        };
        state.cards.last_position = layout.item_at(top).map(|(key, inner)| ReadingPosition {
            key: key.to_owned(),
            inner,
            top,
            widths,
        });
        if let Some((row, intent)) = card_input {
            match intent {
                CardIntent::Select | CardIntent::Navigate => {}
                CardIntent::Toggle => {
                    if row.expanded {
                        state.cards.expanded.remove(&row.message.key);
                        for tool in row.tools {
                            state.cards.expanded.remove(&tool.key);
                        }
                    } else {
                        state.cards.expanded.insert(row.message.key.clone());
                    }
                    if let Some(start) = layout.item_offset(&row.message.key) {
                        let inner = row.header_offset();
                        let viewport_row = (start + inner).saturating_sub(top);
                        state.cards.restore = Some((
                            row.message.key.clone(),
                            Anchor::CardRow {
                                inner,
                                viewport_row,
                            },
                        ));
                        // Keep the offset available when a fold removes rows at the end.
                        state.cards.min_content_height =
                            (top as u32).saturating_add(state.transcript.viewport_height());
                    }
                    follow = false;
                }
                CardIntent::Review => {
                    if let Some(id) = row.request_id() {
                        actions.push(Action::ReviewRequest(id.to_owned()));
                    }
                }
            }
        }
        state.pending_transcript_down = if wheel_down && top == before_binding {
            Some(before_binding)
        } else {
            None
        };
        // Feedback uses SLT's accepted state. The controller can carry it to the next frame.
        state.controller_scroll = Some((top, follow));
        state.transcript_layout = Some(ui::TranscriptLayout { follow, ..layout });
        if jumped {
            state.transcript_jump = None;
            ctx.request_frame();
        }
    } else {
        state.pending_transcript_down = down_origin;
        // A collapsed transcript cannot supply scroll feedback until resize.
        // SLT's follow-up frame handles the first layout in that case.
        if measured.is_none_or(|rect| rect.height > 1) {
            ctx.request_frame();
        }
    }
    state.cards.previous_widths = Some(widths);
    state.cards.previous_groups = rows.into_iter().map(|row| row.group).collect();
}

fn measured_items(
    ctx: &Context,
    rows: &[Row<'_>],
    viewport: slt::Rect,
) -> Option<Vec<(String, usize, usize)>> {
    let mut items = Vec::new();
    for row in rows {
        let rect = ctx.measured_layout_rect(&row.group)?;
        let top = rect.y.saturating_sub(viewport.y + 1) as usize;
        let height = rect.height as usize;
        for message in std::iter::once(row.message).chain(row.hidden()) {
            items.push((message.key.clone(), top, height));
        }
    }
    Some(items)
}

#[derive(Clone, Copy)]
enum CardIntent {
    Select,
    Navigate,
    Toggle,
    Review,
}

fn card_input_for_frame<'a, 'b>(
    ctx: &mut Context,
    rows: &'a [Row<'b>],
    cards: &mut CardState,
    focused: bool,
) -> Option<(&'a Row<'b>, CardIntent)> {
    let mouse = ctx.events().find_map(|event| match event {
        slt::Event::Mouse(mouse)
            if mouse.kind == slt::MouseKind::Down(slt::MouseButton::Left)
                && mouse.modifiers == KeyModifiers::NONE
                && !ctx
                    .measured_rect(super::COMPLETION_PANEL)
                    .is_some_and(|rect| rect.contains(mouse.x, mouse.y)) =>
        {
            Some((mouse.x, mouse.y))
        }
        _ => None,
    });
    let pointer = mouse.and_then(|(x, y)| {
        rows.iter()
            .filter(|row| row.message.card.is_some())
            .find_map(|row| {
                let hit = |name: &str| {
                    ctx.measured_rect(name)
                        .is_some_and(|rect| rect.contains(x, y))
                };
                let intent = if row.request_id().is_some() && hit(&row.review_group()) {
                    CardIntent::Review
                } else if row.can_toggle() && hit(&row.toggle_group()) {
                    CardIntent::Toggle
                } else if hit(&row.header_group()) {
                    CardIntent::Select
                } else {
                    return None;
                };
                Some((row, intent))
            })
    });
    let keyboard = || {
        let cards_on_page = rows.iter().filter(|row| row.message.card.is_some());
        let selected = cards_on_page
            .clone()
            .find(|row| cards.selected.as_ref() == Some(&row.message.key));
        let visible = |row: &&Row<'_>| ctx.measured_rect(&row.header_group()).is_some();
        let selected_visible = selected.filter(visible);
        ctx.key_presses_when(focused)
            .filter(|(_, key)| key.modifiers == KeyModifiers::NONE)
            .find_map(|(index, key)| {
                let (row, intent) = match key.code {
                    KeyCode::Char('[') | KeyCode::Left => {
                        let row = cards_on_page
                            .clone()
                            .take_while(|row| {
                                selected
                                    .is_none_or(|current| row.message.key != current.message.key)
                            })
                            .last()?;
                        (row, CardIntent::Navigate)
                    }
                    KeyCode::Char(']') | KeyCode::Right => {
                        let mut next = cards_on_page.clone();
                        let row = if let Some(current) = selected {
                            next.find(|row| row.message.key == current.message.key)?;
                            next.next()?
                        } else {
                            next.clone().find(visible).or_else(|| next.next())?
                        };
                        (row, CardIntent::Navigate)
                    }
                    KeyCode::Char('e') => (
                        selected_visible.filter(|row| row.can_toggle())?,
                        CardIntent::Toggle,
                    ),
                    KeyCode::Char('r') => (
                        selected_visible.filter(|row| row.request_id().is_some())?,
                        CardIntent::Review,
                    ),
                    KeyCode::Enter => {
                        let row = selected_visible?;
                        let intent = if row.tools.is_empty() && row.request_id().is_some() {
                            CardIntent::Review
                        } else if row.can_toggle() {
                            CardIntent::Toggle
                        } else {
                            return None;
                        };
                        (row, intent)
                    }
                    _ => return None,
                };
                Some((index, row, intent))
            })
    };
    let (row, intent) = if let Some((row, intent)) = pointer {
        ctx.focus_by_name("transcript");
        (row, intent)
    } else {
        let (index, row, intent) = keyboard()?;
        ctx.consume_event(index);
        (row, intent)
    };
    cards.selected = Some(row.message.key.clone());
    ctx.request_frame();
    Some((row, intent))
}

fn draw_card(
    ctx: &mut Context,
    row: &Row<'_>,
    card: &ui::NativeCard,
    geometry: reports::Geometry,
    selected: bool,
) {
    let theme = *ctx.theme();
    let kind = match card.kind {
        ui::CardKind::Tool => "Tool",
        ui::CardKind::Delegate => "Delegate",
        ui::CardKind::Request => "Request",
        ui::CardKind::Rollover => "Rollover",
        ui::CardKind::PullRequest => "Pull request",
        ui::CardKind::Diff => "Diff",
    };
    let mut title = if !row.tools.is_empty() {
        format!("{} ⚒", row.tools.len())
    } else {
        kind.to_owned()
    };
    let collapsed_tools = !row.tools.is_empty() && !row.expanded;
    let text = if collapsed_tools && !card.summary.is_empty() {
        &card.summary
    } else {
        &card.title
    };
    if !text.is_empty() && text != kind {
        title.push_str(" · ");
        title.push_str(text);
    }
    if collapsed_tools && !card.badge.is_empty() {
        title.push_str(" · ");
        title.push_str(&card.badge);
    }
    let color = match card.kind {
        ui::CardKind::Request if card.request_id.is_some() => theme.warning,
        _ if selected => theme.primary,
        ui::CardKind::Delegate => theme.accent,
        ui::CardKind::Rollover | ui::CardKind::PullRequest => theme.secondary,
        _ => theme.border,
    };
    let sides = if card.kind == ui::CardKind::Request {
        BorderSides::all()
    } else {
        BorderSides::vertical()
    };
    let card_width = if card.kind == ui::CardKind::Diff {
        geometry.width
    } else {
        geometry.prose_width
    };
    let inner_width = card_width.saturating_sub(1).max(1);
    ctx.container()
        .w(card_width + MESSAGE_INSET)
        .border(Border::Rounded)
        .border_sides(sides)
        .border_fg(color)
        .pl(1)
        .col(|ctx| {
            let mut header = ctx.group(&row.header_group()).gap(1).h(1);
            if selected {
                header = header.content_bg(theme.selected_bg);
            }
            header.row(|ctx| {
                let heading = ctx.text(title).truncate().grow(1);
                if collapsed_tools {
                    heading.fg(theme.text_dim).dim();
                } else {
                    heading.bold();
                }
                if row.can_toggle() {
                    let label = match (selected, row.expanded) {
                        (true, true) => "e Fold ▾",
                        (true, false) => "e Expand ▸",
                        (false, true) => "▾",
                        (false, false) => "▸",
                    };
                    ctx.group(&row.toggle_group()).row(|ctx| {
                        ctx.text(label).fg(theme.primary).truncate();
                    });
                }
                if row.request_id().is_some() {
                    ctx.group(&row.review_group()).row(|ctx| {
                        ctx.text(if selected { "Enter Review" } else { "Review" })
                            .fg(theme.primary)
                            .truncate();
                    });
                }
            });
            if !collapsed_tools && !card.badge.is_empty() {
                ctx.text(&card.badge)
                    .fg(theme.accent)
                    .w(inner_width)
                    .truncate();
            }
            if !collapsed_tools && !row.expanded && !card.summary.is_empty() {
                let summary = if let Some(url) = row.summary_link() {
                    ctx.link(super::elide(url, inner_width as usize), url)
                        .fg(theme.secondary)
                } else {
                    ctx.text(&card.summary)
                }
                .w(inner_width);
                if row.is_reviewable_question() {
                    summary.fg(theme.text).wrap();
                } else {
                    summary.dim().truncate();
                }
            }
            if row.expanded && !row.message.text.is_empty() {
                ctx.text(row.message.text.as_ref()).w(inner_width).wrap();
            }
            if row.message.truncated && (row.tools.is_empty() || row.expanded) {
                ctx.text("…").dim();
            }
        });
}

pub(super) fn draw_message(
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
        geometry.prose_width = geometry.prose_width.min(geometry.width);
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
        state.reports.draw(
            ctx,
            &message.key,
            &revision,
            &message.text,
            geometry,
            &message.links,
        );
        if message.truncated {
            ctx.text("…").dim();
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

#[cfg(test)]
mod tests {
    use super::*;
    use slt::{Event, EventBuilder, TestBackend};

    fn card(
        key: &str,
        kind: ui::CardKind,
        source: &str,
        run: &str,
        request_id: Option<&str>,
    ) -> ui::MessageView {
        ui::MessageView {
            key: key.into(),
            text: format!("{key} full body").into(),
            card: Some(ui::NativeCard {
                kind,
                title: key.into(),
                badge: "running".into(),
                summary: format!("{key} short summary"),
                source: source.into(),
                run: run.into(),
                request_id: request_id.map(str::to_owned),
            }),
            ..ui::MessageView::default()
        }
    }

    struct Transcript {
        backend: TestBackend,
        state: SurfaceState,
        view: ui::View,
    }

    impl Transcript {
        fn new(messages: Vec<ui::MessageView>) -> Self {
            let mut transcript = Self {
                backend: TestBackend::new(56, 20),
                state: SurfaceState {
                    active_key: "env/thread".into(),
                    ..SurfaceState::new()
                },
                view: ui::View {
                    messages: messages.into(),
                    ..ui::View::default()
                },
            };
            transcript.settle();
            transcript
        }

        fn frame(&mut self, events: Vec<Event>, disabled: bool) -> Vec<Action> {
            let mut actions = Vec::new();
            self.state.transcript_layout = None;
            self.backend.run_with_events(events, |ctx| {
                ctx.disabled(disabled, |ctx| {
                    let (width, height) = (ctx.width(), ctx.height());
                    ctx.container().w(width).h(height).col(|ctx| {
                        draw_transcript(ctx, &self.view, &mut self.state, &mut actions);
                    });
                    ctx.focus_by_name("transcript");
                });
            });
            if let Some(layout) = &self.state.transcript_layout {
                self.view.transcript_scroll = layout.top;
                self.view.follow = layout.follow;
            }
            actions
        }

        fn settle(&mut self) {
            for _ in 0..3 {
                self.frame(Vec::new(), false);
            }
        }

        fn key(&mut self, code: KeyCode) -> Vec<Action> {
            self.frame(EventBuilder::new().key_code(code).build(), false)
        }

        fn layout(&self) -> &ui::TranscriptLayout {
            self.state
                .transcript_layout
                .as_ref()
                .expect("settled transcript is measured")
        }
    }

    #[test]
    fn folds_only_consecutive_tools_with_the_same_source_and_run() {
        let messages = [
            card("one", ui::CardKind::Tool, "parent", "run", None),
            card("two", ui::CardKind::Tool, "parent", "run", None),
            card("three", ui::CardKind::Tool, "child", "run", None),
            card("four", ui::CardKind::Tool, "child", "next", None),
            card("five", ui::CardKind::Delegate, "child", "next", None),
            card("six", ui::CardKind::Tool, "child", "next", None),
        ];
        let rows = transcript_rows(&messages, &CardState::default());
        let keys: Vec<_> = rows.iter().map(|row| row.message.key.as_str()).collect();
        assert_eq!(keys, ["one", "three", "four", "five", "six"]);
        assert_eq!(rows[0].hidden()[0].key, "two");
    }

    #[test]
    fn keyboard_and_pointer_expand_the_same_tool_group() {
        let mut transcript = Transcript::new(vec![
            card("first", ui::CardKind::Tool, "source", "run", None),
            card("second", ui::CardKind::Tool, "source", "run", None),
        ]);
        transcript.backend.assert_not_contains("Cards · Enter/e");
        transcript.backend.assert_contains("2 ⚒");
        transcript.backend.assert_contains("first short summary");
        transcript.backend.assert_not_contains("second full body");
        assert_eq!(
            transcript.layout().items[0].2,
            1,
            "collapsed groups occupy one row"
        );
        assert_eq!(
            transcript.layout().item_offset("first"),
            transcript.layout().item_offset("second"),
            "loaded search can find folded members"
        );

        transcript.key(KeyCode::Right);
        transcript.key(KeyCode::Enter);
        transcript.settle();
        transcript.backend.assert_contains("first full body");
        transcript.backend.assert_contains("second full body");
        assert_ne!(
            transcript.layout().item_offset("first"),
            transcript.layout().item_offset("second")
        );

        let (x, y) = transcript
            .backend
            .find_text("▾")
            .expect("visible fold control");
        transcript.frame(EventBuilder::new().click(x, y).build(), false);
        transcript.settle();
        transcript.backend.assert_contains("2 ⚒");
        transcript.backend.assert_not_contains("second full body");
    }

    #[test]
    fn expand_and_fold_keep_the_clicked_header_on_its_viewport_row() {
        let messages = (0..5).map(|index| ui::MessageView {
            key: format!("agent-{index}"),
            role: "Agent".into(),
            text: "One\nTwo\nThree\nFour".into(),
            ..ui::MessageView::default()
        });
        let mut detail = card("detail", ui::CardKind::Delegate, "source", "run", None);
        detail.text = "One\n".repeat(12).into();
        let mut transcript = Transcript::new(messages.chain([detail]).collect());
        transcript.view.transcript_scroll = transcript.layout().max;
        transcript.settle();

        let (x, y) = transcript.backend.find_text("▸").expect("visible expand");
        transcript.frame(EventBuilder::new().click(x, y).build(), false);
        transcript.settle();
        let (x, fold_y) = transcript.backend.find_text("▾").expect("visible fold");
        assert_eq!(fold_y, y, "expansion keeps the header under the pointer");

        // Follow the expanded card down, then fold while its header is still visible.
        transcript.view.transcript_scroll = transcript.layout().max;
        transcript.settle();
        let (_, fold_y) = transcript.backend.find_text("▾").expect("header near top");
        transcript.frame(EventBuilder::new().click(x, fold_y).build(), false);
        transcript.settle();
        let (_, expand_y) = transcript.backend.find_text("▸").expect("visible expand");
        assert_eq!(
            expand_y, fold_y,
            "folding preserves the row even at the end"
        );
    }

    #[test]
    fn live_question_card_shows_its_prompt_and_only_the_review_action() {
        let mut question = card(
            "question",
            ui::CardKind::Request,
            "source",
            "run",
            Some("req"),
        );
        let card = question.card.as_mut().expect("question card");
        card.title = "Question".into();
        card.summary = "Run the TinyCast checks?".into();
        let transcript = Transcript::new(vec![question]);
        transcript
            .backend
            .assert_contains("Run the TinyCast checks?");
        transcript.backend.assert_contains("Review");
        transcript.backend.assert_not_contains("▸");
        transcript.backend.assert_not_contains("Details");
    }

    #[test]
    fn a_jump_opens_the_exact_folded_member_after_layout_invalidation() {
        let mut messages = vec![
            card("first", ui::CardKind::Tool, "source", "run", None),
            card("second", ui::CardKind::Tool, "source", "run", None),
        ];
        messages.extend((0..10).map(|index| ui::MessageView {
            key: format!("agent-{index}"),
            role: "Agent".into(),
            text: "One\nTwo\nThree\nFour\nFive\nSix".into(),
            revision: format!("agent-{index}").into(),
            ..ui::MessageView::default()
        }));
        let mut transcript = Transcript::new(messages);
        let member = &transcript.view.messages[1];
        transcript.state.transcript_jump = Some((
            member.key.clone(),
            reports::content_revision(&member.text),
            0,
        ));

        transcript.frame(EventBuilder::new().resize(48, 14).build(), false);
        assert!(
            transcript.state.transcript_jump.is_some(),
            "wait for fresh geometry"
        );
        transcript.settle();
        assert!(transcript.state.transcript_jump.is_none());
        assert_eq!(
            Some(transcript.layout().top),
            transcript.layout().item_offset("second")
        );
        transcript.backend.assert_contains("second full body");
    }

    #[test]
    fn width_reflow_keeps_the_measured_reading_position() {
        let mut backend = super::super::tests::ResizableBackend::new(72, 12);
        let mut state = SurfaceState::new();
        let mut view = ui::View {
            messages: (0..12).map(|index| ui::MessageView {
                key: format!("agent-{index}"),
                role: "Agent".into(),
                text: "A paragraph with words that wrap across several lines at narrow terminal widths. ".repeat(3).into(),
                ..ui::MessageView::default()
            }).collect(),
            ..ui::View::default()
        };
        let mut render = |events, requested: Option<usize>| {
            if let Some(top) = requested {
                view.transcript_scroll = top;
            }
            state.transcript_layout = None;
            backend.run_with_events(events, |ctx| {
                let (width, height) = (ctx.width(), ctx.height());
                ctx.container().w(width).h(height).col(|ctx| {
                    draw_transcript(ctx, &view, &mut state, &mut Vec::new());
                });
            });
            if let Some(layout) = &state.transcript_layout {
                view.transcript_scroll = layout.top;
                view.follow = layout.follow;
            }
            state.transcript_layout.clone()
        };
        for _ in 0..2 {
            render(Vec::new(), None);
        }
        let wide = render(Vec::new(), None).expect("measurement at 72 columns");
        let wide_offset = wide.item_offset("agent-3").expect("wide anchor") + 1;
        render(Vec::new(), Some(wide_offset));
        render(EventBuilder::new().resize(40, 12).build(), None);
        render(Vec::new(), None);
        let narrow = render(Vec::new(), None).expect("measurement at 40 columns");
        assert_ne!(wide.width, narrow.width, "physical width changed");
        assert_ne!(wide_offset, narrow.top, "wrapping moved the reading anchor");
        assert_eq!(narrow.item_at(narrow.top), Some(("agent-3", 1)));
    }

    #[test]
    fn exact_request_review_requires_visible_current_input() {
        let mut transcript = Transcript::new(vec![
            card("expired", ui::CardKind::Request, "source", "run", None),
            card(
                "pending",
                ui::CardKind::Request,
                "source",
                "run",
                Some("request-42"),
            ),
        ]);
        transcript.key(KeyCode::Right);
        assert!(
            transcript.key(KeyCode::Enter).is_empty(),
            "inactive card opens locally"
        );
        transcript.settle();
        transcript.key(KeyCode::Right);
        let enter = || EventBuilder::new().key_code(KeyCode::Enter).build();
        assert!(
            transcript.frame(enter(), true).is_empty(),
            "overlay owns Enter"
        );
        transcript.settle();
        assert!(matches!(
            transcript.frame(enter(), false).as_slice(),
            [Action::ReviewRequest(id)] if id == "request-42"
        ));
        let (x, y) = transcript
            .backend
            .find_text("Review")
            .expect("visible review control");
        let click = || EventBuilder::new().click(x, y).build();
        transcript.view.loading = true; // An unrelated profile is refreshing its catalog.
        assert!(
            transcript.frame(click(), true).is_empty(),
            "overlay owns click"
        );
        transcript.settle();
        assert!(matches!(
            transcript.frame(click(), false).as_slice(),
            [Action::ReviewRequest(id)] if id == "request-42"
        ));
        let mut replacement = transcript.view.messages.to_vec();
        replacement[1] = card(
            "pending",
            ui::CardKind::Request,
            "source",
            "run",
            Some("request-43"),
        );
        transcript.view.messages = replacement.into();
        assert!(
            transcript.frame(click(), false).is_empty(),
            "old click cannot review a replacement offer with the same row key"
        );
        transcript.settle();
        assert!(matches!(
            transcript.frame(click(), false).as_slice(),
            [Action::ReviewRequest(id)] if id == "request-43"
        ));
        transcript.state.active_key = "env/replacement".into();
        assert!(
            transcript.frame(click(), false).is_empty(),
            "old click cannot cross sources"
        );
        transcript.settle();
        assert!(
            transcript.key(KeyCode::Enter).is_empty(),
            "selection stays on its original source"
        );
    }
}
