use super::*;

use std::io;
use std::io::IsTerminal;
use std::time::Duration;

use crate::clock::Instant;
use crate::{
    Color, ColorDepth, Context, Event, InlineTerminal, KeyCode, KeyModifiers, StaticOutput,
    Terminal, event,
};

#[doc = " Run the TUI loop with default configuration."]
#[cfg(feature = "crossterm")]
#[cfg_attr(docsrs, doc(cfg(feature = "crossterm")))]
pub fn run(f: impl FnMut(&mut Context)) -> io::Result<()> {
    run_with(RunConfig::default(), f)
}

#[cfg(feature = "crossterm")]
pub(super) fn validate_terminal_endpoints(
    stdin_is_terminal: bool,
    stdout_is_terminal: bool,
) -> io::Result<()> {
    if stdin_is_terminal && stdout_is_terminal {
        return Ok(());
    }

    let unavailable = match (stdin_is_terminal, stdout_is_terminal) {
        (false, false) => "stdin and stdout are not terminals",
        (false, true) => "stdin is not a terminal",
        (true, false) => "stdout is not a terminal",
        (true, true) => unreachable!("validated above"),
    };
    Err(io::Error::new(
        io::ErrorKind::NotConnected,
        format!("interactive SLT runtime unavailable: {unavailable}"),
    ))
}

#[cfg(feature = "crossterm")]
pub(super) fn ensure_interactive_terminal() -> io::Result<()> {
    validate_terminal_endpoints(io::stdin().is_terminal(), io::stdout().is_terminal())
}

#[cfg(feature = "crossterm")]
fn validate_inline_height(height: u32) -> io::Result<()> {
    if height == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "inline terminal height must be greater than zero",
        ));
    }
    Ok(())
}

#[cfg(feature = "crossterm")]
pub(crate) fn sanitize_terminal_text(input: &str) -> String {
    input
        .chars()
        .map(|ch| {
            if ch.is_control() || ('\u{80}'..='\u{9f}').contains(&ch) {
                '?'
            } else {
                ch
            }
        })
        .collect()
}

#[doc = " Run the TUI loop with custom configuration."]
#[cfg(feature = "crossterm")]
#[cfg_attr(docsrs, doc(cfg(feature = "crossterm")))]
pub fn run_with(config: RunConfig, f: impl FnMut(&mut Context)) -> io::Result<()> {
    if config.accessible {
        return run_accessible(&config, f, &mut Vec::new);
    }
    ensure_interactive_terminal()?;
    with_session_panic_hook(|| run_with_inner(config, f))
}

#[cfg(feature = "crossterm")]
fn run_with_inner(config: RunConfig, mut f: impl FnMut(&mut Context)) -> io::Result<()> {
    let color_depth = config.color_depth.unwrap_or_else(ColorDepth::detect);
    let mut term = Terminal::new(
        config.effective_mouse_mode(),
        config.kitty_keyboard,
        config.report_all_keys,
        color_depth,
    )?;
    term.apply_run_config(&config);
    if config.theme.bg != Color::Reset {
        term.theme_bg = Some(config.theme.bg);
    }
    #[cfg(unix)]
    let _suspend_guard = if config.handle_suspend {
        Some(install_suspend_handler(term.session_snapshot())?)
    } else {
        None
    };
    let mut events: Vec<Event> = Vec::new();
    let mut state = FrameState::default();

    loop {
        let frame_start = Instant::now();
        #[cfg(unix)]
        let resumed = drain_resume_redraw(&mut || term.handle_resize())?;
        #[cfg(not(unix))]
        let resumed = false;
        let (w, h) = term.size();
        let signals = LoopSignals {
            input: !events.is_empty(),
            resumed,
            woken: false,
        };
        if w > 0 && h > 0 && should_render(&mut state, &config, (w, h), signals, frame_start) {
            if !run_frame(
                &mut term,
                &mut state,
                &config,
                std::mem::take(&mut events),
                true,
                &mut f,
            )? {
                break;
            }
            record_frame_change(&mut state, &config, term.last_flush_changed());
            discard_static_log(&mut state, "full-screen run()");
            events = std::mem::take(&mut state.events_buf);
        }

        #[cfg(unix)]
        let suspend_snapshot = term.session_snapshot();
        #[cfg(unix)]
        let mut on_suspend = || suspend_current_session(suspend_snapshot);
        #[cfg(not(unix))]
        let mut on_suspend = || Ok(());

        let input_wait = idle_poll_wait(
            &state,
            &config,
            input_poll_wait(&state, term.size(), config.tick_rate),
        );
        if !poll_events(
            &mut events,
            &mut state,
            true,
            || event::poll(input_wait),
            &mut || term.handle_resize(),
            InputPolicy::fullscreen(&config),
            &mut on_suspend,
        )? {
            break;
        }

        sleep_for_fps_cap(
            config.max_fps,
            idle_fps_elapsed(&state, &config, frame_start),
        );
    }

    Ok(())
}

