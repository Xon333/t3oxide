//! SLT owns terminal input, focus, output and lifecycle; workers carry native data only.
use super::*;
use crate::{
    rex::Placement,
    slt_ui::{self, Action, SurfaceState},
};

struct SessionController {
    app: Option<App>,
    return_app: Sender<App>,
}

impl SessionController {
    fn app(&mut self) -> &mut App {
        self.app.as_mut().expect("SLT callback owns the controller")
    }
}

impl Drop for SessionController {
    fn drop(&mut self) {
        if !thread::panicking()
            && let Some(app) = self.app.take()
        {
            let _ = self.return_app.try_send(app);
        }
    }
}

impl App {
    pub(super) fn preserve_open_form(&mut self) -> Result<()> {
        if self.is_read_only_pane() {
            return Ok(());
        }
        self.flush_form()?;
        self.save_question_draft()?;
        self.preserve_workspace_position()
    }

    pub(super) fn flush_form(&mut self) -> Result<()> {
        self.form_save_at = None;
        if let Some(DialogKind::Text(target)) =
            self.dialog.as_ref().map(|dialog| dialog.kind.clone())
        {
            let text = self.modal_editor.clone();
            self.preserve_form_edit(&target, &text)?;
        }
        Ok(())
    }

    pub(super) fn run_slt(mut self) -> Result<()> {
        if matches!(
            self.args.rex_view,
            PaneView::Conversation | PaneView::Browse | PaneView::Scratchpad
        ) {
            self.refresh(false, false)?;
        }
        if !self.args.thread.is_empty() {
            self.open(
                self.creation_profile.context("--thread requires --env")?,
                self.args.thread.clone(),
            )?;
        }
        let selected_theme = if self.args.theme.is_empty() {
            self.state.snapshot()["sltTheme"]
                .as_str()
                .and_then(|name| name.parse::<theme::Choice>().ok())
                .unwrap_or_default()
        } else {
            self.args.theme.parse()?
        };
        match selected_theme.load(&self.args.config) {
            Ok(theme) => self.theme = theme,
            Err(error) if self.args.theme.is_empty() => self.error(error),
            Err(error) => return Err(error),
        }
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()?;
        let mut hangup = if rex::is_available() {
            let _runtime = runtime.enter();
            Some(tokio::signal::unix::signal(
                tokio::signal::unix::SignalKind::hangup(),
            )?)
        } else {
            None
        };
        let outcome = loop {
            let (mouse, rx) = (self.mouse, self.rx.clone());
            let (return_app, returned) = bounded(1);
            let mut controller = SessionController {
                app: Some(self),
                return_app,
            };
            let config = ::slt::RunConfig::default()
                .title("T3oxide")
                .mouse(mouse)
                .kitty_keyboard(true)
                // The reader otherwise exits on Ctrl+C before a focused editor
                // can consume a selection copy. Explicit Quit remains Ctrl+Q.
                .handle_ctrl_c(false)
                .activation_boundaries(true)
                .idle_redraw(false)
                .max_fps(60);
            let dashboard_interval = Duration::from_secs(60);
            let repo = std::env::var_os("T3OXIDE_GITHUB_REPO")
                .map(|value| value.to_string_lossy().into_owned());
            let mut github = crate::github_queue::GithubQueue::new(
                repo.as_deref().filter(|value| !value.is_empty()),
            );
            let mut schedules_changed = true;
            let mut schedule_scope = None;
            let mut next_github_refresh = Instant::now();
            let mut next_dashboard_refresh = Instant::now() + dashboard_interval;
            #[cfg(feature = "bench-trace")]
            let mut first_draw = crate::bench_trace::enabled();
            let session = runtime.block_on(async {
                let run =
                    ::slt::run_async_with(config, move |ui, events: &mut Vec<Background>| {
                        #[cfg(feature = "bench-trace")]
                        let draw_start = first_draw.then(Instant::now);
                        let app = controller.app();
                        schedules_changed |= events
                            .iter()
                            .any(|e| matches!(e, Background::ScheduledTasks { .. }));
                        for event in events.drain(..) {
                            if let Err(error) = app.handle(event) {
                                app.error(error);
                            }
                        }
                        match app.snooze_wake_delay(time::OffsetDateTime::now_utc()) {
                            Ok(Some(delay)) => ui.request_frame_after(delay),
                            Ok(None) => {}
                            Err(error) => app.error(error),
                        }
                        if app
                            .save_at
                            .is_some_and(|deadline| Instant::now() >= deadline)
                            && let Err(error) = app.schedule_save()
                        {
                            app.draft_error = error.to_string();
                            app.save_at = Some(Instant::now() + Duration::from_millis(500));
                            app.error(error);
                        }
                        if app
                            .form_save_at
                            .is_some_and(|deadline| Instant::now() >= deadline)
                            && let Err(error) = app.flush_form()
                        {
                            app.error(error);
                        }
                        if let Err(error) = app.open_pending_question() {
                            app.error(error);
                        }
                        if let Err(error) = app.open_initial_companion() {
                            app.error(error);
                        }
                        match app.check_leaf_returns() {
                            Ok(Some(delay)) => ui.request_frame_after(delay),
                            Ok(None) => (),
                            Err(error) => app.error(error),
                        }
                        let start_attention = app.args.mode == "b";
                        let state = ui.use_state_keyed("t3oxide.surface", || {
                            let mut state = SurfaceState::new();
                            state.attention_mode = start_attention;
                            state
                        });
                        let mut surface = std::mem::take(state.get_mut(ui));
                        if app.quit {
                            ui.quit();
                            return;
                        }
                        // Keep the draft in the controller between frames so teardown can flush
                        // the last edit even if the terminal closes without another callback.
                        std::mem::swap(&mut surface.scratchpad.session, &mut app.scratchpad);
                        let launcher = matches!(
                            app.args.rex_view,
                            PaneView::Conversation | PaneView::Scratchpad
                        ) && app.active.is_none()
                            && app.lane == "Browse"
                            && app.filter.is_empty()
                            && !app.server_search
                            && app.dialog.is_none()
                            && !surface.browse_open
                            && !surface.attention_mode;
                        if launcher {
                            surface.scratchpad.float_available = rex::is_available();
                            if let Ok(Some(delay)) = surface
                                .scratchpad
                                .tick(&app.state)
                                .map_err(|error| app.error(error))
                            {
                                ui.request_frame_after(delay);
                            }
                            if std::mem::take(&mut schedules_changed) || schedule_scope != app.scope
                            {
                                app.update_dashboard_schedules(&mut surface.queue);
                                schedule_scope = app.scope;
                            }
                            match &mut github {
                                Ok(queue) => {
                                    if queue.poll() {
                                        surface.queue.update_github(queue);
                                    }
                                    if Instant::now() >= next_github_refresh
                                        && !queue.is_refreshing()
                                    {
                                        let tx = app.tx.clone();
                                        let started = queue.refresh(move || {
                                            let _ = tx.send(Background::GithubReady);
                                        });
                                        if !started {
                                            surface.queue.update_github(queue);
                                        } else if surface.queue.review_count.is_none() {
                                            surface.queue.github_status = "Checking GitHub…".into();
                                        }
                                        next_github_refresh = Instant::now() + dashboard_interval;
                                    }
                                    if !queue.is_refreshing() {
                                        ui.request_frame_after(
                                            next_github_refresh
                                                .saturating_duration_since(Instant::now()),
                                        );
                                    }
                                }
                                Err(error) => surface.queue.github_status = error.to_string(),
                            }
                            let now = Instant::now();
                            if now >= next_dashboard_refresh {
                                for profile in 0..app.hosts.len() {
                                    let host = &app.hosts[profile];
                                    if !host.loading
                                        && !host.windowed
                                        && !host.appended
                                        && app.scope.is_none_or(|selected| selected == profile)
                                        && let Err(error) = app.refresh_profile(
                                            profile,
                                            false,
                                            false,
                                            String::new(),
                                            false,
                                        )
                                    {
                                        app.error(error);
                                    }
                                }
                                next_dashboard_refresh = now + dashboard_interval;
                            }
                            ui.request_frame_after(
                                next_dashboard_refresh.saturating_duration_since(now),
                            );
                        }
                        app.populate_surface(&mut surface);
                        ui.set_theme(app.theme.colors);
                        ui.set_dark_mode(app.theme.colors.is_dark);
                        let view = app.view();
                        let modal = app.modal();
                        let App {
                            composer,
                            modal_editor,
                            ..
                        } = &mut *app;
                        let actions = slt_ui::draw(
                            ui,
                            &view,
                            composer,
                            modal_editor,
                            modal.as_ref(),
                            &mut surface,
                        );
                        app.observe_slt_layout(&surface);
                        #[cfg(feature = "bench-trace")]
                        if let Some(start) = draw_start.filter(|_| !view.messages.is_empty()) {
                            first_draw = false;
                            crate::bench_trace::record(
                                format!("draw {}\n", start.elapsed().as_nanos()).as_bytes(),
                            );
                        }
                        if !actions.is_empty() {
                            // Controller actions change the next frame's widgets,
                            // focus or editor even when no worker/input wakes us.
                            ui.request_frame();
                        }
                        for action in actions {
                            if launcher
                                && matches!(&action, Action::Command(name) if name == "refresh")
                            {
                                next_github_refresh = Instant::now();
                            }
                            if !matches!(&action, Action::Scratchpad(_))
                                && let Err(error) = surface.scratchpad.flush(&app.state)
                            {
                                app.error(error);
                                continue;
                            }
                            if let Err(error) = app.surface_action(action, &mut surface) {
                                app.error(error);
                            }
                        }
                        if let Err(error) = app.drive_file_search(&mut surface.files, ui) {
                            app.error(error);
                        }
                        if modal.is_none() && app.dialog.is_some() && !surface.attention_mode {
                            // The modal captures its return focus next frame. Keep
                            // subsequent typing in this conversation's next draft.
                            ui.focus_by_name("composer");
                        }
                        if let Some(text) = app.clipboard_request.take() {
                            ui.copy_to_clipboard(text);
                        }
                        std::mem::swap(&mut surface.scratchpad.session, &mut app.scratchpad);
                        *state.get_mut(ui) = surface;
                        if let Some(deadline) =
                            app.save_at.into_iter().chain(app.form_save_at).min()
                        {
                            ui.request_frame_after(
                                deadline.saturating_duration_since(Instant::now()),
                            );
                        }
                        if app.quit || app.pending_external_edit || app.foreground_leaf.is_some() {
                            ui.quit();
                        }
                    })?;
                let sender = run.sender();
                let quit_sender = sender.clone();
                // This bridge reads only worker messages. SLT alone reads the terminal.
                let bridge = thread::spawn(move || {
                    while !sender.is_closed() {
                        match rx.recv_timeout(Duration::from_millis(100)) {
                            Ok(event) => {
                                if sender.blocking_send(event).is_err() {
                                    break;
                                }
                            }
                            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
                            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
                        }
                    }
                });
                let joined = run.join();
                let result = if let Some(hangup) = hangup.as_mut() {
                    // Rex closes a PTY with SIGHUP. Use the regular quit path so
                    // an edit inside the autosave interval can still be flushed.
                    tokio::pin!(joined);
                    tokio::select! {
                        result = &mut joined => result,
                        _ = hangup.recv() => {
                            let _ = quit_sender.send(Background::TerminalClosed).await;
                            joined.await
                        }
                    }
                } else {
                    joined.await
                }
                .map_err(std::io::Error::other);
                let _ = bridge.join();
                result
            });
            // SLT returns the controller when it drops the frame callback.
            self = match returned.try_recv() {
                Ok(app) => app,
                Err(error) => {
                    session?;
                    return Err(error).context("SLT did not return the controller");
                }
            };
            if session.is_err() || self.quit {
                break session;
            }
            let result = if let Some(command) = self.foreground_leaf.take() {
                command.foreground().and_then(|mut child| {
                    let status = self.wait_foreground(&mut child)?;
                    ensure!(status.success(), "Leaf exited with {status}");
                    Ok(())
                })
            } else if std::mem::take(&mut self.pending_external_edit) {
                self.external_editor()
            } else {
                break session;
            };
            if let Err(error) = result {
                self.error(error);
            }
        };
        let scratchpad = self.scratchpad.flush(&self.state);
        let form = self.preserve_open_form();
        let draft = self.flush_draft();
        let ui = self.save_ui();
        drop(self.draft_lease.take());
        if let Some(connection) = self.active.as_mut().and_then(|a| a.connection.take()) {
            connection.close();
        }
        if let Some(connection) = self.read_connection.take() {
            connection.close();
        }
        scratchpad?;
        outcome?;
        form?;
        draft?;
        ui
    }

