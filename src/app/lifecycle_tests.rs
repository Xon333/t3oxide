use super::*;
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

struct Fixture {
    app: App,
    directory: tempfile::TempDir,
    native_states: Vec<PathBuf>,
}

#[test]
fn remote_rex_display_notice_precedes_image_staging_and_draft_save() {
    let mut fixture = Fixture::new();
    fixture.open(0);
    let app = &mut fixture.app;
    let source = app.draft_key().unwrap();
    app.staging_image = Some(source.clone());
    app.replace_text("x".repeat(MAX_DRAFT_BYTES + 1));
    let access = |app: &mut App, local| {
        app.check_clipboard_access(Some(12), move || local).unwrap();
        let event = app.rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(matches!(event, Background::ClipboardAccess { .. }));
        app.handle(event)
    };
    access(app, false).unwrap();
    assert_eq!(app.notice, clipboard::REMOTE_NOTICE);
    assert_eq!(app.staging_image.as_ref(), Some(&source));
    assert!(app.save_at.is_some(), "clipboard request flushed the draft");
    let error = access(app, true).unwrap_err();
    assert!(
        error.to_string().contains("Wait for the image"),
        "{error:#}"
    );

    app.staging_image = None;
    access(app, false).unwrap();
    assert_eq!(app.notice, clipboard::REMOTE_NOTICE);
    assert!(app.save_at.is_some(), "clipboard request flushed the draft");
    let error = access(app, true).unwrap_err();
    assert!(
        error.to_string().contains("Draft could not be saved"),
        "{error:#}"
    );
    assert!(app.state.images(&source).is_empty());
}

#[test]
fn send_waits_for_clipboard_access_and_local_staging() {
    for local in [true, false] {
        let mut fixture = Fixture::new();
        fixture.open(0);
        let app = &mut fixture.app;
        app.replace_text("caption".into());

        let (check_started, checking) = bounded(1);
        let (resolve_access, access_result) = bounded(1);
        app.check_clipboard_access(Some(12), move || {
            check_started.send(()).unwrap();
            access_result.recv().unwrap_or(false)
        })
        .unwrap();
        checking.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(
            app.command("literal-send").unwrap_err().to_string(),
            "Waiting for pasted image..."
        );
        assert!(app.state.pending_records().is_empty());
        assert!(app.save_at.is_some(), "Rex check flushed the draft");

        resolve_access.send(local).unwrap();
        let event = app.rx.recv_timeout(Duration::from_secs(5)).unwrap();
        if local {
            let Background::ClipboardAccess {
                generation,
                draft_version,
                change_count,
                local,
            } = event
            else {
                panic!("expected clipboard eligibility result");
            };
            let (finish_staging, staging_result) = bounded(1);
            app.finish_clipboard_access(
                generation,
                draft_version,
                change_count,
                local,
                move |count| {
                    assert_eq!(count, 12);
                    staging_result.recv()?;
                    Ok(None)
                },
            )
            .unwrap();
            assert_eq!(
                app.command("literal-send").unwrap_err().to_string(),
                "Wait for image staging before sending"
            );
            assert!(app.state.pending_records().is_empty());
            finish_staging.send(()).unwrap();
            let event = app.rx.recv_timeout(Duration::from_secs(5)).unwrap();
            assert!(matches!(
                event,
                Background::StagedImage { result: Ok(_), .. }
            ));
            app.handle(event).unwrap();
        } else {
            app.handle(event).unwrap();
            assert_eq!(app.notice, clipboard::REMOTE_NOTICE);
            assert!(app.save_at.is_some(), "remote fallback flushed the draft");
        }

        app.command("literal-send").unwrap();
        let event = fixture.next_mutation();
        assert!(matches!(
            &event,
            Background::Mutation { op: Mutation::Send, fields, result: Ok(_), .. }
                if fields["message"] == "caption"
        ));
        fixture.app.handle(event).unwrap();
    }
}

impl Fixture {
    fn load_pages(&mut self) {
        self.app.refresh(false, false).unwrap();
        self.drain_pages();
    }
    fn drain_pages(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(8);
        while self.app.hosts.iter().any(|host| host.loading) {
            let event = self
                .app
                .rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .expect("fixture metadata");
            self.app.handle(event).unwrap();
        }
    }
    fn new() -> Self {
        let directory = tempfile::TempDir::new().unwrap();
        let node = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|path| path.join("node"))
            .find(|path| path.is_file())
            .expect("Node fixture runtime");
        let mut environments = Vec::new();
        let mut native_states = Vec::new();
        for index in 0..2 {
            let host = directory.path().join(format!("host-{index}"));
            fs::create_dir(&host).unwrap();
            fs::set_permissions(&host, fs::Permissions::from_mode(0o700)).unwrap();
            let token = host.join("token");
            fs::write(&token, "synthetic-test-token").unwrap();
            fs::set_permissions(&token, fs::Permissions::from_mode(0o600)).unwrap();
            let config = host.join("host.json");
            let native = host.join("native.json");
            let environment_id = format!("native-{index}");
            fs::write(
                &config,
                json!({
                    "baseUrl": "http://127.0.0.1:1", "environmentId": environment_id,
                    "tokenFile": token, "allowWrites": true,
                    "fixture": {"stream": false, "stateFile": native}
                })
                .to_string(),
            )
            .unwrap();
            fs::set_permissions(&config, fs::Permissions::from_mode(0o600)).unwrap();
            native_states.push(native);
            environments.push(Environment {
                id: format!("profile-{index}"),
                label: format!("Fixture {index}"),
                environment_id,
                node: node.to_string_lossy().into_owned(),
                adapter: Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("tests/rust_fixture.mjs")
                    .to_string_lossy()
                    .into_owned(),
                host_config: config.to_string_lossy().into_owned(),
                ssh_destination: None,
                web_url: None,
                enabled: true,
                default_for_new: index == 0,
                allowed_provider_instance_ids: None,
            });
        }
        let state = Arc::new(State::open(&directory.path().join("rust-state.json")).unwrap());
        Self {
            app: App::new(Args::default(), environments, state).unwrap(),
            directory,
            native_states,
        }
    }

    fn open(&mut self, profile: usize) {
        self.open_thread(profile, "thread-a");
    }

    fn hold_acknowledgement(&self, profile: usize) -> PathBuf {
        let config_path = &self.app.environments[profile].host_config;
        let pause = Path::new(config_path).with_extension("hold-ack");
        fs::write(&pause, "").unwrap();
        let mut config: Value = serde_json::from_slice(&fs::read(config_path).unwrap()).unwrap();
        config["fixture"]["ackPauseFile"] = json!(pause);
        fs::write(config_path, config.to_string()).unwrap();
        pause
    }

    fn draw_slt(&mut self, ctx: &mut ::slt::Context, surface: &mut crate::slt_ui::SurfaceState) {
        self.app.populate_surface(surface);
        let view = self.app.view();
        let modal = self.app.modal();
        let actions = crate::slt_ui::draw(
            ctx,
            &view,
            &mut self.app.composer,
            &mut self.app.modal_editor,
            modal.as_ref(),
            surface,
        );
        self.app.observe_slt_layout(surface);
        for action in actions {
            self.app.surface_action(action, surface).unwrap();
        }
    }

    fn open_thread(&mut self, profile: usize, thread: &str) {
        self.app.open(profile, thread.into()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while self
            .app
            .active
            .as_ref()
            .is_none_or(|active| active.navigation.is_some())
        {
            let event = self
                .app
                .rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .expect("verified fixture attachment");
            self.app.handle(event).unwrap();
        }
    }

    fn next_mutation(&mut self) -> Background {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let event = self
                .app
                .rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .expect("fixture mutation acknowledgement");
            if matches!(&event, Background::Mutation { .. }) {
                return event;
            }
            self.app.handle(event).unwrap();
        }
    }
}

#[test]
fn native_search_keeps_matching_children_visible_alongside_their_parent() {
    let mut fixture = Fixture::new();
    fixture.app.hosts[0].page.threads = vec![
        domain::Thread::parse(0, json!({"id":"parent", "title":"Acceptance only", "projectId":"project-a", "status":"completed"})).unwrap(),
        domain::Thread::parse(0, json!({"id":"child", "title":"Matching source", "projectId":"project-a", "status":"completed", "lineage":{"parentThreadId":"parent","relationshipToParent":"subagent"}})).unwrap(),
    ];
    fixture.app.lane = "All".into();
    fixture.app.server_search = true;
    fixture.app.filter = "Acceptance only".into();
    fixture.app.rebuild();
    let visible: Vec<_> = fixture
        .app
        .visible
        .iter()
        .map(|(i, _)| fixture.app.threads[*i].id.as_str())
        .collect();
    assert!(
        visible.contains(&"parent") && visible.contains(&"child"),
        "native matching source was hidden: {visible:?}"
    );
    assert!(
        fixture.app.expanded.is_empty(),
        "search must not alter persisted browsing expansion"
    );
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(active) = &self.app.active
            && let Some(connection) = &active.connection
        {
            connection.close();
        }
        if let Some(connection) = &self.app.read_connection {
            connection.close();
        }
    }
}

#[test]
fn settle_aliases_dispatch_exact_native_revision_and_refresh_visibility() {
    let mut fixture = Fixture::new();
    fixture.app.scope = Some(0);
    fixture.open_thread(0, "thread-review");
    fixture.app.replace_text("Retain this unsent draft".into());
    fixture.app.flush_draft().unwrap();
    fixture.app.refresh(false, false).unwrap();
    for (index, (command, action, settled)) in [
        ("settle", "settle", true),
        ("unsettle", "unsettle", false),
        ("reviewed", "settle", true),
        ("unreviewed", "unsettle", false),
    ]
    .into_iter()
    .enumerate()
    {
        let deadline = Instant::now() + Duration::from_secs(5);
        while fixture.app.hosts[0].loading {
            let event = fixture
                .app
                .rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .expect("native metadata refresh");
            fixture.app.handle(event).unwrap();
        }
        let target = fixture
            .app
            .threads
            .iter()
            .find(|thread| thread.id == "thread-review")
            .unwrap();
        assert_eq!(target.reviewed(), !settled);
        let revision = string(target.inbox(), "nativeRevision");
        fixture.app.command(command).unwrap();
        assert!(fixture.app.dialog.is_none());
        let event = fixture.next_mutation();
        let Background::Mutation {
            context,
            op,
            fields,
            result,
            ..
        } = &event
        else {
            panic!("disposition must use the durable native operation lane");
        };
        assert_eq!(context.profile, 0);
        assert_eq!(*op, Mutation::ThreadAction);
        assert_eq!(fields["threadId"], "thread-review");
        assert_eq!(fields["action"], action);
        assert_eq!(fields["expectedRevision"], revision);
        assert!(result.is_ok(), "{result:?}");
        fixture.app.handle(event).unwrap();
        let native: Value =
            serde_json::from_slice(&fs::read(&fixture.native_states[0]).unwrap()).unwrap();
        assert_eq!(native["effects"], index + 1);
        let deadline = Instant::now() + Duration::from_secs(5);
        while fixture.app.hosts[0].loading {
            let event = fixture
                .app
                .rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .expect("disposition metadata refresh");
            fixture.app.handle(event).unwrap();
        }
        let target = fixture
            .app
            .threads
            .iter()
            .find(|thread| thread.id == "thread-review")
            .unwrap();
        assert_eq!(target.reviewed(), settled);
        assert_eq!(target.matches_lane("Unreviewed"), !settled);
        assert_eq!(target.matches_lane("Inbox"), !settled);
        assert_eq!(target.matches_lane("Reviewed"), settled);
        assert!(target.matches_lane("All"));
        assert_eq!(fixture.app.active.as_ref().unwrap().thread, "thread-review");
        assert_eq!(fixture.app.text(), "Retain this unsent draft");
        assert!(fixture.app.state.pending_records().is_empty());
    }
}

#[test]
fn dashboard_lists_top_level_work_and_only_current_user_questions() {
    let mut fixture = Fixture::new();
    fixture.app.lane = "Browse".into();
    let question = json!({
        "pendingRequestId":"q", "pendingRequestType":"user_input", "pendingRequestCount":1
    });
    let child = json!({"parentThreadId":"root","relationshipToParent":"subagent"});
    let mut settled = question.clone();
    settled["settled"] = json!(true);
    let mut asleep = question.clone();
    asleep["effectiveSnoozeUntil"] = json!("2099-12-03T12:00:00Z");
    let mut answered = question.clone();
    answered["pendingRequestId"] = json!("");
    answered["pendingRequestCount"] = json!(0);
    fixture.app.hosts[0].page.threads = [
        json!({"id":"root", "status":"running", "knownChildCount":7, "loadedChildCount":2}),
        json!({"id":"active-child", "status":"running", "lineage":child}),
        json!({"id":"side-chat", "status":"running", "lineage":{"sideChat":true}}),
        json!({"id":"delegate", "status":"running", "delegatedUnderParent":true}),
        json!({"id":"finished-child", "status":"completed", "lineage":child, "inbox":question}),
        json!({"id":"direct", "status":"waiting", "inbox":question}),
        json!({"id":"archived", "archivedAt":"2026-12-03T12:00:00Z", "inbox":question}),
        json!({"id":"deleted", "deletedAt":"2026-12-03T12:00:00Z", "inbox":question}),
        json!({"id":"settled", "inbox":settled}),
        json!({"id":"snoozed", "inbox":asleep}),
        json!({"id":"answered", "inbox":answered}),
    ]
    .into_iter()
    .map(|row| Thread::parse(0, row).unwrap())
    .collect();
    fixture.app.rebuild();
    let rows = &fixture.app.browse.rows;
    let working: Vec<_> = rows
        .iter()
        .filter(|row| row.working)
        .map(|row| (row.source.thread.as_str(), row.subagent_count))
        .collect();
    assert_eq!(working, [("root", 7)]);
    let actions: Vec<_> = rows
        .iter()
        .filter(|row| row.needs_you)
        .map(|row| (row.source.thread.as_str(), row.action_label.as_str()))
        .collect();
    assert_eq!(actions, [("direct", "Question")]);
    let child = fixture
        .app
        .threads
        .iter()
        .find(|row| row.id == "finished-child")
        .unwrap();
    assert_eq!(child.human_request(), Some(("q", "user_input")));
}