#[cfg(feature = "crossterm")]
pub(crate) fn localize_inline_events(
    term: &InlineTerminal,
    state: &mut FrameState,
    events: &mut Vec<Event>,
) {
    let origin = term.origin_row();
    if let Some(previous) = state.layout_feedback.origin_row {
        state.pending_input.retain_mut(|event| match event {
            Event::Mouse(mouse) => match mouse.y.checked_add(previous).and_then(|y| {
                let mut physical = mouse.clone();
                physical.y = y;
                term.localize_mouse(physical)
            }) {
                Some(local) => {
                    *mouse = local;
                    true
                }
                None => false,
            },
            _ => true,
        });
    }
    if let Some(previous) = state.layout_feedback.origin_row
        && previous != origin
    {
        state.layout_feedback.last_mouse_pos =
            state.layout_feedback.last_mouse_pos.and_then(|(x, y)| {
                y.checked_add(previous).and_then(|y| {
                    term.localize_mouse(event::MouseEvent::new(
                        event::MouseKind::Moved,
                        x,
                        y,
                        KeyModifiers::NONE,
                        None,
                        None,
                    ))
                    .map(|mouse| (mouse.x, mouse.y))
                })
            });
        state.layout_feedback.last_click_at = None;
        state.layout_feedback.last_click_pos = None;
        state.selection.clear();
    }
    state.layout_feedback.origin_row = Some(origin);
    events.retain_mut(|event| match event {
        Event::Mouse(mouse) => match term.localize_mouse(mouse.clone()) {
            Some(local) => {
                *mouse = local;
                true
            }
            None => false,
        },
        _ => true,
    });
}

#[doc = " Run the TUI in inline mode with default configuration."]
#[cfg(feature = "crossterm")]
#[cfg_attr(docsrs, doc(cfg(feature = "crossterm")))]
pub fn run_inline(height: u32, f: impl FnMut(&mut Context)) -> io::Result<()> {
    run_inline_with(height, RunConfig::default(), f)
}

#[doc = " Run the TUI in inline mode with custom configuration."]
#[cfg(feature = "crossterm")]
#[cfg_attr(docsrs, doc(cfg(feature = "crossterm")))]
pub fn run_inline_with(
    height: u32,
    config: RunConfig,
    f: impl FnMut(&mut Context),
) -> io::Result<()> {
    validate_inline_height(height)?;
    if config.accessible {
        return run_accessible(&config, f, &mut Vec::new);
    }
    ensure_interactive_terminal()?;
    with_session_panic_hook(|| run_inline_with_inner(height, config, f))
}