    pub(super) fn switcher(&mut self) {
        self.modal_editor.clear();
        self.dialog = Some(Dialog {
            title: "Switch".into(),
            description: String::new(),
            detail: String::new(),
            choices: Vec::new(),
            selected: 0,
            scroll: 0,
            kind: DialogKind::Switcher,
            footer: "↑↓ choose · Enter open · Esc close".into(),
        });
        self.filter_switcher();
    }

    pub(super) fn filter_switcher(&mut self) {
        use nucleo_matcher::{
            Config, Matcher, Utf32Str,
            pattern::{AtomKind, CaseMatching, Normalization, Pattern},
        };
        let query = self.modal_editor.replace('\n', " ");
        let pattern = Pattern::new(
            &query,
            CaseMatching::Ignore,
            Normalization::Smart,
            AtomKind::Fuzzy,
        );
        let mut matcher = Matcher::new(Config::DEFAULT);
        let mut scratch = Vec::new();
        let mut matches: Vec<_> = self
            .threads
            .iter()
            .enumerate()
            .filter_map(|(index, row)| {
                let environment = &self.environments[row.profile];
                let text = format!(
                    "{} {} {} {} {} {} {}",
                    row.title,
                    row.project,
                    environment.label,
                    row.id,
                    row.project_id,
                    environment.id,
                    environment.environment_id,
                );
                pattern
                    .score(Utf32Str::new(&text, &mut scratch), &mut matcher)
                    .map(|score| (score, index, row))
            })
            .collect();
        let recent_rank: HashMap<_, _> = self
            .recents
            .iter()
            .enumerate()
            .map(|(rank, (profile, thread))| ((*profile, thread.as_str()), rank))
            .collect();
        matches.sort_by_key(|(score, index, row)| {
            (
                std::cmp::Reverse(*score),
                recent_rank
                    .get(&(row.profile, row.id.as_str()))
                    .copied()
                    .unwrap_or(usize::MAX),
                *index,
            )
        });
        let mut title_hosts = HashMap::new();
        for row in &self.threads {
            let seen = title_hosts
                .entry(row.title.as_str())
                .or_insert(Some(row.profile));
            if *seen != Some(row.profile) {
                *seen = None;
            }
        }
        let mut choices: Vec<_> = matches
            .into_iter()
            .map(|(_, _, row)| {
                let badge = self.environment_badge(row.profile);
                let mut choice = Choice::new(
                    if row.title.is_empty() {
                        "Untitled conversation".into()
                    } else {
                        row.title.clone()
                    },
                    if title_hosts.get(row.title.as_str()) == Some(&None) {
                        [row.project.as_str(), badge.as_str()]
                            .into_iter()
                            .filter(|part| !part.is_empty())
                            .collect::<Vec<_>>()
                            .join(" · ")
                    } else {
                        row.project.clone()
                    },
                    Intent::Open(row.profile, row.id.clone()),
                );
                choice.checked = self
                    .active
                    .as_ref()
                    .is_some_and(|active| active.profile == row.profile && active.thread == row.id);
                choice
            })
            .collect();
        choices.push(Choice::new(
            "Search T3…",
            "Native content search",
            Intent::Command("native-search".into()),
        ));
        if let Some(dialog) = &mut self.dialog {
            dialog.choices = choices;
            dialog.selected = 0;
            dialog.scroll = 0;
        }
    }

