use super::*;

impl Context {
    pub(crate) fn new(
        events: Vec<Event>,
        width: u32,
        height: u32,
        state: &mut FrameState,
        theme: Theme,
    ) -> Self {
        let pointer = PointerFrame::begin(state);
        let hook_states = &mut state.hook_states;
        let named_states = std::mem::take(&mut state.named_states);
        let keyed_states = std::mem::take(&mut state.keyed_states);
        let chord = std::mem::take(&mut state.chord_states);
        let scheduler = std::mem::take(&mut state.scheduler);
        #[cfg(feature = "async")]
        let async_tasks = std::mem::take(&mut state.async_tasks);
        let screen_hook_map = std::mem::take(&mut state.screen_hook_map);
        let focus = &mut state.focus;
        let focus_name_map_prev = std::mem::take(&mut focus.focus_name_map_prev);
        let mut focus_name_map = std::mem::take(&mut focus.focus_name_map_buf);
        focus_name_map.clear();
        let pending_focus_name = focus.pending_focus_name.take();
        let prev_focus_index = focus.prev_focus_index;
        let layout_feedback = &mut state.layout_feedback;
        let diagnostics = &mut state.diagnostics;
        let mut consumed = std::mem::take(&mut state.consumed_buf);
        consumed.clear();
        consumed.resize(events.len(), false);

        let frame_now = diagnostics
            .clock_override
            .or(diagnostics.frame_started)
            .unwrap_or_else(crate::clock::Instant::now);
        let mut mouse_pos = layout_feedback.last_mouse_pos;
        let mut presses: smallvec::SmallVec<[Press; 2]> = smallvec::SmallVec::new();
        let mut scroll_pos = None;
        let mut scroll_delta_frame: i32 = 0;
        for (event_index, event) in events.iter().enumerate() {
            if matches!(event, Event::FocusLost) {
                mouse_pos = None;
                presses.clear();
                scroll_pos = None;
                scroll_delta_frame = 0;
                layout_feedback.last_click_at = None;
                layout_feedback.last_click_pos = None;
            }
            if let Event::Mouse(mouse) = event {
                mouse_pos = Some((mouse.x, mouse.y));
                match mouse.kind {
                    MouseKind::Down(MouseButton::Left) => {
                        let pos = (mouse.x, mouse.y);
                        let is_double = layout_feedback.last_click_pos == Some(pos)
                            && layout_feedback.last_click_at.is_some_and(|t| {
                                frame_now.duration_since(t) <= crate::DOUBLE_CLICK_WINDOW
                            });
                        if is_double {
                            layout_feedback.last_click_at = None;
                            layout_feedback.last_click_pos = None;
                        } else {
                            layout_feedback.last_click_at = Some(frame_now);
                            layout_feedback.last_click_pos = Some(pos);
                        }
                        presses.push(Press {
                            event_index,
                            pos,
                            button: MouseButton::Left,
                            modifiers: mouse.modifiers,
                            double: is_double,
                        });
                    }
                    MouseKind::Down(button) => {
                        presses.push(Press {
                            event_index,
                            pos: (mouse.x, mouse.y),
                            button,
                            modifiers: mouse.modifiers,
                            double: false,
                        });
                    }
                    MouseKind::ScrollUp => {
                        scroll_pos = Some((mouse.x, mouse.y));
                        scroll_delta_frame = scroll_delta_frame.saturating_add(1);
                    }
                    MouseKind::ScrollDown => {
                        scroll_pos = Some((mouse.x, mouse.y));
                        scroll_delta_frame = scroll_delta_frame.saturating_sub(1);
                    }
                    _ => {}
                }
            }
        }

        if pointer.hover_timed_out(
            frame_now,
            events.iter().any(|event| matches!(event, Event::Mouse(_))),
        ) {
            mouse_pos = None;
            layout_feedback.last_mouse_pos = None;
        }

        let mut focus_index = focus.focus_index;
        let last_left_press = presses
            .iter()
            .rev()
            .find(|press| press.button == MouseButton::Left)
            .map(|press| press.pos);
        if let Some((mx, my)) = last_left_press {
            let overlay_cover = super::pointer::overlay_panel_at(
                &layout_feedback.prev_hit_map,
                &pointer.hit_meta,
                &pointer.hit_flags_prev,
                (mx, my),
                (width, height),
            );
            let mut best: Option<(usize, u64)> = None;
            for &(fid, rect) in &layout_feedback.prev_focus_rects {
                if focus
                    .identity
                    .slots
                    .get(fid)
                    .is_some_and(|slot| slot.disabled)
                {
                    continue;
                }
                if overlay_cover.is_some_and(|cover| {
                    rect.x < cover.x
                        || rect.y < cover.y
                        || rect.right() > cover.right()
                        || rect.bottom() > cover.bottom()
                }) {
                    continue;
                }
                if mx >= rect.x && mx < rect.right() && my >= rect.y && my < rect.bottom() {
                    let area = rect.width as u64 * rect.height as u64;
                    if best.is_none_or(|(_, ba)| area < ba) {
                        best = Some((fid, area));
                    }
                }
            }
            if let Some((fid, _)) = best {
                focus_index = fid;
            }
        }

        let mut still_pending: Option<String> = None;
        if let Some(name) = pending_focus_name {
            if let Some(&resolved) = focus_name_map_prev.get(&name) {
                focus_index = resolved;
            } else {
                still_pending = Some(name);
            }
        }

        let focus_target = if focus.prev_focus_count > 0 {
            focus_index % focus.prev_focus_count
        } else {
            focus_index
        };
        let focus_identity =
            focus
                .identity
                .begin_frame(focus_target, focus_index, focus.prev_focus_index);

        let mut commands = std::mem::take(&mut state.commands_buf);
        commands.clear();
        let mut geometry_stack = std::mem::take(&mut state.geometry_stack_buf);
        geometry_stack.clear();

        let mut context_stack = std::mem::take(&mut state.context_stack_buf);
        context_stack.clear();
        let mut deferred_draws = std::mem::take(&mut state.deferred_draws_buf);
        deferred_draws.clear();
        let mut group_stack = std::mem::take(&mut state.group_stack_buf);
        group_stack.clear();
        let mut text_color_stack = std::mem::take(&mut state.text_color_stack_buf);
        text_color_stack.clear();
        let mut pending_tooltips = std::mem::take(&mut state.pending_tooltips_buf);
        pending_tooltips.clear();
        let hovered_groups = std::mem::take(&mut state.hovered_groups_buf);

        let region_versions_prev = std::mem::take(&mut state.region_versions);
        let mut region_versions_cur = std::mem::take(&mut state.region_versions_buf);
        region_versions_cur.clear();

        let mut ctx = Self {
            commands,
            string_pool: state.layout_arena.take_strings(),
            geometry_cursor: 0,
            geometry_stack,
            geometry_pending_interaction: None,
            events,
            consumed,
            should_quit: false,
            area_width: width,
            area_height: height,
            tick: diagnostics.tick,
            focus_index,
            hook_states: std::mem::take(hook_states),
            named_states,
            keyed_states,
            chord,
            context_stack,
            prev_focus_count: focus.prev_focus_count,
            prev_modal_focus_start: focus.prev_modal_focus_start,
            prev_modal_focus_count: focus.prev_modal_focus_count,
            prev_modal_id: focus.prev_modal_id,
            prev_scroll_infos: std::mem::take(&mut layout_feedback.prev_scroll_infos),
            prev_scroll_rects: std::mem::take(&mut layout_feedback.prev_scroll_rects),
            scroll_wheel_targets: None,
            prev_hit_map: std::mem::take(&mut layout_feedback.prev_hit_map),
            prev_allocated_areas: std::mem::take(&mut layout_feedback.prev_allocated_areas),
            prev_geometry: std::mem::take(&mut layout_feedback.geometry),
            pending_scroll: std::mem::take(&mut focus.scroll.pending),
            prev_group_rects: std::mem::take(&mut layout_feedback.prev_group_rects),
            prev_focus_groups: std::mem::take(&mut layout_feedback.prev_focus_groups),
            mouse_pos,
            pointer: pointer.with_presses(presses),
            scroll_pos,
            scroll_delta_frame,
            prev_modal_active: focus.prev_modal_active,
            capture_all_links: false,
            app_link_scheme: None,
            activated_links: Vec::new(),
            clipboard_text: None,
            debug: diagnostics.debug_mode,
            debug_layer: diagnostics.debug_layer,
            inspector_mode: diagnostics.inspector_mode,
            theme,
            is_real_terminal: false,
            #[cfg(feature = "crossterm")]
            capabilities: crate::terminal::Capabilities::default(),
            deferred_draws,
            rollback: ContextRollbackState {
                focus_origin: Some(if focus.prev_focus_count > 0 {
                    focus_index % focus.prev_focus_count
                } else {
                    focus_index
                }),
                focus_history_origin: prev_focus_index,
                focus_generation: 0,
                focus_count_origin: focus.prev_focus_count,
                screen_focus_guard: None,
                new_focus_slot: false,
                focus_interaction_origin: None,
                focused_widget_id: None,
                current_modal_id: None,
                modal_id: None,
                modal_count: 0,
                modal_request_local: None,
                modal_focus_rebase: None,
                modal_restore_index: focus.modal_restore_index,
                last_text_idx: None,
                focus_count: 0,
                text_entry_claim: None,
                focus_key_match: None,
                last_focusable_id: None,
                pending_focusable_id: None,
                interaction_count: 0,
                scroll_count: 0,
                group_count: 0,
                group_stack,
                group_hover_stack: smallvec::SmallVec::new(),
                disabled_depth: 0,
                overlay_depth: 0,
                modal_active: false,
                modal_focus_start: 0,
                modal_focus_count: 0,
                hook_cursor: 0,
                dark_mode: theme.is_dark,
                notification_queue: std::mem::take(&mut diagnostics.notification_queue),
                text_color_stack,
            },
            pending_tooltips,
            pending_screen_nav: Vec::new(),
            screen_nav_depth: 0,
            screen_focus_ranges: std::mem::take(&mut focus.screen_ranges),
            screen_focus_scopes: std::mem::take(&mut focus.screen_scopes_buf),
            screen_nav_render_origins: std::collections::HashMap::new(),
            hovered_groups,
            region_versions_prev,
            region_versions_cur,
            region_cache_hits: 0,
            region_cache_misses: 0,
            scroll_lines_per_event: 1,
            screen_hook_map,
            widget_theme: WidgetTheme::new(),
            prev_focus_index,
            focus_name_map_prev,
            focus_name_map,
            pending_focus_name: still_pending,
            focus_identity,
            text_pointer_capture: false,
            accessible: state.accessible,
            frame_instant: frame_now,
            scheduler,
            frame_request: std::cell::Cell::new(None),
            #[cfg(feature = "async")]
            async_tasks,
        };
        ctx.build_hovered_groups();
        ctx
    }