#[cfg(feature = "crossterm")]
fn run_inline_with_inner(
    height: u32,
    config: RunConfig,
    mut f: impl FnMut(&mut Context),
) -> io::Result<()> {
    let color_depth = config.color_depth.unwrap_or_else(ColorDepth::detect);
    let mut term = InlineTerminal::new(
        height,
        config.effective_inline_mouse_mode(),
        config.kitty_keyboard,
        config.report_all_keys,
        color_depth,
    )?;
    term.apply_run_config(&config);
    if config.theme.bg != Color::Reset {
        term.theme_bg = Some(config.theme.bg);
    }
    #[cfg(unix)]
    let _suspend_guard = if config.handle_suspend {
        Some(install_suspend_handler(term.session_snapshot())?)
    } else {
        None
    };
    let mut events: Vec<Event> = Vec::new();
    let mut state = FrameState::default();

    loop {
        let frame_start = Instant::now();
        #[cfg(unix)]
        let resumed = drain_resume_redraw(&mut || term.handle_resize())?;
        #[cfg(not(unix))]
        let resumed = false;
        let (w, h) = term.size();
        let signals = LoopSignals {
            input: !events.is_empty(),
            resumed,
            woken: false,
        };
        if w > 0 && h > 0 && should_render(&mut state, &config, (w, h), signals, frame_start) {
            localize_inline_events(&term, &mut state, &mut events);
            if !run_frame(
                &mut term,
                &mut state,
                &config,
                std::mem::take(&mut events),
                true,
                &mut f,
            )? {
                break;
            }
            record_frame_change(&mut state, &config, term.last_flush_changed());
            discard_static_log(&mut state, "run_inline()");
            events = std::mem::take(&mut state.events_buf);
        }

        #[cfg(unix)]
        let suspend_snapshot = term.session_snapshot();
        #[cfg(unix)]
        let mut on_suspend = || suspend_current_session(suspend_snapshot);
        #[cfg(not(unix))]
        let mut on_suspend = || Ok(());

        let input_wait = idle_poll_wait(
            &state,
            &config,
            input_poll_wait(&state, term.size(), config.tick_rate),
        );
        if !poll_events(
            &mut events,
            &mut state,
            true,
            || event::poll(input_wait),
            &mut || term.handle_resize(),
            InputPolicy::inline(&config),
            &mut on_suspend,
        )? {
            break;
        }

        sleep_for_fps_cap(
            config.max_fps,
            idle_fps_elapsed(&state, &config, frame_start),
        );
    }

    Ok(())
}

#[doc = " Run the TUI in static-output mode."]
#[cfg(feature = "crossterm")]
#[cfg_attr(docsrs, doc(cfg(feature = "crossterm")))]
pub fn run_static(
    output: &mut StaticOutput,
    dynamic_height: u32,
    f: impl FnMut(&mut Context),
) -> io::Result<()> {
    run_static_with(output, dynamic_height, RunConfig::default(), f)
}

#[doc = " Run the TUI in static-output mode with custom configuration."]
#[cfg(feature = "crossterm")]
#[cfg_attr(docsrs, doc(cfg(feature = "crossterm")))]
pub fn run_static_with(
    output: &mut StaticOutput,
    dynamic_height: u32,
    config: RunConfig,
    f: impl FnMut(&mut Context),
) -> io::Result<()> {
    validate_inline_height(dynamic_height)?;
    if config.accessible {
        return run_accessible(&config, f, &mut || output.drain_new());
    }
    ensure_interactive_terminal()?;
    with_session_panic_hook(|| run_static_with_inner(output, dynamic_height, config, f))
}

