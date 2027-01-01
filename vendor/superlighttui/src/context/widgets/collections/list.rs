use super::*;

impl Context {
    #[doc = " Render a selectable list. Handles Up/Down (and `k`/`j`) navigation when focused."]
    pub fn list(&mut self, state: &mut ListState) -> Response {
        let colors = self.widget_theme.list;
        self.list_colored(state, &colors)
    }

    #[doc = " Render a navigable list with custom widget colors."]
    pub fn list_colored(&mut self, state: &mut ListState, colors: &WidgetColors) -> Response {
        let visible_len = state.visible_indices().len();
        if visible_len == 0 && state.is_empty() {
            *state.view_cursor_mut() = 0;
            return Response::none();
        }

        if visible_len > 0 {
            *state.view_cursor_mut() = state.view_cursor().min(visible_len.saturating_sub(1));
        }

        let old_selected = state.view_cursor();
        let focused = self.register_focusable();
        let (interaction_id, mut response) = self.begin_widget_interaction(focused);

        if focused {
            let mut consumed_indices = Vec::new();
            for (i, key) in self.available_key_presses() {
                match key.code {
                    KeyCode::Up | KeyCode::Char('k') | KeyCode::Down | KeyCode::Char('j') => {
                        let _ = handle_vertical_nav(
                            state.view_cursor_mut(),
                            visible_len.saturating_sub(1),
                            key.code.clone(),
                        );
                        consumed_indices.push(i);
                    }
                    _ => {}
                }
            }
            self.consume_indices(consumed_indices);
        }

        self.list_handle_clicks(state, interaction_id);
        self.list_render_window(state, interaction_id, focused, colors);

        response.changed = state.view_cursor() != old_selected;
        response
    }

    fn list_handle_clicks(&mut self, state: &mut ListState, interaction_id: usize) {
        let Some((rect, clicks)) = self.left_clicks_for_interaction(interaction_id) else {
            return;
        };
        let visible_len = state.visible_indices().len();
        let mut consumed = Vec::new();
        for (i, mouse) in clicks {
            let clicked_idx = state
                .viewport_offset
                .saturating_add(mouse.y.saturating_sub(rect.y) as usize);
            if clicked_idx < visible_len {
                *state.view_cursor_mut() = clicked_idx;
                consumed.push(i);
            }
        }
        self.consume_indices(consumed);
    }

    fn list_render_window(
        &mut self,
        state: &mut ListState,
        interaction_id: usize,
        focused: bool,
        colors: &WidgetColors,
    ) {
        let total = state.visible_indices().len();
        let rows = self.collection_viewport_rows(interaction_id, total, 0);
        let start =
            keep_selection_in_window(state.viewport_offset, state.view_cursor(), rows, total);
        state.viewport_offset = start;
        state.viewport_row_offset = start;
        let end = start.saturating_add(rows).min(total);

        self.commands
            .push(Command::BeginContainer(BeginContainerArgs {
                direction: Direction::Column,
                gap: 0,
                align: Align::Start,
                align_self: None,
                justify: Justify::Start,
                border: None,
                border_sides: BorderSides::all(),
                border_style: Style::new().fg(colors.border.unwrap_or(self.theme.border)),
                bg_color: None,
                padding: Padding::default(),
                margin: Margin::default(),
                constraints: Constraints::default(),
                title: None,
                grow: 0,
                group_name: None,
            }));

        let selected = state.view_cursor();
        let mut selected_style = Style::new()
            .bg(colors.accent.unwrap_or(self.theme.selected_bg))
            .fg(colors.fg.unwrap_or(self.theme.selected_fg));
        if focused {
            selected_style = selected_style.bold();
        }
        let item_style = Style::new().fg(colors.fg.unwrap_or(self.theme.text));
        for view_idx in start..end {
            let item = &state.items()[state.visible_indices()[view_idx]];
            let (marker, style) = if view_idx == selected {
                ("▸ ", selected_style)
            } else {
                ("  ", item_style)
            };
            let mut row = self.pooled_string(marker.len() + item.len());
            row.push_str(marker);
            row.push_str(item);
            self.styled(row, style);
        }

        self.commands.push(Command::EndContainer);
        self.rollback.last_text_idx = None;
    }