#[test]
fn unread_and_completed_use_durable_source_generations_and_independent_running_state() {
    let mut fixture = Fixture::new();
    fixture.app.lane = "Open".into();
    let rows = [
        ("fresh", "completed", false, false, false),
        ("read", "completed", false, false, true),
        ("idle", "idle", false, false, false),
        ("stopped", "interrupted", false, false, false),
        ("request", "waiting", true, true, false),
        ("failed", "failed", true, false, false),
        ("running", "running", true, false, false),
        ("waiting", "waiting", false, false, false),
        ("review", "completed", false, false, false),
    ];
    fixture.app.hosts[0].page.threads = rows.into_iter().map(|(id, status, working, request, pinned)| {
        Thread::parse(0, json!({"id":id,"title":id,"status":status,"updatedAt":"2026-11-02T12:00:00Z",
            "lineage":{"parentThreadId":null},"inbox":{"settled":false,"working":working,"pendingReview":id=="review",
            "pendingRequestCount":u64::from(request),"queuedCount":0,"runId":format!("run-{id}"),"pinnedAt":pinned.then_some("2026-11-02T12:00:00Z")}})).unwrap()
    }).collect();
    let seen = fixture.app.hosts[0]
        .page
        .threads
        .iter()
        .find(|thread| thread.id == "read")
        .unwrap()
        .completion_generation()
        .unwrap();
    fixture
        .app
        .state
        .save_completion_read("native-0", "read", &seen)
        .unwrap();
    for thread in ["idle", "stopped", "waiting"] {
        fixture
            .app
            .state
            .mark_thread_read("native-0", thread, None)
            .unwrap();
    }
    fixture.app.rebuild();
    assert_eq!(
        fixture
            .app
            .visible
            .iter()
            .map(|(index, _)| fixture.app.threads[*index].id.as_str())
            .collect::<Vec<_>>(),
        ["fresh", "idle", "read", "stopped", "waiting"]
    );
    assert_eq!(fixture.app.completed_count, 4);
    assert_eq!(fixture.app.open_section(&fixture.app.threads[0]), "Unread");
    assert!(!fixture.app.completed_collapsed);
    let generation = fixture.app.hosts[0].page.threads[0]
        .completion_generation()
        .unwrap();
    fixture
        .app
        .state
        .mark_thread_read("native-1", "fresh", Some(&generation))
        .unwrap();
    assert_eq!(
        fixture
            .app
            .open_section(&fixture.app.hosts[0].page.threads[0]),
        "Unread"
    );
    fixture
        .app
        .state
        .mark_thread_read("native-0", "fresh", Some(&generation))
        .unwrap();
    assert_eq!(
        fixture
            .app
            .open_section(&fixture.app.hosts[0].page.threads[0]),
        "Completed"
    );
    fixture.app.hosts[0].page.threads[0].raw["inbox"]["runId"] = json!("next-native-run");
    assert_eq!(
        fixture
            .app
            .open_section(&fixture.app.hosts[0].page.threads[0]),
        "Unread"
    );
    fixture
        .app
        .dispatch(Intent::Lane("Running".into()))
        .unwrap();
    assert_eq!(
        fixture
            .app
            .visible
            .iter()
            .map(|(index, _)| fixture.app.threads[*index].id.as_str())
            .collect::<Vec<_>>(),
        ["failed", "request", "review", "running"]
    );
    let failed = fixture
        .app
        .threads
        .iter()
        .find(|thread| thread.id == "failed")
        .unwrap();
    fixture
        .app
        .state
        .mark_thread_read(
            "native-0",
            &failed.id,
            failed.activity_generation().as_deref(),
        )
        .unwrap();
    fixture.app.rebuild();
    assert_eq!(
        fixture.app.visible.len(),
        4,
        "reading cannot finish a native run or clear attention"
    );
    fixture.app.dispatch(Intent::Lane("Pins".into())).unwrap();
    assert_eq!(fixture.app.selected_thread().unwrap().id, "read");
}