#[cfg(feature = "crossterm")]
fn run_static_with_inner(
    output: &mut StaticOutput,
    dynamic_height: u32,
    config: RunConfig,
    mut f: impl FnMut(&mut Context),
) -> io::Result<()> {
    let color_depth = config.color_depth.unwrap_or_else(ColorDepth::detect);
    let mut term = InlineTerminal::new(
        dynamic_height,
        config.effective_inline_mouse_mode(),
        config.kitty_keyboard,
        config.report_all_keys,
        color_depth,
    )?;
    term.write_scrollback(&output.drain_new())?;
    term.apply_run_config(&config);
    if config.theme.bg != Color::Reset {
        term.theme_bg = Some(config.theme.bg);
    }
    #[cfg(unix)]
    let _suspend_guard = if config.handle_suspend {
        Some(install_suspend_handler(term.session_snapshot())?)
    } else {
        None
    };

    let mut events: Vec<Event> = Vec::new();
    let mut state = FrameState::default();

    loop {
        let frame_start = Instant::now();
        #[cfg(unix)]
        let resumed = drain_resume_redraw(&mut || term.handle_resize())?;
        #[cfg(not(unix))]
        let resumed = false;
        let (w, h) = term.size();
        let signals = LoopSignals {
            input: !events.is_empty(),
            resumed,
            woken: false,
        };
        term.write_scrollback(&output.drain_new())?;
        if w > 0 && h > 0 && should_render(&mut state, &config, (w, h), signals, frame_start) {
            localize_inline_events(&term, &mut state, &mut events);
            let keep_running = run_frame(
                &mut term,
                &mut state,
                &config,
                std::mem::take(&mut events),
                true,
                &mut f,
            )?;
            if keep_running {
                record_frame_change(&mut state, &config, term.last_flush_changed());
            }
            for line in drain_static_log(&mut state) {
                output.println(line);
            }
            term.write_scrollback(&output.drain_new())?;
            if !keep_running {
                break;
            }
            events = std::mem::take(&mut state.events_buf);
        }

        #[cfg(unix)]
        let suspend_snapshot = term.session_snapshot();
        #[cfg(unix)]
        let mut on_suspend = || suspend_current_session(suspend_snapshot);
        #[cfg(not(unix))]
        let mut on_suspend = || Ok(());

        let input_wait = idle_poll_wait(
            &state,
            &config,
            input_poll_wait(&state, term.size(), config.tick_rate),
        );
        if !poll_events(
            &mut events,
            &mut state,
            true,
            || event::poll(input_wait),
            &mut || term.handle_resize(),
            InputPolicy::inline(&config),
            &mut on_suspend,
        )? {
            break;
        }

        sleep_for_fps_cap(
            config.max_fps,
            idle_fps_elapsed(&state, &config, frame_start),
        );
    }

    Ok(())
}

#[cfg(all(feature = "crossterm", test))]
pub(super) fn write_static_lines_to(
    stdout: &mut impl io::Write,
    lines: &[String],
) -> io::Result<()> {
    for line in lines {
        let safe = sanitize_terminal_text(line);
        stdout.write_all(safe.as_bytes())?;
        stdout.write_all(b"\r\n")?;
    }
    stdout.flush()
}

#[cfg(feature = "crossterm")]
pub(crate) fn drain_static_log(state: &mut FrameState) -> Vec<String> {
    if let Some(boxed) = state.named_states.get_mut(STATIC_LOG_NAMED_STATE_KEY)
        && let Some(buf) = boxed.downcast_mut::<Vec<String>>()
    {
        return std::mem::take(buf);
    }
    Vec::new()
}

#[cfg(feature = "crossterm")]
pub(super) fn discard_static_log(state: &mut FrameState, mode: &str) {
    let drained = drain_static_log(state);
    #[cfg(debug_assertions)]
    if !drained.is_empty() {
        #[expect(
            clippy::print_stderr,
            reason = "debug-build warning; the terminal is already restored here"
        )]
        {
            eprintln!(
                "[slt] {} static_log lines were dropped: {} runtime has no scrollback channel; use slt::run_static for streaming output",
                drained.len(),
                mode
            );
        }
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = (drained, mode);
    }
}

#[cfg(feature = "crossterm")]
#[inline]
pub(super) fn resize_invocations_for_batch(events: &[Event]) -> usize {
    usize::from(events.iter().any(|e| matches!(e, Event::Resize(_, _))))
}

#[cfg(feature = "crossterm")]
fn input_poll_wait(state: &FrameState, size: (u32, u32), idle: Duration) -> Duration {
    if size.0 > 0 && size.1 > 0 && !state.pending_input.is_empty() {
        Duration::ZERO
    } else {
        idle
    }
}

#[cfg(feature = "crossterm")]
#[derive(Clone, Copy)]
pub(super) struct InputPolicy {
    handle_ctrl_c: bool,
    handle_suspend: bool,
    mouse_mode: crate::MouseMode,
}