    pub(super) fn search_projects(&mut self) {
        let mut choices = Vec::new();
        let mut projects = self.project_sources();
        projects.sort_by(|left, right| {
            left.project
                .cmp(&right.project)
                .then(left.environment.cmp(&right.environment))
                .then(left.project_id.cmp(&right.project_id))
        });
        for source in projects {
            let env = &self.environments[source.profile];
            choices.push(Choice::new(source.project, source.environment_badge, Intent::Workspace(workspace::WorkspaceAction::SearchScope(Some(
                json!({"profileId":env.id,"environmentId":env.environment_id,"projectId":source.project_id})
            )))));
        }
        choices.push(Choice::new(
            "All projects",
            "",
            Intent::Workspace(workspace::WorkspaceAction::SearchScope(None)),
        ));
        for (profile, env) in self.environments.iter().enumerate() {
            choices.push(Choice::new(
                env.label.clone(),
                "Environment",
                Intent::Workspace(workspace::WorkspaceAction::SearchEnvironment(profile)),
            ));
        }
        self.menu("Search · project", "", choices);
    }

    pub(super) fn environment_badge(&self, profile: usize) -> String {
        let icon = |env: &crate::config::Environment| {
            let name = format!("{} {}", env.id, env.label).to_ascii_lowercase();
            if name.contains("omv") || name.contains("linux") {
                "\u{f17c}"
            } else if name.contains("mac") || name.contains("m1") || name.contains("m4") {
                "\u{f179}"
            } else if env.ssh_destination.is_some() {
                "⌁"
            } else if cfg!(target_os = "macos") {
                "\u{f179}"
            } else if cfg!(target_os = "linux") {
                "\u{f17c}"
            } else {
                "▤"
            }
        };
        let symbol = icon(&self.environments[profile]);
        let same_route = |env: &crate::config::Environment| icon(env) == symbol;
        if self
            .environments
            .iter()
            .filter(|env| same_route(env))
            .count()
            > 1
        {
            let number = self.environments[..profile]
                .iter()
                .filter(|env| same_route(env))
                .count()
                + 1;
            format!("{symbol}{number}")
        } else {
            symbol.into()
        }
    }

