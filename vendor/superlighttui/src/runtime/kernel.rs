use super::*;

use std::io;

use crate::clock::Instant;
#[cfg(feature = "crossterm")]
use crate::terminal;
use crate::{Backend, Buffer, Context, Event, KeyCode, context, event, layout};

pub(crate) const STATIC_LOG_NAMED_STATE_KEY: &str = "__slt_static_log_pending";

pub(crate) const KEYMAP_REGISTRY_NAMED_STATE_KEY: &str = "__slt_keymap_registry";

pub(crate) fn clear_keymap_registry(state: &mut FrameState) {
    if let Some(boxed) = state.named_states.get_mut(KEYMAP_REGISTRY_NAMED_STATE_KEY)
        && let Some(vec) = boxed.downcast_mut::<Vec<crate::keymap::PublishedKeymap>>()
    {
        vec.clear();
    }
}

pub(crate) fn process_run_loop_event(ev: &Event, state: &mut FrameState, has_resize: &mut bool) {
    match ev {
        Event::Mouse(m) => {
            state.layout_feedback.last_mouse_pos = Some((m.x, m.y));
        }
        Event::FocusLost => {
            state.layout_feedback.last_mouse_pos = None;
            state.layout_feedback.last_click_at = None;
            state.layout_feedback.last_click_pos = None;
        }
        Event::Key(event::KeyEvent {
            code: KeyCode::F(12),
            kind: event::KeyEventKind::Press,
            modifiers,
        }) if modifiers.contains(event::KeyModifiers::CONTROL) => {
            state.diagnostics.inspector_mode = !state.diagnostics.inspector_mode;
        }
        Event::Key(event::KeyEvent {
            code: KeyCode::F(12),
            kind: event::KeyEventKind::Press,
            modifiers,
        }) if modifiers.contains(event::KeyModifiers::SHIFT) => {
            state.diagnostics.debug_layer = match state.diagnostics.debug_layer {
                DebugLayer::All => DebugLayer::TopMost,
                DebugLayer::TopMost => DebugLayer::BaseOnly,
                DebugLayer::BaseOnly => DebugLayer::All,
            };
        }
        Event::Key(event::KeyEvent {
            code: KeyCode::F(12),
            kind: event::KeyEventKind::Press,
            modifiers,
        }) if *modifiers == event::KeyModifiers::NONE => {
            state.diagnostics.debug_mode = !state.diagnostics.debug_mode;
        }
        Event::Resize(_, _) => {
            *has_resize = true;
        }
        _ => {}
    }
}

pub(crate) struct FrameKernelResult {
    pub(crate) should_quit: bool,
    #[cfg(feature = "crossterm")]
    clipboard_text: Option<String>,
    #[cfg(feature = "crossterm")]
    should_copy_selection: bool,
}

pub(crate) fn input_frame(state: &mut FrameState, mut events: Vec<Event>) -> Vec<Event> {
    fn navigation(event: &Event) -> bool {
        matches!(event, Event::Key(key) if key.kind == event::KeyEventKind::Press
            && matches!(key.code, event::KeyCode::Tab | event::KeyCode::BackTab))
    }
    fn press(event: &Event) -> bool {
        matches!(event, Event::Mouse(mouse) if matches!(mouse.kind, event::MouseKind::Down(_)))
    }
    if !state.pending_input.is_empty() {
        state.pending_input.extend(events.drain(..));
        let mut navigated = false;
        let mut pressed = false;
        while let Some(event) = state.pending_input.front() {
            let is_navigation = navigation(event);
            let is_press = press(event);
            if (navigated && !is_navigation) || (pressed && is_press) {
                break;
            }
            navigated |= is_navigation;
            pressed |= is_press;
            if let Some(event) = state.pending_input.pop_front() {
                events.push(event);
            }
        }
        return events;
    }
    let mut split = events.len();
    if let Some(first) = events.iter().position(navigation) {
        let end = first
            + events[first..]
                .iter()
                .take_while(|event| navigation(event))
                .count();
        split = end;
    }
    if let Some(first) = events.iter().position(press)
        && let Some(second) = events[first + 1..].iter().position(press)
    {
        split = split.min(first + 1 + second);
    }
    if split < events.len() {
        state.pending_input.extend(events.drain(split..));
    }
    events
}

