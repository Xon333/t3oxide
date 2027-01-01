use crate::clock::Instant;

use super::FrameState;
#[cfg(feature = "crossterm")]
use super::RunConfig;

#[derive(Default)]
#[cfg_attr(
    not(feature = "crossterm"),
    expect(
        dead_code,
        reason = "idle skipping is driven by the crossterm run loop, which is compiled out"
    )
)]
pub(crate) struct IdleState {
    rendered: bool,
    signalled: bool,
    follow_up: bool,
    forced: bool,
    next_tick: bool,
    deadline: Option<Instant>,
    last_render: Option<Instant>,
}

#[cfg(feature = "crossterm")]
impl IdleState {
    pub(crate) fn force(&mut self) {
        self.forced = true;
    }
}

#[cfg(feature = "crossterm")]
#[derive(Clone, Copy, Default)]
pub(crate) struct LoopSignals {
    #[doc = " Input events are waiting for the next frame."]
    pub input: bool,
    #[doc = " A `SIGCONT` resume repainted the screen."]
    pub resumed: bool,
    #[doc = " Async messages, a task completion or a sender wake arrived."]
    pub woken: bool,
}

#[cfg(feature = "crossterm")]
pub(crate) fn should_render(
    state: &mut FrameState,
    config: &RunConfig,
    size: (u32, u32),
    signals: LoopSignals,
    now: Instant,
) -> bool {
    if config.idle_redraw {
        return true;
    }
    let idle = &state.idle;
    let signalled = !idle.rendered
        || idle.forced
        || signals.input
        || signals.resumed
        || signals.woken
        || !state.pending_input.is_empty()
        || state.layout_feedback.size != Some(size)
        || idle.next_tick
        || idle.deadline.is_some_and(|at| at <= now);
    let render = signalled || idle.follow_up;
    if render {
        let idle = &mut state.idle;
        idle.rendered = true;
        idle.signalled = signalled;
        idle.forced = false;
        idle.follow_up = false;
        idle.next_tick = false;
        idle.deadline = None;
        idle.last_render = Some(now);
    }
    render
}

#[cfg(feature = "crossterm")]
pub(crate) fn idle_fps_elapsed(
    state: &FrameState,
    config: &RunConfig,
    iteration_start: Instant,
) -> std::time::Duration {
    let since = if config.idle_redraw {
        iteration_start
    } else {
        state.idle.last_render.unwrap_or(iteration_start)
    };
    since.elapsed()
}

#[cfg(feature = "crossterm")]
pub(crate) fn idle_poll_wait(
    state: &FrameState,
    config: &RunConfig,
    tick_wait: std::time::Duration,
) -> std::time::Duration {
    if config.idle_redraw || state.idle.follow_up || state.idle.next_tick {
        return tick_wait;
    }
    match state.idle.deadline {
        Some(at) => tick_wait.min(at.saturating_duration_since(Instant::now())),
        None => tick_wait,
    }
}

#[cfg(all(feature = "crossterm", feature = "async"))]
pub(crate) fn async_idle_wait(
    state: &FrameState,
    config: &RunConfig,
    tick_wait: std::time::Duration,
    now: Instant,
) -> Option<std::time::Duration> {
    if config.idle_redraw {
        return Some(tick_wait);
    }
    let idle = &state.idle;
    if idle.forced {
        return Some(std::time::Duration::ZERO);
    }
    let deadline = idle.deadline.map(|at| at.saturating_duration_since(now));
    if idle.follow_up || idle.next_tick {
        Some(deadline.map_or(tick_wait, |delay| delay.min(tick_wait)))
    } else {
        deadline
    }
}