    fn build_hovered_groups(&mut self) {
        self.hovered_groups.clear();
        if let Some(pos) = self.mouse_pos {
            for (name, rect) in &self.prev_group_rects {
                if pos.0 >= rect.x
                    && pos.0 < rect.x + rect.width
                    && pos.1 >= rect.y
                    && pos.1 < rect.y + rect.height
                {
                    self.hovered_groups.insert(std::sync::Arc::clone(name));
                }
            }
        }
    }

    #[doc = " Set how many lines each scroll event moves. Default is 1."]
    pub fn set_scroll_speed(&mut self, lines: u32) {
        self.scroll_lines_per_event = lines.max(1);
    }

    #[doc = " Get the current scroll speed (lines per scroll event)."]
    pub fn scroll_speed(&self) -> u32 {
        self.scroll_lines_per_event
    }

    #[doc = " Get the current focus index."]
    pub fn focus_index(&self) -> usize {
        self.focus_index
    }

    #[doc = " Set the focus index to a specific focusable widget."]
    pub fn set_focus_index(&mut self, index: usize) {
        self.rollback.focus_origin = None;
        self.rollback.focus_generation = self.rollback.focus_generation.wrapping_add(1);
        self.focus_index = index;
    }

    #[doc = " Get the number of focusable widgets registered in the previous frame."]
    #[expect(
        clippy::misnamed_getters,
        reason = "returns the settled count from the last frame, not the live focus_count field"
    )]
    pub fn focus_count(&self) -> usize {
        self.rollback.focus_count_origin
    }

    pub(crate) fn advance_focus(&mut self, forward: bool) {
        self.advance_focus_over(forward, false);
    }

    fn advance_focus_over(&mut self, forward: bool, this_frame: bool) {
        let start = self.focus_index;
        let limit = self.prev_focus_count.max(1);
        for _ in 0..limit {
            self.advance_focus_step(forward);
            let slots = if this_frame {
                &self.focus_identity.slots
            } else {
                &self.focus_identity.prev_slots
            };
            if !slots
                .get(self.focus_index)
                .is_some_and(|slot| slot.disabled)
            {
                return;
            }
        }
        self.focus_index = start;
    }

    fn advance_focus_step(&mut self, forward: bool) {
        self.rollback.focus_origin = None;
        self.rollback.focus_generation = self.rollback.focus_generation.wrapping_add(1);
        if self.prev_modal_active && self.prev_modal_focus_count > 0 {
            let mut modal_local = self.focus_index.saturating_sub(self.prev_modal_focus_start);
            modal_local %= self.prev_modal_focus_count;
            let next = if forward {
                (modal_local + 1) % self.prev_modal_focus_count
            } else if modal_local == 0 {
                self.prev_modal_focus_count - 1
            } else {
                modal_local - 1
            };
            self.focus_index = self.prev_modal_focus_start + next;
        } else if self.prev_focus_count > 0 {
            self.focus_index = if forward {
                (self.focus_index + 1) % self.prev_focus_count
            } else if self.focus_index == 0 {
                self.prev_focus_count - 1
            } else {
                self.focus_index - 1
            };
        }
    }

    #[doc = " Move keyboard focus to the next focusable widget (wrapping), exactly as"]
    #[doc = " pressing `Tab` would. Honors an active modal's focus trap. Pairs with"]
    #[doc = " [`set_focus_index`](Self::set_focus_index) / [`focus_count`](Self::focus_count)"]
    #[doc = " for programmatic focus control (e.g. an app-level shortcut). Available"]
    #[doc = " since v0.21.1."]
    pub fn focus_next(&mut self) {
        self.advance_focus(true);
    }

    #[doc = " Move keyboard focus to the previous focusable widget (wrapping), exactly"]
    #[doc = " as `Shift+Tab` would. Honors an active modal's focus trap. Available"]
    #[doc = " since v0.21.1."]
    pub fn focus_prev(&mut self) {
        self.advance_focus(false);
    }

    #[doc = " Move focus to the next focusable widget belonging to the named focus"]
    #[doc = " group, wrapping within the group. If focus is currently outside the"]
    #[doc = " group it jumps to the group's first member. No-op if the group had no"]
    #[doc = " focusable widgets on the previous frame."]
    pub fn focus_next_in_group(&mut self, group: &str) {
        self.advance_focus_in_group(group, true);
    }

    #[doc = " Move focus to the previous focusable widget in the named group"]
    #[doc = " (wrapping). See [`focus_next_in_group`](Self::focus_next_in_group)."]
    #[doc = " Available since v0.21.1."]
    pub fn focus_prev_in_group(&mut self, group: &str) {
        self.advance_focus_in_group(group, false);
    }

    fn advance_focus_in_group(&mut self, group: &str, forward: bool) {
        let members: Vec<usize> = self
            .prev_focus_groups
            .iter()
            .enumerate()
            .filter_map(|(idx, g)| match g.as_deref() {
                Some(name) if name == group => Some(idx),
                _ => None,
            })
            .collect();
        if members.is_empty() {
            return;
        }
        let new_pos = match members.iter().position(|&m| m == self.focus_index) {
            Some(p) => {
                if forward {
                    (p + 1) % members.len()
                } else if p == 0 {
                    members.len() - 1
                } else {
                    p - 1
                }
            }
            None => 0,
        };
        self.focus_index = members[new_pos];
        self.rollback.focus_origin = None;
        self.rollback.focus_generation = self.rollback.focus_generation.wrapping_add(1);
    }

    #[doc = " Read-only snapshot of the terminal's negotiated capabilities"]
    #[doc = " (issue #264)."]
    #[cfg(feature = "crossterm")]
    #[cfg_attr(docsrs, doc(cfg(feature = "crossterm")))]
    pub fn capabilities(&self) -> &crate::terminal::Capabilities {
        &self.capabilities
    }

    pub(crate) fn process_focus_keys(&mut self) {
        let mut actions: Vec<bool> = Vec::new();
        for (i, event) in self.events.iter().enumerate() {
            if self.consumed[i] {
                continue;
            }
            if let Event::Key(key) = event {
                if key.kind != KeyEventKind::Press {
                    continue;
                }
                if key.code == KeyCode::Tab && !key.modifiers.contains(KeyModifiers::SHIFT) {
                    actions.push(true);
                    self.consumed[i] = true;
                } else if (key.code == KeyCode::Tab && key.modifiers.contains(KeyModifiers::SHIFT))
                    || key.code == KeyCode::BackTab
                {
                    actions.push(false);
                    self.consumed[i] = true;
                }
            }
        }
        let previous = (
            self.prev_focus_count,
            self.prev_modal_active,
            self.prev_modal_focus_start,
            self.prev_modal_focus_count,
        );
        self.prev_focus_count = self.rollback.focus_count;
        self.prev_modal_active = self.rollback.modal_active;
        self.prev_modal_focus_start = self.rollback.modal_focus_start;
        self.prev_modal_focus_count = self.rollback.modal_focus_count;
        for forward in actions {
            self.advance_focus_over(forward, true);
        }
        (
            self.prev_focus_count,
            self.prev_modal_active,
            self.prev_modal_focus_start,
            self.prev_modal_focus_count,
        ) = previous;
    }

    pub(crate) fn finish_screen_focus(&mut self) {
        self.screen_focus_ranges.clear();
        let focused = if self.rollback.focus_count > 0 {
            self.focus_index % self.rollback.focus_count
        } else {
            self.focus_index
        };
        for scope in &self.screen_focus_scopes {
            self.screen_focus_ranges
                .insert(scope.id, scope.range.clone());
            let mut mailbox = scope
                .updates
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            if mailbox.leases.get(scope.range.name.as_ref()) == Some(&scope.generation) {
                if focused >= scope.range.start && focused - scope.range.start < scope.range.count {
                    mailbox.update = Some(crate::widgets::ScreenFocusUpdate {
                        name: std::sync::Arc::clone(&scope.range.name),
                        index: focused - scope.range.start,
                        count: scope.range.count,
                    });
                }
                mailbox.leases.remove(scope.range.name.as_ref());
            }
        }
    }

    #[doc = " Render a custom [`Widget`]."]
    pub fn widget<W: Widget>(&mut self, w: &mut W) -> W::Response {
        w.ui(self)
    }

    #[doc = " Wrap child widgets in a panic boundary."]
    pub fn error_boundary(&mut self, f: impl FnOnce(&mut Context)) {
        self.error_boundary_with(f, |ui, msg| {
            ui.styled(
                format!("⚠ Error: {msg}"),
                Style::new().fg(ui.theme.error).bold(),
            );
        });
    }

    #[doc = " Like [`error_boundary`](Self::error_boundary), but renders a custom"]
    #[doc = " fallback instead of the default error message."]
    pub fn error_boundary_with(
        &mut self,
        f: impl FnOnce(&mut Context),
        fallback: impl FnOnce(&mut Context, String),
    ) {
        let snapshot = ContextCheckpoint::capture(self);

        let result = crate::catch_recoverable_unwind(|| f(self));

        match result {
            Ok(()) => {}
            Err(panic_info) => {
                snapshot.restore(self);

                let msg = if let Some(s) = panic_info.downcast_ref::<&str>() {
                    (*s).to_string()
                } else if let Some(s) = panic_info.downcast_ref::<String>() {
                    s.clone()
                } else {
                    "widget panicked".to_string()
                };

                fallback(self, msg);
            }
        }
    }

    pub(crate) fn reserve_interaction_slot(&mut self) -> usize {
        let id = self.rollback.interaction_count;
        self.rollback.interaction_count += 1;
        id
    }

    pub(crate) fn skip_interaction_slot(&mut self) {
        self.reserve_interaction_slot();
    }

    pub(crate) fn record_cached_region(&mut self, version_key: u64) -> bool {
        let idx = self.region_versions_cur.len();
        let hit = self
            .region_versions_prev
            .get(idx)
            .is_some_and(|&prev| prev == version_key);
        self.region_versions_cur.push(version_key);
        if hit {
            self.region_cache_hits = self.region_cache_hits.saturating_add(1);
        } else {
            self.region_cache_misses = self.region_cache_misses.saturating_add(1);
        }
        hit
    }

    #[doc = " Number of [`ContainerBuilder::cached`] regions this frame whose version"]
    #[doc = " key was unchanged from the previous frame (cache hits)."]
    pub fn region_cache_hits(&self) -> u32 {
        self.region_cache_hits
    }

    #[doc = " Number of [`ContainerBuilder::cached`] regions this frame whose version"]
    #[doc = " key changed (or was new / first-frame / post-resize) — cache misses."]
    pub fn region_cache_misses(&self) -> u32 {
        self.region_cache_misses
    }

    pub(crate) fn next_interaction_id(&mut self) -> usize {
        let id = self.reserve_interaction_slot();
        self.commands.push(Command::InteractionMarker(id));
        self.bind_slot_key(id);
        id
    }

    pub(crate) fn interaction_allowed(&self) -> bool {
        if (self.rollback.modal_active || self.prev_modal_active)
            && self.rollback.overlay_depth == 0
        {
            return false;
        }
        !(self.prev_modal_active
            && self.prev_modal_id.is_some()
            && self.rollback.current_modal_id.is_some()
            && self.rollback.current_modal_id != self.prev_modal_id)
    }

    #[doc = " Allocate a click/hover interaction slot and return the [`Response`]."]
    pub fn interaction(&mut self) -> Response {
        if !self.interaction_allowed() {
            return Response::none();
        }
        let id = self.next_interaction_id();
        self.response_for(id)
    }

    pub(crate) fn disabled_response(&self, interaction_id: usize) -> Response {
        Response {
            rect: self
                .prev_hit_map
                .get(interaction_id)
                .copied()
                .unwrap_or_default(),
            disabled: true,
            ..Response::default()
        }
    }

    pub(crate) fn slot_active(&self, id: usize) -> bool {
        self.rollback.disabled_depth == 0 && self.interaction_allowed() && self.slot_held(id)
    }

    pub(crate) fn focus_transitions(&mut self, focused: bool) -> (bool, bool) {
        if let Some(this_id) = self.rollback.last_focusable_id.take() {
            let this_key = self
                .focus_identity
                .slots
                .get(this_id)
                .and_then(|slot| slot.key);
            let was_focused = match (self.focus_identity.prev_focused_key, this_key) {
                (Some(prev), Some(key)) if self.focus_identity.seen_last_frame(key) => prev == key,
                (Some(_), None) => false,
                _ => self
                    .prev_focus_index
                    .map(|prev| prev == this_id)
                    .unwrap_or(false),
            };
            (focused && !was_focused, !focused && was_focused)
        } else {
            (false, false)
        }
    }

    pub(crate) fn begin_widget_interaction(&mut self, focused: bool) -> (usize, Response) {
        let interaction_id = self.next_interaction_id();
        let mut response = self.response_for(interaction_id);
        response.focused = focused;
        let (gained, lost) = self.focus_transitions(focused);
        response.gained_focus = gained;
        response.lost_focus = lost;
        (interaction_id, response)
    }

    pub(crate) fn consume_indices<I>(&mut self, indices: I)
    where
        I: IntoIterator<Item = usize>,
    {
        for index in indices {
            self.consumed[index] = true;
        }
    }

    pub(crate) fn available_key_presses(
        &self,
    ) -> impl Iterator<Item = (usize, &crate::event::KeyEvent)> + '_ {
        self.events.iter().enumerate().filter_map(|(i, event)| {
            if self.consumed[i] {
                return None;
            }
            match event {
                Event::Key(key) if key.kind == KeyEventKind::Press => Some((i, key)),
                _ => None,
            }
        })
    }

    pub(crate) fn available_pastes(&self) -> impl Iterator<Item = (usize, &str)> + '_ {
        self.events.iter().enumerate().filter_map(|(i, event)| {
            if self.consumed[i] {
                return None;
            }
            match event {
                Event::Paste(text) => Some((i, text.as_str())),
                _ => None,
            }
        })
    }

    pub(crate) fn left_clicks_in_rect(
        &self,
        rect: Rect,
    ) -> impl Iterator<Item = (usize, &crate::event::MouseEvent)> + '_ {
        self.mouse_events_in_rect(rect).filter_map(|(i, mouse)| {
            if matches!(mouse.kind, MouseKind::Down(MouseButton::Left)) {
                Some((i, mouse))
            } else {
                None
            }
        })
    }

    pub(crate) fn mouse_events_in_rect(
        &self,
        rect: Rect,
    ) -> impl Iterator<Item = (usize, &crate::event::MouseEvent)> + '_ {
        self.events
            .iter()
            .enumerate()
            .filter_map(move |(i, event)| {
                if !self.interaction_allowed() || self.is_disabled() || self.consumed[i] {
                    return None;
                }

                let Event::Mouse(mouse) = event else {
                    return None;
                };
                if self.press_blocked_by_overlay(i) {
                    return None;
                }

                if mouse.x < rect.x
                    || mouse.x >= rect.right()
                    || mouse.y < rect.y
                    || mouse.y >= rect.bottom()
                {
                    return None;
                }

                Some((i, mouse))
            })
    }

    pub(crate) fn left_clicks_for_interaction(
        &self,
        interaction_id: usize,
    ) -> Option<(Rect, Vec<(usize, &crate::event::MouseEvent)>)> {
        let rect = self.prev_hit_map.get(interaction_id).copied()?;
        let clicks = self
            .left_clicks_in_rect(rect)
            .filter(|(i, _)| self.press_reaches_slot(*i, interaction_id))
            .collect();
        Some((rect, clicks))
    }

    pub(crate) fn consume_activation_keys(&mut self, focused: bool) -> bool {
        if !focused {
            return false;
        }

        let consumed: smallvec::SmallVec<[usize; 8]> = self
            .available_key_presses()
            .filter_map(|(i, key)| {
                if matches!(key.code, KeyCode::Enter | KeyCode::Char(' ')) {
                    Some(i)
                } else {
                    None
                }
            })
            .collect();
        let activated = !consumed.is_empty();
        if activated {
            self.consume_indices(consumed);
        }
        activated
    }

    #[doc = " Register a widget as focusable and return whether it currently has focus."]
    pub fn register_focusable(&mut self) -> bool {
        self.register_focusable_slot(crate::runtime::FocusSlotMeta::default())
    }

    #[doc = " Register a focusable slot whose focus follows a stable `key` instead of"]
    #[doc = " its position in the frame."]
    pub fn register_focusable_keyed(&mut self, key: impl std::hash::Hash) -> bool {
        self.register_focusable_slot(crate::runtime::FocusSlotMeta {
            key: Some(crate::runtime::hashed_focus_key(key)),
            text_entry: None,
            chords: 0,
            disabled: false,
        })
    }

    #[doc = " Issue #454: the identity key of the focused slot."]
    pub fn focused_key(&self) -> Option<u64> {
        match self.rollback.focused_widget_id {
            Some(id) => self.focus_identity.slots.get(id).and_then(|slot| slot.key),
            None => self.focus_identity.expected_key,
        }
    }

    pub(crate) fn register_text_entry_focusable(
        &mut self,
        kind: crate::runtime::TextEntryKind,
        key: u64,
    ) -> bool {
        self.register_focusable_slot(crate::runtime::FocusSlotMeta {
            key: Some(key),
            text_entry: Some(kind),
            chords: 0,
            disabled: false,
        })
    }

    fn register_focusable_slot(&mut self, mut meta: crate::runtime::FocusSlotMeta) -> bool {
        meta.disabled = self.rollback.disabled_depth > 0;
        if !self.interaction_allowed() {
            self.rollback.last_focusable_id = None;
            self.rollback.pending_focusable_id = None;
            return false;
        }
        let (id, freshly_allocated) =
            if let Some(reserved) = self.rollback.pending_focusable_id.take() {
                (reserved, false)
            } else {
                let id = self.rollback.focus_count;
                self.rollback.focus_count += 1;
                (id, true)
            };
        self.rollback.last_focusable_id = Some(id);
        if freshly_allocated {
            self.commands.push(Command::FocusMarker(id));
        }
        self.record_focus_slot(id, meta, freshly_allocated);
        self.pointer.pending_key = self.focus_identity.slots.get(id).and_then(|slot| slot.key);
        if meta.disabled {
            return false;
        }
        self.focus_slot_is_current(id)
    }

    fn record_focus_slot(&mut self, id: usize, meta: crate::runtime::FocusSlotMeta, fresh: bool) {
        let slots = &mut self.focus_identity.slots;
        if fresh || slots.len() <= id {
            slots.truncate(id);
            slots.resize(id, crate::runtime::FocusSlotMeta::default());
            slots.push(meta);
        } else {
            let slot = &mut slots[id];
            slot.key = slot.key.or(meta.key);
            slot.text_entry = meta.text_entry.or(slot.text_entry);
            slot.disabled |= meta.disabled;
        }
    }

    fn focus_follows_key(&self) -> bool {
        self.focus_identity.expected_key.is_some()
            && self.rollback.focus_generation == 0
            && self.focus_index == self.focus_identity.origin_index
            && !self.prev_modal_active
            && !self.rollback.modal_active
    }

    fn focus_slot_by_key(&mut self, id: usize, positional_target: usize) -> Option<bool> {
        if !self.focus_follows_key() {
            return None;
        }
        if let Some(matched) = self.rollback.focus_key_match {
            return Some(matched == id);
        }
        let key = self.focus_identity.slots.get(id).and_then(|slot| slot.key);
        let claim = match key {
            Some(key) if Some(key) == self.focus_identity.expected_key => true,
            Some(key) if !self.focus_identity.seen_last_frame(key) => positional_target == id,
            _ => false,
        };
        if claim {
            self.rollback.focus_key_match = Some(id);
            self.focus_index = id;
            self.focus_identity.origin_index = id;
        }
        Some(claim)
    }

    pub(crate) fn text_entry_owner(&self) -> Option<(crate::runtime::TextEntryKind, u8)> {
        if let Some(kind) = self.rollback.text_entry_claim {
            return Some((kind, 0));
        }
        match self.rollback.focused_widget_id {
            Some(id) => self
                .focus_identity
                .slots
                .get(id)
                .and_then(|slot| slot.text_entry.map(|kind| (kind, slot.chords))),
            None => self.focus_identity.prev_text_entry,
        }
    }

    pub(crate) fn set_focus_slot_chords(&mut self, id: Option<usize>, chords: u8) {
        if let Some(slot) = id.and_then(|id| self.focus_identity.slots.get_mut(id)) {
            slot.chords = chords;
        }
    }

    pub(crate) fn finish_focus_identity(&mut self, focus: &mut crate::runtime::FocusState) {
        let count = self.rollback.focus_count;
        if self.focus_follows_key() && self.rollback.focused_widget_id.is_none() && count > 0 {
            self.focus_index = self.focus_index.min(count - 1);
        }
        focus.identity.end_frame(
            &mut self.focus_identity,
            self.rollback.focus_count,
            self.rollback.text_entry_claim,
        );
    }

    #[doc = " Create persistent state that survives across frames."]
    pub fn use_state<T: 'static>(&mut self, init: impl FnOnce() -> T) -> State<T> {
        let idx = self.rollback.hook_cursor;
        self.rollback.hook_cursor += 1;

        if idx >= self.hook_states.len() {
            self.hook_states.push(Box::new(init()));
        }

        State::from_idx(idx)
    }

    #[doc = " Deprecated alias for [`use_state_keyed`](Self::use_state_keyed)."]
    #[deprecated(
        since = "0.26.0",
        note = "use `use_state_keyed(id, init)`; named and keyed ids now share one slot map"
    )]
    pub fn use_state_named<T: 'static>(
        &mut self,
        id: &'static str,
        init: impl FnOnce() -> T,
    ) -> State<T> {
        if !self.keyed_states.contains_key(id) {
            self.keyed_states.insert(id.to_owned(), Box::new(init()));
        }
        State::from_named(id)
    }

    #[doc = " Deprecated alias for"]
    #[doc = " [`use_state_keyed_default`](Self::use_state_keyed_default)."]
    #[deprecated(
        since = "0.26.0",
        note = "use `use_state_keyed_default(id)`; named and keyed ids now share one slot map"
    )]
    pub fn use_state_named_default<T: 'static + Default>(&mut self, id: &'static str) -> State<T> {
        #[expect(
            deprecated,
            reason = "deprecated wrapper forwards to the deprecated use_state_named"
        )]
        self.use_state_named(id, T::default)
    }

    #[doc = " Smoothly animate between `0.0` and `1.0` driven by a boolean."]
    pub fn animate_bool(&mut self, id: &'static str, value: bool) -> f64 {
        let target = if value { 1.0 } else { 0.0 };
        self.animate_value(id, target, crate::anim::DEFAULT_ANIMATE_TICKS)
    }

    #[doc = " Smoothly animate a `f64` value toward `target` over `duration_ticks`."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics if `id` is already bound in the named-state map to a value of a"]
    #[doc = " different type (e.g. another `animate_*` hook reused the same id), since the stored entry then fails to downcast to"]
    #[doc = " the internal animation state:"]
    pub fn animate_value(&mut self, id: &'static str, target: f64, duration_ticks: u64) -> f64 {
        let tick = self.tick;
        let entry = self
            .named_states
            .entry(id)
            .or_insert_with(|| Box::new(crate::anim::AnimState::new(target, tick)));
        let state = entry
            .downcast_mut::<crate::anim::AnimState>()
            .unwrap_or_else(|| {
                panic!("animate_value: id {id:?} is already used for a different state type")
            });
        state.sample(target, duration_ticks, tick)
    }

    #[doc = " Ask for another frame on the next tick (issue #490)."]
    pub fn request_frame(&self) {
        self.request_frame_at(self.frame_instant);
    }

    #[doc = " Ask for another frame once `delay` has passed (issue #490)."]
    pub fn request_frame_after(&self, delay: std::time::Duration) {
        if let Some(at) = self.frame_instant.checked_add(delay) {
            self.request_frame_at(at);
        }
    }

    fn request_frame_at(&self, at: crate::clock::Instant) {
        let earliest = match self.frame_request.get() {
            Some(current) => current.min(at),
            None => at,
        };
        self.frame_request.set(Some(earliest));
    }

    #[doc = " [`animate_bool`](Self::animate_bool) keyed by a runtime string, for one"]
    #[doc = " transition per row, item or element (#458)."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics if `id` already holds keyed state of another type."]
    pub fn animate_bool_keyed(&mut self, id: impl Into<String>, value: bool) -> f64 {
        let target = if value { 1.0 } else { 0.0 };
        self.animate_value_keyed(id, target, crate::anim::DEFAULT_ANIMATE_TICKS)
    }

    #[doc = " [`animate_value`](Self::animate_value) keyed by a runtime string (#458)."]
    #[doc = " See [`animate_bool_keyed`](Self::animate_bool_keyed) for the key rules."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics if `id` already holds keyed state of another type."]
    pub fn animate_value_keyed(
        &mut self,
        id: impl Into<String>,
        target: f64,
        duration_ticks: u64,
    ) -> f64 {
        let tick = self.tick;
        let key: String = id.into();
        if !self.keyed_states.contains_key(key.as_str()) {
            self.keyed_states.insert(
                key.clone(),
                Box::new(crate::anim::AnimState::new(target, tick)),
            );
        }
        let Some(entry) = self.keyed_states.get_mut(key.as_str()) else {
            return target;
        };
        let state = entry
            .downcast_mut::<crate::anim::AnimState>()
            .unwrap_or_else(|| {
                panic!(
                    "animate_value_keyed: key {key:?} is already used for a different state type"
                )
            });
        state.sample(target, duration_ticks, tick)
    }

    #[doc = " One-shot frame-clock timer (issue #248)."]
    pub fn schedule(&mut self, id: &'static str, dur: std::time::Duration) -> bool {
        let now = self.frame_instant;
        let slot = self
            .scheduler
            .named
            .entry(id)
            .or_insert_with(|| SchedulerSlot {
                started: now,
                kind: SchedKind::Once { dur, fired: false },
                touched_this_frame: false,
            });
        slot.touched_this_frame = true;
        let elapsed = now.saturating_duration_since(slot.started);
        match &mut slot.kind {
            SchedKind::Once { dur, fired } if !*fired && elapsed >= *dur => {
                *fired = true;
                true
            }
            _ => false,
        }
    }

    #[doc = " Recurring frame-clock timer (issue #248)."]
    pub fn every(&mut self, id: &'static str, dur: std::time::Duration) -> u32 {
        let now = self.frame_instant;
        let interval = dur.max(std::time::Duration::from_nanos(1));
        let slot = self
            .scheduler
            .named
            .entry(id)
            .or_insert_with(|| SchedulerSlot {
                started: now,
                kind: SchedKind::Every {
                    interval,
                    last: now,
                },
                touched_this_frame: false,
            });
        slot.touched_this_frame = true;
        match &mut slot.kind {
            SchedKind::Every { interval, last } => {
                let elapsed = now.saturating_duration_since(*last);
                let fired = crate::widgets::intervals_elapsed(elapsed, *interval);
                if fired > 0 {
                    let advance = interval.saturating_mul(fired);
                    *last = last.checked_add(advance).unwrap_or(now);
                }
                fired
            }
            _ => 0,
        }
    }

    #[doc = " Debounce timer — the typeahead / search-as-you-type primitive (#248)."]
    pub fn debounce(&mut self, id: &'static str, dur: std::time::Duration, dirty: bool) -> bool {
        let now = self.frame_instant;
        let slot = self
            .scheduler
            .named
            .entry(id)
            .or_insert_with(|| SchedulerSlot {
                started: now,
                kind: SchedKind::Debounce {
                    dur,
                    quiet_started: now,
                    fired: false,
                },
                touched_this_frame: false,
            });
        slot.touched_this_frame = true;
        match &mut slot.kind {
            SchedKind::Debounce {
                dur: slot_dur,
                quiet_started,
                fired,
            } => {
                *slot_dur = dur;
                if dirty {
                    *quiet_started = now;
                    *fired = false;
                    false
                } else if !*fired && now.saturating_duration_since(*quiet_started) >= *slot_dur {
                    *fired = true;
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    #[doc = " Exclusive-group claim — cancel stale work on supersede (issue #248)."]
    pub fn exclusive(&mut self, group: &'static str, id: &str) -> bool {
        let entry = self
            .scheduler
            .exclusive
            .entry(group.to_string())
            .or_default();
        entry.claim(id)
    }

    #[doc = " Drop the scheduler slot for `id`, re-arming it on the next"]
    #[doc = " [`schedule`](Self::schedule) / [`every`](Self::every) /"]
    #[doc = " [`debounce`](Self::debounce) call (issue #248)."]
    pub fn cancel(&mut self, id: &str) {
        self.scheduler.named.remove(id);
        self.scheduler.keyed.remove(id);
    }

    #[doc = " Wall-clock time elapsed since `id` was first scheduled, or `None` if no"]
    #[doc = " live timer slot exists for `id` (issue #248)."]
    pub fn elapsed(&self, id: &str) -> Option<std::time::Duration> {
        let started = self
            .scheduler
            .named
            .get(id)
            .or_else(|| self.scheduler.keyed.get(id))
            .map(|slot| slot.started)?;
        self.request_frame();
        Some(self.frame_instant.saturating_duration_since(started))
    }

    #[doc = " Remove dynamic keyed state created by"]
    #[doc = " [`use_state_keyed`](Self::use_state_keyed)."]
    pub fn remove_state_keyed(&mut self, id: &str) -> bool {
        self.keyed_states.remove(id).is_some()
    }

    #[doc = " Retain only dynamic keyed-state entries accepted by `keep`."]
    pub fn retain_state_keyed(&mut self, mut keep: impl FnMut(&str) -> bool) -> usize {
        let before = self.keyed_states.len();
        self.keyed_states.retain(|key, _| keep(key));
        before - self.keyed_states.len()
    }

    #[doc = " Number of live dynamic keyed-state entries."]
    pub fn keyed_state_count(&self) -> usize {
        self.keyed_states.len()
    }

    #[doc = " Push a value onto the context stack for the duration of `body`."]
    pub fn provide<T: 'static, R>(&mut self, value: T, body: impl FnOnce(&mut Context) -> R) -> R {
        self.context_stack
            .push(Box::new(value) as Box<dyn std::any::Any>);

        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| body(self)));

        self.context_stack.pop();

        match result {
            Ok(value) => value,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    }

    #[doc = " Spawn a fire-and-forget async task from inside the frame closure."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics if no Tokio runtime was injected (e.g. when called from the sync"]
    #[doc = " [`run`](crate::run) loop or `TestBackend` without a runtime)."]
    #[cfg(feature = "async")]
    #[cfg_attr(docsrs, doc(cfg(feature = "async")))]
    pub fn spawn<T: Send + 'static>(
        &mut self,
        fut: impl std::future::Future<Output = T> + Send + 'static,
    ) -> TaskHandle<T> {
        self.async_tasks.spawn(fut)
    }

    #[doc = " Poll a [`TaskHandle`](crate::TaskHandle) for its result."]
    #[cfg(feature = "async")]
    #[cfg_attr(docsrs, doc(cfg(feature = "async")))]
    pub fn poll<T: 'static>(&mut self, handle: &TaskHandle<T>) -> Option<T> {
        self.async_tasks.poll::<T>(handle.id())
    }

    #[doc = " Poll a task without collapsing cancellation or panic into `None`."]
    #[cfg(feature = "async")]
    #[cfg_attr(docsrs, doc(cfg(feature = "async")))]
    pub fn poll_outcome<T: 'static>(
        &mut self,
        handle: &TaskHandle<T>,
    ) -> Option<super::async_tasks::TaskOutcome<T>> {
        self.async_tasks.poll_outcome::<T>(handle.id())
    }

    #[doc = " Look up the nearest provided value of type `T` on the context stack."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics if no value of type `T` is currently provided. Use"]
    #[doc = " [`try_use_context`](Self::try_use_context) for a non-panicking variant."]
    pub fn use_context<T: 'static>(&self) -> &T {
        self.try_use_context::<T>().unwrap_or_else(|| {
            panic!(
                "no context of type {} was provided; use ui.provide(value, |ui| ...) in a parent scope",
                std::any::type_name::<T>()
            )
        })
    }

    #[doc = " Like [`use_context`](Self::use_context), but returns `None` instead of"]
    #[doc = " panicking when no value of type `T` is on the stack."]
    pub fn try_use_context<T: 'static>(&self) -> Option<&T> {
        self.context_stack
            .iter()
            .rev()
            .find_map(|entry| entry.downcast_ref::<T>())
    }

    #[doc = " Memoize a computed value. Recomputes only when `deps` changes."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics if the hook slot at this call position was previously used for a"]
    #[doc = " different hook (a rules-of-hooks / call-order violation), since the"]
    #[doc = " type-erased slot then fails to downcast to `MemoSlot<T>`:"]
    pub fn use_memo<T: 'static, D: PartialEq + Clone + 'static>(
        &mut self,
        deps: &D,
        compute: impl FnOnce(&D) -> T,
    ) -> Memo<T> {
        let idx = self.rollback.hook_cursor;
        self.rollback.hook_cursor += 1;

        if idx >= self.hook_states.len() {
            self.hook_states.push(Box::new(MemoSlot {
                deps: Box::new(deps.clone()),
                value: compute(deps),
            }));
            return Memo::from_idx(idx);
        }

        match self.hook_states[idx].downcast_mut::<MemoSlot<T>>() {
            Some(slot) => {
                let stale = slot
                    .deps
                    .downcast_ref::<D>()
                    .map(|prev| *prev != *deps)
                    .unwrap_or(true);
                if stale {
                    let next_deps = deps.clone();
                    let next_value = compute(deps);
                    slot.deps = Box::new(next_deps);
                    slot.value = next_value;
                }
            }
            None => panic!(
                "Hook type mismatch at index {}: expected {}. Hooks must be called in the same order every frame.",
                idx,
                std::any::type_name::<MemoSlot<T>>()
            ),
        }
        Memo::from_idx(idx)
    }

    #[doc = " Returns `light` color if current theme is light mode, `dark` color if dark mode."]
    pub fn light_dark(&self, light: Color, dark: Color) -> Color {
        if self.theme.is_dark { dark } else { light }
    }

    #[doc = " Show a toast notification without managing ToastState."]
    pub fn notify(&mut self, message: &str, level: ToastLevel) {
        let tick = self.tick;
        self.rollback
            .notification_queue
            .push((message.to_string(), level, tick));
    }

    pub(crate) fn render_notifications(&mut self) {
        let tick = self.tick;
        self.rollback
            .notification_queue
            .retain(|(_, _, created)| tick.saturating_sub(*created) < 180);
        if self.rollback.notification_queue.is_empty() {
            return;
        }

        let queue = std::mem::take(&mut self.rollback.notification_queue);
        let theme = self.theme;

        let _ = self.overlay(|ui| {
            let _ = ui.row(|ui| {
                ui.spacer();
                let _ = ui.col(|ui| {
                    for (message, level, _) in queue.iter().rev() {
                        let color = match level {
                            ToastLevel::Info => theme.primary,
                            ToastLevel::Success => theme.success,
                            ToastLevel::Warning => theme.warning,
                            ToastLevel::Error => theme.error,
                        };
                        let mut line = String::with_capacity(2 + message.len());
                        line.push_str("● ");
                        line.push_str(message);
                        ui.styled(line, Style::new().fg(color));
                    }
                });
            });
        });

        self.rollback.notification_queue = queue;
    }

    #[doc = " Component-local persistent state keyed by a runtime string."]
    pub fn use_state_keyed<T: 'static>(
        &mut self,
        id: impl Into<String>,
        init: impl FnOnce() -> T,
    ) -> State<T> {
        let key: String = id.into();
        if !self.keyed_states.contains_key(key.as_str()) {
            self.keyed_states.insert(key.clone(), Box::new(init()));
        }
        State::from_keyed(key)
    }

    #[doc = " Like [`use_state_keyed`](Self::use_state_keyed), but uses"]
    #[doc = " [`Default::default()`] to initialize the value on first call."]
    pub fn use_state_keyed_default<T: Default + 'static>(
        &mut self,
        id: impl Into<String>,
    ) -> State<T> {
        self.use_state_keyed(id, T::default)
    }

    #[doc = " Run a side-effecting closure when `deps` changes."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics if the hook slot at this call position was previously used for a"]
    #[doc = " different hook (a rules-of-hooks / call-order violation), since the"]
    #[doc = " type-erased slot then fails to downcast to the deps type `D`:"]
    pub fn use_effect<D: PartialEq + Clone + 'static>(&mut self, f: impl FnOnce(&D), deps: &D) {
        let idx = self.rollback.hook_cursor;
        self.rollback.hook_cursor += 1;

        if idx >= self.hook_states.len() {
            f(deps);
            self.hook_states.push(Box::new(deps.clone()));
            return;
        }

        match self.hook_states[idx].downcast_mut::<D>() {
            Some(stored) => {
                if *stored != *deps {
                    f(deps);
                    *stored = deps.clone();
                }
            }
            None => panic!(
                "Hook type mismatch at index {idx}: expected {}. \
                 Hooks must be called in the same order every frame.",
                std::any::type_name::<D>()
            ),
        }
    }

    #[doc = " Register a focusable slot bound to a stable string name."]
    pub fn register_focusable_named(&mut self, name: &str) -> bool {
        if !self.interaction_allowed() {
            self.rollback.pending_focusable_id = None;
            return false;
        }
        let id = self.rollback.focus_count;
        self.rollback.focus_count += 1;
        self.rollback.last_focusable_id = Some(id);
        self.commands.push(Command::FocusMarker(id));
        self.record_focus_slot(
            id,
            crate::runtime::FocusSlotMeta {
                key: Some(crate::runtime::hashed_focus_key(name)),
                text_entry: None,
                chords: 0,
                disabled: self.rollback.disabled_depth > 0,
            },
            true,
        );
        self.focus_name_map.entry(name.to_string()).or_insert(id);
        self.pointer.pending_key = Some(crate::runtime::hashed_focus_key(name));
        self.rollback.pending_focusable_id = Some(id);
        if self.rollback.disabled_depth > 0 {
            return false;
        }
        self.focus_slot_is_current(id)
    }

    fn focus_slot_is_current(&mut self, id: usize) -> bool {
        if self
            .rollback
            .focus_interaction_origin
            .is_none_or(|(slot, _)| slot != id)
        {
            self.rollback.focus_interaction_origin = Some((id, self.rollback.interaction_count));
        }
        self.rollback.new_focus_slot = self
            .rollback
            .screen_focus_guard
            .is_some_and(|guard| id >= guard.start && id - guard.start >= guard.previous_count);
        if self
            .rollback
            .screen_focus_guard
            .is_some_and(|guard| guard.blocked_generation == Some(self.rollback.focus_generation))
        {
            return false;
        }
        let positional_target = if self.prev_focus_count > 0 {
            self.focus_index % self.prev_focus_count
        } else {
            self.focus_index
        };
        if let Some(focused) = self.focus_slot_by_key(id, positional_target) {
            if focused {
                self.rollback.focused_widget_id = Some(id);
            }
            return focused;
        }
        let target = if self.prev_modal_active
            && self.prev_modal_focus_count > 0
            && self.rollback.modal_active
            && self.rollback.overlay_depth > 0
        {
            self.rollback.modal_focus_start.saturating_add(
                self.focus_index.saturating_sub(self.prev_modal_focus_start)
                    % self.prev_modal_focus_count,
            )
        } else if self.prev_focus_count > 0 {
            self.focus_index % self.prev_focus_count
        } else {
            self.focus_index
        };
        let focused = target == id;
        if focused {
            self.rollback.focused_widget_id = Some(id);
        }
        focused
    }

    #[doc = " Request focus on the named widget."]
    pub fn focus_by_name(&mut self, name: &str) -> bool {
        let resolved =
            self.focus_name_map_prev.contains_key(name) || self.focus_name_map.contains_key(name);
        self.pending_focus_name = Some(name.to_string());
        resolved
    }

    #[doc = " Return the name of the currently focused widget, if it was"]
    #[doc = " registered with"]
    #[doc = " [`register_focusable_named`](Self::register_focusable_named) this"]
    #[doc = " frame."]
    pub fn focused_name(&self) -> Option<&str> {
        self.focus_name_map
            .iter()
            .find_map(|(name, &idx)| (idx == self.focus_index).then_some(name.as_str()))
    }

    #[doc = " Iterate unconsumed key-press events, gated on `active`."]
    pub fn key_presses_when(
        &self,
        active: bool,
    ) -> impl Iterator<Item = (usize, &crate::event::KeyEvent)> + '_ {
        self.events
            .iter()
            .enumerate()
            .filter_map(move |(i, event)| {
                if !active {
                    return None;
                }
                if self.consumed.get(i).copied().unwrap_or(true) {
                    return None;
                }
                match event {
                    Event::Key(key) if key.kind == KeyEventKind::Press => Some((i, key)),
                    _ => None,
                }
            })
    }

    #[doc = " Mark the event at `index` as consumed."]
    pub fn consume_event(&mut self, index: usize) {
        if let Some(slot) = self.consumed.get_mut(index) {
            *slot = true;
        }
    }

    #[doc = " Append a line that will be flushed to terminal scrollback **before**"]
    #[doc = " the dynamic frame content (issue #233)."]
    pub fn static_log(&mut self, line: impl Into<String>) {
        let entry = self
            .named_states
            .entry(STATIC_LOG_KEY)
            .or_insert_with(|| Box::new(Vec::<String>::new()) as Box<dyn std::any::Any>);
        if let Some(buf) = entry.downcast_mut::<Vec<String>>() {
            buf.push(line.into());
        }
    }

    #[doc = " Drain and return the queued static-log lines for the current frame"]
    #[doc = " (issue #233). Used by tests / external backends to inspect what"]
    #[doc = " `ui.static_log(...)` emitted during a [`crate::TestBackend::render`]"]
    #[doc = " call."]
    pub fn take_static_log(&mut self) -> Vec<String> {
        if let Some(boxed) = self.named_states.get_mut(STATIC_LOG_KEY)
            && let Some(buf) = boxed.downcast_mut::<Vec<String>>()
        {
            return std::mem::take(buf);
        }
        Vec::new()
    }

    #[doc = " Publish a widget's keymap so the framework can show it in the help"]
    #[doc = " overlay (issue #236)."]
    pub fn publish_keymap(
        &mut self,
        name: &'static str,
        bindings: &'static [(&'static str, &'static str)],
    ) {
        let entry = self
            .named_states
            .entry(KEYMAP_REGISTRY_KEY)
            .or_insert_with(|| {
                Box::new(Vec::<crate::keymap::PublishedKeymap>::new()) as Box<dyn std::any::Any>
            });
        if let Some(vec) = entry.downcast_mut::<Vec<crate::keymap::PublishedKeymap>>() {
            vec.push(crate::keymap::PublishedKeymap::new(name, bindings));
        }
    }

    #[doc = " Return all keymaps published this frame (issue #236)."]
    pub fn published_keymaps(&self) -> &[crate::keymap::PublishedKeymap] {
        if let Some(boxed) = self.named_states.get(KEYMAP_REGISTRY_KEY)
            && let Some(vec) = boxed.downcast_ref::<Vec<crate::keymap::PublishedKeymap>>()
        {
            return vec;
        }
        &[]
    }

    #[doc = " Render an automatic keymap-help overlay listing every widget keymap"]
    #[doc = " published this frame (issue #236)."]
    pub fn keymap_help_overlay(&mut self, open: bool) {
        if !open {
            return;
        }

        let entries: Vec<crate::keymap::PublishedKeymap> = self.published_keymaps().to_vec();
        if entries.is_empty() {
            return;
        }

        let theme = self.theme;
        let _ = self.modal(|ui| {
            ui.styled("Keyboard shortcuts", Style::new().bold().fg(theme.primary));
            ui.text("");
            for entry in &entries {
                ui.styled(entry.name, Style::new().bold().fg(theme.text));
                for (key, desc) in entry.bindings {
                    let line = format!("  {key:<14}  {desc}");
                    ui.styled(line, Style::new().fg(theme.text_dim));
                }
                ui.text("");
            }
            ui.styled(
                "Press Esc / ? to close",
                Style::new().fg(theme.text_dim).italic(),
            );
        });
    }
}

use crate::{
    KEYMAP_REGISTRY_NAMED_STATE_KEY as KEYMAP_REGISTRY_KEY,
    STATIC_LOG_NAMED_STATE_KEY as STATIC_LOG_KEY,
};