#[test]
fn explicit_verified_open_records_only_its_source_read_and_never_settles() {
    let mut fixture = Fixture::new();
    fixture.load_pages();
    fixture.app.open(0, "thread-review".into()).unwrap();
    assert!(
        fixture.app.state.snapshot()["threadReads"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let deadline = Instant::now() + Duration::from_secs(8);
    while fixture.app.active.as_ref().unwrap().navigation.is_some() {
        let event = fixture
            .app
            .rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        fixture.app.handle(event).unwrap();
    }
    fixture.drain_pages();
    assert_eq!(
        fixture.app.state.snapshot()["threadReads"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let target = fixture
        .app
        .threads
        .iter()
        .find(|thread| thread.profile == 0 && thread.id == "thread-review")
        .unwrap();
    assert_eq!(fixture.app.open_section(target), "Completed");
    assert!(!target.reviewed());
    assert_eq!(
        fixture.app.state.snapshot()["threadReads"][0],
        json!({"environmentId":"native-0","threadId":"thread-review","generation":target.activity_generation()})
    );
    assert!(
        fixture.app.state.snapshot()["completionReads"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let other = fixture
        .app
        .threads
        .iter()
        .find(|thread| thread.profile == 1 && thread.id == "thread-review")
        .unwrap();
    assert_eq!(fixture.app.open_section(other), "Unread");
    assert!(fixture.app.state.pending_records().is_empty());
    assert!(!fixture.native_states[0].exists());
}

#[test]
fn settle_action_targets_highlighted_source_without_detaching_the_draft() {
    let mut surface = crate::slt_ui::SurfaceState::new();
    let mut fixture = Fixture::new();
    fixture.load_pages();
    fixture.open(0);
    fixture
        .app
        .replace_text("Keep the attached draft and its source".into());
    fixture.app.focus = Focus::Navigator;
    fixture.app.selected = fixture
        .app
        .visible
        .iter()
        .position(|(index, _)| {
            fixture.app.threads[*index].profile == 1
                && fixture.app.threads[*index].id == "thread-review"
        })
        .unwrap();
    fixture
        .app
        .surface_action(
            crate::slt_ui::Action::Command("reviewed".into()),
            &mut surface,
        )
        .unwrap();
    let event = fixture.next_mutation();
    assert!(
        matches!(&event, Background::Mutation { context, fields, result: Ok(_), .. } if context.profile == 1 && fields["threadId"] == "thread-review" && fields["action"] == "settle")
    );
    fixture.app.handle(event).unwrap();
    fixture.drain_pages();
    assert_eq!(fixture.app.active.as_ref().unwrap().thread, "thread-a");
    assert_eq!(fixture.app.text(), "Keep the attached draft and its source");
    assert_eq!(
        fixture.app.state.draft("native-0", "thread-a"),
        fixture.app.text()
    );
    fixture
        .app
        .dispatch(Intent::Lane("Settled".into()))
        .unwrap();
    fixture.app.selected = fixture
        .app
        .visible
        .iter()
        .position(|(index, _)| {
            fixture.app.threads[*index].profile == 1
                && fixture.app.threads[*index].id == "thread-review"
        })
        .unwrap();
    fixture
        .app
        .surface_action(
            crate::slt_ui::Action::Command("reviewed".into()),
            &mut surface,
        )
        .unwrap();
    let event = fixture.next_mutation();
    assert!(
        matches!(&event, Background::Mutation { fields, result: Ok(_), .. } if fields["action"] == "unsettle")
    );
    fixture.app.handle(event).unwrap();
    fixture.drain_pages();
    fixture.app.focus = Focus::Composer;
    fixture
        .app
        .surface_action(
            crate::slt_ui::Action::Command("reviewed".into()),
            &mut surface,
        )
        .unwrap();
    let event = fixture.next_mutation();
    assert!(
        matches!(&event, Background::Mutation { fields, result: Err(_), .. } if fields["threadId"] == "thread-a")
    );
    fixture.app.handle(event).unwrap();
    assert!(fixture.app.state.pending_records().is_empty());
}

#[test]
fn uncertain_settlement_retains_original_id_and_reconciles_only_explicitly() {
    let mut fixture = Fixture::new();
    let config_path = &fixture.app.environments[0].host_config;
    let mut config: Value = serde_json::from_slice(&fs::read(config_path).unwrap()).unwrap();
    config["fixture"]["dropAckOnce"] = json!(true);
    fs::write(config_path, config.to_string()).unwrap();
    fixture.app.scope = Some(0);
    fixture.load_pages();
    fixture.app.focus = Focus::Navigator;
    fixture.app.selected = fixture
        .app
        .visible
        .iter()
        .position(|(index, _)| fixture.app.threads[*index].id == "thread-review")
        .unwrap();
    fixture.app.command("settle").unwrap();
    let event = fixture.next_mutation();
    assert!(matches!(
        &event,
        Background::Mutation { result: Err(_), .. }
    ));
    fixture.app.handle(event).unwrap();
    let original = fixture
        .app
        .state
        .pending("native-0", PendingLane::Ordinary)
        .unwrap();
    fixture.load_pages();
    assert_eq!(
        fixture.app.state.pending("native-0", PendingLane::Ordinary),
        Some(original.clone())
    );
    let native: Value =
        serde_json::from_slice(&fs::read(&fixture.native_states[0]).unwrap()).unwrap();
    assert_eq!(native["effects"], 1);
    fixture.app.command("recover").unwrap();
    let review = fixture.app.dialog.as_ref().unwrap().choices[0]
        .intent
        .clone();
    fixture.app.dispatch(review).unwrap();
    let retry = fixture
        .app
        .dialog
        .as_ref()
        .unwrap()
        .choices
        .iter()
        .find(|choice| matches!(choice.intent, Intent::Recover(..)))
        .unwrap()
        .intent
        .clone();
    fixture.app.dispatch(retry).unwrap();
    let event = fixture.next_mutation();
    assert!(
        matches!(&event, Background::Mutation { id, result: Ok(_), .. } if original["id"] == *id)
    );
    fixture.app.handle(event).unwrap();
    assert!(fixture.app.state.pending_records().is_empty());
    let native: Value =
        serde_json::from_slice(&fs::read(&fixture.native_states[0]).unwrap()).unwrap();
    assert_eq!(native["effects"], 1);
}

#[test]
fn acknowledged_send_preserves_newer_identical_human_draft() {
    let mut fixture = Fixture::new();
    let pause = fixture.hold_acknowledgement(0);
    fixture.open(0);
    fixture
        .app
        .replace_text("Exact human text\n日本語 · no orchestration suffix".into());
    fixture.app.flush_draft().unwrap();
    let submitted = fixture.app.draft_version;
    fixture.app.command("send").unwrap();
    let original = fixture
        .app
        .state
        .pending("native-0", PendingLane::Ordinary)
        .unwrap();
    assert_eq!(
        original["message"],
        "Exact human text\n日本語 · no orchestration suffix"
    );
    fixture.app.replace_text(String::new());
    fixture
        .app
        .replace_text("Exact human text\n日本語 · no orchestration suffix".into());
    fixture.app.flush_draft().unwrap();
    assert!(fixture.app.draft_version > submitted);
    fs::remove_file(pause).unwrap();
    let acknowledgement = fixture.next_mutation();
    assert!(matches!(
        &acknowledgement,
        Background::Mutation { result: Ok(_), .. }
    ));
    let native: Value =
        serde_json::from_slice(&fs::read(&fixture.native_states[0]).unwrap()).unwrap();
    assert!(
        array(&native["projections"]["thread-a"], "turnItems")
            .iter()
            .any(|item| { item["type"] == "user_message" && item["text"] == original["message"] }),
        "native dispatch must preserve the human message exactly"
    );
    fixture.app.handle(acknowledgement).unwrap();
    assert_eq!(
        fixture.app.text(),
        "Exact human text\n日本語 · no orchestration suffix"
    );
    assert_eq!(
        fixture.app.state.draft("native-0", "thread-a"),
        "Exact human text\n日本語 · no orchestration suffix"
    );
    assert!(
        fixture
            .app
            .state
            .pending("native-0", PendingLane::Ordinary)
            .is_none()
    );
    let disk: Value = serde_json::from_slice(
        &fs::read(fixture.directory.path().join("rust-state.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        disk["drafts"][ThreadIdentity::new("native-0", "thread-a").key()],
        "Exact human text\n日本語 · no orchestration suffix"
    );
}

#[test]
fn late_ack_event_after_host_switch_cannot_clear_same_thread_id_elsewhere() {
    let mut fixture = Fixture::new();
    fixture.open(0);
    fixture.app.replace_text("original source".into());
    fixture.app.command("send").unwrap();
    let acknowledgement = fixture.next_mutation();
    assert!(matches!(
        &acknowledgement,
        Background::Mutation { result: Ok(_), .. }
    ));
    fixture.open(1);
    fixture.app.replace_text("second source draft".into());
    fixture.app.flush_draft().unwrap();
    fixture.app.handle(acknowledgement).unwrap();
    assert_eq!(fixture.app.active.as_ref().unwrap().profile, 1);
    assert_eq!(fixture.app.text(), "second source draft");
    assert_eq!(
        fixture.app.state.draft("native-1", "thread-a"),
        "second source draft"
    );
    assert!(fixture.app.state.draft("native-0", "thread-a").is_empty());
}

#[test]
fn delayed_autosave_cannot_resurrect_acknowledged_text() {
    let mut fixture = Fixture::new();
    fixture.open(0);
    fixture.app.replace_text("retire once".into());
    fixture.app.flush_draft().unwrap();
    let (release, gate) = bounded::<()>(0);
    fixture
        .app
        .storage_pool
        .submit(move || {
            let _ = gate.recv();
        })
        .unwrap();
    fixture.app.schedule_save().unwrap();
    fixture.app.command("send").unwrap();
    let acknowledgement = fixture.next_mutation();
    assert!(matches!(
        &acknowledgement,
        Background::Mutation { result: Ok(_), .. }
    ));
    // The worker committed the ACK, but the old editor is still drawn. Flush
    // must honor its newer cache marker before the UI consumes the ACK event.
    fixture.app.flush_draft().unwrap();
    assert!(fixture.app.text().is_empty());
    release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let event = fixture
            .app
            .rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        let saved = matches!(event, Background::Saved { .. });
        fixture.app.handle(event).unwrap();
        if saved {
            break;
        }
    }
    fixture.app.handle(acknowledgement).unwrap();
    assert!(fixture.app.state.draft("native-0", "thread-a").is_empty());
    assert!(fixture.app.text().is_empty());
}

#[test]
fn leaf_append_supersedes_queued_autosave_and_pending_send_ack() {
    let mut fixture = Fixture::new();
    let pause = fixture.hold_acknowledgement(0);
    fixture.open(0);
    fixture.app.replace_text("Submitted draft".into());
    fixture.app.command("send").unwrap();
    fixture.app.replace_text("Next draft".into());
    let (release, gate) = bounded::<()>(0);
    fixture
        .app
        .storage_pool
        .submit(move || {
            let _ = gate.recv();
        })
        .unwrap();
    fixture.app.schedule_save().unwrap();
    let (saved, autosave_done) = bounded(1);
    fixture
        .app
        .storage_pool
        .submit(move || {
            let _ = saved.send(());
        })
        .unwrap();

    let identity = fixture.app.draft_key().unwrap();
    let dir = fixture
        .app
        .state
        .path()
        .with_added_extension("reviews")
        .join(workspace::digest(&identity.key()))
        .join("fixture-review");
    fs::create_dir_all(&dir).unwrap();
    let manifest = json!({
        "source": {"environment": identity.environment, "thread": identity.thread,
                   "item": "workspace-diff/working-tree", "revision": "fixture"},
        "kind": "patch", "digest": "fixture"
    });
    fs::write(dir.join("source.json"), manifest.to_string()).unwrap();
    fs::write(
        dir.join("result.json"),
        r#"{"outcome":"sent","verdict":"approve","text":"Review verdict"}"#,
    )
    .unwrap();
    fixture
        .app
        .leaf_action(leaf::ReviewAction::Insert(
            dir,
            serde_json::from_value(manifest).unwrap(),
            workspace::digest("Review verdict"),
        ))
        .unwrap();
    release.send(()).unwrap();
    autosave_done.recv_timeout(Duration::from_secs(3)).unwrap();
    assert!(
        fixture.app.save_at.is_none(),
        "append already committed the draft"
    );

    fs::remove_file(pause).unwrap();
    let ack = fixture.next_mutation();
    assert!(matches!(&ack, Background::Mutation { result: Ok(_), .. }));
    fixture.app.handle(ack).unwrap();
    assert_eq!(fixture.app.text(), "Next draft\n\nReview verdict");
    assert_eq!(
        fixture
            .app
            .state
            .draft(&identity.environment, &identity.thread),
        fixture.app.text()
    );
}

#[test]
fn stale_host_results_never_replace_a_newer_scope() {
    let mut fixture = Fixture::new();
    fixture.app.hosts[0].generation = 2;
    fixture.app.hosts[0].page = ThreadPage::parse(
        0,
        json!({"threads": [{"id": "newer", "title": "Newer view"}]}),
    )
    .unwrap();
    fixture
        .app
        .handle(Background::Page {
            profile: 0,
            generation: 1,
            append: false,
            result: Ok(json!({"threads": [{"id": "old", "title": "Obsolete view"}]})),
        })
        .unwrap();
    assert_eq!(fixture.app.hosts[0].page.threads[0].id, "newer");
}

#[test]
fn two_hanging_hosts_do_not_delay_a_healthy_third_metadata_source() {
    struct HungHelpers(Vec<PathBuf>);
    impl Drop for HungHelpers {
        fn drop(&mut self) {
            for path in &self.0 {
                if let Some(pid) = fs::read_to_string(path)
                    .ok()
                    .and_then(|value| value.parse::<i32>().ok())
                {
                    // SAFETY: the PID file is written only by this test's
                    // private helper, which remains alive until this guard.
                    unsafe {
                        libc::kill(pid, libc::SIGTERM);
                    }
                }
            }
        }
    }
    let mut fixture = Fixture::new();
    let adapter = fixture.directory.path().join("hang.mjs");
    fs::write(&adapter, "import {writeFileSync} from 'node:fs'; writeFileSync(process.argv.at(-1)+'.pid',String(process.pid),{mode:0o600}); setInterval(()=>{},1000);\n").unwrap();
    let mut sources = Vec::new();
    let mut pids = Vec::new();
    for index in 0..2 {
        let mut environment = fixture.app.environments[index].clone();
        environment.adapter = adapter.to_string_lossy().into_owned();
        environment.default_for_new = false;
        pids.push(PathBuf::from(format!("{}.pid", environment.host_config)));
        sources.push(environment);
    }
    let mut healthy = fixture.app.environments[0].clone();
    healthy.id = "healthy-third".into();
    // This fixture's native identity still has to match its host configuration.
    sources[0].environment_id = "silent-0".into();
    sources[1].environment_id = "silent-1".into();
    sources.push(healthy);
    let _helpers = HungHelpers(pids.clone());
    fixture.app = App::new(Args::default(), sources, fixture.app.state.clone()).unwrap();
    fixture.app.refresh(false, false).unwrap();
    let deadline = Instant::now() + Duration::from_secs(4);
    while fixture.app.hosts[2].page.threads.is_empty() || pids.iter().any(|path| !path.exists()) {
        assert!(
            Instant::now() < deadline,
            "silent hosts blocked healthy metadata"
        );
        if let Ok(event) = fixture.app.rx.recv_timeout(Duration::from_millis(20)) {
            fixture.app.handle(event).unwrap();
        }
    }
    assert!(fixture.app.hosts[0].loading && fixture.app.hosts[1].loading);
    assert!(
        fixture.app.hosts[2]
            .page
            .threads
            .iter()
            .all(|thread| thread.profile == 2)
    );
}

fn live_snapshot(revision: u64) -> Value {
    json!({"revision": revision, "threadId": "thread-a", "title": "Fixture", "model": "model",
        "status": "running", "activeRunId": "run-a", "state": "live", "live": true,
        "historical": false, "hasMore": false, "limited": false, "requests": [],
        "items": [{"key": "thread-a/answer", "sourceThreadId": "thread-a", "itemId": "answer",
            "kind": "assistant_message", "text": "First", "streaming": true, "truncated": false, "attachmentCount": 0}]})
}

fn synthetic_attachment(app: &mut App) {
    let mut projection = Projection::default();
    projection
        .apply_snapshot(live_snapshot(1), "thread-a")
        .unwrap();
    app.generation = 7;
    app.active = Some(Active {
        profile: 0,
        thread: "thread-a".into(),
        generation: 7,
        navigation: None,
        connection: None,
        hello: Value::Null,
        projection,
        summary: None,
        requests: Vec::new(),
        status: "Live".into(),
    });
    // Coalesce reads so the requested source is observable without networking.
    app.hosts[0].loading = true;
}

#[test]
fn changed_or_cancelled_request_preserves_fresh_unsaved_answer_on_its_original_source() {
    for cancelled in [false, true] {
        let mut fixture = Fixture::new();
        let log = fixture.directory.path().join("native-requests.jsonl");
        let config_path = fixture.directory.path().join("host-0/host.json");
        let mut config: Value = serde_json::from_slice(&fs::read(&config_path).unwrap()).unwrap();
        config["fixture"]["logFile"] = json!(log);
        fs::write(&config_path, serde_json::to_vec(&config).unwrap()).unwrap();
        fixture.open_thread(0, "thread-question");

        let active = fixture.app.active.as_ref().unwrap();
        let generation = active.generation;
        let mut page = active.projection.snapshot().unwrap().as_wire_value();
        let revision = page["revision"].as_u64().unwrap();
        let mut original = active.requests[0].clone();
        original["revision"] = json!("a".repeat(64));
        original["questions"][0]["allowCustomAnswer"] = json!(true);
        page["revision"] = json!(revision + 1);
        page["requests"] = json!([original.clone()]);
        fixture
            .app
            .handle(Background::Packet {
                generation,
                packet: Packet::event("native-0", "view", page.clone()),
            })
            .unwrap();
        fixture.app.review_request(original.clone()).unwrap();
        fixture.app.question_option(json!("Continue")).unwrap();
        let form =
            crate::attention::Form::from_request("native-0", "thread-question", &original).unwrap();
        assert_eq!(
            form.load_draft(&fixture.app.state).unwrap().unwrap()["choice"],
            "Continue"
        );

        fixture.app.dispatch(Intent::QuestionBack).unwrap();
        fixture.app.edit_field(InputTarget::Question).unwrap();
        let freshest = "Fresh résumé 🙂\n日本語  \n  unfinished ";
        let mut backend = ::slt::TestBackend::new(86, 31);
        let mut surface = crate::slt_ui::SurfaceState::new();
        for _ in 0..4 {
            backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
        }
        backend.run_with_events(
            ::slt::EventBuilder::new()
                .key_with(::slt::KeyCode::Char('a'), ::slt::KeyModifiers::CONTROL)
                .paste(freshest)
                .build(),
            |ctx| fixture.draw_slt(ctx, &mut surface),
        );
        assert_eq!(fixture.app.modal_editor, freshest);
        assert!(
            fixture.app.form_save_at.is_some(),
            "answer edit must still await its debounce"
        );
        assert_eq!(
            fixture.app.request_edit.as_ref().unwrap().answers["choice"],
            "Continue"
        );
        assert_eq!(
            form.load_draft(&fixture.app.state).unwrap().unwrap()["choice"],
            "Continue"
        );

        let mut replacement = original.clone();
        replacement["revision"] = json!("b".repeat(64));
        replacement["questions"][0]["question"] = json!("Changed native wording");
        page["revision"] = json!(revision + 2);
        page["requests"] = if cancelled {
            json!([])
        } else {
            json!([replacement.clone()])
        };
        fixture
            .app
            .handle(Background::Packet {
                generation,
                packet: Packet::event("native-0", "view", page),
            })
            .unwrap();

        assert!(fixture.app.request_edit.is_none() && fixture.app.dialog.is_none());
        assert!(fixture.app.form_save_at.is_none());
        assert_eq!(
            form.load_draft(&fixture.app.state).unwrap().unwrap()["choice"],
            freshest,
            "packet invalidation must flush the freshest editor text, cancelled={cancelled}"
        );
        let saved = fixture.app.state.snapshot();
        let drafts = saved["attentionDrafts"].as_object().unwrap();
        assert_eq!(drafts.len(), 1);
        assert_eq!(
            drafts[&form.source.key().unwrap()]["source"],
            json!({
                "environmentId":"native-0", "threadId":"thread-question", "requestId":original["id"], "revision":original["revision"]
            })
        );
        assert!(
            crate::attention::Form::from_request("native-0", "thread-question", &replacement)
                .unwrap()
                .load_draft(&fixture.app.state)
                .unwrap()
                .is_none()
        );
        assert!(fixture.app.state.pending_records().is_empty());
        let native_effects = fs::read(&fixture.native_states[0])
            .ok()
            .map(|bytes| {
                serde_json::from_slice::<Value>(&bytes).unwrap()["effects"]
                    .as_u64()
                    .unwrap()
            })
            .unwrap_or(0);
        assert_eq!(
            native_effects, 0,
            "source invalidation must never submit an answer"
        );
        let native_calls = fs::read_to_string(&log).unwrap();
        assert!(
            native_calls.lines().all(|line| {
                let call: Value = serde_json::from_str(line).unwrap();
                call["native"] != "orchestration.dispatchCommand"
                    && call["native"] != "orchestration.launchThread"
            }),
            "no native mutation may be dispatched by source invalidation"
        );
    }
}

#[test]
fn lifecycle_refresh_is_source_specific_and_ignores_text_chunks_and_search_pages() {
    let mut fixture = Fixture::new();
    synthetic_attachment(&mut fixture.app);
    let mut value = live_snapshot(2);
    value["items"][0]["text"] = json!("A streaming text update");
    fixture
        .app
        .handle(Background::Packet {
            generation: 7,
            packet: Packet::event("native-0", "view", value.clone()),
        })
        .unwrap();
    assert!(fixture.app.hosts[0].queued.is_none());
    value["revision"] = json!(3);
    value["status"] = json!("completed");
    value["activeRunId"] = Value::Null;
    fixture
        .app
        .handle(Background::Packet {
            generation: 7,
            packet: Packet::event("native-0", "view", value.clone()),
        })
        .unwrap();
    assert_eq!(
        fixture.app.hosts[0].queued,
        Some((false, false, String::new(), true))
    );
    assert!(fixture.app.hosts[1].queued.is_none() && !fixture.app.hosts[1].loading);
    fixture.app.hosts[0].queued = None;
    fixture.app.server_search = true;
    value["revision"] = json!(4);
    value["requests"] = json!([{"id": "new-request", "revision": "new-offer"}]);
    fixture
        .app
        .handle(Background::Packet {
            generation: 7,
            packet: Packet::event("native-0", "view", value),
        })
        .unwrap();
    assert!(fixture.app.hosts[0].queued.is_none());
}

#[test]
fn obsolete_navigation_ack_cannot_unlock_the_current_live_transition() {
    let mut fixture = Fixture::new();
    synthetic_attachment(&mut fixture.app);
    fixture.app.follow = true;
    let active = fixture.app.active.as_mut().unwrap();
    active.navigation = Some(Navigation {
        token: 4,
        target: NavigationTarget::Live { saw_sync: false },
        base: 1,
        acknowledged: false,
    });
    fixture
        .app
        .read_result(ReadKind::History { navigation: 3 }, json!({}))
        .unwrap();
    assert!(fixture.app.follow);
    assert!(
        !fixture
            .app
            .active
            .as_ref()
            .unwrap()
            .navigation
            .as_ref()
            .unwrap()
            .acknowledged
    );
    fixture
        .app
        .read_result(ReadKind::Watch { navigation: 4 }, json!({}))
        .unwrap();
    assert!(fixture.app.active.as_ref().unwrap().navigation.is_some());
    let mut sync = live_snapshot(2);
    sync["state"] = json!("synchronizing");
    sync["live"] = json!(false);
    fixture
        .app
        .handle(Background::Packet {
            generation: 7,
            packet: Packet::event("native-0", "view", sync),
        })
        .unwrap();
    assert!(fixture.app.active.as_ref().unwrap().navigation.is_some());
    fixture
        .app
        .handle(Background::Packet {
            generation: 7,
            packet: Packet::event("native-0", "view", live_snapshot(3)),
        })
        .unwrap();
    assert!(fixture.app.active.as_ref().unwrap().navigation.is_none());
}

#[test]
fn historical_snapshot_waits_for_its_navigation_acknowledgement() {
    let mut fixture = Fixture::new();
    synthetic_attachment(&mut fixture.app);
    fixture.app.active.as_mut().unwrap().navigation = Some(Navigation {
        token: 5,
        target: NavigationTarget::History,
        base: 1,
        acknowledged: false,
    });
    let mut history = live_snapshot(2);
    history["state"] = json!("historical");
    history["historical"] = json!(true);
    history["live"] = json!(false);
    fixture
        .app
        .handle(Background::Packet {
            generation: 7,
            packet: Packet::event("native-0", "view", history),
        })
        .unwrap();
    assert!(fixture.app.active.as_ref().unwrap().navigation.is_some());

    fixture
        .app
        .read_result(ReadKind::History { navigation: 5 }, json!({}))
        .unwrap();
    assert!(fixture.app.active.as_ref().unwrap().navigation.is_none());
}

#[test]
fn source_inventory_keeps_empty_projects_and_rejects_malformed_replacement_atomically() {
    let mut fixture = Fixture::new();
    fixture.load_pages();
    fixture.app.search_projects();
    assert!(
        fixture
            .app
            .dialog
            .as_ref()
            .unwrap()
            .choices
            .iter()
            .any(|choice| choice.label == "Empty project")
    );
    let mut surface = crate::slt_ui::SurfaceState::new();
    fixture.app.populate_surface(&mut surface);
    assert!(
        surface
            .projects
            .iter()
            .any(|source| source.environment == "native-0" && source.project_id == "project-empty")
    );
    let previous = fixture.app.hosts[0].projects.clone();
    let generation = fixture.app.hosts[0].generation;
    fixture.app.handle(Background::Page {profile:0,generation,append:false,result:Ok(json!({
        "projects":[{"id":"project-a","title":"First"},{"id":"project-a","title":"Duplicate"}],"projectsMore":false,"threads":[],"more":false
    }))}).unwrap();
    assert_eq!(fixture.app.hosts[0].projects, previous);
    assert!(
        fixture.app.hosts[0]
            .error
            .contains("duplicate native project identity")
    );
}

#[test]
fn active_question_keeps_snapshot_project_after_search_removes_its_row() {
    let mut fixture = Fixture::new();
    fixture.load_pages();
    fixture.open_thread(0, "thread-question");
    for host in &mut fixture.app.hosts {
        host.page.threads.retain(|row| row.id == "thread-fork");
    }
    fixture.app.rebuild();
    let mut surface = crate::slt_ui::SurfaceState::new();
    fixture.app.populate_surface(&mut surface);
    let question = surface
        .questions
        .iter()
        .find(|q| q.source.thread == "thread-question")
        .unwrap();
    assert_eq!(question.source.project_id, "project-a");
    assert_eq!(question.source.project, "Fixture project");
    assert_eq!(question.source.environment, "native-0");
    assert_eq!(surface.source.as_ref().unwrap(), &question.source);
    surface.attention_mode = true;
    let mut backend = ::slt::TestBackend::new(110, 38);
    for _ in 0..2 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    backend.assert_contains("Fixture project");
    backend.assert_not_contains("needs complete native source identities");
}

#[test]
fn metadata_running_page_does_not_clear_observed_unopened_completion() {
    let mut fixture = Fixture::new();
    let first = "a".repeat(64);
    let next = "b".repeat(64);
    for (generation, status, expected_unread) in [
        (Some(first.as_str()), "completed", false),
        (Some(next.as_str()), "completed", true),
        (None, "running", true),
    ] {
        let host_generation = fixture.app.hosts[0].generation;
        fixture.app.handle(Background::Page {profile:0,generation:host_generation,append:false,result:Ok(json!({"threads":[{
            "id":"thread-review","title":"Observed source","projectId":"project-a","status":status,
            "inbox":{"activityGeneration":generation,"activityAt":"2026-11-04T12:00:00Z","working":status=="running"}
        }],"more":false,"projects":[],"projectsMore":false}))}).unwrap();
        if generation == Some(first.as_str()) {
            fixture
                .app
                .state
                .mark_thread_read("native-0", "thread-review", generation)
                .unwrap();
        }
        assert_eq!(
            fixture.app.open_section(&fixture.app.threads[0]) == "Unread",
            expected_unread
        );
    }
    assert!(
        fixture.app.threads[0].running(),
        "read state must not hide native running membership"
    );
}

#[test]
fn returning_slt_focus_to_prompt_settles_displayed_source_without_editing() {
    let mut fixture = Fixture::new();
    fixture.load_pages();
    fixture.open_thread(0, "thread-review");
    fixture.drain_pages();
    let mut backend = ::slt::TestBackend::new(110, 38)
        .with_run_config(::slt::RunConfig::default().activation_boundaries(true));
    let mut surface = crate::slt_ui::SurfaceState::new();
    for _ in 0..3 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    backend.run_with_events(
        ::slt::EventBuilder::new()
            .key_code(::slt::KeyCode::Esc)
            .build(),
        |ctx| fixture.draw_slt(ctx, &mut surface),
    );
    backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    fixture.app.selected = fixture
        .app
        .visible
        .iter()
        .position(|(i, _)| {
            fixture.app.threads[*i].profile == 0 && fixture.app.threads[*i].id == "thread-fork"
        })
        .unwrap();
    fixture.app.focus = Focus::Navigator;
    backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    let (x, y) = backend.find_text("❯").expect("composer prompt glyph");
    backend.run_with_events(::slt::EventBuilder::new().click(x + 2, y).build(), |ctx| {
        fixture.draw_slt(ctx, &mut surface)
    });
    while backend.has_pending_input() {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    backend.run_with_events(
        ::slt::EventBuilder::new()
            .key_with(::slt::KeyCode::Char('t'), ::slt::KeyModifiers::CONTROL)
            .build(),
        |ctx| fixture.draw_slt(ctx, &mut surface),
    );
    for _ in 0..4 {
        if !backend.has_pending_input() {
            break;
        }
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    let pending = fixture
        .app
        .state
        .pending("native-0", PendingLane::Ordinary)
        .unwrap();
    assert_eq!(pending["threadId"], "thread-review");
    assert_eq!(fixture.app.active.as_ref().unwrap().thread, "thread-review");
    assert_eq!(fixture.app.text(), "");
    let event = fixture.next_mutation();
    fixture.app.handle(event).unwrap();
    let native: Value =
        serde_json::from_slice(&fs::read(&fixture.native_states[0]).unwrap()).unwrap();
    assert_eq!(
        native["projections"]["thread-review"]["thread"]["settledOverride"],
        "settled"
    );
    assert!(native["projections"]["thread-fork"]["thread"]["settledOverride"].is_null());
}

#[test]
fn loaded_navigation_and_restore_read_active_slt_layout() {
    let mut fixture = Fixture::new();
    fixture.load_pages();
    fixture.open_thread(0, "thread-review");
    let mut snapshot = fixture
        .app
        .active
        .as_ref()
        .unwrap()
        .projection
        .snapshot()
        .unwrap()
        .as_wire_value();
    snapshot["revision"] = json!(snapshot["revision"].as_u64().unwrap() + 100);
    snapshot["items"][1]["text"] = json!(
        (0..60)
            .map(|index| format!("Long source paragraph {index}.\n\n"))
            .collect::<String>()
    );
    fixture
        .app
        .active
        .as_mut()
        .unwrap()
        .projection
        .apply_snapshot(snapshot.clone(), "thread-review")
        .unwrap();
    let mut backend = ::slt::TestBackend::new(110, 38).with_run_config(
        ::slt::RunConfig::default()
            .activation_boundaries(true)
            .idle_redraw(false),
    );
    let mut surface = crate::slt_ui::SurfaceState::new();
    let identity = json!(["profile-0", "native-0", "thread-review"]).to_string();
    let jump: &[&str] = &["loaded-jump 1"];
    let find: &[&str] = &["find Inspect Finished refactor", "find-next"];
    for commands in [jump, find] {
        fixture.app.follow = true;
        for _ in 0..4 {
            backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
        }
        assert!(fixture.app.follow);
        assert!(fixture.app.transcript_scroll > 0);
        for command in commands {
            fixture.app.command(command).unwrap();
        }
        for _ in 0..4 {
            backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
            if fixture.app.workspace.pending_jump.is_none() {
                break;
            }
        }
        assert!(
            fixture.app.workspace.pending_jump.is_none(),
            "valid layout accepted the jump"
        );
        assert!(
            !fixture.app.follow,
            "accepted jump preserves navigation intent"
        );
        backend.assert_contains("Inspect Finished refactor.");
        let saved = fixture.app.state.snapshot()["rustReadingPositions"][&identity].clone();
        assert_eq!(
            saved["follow"], false,
            "persist accepted position before another action"
        );
        assert_eq!(saved["offset"], 0);
        assert!(
            saved["digest"]
                .as_str()
                .is_some_and(|digest| digest.len() == 64)
        );
    }
    let saved = fixture.app.state.snapshot()["rustReadingPositions"][&identity].clone();
    fixture.open_thread(0, "thread-fork");
    let returned = &fixture.app.return_positions["0\0thread-review"];
    assert_eq!((returned.0, returned.1), (0, false));
    for _ in 0..3 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    fixture.open_thread(0, "thread-review");
    fixture
        .app
        .active
        .as_mut()
        .unwrap()
        .projection
        .apply_snapshot(snapshot, "thread-review")
        .unwrap();
    for _ in 0..4 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    backend.assert_contains("Inspect Finished refactor.");
    assert_eq!(fixture.app.transcript_scroll, 0);
    assert!(!fixture.app.follow);
    assert_eq!(
        fixture.app.state.snapshot()["rustReadingPositions"][&identity],
        saved
    );
    fixture.app.command("loaded-jump 1").unwrap();
    backend.run_with_events(::slt::EventBuilder::new().resize(86, 31).build(), |ctx| {
        fixture.draw_slt(ctx, &mut surface);
    });
    assert!(
        fixture.app.workspace.pending_jump.is_some(),
        "resize waits for valid geometry"
    );
    for _ in 0..3 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    assert!(fixture.app.workspace.pending_jump.is_none());
    assert!(!fixture.app.follow);
    backend.assert_contains("Inspect Finished refactor.");
    let position = fixture.app.state.snapshot()["rustReadingPositions"][&identity].clone();
    for _ in 0..3 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    assert_eq!(
        fixture.app.state.snapshot()["rustReadingPositions"][&identity],
        position,
        "idle frames do not change the anchor"
    );
    fixture.app.follow = true;
    for _ in 0..3 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    let old_bottom = fixture.app.transcript_scroll;
    let mut growth = fixture
        .app
        .active
        .as_ref()
        .unwrap()
        .projection
        .snapshot()
        .unwrap()
        .as_wire_value();
    growth["revision"] = json!(growth["revision"].as_u64().unwrap() + 1);
    let text = format!(
        "{}{}",
        growth["items"][1]["text"].as_str().unwrap(),
        "New streamed paragraph.\n\n".repeat(10)
    );
    growth["items"][1]["text"] = json!(text);
    fixture
        .app
        .active
        .as_mut()
        .unwrap()
        .projection
        .apply_snapshot(growth, "thread-review")
        .unwrap();
    for _ in 0..4 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    assert!(fixture.app.follow);
    assert!(
        fixture.app.transcript_scroll > old_bottom,
        "following tail tracks new content"
    );
    let (x, y) = backend.find_text("New streamed paragraph.").unwrap();
    backend.run_with_events(::slt::EventBuilder::new().scroll_up(x, y).build(), |ctx| {
        fixture.draw_slt(ctx, &mut surface);
    });
    assert!(!fixture.app.follow, "manual scrolling leaves the tail");
}

#[test]
fn linked_pin_shelves_use_live_parents_outside_the_peer_page() {
    let mut fixture = Fixture::new();
    for (profile, env) in fixture.app.environments.iter().enumerate() {
        let mut config: Value =
            serde_json::from_slice(&fs::read(&env.host_config).unwrap()).unwrap();
        config["fixture"]["persistInitialState"] = json!(true);
        fs::write(&env.host_config, config.to_string()).unwrap();
        assert!(!fixture.native_states[profile].exists());
    }
    fixture.load_pages();
    let mut peer: Value =
        serde_json::from_slice(&fs::read(&fixture.native_states[1]).unwrap()).unwrap();
    let template = peer["projections"]["thread-review"].clone();
    let stamp = "2026-11-02T12:00:00Z";
    peer["projections"]["thread-review"]["thread"]["archivedAt"] = Value::Null;
    peer["projections"]["thread-settled"]["thread"]["archivedAt"] = json!(stamp);
    for index in 0..205 {
        let id = format!("recent-{index:03}");
        let mut recent = template.clone();
        recent["thread"]["id"] = json!(id);
        recent["thread"]["createdAt"] = json!("2026-11-04T12:00:00Z");
        peer["projections"][&id] = recent;
    }
    fs::write(&fixture.native_states[1], peer.to_string()).unwrap();
    let mut source: Value =
        serde_json::from_slice(&fs::read(&fixture.native_states[0]).unwrap()).unwrap();
    for (id, parent) in [
        ("linked-pin", "thread-review"),
        ("archived-parent-pin", "thread-settled"),
        ("orphan-pin", "missing"),
    ] {
        let mut pin = template.clone();
        pin["thread"]["id"] = json!(id);
        pin["thread"]["pinnedAt"] = json!(stamp);
        pin["thread"]["delegatedFrom"] =
            json!({"environmentId":"native-1","threadId":parent,"title":"Fixture parent"});
        source["projections"][id] = pin;
    }
    fs::write(&fixture.native_states[0], source.to_string()).unwrap();
    fixture.load_pages();
    assert!(
        !fixture.app.hosts[1]
            .page
            .threads
            .iter()
            .any(|row| row.id == "thread-review"),
        "parent is outside the normal peer page"
    );
    let linked = fixture.app.hosts[0]
        .page
        .threads
        .iter()
        .find(|row| row.id == "linked-pin")
        .unwrap();
    assert!(linked.native_pinned());
    assert!(!linked.shelf_pinned_at(time::OffsetDateTime::now_utc()));

    fixture.app.scope = Some(0);
    fixture.app.set_lane("Pins".into()).unwrap();
    fixture.drain_pages();
    let pins = |fixture: &Fixture| {
        fixture.app.hosts[0]
            .page
            .threads
            .iter()
            .map(|row| row.id.clone())
            .collect::<HashSet<_>>()
    };
    let expected = HashSet::from(["archived-parent-pin".into(), "orphan-pin".into()]);
    assert_eq!(pins(&fixture), expected);

    fixture.app.environments[1].enabled = false;
    fixture.load_pages();
    assert_eq!(
        pins(&fixture),
        HashSet::from([
            "archived-parent-pin".into(),
            "orphan-pin".into(),
            "linked-pin".into(),
        ])
    );
}

#[test]
fn navigation_pin_replaces_older_paged_source_without_resetting_search_scope_or_draft() {
    let mut fixture = Fixture::new();
    // This checks a source outside the unranked page. Browse promotes its native pin.
    fixture.app.lane = "Open".into();
    let config_path = &fixture.app.environments[0].host_config;
    let mut config: Value = serde_json::from_slice(&fs::read(config_path).unwrap()).unwrap();
    config["fixture"]["persistInitialState"] = json!(true);
    fs::write(config_path, config.to_string()).unwrap();
    fixture.load_pages();
    let mut native: Value =
        serde_json::from_slice(&fs::read(&fixture.native_states[0]).unwrap()).unwrap();
    let original = native["projections"]["thread-review"].clone();
    native["projections"]["thread-review"]["thread"]["pinnedAt"] = json!("native-shelf-pin");
    native["projections"]["thread-review"]["thread"]["pinOrderKey"] = json!("native-shelf-order");
    for index in 0..240 {
        let id = format!("recent-{index:03}");
        let mut recent = original.clone();
        recent["thread"]["id"] = json!(id);
        recent["thread"]["createdAt"] = json!("2026-11-04T12:00:00Z");
        native["projections"][&id] = recent;
    }
    fs::write(&fixture.native_states[0], native.to_string()).unwrap();
    fixture.load_pages();
    assert!(
        !fixture.app.hosts[0]
            .page
            .threads
            .iter()
            .any(|row| row.id == "thread-review")
    );
    fixture.open_thread(0, "thread-review");
    fixture.app.refresh(true, false).unwrap();
    fixture.drain_pages();
    assert!(
        fixture.app.hosts[0]
            .page
            .threads
            .iter()
            .any(|row| row.id == "thread-review")
    );
    fixture
        .app
        .replace_text("Preserve the exact unsent draft\n🦀".into());
    fixture.app.flush_draft().unwrap();
    fixture.app.transcript_scroll = 3;
    fixture.app.follow = false;
    fixture.app.focus = Focus::Composer;
    fixture
        .app
        .workspace_dispatch(workspace::WorkspaceAction::Scope(Some(json!({
            "profileId":"profile-0","environmentId":"native-0","projectId":"project-a"
        }))))
        .unwrap();
    let project_scope = fixture.app.workspace_scope_label();
    let other = fixture.app.hosts[1]
        .page
        .threads
        .iter()
        .find(|row| row.id == "thread-review")
        .unwrap()
        .raw
        .clone();
    for (index, command) in ["pin", "settle", "unsettle", "pin"].into_iter().enumerate() {
        fixture.app.command(command).unwrap();
        if command == "pin" {
            let intent = fixture.app.dialog.as_ref().unwrap().choices[0]
                .intent
                .clone();
            fixture.app.dispatch(intent).unwrap();
        }
        let event = fixture.next_mutation();
        assert!(
            matches!(&event, Background::Mutation {context, result:Ok(value), ..}
            if context.profile == 0 && value["metadata"]["status"] == "fresh")
        );
        // Acknowledgement arrives while the human is browsing another host's
        // server search. The active source, scope and independent draft stay put.
        fixture.app.scope = Some(1);
        fixture.app.filter = "server-only-marker".into();
        fixture.app.server_search = true;
        fixture.app.hosts[1].page.search = true;
        fixture.app.hosts[1].page.query = "server-only-marker".into();
        fixture.app.handle(event).unwrap();
        let target = fixture.app.active_summary().unwrap();
        assert_eq!(target.profile, 0);
        assert_eq!(target.id, "thread-review");
        assert_eq!(target.pinned(), index != 3);
        assert_eq!(target.reviewed(), index == 1);
        if index > 0 {
            assert!(string(target.inbox(), "pinnedAt").is_empty());
        } else {
            assert_eq!(string(target.inbox(), "pinnedAt"), "native-shelf-pin");
        }
        assert_eq!(fixture.app.scope, Some(1));
        assert!(fixture.app.server_search);
        assert_eq!(fixture.app.filter, "server-only-marker");
        assert_eq!(fixture.app.hosts[1].page.query, "server-only-marker");
        assert_eq!(fixture.app.workspace_scope_label(), project_scope);
        assert_eq!(fixture.app.text(), "Preserve the exact unsent draft\n🦀");
        assert_eq!(
            fixture.app.state.draft("native-0", "thread-review"),
            fixture.app.text()
        );
        assert_eq!(
            (fixture.app.transcript_scroll, fixture.app.follow),
            (3, false)
        );
        assert_eq!(
            fixture.app.hosts[1]
                .page
                .threads
                .iter()
                .find(|row| row.id == "thread-review")
                .unwrap()
                .raw,
            other
        );
        assert!(fixture.app.state.pending_records().is_empty());
        if index == 0 {
            let retained = fixture.app.hosts[0]
                .page
                .threads
                .iter()
                .find(|row| row.id == "thread-review")
                .unwrap();
            assert_eq!(retained.raw, target.raw);
            // A search can omit the attached old source; later actions still
            // use its complete summary without inserting it into search results.
            fixture.app.hosts[0]
                .page
                .threads
                .retain(|row| row.id != "thread-review");
            fixture.app.rebuild();
        }
    }
    let native: Value =
        serde_json::from_slice(&fs::read(&fixture.native_states[0]).unwrap()).unwrap();
    assert_eq!(native["effects"], 4);
    assert_eq!(
        native["projections"]["thread-review"]["thread"]["tags"],
        json!([])
    );
    assert!(native["projections"]["thread-review"]["thread"]["pinnedAt"].is_null());
    let mut external = native;
    let thread = &mut external["projections"]["thread-review"]["thread"];
    thread["tags"] = json!(["t3oxide:navigation-pin"]);
    thread["settledOverride"] = json!("settled");
    thread["lineage"] = json!({"parentThreadId":"recent-000","rootThreadId":"recent-000","relationshipToParent":"subagent"});
    fs::write(&fixture.native_states[0], external.to_string()).unwrap();
    fixture.app.scope = Some(0);
    fixture.app.server_search = false;
    fixture.app.filter.clear();
    fixture.app.set_lane("Pins".into()).unwrap();
    fixture.drain_pages();
    assert!(fixture.app.hosts[0].page.threads.is_empty());
    let row = fixture.app.active_summary().unwrap();
    assert_eq!(row.id, "thread-review");
    assert!(row.navigation_pinned() && row.reviewed());
    assert_eq!(row.kind(), "subagent");
    let stamp = external["projections"]["thread-review"]["thread"]["updatedAt"].clone();
    external["projections"]["thread-review"]["thread"]["tags"] = json!([]);
    fs::write(&fixture.native_states[0], external.to_string()).unwrap();
    fixture.app.set_lane("Pins".into()).unwrap();
    fixture.drain_pages();
    assert!(fixture.app.hosts[0].page.threads.is_empty());
    assert!(!fixture.app.active_summary().unwrap().pinned());
    assert_eq!(
        fixture.app.active_summary().unwrap().raw["updatedAt"],
        stamp
    );
}

#[test]
fn stale_action_metadata_preserves_ack_and_disables_only_its_exact_source() {
    let mut fixture = Fixture::new();
    fixture.load_pages();
    fixture.open_thread(0, "thread-review");
    let before = fixture.app.active_summary().unwrap().raw.clone();
    let other = fixture.app.hosts[1]
        .page
        .threads
        .iter()
        .find(|row| row.id == "thread-review")
        .unwrap()
        .raw
        .clone();
    for metadata in [
        json!({"status":"stale","environmentId":"native-0","threadId":"thread-review"}),
        json!({"status":"fresh","environmentId":"native-1","threadId":"thread-review","row":before}),
    ] {
        fixture.app.mutation_done(MutationContext{profile:0,generation:fixture.app.generation,draft_version:None},
            "authentic-ack",Mutation::ThreadAction,&json!({"threadId":"thread-review","action":"navigation-pin"}),
            json!({"sequence":42,"threadId":"thread-review","action":"navigation-pin","metadata":metadata})).unwrap();
        assert!(fixture.app.notice.contains("accepted by T3"));
        assert!(fixture.app.notice.contains("stale"));
        assert!(flag(
            &fixture.app.active_summary().unwrap().raw,
            "_metadataStale"
        ));
        assert_eq!(
            fixture.app.active_summary().unwrap().inbox(),
            &before["inbox"]
        );
        assert_eq!(
            fixture.app.hosts[1]
                .page
                .threads
                .iter()
                .find(|row| row.id == "thread-review")
                .unwrap()
                .raw,
            other
        );
        fixture.app.focus = Focus::Composer;
        assert!(fixture.app.command("pin").is_err());
        assert!(fixture.app.state.pending_records().is_empty());
    }
    fixture.load_pages();
    assert!(!flag(
        &fixture.app.active_summary().unwrap().raw,
        "_metadataStale"
    ));
}

#[test]
fn duplicate_paged_summary_replaces_complete_marker_metadata_without_updated_at_change() {
    let mut fixture = Fixture::new();
    fixture.load_pages();
    fixture.open_thread(0, "thread-review");
    let mut fresh = fixture.app.active_summary().unwrap().raw.clone();
    fresh["inbox"]["navigationPinned"] = json!(true);
    fresh["inbox"]["nativeRevision"] = json!("marker-only-revision");
    fresh["inbox"].as_object_mut().unwrap().remove("pinnedAt");
    let stamp = fresh["updatedAt"].clone();
    let generation = fixture.app.hosts[0].generation;
    fixture
        .app
        .handle(Background::Page {
            profile: 0,
            generation,
            append: true,
            result: Ok(json!({"threads":[fresh],"more":false,"projects":[],"projectsMore":false})),
        })
        .unwrap();
    let active = fixture.app.active_summary().unwrap();
    assert!(active.pinned());
    assert_eq!(active.raw["updatedAt"], stamp);
    assert!(active.inbox().get("pinnedAt").is_none());
    let rows: Vec<_> = fixture.app.hosts[0]
        .page
        .threads
        .iter()
        .filter(|row| row.id == "thread-review")
        .collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].raw, active.raw);
}

#[test]
fn external_marker_stream_change_refreshes_original_search_without_changing_scope() {
    let mut fixture = Fixture::new();
    synthetic_attachment(&mut fixture.app);
    fixture.app.server_search = true;
    fixture.app.scope = Some(1);
    fixture.app.hosts[0].page.search = true;
    fixture.app.hosts[0].page.query = "original native search".into();
    let mut snapshot = live_snapshot(2);
    snapshot["navigationPinned"] = json!(true);
    fixture
        .app
        .handle(Background::Packet {
            generation: 7,
            packet: Packet::event("native-0", "view", snapshot),
        })
        .unwrap();
    assert_eq!(
        fixture.app.hosts[0].queued,
        Some((false, true, "original native search".into(), true))
    );
    assert!(fixture.app.hosts[1].queued.is_none());
    assert_eq!(fixture.app.scope, Some(1));
    assert!(fixture.app.server_search);
}

#[test]
fn shared_browse_rows_wake_snoozed_pins_and_questions_without_input() {
    let mut fixture = Fixture::new();
    fixture.app.scope = Some(0);
    fixture.app.lane = "Browse".into();
    let now = time::OffsetDateTime::now_utc();
    let wake = now + time::Duration::minutes(1);
    let stamp = wake
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let host = &mut fixture.app.hosts[0];
    host.page = ThreadPage::parse(
        0,
        json!({
            "threads": [{
                "id": "snoozed", "title": "Ask later", "status": "running",
                "inbox": {
                    "pinnedAt": stamp, "snoozedUntil": stamp, "effectiveSnoozeUntil": stamp,
                    "pendingRequestId": "question", "pendingRequestType": "user_input", "activeRunId": "run"
                }
            }],
            "nextSnoozeWakeAt": stamp,
        }),
    )
    .unwrap();
    fixture.app.rebuild();
    let view = fixture.app.view();
    assert_eq!(view.rows.len(), 1);
    assert!(!view.rows[0].pinned);
    assert!(!view.rows[0].needs_you);
    assert!(!view.rows[0].working);
    assert_eq!(view.rows[0].snooze_wake_at, Some(wake));
    assert_eq!(
        fixture.app.snooze_wake_delay(now).unwrap(),
        Some(Duration::from_secs(60))
    );
    assert!(!fixture.app.hosts[0].loading);
    assert_eq!(fixture.app.snooze_wake_delay(wake).unwrap(), None);
    assert!(fixture.app.hosts[0].loading);
    assert!(fixture.app.hosts[0].page.next_snooze_wake_at.is_none());
    fixture.drain_pages();
}

#[test]
fn leaving_pins_during_loading_queues_the_ordinary_page() {
    let mut fixture = Fixture::new();
    fixture.load_pages();
    fixture.app.scope = Some(0);
    fixture.app.set_lane("Pins".into()).unwrap();
    assert!(fixture.app.hosts[0].loading);
    fixture.app.set_lane("Open".into()).unwrap();
    assert!(fixture.app.hosts[0].queued.is_some());
    fixture.drain_pages();
    assert_eq!(fixture.app.lane, "Open");
    assert!(!fixture.app.hosts[0].page.navigation_pins_only);
    assert!(
        fixture.app.hosts[0]
            .page
            .threads
            .iter()
            .any(|row| !row.pinned())
    );
}

#[test]
fn marker_invalidation_uses_the_latest_search_request_and_never_merges_other_queries() {
    let mut fixture = Fixture::new();
    synthetic_attachment(&mut fixture.app);
    fixture.app.server_search = true;
    fixture.app.scope = Some(0);
    fixture.app.hosts[0].page.search = true;
    fixture.app.hosts[0].page.query = "old query".into();
    fixture.app.hosts[0].request = Some((false, true, "in-flight query".into(), false));
    let mut snapshot = live_snapshot(2);
    snapshot["navigationPinned"] = json!(true);
    fixture
        .app
        .handle(Background::Packet {
            generation: 7,
            packet: Packet::event("native-0", "view", snapshot.clone()),
        })
        .unwrap();
    assert_eq!(
        fixture.app.hosts[0].queued,
        Some((false, true, "in-flight query".into(), true))
    );
    fixture
        .app
        .refresh_profile(0, false, true, "latest query".into(), false)
        .unwrap();
    snapshot["revision"] = json!(3);
    snapshot["navigationPinned"] = json!(false);
    fixture
        .app
        .handle(Background::Packet {
            generation: 7,
            packet: Packet::event("native-0", "view", snapshot),
        })
        .unwrap();
    assert_eq!(
        fixture.app.hosts[0].queued,
        Some((false, true, "latest query".into(), false))
    );
    // Keep loaded rows only when query, filter and ranking share their cursor scope.
    for mismatch in ["query", "search", "pins", "browse"] {
        let host = &mut fixture.app.hosts[0];
        host.queued = None;
        host.refresh_loaded = true;
        host.page.search = true;
        host.page.query = "old query".into();
        host.page.navigation_pins_only = false;
        host.page.browse_priority = false;
        host.page.threads = vec![Thread::parse(0, json!({"id":"old-result"})).unwrap()];
        let generation = host.generation;
        let response = json!({"threads":[{"id":"new-result"}],"more":false,"projects":[],"projectsMore":false,
            "serverSearch":mismatch != "search", "_clientQuery":if mismatch == "query" {"new query"} else {"old query"},
            "navigationPinsOnly":mismatch == "pins","_clientBrowsePriority":mismatch == "browse"});
        fixture
            .app
            .handle(Background::Page {
                profile: 0,
                generation,
                append: false,
                result: Ok(response),
            })
            .unwrap();
        assert_eq!(
            fixture.app.hosts[0].page.threads.len(),
            1,
            "scope mismatch {mismatch}"
        );
        assert_eq!(
            fixture.app.hosts[0].page.threads[0].id, "new-result",
            "scope mismatch {mismatch}"
        );
    }
}

#[test]
fn restore_shortcut_uses_retained_settled_summary_after_unpin_removes_the_row() {
    let mut fixture = Fixture::new();
    fixture.load_pages();
    fixture.open_thread(0, "thread-review");
    let active = fixture.app.active.as_mut().unwrap();
    let row = active.summary.as_mut().unwrap();
    row.raw["inbox"]["settled"] = json!(true);
    row.raw["inbox"]["navigationPinned"] = json!(false);
    fixture.app.hosts[0]
        .page
        .threads
        .retain(|row| row.id != "thread-review");
    fixture.app.rebuild();
    assert!(
        fixture
            .app
            .threads
            .iter()
            .all(|row| row.id != "thread-review" || row.profile != 0)
    );
    let mut surface = crate::slt_ui::SurfaceState::default();
    surface.focus = Some(Focus::Composer);
    fixture
        .app
        .surface_action(
            crate::slt_ui::Action::Command("reviewed".into()),
            &mut surface,
        )
        .unwrap();
    let event = fixture.next_mutation();
    assert!(
        matches!(&event,Background::Mutation{context,fields,..} if context.profile==0 && fields["threadId"]=="thread-review" && fields["action"]=="unsettle")
    );
}

#[test]
fn terminal_default_ignores_retained_context_and_preserves_uncertain_identity() {
    for retained in [false, true] {
        let mut fixture = Fixture::new();
        let path = fixture.app.state.path().with_extension("json.context");
        if retained {
            fs::create_dir(&path).unwrap();
            fs::write(path.join("unique-history"), b"retained opaque source").unwrap();
        }
        fixture.load_pages();
        fixture.open(0);
        fixture
            .app
            .replace_text("Protected human draft 日本語".into());
        fixture.app.flush_draft().unwrap();
        let original = json!({"id":"exact-uncertain-id", "op":"send", "environmentId":"native-0", "threadId":"thread-a", "message":"Original bytes\n日本語", "mode":"auto"});
        fixture
            .app
            .state
            .save_pending("native-0", PendingLane::Ordinary, original.clone())
            .unwrap();
        let before = fixture.app.state.snapshot();
        for command in [
            "context",
            "context-save",
            "context-find",
            "context-history",
            "resume",
            "presets",
            "priority",
            "project-order",
            "priority-filter",
            "priority-undo",
            "batch",
            "file-many",
        ] {
            assert!(
                fixture.app.command(command).is_err(),
                "retired /{command} must not open a local store"
            );
        }
        fixture.app.command("reconnect").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while fixture.app.active.as_ref().unwrap().navigation.is_some() {
            let event = fixture
                .app
                .rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap();
            fixture.app.handle(event).unwrap();
        }
        let mut surface = crate::slt_ui::SurfaceState::new();
        fixture.app.populate_surface(&mut surface);
        surface.attention_mode = true;
        fixture.app.populate_surface(&mut surface);
        assert_eq!(
            fixture.app.state.pending("native-0", PendingLane::Ordinary),
            Some(original)
        );
        assert_eq!(fixture.app.state.snapshot()["drafts"], before["drafts"]);
        assert_eq!(
            path.exists(),
            retained,
            "ordinary navigation must not initialize context storage"
        );
        if retained {
            assert_eq!(
                fs::read(path.join("unique-history")).unwrap(),
                b"retained opaque source"
            );
            assert_eq!(fs::read_dir(&path).unwrap().count(), 1);
        }
        assert!(
            fixture.native_states.iter().all(|path| !path.exists()),
            "reconnect never replays the uncertain mutation"
        );
    }
}

#[test]
fn retained_slt_resize_preserves_tail_follow_and_manual_reading_position() {
    fn restart(mut fixture: Fixture) -> Fixture {
        let environments = fixture.app.environments.clone();
        let native_states = fixture.native_states.clone();
        let directory =
            std::mem::replace(&mut fixture.directory, tempfile::TempDir::new().unwrap());
        drop(fixture);
        let state = Arc::new(State::open(&directory.path().join("rust-state.json")).unwrap());
        Fixture {
            app: App::new(Args::default(), environments, state).unwrap(),
            directory,
            native_states,
        }
    }

    let mut fixture = Fixture::new();
    let config_path = &fixture.app.environments[0].host_config;
    let mut config: Value = serde_json::from_slice(&fs::read(config_path).unwrap()).unwrap();
    config["fixture"]["persistInitialState"] = json!(true);
    fs::write(config_path, config.to_string()).unwrap();
    fixture.open(0);
    let draft = "Tail 日本語 café e\u{301} 👩\u{200d}💻  \nold tail  \n";
    fixture.app.composer = draft.to_owned();
    fixture.app.flush_draft().unwrap();
    let other = "Other source 日本語  \n";
    fixture
        .app
        .state
        .set_draft("native-0", "thread-review", other)
        .unwrap();
    let pending = json!({"id":"resize-preserved-operation","environmentId":"native-0",
        "threadId":"thread-review","op":"send","message":"Existing uncertain intent"});
    fixture
        .app
        .state
        .save_pending("native-0", PendingLane::Ordinary, pending.clone())
        .unwrap();
    let native_before = fs::read(&fixture.native_states[0]).unwrap();
    let native_mode = fs::metadata(&fixture.native_states[0])
        .unwrap()
        .permissions()
        .mode();
    let journal = fixture.directory.path().join("host-0/operations-v1");
    assert!(
        !journal.exists(),
        "read-only fixture starts without a host journal"
    );
    let mut surface = crate::slt_ui::SurfaceState::new();
    let mut backend =
        crate::slt_ui::tests::ResizableBackend::new(70, 16).with_activation_boundaries();
    for _ in 0..5 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    backend.run_with_events(
        ::slt::EventBuilder::new()
            .key_code(::slt::KeyCode::Up)
            .key_code(::slt::KeyCode::End)
            .key_code(::slt::KeyCode::Left)
            .key_code(::slt::KeyCode::Left)
            .build(),
        |ctx| fixture.draw_slt(ctx, &mut surface),
    );
    for _ in 0..4 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    backend.assert_contains("old tail▎");
    backend.assert_contains("cargo test");
    assert!(fixture.app.follow);
    assert!(
        fixture.app.transcript_scroll > 0,
        "compact transcript overflows"
    );
    fixture.app.save_ui().unwrap();
    let identity = json!(["profile-0", "native-0", "thread-a"]).to_string();
    let saved = fixture.app.state.snapshot()["rustReadingPositions"][&identity].clone();
    assert_eq!(saved["follow"], true);
    assert_eq!(saved["rowKey"], "thread-a/thread-a-answer");
    let durable_before = fixture.app.state.snapshot();
    let caret = surface.composer_cursor();
    let painted_caret = backend.find_text("▎").unwrap();
    for (width, height) in [(140, 38), (70, 16)] {
        backend.run_with_events(
            ::slt::EventBuilder::new().resize(width, height).build(),
            |ctx| fixture.draw_slt(ctx, &mut surface),
        );
        assert!(
            fixture.app.follow,
            "resize {width}x{height} must retain follow intent"
        );
        for frame in 0..5 {
            backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
            assert!(
                fixture.app.follow,
                "layout feedback lost tail follow at {width}x{height}, frame {frame}:\n{}",
                backend.text()
            );
        }
        if width == 140 {
            assert_eq!(
                surface.transcript_layout.as_ref().unwrap().max,
                0,
                "wide viewport must fit the complete transcript"
            );
            backend.assert_contains("Inspect Active implementation.");
        }
        backend.assert_contains("cargo test");
        assert_eq!(surface.composer_cursor(), caret);
        assert_eq!(fixture.app.text(), draft);
    }
    assert_eq!(backend.find_text("▎"), Some(painted_caret));
    fixture.app.save_ui().unwrap();
    assert_eq!(
        fixture.app.state.snapshot()["rustReadingPositions"][&identity],
        saved,
        "normal close checkpoint must preserve the exact source-qualified tail anchor"
    );
    assert_eq!(
        fixture.app.state.snapshot(),
        durable_before,
        "resize and normal close checkpoint preserve the complete durable state"
    );
    // A real wheel gesture must still leave follow mode, including across a
    // fit/overflow transition and a source return through the production App.
    let (x, y) = backend.find_text("cargo test").unwrap();
    let mut wheel = ::slt::EventBuilder::new();
    for _ in 0..20 {
        wheel = wheel.scroll_up(x, y);
    }
    backend.run_with_events(wheel.build(), |ctx| fixture.draw_slt(ctx, &mut surface));
    for _ in 0..4 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    assert!(
        !fixture.app.follow,
        "manual wheel scrolling disengages follow"
    );
    assert_eq!(fixture.app.transcript_scroll, 0);
    fixture.app.save_ui().unwrap();
    let manual = fixture.app.state.snapshot()["rustReadingPositions"][&identity].clone();
    assert_eq!(manual["follow"], false);
    assert_eq!(manual["rowKey"], "thread-a/thread-a-user");
    for (width, height) in [(140, 38), (70, 16)] {
        backend.run_with_events(
            ::slt::EventBuilder::new().resize(width, height).build(),
            |ctx| fixture.draw_slt(ctx, &mut surface),
        );
        for _ in 0..5 {
            backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
            assert!(
                !fixture.app.follow,
                "resize must retain manual reading intent"
            );
        }
    }
    fixture.app.save_ui().unwrap();
    assert_eq!(
        fixture.app.state.snapshot()["rustReadingPositions"][&identity],
        manual
    );
    fixture.open_thread(0, "thread-review");
    for _ in 0..4 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    fixture.open(0);
    for _ in 0..5 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    assert!(!fixture.app.follow);
    backend.assert_contains("Inspect Active implementation.");
    fixture.app.save_ui().unwrap();
    assert_eq!(
        fixture.app.state.snapshot()["rustReadingPositions"][&identity],
        manual
    );
    assert_eq!(surface.composer_cursor(), caret);
    fixture = restart(fixture);
    fixture.open(0);
    surface = crate::slt_ui::SurfaceState::new();
    backend = crate::slt_ui::tests::ResizableBackend::new(70, 16).with_activation_boundaries();
    for _ in 0..5 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    assert!(
        !fixture.app.follow,
        "restart restores the manual source-qualified anchor"
    );
    backend.assert_contains("Inspect Active implementation.");
    fixture.app.save_ui().unwrap();
    assert_eq!(
        fixture.app.state.snapshot()["rustReadingPositions"][&identity],
        manual
    );
    fixture.app.command("latest").unwrap();
    for _ in 0..5 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    assert!(fixture.app.follow, "explicit Latest resumes tail following");
    backend.assert_contains("cargo test");
    fixture.app.save_ui().unwrap();
    assert_eq!(
        fixture.app.state.snapshot()["rustReadingPositions"][&identity],
        saved
    );
    fixture = restart(fixture);
    fixture.open(0);
    surface = crate::slt_ui::SurfaceState::new();
    backend = crate::slt_ui::tests::ResizableBackend::new(70, 16).with_activation_boundaries();
    for _ in 0..5 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    assert!(fixture.app.follow, "restart retains tail-follow intent");
    backend.assert_contains("cargo test");
    fixture.app.save_ui().unwrap();
    assert_eq!(
        fixture.app.state.snapshot()["rustReadingPositions"][&identity],
        saved
    );
    assert_eq!(fixture.app.text(), draft);
    assert_eq!(fixture.app.state.draft("native-0", "thread-review"), other);
    assert_eq!(
        fixture.app.state.pending("native-0", PendingLane::Ordinary),
        Some(pending)
    );
    assert_eq!(fs::read(&fixture.native_states[0]).unwrap(), native_before);
    assert_eq!(
        fs::metadata(&fixture.native_states[0])
            .unwrap()
            .permissions()
            .mode(),
        native_mode
    );
    assert!(
        !journal.exists(),
        "resize/reading must not create operation records"
    );
}

#[test]
fn focused_transcript_keys_and_wheel_preserve_editor_and_modal_ownership() {
    let mut fixture = Fixture::new();
    fixture.open_thread(0, "thread-review");
    let mut snapshot = fixture
        .app
        .active
        .as_ref()
        .unwrap()
        .projection
        .snapshot()
        .unwrap()
        .as_wire_value();
    snapshot["revision"] = json!(snapshot["revision"].as_u64().unwrap() + 100);
    snapshot["items"][1]["text"] = json!(
        (0..80)
            .map(|i| format!("Reading paragraph {i}.\n\n"))
            .collect::<String>()
    );
    fixture
        .app
        .active
        .as_mut()
        .unwrap()
        .projection
        .apply_snapshot(snapshot, "thread-review")
        .unwrap();
    let draft = "Exact café 日本語 e\u{301} 👩\u{200d}💻 draft  \nsecond row  ";
    fixture.app.composer = draft.to_owned();
    let mut backend =
        crate::slt_ui::tests::ResizableBackend::new(86, 31).with_activation_boundaries();
    let mut surface = crate::slt_ui::SurfaceState::new();
    for _ in 0..4 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    let tail = fixture.app.transcript_scroll;
    let page = surface.transcript_layout.as_ref().unwrap().visible.max(1);
    assert!(tail > page, "fixture transcript overflows");
    backend.render(|ctx| {
        ctx.focus_by_name("transcript");
        fixture.draw_slt(ctx, &mut surface);
    });
    backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    assert_eq!(surface.focus, Some(Focus::Transcript));
    backend.run_with_events(
        ::slt::EventBuilder::new()
            .key_code(::slt::KeyCode::PageUp)
            .build(),
        |ctx| fixture.draw_slt(ctx, &mut surface),
    );
    backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    assert_eq!(fixture.app.transcript_scroll, tail - page);
    assert!(!fixture.app.follow);
    let manual = fixture.app.transcript_scroll;
    backend.run_with_events(
        ::slt::EventBuilder::new()
            .key_with(::slt::KeyCode::Down, ::slt::KeyModifiers::SHIFT)
            .build(),
        |ctx| fixture.draw_slt(ctx, &mut surface),
    );
    assert_eq!(
        fixture.app.transcript_scroll, manual,
        "modified arrows are not transcript commands"
    );
    backend.run_with_events(
        ::slt::EventBuilder::new()
            .key_code(::slt::KeyCode::PageDown)
            .build(),
        |ctx| fixture.draw_slt(ctx, &mut surface),
    );
    for _ in 0..3 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    assert_eq!(fixture.app.transcript_scroll, tail);
    assert!(
        fixture.app.follow,
        "deliberate downward navigation to the tail resumes follow"
    );

    let (x, y) = backend.find_text("Reading paragraph").unwrap();
    backend.run_with_events(::slt::EventBuilder::new().scroll_up(x, y).build(), |ctx| {
        fixture.draw_slt(ctx, &mut surface)
    });
    for _ in 0..3 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    assert!(!fixture.app.follow, "wheel reading leaves follow");
    backend.run_with_events(
        ::slt::EventBuilder::new().scroll_down(x, y).build(),
        |ctx| fixture.draw_slt(ctx, &mut surface),
    );
    for _ in 0..3 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    assert_eq!(fixture.app.transcript_scroll, tail);
    assert!(
        fixture.app.follow,
        "a downward wheel gesture to the tail resumes follow"
    );

    backend.render(|ctx| {
        ctx.focus_by_name("composer");
        fixture.draw_slt(ctx, &mut surface);
    });
    backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    let before = fixture.app.transcript_scroll;
    backend.run_with_events(
        ::slt::EventBuilder::new()
            .key_code(::slt::KeyCode::Up)
            .build(),
        |ctx| fixture.draw_slt(ctx, &mut surface),
    );
    assert_eq!(
        fixture.app.transcript_scroll, before,
        "composer owns its arrows"
    );
    assert_eq!(fixture.app.text(), draft);
    fixture.app.palette();
    for _ in 0..4 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    backend.run_with_events(
        ::slt::EventBuilder::new()
            .key_code(::slt::KeyCode::PageUp)
            .key_code(::slt::KeyCode::Up)
            .build(),
        |ctx| fixture.draw_slt(ctx, &mut surface),
    );
    assert_eq!(
        fixture.app.transcript_scroll, before,
        "modal excludes transcript navigation"
    );
    assert_eq!(fixture.app.text(), draft);
    assert_eq!(fixture.app.active.as_ref().unwrap().thread, "thread-review");
    assert!(
        fixture
            .app
            .state
            .pending("native-0", PendingLane::Ordinary)
            .is_none()
    );
}

#[test]
fn live_switcher_keeps_cancelled_draft_and_opens_equal_id_on_exact_environment() {
    let mut fixture = Fixture::new();
    fixture.load_pages();
    fixture.open(0);
    fixture
        .app
        .replace_text("résumé 🙂\n  keep exactly  ".into());
    fixture.app.flush_draft().unwrap();
    fixture.app.switcher();
    assert!(
        matches!(&fixture.app.dialog.as_ref().unwrap().choices[0].intent,
        Intent::Open(0, id) if id == "thread-a")
    );
    fixture.app.modal_editor = "profile-1 project-a thread-a".into();
    fixture.app.filter_switcher();
    let selected = fixture
        .app
        .dialog
        .as_ref()
        .unwrap()
        .choices
        .iter()
        .find(|choice| matches!(&choice.intent, Intent::Open(1, id) if id == "thread-a"))
        .unwrap()
        .intent
        .clone();
    fixture.app.dispatch(Intent::Close).unwrap();
    assert_eq!(fixture.app.composer, "résumé 🙂\n  keep exactly  ");
    fixture.app.switcher();
    fixture.app.dispatch(selected).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while fixture
        .app
        .active
        .as_ref()
        .unwrap()
        .projection
        .snapshot()
        .is_none()
    {
        let event = fixture
            .app
            .rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        fixture.app.handle(event).unwrap();
    }
    assert_eq!(fixture.app.active.as_ref().unwrap().profile, 1);
    assert_eq!(
        fixture.app.state.snapshot()["drafts"][ThreadIdentity::new("native-0", "thread-a").key()],
        "résumé 🙂\n  keep exactly  "
    );
    assert!(fixture.app.state.pending_records().is_empty());
}

#[test]
fn browse_projection_reuses_rows_between_frames_and_qualifies_read_sources() {
    let mut fixture = Fixture::new();
    for profile in 0..2 {
        let thread = Thread::parse(
            profile,
            json!({"id":"same","projectId":"same-project","project":"Example",
                "title":"Same title","status":"completed","inbox":{}}),
        )
        .unwrap();
        fixture.app.hosts[profile].page.threads = vec![thread];
    }
    fixture.app.rebuild();
    let first = fixture.app.view();
    let second = fixture.app.view();
    assert!(Arc::ptr_eq(&first.rows, &second.rows));
    assert_eq!(first.rows.len(), 2);
    assert!(
        first
            .rows
            .iter()
            .all(|row| row.host_badge && row.project_host_badge)
    );
    fixture
        .app
        .state
        .mark_thread_read("native-0", "same", None)
        .unwrap();
    fixture.app.rebuild();
    let refreshed = fixture.app.view();
    assert!(!Arc::ptr_eq(&first.rows, &refreshed.rows));
    assert_eq!(refreshed.rows[0].source.profile, 1);
    assert_eq!(refreshed.rows[0].section, "Unread");
    assert_eq!(refreshed.rows[1].source.profile, 0);
    assert_eq!(refreshed.rows[1].section, "Completed");
}

#[test]
fn combined_model_picker_holds_changes_until_apply() {
    let mut fixture = Fixture::new();
    fixture.open(0);
    fixture.app.command("model next").unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while fixture
        .app
        .dialog
        .as_ref()
        .is_none_or(|dialog| dialog.title != "Next message model")
    {
        let event = fixture
            .app
            .rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        fixture.app.handle(event).unwrap();
    }
    let key = ThreadIdentity::new("native-0", "thread-a").key();
    fixture
        .app
        .dispatch(Intent::OptionValue("reasoningEffort".into(), json!("high")))
        .unwrap();
    assert!(fixture.app.state.snapshot()["modelOverrides"][&key].is_null());
    assert!(
        fixture
            .app
            .dialog
            .as_ref()
            .unwrap()
            .choices
            .iter()
            .any(|choice| matches!(choice.intent, Intent::ModelApply))
    );
    fixture.app.dispatch(Intent::ModelApply).unwrap();
    assert_eq!(
        fixture.app.state.snapshot()["modelOverrides"][&key]["selection"]["options"][0]["value"],
        "high"
    );
}

#[test]
fn direct_effort_preserves_next_model_and_rejects_equal_id_retargeting() {
    let mut fixture = Fixture::new();
    fixture.open(0);
    fixture.app.command("effort next").unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while fixture
        .app
        .dialog
        .as_ref()
        .is_none_or(|dialog| dialog.title != "Effort")
    {
        let event = fixture
            .app
            .rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        fixture.app.handle(event).unwrap();
    }
    let selection = fixture.app.model_edit.as_ref().unwrap().selection.clone();
    fixture
        .app
        .dispatch(Intent::OptionValue("reasoningEffort".into(), json!("high")))
        .unwrap();
    let override_selection = fixture.app.state.snapshot()["modelOverrides"]
        [ThreadIdentity::new("native-0", "thread-a").key()]["selection"]
        .clone();
    assert_eq!(override_selection["model"], selection["model"]);
    assert_eq!(override_selection["instanceId"], selection["instanceId"]);
    assert_eq!(override_selection["options"][0]["value"], "high");
    let mut surface = crate::slt_ui::SurfaceState::new();
    fixture.app.populate_surface(&mut surface);
    assert!(surface.composer_override);
    assert_eq!(
        surface.composer_model,
        override_selection["model"].as_str().unwrap()
    );
    assert_eq!(surface.composer_effort, "high");
    assert!(
        fixture.app.state.pending_records().is_empty(),
        "next-message selection is local until deliberate send"
    );
    fixture.app.command("effort next").unwrap();
    while fixture
        .app
        .dialog
        .as_ref()
        .is_none_or(|dialog| dialog.title != "Effort")
    {
        let event = fixture
            .app
            .rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        fixture.app.handle(event).unwrap();
    }
    let stale = fixture.app.model_edit.clone().unwrap();
    fixture.open(1);
    fixture.app.model_edit = Some(stale);
    assert!(
        fixture
            .app
            .set_model_option("reasoningEffort", json!("low"))
            .is_err()
    );
    assert!(
        fixture.app.state.snapshot()["modelOverrides"]
            [ThreadIdentity::new("native-1", "thread-a").key()]
        .is_null()
    );
    assert_eq!(
        fixture.app.state.snapshot()["modelOverrides"]
            [ThreadIdentity::new("native-0", "thread-a").key()]["selection"],
        override_selection
    );
}

#[test]
fn changed_dialog_wording_and_question_revision_rebind_activation_geometry() {
    let mut fixture = Fixture::new();
    fixture.app.menu(
        "First question",
        "Short text",
        vec![Choice::new(
            "Same value",
            "",
            Intent::QuestionOption(json!("same")),
        )],
    );
    let first = fixture.app.modal().unwrap().action_stamp;
    fixture.app.menu(
        "Second question",
        "Different wrapping\nand question wording",
        vec![Choice::new(
            "New label",
            "",
            Intent::QuestionOption(json!("same")),
        )],
    );
    let second = fixture.app.modal().unwrap().action_stamp;
    assert_ne!(
        first, second,
        "identical answer values must not reuse previous question geometry"
    );
}

#[test]
fn edited_zero_result_palette_accepts_only_the_new_model_match() {
    let mut fixture = Fixture::new();
    fixture.open(0);
    fixture.app.replace_text("Unsent original draft".into());
    fixture.app.palette();
    fixture.app.modal_editor = "modelz".into();
    fixture.app.filter_palette();
    assert!(fixture.app.dialog.as_ref().unwrap().choices.is_empty());
    let mut backend = ::slt::TestBackend::new(86, 31);
    let mut surface = crate::slt_ui::SurfaceState::new();
    for _ in 0..4 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    backend.run_with_events(
        ::slt::EventBuilder::new()
            .key_code(::slt::KeyCode::Backspace)
            .key_code(::slt::KeyCode::Enter)
            .build(),
        |ctx| {
            fixture.draw_slt(ctx, &mut surface);
        },
    );
    assert_eq!(fixture.app.text(), "Unsent original draft");
    assert!(fixture.app.state.pending_records().is_empty());
    let deadline = Instant::now() + Duration::from_secs(5);
    while fixture
        .app
        .dialog
        .as_ref()
        .is_none_or(|dialog| dialog.title != "Model")
    {
        let event = fixture
            .app
            .rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        fixture.app.handle(event).unwrap();
    }
    assert_eq!(
        fixture.app.model_edit.as_ref().unwrap().catalog["threadId"],
        "thread-a"
    );
    assert!(
        fixture
            .app
            .dialog
            .as_ref()
            .is_none_or(|dialog| !matches!(dialog.kind, DialogKind::Palette))
    );
}

#[test]
fn stop_dispatches_to_the_reviewed_run_when_an_unrelated_form_cannot_save() {
    let mut fixture = Fixture::new();
    fixture.open(0);
    fixture.app.text_dialog(
        "Retained launch",
        "",
        InputTarget::LaunchMessage,
        "Keep the unsent text".into(),
    );
    let mut surface = crate::slt_ui::SurfaceState::new();
    let error = fixture
        .app
        .surface_action(crate::slt_ui::Action::Stop, &mut surface)
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("Stop requested; open form could not be saved")
    );
    assert_eq!(fixture.app.modal_editor, "Keep the unsent text");
    assert_eq!(
        fixture.app.dialog.as_ref().unwrap().title,
        "Retained launch"
    );

    let event = fixture.next_mutation();
    assert!(matches!(
        &event,
        Background::Mutation { op, fields, result: Ok(_), .. }
            if *op == Mutation::Stop && fields["threadId"] == "thread-a" && fields["runId"] == "run-thread-a"
    ));
    fixture.app.handle(event).unwrap();
    assert!(fixture.app.state.pending_records().is_empty());
}

#[test]
fn superseded_preferences_remain_recoverable() {
    let fixture = Fixture::new();
    fixture
        .app
        .state
        .update(|saved| {
            saved["rustUi"] = json!({"mode":"agentbox","theme":"cyan","futureSetting":"keep"});
            saved["sltUi"] = json!({"theme":"violet"});
            Ok(())
        })
        .unwrap();
    let reopened = App::new(
        Args::parse(vec![
            "--mode".into(),
            "agentbox".into(),
            "--theme".into(),
            "lime".into(),
        ])
        .unwrap(),
        fixture.app.environments.clone(),
        fixture.app.state.clone(),
    )
    .unwrap();
    assert_eq!(reopened.mode, Mode::Dev);
    assert_eq!(reopened.lane, "Browse");
    reopened.save_ui().unwrap();
    let snapshot = reopened.state.snapshot();
    assert_eq!(snapshot["rustUi"]["futureSetting"], "keep");
    assert_eq!(snapshot["rustUi"]["theme"], "cyan");
    assert_eq!(snapshot["sltUi"]["theme"], "violet");
}

#[test]
fn stale_approval_click_cannot_activate_the_same_label_for_a_replaced_request() {
    let mut fixture = Fixture::new();
    let mut backend = crate::slt_ui::tests::ResizableBackend::new(86, 31);
    let mut surface = crate::slt_ui::SurfaceState::new();
    let approval = |id, revision| {
        Choice::new(
            "Approve once",
            "",
            Intent::Approval(json!({"id": id, "revision": revision}), "accept".into()),
        )
    };
    fixture.app.menu(
        "Native approval",
        "Run verification?",
        vec![approval("original", "one")],
    );
    for _ in 0..4 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    let (x, y) = backend.find_text("Approve once").unwrap();
    fixture.app.dialog.as_mut().unwrap().choices[0] = approval("replacement", "two");
    backend.run_with_events(::slt::EventBuilder::new().click(x, y).build(), |ctx| {
        fixture.draw_slt(ctx, &mut surface)
    });
    assert!(fixture.app.dialog.is_some());
    assert!(fixture.app.state.pending_records().is_empty());
}

#[test]
fn native_diff_reading_position_round_trips_only_for_matching_source_hashes() {
    let mut fixture = Fixture::new();
    fixture.open(0);
    let mut backend = crate::slt_ui::tests::ResizableBackend::new(86, 18);
    let mut surface = crate::slt_ui::SurfaceState::new();
    let mut review = json!({
        "threadId": "thread-a",
        "projectId": "project-a",
        "workspace": "fixture",
        "branch": "main",
        "sources": [{"kind": "working-tree", "hash": "first-diff"}],
        "diff": (1..=40).map(|line| format!("Review line {line:02}\n\n")).collect::<String>(),
    });
    fixture.app.read_review(review.clone()).unwrap();
    for _ in 0..4 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    backend.assert_contains("Review line 01");
    let mut keys = ::slt::EventBuilder::new();
    for _ in 0..3 {
        keys = keys.key_code(::slt::KeyCode::PageDown);
    }
    backend.run_with_events(keys.build(), |ctx| fixture.draw_slt(ctx, &mut surface));
    backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    assert!(!backend.text().contains("Review line 01"));
    let review_rows = |frame: &str| {
        frame
            .lines()
            .enumerate()
            .filter_map(|(row, line)| {
                let (_, entry) = line.split_once("Review line ")?;
                let number = entry.split_whitespace().next()?.parse::<u32>().ok()?;
                Some((row, number))
            })
            .collect::<Vec<_>>()
    };
    let scrolled = review_rows(&backend.text());

    backend.run_with_events(
        ::slt::EventBuilder::new()
            .key_code(::slt::KeyCode::Esc)
            .build(),
        |ctx| fixture.draw_slt(ctx, &mut surface),
    );
    assert!(fixture.app.dialog.is_none());
    let saved = fixture.app.state.snapshot()["reviewPositions"][0].clone();
    assert_eq!(saved["offset"], 15);
    assert_eq!(saved["environmentId"], "native-0");
    assert_eq!(saved["threadId"], "thread-a");

    backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    fixture.app.read_review(review.clone()).unwrap();
    for _ in 0..4 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    assert_eq!(review_rows(&backend.text()), scrolled);
    assert_eq!(fixture.app.dialog.as_ref().unwrap().scroll, 15);

    review["sources"][0]["hash"] = json!("changed-diff");
    fixture.app.read_review(review).unwrap();
    for _ in 0..4 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    backend.assert_contains("Review line 01");
    assert_eq!(fixture.app.dialog.as_ref().unwrap().scroll, 0);
}

#[test]
fn command_shortcuts_checkpoint_the_live_native_diff_position() {
    use ::slt::{EventBuilder, KeyCode, KeyModifiers};

    for (key, modifiers) in [
        (KeyCode::Char('p'), KeyModifiers::CONTROL),
        (KeyCode::F(1), KeyModifiers::NONE),
        (KeyCode::Char('f'), KeyModifiers::CONTROL),
    ] {
        let mut fixture = Fixture::new();
        fixture.open(0);
        fixture.app.read_review(json!({
            "threadId": "thread-a",
            "projectId": "project-a",
            "sources": [{"kind": "working-tree", "hash": "fixture-diff"}],
            "diff": (1..=40).map(|line| format!("Review line {line:02}\n\n")).collect::<String>(),
        })).unwrap();
        let mut backend = ::slt::TestBackend::new(86, 18);
        let mut surface = crate::slt_ui::SurfaceState::new();
        for _ in 0..4 {
            backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
        }
        backend.run_with_events(
            EventBuilder::new().key_code(KeyCode::PageDown).build(),
            |ctx| {
                fixture.draw_slt(ctx, &mut surface);
            },
        );
        let offset = fixture.app.dialog.as_ref().unwrap().scroll;
        assert!(offset > 0);
        assert!(array(&fixture.app.state.snapshot(), "reviewPositions").is_empty());

        backend.run_with_events(
            EventBuilder::new().key_with(key, modifiers).build(),
            |ctx| {
                fixture.draw_slt(ctx, &mut surface);
            },
        );
        assert!(!matches!(
            fixture.app.dialog.as_ref().unwrap().kind,
            DialogKind::Detail
        ));
        let saved = fixture.app.state.snapshot();
        assert_eq!(saved["reviewPositions"][0]["offset"], offset);
        assert_eq!(saved["reviewPositions"][0]["threadId"], "thread-a");
    }
}

#[test]
fn refresh_keeps_native_diff_open_when_its_position_cannot_be_saved() {
    use ::slt::{EventBuilder, KeyCode, KeyModifiers};

    let mut fixture = Fixture::new();
    fixture.open(0);
    fixture.drain_pages();
    fixture
        .app
        .read_review(json!({
            "threadId": "thread-a",
            "projectId": "project-a",
            "sources": [{"kind": "working-tree", "hash": "fixture-diff"}],
            "diff": (1..=40).map(|line| format!("Review line {line:02}\n\n")).collect::<String>(),
        }))
        .unwrap();
    let mut backend = ::slt::TestBackend::new(86, 18);
    let mut surface = crate::slt_ui::SurfaceState::new();
    for _ in 0..4 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    backend.run_with_events(
        EventBuilder::new().key_code(KeyCode::PageDown).build(),
        |ctx| fixture.draw_slt(ctx, &mut surface),
    );
    let dialog = fixture.app.dialog.as_ref().unwrap();
    let offset = dialog.scroll;
    let detail = dialog.detail.clone();
    assert!(offset > 0);

    let state_path = fixture.app.state.path().to_owned();
    let backup = state_path.with_extension("backup");
    fs::rename(&state_path, &backup).unwrap();
    fs::create_dir(&state_path).unwrap();
    assert!(fixture.app.save_review_position().is_err());

    let generation = fixture.app.hosts[0].generation;
    backend.run_with_events(
        EventBuilder::new()
            .key_with(KeyCode::Char('r'), KeyModifiers::CONTROL)
            .build(),
        |ctx| fixture.draw_slt(ctx, &mut surface),
    );
    assert_eq!(fixture.app.hosts[0].generation, generation + 1);
    assert!(fixture.app.hosts[0].loading);

    fs::remove_dir(&state_path).unwrap();
    fs::rename(&backup, &state_path).unwrap();
    fixture.drain_pages();
    let dialog = fixture.app.dialog.as_ref().unwrap();
    assert!(matches!(dialog.kind, DialogKind::Detail));
    assert_eq!(dialog.detail, detail);
    assert_eq!(dialog.scroll, offset);
    assert!(array(&fixture.app.state.snapshot(), "reviewPositions").is_empty());
}

#[test]
fn escape_closes_an_unchanged_legacy_launch_message_at_the_old_line_limit() {
    let mut fixture = Fixture::new();
    let project = json!({"id":"project-a"});
    let key = fixture.app.launch_form_key(0, &project);
    let message = "line\n".repeat(MAX_EDITOR_LINES);
    fixture.app.launch = Some(Launch {
        profile: 0,
        form_key: key.clone(),
        lease: fixture.app.state.claim_launch_form(&key).unwrap(),
        project,
        defaults: Value::Null,
        title: "Saved launch".into(),
        message: message.clone(),
        selection: Value::Null,
        workspace: None,
    });
    fixture.app.save_launch().unwrap();
    let saved = fixture.app.state.snapshot()["rustLaunchForms"][&key].clone();
    fixture.app.edit_field(InputTarget::LaunchMessage).unwrap();
    let staged = fixture.app.launch.clone();

    let mut backend = ::slt::TestBackend::new(86, 18);
    let mut surface = crate::slt_ui::SurfaceState::new();
    for _ in 0..4 {
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    }
    backend.run_with_events(
        ::slt::EventBuilder::new()
            .key_code(::slt::KeyCode::Esc)
            .build(),
        |ctx| {
            fixture.draw_slt(ctx, &mut surface);
        },
    );
    assert!(fixture.app.dialog.is_none());
    assert_eq!(fixture.app.state.snapshot()["rustLaunchForms"][&key], saved);

    fixture.app.launch = staged;
    let changed = message.replacen("line", "edit", 1);
    assert!(
        fixture
            .app
            .preserve_form_edit(&InputTarget::LaunchMessage, &changed)
            .is_err()
    );
    assert_eq!(fixture.app.state.snapshot()["rustLaunchForms"][&key], saved);
    let within_limit = changed.strip_suffix('\n').unwrap();
    fixture
        .app
        .preserve_form_edit(&InputTarget::LaunchMessage, within_limit)
        .unwrap();
    assert_eq!(
        fixture.app.state.snapshot()["rustLaunchForms"][&key]["message"],
        within_limit
    );
}

#[test]
fn thread_links_use_exact_native_environment_and_thread_ids() {
    let fixture = Fixture::new();
    let envs = &fixture.app.environments;
    let current = ui::Source {
        environment: envs[0].environment_id.clone(),
        ..Default::default()
    };
    let rows = ["a/b", "literal%2Fid", "literal/id"]
        .into_iter()
        .map(|id| Thread::parse(0, json!({"id":id})).unwrap())
        .collect::<Vec<_>>();
    for (url, thread) in [
        ("t3-thread://v2/native-0/a/b", "a/b"),
        ("t3-thread://v1/a%2Fb", "a/b"),
        ("t3-thread://v1/literal%2Fid", "literal%2Fid"),
        ("t3-thread://v1/unloaded:child", "unloaded:child"),
    ] {
        let source = super::thread_link::resolve(url, Some(&current), envs, &rows).unwrap();
        assert_eq!((source.profile, source.thread.as_str()), (0, thread));
    }
    for url in [
        "t3-thread://v1/relative",
        "t3-thread://v2/unknown/target",
        "t3-thread://v2/native-0/",
    ] {
        assert!(super::thread_link::resolve(url, None, envs, &rows).is_err());
    }
}

#[test]
fn activity_reads_discard_older_sources_and_keep_the_exact_inspection_item() {
    let mut fixture = Fixture::new();
    fixture.open(0);
    let original_generation = fixture.app.generation;
    fixture.open(1); // The other environment has the same conversation and item IDs.
    let generation = fixture.app.generation;
    fixture.app.cancel_modal_read();
    let superseded = fixture.app.serial;
    fixture.app.cancel_modal_read();
    let serial = fixture.app.serial;
    let activity = |generation, serial, title| Background::Read {
        generation,
        serial,
        kind: ReadKind::Activity,
        result: Ok(json!({
            "threadId":"thread-a",
            "activity":{"items":[{
                "sourceThreadId":"child", "runId":"resume", "itemId":"command",
                "status":"completed", "title":title, "updatedAt":"2026-01-01T00:00:00Z"
            }]}
        })),
    };
    fixture
        .app
        .handle(activity(original_generation, serial, "Old environment"))
        .unwrap();
    fixture
        .app
        .handle(activity(generation, superseded, "Superseded read"))
        .unwrap();
    assert!(fixture.app.dialog.is_none());

    fixture
        .app
        .handle(activity(generation, serial, "Current read"))
        .unwrap();
    let choices = &fixture.app.dialog.as_ref().unwrap().choices;
    assert_eq!(choices.len(), 1);
    assert_eq!(choices[0].label, "Current read");
    assert!(matches!(&choices[0].intent, Intent::Inspect(item)
        if item["sourceThreadId"] == "child" && item["runId"] == "resume"
        && item["itemId"] == "command" && item["updatedAt"] == "2026-01-01T00:00:00Z"));
}

#[test]
fn f3_projects_hide_nested_and_inactive_threads_and_keep_the_exact_selection() {
    use ::slt::{EventBuilder, KeyCode, KeyModifiers, TestBackend};

    let mut fixture = Fixture::new();
    fixture.open(0);
    fixture.app.hosts[0].page.threads = [
        json!({"id":"thread-review", "title":"Local review"}),
        json!({"id":"working", "title":"Live work", "status":"waiting",
            "inbox":{"working":true}}),
        json!({"id":"stopped", "title":"Old run", "status":"running",
            "inbox":{"working":false}}),
        json!({"id":"stale", "title":"Old failure", "status":"failed",
            "_metadataStale":true}),
        json!({"id":"failed", "title":"Live failure", "status":"failed"}),
        json!({"id":"nested", "title":"Hidden child", "status":"running",
            "lineage":{"parentThreadId":"thread-review","relationshipToParent":"subagent"}}),
        json!({"id":"orphan", "title":"Hidden orphan",
            "lineage":{"parentThreadId":"outside-page","relationshipToParent":"subagent"}}),
        json!({"id":"step", "title":"Hidden workflow step", "lineage":{"workflowStep":true,
            "rootThreadId":"step","parentThreadId":null,"relationshipToParent":null}}),
        json!({"id":"ordinary", "title":"Shard design"}),
        json!({"id":"side-chat", "title":"Hidden side chat", "lineage":{"sideChat":true}}),
        json!({"id":"delegated", "title":"Hidden delegate", "delegated":true}),
        json!({"id":"linked", "title":"Hidden linked", "delegatedUnderParent":true,
            "inbox":{"pinnedAt":"2026-01-01T00:00:00Z"}}),
        json!({"id":"settled", "title":"Hidden settled", "status":"running",
            "inbox":{"settled":true}}),
        json!({"id":"snoozed", "title":"Hidden snoozed", "status":"running",
            "inbox":{"effectiveSnoozeUntil":"2099-01-01T00:00:00Z"}}),
        json!({"id":"woken", "title":"Woken thread",
            "inbox":{"snoozedUntil":"2099-01-01T00:00:00Z","effectiveSnoozeUntil":""}}),
        json!({"id":"archived", "title":"Hidden archived", "archivedAt":"2026-01-01T00:00:00Z"}),
        json!({"id":"deleted", "title":"Hidden deleted", "deletedAt":"2026-01-01T00:00:00Z",
            "projectId":"hidden-project", "project":"Hidden project"}),
    ]
    .into_iter()
    .map(|mut row| {
        if row["projectId"].is_null() {
            row["projectId"] = json!("project-a");
            row["project"] = json!("Project");
        }
        Thread::parse(0, row).unwrap()
    })
    .collect();
    fixture.app.hosts[1].page.threads = vec![
        Thread::parse(
            1,
            json!({"id":"thread-review", "title":"Remote review",
                "projectId":"project-a", "project":"Project"}),
        )
        .unwrap(),
    ];
    fixture
        .app
        .expanded
        .insert(domain::thread_key(0, "thread-review"));
    fixture.app.rebuild();
    assert_eq!(
        fixture
            .app
            .view()
            .rows
            .iter()
            .filter(|row| row.working)
            .count(),
        1,
        "Launcher should show only the live top-level run"
    );
    assert!(
        fixture
            .app
            .view()
            .rows
            .iter()
            .any(|row| row.source.thread == "nested"),
        "expanded child must reach the sidebar filter"
    );

    let mut backend = TestBackend::new(108, 30);
    let mut surface = crate::slt_ui::SurfaceState::new();
    backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    backend.run_with_events(EventBuilder::new().key_code(KeyCode::F(3)).build(), |ctx| {
        fixture.draw_slt(ctx, &mut surface);
    });
    for _ in 0..3 {
        backend.render(|ctx| {
            fixture.draw_slt(ctx, &mut surface);
            ctx.focus_by_name("navigator");
        });
    }
    assert!(surface.navigator_shown);
    backend.assert_contains("PROJECTS (2)");
    let selected = fixture.app.selected;
    backend.run_with_events(EventBuilder::new().key('s').paste("Shard").build(), |ctx| {
        fixture.draw_slt(ctx, &mut surface);
    });
    assert_eq!(fixture.app.selected, selected);
    assert!(fixture.app.filter.is_empty());
    assert!(fixture.app.text().is_empty());
    assert!(fixture.app.dialog.is_none());
    backend.run_with_events(
        EventBuilder::new().key_code(KeyCode::Enter).build(),
        |ctx| {
            fixture.draw_slt(ctx, &mut surface);
        },
    );
    backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    for (key, visible) in [
        (KeyCode::Down, true),
        (KeyCode::Enter, false),
        (KeyCode::Enter, true),
    ] {
        backend.run_with_events(EventBuilder::new().key_code(key).build(), |ctx| {
            fixture.draw_slt(ctx, &mut surface);
        });
        backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
        assert_eq!(backend.find_text("Local review").is_some(), visible);
        assert_eq!(fixture.app.active.as_ref().unwrap().profile, 0);
        assert!(fixture.app.dialog.is_none());
    }

    for (title, marker) in [
        ("Old run", " "),
        ("Old failure", " "),
        ("Live work", "●"),
        ("Live failure", "!"),
        ("Woken thread", " "),
    ] {
        let (x, y) = backend.find_text(title).expect(title);
        assert_eq!(backend.buffer().get(x - 2, y).symbol, marker, "{title}");
    }
    backend.assert_contains("Local review");
    backend.assert_contains("Remote review");
    backend.assert_contains("Shard design");
    assert!(backend.find_text("Hidden").is_none());

    backend.run_with_events(
        EventBuilder::new()
            .key_with(KeyCode::Char('f'), KeyModifiers::CONTROL)
            .build(),
        |ctx| fixture.draw_slt(ctx, &mut surface),
    );
    let switch = fixture.app.dialog.as_ref().unwrap();
    assert_eq!(switch.title, "Switch");
    assert!(
        switch
            .choices
            .iter()
            .any(|choice| choice.label == "Search T3…")
    );
    backend.render(|ctx| fixture.draw_slt(ctx, &mut surface));
    backend.run_with_events(EventBuilder::new().key_code(KeyCode::Esc).build(), |ctx| {
        fixture.draw_slt(ctx, &mut surface);
    });
    for _ in 0..2 {
        backend.render(|ctx| {
            fixture.draw_slt(ctx, &mut surface);
            ctx.focus_by_name("navigator");
        });
    }

    backend.run_with_events(EventBuilder::new().key_code(KeyCode::End).build(), |ctx| {
        fixture.draw_slt(ctx, &mut surface);
    });
    let selected = fixture.app.selected_thread().unwrap();
    assert_eq!(
        (selected.profile, selected.id.as_str()),
        (1, "thread-review")
    );

    // A native refresh moves the selected source to the first project group.
    let remote = &mut fixture.app.hosts[1].page.threads[0];
    remote.status = "running".into();
    remote.raw["inbox"]["activityAt"] = json!("2099-01-01T00:00:00Z");
    fixture.app.rebuild();
    backend.run_with_events(
        EventBuilder::new().key_code(KeyCode::Enter).build(),
        |ctx| {
            fixture.draw_slt(ctx, &mut surface);
        },
    );
    let active = fixture.app.active.as_ref().unwrap();
    assert_eq!((active.profile, active.thread.as_str()), (0, "thread-a"));
    assert!(surface.browse_open);
    let (_, remote_y) = backend.find_text("Remote review").unwrap();
    let (_, local_y) = backend.find_text("Local review").unwrap();
    assert!(
        remote_y < local_y,
        "the native refresh must reorder projects"
    );
    backend.run_with_events(
        EventBuilder::new().key_code(KeyCode::Enter).build(),
        |ctx| {
            fixture.draw_slt(ctx, &mut surface);
        },
    );
    let active = fixture.app.active.as_ref().unwrap();
    assert_eq!(
        (active.profile, active.thread.as_str()),
        (1, "thread-review")
    );
    assert!(!surface.browse_open);
}

#[test]
fn navigator_action_keeps_its_painted_source_after_rows_reorder() {
    let mut fixture = Fixture::new();
    fixture.load_pages();
    let source = fixture
        .app
        .view()
        .rows
        .iter()
        .find(|row| row.source.profile == 1 && row.source.thread == "thread-review")
        .unwrap()
        .source
        .clone();
    fixture.app.visible.reverse();
    let mut surface = crate::slt_ui::SurfaceState::new();
    fixture
        .app
        .surface_action(
            crate::slt_ui::Action::Highlight(source.clone()),
            &mut surface,
        )
        .unwrap();
    let selected = fixture.app.selected_thread().unwrap();
    assert_eq!(selected.profile, 1);
    assert_eq!(selected.id, "thread-review");

    let mut wrong_environment = source.clone();
    wrong_environment.environment = "native-0".into();
    assert!(
        fixture
            .app
            .surface_action(
                crate::slt_ui::Action::OpenSource(wrong_environment),
                &mut surface
            )
            .is_err()
    );
    assert!(fixture.app.active.is_none());
    fixture
        .app
        .surface_action(crate::slt_ui::Action::OpenSource(source), &mut surface)
        .unwrap();
    assert_eq!(fixture.app.active.as_ref().unwrap().profile, 1);
}

#[test]
fn live_offer_outside_the_transcript_page_opens_the_exact_review() {
    let mut fixture = Fixture::new();
    fixture.open_thread(0, "thread-question");
    let mut surface = crate::slt_ui::SurfaceState::new();
    fixture.app.populate_surface(&mut surface);
    let view = fixture.app.view();
    let ids: Vec<_> = view
        .messages
        .iter()
        .filter_map(|row| row.card.as_ref()?.request_id.as_deref())
        .collect();
    assert_eq!(ids, ["request-question"]);
    fixture
        .app
        .surface_action(
            crate::slt_ui::Action::ReviewRequest(ids[0].into()),
            &mut surface,
        )
        .unwrap();
    let edit = fixture.app.request_edit.as_ref().unwrap();
    assert_eq!(edit.request["id"], "request-question");
    assert!(
        fixture.app.state.snapshot()["pending"]
            .as_object()
            .is_none_or(|records| records.is_empty())
    );
    fixture.open_thread(1, "thread-question");
    assert!(
        fixture
            .app
            .surface_action(
                crate::slt_ui::Action::ReviewRequest(ids[0].into()),
                &mut surface
            )
            .is_err()
    );
}