    pub(super) fn row_source(&self, row: &Thread) -> ui::Source {
        let env = &self.environments[row.profile];
        ui::Source {
            profile: row.profile,
            thread: row.id.clone(),
            environment: env.environment_id.clone(),
            environment_label: env.label.clone(),
            environment_badge: self.environment_badge(row.profile),
            project_id: row.project_id.clone(),
            project: row.project.clone(),
        }
    }

    fn source(&self, profile: usize, thread: &str) -> ui::Source {
        if let Some(row) = self
            .threads
            .iter()
            .find(|row| row.profile == profile && row.id == thread)
        {
            return self.row_source(row);
        }
        let project_id = self
            .active
            .as_ref()
            .filter(|active| active.profile == profile && active.thread == thread)
            .and_then(|active| active.projection.snapshot())
            .filter(|snapshot| snapshot.thread_id() == thread)
            .map(|snapshot| string(&snapshot.metadata, "projectId"))
            .filter(|id| domain::valid_id(id))
            .unwrap_or_default();
        let project = self.hosts[profile]
            .projects
            .iter()
            .find(|project| project["id"] == project_id)
            .map(|project| string(project, "title"))
            .unwrap_or_else(|| project_id.clone());
        let env = &self.environments[profile];
        ui::Source {
            profile,
            thread: thread.into(),
            environment: env.environment_id.clone(),
            environment_label: env.label.clone(),
            environment_badge: self.environment_badge(profile),
            project_id,
            project,
        }
    }

    fn project_sources(&self) -> Vec<ui::Source> {
        let mut projects = std::collections::BTreeMap::new();
        for (profile, host) in self.hosts.iter().enumerate() {
            for project in &host.projects {
                let source = ui::Source {
                    profile,
                    thread: String::new(),
                    environment: self.environments[profile].environment_id.clone(),
                    environment_label: self.environments[profile].label.clone(),
                    environment_badge: self.environment_badge(profile),
                    project_id: string(project, "id"),
                    project: string(project, "title"),
                };
                projects.insert((profile, source.project_id.clone()), source);
            }
        }
        for thread in &self.threads {
            if !thread.project_id.is_empty() {
                projects
                    .entry((thread.profile, thread.project_id.clone()))
                    .or_insert_with(|| {
                        let mut source = self.row_source(thread);
                        source.thread.clear();
                        source
                    });
            }
        }
        if let Some(active) = &self.active {
            let mut source = self.source(active.profile, &active.thread);
            if !source.project_id.is_empty() {
                source.thread.clear();
                projects
                    .entry((active.profile, source.project_id.clone()))
                    .or_insert(source);
            }
        }
        projects.into_values().collect()
    }