pub(crate) fn run_frame_kernel(
    buffer: &mut Buffer,
    state: &mut FrameState,
    config: &RunConfig,
    size: (u32, u32),
    events: Vec<event::Event>,
    is_real_terminal: bool,
    f: &mut dyn FnMut(&mut context::Context),
) -> FrameKernelResult {
    crate::width::set_ambiguous_wide(config.ambiguous_wide);
    let mut events =
        if config.activation_boundaries && std::mem::take(&mut state.activation_settle_pending) {
            state.pending_input.extend(events);
            Vec::new()
        } else {
            input_frame(state, events)
        };
    let mut activation = false;
    if config.activation_boundaries {
        let boundary = events.iter().position(|event| match event {
            Event::Key(key) if key.kind == event::KeyEventKind::Press => {
                matches!(key.code, KeyCode::Enter | KeyCode::Esc | KeyCode::F(_))
                    || key.modifiers.contains(event::KeyModifiers::CONTROL)
                    || key.modifiers.contains(event::KeyModifiers::SUPER)
            }
            Event::Mouse(mouse) => {
                matches!(mouse.kind, event::MouseKind::Down(_))
                    || config.click_on_release && matches!(mouse.kind, event::MouseKind::Up(_))
            }
            _ => false,
        });
        if let Some(index) = boundary {
            activation = index == 0;
            state.activation_settle_pending = activation;
            let split = if index == 0 { 1 } else { index };
            for event in events.drain(split..).rev() {
                state.pending_input.push_front(event);
            }
        }
    }
    let frame_start = Instant::now();
    let now = state.diagnostics.clock_override.unwrap_or(frame_start);
    if let Some(previous) = state.diagnostics.frame_started {
        let interval = now.saturating_duration_since(previous);
        state.diagnostics.frame_interval = interval;
        if !interval.is_zero() {
            let fps = 1.0 / interval.as_secs_f32();
            state.diagnostics.fps_ema = if state.diagnostics.fps_ema == 0.0 {
                fps
            } else {
                state.diagnostics.fps_ema * 0.9 + fps * 0.1
            };
        }
    }
    state.diagnostics.frame_started = Some(now);
    let (w, h) = size;
    if state.layout_feedback.size != Some(size)
        || events
            .iter()
            .any(|event| matches!(event, Event::Resize(_, _)))
    {
        clear_frame_layout_cache(state);
    }
    state.layout_feedback.size = Some(size);
    let mut resized = false;
    for event in &events {
        process_run_loop_event(event, state, &mut resized);
    }
    clear_keymap_registry(state);
    state.pointer.configure(config);
    if !state.region_versions.is_empty() && events.iter().any(|e| matches!(e, Event::Resize(_, _)))
    {
        state.region_versions.clear();
    }
    let mut ctx = Context::new(events, w, h, state, config.theme);
    if activation {
        ctx.request_frame();
    }
    ctx.is_real_terminal = is_real_terminal;
    #[cfg(feature = "crossterm")]
    if is_real_terminal {
        ctx.capabilities = terminal::capabilities();
    }
    ctx.set_scroll_speed(config.scroll_speed);
    ctx.widget_theme = config.widget_theme;

    crate::anim::take_animation_frame_request();
    f(&mut ctx);
    if ctx.prev_modal_active && !ctx.rollback.modal_active {
        ctx.focus_index = ctx.rollback.modal_restore_index.take().unwrap_or(0);
    } else if ctx.rollback.modal_active
        && let Some((requested, resolved)) = ctx.rollback.modal_focus_rebase
        && ctx.focus_index == requested
    {
        ctx.focus_index = resolved;
    }
    ctx.process_focus_keys();
    ctx.finish_screen_focus();
    ctx.finish_focus_identity(&mut state.focus);
    ctx.render_notifications();
    ctx.emit_pending_tooltips();
    if crate::anim::take_animation_frame_request() {
        ctx.request_frame();
    }
    let (frame_request, frame_instant) = (ctx.frame_request.get(), ctx.frame_instant);

    debug_assert_eq!(
        ctx.rollback.overlay_depth, 0,
        "overlay depth must settle back to zero before layout"
    );
    debug_assert_eq!(
        ctx.rollback.group_count, 0,
        "group count must settle back to zero before layout"
    );
    debug_assert!(
        ctx.rollback.group_stack.is_empty(),
        "group stack must be empty before layout"
    );
    debug_assert!(
        ctx.rollback.text_color_stack.is_empty(),
        "text color stack must be empty before layout"
    );
    debug_assert!(
        ctx.pending_tooltips.is_empty(),
        "pending tooltips must be emitted before layout"
    );

    state
        .layout_arena
        .restore_strings(std::mem::take(&mut ctx.string_pool));

    if ctx.should_quit {
        state.pending_input.clear();
        reclaim_feedback(&mut ctx, state);
        reclaim_event_scratch(&mut ctx, state);
        state.hook_states = ctx.hook_states;
        state.named_states = ctx.named_states;
        state.keyed_states = ctx.keyed_states;
        state.chord_states = ctx.chord;
        let mut scheduler = ctx.scheduler;
        scheduler.gc_untouched();
        state.scheduler = scheduler;
        #[cfg(feature = "async")]
        {
            ctx.async_tasks.maintain();
            state.async_tasks = ctx.async_tasks;
        }
        state.screen_hook_map = ctx.screen_hook_map;
        state.diagnostics.notification_queue = ctx.rollback.notification_queue;
        state.diagnostics.debug_layer = ctx.debug_layer;
        state.diagnostics.inspector_mode = ctx.inspector_mode;
        state.focus.prev_focus_index = ctx.rollback.focused_widget_id;
        state.focus.focus_name_map_prev = ctx.focus_name_map;
        state.focus.pending_focus_name = ctx.pending_focus_name;
        ctx.deferred_draws.clear();
        state.context_stack_buf = std::mem::take(&mut ctx.context_stack);
        state.deferred_draws_buf = std::mem::take(&mut ctx.deferred_draws);
        state.group_stack_buf = std::mem::take(&mut ctx.rollback.group_stack);
        state.text_color_stack_buf = std::mem::take(&mut ctx.rollback.text_color_stack);
        state.pending_tooltips_buf = std::mem::take(&mut ctx.pending_tooltips);
        state.hovered_groups_buf = std::mem::take(&mut ctx.hovered_groups);
        state.region_versions = std::mem::take(&mut ctx.region_versions_cur);
        state.region_versions_buf = std::mem::take(&mut ctx.region_versions_prev);
        ctx.commands.clear();
        state.commands_buf = std::mem::take(&mut ctx.commands);
        #[cfg(feature = "crossterm")]
        let clipboard_text = ctx.clipboard_text.take();
        #[cfg(feature = "crossterm")]
        let should_copy_selection = false;
        return FrameKernelResult {
            should_quit: true,
            #[cfg(feature = "crossterm")]
            clipboard_text,
            #[cfg(feature = "crossterm")]
            should_copy_selection,
        };
    }
    state.focus.prev_modal_active = ctx.rollback.modal_active;
    state.focus.prev_modal_focus_start = ctx.rollback.modal_focus_start;
    state.focus.prev_modal_focus_count = ctx.rollback.modal_focus_count;
    state.focus.prev_modal_id = ctx.rollback.modal_id;
    state.focus.modal_restore_index = ctx.rollback.modal_restore_index;
    #[cfg(feature = "crossterm")]
    let clipboard_text = ctx.clipboard_text.take();
    #[cfg(not(feature = "crossterm"))]
    let _clipboard_text = ctx.clipboard_text.take();

    ctx.claim_draggable_presses();
    #[cfg(feature = "crossterm")]
    let should_copy_selection = {
        let selection = terminal::track_selection(
            &mut state.selection,
            &ctx.events,
            &ctx.consumed,
            &state.layout_feedback.prev_content_map,
            terminal::ScrollView::new(&ctx.prev_geometry, &ctx.prev_scroll_rects, size.1),
            config.text_selection && !ctx.text_pointer_capture,
        );
        state.pointer.selection_autoscroll = selection.autoscroll;
        selection.should_copy
    };

    state.focus.focus_index = ctx.focus_index;
    state.focus.prev_focus_count = ctx.rollback.focus_count;

    let scroll_policies = std::mem::take(&mut ctx.pointer.scroll_policies);
    let mut tree = layout::build_tree_in(&mut ctx.commands, &mut state.layout_arena);
    let area = crate::rect::Rect::new(0, 0, w, h);
    layout::compute(&mut tree, area);

    reclaim_feedback(&mut ctx, state);
    let mut fd = std::mem::take(&mut state.frame_data);
    fd.swap_feedback(&mut state.layout_feedback);
    layout::collect_all(&tree, &mut fd);
    let mut adjusted = state
        .focus
        .scroll
        .prepare(ctx.rollback.focused_widget_id, &fd.geometry);
    adjusted |= state
        .focus
        .scroll
        .anchor(&tree, &fd.geometry, &scroll_policies);
    if adjusted {
        layout::apply_scroll_adjustments(&mut tree, &state.focus.scroll.pending);
        layout::collect_all(&tree, &mut fd);
    }
    state.focus.scroll.record_anchors(&fd.geometry);
    state.pointer.scroll_policy_buf = scroll_policies;
    debug_assert_eq!(
        fd.scroll_infos.len(),
        fd.scroll_rects.len(),
        "scroll feedback vectors must stay aligned"
    );
    fd.swap_feedback(&mut state.layout_feedback);
    let mut raw_rects = std::mem::take(&mut fd.raw_draw_rects);
    layout::render(&tree, buffer);
    if ctx
        .rollback
        .focused_widget_id
        .is_some_and(|rendered| rendered != ctx.focus_index % ctx.rollback.focus_count.max(1))
    {
        buffer.cursor_pos = None;
    }
    let mut deferred_draw_panic = None;
    for rdr in raw_rects.drain(..) {
        if rdr.rect.width == 0 || rdr.rect.height == 0 {
            continue;
        }
        let Some(cb) = ctx
            .deferred_draws
            .get_mut(rdr.draw_id)
            .and_then(|c| c.take())
        else {
            continue;
        };
        let result = context::invoke_deferred_draw(
            buffer,
            rdr.rect,
            rdr.left_clip_cols,
            rdr.top_clip_rows,
            rdr.original_width,
            rdr.original_height,
            cb,
        );
        buffer.mark_touched_rect(rdr.rect);
        if let Err(panic) = result {
            deferred_draw_panic = Some(panic);
            break;
        }
    }
    raw_rects.clear();
    fd.raw_draw_rects = raw_rects;
    state.frame_data = fd;
    debug_assert!(
        buffer.kitty_clip_info_stack.is_empty(),
        "kitty_clip_info_stack must be empty at end of frame"
    );
    debug_assert!(
        buffer.kitty_horizontal_clip_stack.is_empty(),
        "kitty_horizontal_clip_stack must be empty at end of frame"
    );
    reclaim_event_scratch(&mut ctx, state);
    state.hook_states = ctx.hook_states;
    state.named_states = ctx.named_states;
    state.keyed_states = ctx.keyed_states;
    state.chord_states = ctx.chord;
    let mut scheduler = ctx.scheduler;
    scheduler.gc_untouched();
    state.scheduler = scheduler;
    #[cfg(feature = "async")]
    {
        ctx.async_tasks.maintain();
        state.async_tasks = ctx.async_tasks;
    }
    state.screen_hook_map = ctx.screen_hook_map;
    state.diagnostics.notification_queue = ctx.rollback.notification_queue;
    state.diagnostics.debug_layer = ctx.debug_layer;
    state.diagnostics.inspector_mode = ctx.inspector_mode;
    state.focus.prev_focus_index = ctx.rollback.focused_widget_id;
    state.focus.focus_name_map_prev = ctx.focus_name_map;
    state.focus.pending_focus_name = ctx.pending_focus_name;

    ctx.deferred_draws.clear();
    state.context_stack_buf = std::mem::take(&mut ctx.context_stack);
    state.deferred_draws_buf = std::mem::take(&mut ctx.deferred_draws);
    state.group_stack_buf = std::mem::take(&mut ctx.rollback.group_stack);
    state.text_color_stack_buf = std::mem::take(&mut ctx.rollback.text_color_stack);
    state.pending_tooltips_buf = std::mem::take(&mut ctx.pending_tooltips);
    state.hovered_groups_buf = std::mem::take(&mut ctx.hovered_groups);
    state.region_versions = std::mem::take(&mut ctx.region_versions_cur);
    state.region_versions_buf = std::mem::take(&mut ctx.region_versions_prev);
    state.commands_buf = std::mem::take(&mut ctx.commands);

    let frame_time = frame_start.elapsed();
    state.diagnostics.render_duration = frame_time;
    let frame_time_us = frame_time.as_micros().min(u128::from(u64::MAX)) as u64;
    if state.diagnostics.debug_mode {
        layout::render_debug_overlay(
            &tree,
            buffer,
            frame_time_us,
            state.diagnostics.fps_ema,
            state.diagnostics.debug_layer,
        );
    }
    if state.diagnostics.inspector_mode {
        let focus = layout::InspectorFocus {
            focus_index: state.focus.focus_index,
            focus_count: state.focus.prev_focus_count,
            names: &state.focus.focus_name_map_prev,
            theme: &config.theme,
        };
        layout::render_inspector(&tree, buffer, &focus);
    }
    state.layout_arena.recycle(tree);

    if !config.idle_redraw {
        schedule_wake(state, frame_request, frame_instant);
    }

    if let Some(panic) = deferred_draw_panic {
        std::panic::resume_unwind(panic);
    }

    FrameKernelResult {
        should_quit: false,
        #[cfg(feature = "crossterm")]
        clipboard_text,
        #[cfg(feature = "crossterm")]
        should_copy_selection,
    }
}