    #[doc = " Render a selectable list that supports keyboard reordering of items."]
    pub fn list_reorderable(&mut self, state: &mut ListState) -> crate::widgets::ListResponse {
        let colors = self.widget_theme.list;
        self.list_reorderable_colored(state, &colors)
    }

    #[doc = " Render a reorderable list with custom widget colors."]
    pub fn list_reorderable_colored(
        &mut self,
        state: &mut ListState,
        colors: &WidgetColors,
    ) -> crate::widgets::ListResponse {
        let visible_len = state.visible_indices().len();
        if visible_len == 0 && state.is_empty() {
            *state.view_cursor_mut() = 0;
            return crate::widgets::ListResponse::default();
        }

        if visible_len > 0 {
            *state.view_cursor_mut() = state.view_cursor().min(visible_len.saturating_sub(1));
        }

        let old_selected = state.view_cursor();
        let focused = self.register_focusable();
        let (interaction_id, mut response) = self.begin_widget_interaction(focused);

        let mut reordered: Option<(usize, usize)> = None;

        if focused {
            let mut consumed_indices = Vec::new();
            for (i, key) in self.available_key_presses() {
                let modded = key.modifiers.contains(KeyModifiers::SHIFT)
                    || key.modifiers.contains(KeyModifiers::ALT);
                let dir: Option<isize> = match key.code {
                    KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('K') => Some(-1),
                    KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('J') => Some(1),
                    _ => None,
                };

                if modded {
                    if let Some(delta) = dir {
                        let cur_view = state.view_cursor();
                        let view = state.visible_indices();
                        let target_view = if delta < 0 {
                            cur_view.checked_sub(1)
                        } else {
                            let next = cur_view + 1;
                            (next < view.len()).then_some(next)
                        };
                        if let Some(target_view) = target_view
                            && let (Some(&from), Some(&to)) =
                                (view.get(cur_view), view.get(target_view))
                            && state.move_item(from, to)
                        {
                            reordered = Some((from, to));
                        }
                        consumed_indices.push(i);
                    }
                    continue;
                }

                if dir.is_some() {
                    let _ = handle_vertical_nav(
                        state.view_cursor_mut(),
                        visible_len.saturating_sub(1),
                        key.code.clone(),
                    );
                    consumed_indices.push(i);
                }
            }
            self.consume_indices(consumed_indices);
        }

        self.list_handle_clicks(state, interaction_id);
        self.list_render_window(state, interaction_id, focused, colors);

        response.changed = state.view_cursor() != old_selected || reordered.is_some();
        crate::widgets::ListResponse {
            response,
            reordered,
        }
    }

    #[doc = " Render a virtual list that only renders visible items."]
    pub fn virtual_list(
        &mut self,
        state: &mut ListState,
        visible_height: u32,
        f: impl Fn(&mut Context, usize),
    ) -> Response {
        self.virtual_list_impl(state, visible_height, false, f)
    }

    #[doc = " Variable-height variant of [`virtual_list`](Context::virtual_list)."]
    pub fn virtual_list_variable(
        &mut self,
        state: &mut ListState,
        visible_height: u32,
        f: impl Fn(&mut Context, usize),
    ) -> Response {
        self.virtual_list_impl(state, visible_height, true, f)
    }