#[cfg(feature = "crossterm")]
impl InputPolicy {
    pub(super) fn fullscreen(config: &RunConfig) -> Self {
        Self {
            handle_ctrl_c: config.handle_ctrl_c,
            handle_suspend: config.handle_suspend,
            mouse_mode: config.effective_mouse_mode(),
        }
    }

    pub(super) fn inline(config: &RunConfig) -> Self {
        Self {
            mouse_mode: config.effective_inline_mouse_mode(),
            ..Self::fullscreen(config)
        }
    }
}

#[cfg(feature = "crossterm")]
pub(super) fn poll_events(
    events: &mut Vec<Event>,
    state: &mut FrameState,
    accept_input: bool,
    poll: impl FnOnce() -> io::Result<bool>,
    on_resize: &mut impl FnMut() -> io::Result<()>,
    policy: InputPolicy,
    on_suspend: &mut impl FnMut() -> io::Result<()>,
) -> io::Result<bool> {
    let InputPolicy {
        handle_ctrl_c,
        handle_suspend,
        mouse_mode,
    } = policy;
    let mut has_resize = false;
    let batch_start = events.len();

    fn process_ev(ev: &Event, has_resize: &mut bool) {
        *has_resize |= matches!(ev, Event::Resize(_, _));
    }

    if poll()? {
        let raw = event::read()?;
        let mut raw_events = 1;
        if let Some(ev) = event::from_crossterm(raw) {
            if handle_ctrl_c && is_ctrl_c(&ev) {
                return Ok(false);
            }
            if handle_suspend && is_ctrl_z(&ev) {
                on_suspend()?;
                return Ok(true);
            }
            process_ev(&ev, &mut has_resize);
            if accept_input && mouse_mode.admits(&ev) {
                events.push(ev);
            }
        }

        while raw_events < 256 && events.len() < 256 && event::poll(Duration::ZERO)? {
            let raw = event::read()?;
            raw_events += 1;
            if let Some(ev) = event::from_crossterm(raw) {
                if handle_ctrl_c && is_ctrl_c(&ev) {
                    return Ok(false);
                }
                if handle_suspend && is_ctrl_z(&ev) {
                    on_suspend()?;
                    return Ok(true);
                }
                process_ev(&ev, &mut has_resize);
                if accept_input && mouse_mode.admits(&ev) {
                    events.push(ev);
                }
            }
        }
    }

    if accept_input {
        debug_assert_eq!(
            usize::from(has_resize),
            resize_invocations_for_batch(&events[batch_start..]),
            "has_resize must agree with the coalescing helper"
        );
    }
    if has_resize {
        on_resize()?;
        state.idle.force();
    }

    if has_resize {
        clear_frame_layout_cache(state);
    }

    Ok(true)
}

#[cfg(feature = "crossterm")]
pub(super) fn is_ctrl_c(ev: &Event) -> bool {
    matches!(
        ev,
        Event::Key(event::KeyEvent {
            code: KeyCode::Char('c'),
            modifiers,
            kind: event::KeyEventKind::Press,
        }) if modifiers.contains(KeyModifiers::CONTROL)
    )
}

#[cfg(feature = "crossterm")]
pub(super) fn is_ctrl_z(ev: &Event) -> bool {
    matches!(
        ev,
        Event::Key(event::KeyEvent {
            code: KeyCode::Char('z'),
            modifiers,
            kind: event::KeyEventKind::Press,
        }) if modifiers.contains(KeyModifiers::CONTROL)
    )
}

#[cfg(feature = "crossterm")]
fn sleep_for_fps_cap(max_fps: Option<u32>, loop_elapsed: Duration) {
    if let Some(remaining) = fps_sleep_duration(max_fps, loop_elapsed) {
        std::thread::sleep(remaining);
    }
}

#[cfg(feature = "crossterm")]
pub(super) fn fps_sleep_duration(max_fps: Option<u32>, loop_elapsed: Duration) -> Option<Duration> {
    let fps = max_fps.filter(|fps| *fps > 0)?;
    let target = Duration::from_secs_f64(1.0 / fps as f64);
    (loop_elapsed < target).then(|| target - loop_elapsed)
}