    pub(super) fn populate_surface(&mut self, surface: &mut SurfaceState) {
        surface.images = self
            .draft_key()
            .map(|source| {
                self.state
                    .images(&source)
                    .into_iter()
                    .map(|image| (image.generation.clone(), image.label()))
                    .collect()
            })
            .unwrap_or_default();
        surface.files.set_scope(self.file_scope());
        if let Some((id, paths)) = self.file_result.take() {
            surface.files.receive(&id, paths);
        }
        surface.transcript_jump = None;
        if let Some((source, key, digest, inner)) = self.workspace.pending_jump.clone() {
            if source.check(self).is_ok()
                && self
                    .active
                    .as_ref()
                    .and_then(|active| active.projection.snapshot())
                    .is_some_and(|snapshot| {
                        snapshot
                            .items
                            .iter()
                            .any(|row| row.key == key && workspace::digest(&row.text) == digest)
                    })
            {
                surface.transcript_jump =
                    Some((source.display_key(&key), format!("sha256:{digest}"), inner));
            } else {
                self.workspace.pending_jump = None;
            }
        }

        let metadata = self.metadata();
        let override_record = self
            .draft_key()
            .and_then(|source| self.state.model_override(&source));
        let override_selection = override_record
            .as_ref()
            .and_then(|record| record.get("selection"))
            .filter(|selection| selection.is_object());
        surface.composer_override = override_selection.is_some();
        let selection = override_selection.unwrap_or(&metadata["modelSelection"]);
        surface.composer_model = if surface.composer_override {
            string(selection, "model")
        } else {
            metadata["model"]
                .as_str()
                .filter(|model| !model.is_empty())
                .or_else(|| selection["model"].as_str())
                .unwrap_or("")
                .to_owned()
        };
        surface.composer_effort = array(selection, "options")
            .iter()
            .find(|option| {
                matches!(
                    option["id"].as_str(),
                    Some("reasoningEffort" | "reasoning" | "effort")
                )
            })
            .and_then(|option| option["value"].as_str())
            .unwrap_or("")
            .to_owned();
        surface.delivery.clone_from(&self.delivery);
        surface.program_status = self.terminal_program_status();

        #[cfg(test)]
        {
            surface.projects = self.project_sources();
        }
        surface.pane = self.args.rex_view;
        surface.writable = !self.is_read_only_pane();
        surface.action_context = self.action_context();
        surface.source = self
            .active
            .as_ref()
            .map(|a| self.source(a.profile, &a.thread));
        surface.active_key = self
            .active
            .as_ref()
            .map(|a| domain::thread_key(a.profile, &a.thread))
            .unwrap_or_default();
        if !cfg!(test) && !surface.attention_mode {
            return;
        }
        surface.questions = crate::attention::project_queue(&self.threads)
            .into_iter()
            .flat_map(|group| group.items)
            .filter(|item| self.hosts[item.profile].error.is_empty())
            .map(|item| {
                let source = self.source(item.profile, &item.thread_id);
                let full = self
                    .active
                    .as_ref()
                    .filter(|a| a.profile == item.profile && a.thread == item.thread_id)
                    .and_then(|a| {
                        a.requests
                            .iter()
                            .find(|request| request["id"] == item.request_id)
                    })
                    .cloned();
                let request =
                    full.unwrap_or_else(|| json!({"id":item.request_id,"kind":item.kind}));
                let summary = super::transcript::request_preview(&request)
                    .unwrap_or_default()
                    .to_owned();
                let supporting_snapshot = self
                    .active
                    .as_ref()
                    .filter(|a| a.profile == item.profile && a.thread == item.thread_id)
                    .and_then(|a| a.projection.snapshot());
                let supporting_row = supporting_snapshot.and_then(|s| {
                    s.items
                        .iter()
                        .rev()
                        .find(|row| row.kind == "assistant_message" && !row.streaming)
                });
                let supporting_source_key = supporting_row
                    .map(|row| {
                        format!(
                            "{} / {} / {}{}",
                            source.environment,
                            row.source_thread_id,
                            row.item_id,
                            if row.truncated { " · excerpt" } else { "" }
                        )
                    })
                    .unwrap_or_default();
                let supporting_markdown = supporting_row
                    .map(|row| row.text.clone())
                    .unwrap_or_default();
                let supporting_revision = supporting_row
                    .map(|row| crate::reports::content_revision(&row.text))
                    .unwrap_or_default();
                slt_ui::AttentionItem {
                    key: format!("{}\0{}\0{}", item.profile, item.thread_id, item.request_id),
                    source,
                    title: item.title,
                    summary,
                    supporting_markdown,
                    supporting_source_key,
                    supporting_revision,
                    supporting_links: supporting_snapshot
                        .zip(supporting_row)
                        .map(|(snapshot, row)| {
                            self.report_links(item.profile, snapshot, &row.source_thread_id)
                        })
                        .unwrap_or_default(),
                    supporting_truncated: supporting_row.is_some_and(|row| row.truncated),
                    request,
                }
            })
            .collect();
        // A detailed live offer can arrive before its shell summary refresh.
        if let Some(active) = &self.active {
            if active.navigation.is_none()
                && active
                    .projection
                    .snapshot()
                    .is_some_and(|snapshot| snapshot.is_live())
            {
                surface.questions.retain(|question| {
                    question.source.profile != active.profile
                        || question.source.thread != active.thread
                        || active.requests.iter().any(|request| {
                            request["id"] == question.request["id"]
                                && request["hiddenFromOwnerQueue"] != true
                        })
                });
            }
            let shell = self
                .threads
                .iter()
                .find(|row| row.profile == active.profile && row.id == active.thread);
            for request in &active.requests {
                if request["hiddenFromOwnerQueue"] == true
                    || shell.is_some_and(|row| {
                        !row.owner_queue_allows(request["kind"] == "approval_request")
                    })
                    || !matches!(
                        request["kind"].as_str(),
                        Some("user_input_request" | "approval_request")
                    )
                {
                    continue;
                }
                let key = format!(
                    "{}\0{}\0{}",
                    active.profile,
                    active.thread,
                    string(request, "id")
                );
                if surface.questions.iter().any(|item| item.key == key) {
                    continue;
                }
                surface.questions.push(slt_ui::AttentionItem {
                    key,
                    source: self.source(active.profile, &active.thread),
                    title: string(&self.metadata(), "title"),
                    summary: super::transcript::request_preview(request)
                        .unwrap_or_default()
                        .to_owned(),
                    supporting_markdown: String::new(),
                    supporting_source_key: String::new(),
                    supporting_revision: String::new(),
                    supporting_links: Default::default(),
                    supporting_truncated: false,
                    request: request.clone(),
                });
            }
        }
        if surface.loading_question.is_some()
            && let Some(active) = &self.active
            && active.navigation.is_none()
            && active
                .projection
                .snapshot()
                .is_some_and(|snapshot| snapshot.is_live())
        {
            // Upgrade only the explicitly selected source read. Later changes
            // retain the reviewed version until the person selects it again.
            let key = surface.loading_question.take();
            if let Some(question) = surface.questions.iter().find(|question| {
                Some(&question.key) == key.as_ref()
                    && question.source.profile == active.profile
                    && question.source.thread == active.thread
            }) {
                surface.retained_question = Some(question.clone());
            }
        }
    }

    fn terminal_program_status(&self) -> Option<::slt::ProgramStatus> {
        if self.is_read_only_pane() {
            return None;
        }
        let active = self.active.as_ref()?;
        let snapshot = active.projection.snapshot()?;
        if active.navigation.is_some()
            || active.projection.needs_resnapshot
            || !snapshot.is_live()
            || active.connection.as_ref().is_none_or(Connection::is_closed)
        {
            return None;
        }
        rex::program_status(&snapshot.metadata, &active.requests)
    }