    fn virtual_list_impl(
        &mut self,
        state: &mut ListState,
        visible_height: u32,
        variable: bool,
        f: impl Fn(&mut Context, usize),
    ) -> Response {
        let total = state.visible_indices().len();
        if total == 0 {
            return Response::none();
        }
        *state.view_cursor_mut() = state.view_cursor().min(total.saturating_sub(1));
        let use_heights = variable && state.has_item_heights();
        let focused = self.register_focusable();
        let (_interaction_id, mut response) = self.begin_widget_interaction(focused);
        let old_selected = state.view_cursor();

        if focused {
            let mut consumed_indices = Vec::new();
            for (i, key) in self.available_key_presses() {
                match key.code {
                    KeyCode::Up | KeyCode::Char('k') | KeyCode::Down | KeyCode::Char('j') => {
                        let max_index = total.saturating_sub(1);
                        let _ = handle_vertical_nav(
                            state.view_cursor_mut(),
                            max_index,
                            key.code.clone(),
                        );
                        consumed_indices.push(i);
                    }
                    KeyCode::PageUp => {
                        *state.view_cursor_mut() = if use_heights {
                            page_up_target(state, state.view_cursor(), visible_height)
                        } else {
                            state.view_cursor().saturating_sub(visible_height as usize)
                        };
                        consumed_indices.push(i);
                    }
                    KeyCode::PageDown => {
                        *state.view_cursor_mut() = if use_heights {
                            page_down_target(state, state.view_cursor(), visible_height)
                        } else {
                            (state.view_cursor() + visible_height as usize)
                                .min(total.saturating_sub(1))
                        };
                        consumed_indices.push(i);
                    }
                    KeyCode::Home => {
                        *state.view_cursor_mut() = 0;
                        consumed_indices.push(i);
                    }
                    KeyCode::End => {
                        *state.view_cursor_mut() = total.saturating_sub(1);
                        consumed_indices.push(i);
                    }
                    _ => {}
                }
            }
            self.consume_indices(consumed_indices);
        }

        let vh = visible_height as usize;
        let (start, end) = if use_heights {
            row_visible_range(state, vh)
        } else {
            if state.view_cursor() < state.viewport_offset {
                state.viewport_offset = state.view_cursor();
            }
            if vh > 0 && state.view_cursor() >= state.viewport_offset + vh {
                state.viewport_offset = state.view_cursor() - vh + 1;
            }
            let start = state.viewport_offset;
            state.viewport_row_offset = start;
            (start, start.saturating_add(vh).min(total))
        };

        self.commands
            .push(Command::BeginContainer(BeginContainerArgs {
                direction: Direction::Column,
                gap: 0,
                align: Align::Start,
                align_self: None,
                justify: Justify::Start,
                border: None,
                border_sides: BorderSides::all(),
                border_style: Style::new().fg(self.theme.border),
                bg_color: None,
                padding: Padding::default(),
                margin: Margin::default(),
                constraints: Constraints::default(),
                title: None,
                grow: 0,
                group_name: None,
            }));

        if start > 0 {
            let mut line = self.pooled_string(32);
            line.push_str("  ↑ ");
            push_usize(&mut line, start);
            line.push_str(" more");
            self.styled(line, Style::new().fg(self.theme.text_dim).dim());
        }

        for idx in start..end {
            let raw = state.visible_indices()[idx];
            if use_heights {
                let height = state.item_height(raw).min(visible_height);
                let _ = self.container().h(height).col(|ui| f(ui, raw));
            } else {
                f(self, raw);
            }
        }

        let remaining = total.saturating_sub(end);
        if remaining > 0 {
            let mut line = self.pooled_string(32);
            line.push_str("  ↓ ");
            push_usize(&mut line, remaining);
            line.push_str(" more");
            self.styled(line, Style::new().fg(self.theme.text_dim).dim());
        }

        self.commands.push(Command::EndContainer);
        self.rollback.last_text_idx = None;
        response.changed = state.view_cursor() != old_selected;
        response
    }
}

fn item_at_row(row_prefix: &[u32], target_row: u32, n: usize) -> usize {
    if n == 0 {
        return 0;
    }
    let count = row_prefix.partition_point(|&r| r <= target_row);
    count.saturating_sub(1).min(n - 1)
}

fn row_visible_range(state: &mut ListState, vh: usize) -> (usize, usize) {
    state.ensure_row_prefix();
    let n = state.visible_indices().len();
    if n == 0 || vh == 0 {
        state.viewport_offset = state.viewport_offset.min(n.saturating_sub(1));
        state.viewport_row_offset = 0;
        return (state.viewport_offset, state.viewport_offset);
    }

    let vh_rows = vh as u32;
    let row_prefix = state.row_prefix();
    let sel = state.view_cursor().min(n - 1);
    let sel_top = row_prefix[sel];
    let sel_bottom = row_prefix[sel + 1];

    let mut top = state.viewport_offset.min(n - 1);

    if sel_top < row_prefix[top] {
        top = sel;
    }

    if top < sel && sel_bottom.saturating_sub(row_prefix[top]) > vh_rows {
        let earliest = sel_bottom.saturating_sub(vh_rows);
        top = row_prefix.partition_point(|&row| row < earliest).min(sel);
    }

    let top_row = row_prefix[top];
    let target_bottom = top_row.saturating_add(vh_rows);
    let end = row_prefix
        .partition_point(|&r| r <= target_bottom)
        .saturating_sub(1)
        .clamp(top + 1, n);

    state.viewport_offset = top;
    state.viewport_row_offset = top_row as usize;
    (top, end)
}