pub(crate) fn schedule_wake(state: &mut FrameState, requested: Option<Instant>, now: Instant) {
    let mut next_tick = false;
    let mut deadline: Option<Instant> = None;
    let mut at = |instant: Instant| {
        if instant <= now {
            next_tick = true;
        } else {
            deadline = Some(deadline.map_or(instant, |current| current.min(instant)));
        }
    };
    if let Some(requested) = requested {
        at(requested);
    }

    if !state.diagnostics.notification_queue.is_empty()
        || !state.chord_states.pending.is_empty()
        || state.pointer.selection_autoscroll.is_some()
    {
        at(now);
    }
    if let Some(name) = state.focus.pending_focus_name.as_deref()
        && state.focus.focus_name_map_prev.contains_key(name)
    {
        at(now);
    }

    for slot in state
        .scheduler
        .named
        .values()
        .chain(state.scheduler.keyed.values())
    {
        if let Some(deadline) = scheduler_deadline(slot) {
            at(deadline);
        }
    }

    let pointer = &state.pointer;
    if let Some((Some(_), since)) = pointer.hover_tracked
        && !pointer.tooltip_delay.is_zero()
        && let Some(deadline) = since.checked_add(pointer.tooltip_delay)
        && deadline > now
    {
        at(deadline);
    }
    if let (Some(timeout), Some(last), Some(_)) = (
        pointer.hover_timeout,
        pointer.last_motion,
        state.layout_feedback.last_mouse_pos,
    ) && let Some(deadline) = last.checked_add(timeout)
    {
        at(deadline);
    }

    state.idle.next_tick = next_tick;
    state.idle.deadline = deadline;
}

fn scheduler_deadline(slot: &crate::widgets::SchedulerSlot) -> Option<Instant> {
    use crate::widgets::SchedKind;
    match slot.kind {
        SchedKind::Once { dur, fired: false } => slot.started.checked_add(dur),
        SchedKind::Every { interval, last } => last.checked_add(interval),
        SchedKind::Debounce {
            dur,
            quiet_started,
            fired: false,
        } => quiet_started.checked_add(dur),
        _ => None,
    }
}

#[cfg(feature = "crossterm")]
pub(crate) fn record_frame_change(state: &mut FrameState, config: &RunConfig, changed: bool) {
    if config.idle_redraw {
        return;
    }
    let idle = &mut state.idle;
    idle.follow_up = idle.signalled || changed;
}

