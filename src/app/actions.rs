use super::*;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

impl App {
    pub(super) fn menu(
        &mut self,
        title: impl Into<String>,
        description: impl Into<String>,
        choices: Vec<Choice>,
    ) {
        self.dialog = Some(Dialog {
            title: title.into(),
            description: description.into(),
            detail: String::new(),
            choices,
            selected: 0,
            scroll: 0,
            kind: DialogKind::Menu,
            footer: "↑↓ choose · Enter select · Esc back".into(),
        });
    }
    pub(super) fn detail(&mut self, title: impl Into<String>, text: impl Into<String>) {
        let title = title.into();
        let text = text.into();
        self.capture_detail(&title, &text);
        self.dialog = Some(Dialog {
            title,
            description: String::new(),
            detail: plain(&text),
            choices: Vec::new(),
            selected: 0,
            scroll: 0,
            kind: DialogKind::Detail,
            footer: "↑↓ scroll · Esc close".into(),
        });
    }
    pub(super) fn text_dialog(
        &mut self,
        title: &str,
        description: &str,
        target: InputTarget,
        text: String,
    ) {
        self.modal_editor = text;
        self.dialog = Some(Dialog {
            title: title.into(),
            description: description.into(),
            detail: String::new(),
            choices: Vec::new(),
            selected: 0,
            scroll: 0,
            kind: DialogKind::Text(target),
            footer: "Ctrl+] save · Esc back".into(),
        });
    }
    pub(super) fn palette(&mut self) {
        self.modal_editor.clear();
        self.dialog = Some(Dialog {
            title: "Actions".into(),
            description: String::new(),
            detail: String::new(),
            choices: Vec::new(),
            selected: 0,
            scroll: 0,
            kind: DialogKind::Palette,
            footer: "↑↓ choose · Enter run · Esc close · F8 keys".into(),
        });
        self.filter_palette();
    }
    pub(super) fn action_context(&self) -> domain::ActionContext {
        let active = self.active.as_ref();
        domain::ActionContext {
            conversation: active.is_some(),
            requests: active.is_some_and(|a| !a.requests.is_empty()),
            running: active
                .and_then(|a| a.projection.snapshot())
                .is_some_and(|s| {
                    s.metadata["activeRunId"]
                        .as_str()
                        .is_some_and(domain::valid_id)
                }),
            recovery: self.state.recovery_count() != 0,
        }
    }
    pub(super) fn filter_palette(&mut self) {
        let choices = domain::ranked_actions(&self.modal_editor, self.action_context())
            .into_iter()
            .map(|index| &domain::ACTIONS[index])
            .filter(|action| !self.is_read_only_pane() || companion_command(action.name))
            .map(|action| {
                Choice::new(
                    if action.key.is_empty() {
                        action.label.to_owned()
                    } else {
                        format!("{}  {}", action.label, action.key)
                    },
                    action.description,
                    Intent::Command(action.name.into()),
                )
            })
            .collect();
        if let Some(dialog) = &mut self.dialog {
            dialog.choices = choices;
            dialog.selected = 0;
            dialog.scroll = 0;
        }
    }