fn reclaim_feedback(ctx: &mut Context, state: &mut FrameState) {
    ctx.reclaim_pointer(state);
    state.layout_feedback.geometry = std::mem::take(&mut ctx.prev_geometry);
    state.focus.scroll.pending = std::mem::take(&mut ctx.pending_scroll);
    state.layout_feedback.prev_scroll_infos = std::mem::take(&mut ctx.prev_scroll_infos);
    state.layout_feedback.prev_scroll_rects = std::mem::take(&mut ctx.prev_scroll_rects);
    state.layout_feedback.prev_hit_map = std::mem::take(&mut ctx.prev_hit_map);
    state.layout_feedback.prev_allocated_areas = std::mem::take(&mut ctx.prev_allocated_areas);
    state.layout_feedback.prev_group_rects = std::mem::take(&mut ctx.prev_group_rects);
    state.layout_feedback.prev_focus_groups = std::mem::take(&mut ctx.prev_focus_groups);
}

fn reclaim_event_scratch(ctx: &mut Context, state: &mut FrameState) {
    state.focus.screen_ranges = std::mem::take(&mut ctx.screen_focus_ranges);
    ctx.screen_focus_scopes.clear();
    state.focus.screen_scopes_buf = std::mem::take(&mut ctx.screen_focus_scopes);
    ctx.events.clear();
    ctx.consumed.clear();
    state.events_buf = std::mem::take(&mut ctx.events);
    state.consumed_buf = std::mem::take(&mut ctx.consumed);
    state.focus.focus_name_map_buf = std::mem::take(&mut ctx.focus_name_map_prev);
    ctx.geometry_stack.clear();
    state.geometry_stack_buf = std::mem::take(&mut ctx.geometry_stack);
}