#[cfg(test)]
#[cfg(feature = "crossterm")]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::{Buffer, Context, Rect, SpinnerState, Tween};

    fn skip_config() -> RunConfig {
        RunConfig::default().idle_redraw(false)
    }

    fn frame(
        state: &mut FrameState,
        config: &RunConfig,
        now: Instant,
        mut f: impl FnMut(&mut Context),
    ) -> Buffer {
        let mut buffer = Buffer::empty(Rect::new(0, 0, 40, 5));
        state.diagnostics.clock_override = Some(now);
        let _ = super::super::run_frame_kernel(
            &mut buffer,
            state,
            config,
            (40, 5),
            Vec::new(),
            false,
            &mut f,
        );
        buffer
    }

    #[test]
    fn static_frame_requests_nothing() {
        let mut state = FrameState::default();
        frame(&mut state, &skip_config(), Instant::now(), |ui| {
            ui.text("static");
        });
        assert!(!state.idle.next_tick);
        assert_eq!(state.idle.deadline, None);
    }

    #[test]
    fn animated_widgets_request_the_next_tick() {
        let config = skip_config();
        let now = Instant::now();
        let spinner = SpinnerState::dots();
        let mut state = FrameState::default();
        frame(&mut state, &config, now, |ui| {
            ui.spinner(&spinner);
        });
        assert!(state.idle.next_tick, "spinner");

        let mut tween = Tween::new(0.0, 1.0, 3);
        let mut state = FrameState::default();
        frame(&mut state, &config, now, |ui| {
            let _ = tween.value(ui.tick());
        });
        assert!(state.idle.next_tick, "running tween");
        let _ = tween.value(10);
        frame(&mut state, &config, now, |ui| {
            let _ = tween.value(ui.tick());
        });
        assert!(!state.idle.next_tick, "finished tween");

        let mut state = FrameState::default();
        frame(&mut state, &config, now, |ui| {
            let _ = ui.animate_bool_keyed("row-1", false);
        });
        assert!(!state.idle.next_tick, "settled keyed animation");
        frame(&mut state, &config, now, |ui| {
            let _ = ui.animate_bool_keyed("row-1", true);
        });
        assert!(state.idle.next_tick, "running keyed animation");

        let mut state = FrameState::default();
        frame(&mut state, &config, now, |ui| {
            ui.notify("saved", crate::ToastLevel::Info);
        });
        assert!(state.idle.next_tick, "notification expiry counts ticks");
    }

    #[test]
    fn delayed_requests_and_timers_set_the_earliest_deadline() {
        let now = Instant::now();
        let mut state = FrameState::default();
        frame(&mut state, &skip_config(), now, |ui| {
            ui.request_frame_after(Duration::from_millis(400));
            let _ = ui.schedule("later", Duration::from_millis(250));
            ui.request_frame_after(Duration::from_secs(5));
        });
        assert!(!state.idle.next_tick);
        assert_eq!(state.idle.deadline, Some(now + Duration::from_millis(250)));
    }

    #[test]
    fn default_config_keeps_no_idle_bookkeeping() {
        let spinner = SpinnerState::dots();
        let mut state = FrameState::default();
        let config = RunConfig::default();
        frame(&mut state, &config, Instant::now(), |ui| {
            ui.spinner(&spinner);
        });
        assert!(!state.idle.next_tick);
        let idle = LoopSignals::default();
        assert!(should_render(
            &mut state,
            &config,
            (40, 5),
            idle,
            Instant::now()
        ));
    }

    fn flushed_frame(
        term: &mut crate::Terminal,
        state: &mut FrameState,
        config: &RunConfig,
        text: &'static str,
    ) -> bool {
        let mut f = |ui: &mut Context| {
            ui.text(text);
        };
        assert!(super::super::run_frame(term, state, config, Vec::new(), false, &mut f).unwrap());
        record_frame_change(state, config, term.last_flush_changed());
        term.last_flush_changed()
    }

    #[test]
    fn loop_renders_for_signals_and_follow_ups_only() {
        let config = skip_config();
        let size = (40, 5);
        let now = Instant::now();
        let mut term = crate::Terminal::with_sink(40, 5, crate::ColorDepth::TrueColor);
        let mut state = FrameState::default();
        let idle = LoopSignals::default();

        assert!(should_render(&mut state, &config, size, idle, now));
        assert!(flushed_frame(&mut term, &mut state, &config, "same"));
        assert!(should_render(&mut state, &config, size, idle, now));
        assert!(!flushed_frame(&mut term, &mut state, &config, "same"));
        assert!(!should_render(&mut state, &config, size, idle, now));

        let input = LoopSignals {
            input: true,
            ..LoopSignals::default()
        };
        assert!(should_render(&mut state, &config, size, input, now));
        state.idle.deadline = Some(now + Duration::from_millis(5));
        assert!(!should_render(&mut state, &config, size, idle, now));
        let later = now + Duration::from_millis(5);
        assert!(should_render(&mut state, &config, size, idle, later));
        assert!(should_render(&mut state, &config, (41, 5), idle, now));
    }

    #[test]
    fn changed_output_keeps_follow_ups_running() {
        let config = skip_config();
        let now = Instant::now();
        let mut term = crate::Terminal::with_sink(40, 5, crate::ColorDepth::TrueColor);
        let mut state = FrameState::default();
        let idle = LoopSignals::default();
        assert!(should_render(&mut state, &config, (40, 5), idle, now));
        flushed_frame(&mut term, &mut state, &config, "one");
        assert!(should_render(&mut state, &config, (40, 5), idle, now));
        assert!(flushed_frame(&mut term, &mut state, &config, "two"));
        assert!(
            should_render(&mut state, &config, (40, 5), idle, now),
            "output changed on a follow-up frame"
        );
        assert!(!flushed_frame(&mut term, &mut state, &config, "two"));
        assert!(!should_render(&mut state, &config, (40, 5), idle, now));
    }
}