    fn open_initial_companion(&mut self) -> Result<()> {
        if self.companion_started || self.args.rex_view != PaneView::Activity {
            return Ok(());
        }
        let Some(active) = self.active.as_ref() else {
            return Ok(());
        };
        if active.navigation.is_some() || !active.projection.snapshot().is_some_and(|s| s.is_live())
        {
            return Ok(());
        }
        self.companion_started = true;
        self.command("activity")
    }

    pub(super) fn open_rex(
        &mut self,
        source: Option<(usize, String)>,
        placement: Placement,
        pane: PaneView,
    ) -> Result<()> {
        let source = source.map(|(profile, thread)| {
            let title = self
                .threads
                .iter()
                .find(|row| row.profile == profile && row.id == thread)
                .map(|row| {
                    self.hubs
                        .hub_name(row, &self.environments[profile].id)
                        .unwrap_or(&row.title)
                        .to_owned()
                })
                .or_else(|| {
                    self.active
                        .as_ref()
                        .filter(|active| active.profile == profile && active.thread == thread)
                        .map(|_| string(&self.metadata(), "title"))
                })
                .filter(|title| !title.is_empty())
                .unwrap_or_else(|| "Conversation".into());
            (self.environments[profile].clone(), thread, title)
        });
        let args = self.args.clone();
        let tx = self.tx.clone();
        self.rex_pool.submit(move || {
            let title = match pane {
                PaneView::Conversation => source.as_ref().map_or("T3oxide", |(_, _, title)| title),
                PaneView::Browse => "Threads",
                PaneView::Details => "Details",
                PaneView::Activity => "Activity",
                PaneView::Scratchpad => "Scratchpad",
            };
            let identity = source
                .as_ref()
                .map(|(env, thread, _)| (env, thread.as_str()));
            let result = rex::open(&args, identity, title, placement, pane)
                .map(|_| ())
                .map_err(|error| error.to_string());
            let _ = tx.send(Background::RexOpened(result));
        })
    }

    pub(super) fn open_selected_source(
        &mut self,
        source: ui::Source,
        surface: &mut SurfaceState,
    ) -> Result<()> {
        self.verify_source(&source)?;
        surface.attention_mode = false;
        surface.browse_open = false;
        if rex::is_available() {
            self.open_rex(
                Some((source.profile, source.thread)),
                Placement::Tab,
                PaneView::Conversation,
            )
        } else if self.args.rex_view == PaneView::Scratchpad {
            // A standalone scratchpad has no Rex tab to open. Attach in this terminal.
            surface.scratchpad.flush(&self.state)?;
            self.args.rex_view = PaneView::Conversation;
            let result = self.open(source.profile, source.thread);
            if result.is_err() && self.active.is_none() {
                self.args.rex_view = PaneView::Scratchpad;
            }
            result
        } else {
            self.open(source.profile, source.thread)
        }
    }

    fn open_file_link(&mut self, link: &str, source: Option<&ui::Source>) -> Result<()> {
        let path = url::Url::parse(link)?
            .to_file_path()
            .map_err(|_| anyhow::anyhow!("File link names another host"))?;
        let location = path.to_str().context("File path is not UTF-8")?;
        ensure!(
            !location.chars().any(char::is_control),
            "Invalid character in file path"
        );
        let profile = source.and_then(|source| self.environments.get(source.profile));
        let host = profile.map_or("File", |env| env.label.as_str());
        self.notice = format!("{host} · {location}");
        if profile.is_none_or(|env| env.ssh_destination.is_some()) {
            return Ok(());
        }
        let tx = self.tx.clone();
        self.rex_pool.submit(move || {
            // A linked environment can have the same absolute path on a different host.
            // Only a local source may use a process-host file or native opener.
            let result = if path.is_file() {
                rex::open_local_file(&path)
            } else {
                Ok(())
            };
            if let Err(error) = result {
                let _ = tx.send(Background::RexOpened(Err(error.to_string())));
            }
        })
    }

    fn surface_command(&mut self, command: &str, surface: &mut SurfaceState) -> Result<()> {
        let name = command.split_whitespace().next().unwrap_or("");
        if self.is_read_only_pane() && !super::actions::companion_command(name) {
            return Ok(());
        }
        if self.active.is_none()
            && self.args.rex_view == PaneView::Conversation
            && self.lane == "Browse"
            && !surface.browse_open
            && matches!(name, "preview" | "rex-float" | "rex-split" | "rex-tab")
        {
            let key = surface
                .launcher_target()
                .context("Select a launcher conversation first")?;
            self.selected = self
                .visible
                .iter()
                .position(|(index, _)| self.threads[*index].key() == key)
                .context("The launcher selection changed")?;
        }
        match command {
            "help" | "shortcuts" => surface.show_help(),
            "sidebar" | "browse" => {
                if self.args.rex_view == PaneView::Conversation && self.active.is_some() {
                    surface.browse_open = !surface.browse_open;
                } else if self.args.rex_view != PaneView::Browse {
                    if rex::is_available() {
                        self.open_rex(None, Placement::Float, PaneView::Browse)?;
                    } else {
                        surface.browse_open = !surface.browse_open;
                    }
                }
            }
            "inspector" | "details" => {
                if self.args.rex_view == PaneView::Details {
                    return Ok(());
                }
                let active = self.active.as_ref().context("Open a conversation first")?;
                if rex::is_available() {
                    self.open_rex(
                        Some((active.profile, active.thread.clone())),
                        Placement::Float,
                        PaneView::Details,
                    )?;
                } else {
                    surface.details_open = true;
                }
            }
            "activity" if rex::is_available() && self.args.rex_view == PaneView::Conversation => {
                let active = self.active.as_ref().context("Open a conversation first")?;
                self.open_rex(
                    Some((active.profile, active.thread.clone())),
                    Placement::Float,
                    PaneView::Activity,
                )?;
            }
            "needs-you" => {
                surface.browse_open = false;
                surface.attention_mode = true;
            }
            "rex-split" | "rex-float" | "rex-tab" => {
                ensure!(
                    rex::is_available(),
                    "Open this workspace in Rex to use its panes"
                );
                let source = self
                    .selected_thread()
                    .map(|row| (row.profile, row.id.clone()))
                    .or_else(|| {
                        self.active
                            .as_ref()
                            .map(|active| (active.profile, active.thread.clone()))
                    })
                    .context("Select a conversation first")?;
                let placement = match command {
                    "rex-split" => Placement::Split,
                    "rex-float" => Placement::Float,
                    _ => Placement::Tab,
                };
                self.open_rex(Some(source), placement, PaneView::Conversation)?;
            }
            "copy-draft" => self.clipboard_request = Some(self.text().to_owned()),
            "reviewed" => {
                let settled = if self.focus == Focus::Navigator {
                    self.selected_thread().is_some_and(Thread::reviewed)
                } else {
                    self.active_summary().is_some_and(Thread::reviewed)
                };
                self.command(if settled { "unsettle" } else { "settle" })?;
            }
            command => {
                if command == "quit" {
                    self.preserve_open_form()?;
                } else if command != "refresh" && !self.is_read_only_pane() {
                    self.save_review_position()?;
                }
                self.command(command)?;
            }
        }
        Ok(())
    }