    pub(super) fn dispatch(&mut self, intent: Intent) -> Result<()> {
        self.preserve_workspace_position()?;
        self.dialog = None;
        match intent {
            Intent::Leaf(action) => self.leaf_action(action)?,
            Intent::Workspace(action) => self.workspace_dispatch(action)?,
            Intent::Command(command) => self.command(&command)?,
            Intent::Theme(choice) => {
                let theme = choice.load(&self.args.config)?;
                self.state.update(|saved| {
                    saved["sltTheme"] = json!(choice.name());
                    Ok(())
                })?;
                self.theme = theme;
                self.args.theme.clear();
                self.notice = format!("Theme set to {}.", choice.label());
            }
            Intent::Lane(lane) => {
                self.set_lane(lane)?;
            }
            Intent::Environment(profile) => {
                self.workspace_dispatch(workspace::WorkspaceAction::Scope(None))?;
                self.scope = profile;
                self.set_lane(self.lane.clone())?;
                self.notice = format!("Browsing {}", self.workspace_scope_label());
            }
            Intent::Type(kind) => {
                self.kind = kind;
                self.rebuild();
            }
            Intent::Open(profile, thread) => self.open(profile, thread)?,
            Intent::NewEnvironment(profile, purpose) => self.choose_project(profile, purpose)?,
            Intent::Project(profile, project, purpose) => {
                self.choose_project_result(profile, project, purpose)?
            }
            Intent::ProjectsMore(profile, cursor, purpose) => self.source_read(
                profile,
                "projects",
                json!({"cursor":cursor,"limit":100}),
                ReadKind::Projects { profile, purpose },
            )?,
            Intent::Edit(target) => self.edit_field(target)?,
            Intent::LaunchCreate => self.create_launch()?,
            Intent::LaunchWorkspace => self.toggle_workspace()?,
            Intent::LaunchModels => self.launch_models()?,
            Intent::PinDestination => self.pin_destination()?,
            Intent::ResetDestination => {
                self.state.update(|v| {
                    v.as_object_mut().unwrap().remove("creationDestination");
                    Ok(())
                })?;
                self.notice = "Creation destination reset to configured native defaults.".into();
            }
            Intent::Model(index) => self.choose_model(index)?,
            Intent::Option(id) => self.choose_option(&id)?,
            Intent::OptionValue(id, value) => self.set_model_option(&id, value)?,
            Intent::ModelApply => self.apply_model()?,
            Intent::ClearOverride => {
                ensure!(
                    !self.is_read_only_pane(),
                    "Open a conversation pane to change its model"
                );
                let source = self.draft_key().context("Open a conversation first")?;
                self.state.clear_model_override(&source)?;
                self.notice = "One-message override cleared.".into();
            }
            Intent::Request(request) => self.review_request(request)?,
            Intent::SavedAnswer(record) => self.detail(
                "Saved answer · original source",
                serde_json::to_string_pretty(&record)?,
            ),
            Intent::Approval(request, decision) => {
                self.ensure_request(&request)?;
                let a = self.active.as_ref().unwrap();
                let fields = json!({"threadId":a.thread,"requestId":request["id"],"revision":request["revision"],"decision":decision});
                self.mutate(a.profile, Mutation::Answer, fields, None)?;
            }
            Intent::QuestionOption(value) => self.question_option(value)?,
            Intent::QuestionNext => self.question_next()?,
            Intent::QuestionBack => {
                if let Some(edit) = &mut self.request_edit {
                    edit.index = edit.index.saturating_sub(1);
                }
                self.question_menu()?;
            }
            Intent::QuestionSubmit => self.submit_questions()?,
            Intent::Confirm {
                profile,
                op,
                fields,
            } => self.mutate(profile, op, fields, None)?,
            Intent::ReviewRecovery(record, lane) => self.review_saved_action(record, lane)?,
            Intent::InspectLegacyThreadInput(input) => self.review_legacy_thread_input(input)?,
            Intent::RecoveryPayload(record, lane) => {
                let payload = serde_json::to_string_pretty(&record)?;
                self.menu(
                    "Original action",
                    "",
                    vec![Choice::new(
                        "Back",
                        "",
                        Intent::ReviewRecovery(record, lane),
                    )],
                );
                if let Some(dialog) = &mut self.dialog {
                    dialog.detail = format!("```json\n{payload}\n```");
                }
            }
            Intent::Recover(record, lane) => self.retry_record(record, lane)?,
            Intent::Forget(record, lane) => {
                ensure!(
                    !self.is_read_only_pane(),
                    "Open a conversation pane to manage recovery"
                );
                self.state.clear_pending_reviewed(lane, &record)?;
                self.notice =
                    "Local recovery record cleared after review. Native state is unchanged.".into();
            }
            Intent::Inspect(item) => {
                let source = string(&item, "sourceThreadId");
                self.read(
                    "inspect-item",
                    json!({"threadId":source,"itemId":item["itemId"],"revision":item["updatedAt"]}),
                    ReadKind::Inspect,
                )?;
                self.notice = "Reading exact native tool item…".into();
            }
            Intent::ActivityEarlier(cursor) => {
                let thread = self
                    .active
                    .as_ref()
                    .context("Open a conversation first")?
                    .thread
                    .clone();
                self.read(
                    "activity",
                    json!({"threadId":thread,"cursor":cursor}),
                    ReadKind::Activity,
                )?;
            }
            Intent::Recall(text) => {
                let source = self.draft_key().context("Open a conversation first")?;
                self.flush_draft()?;
                if !self.text().is_empty() {
                    self.state.remember_prompt(
                        &source.environment,
                        &source.thread,
                        "cleared",
                        self.text(),
                    )?;
                }
                self.replace_text(text);
                self.flush_draft()?;
                self.focus = Focus::Composer;
                self.notice = "Prompt restored to the draft".into();
            }
            Intent::NativeScope(scope) => {
                self.native_scope = scope;
                self.native_defaults()?;
            }
            Intent::Close => self.launch = None,
        }
        Ok(())
    }