pub(crate) fn run_frame(
    term: &mut impl Backend,
    state: &mut FrameState,
    config: &RunConfig,
    events: Vec<event::Event>,
    terminal_side_effects: bool,
    f: &mut impl FnMut(&mut context::Context),
) -> io::Result<bool> {
    let size = term.size();
    let kernel = run_frame_kernel(
        term.buffer_mut(),
        state,
        config,
        size,
        events,
        terminal_side_effects,
        f,
    );
    if kernel.should_quit {
        return Ok(false);
    }

    #[cfg(feature = "crossterm")]
    if state.selection.active {
        terminal::apply_selection_overlay_in(
            term.buffer_mut(),
            &state.selection,
            &state.layout_feedback.prev_content_map,
            terminal::ScrollView::new(
                &state.layout_feedback.geometry,
                &state.layout_feedback.prev_scroll_rects,
                size.1,
            ),
        );
    }
    #[cfg(feature = "crossterm")]
    if terminal_side_effects {
        let mut effects = terminal::FrameEffects::default();
        if kernel.should_copy_selection {
            let text = terminal::extract_selection_text_in(
                term.buffer_mut(),
                &state.selection,
                &state.layout_feedback.prev_content_map,
                terminal::ScrollView::new(
                    &state.layout_feedback.geometry,
                    &state.layout_feedback.prev_scroll_rects,
                    size.1,
                ),
            );
            if !text.is_empty() {
                effects.clipboard.push(text);
            }
            state.selection.clear();
        }
        effects.clipboard.extend(kernel.clipboard_text);
        effects.meta = context::terminal_meta(&state.named_states)
            .cloned()
            .unwrap_or_default();
        if effects.meta.title.is_none() {
            effects.meta.title.clone_from(&config.title);
        }
        effects.meta.pointer_shape = if config.pointer_shapes {
            state
                .pointer
                .pointer_wanted
                .filter(|shape| *shape != crate::PointerShape::Default)
        } else {
            None
        };
        effects.clipboard_options = terminal::ClipboardOptions {
            passthrough: config.clipboard_passthrough,
            max_bytes: config.clipboard_max_bytes,
        };
        terminal::stage_frame_effects(effects);
    }
    context::store_clipboard_status(&mut state.named_states, None);

    let flush_start = Instant::now();
    term.flush()?;
    state.diagnostics.flush_duration = flush_start.elapsed();
    #[cfg(feature = "crossterm")]
    if terminal_side_effects && let Some(status) = terminal::take_clipboard_status() {
        context::store_clipboard_status(&mut state.named_states, Some(status));
        state.idle.force();
    }
    state.diagnostics.tick = state.diagnostics.tick.wrapping_add(1);

    Ok(true)
}

pub(crate) fn clear_frame_layout_cache(state: &mut FrameState) {
    state.layout_feedback.geometry.clear();
    state.focus.scroll.invalidate();
    state.layout_feedback.prev_hit_map.clear();
    state.layout_feedback.prev_hit_meta.clear();
    state.pointer.reset_capture();
    state.layout_feedback.prev_allocated_areas.clear();
    state.layout_feedback.prev_group_rects.clear();
    state.layout_feedback.prev_content_map.clear();
    state.layout_feedback.prev_focus_rects.clear();
    state.layout_feedback.prev_focus_groups.clear();
    state.layout_feedback.prev_scroll_infos.clear();
    state.layout_feedback.prev_scroll_rects.clear();
    state.layout_feedback.last_mouse_pos = None;
    state.layout_feedback.last_click_at = None;
    state.layout_feedback.last_click_pos = None;
    #[cfg(feature = "crossterm")]
    state.selection.clear();
    state.region_versions.clear();
}