    pub(super) fn observe_slt_layout(&mut self, surface: &SurfaceState) {
        if let Some(focus) = surface.focus {
            self.focus = focus;
        }
        if let Some(dialog) = &mut self.dialog
            && matches!(dialog.kind, DialogKind::Detail)
            && let Some(offset) = surface.modal_read_offset()
        {
            dialog.scroll = offset;
        }
        if let Some(layout) = &surface.transcript_layout {
            self.transcript_layout.clone_from(layout);
            self.transcript_scroll = layout.top;
            self.follow = layout.follow;
            if surface.transcript_jump.is_none() && self.workspace.pending_jump.is_some() {
                self.workspace.pending_jump = None;
                if let Err(error) = self.save_reading_position() {
                    self.error(error);
                }
            }
        }
    }

    fn open_pending_question(&mut self) -> Result<()> {
        let Some((profile, thread, request, revision)) = self.pending_attention.clone() else {
            return Ok(());
        };
        let Some(active) = self
            .active
            .as_ref()
            .filter(|a| a.profile == profile && a.thread == thread && a.navigation.is_none())
        else {
            return Ok(());
        };
        let Some(snapshot) = active
            .projection
            .snapshot()
            .filter(|snapshot| snapshot.is_live())
        else {
            return Ok(());
        };
        let offer = active
            .requests
            .iter()
            .find(|offer| offer["id"] == request)
            .cloned();
        let _ = snapshot;
        self.pending_attention = None;
        let offer = offer.context("Question changed or was cancelled; saved drafts retained")?;
        ensure!(
            revision.is_empty() || offer["revision"] == revision,
            "Question changed; review its current offer"
        );
        self.review_request(offer)
    }

    fn verify_source(&self, source: &ui::Source) -> Result<()> {
        ensure!(
            self.environments
                .get(source.profile)
                .is_some_and(|env| env.environment_id == source.environment),
            "Source environment changed"
        );
        Ok(())
    }