fn page_down_target(state: &mut ListState, from: usize, visible_height: u32) -> usize {
    state.ensure_row_prefix();
    let n = state.visible_indices().len();
    if n == 0 {
        return 0;
    }
    let from = from.min(n - 1);
    let row_prefix = state.row_prefix();
    let from_top = row_prefix[from];
    let target = from_top.saturating_add(visible_height.max(1));
    let next = item_at_row(row_prefix, target, n);
    next.max(from + 1).min(n - 1)
}

fn page_up_target(state: &mut ListState, from: usize, visible_height: u32) -> usize {
    state.ensure_row_prefix();
    let n = state.visible_indices().len();
    if n == 0 {
        return 0;
    }
    let from = from.min(n - 1);
    let row_prefix = state.row_prefix();
    let from_bottom = row_prefix[from + 1];
    let target = from_bottom.saturating_sub(visible_height.max(1));
    let prev = item_at_row(row_prefix, target, n);
    prev.min(from.saturating_sub(1))
}

#[cfg(test)]
mod list_reorder_render_tests {
    use crate::widgets::ListState;
    use crate::{EventBuilder, KeyCode, KeyModifiers, TestBackend};

    #[test]
    fn shift_down_reorders_selected_item() {
        let mut backend = TestBackend::new(20, 6);
        let mut state = ListState::new(vec!["alpha", "beta", "gamma"]);
        *state.view_cursor_mut() = 0;

        let events = EventBuilder::new()
            .key_with(KeyCode::Down, KeyModifiers::SHIFT)
            .build();

        let mut reordered = None;
        backend.run_with_events(events, |ui| {
            let r = ui.list_reorderable(&mut state);
            reordered = r.reordered;
        });

        assert_eq!(reordered, Some((0, 1)));
        assert_eq!(state.items(), ["beta", "alpha", "gamma"]);
        assert_eq!(state.view_cursor(), 1);
        assert_eq!(state.selected_item(), Some("alpha"));
    }

    #[test]
    fn alt_up_reorders_selected_item() {
        let mut backend = TestBackend::new(20, 6);
        let mut state = ListState::new(vec!["one", "two", "three"]);
        *state.view_cursor_mut() = 2;

        let events = EventBuilder::new()
            .key_with(KeyCode::Up, KeyModifiers::ALT)
            .build();

        let mut reordered = None;
        backend.run_with_events(events, |ui| {
            reordered = ui.list_reorderable(&mut state).reordered;
        });

        assert_eq!(reordered, Some((2, 1)));
        assert_eq!(state.items(), ["one", "three", "two"]);
        assert_eq!(state.view_cursor(), 1);
    }

    #[test]
    fn shift_up_at_top_is_a_noop() {
        let mut backend = TestBackend::new(20, 6);
        let mut state = ListState::new(vec!["a", "b", "c"]);
        *state.view_cursor_mut() = 0;

        let events = EventBuilder::new()
            .key_with(KeyCode::Up, KeyModifiers::SHIFT)
            .build();

        let mut reordered = Some((9, 9));
        backend.run_with_events(events, |ui| {
            reordered = ui.list_reorderable(&mut state).reordered;
        });

        assert_eq!(reordered, None);
        assert_eq!(state.items(), ["a", "b", "c"]);
        assert_eq!(state.view_cursor(), 0);
    }

    #[test]
    fn plain_down_navigates_without_reordering() {
        let mut backend = TestBackend::new(20, 6);
        let mut state = ListState::new(vec!["a", "b", "c"]);
        *state.view_cursor_mut() = 0;

        let events = EventBuilder::new().key_code(KeyCode::Down).build();

        let mut reordered = Some((9, 9));
        backend.run_with_events(events, |ui| {
            reordered = ui.list_reorderable(&mut state).reordered;
        });

        assert_eq!(reordered, None);
        assert_eq!(state.items(), ["a", "b", "c"]);
        assert_eq!(state.view_cursor(), 1);
    }
}