    pub(super) fn command(&mut self, command: &str) -> Result<()> {
        let (name, args) = command
            .trim()
            .trim_start_matches('/')
            .split_once(' ')
            .unwrap_or((command.trim().trim_start_matches('/'), ""));
        ensure!(
            !self.is_read_only_pane() || companion_command(name),
            "Open a writable conversation to run this action"
        );
        ensure!(
            !matches!(
                name,
                "context"
                    | "context-save"
                    | "context-find"
                    | "context-history"
                    | "resume"
                    | "presets"
                    | "priority"
                    | "project-order"
                    | "priority-filter"
                    | "priority-undo"
                    | "batch"
                    | "file-many"
            ),
            "/{name} is inactive; retained drafts and original operations remain in Saved launches and Recovery"
        );
        match name {
            "commands" | "palette" => self.palette(),
            "help" | "shortcuts" => self.detail("Keyboard shortcuts", EDITOR_KEYS),
            "command" => self.text_dialog("Enter command", "", InputTarget::Command, String::new()),
            "quit" => {
                self.flush_draft()?;
                self.quit = true;
            }
            "mode" => {
                ensure!(
                    ["", "dev", "developer", "agentbox"].contains(&args),
                    "Workspace is Dev"
                );
                self.mode = Mode::Dev;
                self.save_ui()?;
                self.rebuild();
            }
            "theme" => {
                let choices = theme::Choice::ALL
                    .into_iter()
                    .map(|choice| {
                        let mut item = Choice::new(
                            choice.label(),
                            choice.description(),
                            Intent::Theme(choice),
                        );
                        item.checked = choice == self.theme.choice;
                        item
                    })
                    .collect();
                self.menu("Theme", "", choices);
            }
            "views" => {
                let choices = ["Browse", "Open", "Running", "Pins", "Settled"]
                    .into_iter()
                    .map(|name| {
                        Choice::new(
                            if name == "Browse" { "Threads" } else { name },
                            "Native conversation state",
                            Intent::Lane(name.into()),
                        )
                    })
                    .collect();
                self.menu("Conversation filters", "", choices);
            }
            "env" | "threads" => {
                let mut choices = vec![Choice::new(
                    "All environments",
                    "Keep unavailable sources visible",
                    Intent::Environment(None),
                )];
                choices.extend(self.environments.iter().enumerate().map(|(i, e)| {
                    Choice::new(e.label.clone(), e.id.clone(), Intent::Environment(Some(i)))
                }));
                self.menu(
                    "Environment scope",
                    "Browsing does not change the attached conversation.",
                    choices,
                );
            }
            "filter" => self.menu(
                "Conversation type",
                "Lineage comes from T3.",
                ["all", "main", "subagents", "forks"]
                    .into_iter()
                    .map(|k| Choice::new(k, "", Intent::Type(k.into())))
                    .collect(),
            ),
            "refresh" => self.refresh(false, false)?,
            "more" => self.refresh(true, false)?,
            "search" | "switch" => {
                if args.is_empty() {
                    self.switcher();
                } else {
                    self.filter = args.into();
                    self.refresh(false, true)?;
                }
            }
            "native-search" => self.search_projects(),
            "preview" => {
                let selected = self
                    .selected_thread()
                    .cloned()
                    .context("Select a conversation")?;
                self.source_read(
                    selected.profile,
                    "thread-preview",
                    json!({"threadId": selected.id}),
                    ReadKind::Preview,
                )?;
                self.notice =
                    "Reading preview; the active draft and Stop target stay attached.".into();
            }
            "parent" => {
                let a = self.active.as_ref().context("Open a conversation first")?;
                let parent = string(&self.metadata()["lineage"], "parentThreadId");
                ensure!(
                    domain::valid_id(&parent),
                    "No authoritative parent is available"
                );
                self.open(a.profile, parent)?;
            }
            "recent" => {
                let choices = self
                    .recents
                    .iter()
                    .map(|(p, t)| {
                        let title = self
                            .threads
                            .iter()
                            .find(|r| r.profile == *p && r.id == *t)
                            .map(|r| r.title.clone())
                            .unwrap_or_else(|| t.clone());
                        Choice::new(
                            title,
                            self.environments[*p].label.clone(),
                            Intent::Open(*p, t.clone()),
                        )
                    })
                    .collect();
                self.menu(
                    "Recent conversations",
                    "Exact environment and thread identities",
                    choices,
                );
            }
            "new" => self.begin_new(NewPurpose::Launch)?,
            "new-same" => self.begin_new(NewPurpose::Same)?,
            "destination" => self.destination_menu()?,
            "native-defaults" => self.begin_new(NewPurpose::NativeDefaults)?,
            "batch-receipts" => self.batch_receipts()?,
            "attach-image" => {
                let source = self.image_source()?;
                if args.is_empty() {
                    self.text_dialog(
                        "Attach image",
                        "Path on this client · PNG, JPEG, GIF, or WebP · up to 10 MiB",
                        InputTarget::ImagePath(source),
                        String::new(),
                    );
                } else {
                    self.attach_image(&source, args)?;
                }
            }
            "paste-image" => self.paste_image(clipboard::pasteboard_change_count())?,
            "upload-image" | "remove-image" | "restore-image" => self.image_action(name, args)?,
            "send" | "literal-send" => self.send_draft()?,
            "stop" => {
                let a = self.active.as_ref().context("Open a conversation first")?;
                let run = string(&self.metadata(), "activeRunId");
                ensure!(
                    !run.is_empty(),
                    "No reviewed active turn. Return to Latest to refresh."
                );
                self.mutate(
                    a.profile,
                    Mutation::Stop,
                    json!({"threadId": a.thread, "runId": run}),
                    None,
                )?;
            }
            "delivery" => {
                if ["auto", "queue", "steer"].contains(&args) {
                    self.delivery = args.into();
                } else {
                    self.menu(
                        "Delivery",
                        "T3 owns immediate dispatch and accepted queues.",
                        ["auto", "queue", "steer"]
                            .into_iter()
                            .map(|mode| {
                                Choice::new(
                                    mode,
                                    match mode {
                                        "auto" => "Native automatic delivery",
                                        "queue" => "After the active turn",
                                        "steer" => "Steer the active turn",
                                        _ => "",
                                    },
                                    Intent::Command(format!("delivery {mode}")),
                                )
                            })
                            .collect(),
                    );
                }
            }
            "earlier" => self.navigate(true)?,
            "latest" => {
                self.navigate(false)?;
                self.notice.clear();
            }
            "answer-drafts" => {
                let saved = self.state.snapshot();
                let choices = saved["attentionDrafts"]
                    .as_object()
                    .map(|drafts| {
                        drafts
                            .values()
                            .map(|record| {
                                Choice::new(
                                    format!(
                                        "{} · {}",
                                        string(&record["source"], "environmentId"),
                                        string(&record["source"], "threadId")
                                    ),
                                    format!(
                                        "{} · {}",
                                        string(&record["source"], "requestId"),
                                        string(&record["source"], "revision")
                                    ),
                                    Intent::SavedAnswer(record.clone()),
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                self.menu("Saved answers", "Original source revisions", choices);
            }
            "requests" => {
                let requests = self
                    .active
                    .as_ref()
                    .context("Open a conversation first")?
                    .requests
                    .clone();
                ensure!(
                    !requests.is_empty(),
                    "No verified pending requests. Latest refreshes live offers."
                );
                if requests.len() == 1 {
                    self.review_request(requests[0].clone())?;
                } else {
                    self.menu(
                        "Requests",
                        "Closing this menu leaves every native request pending.",
                        requests
                            .into_iter()
                            .map(|r| {
                                Choice::new(
                                    string(&r, "prompt"),
                                    string(&r, "kind"),
                                    Intent::Request(r),
                                )
                            })
                            .collect(),
                    );
                }
            }
            "activity" => {
                let thread = self
                    .active
                    .as_ref()
                    .context("Open a conversation first")?
                    .thread
                    .clone();
                self.read("activity", json!({"threadId": thread}), ReadKind::Activity)?;
                self.notice = "Reading tools and activity…".into();
            }
            "review" => {
                let a = self.active.as_ref().context("Open a conversation first")?;
                self.read(
                    "thread-review",
                    json!({"threadId": a.thread, "sourcePatchesOnly": true}),
                    ReadKind::Review,
                )?;
                self.notice = "Reading native changes…".into();
            }
            "reviewed" | "settle" | "unreviewed" | "unsettle" | "snooze" | "unsnooze" | "pin" => {
                self.thread_action(name)?
            }
            "model" | "settings" | "effort" | "speed" => {
                let a = self.active.as_ref().context("Open a conversation first")?;
                self.model_edit = None;
                self.read(
                    "models",
                    json!({"threadId": a.thread}),
                    if matches!(name, "effort" | "speed") {
                        ReadKind::ModelOption(
                            if args == "next" {
                                ModelScope::Next
                            } else {
                                ModelScope::Current
                            },
                            name.into(),
                        )
                    } else {
                        ReadKind::Models(if args == "next" {
                            ModelScope::Next
                        } else {
                            ModelScope::Current
                        })
                    },
                )?;
                self.notice = "Reading native model catalog…".into();
            }
            "override" => {
                if args == "clear" {
                    self.dispatch(Intent::ClearOverride)?;
                } else {
                    let a = self.active.as_ref().context("Open a conversation first")?;
                    self.model_edit = None;
                    self.read(
                        "models",
                        json!({"threadId": a.thread}),
                        ReadKind::Models(ModelScope::Next),
                    )?;
                }
            }
            "runtime" => {
                let m = self.metadata();
                self.detail("Effective runtime", format!(
                    "Saved selection\n{}\n\nNative run / provider report\n{}\n\nProvider identity\n{}",
                    serde_json::to_string_pretty(&m["modelSelection"])?,
                    serde_json::to_string_pretty(&m["runtimeDetails"])?,
                    serde_json::to_string_pretty(&m["providerIdentity"])?,
                ));
            }
            "recover" | "pending" | "retry" | "retry-launch" | "resolve" => self.recovery_menu()?,
            "reconnect" => {
                let a = self.active.as_ref().context("Open a conversation first")?;
                let target = (a.profile, a.thread.clone());
                self.open(target.0, target.1)?;
            }
            "leaf-returns" => self.leaf_returns()?,
            "recall" => self.recall_menu()?,
            "edit" => {
                ensure!(self.active.is_some(), "Open a conversation first");
                self.flush_draft()?;
                self.pending_external_edit = true;
            }
            "mouse" => {
                self.mouse = !self.mouse;
                self.notice = if self.mouse {
                    "Mouse enabled for next launch".into()
                } else {
                    "Mouse disabled for next launch".into()
                };
            }
            "web" => {
                let env = self.active_env()?;
                self.detail(
                    "Full T3",
                    env.web_url
                        .clone()
                        .unwrap_or_else(|| "No webURL configured for this environment".into()),
                );
            }
            "editor-keys" => self.detail("Editor keys", EDITOR_KEYS),
            "" => {}
            _ => ensure!(
                self.workspace_command(name, args)?,
                "Unknown action /{name}; Ctrl+P lists supported actions"
            ),
        }
        Ok(())
    }

    fn image_source(&self) -> Result<ThreadIdentity> {
        ensure!(
            self.draft_lease.is_some() && !self.is_read_only_pane(),
            "Open the writable conversation first"
        );
        self.draft_key().context("Open a conversation first")
    }

    pub(super) fn attach_image(&mut self, source: &ThreadIdentity, path: &str) -> Result<()> {
        ensure!(
            &self.image_source()? == source,
            "Image destination changed; reopen Attach image"
        );
        let path = std::path::PathBuf::from(path);
        self.stage_image(source.clone(), move |state, source, version| {
            let image = state.stage_image(source, version, &path)?;
            Ok(ImageStaging::Ready(image.generation))
        })
    }

    pub(super) fn paste_image(&mut self, change_count: Option<isize>) -> Result<()> {
        if let Some(notice) = clipboard::Access::current().notice() {
            self.notice = notice.into();
            return Ok(());
        }
        self.check_clipboard_access(change_count, || {
            #[cfg(target_os = "macos")]
            return rex::clipboard_is_local().unwrap_or(false);
            #[cfg(not(target_os = "macos"))]
            return false;
        })
    }

    pub(super) fn check_clipboard_access(
        &mut self,
        change_count: Option<isize>,
        check: impl FnOnce() -> bool + Send + 'static,
    ) -> Result<()> {
        ensure!(
            self.pending_clipboard_paste.is_none(),
            "Waiting for pasted image..."
        );
        let source = self.draft_key().context("Open a conversation first")?;
        let generation = self.generation;
        let draft_version = self.draft_version;
        let tx = self.tx.clone();
        self.rex_pool.submit(move || {
            let local = check();
            let _ = tx.send(Background::ClipboardAccess {
                generation,
                draft_version,
                change_count,
                local,
            });
        })?;
        self.pending_clipboard_paste = Some(source);
        Ok(())
    }

    pub(super) fn finish_clipboard_access(
        &mut self,
        generation: u64,
        draft_version: u64,
        change_count: Option<isize>,
        local: bool,
        read: impl FnOnce(isize) -> Result<Option<Vec<u8>>> + Send + 'static,
    ) -> Result<()> {
        if self.pending_clipboard_paste.take().is_none() {
            return Ok(());
        }
        if !local {
            self.notice = clipboard::REMOTE_NOTICE.into();
            return Ok(());
        }
        ensure!(
            self.generation == generation && self.draft_version == draft_version,
            "Draft changed. Paste the image again."
        );
        let change_count = change_count.context("Could not verify the clipboard. Paste again.")?;
        let source = self.image_source()?;
        self.stage_image(source, move |state, source, version| {
            Ok(
                match clipboard::stage(state, source, version, || read(change_count))? {
                    Some(image) => ImageStaging::Ready(image.generation),
                    None => ImageStaging::Notice(
                        "Copy a bitmap without text, or use Attach image (Ctrl+G).",
                    ),
                },
            )
        })
    }

    fn stage_image(
        &mut self,
        source: ThreadIdentity,
        stage: impl FnOnce(&State, &ThreadIdentity, u64) -> Result<ImageStaging> + Send + 'static,
    ) -> Result<()> {
        ensure!(
            self.staging_image.is_none(),
            "Wait for the image to finish staging"
        );
        self.flush_draft()?;
        let lease = self.draft_lease.clone().context("Open a writable draft")?;
        let state = self.state.clone();
        let tx = self.tx.clone();
        let version = self.draft_version;
        self.staging_image = Some(source.clone());
        thread::spawn(move || {
            let result = stage(&state, &source, version).map_err(|error| format!("{error:#}"));
            drop(lease);
            let _ = tx.send(Background::StagedImage { source, result });
        });
        self.notice = "Staging image".into();
        Ok(())
    }

    pub(super) fn image_action(&mut self, name: &str, generation: &str) -> Result<()> {
        let source = self.image_source()?;
        let images = self.state.images(&source);
        if generation.is_empty() {
            ensure!(!images.is_empty(), "No staged images");
            let choices = images
                .iter()
                .map(|image| {
                    Choice::new(
                        image.label(),
                        "",
                        Intent::Command(format!("{name} {}", image.generation)),
                    )
                })
                .collect();
            self.menu(
                match name {
                    "upload-image" => "Upload image",
                    "restore-image" => "Restore image",
                    _ => "Remove image",
                },
                "Choose a staged image",
                choices,
            );
            return Ok(());
        }
        let image = images
            .iter()
            .find(|i| i.generation == generation)
            .context("Image draft changed")?;
        if name == "restore-image" {
            self.state.restore_image(&source, generation)?;
            self.notice = "Image restored to current draft".into();
            return Ok(());
        }
        if name == "remove-image" {
            self.state.remove_image(&source, generation)?;
            self.notice = "Image removed from draft".into();
            return Ok(());
        }
        let active = self.active.as_ref().context("Open a conversation first")?;
        ensure!(
            flag(&active.hello["features"], "imageUpload"),
            "This host does not advertise image uploads. Your image is staged."
        );
        ensure!(
            image.upload_operation.is_none(),
            "Upload awaiting acknowledgement. Use Recovery to reconcile it."
        );
        ensure!(
            !image.needs_restore,
            "Restore this image before uploading it for the current draft"
        );
        self.mutate(
            active.profile,
            Mutation::UploadImage,
            image.fields(&source.thread),
            None,
        )
    }

    fn send_draft(&mut self) -> Result<()> {
        let text = self.text();
        let a = self.active.as_ref().context("Open a conversation first")?;
        let profile = a.profile;
        let thread = a.thread.clone();
        let env = &self.environments[profile];
        let source = ThreadIdentity::new(&env.environment_id, &thread);
        ensure!(
            self.pending_clipboard_paste.as_ref() != Some(&source),
            "Waiting for pasted image..."
        );
        ensure!(
            self.staging_image.as_ref() != Some(&source),
            "Wait for image staging before sending"
        );
        let mut fields = json!({"threadId":thread,"message":text,"mode":self.delivery});
        let images = self.state.images(&source);
        ensure!(
            (!text.trim().is_empty() || !images.is_empty()) && text.len() <= MAX_DRAFT_BYTES,
            "Message needs text or an image and must fit 64 KiB"
        );
        if !images.is_empty() {
            ensure!(
                flag(&a.hello["features"], "imageUpload"),
                "This host does not advertise image uploads. Your draft is preserved."
            );
            let attachments = images
                .iter()
                .map(crate::state::DraftImage::attachment)
                .collect::<Result<Vec<_>>>()?;
            fields["attachments"] = json!(attachments);
        }
        if let Some(selection) = self.state.model_override(&source) {
            ensure!(
                flag(&a.hello["features"], "messageModelOverride"),
                "This host does not support the staged one-message override"
            );
            fields["modelSelection"] = selection["selection"].clone();
            fields["modelOverrideId"] = selection["id"].clone();
        }
        self.mutate(profile, Mutation::Send, fields, None)
    }
    fn thread_action(&mut self, name: &str) -> Result<()> {
        let t = if self.focus == Focus::Navigator {
            self.selected_thread()
                .context("Select a visible conversation first")?
        } else {
            self.active_summary()
                .context("Refresh conversation metadata before this action")?
        };
        let revision = string(t.inbox(), "nativeRevision");
        ensure!(
            !revision.is_empty() && !flag(&t.raw, "_metadataStale"),
            "Native metadata is stale or unavailable; refresh before this action"
        );
        let action = match name {
            "reviewed" => "settle",
            "unreviewed" => "unsettle",
            "pin" if t.navigation_pinned() => "navigation-unpin",
            "pin" => "navigation-pin",
            other => other,
        };
        let mut fields = json!({"threadId":t.id,"action":action,"expectedRevision":revision});
        if action == "snooze" {
            fields["until"] =
                json!((OffsetDateTime::now_utc() + time::Duration::hours(1)).format(&Rfc3339)?);
        }
        let profile = t.profile;
        let title = t.title.clone();
        if matches!(action, "settle" | "unsettle") {
            self.flush_draft()?;
            return self.mutate(profile, Mutation::ThreadAction, fields, None);
        }
        let disposition = match action {
            "settle" => {
                "Removes this conversation from Unreviewed and Inbox; keeps it in Settled and All. Active or queued work and pending requests must be resolved first. This is not archive or deletion."
            }
            "unsettle" => "Restores this conversation to the native inbox; does not start a run.",
            "navigation-pin" | "navigation-unpin" => "Persistent navigation pin.",
            _ => "Explicit native disposition.",
        };
        self.menu(
            format!(
                "{} conversation",
                action.strip_prefix("navigation-").unwrap_or(action)
            ),
            format!(
                "{} / {title} · {disposition} T3 revalidates the displayed native revision.",
                self.environments[profile].label
            ),
            vec![
                Choice::new(
                    "Apply",
                    if action == "snooze" {
                        "Later for one hour"
                    } else {
                        "Explicit native disposition"
                    },
                    Intent::Confirm {
                        profile,
                        op: Mutation::ThreadAction,
                        fields,
                    },
                ),
                Choice::new("Cancel", "", Intent::Close),
            ],
        );
        Ok(())
    }
    fn recovery_menu(&mut self) -> Result<()> {
        let mut choices = self
            .state
            .pending_records()
            .into_iter()
            .map(|pending| {
                let record = pending.record;
                let environment = self
                    .environments
                    .iter()
                    .find(|env| env.environment_id == pending.environment_id)
                    .map(|env| env.label.as_str())
                    .unwrap_or(&pending.environment_id);
                Choice::new(
                    format!(
                        "{} · {environment}",
                        recovery_action_name(&string(&record, "op"))
                    ),
                    string(&record, "threadId"),
                    Intent::ReviewRecovery(record, pending.lane),
                )
            })
            .collect::<Vec<_>>();
        choices.extend(self.state.legacy_thread_inputs().into_iter().map(|input| {
            Choice::new(
                format!("Unassigned · {}", input.title()),
                plain(&input.key),
                Intent::InspectLegacyThreadInput(input),
            )
        }));
        if choices.is_empty() {
            self.detail(
                "Unconfirmed actions",
                "None. Message drafts are saved separately.",
            );
        } else {
            self.menu(
                "Unconfirmed actions",
                "Review pending actions or unassigned saved input",
                choices,
            );
        }
        Ok(())
    }

    fn review_legacy_thread_input(&mut self, input: LegacyThreadInput) -> Result<()> {
        let detail = serde_json::to_string_pretty(&json!({
            "originalKey": input.key,
            "savedValue": input.original,
        }))?;
        let text = match input
            .original
            .as_str()
            .or_else(|| input.original["message"].as_str())
        {
            Some(text) => text.to_owned(),
            None => serde_json::to_string_pretty(&input.original)?,
        };
        let mut choices = vec![Choice::new(
            "Back to Recovery",
            "",
            Intent::Command("recover".into()),
        )];
        if text.len() <= 74_994 {
            choices.push(Choice::new(
                "Copy saved text",
                "Choose the destination yourself before restoring the text",
                Intent::Workspace(workspace::WorkspaceAction::Copy {
                    label: input.title().into(),
                    text,
                }),
            ));
        }
        self.menu(
            format!("Unassigned · {}", input.title()),
            "Check the original source before restoring this input.",
            choices,
        );
        if let Some(dialog) = &mut self.dialog {
            dialog.detail = detail;
        }
        Ok(())
    }
    fn review_saved_action(&mut self, record: Value, lane: PendingLane) -> Result<()> {
        let environment = string(&record, "environmentId");
        self.state
            .verify_pending(&environment, lane, &string(&record, "id"), &record)?;
        let mut choices = vec![Choice::new("Keep saved", "", Intent::Close)];
        if self
            .environments
            .iter()
            .any(|env| env.environment_id == environment)
        {
            choices.push(Choice::new(
                "Check or retry original action",
                "Use its saved ID and exact payload",
                Intent::Recover(record.clone(), lane),
            ));
        }
        choices.push(Choice::new(
            "Inspect exact payload",
            "",
            Intent::RecoveryPayload(record.clone(), lane),
        ));
        choices.push(Choice::new(
            "Clear local record",
            "After checking T3; native work is unchanged",
            Intent::Forget(record.clone(), lane),
        ));
        self.menu(
            recovery_action_name(&string(&record, "op")),
            "Acceptance unknown",
            choices,
        );
        if let Some(dialog) = &mut self.dialog {
            dialog.detail = format!(
                "Environment: {}\n\nThread: {}\n\nOperation: {}",
                environment,
                string(&record, "threadId"),
                string(&record, "id"),
            );
        }
        Ok(())
    }
    fn retry_record(&mut self, record: Value, lane: PendingLane) -> Result<()> {
        let environment = string(&record, "environmentId");
        let id = string(&record, "id");
        self.state
            .verify_pending(&environment, lane, &id, &record)?;
        let profile = self
            .environments
            .iter()
            .position(|e| e.environment_id == environment)
            .context("Original environment is not configured; recovery cannot be retargeted")?;
        let op = record["op"]
            .as_str()
            .and_then(Mutation::parse)
            .context("Unsupported saved operation")?;
        ensure!(
            lane != PendingLane::Stop || op == Mutation::Stop,
            "Saved operation lane mismatch"
        );
        let mut fields = record;
        let object = fields
            .as_object_mut()
            .context("Saved operation must be an object")?;
        object.remove("id");
        object.remove("op");
        object.remove("environmentId");
        self.mutate(profile, op, fields, Some(id))
    }
    fn recall_menu(&mut self) -> Result<()> {
        let source = self.draft_key().context("Open a conversation first")?;
        let snapshot = self.state.snapshot();
        let mut choices = Vec::new();
        for entry in array(&snapshot, "promptHistory") {
            if entry["environment"] == source.environment && entry["thread"] == source.thread {
                let text = string(entry, "text");
                choices.push(Choice::new(
                    text.lines().next().unwrap_or("Prompt").to_owned(),
                    string(entry, "kind"),
                    Intent::Recall(text),
                ));
            }
        }
        if let Some(text) = snapshot["rustRecalledDraft"]["text"].as_str() {
            choices.push(Choice::new(
                "Legacy draft before recall",
                "Restore saved text with no source binding",
                Intent::Recall(text.into()),
            ));
        }
        self.menu("Prompt recall", "Restoring text never sends it.", choices);
        Ok(())
    }
}

fn recovery_action_name(op: &str) -> &str {
    match op {
        "upload-image" => "Upload image",
        "send" => "Send message",
        "stop" => "Stop turn",
        "answer" => "Submit answer",
        "launch" | "create-thread" => "Create conversation",
        "settings" | "model" => "Change model",
        "thread-action" => "Change conversation",
        other => other,
    }
}

const EDITOR_KEYS: &str = "\
- Newline · Enter\n\
- Send · Ctrl+Enter, Ctrl+] or Ctrl+\\\n\
- Select all · Ctrl+A or Cmd+A\n\
- Copy selection · Ctrl+C or Cmd+C\n\
- Copy whole draft · Ctrl+Alt+C\n\
- Next or previous control · Tab or Shift+Tab\n\
- Complete an action · ↑↓ then Enter\n\
- Close completion · Esc\n\
- Read transcript · ↑↓ or Page Up and Page Down\n\
- Stop · Ctrl+S\n\
- Actions · Ctrl+P or F1";

pub(super) fn companion_command(name: &str) -> bool {
    matches!(
        name,
        "activity"
            | "browse"
            | "details"
            | "env"
            | "find"
            | "more"
            | "native-search"
            | "palette"
            | "help"
            | "shortcuts"
            | "pins"
            | "project"
            | "quit"
            | "refresh"
            | "rex-float"
            | "rex-split"
            | "rex-tab"
            | "search"
            | "settled"
            | "switch"
            | "theme"
            | "views"
    )
}