    pub(super) fn surface_action(
        &mut self,
        action: Action,
        surface: &mut SurfaceState,
    ) -> Result<()> {
        match action {
            Action::Highlight(source) => {
                self.verify_source(&source)?;
                self.selected = self
                    .visible
                    .iter()
                    .position(|(index, _)| {
                        let row = &self.threads[*index];
                        row.profile == source.profile && row.id == source.thread
                    })
                    .context("Conversation list changed")?;
                self.focus = Focus::Navigator;
            }
            Action::Snoozed(rows) => {
                let description = if rows.is_empty() {
                    "No snoozed threads"
                } else {
                    ""
                };
                let choices = rows
                    .into_iter()
                    .map(|(source, label)| {
                        Choice::new(
                            label,
                            source.environment_label,
                            Intent::Open(source.profile, source.thread),
                        )
                    })
                    .collect();
                self.menu("Snoozed", description, choices);
                if let Some(dialog) = &mut self.dialog {
                    dialog.kind = DialogKind::ThreadList;
                }
            }
            Action::PrDetail(title, text, url) => self.pr_detail(title, text, &url),
            Action::ToggleRail => surface.rail_collapsed = !surface.rail_collapsed,
            Action::TranscriptItem(key, revision) => self.open_transcript_item(&key, revision)?,
            Action::LinkedPr(key, url) => self.linked_pr(&key, &url)?,
            Action::TranscriptReview(key) => self.transcript_review(&key)?,
            Action::QueueDetail(title, text) => self.detail(title, text),
            Action::Scratchpad(intent) => {
                if let Some(intent) = surface.scratchpad.handle_local(intent, &self.state)? {
                    surface.scratchpad.flush(&self.state)?;
                    self.scratchpad_pointer(intent, surface)?;
                }
            }
            Action::OpenSource(source) => self.open_selected_source(source, surface)?,
            Action::OpenLink(link) => {
                let current = if surface.attention_mode {
                    surface
                        .retained_question
                        .as_ref()
                        .map(|question| &question.source)
                } else {
                    surface.source.as_ref()
                };
                if link.starts_with("t3-thread:") {
                    let source = super::thread_link::resolve(
                        &link,
                        current,
                        &self.environments,
                        &self.threads,
                    )?;
                    self.open_selected_source(source, surface)?;
                } else if url::Url::parse(&link).context("Invalid link")?.scheme() == "file" {
                    self.open_file_link(&link, current)?;
                } else {
                    ::slt::Context::open_web_link(&link).map_err(anyhow::Error::msg)?;
                }
            }
            Action::Command(command) => self.surface_command(&command, surface)?,
            Action::PasteImage(change_count) => self.paste_image(change_count)?,
            Action::ReviewRequest(id) => {
                let active = self.active.as_ref().context("Conversation closed")?;
                ensure!(
                    surface
                        .source
                        .as_ref()
                        .is_some_and(|source| source.profile == active.profile
                            && source.thread == active.thread)
                        && active.navigation.is_none()
                        && active
                            .projection
                            .snapshot()
                            .is_some_and(|snapshot| snapshot.is_live()),
                    "Reopen the live conversation to review the request"
                );
                let offer = active
                    .requests
                    .iter()
                    .find(|offer| offer["id"] == id)
                    .cloned()
                    .context("Request changed or was cancelled")?;
                self.review_request(offer)?;
            }
            Action::Answer(item) => {
                let source = item.source;
                self.verify_source(&source)?;
                let request = string(&item.request, "id");
                ensure!(
                    domain::valid_id(&request),
                    "Question source identity unavailable"
                );
                if self
                    .active
                    .as_ref()
                    .is_some_and(|a| a.profile == source.profile && a.thread == source.thread)
                    && item.request["supported"] == true
                {
                    self.review_request(item.request)?;
                } else {
                    self.open(source.profile, source.thread.clone())?;
                    self.pending_attention = Some((
                        source.profile,
                        source.thread,
                        request,
                        string(&item.request, "revision"),
                    ));
                }
            }
            Action::InspectQuestion(item) => {
                self.verify_source(&item.source)?;
                if self.active.as_ref().is_none_or(|active| {
                    active.profile != item.source.profile || active.thread != item.source.thread
                }) && rex::is_available()
                {
                    self.open_selected_source(item.source, surface)?;
                } else {
                    surface.loading_question = Some(item.key);
                    if self.active.as_ref().is_none_or(|active| {
                        active.profile != item.source.profile || active.thread != item.source.thread
                    }) {
                        self.open(item.source.profile, item.source.thread)?;
                    }
                }
            }
            Action::Send if !self.is_read_only_pane() => self.command("send")?,
            Action::Send => {}
            Action::Stop if self.is_read_only_pane() => {}
            Action::Stop => {
                let preserved = self.preserve_open_form();
                self.command("stop")?;
                preserved.context("Stop requested; open form could not be saved")?;
            }
            Action::DraftChanged => {
                ensure!(self.active.is_some(), "Open a conversation before writing");
                self.focus = Focus::Composer;
                self.changed_draft();
            }
            Action::EditorLimitReached => {
                self.notice = "Edit exceeds 64 KiB or 9,999 lines. Existing text retained.".into();
            }
            Action::ModalEditChanged => {
                if self
                    .dialog
                    .as_ref()
                    .is_some_and(|d| matches!(d.kind, DialogKind::Palette))
                {
                    self.filter_palette();
                } else if self
                    .dialog
                    .as_ref()
                    .is_some_and(|dialog| matches!(dialog.kind, DialogKind::Switcher))
                {
                    self.filter_switcher();
                } else {
                    self.form_save_at = Some(Instant::now() + Duration::from_millis(200));
                }
            }
            Action::ModalChoice(index) => {
                if self.dialog.as_ref().is_some_and(|dialog| {
                    matches!(dialog.kind, DialogKind::Palette | DialogKind::Switcher)
                        && dialog.choices.is_empty()
                }) {
                    return Ok(());
                }
                let choice = self
                    .dialog
                    .as_ref()
                    .and_then(|d| d.choices.get(index))
                    .context("Action changed")?
                    .intent
                    .clone();
                let opening_thread = self.dialog.as_ref().is_some_and(|d| {
                    matches!(d.kind, DialogKind::Switcher | DialogKind::ThreadList)
                });
                match choice {
                    Intent::Command(command) => {
                        self.preserve_open_form()?;
                        self.dialog = None;
                        self.surface_command(&command, surface)?;
                    }
                    Intent::Open(profile, thread) if opening_thread => {
                        self.dialog = None;
                        self.open_selected_source(self.source(profile, &thread), surface)?;
                    }
                    other => self.dispatch(other)?,
                }
            }
            Action::ModalSubmit => self.accept_surface_dialog()?,
            Action::CloseModal if self.dialog.is_none() => {
                surface.attention_mode = false;
                surface.browse_open = false;
                surface.details_open = false;
            }
            Action::CloseModal => {
                if self.args.rex_view == PaneView::Activity {
                    self.quit = true;
                }
                self.preserve_open_form()?;
                self.launch = None;
                self.dialog = None;
                self.cancel_modal_read();
            }
            Action::CopyId => {
                if let Some(active) = &self.active {
                    let env = &self.environments[active.profile];
                    let metadata = self.metadata();
                    let workspace = string(&metadata, "workspace");
                    self.clipboard_request = Some(format!(
                        "Environment: {}\nThread: {}{}",
                        env.environment_id,
                        active.thread,
                        if workspace.is_empty() {
                            String::new()
                        } else {
                            format!("\nWorkspace: {workspace}")
                        },
                    ));
                }
            }
        }
        Ok(())
    }

    fn accept_surface_dialog(&mut self) -> Result<()> {
        if let Some(dialog) = self.dialog.clone() {
            match dialog.kind {
                DialogKind::Text(target) => self.submit_text(target)?,
                DialogKind::Menu
                | DialogKind::ThreadList
                | DialogKind::Question
                | DialogKind::Palette
                | DialogKind::Switcher
                | DialogKind::Detail => {
                    if let Some(choice) = dialog.choices.get(dialog.selected) {
                        self.dispatch(choice.intent.clone())?;
                    }
                }
            }
        }
        Ok(())
    }
}
