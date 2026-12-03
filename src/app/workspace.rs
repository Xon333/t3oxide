//! Local workspace tools. These store presentation and reading coordinates only;
//! native T3 remains the owner of projects, conversations, requests and work.
use super::*;
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ViewSource {
    profile: usize,
    environment: String,
    thread: String,
    generation: u64,
}
impl ViewSource {
    pub(super) fn active(app: &App) -> Result<Self> {
        let active = app.active.as_ref().context("Open a conversation first")?;
        Ok(Self {
            profile: active.profile,
            environment: app.environments[active.profile].environment_id.clone(),
            thread: active.thread.clone(),
            generation: active.generation,
        })
    }
    pub(super) fn check(&self, app: &App) -> Result<()> {
        ensure!(
            Self::active(app)? == *self,
            "Conversation changed; reopen this action on its original source"
        );
        Ok(())
    }
    pub(super) fn display_key(&self, row: &str) -> String {
        transcript_key(self.profile, &self.thread, self.generation, row)
    }
}

pub(super) fn transcript_key(profile: usize, thread: &str, generation: u64, row: &str) -> String {
    format!("{profile}\0{thread}\0{generation}\0{row}")
}

#[derive(Clone, Debug)]
pub(crate) enum WorkspaceAction {
    Scope(Option<Value>),
    SearchScope(Option<Value>),
    SearchEnvironment(usize),
    Row {
        source: ViewSource,
        key: String,
        digest: String,
    },
    Jump {
        source: ViewSource,
        key: String,
        digest: String,
    },
    Copy {
        label: String,
        text: String,
    },
    Codes {
        source: String,
        text: String,
    },
    SavedLaunch {
        key: String,
        draft: Value,
    },
    RustLaunch {
        key: String,
        draft: Value,
    },
    RestoreRustLaunch {
        key: String,
        draft: Value,
    },
    DiscardRustLaunch {
        key: String,
        draft: Value,
    },
    SavedBatch {
        key: String,
        text: String,
    },
    ResetLaunchDefaults,
    BatchReceipt(String),
    ViewRemainingBatch(String),
}

#[derive(Clone, Debug)]
struct ReviewContext {
    source: Value,
    digest: String,
    detail_digest: String,
}
#[derive(Default)]
pub(crate) struct WorkspaceState {
    project_scope: Option<Value>,
    search: String,
    last_detail: Option<(String, String)>,
    inspected: Option<(String, Value)>,
    review: Option<ReviewContext>,
    pub(super) pending_jump: Option<(ViewSource, String, String, usize)>,
    restored_generation: Option<u64>,
    legacy_launch: Option<(ThreadIdentity, Value)>,
    import_requested: bool,
}
impl WorkspaceState {
    pub fn new(saved: &Value, _environments: &[Environment]) -> Self {
        Self {
            project_scope: saved
                .get("sltBrowserScope")
                .filter(|v| v.is_object())
                .cloned(),
            ..Self::default()
        }
    }
}

pub(super) fn migrate_launch_forms(state: &State, environments: &[Environment]) -> Result<()> {
    if !state.snapshot()["rustLaunches"].is_object() {
        return Ok(());
    }
    state.update(|saved| {
        let Some(old) = saved["rustLaunches"].as_object().cloned() else {
            return Ok(());
        };
        if !saved["rustLaunchForms"].is_object() {
            saved["rustLaunchForms"] = json!({});
        }
        for (environment, form) in old {
            let Some(env) = environments
                .iter()
                .find(|env| env.environment_id == environment)
            else {
                continue;
            };
            let project = string(&form, "projectId");
            if !domain::valid_id(&project) {
                continue;
            }
            let key = json!([env.id, env.environment_id, project]).to_string();
            if saved["rustLaunchForms"]
                .get(&key)
                .is_none_or(|existing| existing == &form)
            {
                saved["rustLaunchForms"][key] = form;
                saved["rustLaunches"]
                    .as_object_mut()
                    .unwrap()
                    .remove(&environment);
            }
        }
        if saved["rustLaunches"]
            .as_object()
            .is_some_and(|forms| forms.is_empty())
        {
            saved.as_object_mut().unwrap().remove("rustLaunches");
        }
        Ok(())
    })
}

pub(super) fn digest(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}
fn source_matches(a: &Value, b: &Value) -> bool {
    ["profileId", "environmentId", "projectId", "threadId"]
        .iter()
        .all(|key| a[*key] == b[*key])
}

impl App {
    pub(super) fn open_section(&self, thread: &Thread) -> &'static str {
        if self.state.is_thread_unread(
            &self.environments[thread.profile].environment_id,
            &thread.id,
            thread.activity_generation().as_deref(),
        ) {
            "Unread"
        } else {
            "Completed"
        }
    }
    pub(super) fn observe_completion(&mut self) -> Result<()> {
        let Some((profile, thread, generation)) = self.opened_completion.as_ref() else {
            return Ok(());
        };
        let Some(active) = self
            .active
            .as_ref()
            .filter(|active| active.profile == *profile && active.thread == *thread)
        else {
            return Ok(());
        };
        let verified = active.navigation.is_none()
            && !active.projection.needs_resnapshot
            && active
                .connection
                .as_ref()
                .is_some_and(|connection| connection.is_verified() && !connection.is_closed())
            && active
                .projection
                .snapshot()
                .is_some_and(|snapshot| snapshot.is_live() && snapshot.thread_id() == thread);
        if verified {
            let Some(row) = self
                .threads
                .iter()
                .find(|row| row.profile == *profile && row.id == *thread)
            else {
                return Ok(());
            };
            let current = row.activity_generation();
            if generation
                .as_ref()
                .is_none_or(|expected| current.as_ref() == Some(expected))
            {
                self.state.mark_thread_read(
                    &self.environments[*profile].environment_id,
                    thread,
                    current.as_deref(),
                )?;
            }
            self.opened_completion = None;
            self.rebuild();
        }
        Ok(())
    }
    pub(super) fn workspace_command(&mut self, name: &str, args: &str) -> Result<bool> {
        match name {
            "find" | "loaded-search" => {
                if args.is_empty() {
                    self.text_dialog("Find in loaded messages", "Search this bounded page. Earlier and native server search remain separate actions.", InputTarget::LoadedSearch, self.workspace.search.clone());
                } else {
                    self.loaded_search(args)?;
                }
            }
            "find-next" | "find-previous" => self.next_loaded_match(name == "find-previous")?,
            "outline" | "loaded-outline" => self.loaded_outline(None)?,
            "loaded-jump" => {
                let index = args
                    .parse::<usize>()
                    .context("Use /loaded-jump with the displayed message number")?;
                let source = ViewSource::active(self)?;
                let snapshot = self
                    .active
                    .as_ref()
                    .and_then(|a| a.projection.snapshot())
                    .context("Conversation is synchronizing")?;
                let row = snapshot
                    .items
                    .get(index.saturating_sub(1))
                    .filter(|_| index > 0)
                    .context("Message number is outside this loaded page")?;
                self.workspace_dispatch(WorkspaceAction::Jump {
                    source,
                    key: row.key.clone(),
                    digest: digest(&row.text),
                })?;
            }
            "copy" => self.copy_menu(args)?,
            "project" | "browse-scope" => self.project_scope_menu()?,
            "saved-launches" => self.saved_launches()?,
            "launch-defaults-reset" => {
                self.workspace_dispatch(WorkspaceAction::ResetLaunchDefaults)?
            }
            "clear" => {
                let text = self.text();
                let a = self.active.as_ref().context("Open a conversation first")?;
                if !text.is_empty() {
                    self.state.remember_prompt(
                        &self.environments[a.profile].environment_id,
                        &a.thread,
                        "cleared",
                        text,
                    )?;
                }
                self.replace_text(String::new());
                self.flush_draft()?;
                self.notice = "Draft cleared. Its text remains available in Prompt recall.".into();
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
    pub(super) fn workspace_dispatch(&mut self, action: WorkspaceAction) -> Result<()> {
        match action {
            WorkspaceAction::SearchEnvironment(profile) => {
                ensure!(profile < self.environments.len(), "Environment changed");
                self.workspace_dispatch(WorkspaceAction::Scope(None))?;
                self.scope = Some(profile);
                self.rebuild();
                self.notice = format!("Browsing {}", self.workspace_scope_label());
                self.text_dialog(
                    "Search conversations",
                    "",
                    InputTarget::Search,
                    self.filter.clone(),
                );
            }
            WorkspaceAction::SearchScope(scope) => {
                self.workspace_dispatch(WorkspaceAction::Scope(scope))?;
                self.text_dialog(
                    "Search conversations",
                    "",
                    InputTarget::Search,
                    self.filter.clone(),
                );
            }
            WorkspaceAction::Scope(scope) => {
                if let Some(source) = &scope {
                    ensure!(
                        self.environments.iter().any(|e| source["profileId"] == e.id
                            && source["environmentId"] == e.environment_id),
                        "Original browsing source is unavailable"
                    );
                }
                self.state.update(|value| {
                    if let Some(scope) = &scope {
                        value["sltBrowserScope"] = scope.clone();
                    } else {
                        value.as_object_mut().unwrap().remove("sltBrowserScope");
                    }
                    Ok(())
                })?;
                self.workspace.project_scope = scope;
                self.scope = None;
                self.rebuild();
                self.notice = format!(
                    "Browsing {}. Creation destination remains independent.",
                    self.workspace_scope_label()
                );
            }
            WorkspaceAction::Row {
                source,
                key,
                digest: expected,
            } => {
                source.check(self)?;
                let row = self
                    .active
                    .as_ref()
                    .and_then(|a| a.projection.snapshot())
                    .and_then(|s| {
                        s.items
                            .iter()
                            .find(|r| r.key == key && digest(&r.text) == expected)
                    })
                    .context("Message changed; reopen its loaded outline")?
                    .clone();
                let label = format!("{} / {}", source.environment, row.key);
                let choices = vec![
                    Choice::new(
                        "Go to message",
                        "Return to its exact loaded position",
                        Intent::Workspace(WorkspaceAction::Jump {
                            source,
                            key,
                            digest: expected,
                        }),
                    ),
                    Choice::new(
                        "Copy this message",
                        &label,
                        Intent::Workspace(WorkspaceAction::Copy {
                            label: label.clone(),
                            text: row.text.clone(),
                        }),
                    ),
                    Choice::new(
                        "Code blocks",
                        "Choose a complete fenced block",
                        Intent::Workspace(WorkspaceAction::Codes {
                            source: label.clone(),
                            text: row.text.clone(),
                        }),
                    ),
                    Choice::new("Close", "", Intent::Close),
                ];
                self.menu(
                    format!("{} · {}", row.kind, row.item_id),
                    format!(
                        "Source: {label}{}",
                        if row.truncated {
                            " · native bounded excerpt"
                        } else {
                            ""
                        }
                    ),
                    choices,
                );
                if let Some(dialog) = &mut self.dialog {
                    dialog.detail = row.text;
                }
            }
            WorkspaceAction::Jump {
                source,
                key,
                digest: expected,
            } => {
                source.check(self)?;
                ensure!(
                    self.active
                        .as_ref()
                        .and_then(|a| a.projection.snapshot())
                        .is_some_and(|s| s
                            .items
                            .iter()
                            .any(|r| r.key == key && digest(&r.text) == expected)),
                    "Message changed; reopen the outline"
                );
                self.workspace.pending_jump = Some((source, key, expected, 0));
                self.focus = Focus::Transcript;
                self.follow = false;
            }
            WorkspaceAction::Copy { label, text } => {
                ensure!(
                    text.len() <= 74_994,
                    "Clipboard content exceeds terminal limit"
                );
                self.clipboard_request = Some(text);
                self.notice = format!("Copy {label} requested");
            }
            WorkspaceAction::Codes { source, text } => {
                let blocks = fenced_blocks(&text);
                ensure!(
                    !blocks.is_empty(),
                    "No complete fenced code blocks in this exact message"
                );
                self.menu(
                    "Copy code block",
                    format!("Source: {source}. Only complete loaded blocks are offered."),
                    blocks
                        .into_iter()
                        .enumerate()
                        .map(|(i, (language, text))| {
                            Choice::new(
                                format!("Block {} · {language}", i + 1),
                                text.lines().next().unwrap_or("").to_owned(),
                                Intent::Workspace(WorkspaceAction::Copy {
                                    label: format!("{source}, block {}", i + 1),
                                    text,
                                }),
                            )
                        })
                        .collect(),
                );
            }
            WorkspaceAction::SavedLaunch { key, draft } => self.restore_saved_launch(key, draft)?,
            WorkspaceAction::RustLaunch { key, draft } => {
                ensure!(
                    self.state.snapshot()["rustLaunchForms"][&key] == draft,
                    "Saved form changed; reopen it"
                );
                if draft["batchBinding"].is_object() {
                    self.detail("Saved task draft", serde_json::to_string_pretty(&draft)?);
                    return Ok(());
                }
                self.menu(format!("Saved launch · {}",string(&draft,"title")),format!("Source: {key}. Restore opens a fresh native review. Discard removes only this exact local form."),vec![
                    Choice::new("Keep saved","",Intent::Close),
                    Choice::new("Restore launch review","Keep its original environment and project",Intent::Workspace(WorkspaceAction::RestoreRustLaunch{key:key.clone(),draft:draft.clone()})),
                    Choice::new("Discard this local form","Native actions and remaining task lists are unchanged",Intent::Workspace(WorkspaceAction::DiscardRustLaunch{key,draft:draft.clone()}))]);
                if let Some(dialog) = &mut self.dialog {
                    dialog.detail = serde_json::to_string_pretty(&draft)?;
                }
            }
            WorkspaceAction::DiscardRustLaunch { key, draft } => {
                ensure!(
                    !self.is_read_only_pane(),
                    "Open a conversation pane to manage launch forms"
                );
                let _form = self
                    .launch
                    .as_ref()
                    .filter(|launch| launch.form_key == key)
                    .map(|launch| Ok(launch.lease.clone()))
                    .unwrap_or_else(|| self.state.claim_launch_form(&key))?;
                self.state.discard_launch_form(&key, &draft)?;
                if self
                    .launch
                    .as_ref()
                    .is_some_and(|launch| launch.form_key == key)
                {
                    self.launch = None;
                    self.workspace.legacy_launch = None;
                }
                self.notice="Exact local launch form discarded. Remaining task lists and native work are preserved.".into();
            }
            WorkspaceAction::RestoreRustLaunch { key, draft } => {
                ensure!(
                    self.state.snapshot()["rustLaunchForms"][&key] == draft,
                    "Saved form changed; reopen it"
                );
                let ids: Vec<String> = serde_json::from_str(&key)?;
                ensure!(
                    crate::state::valid_launch_form_ids(&ids),
                    "Saved launch source is invalid"
                );
                if draft["batchBinding"].is_object() {
                    self.detail("Saved task draft", serde_json::to_string_pretty(&draft)?);
                    return Ok(());
                }
                let profile = self
                    .environments
                    .iter()
                    .position(|env| env.id == ids[0] && env.environment_id == ids[1])
                    .context("Original launch profile is unavailable")?;
                self.choose_project_form_result(
                    profile,
                    json!({"id":ids[2],"title":ids[2]}),
                    NewPurpose::Launch,
                    Some((key, draft)),
                )?;
            }
            WorkspaceAction::SavedBatch { key, text } => {
                ensure!(
                    self.state.snapshot()["drafts"][&key] == text,
                    "Saved task list changed; reopen saved drafts"
                );
                self.detail("Saved task list", format!("Source: {key}\n\n{text}"));
            }
            WorkspaceAction::ResetLaunchDefaults => {
                let launch = self.launch.as_mut().context("Open a launch review first")?;
                launch.selection = Value::Null;
                launch.workspace = None;
                self.save_launch()?;
                self.load_defaults()?;
            }
            WorkspaceAction::BatchReceipt(id) => self.batch_receipt(&id)?,
            WorkspaceAction::ViewRemainingBatch(id) => self.view_remaining_batch(&id)?,
        }
        Ok(())
    }
    pub(super) fn loaded_search(&mut self, text: &str) -> Result<()> {
        ensure!(
            !text.trim().is_empty() && text.len() <= 800,
            "Search needs 1–800 bytes"
        );
        self.workspace.search = text.to_owned();
        self.loaded_outline(Some(text))
    }
    fn loaded_outline(&mut self, query: Option<&str>) -> Result<()> {
        let source = ViewSource::active(self)?;
        let snapshot = self
            .active
            .as_ref()
            .and_then(|a| a.projection.snapshot())
            .context("Conversation is synchronizing")?;
        let query = query.map(str::to_lowercase);
        let mut choices = Vec::new();
        for (index, row) in snapshot.items.iter().enumerate() {
            if query
                .as_ref()
                .is_some_and(|q| !row.text.to_lowercase().contains(q))
            {
                continue;
            }
            choices.push(Choice::new(
                format!(
                    "{} · {} · {}",
                    index + 1,
                    row.kind,
                    row.text
                        .lines()
                        .find(|line| !line.trim().is_empty())
                        .unwrap_or("(empty)")
                        .chars()
                        .take(140)
                        .collect::<String>()
                ),
                format!(
                    "{}{}",
                    row.key,
                    if row.truncated {
                        " · bounded excerpt"
                    } else {
                        ""
                    }
                ),
                Intent::Workspace(WorkspaceAction::Row {
                    source: source.clone(),
                    key: row.key.clone(),
                    digest: digest(&row.text),
                }),
            ));
        }
        self.menu(if query.is_some() { "Matches in loaded messages" } else { "Loaded message outline" }, format!("{} matches on this page. No server search or native mutation. Earlier loads more history.", choices.len()), choices);
        Ok(())
    }
    fn next_loaded_match(&mut self, previous: bool) -> Result<()> {
        ensure!(
            !self.workspace.search.is_empty(),
            "Find text in this page first"
        );
        let source = ViewSource::active(self)?;
        let snapshot = self
            .active
            .as_ref()
            .and_then(|a| a.projection.snapshot())
            .context("Conversation is synchronizing")?;
        let query = self.workspace.search.to_lowercase();
        let mut matches: Vec<_> = snapshot
            .items
            .iter()
            .filter(|r| r.text.to_lowercase().contains(&query))
            .filter_map(|r| {
                self.transcript_layout
                    .item_offset(&source.display_key(&r.key))
                    .map(|offset| (r, offset))
            })
            .collect();
        ensure!(!matches.is_empty(), "No matches in the loaded page");
        if previous {
            matches.reverse();
        }
        let top = self.transcript_layout.top;
        let (row, _) = matches
            .iter()
            .find(|(_, offset)| {
                if previous {
                    *offset < top
                } else {
                    *offset > top
                }
            })
            .unwrap_or(&matches[0]);
        self.workspace_dispatch(WorkspaceAction::Jump {
            source,
            key: row.key.clone(),
            digest: digest(&row.text),
        })
    }
    fn copy_menu(&mut self, target: &str) -> Result<()> {
        let mut targets: Vec<(&str, String, String)> = Vec::new();
        if let Ok(source) = ViewSource::active(self) {
            targets.push((
                "draft",
                format!("Draft · {} / {}", source.environment, source.thread),
                self.text().to_owned(),
            ));
            if let Some(snapshot) = self.active.as_ref().and_then(|a| a.projection.snapshot()) {
                targets.push((
                    "page",
                    format!("Loaded page · {} / {}", source.environment, source.thread),
                    snapshot
                        .items
                        .iter()
                        .map(|r| {
                            format!(
                                "{} · {}{}\n{}",
                                r.kind,
                                r.key,
                                if r.truncated { " (excerpt)" } else { "" },
                                r.text
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n\n"),
                ));
                if let Some(row) = snapshot
                    .items
                    .iter()
                    .rev()
                    .find(|r| r.kind == "assistant_message")
                {
                    targets.push((
                        "answer",
                        format!(
                            "Latest loaded answer · {} / {}",
                            source.environment, row.key
                        ),
                        row.text.clone(),
                    ));
                }
            }
        }
        if let Some((label, text)) = &self.workspace.last_detail {
            targets.push(("detail", format!("Detail · {label}"), text.clone()));
        }
        if let Some((source, item)) = &self.workspace.inspected {
            targets.push((
                "input",
                format!("Tool input · {source}"),
                string(item, "input"),
            ));
            targets.push((
                "output",
                format!("Tool output · {source}"),
                string(item, "output"),
            ));
        }
        targets.push((
            "error",
            "Current status / error".into(),
            self.notice.clone(),
        ));
        if target == "code" {
            let (_, source, text) = targets
                .into_iter()
                .find(|(kind, _, _)| *kind == "answer")
                .context("No assistant answer in the loaded page")?;
            return self.workspace_dispatch(WorkspaceAction::Codes { source, text });
        }
        if !target.is_empty() {
            let (_, label, text) = targets
                .into_iter()
                .find(|(kind, _, _)| *kind == target || target == "result" && *kind == "output")
                .context("Copy target unavailable; open /copy for exact available sources")?;
            return self.workspace_dispatch(WorkspaceAction::Copy { label, text });
        }
        let mut choices: Vec<_> = targets
            .into_iter()
            .filter(|(_, _, text)| !text.is_empty())
            .map(|(_, label, text)| {
                Choice::new(
                    label.clone(),
                    format!(
                        "{} bytes · explicit terminal OSC52 clipboard write",
                        text.len()
                    ),
                    Intent::Workspace(WorkspaceAction::Copy { label, text }),
                )
            })
            .collect();
        choices.push(Choice::new(
            "Code in latest answer",
            "Choose a complete fenced block",
            Intent::Command("copy code".into()),
        ));
        self.menu("Copy exact text", "Uses the terminal clipboard (OSC52). Each choice captures the displayed source; changing selection cannot retarget it.", choices);
        Ok(())
    }
    fn project_scope_menu(&mut self) -> Result<()> {
        let mut seen = HashSet::new();
        let mut choices = vec![Choice::new(
            "All projects and environments",
            "Reset local browsing scope",
            Intent::Workspace(WorkspaceAction::Scope(None)),
        )];
        for thread in &self.threads {
            if thread.project_id.is_empty()
                || !seen.insert((thread.profile, thread.project_id.clone()))
            {
                continue;
            }
            let env = &self.environments[thread.profile];
            let source = json!({"profileId": env.id, "environmentId": env.environment_id, "projectId": thread.project_id});
            let mut choice = Choice::new(
                format!(
                    "{} / {}",
                    self.environment_badge(thread.profile),
                    thread.project
                ),
                thread.project_id.clone(),
                Intent::Workspace(WorkspaceAction::Scope(Some(source.clone()))),
            );
            choice.checked = self.workspace.project_scope.as_ref() == Some(&source);
            choices.push(choice);
        }
        self.menu("Browse project", "Projects on loaded metadata pages. More and Refresh discover additional projects. Browsing never changes the creation destination or attached conversation.", choices);
        Ok(())
    }
    pub(super) fn read_review(&mut self, value: Value) -> Result<()> {
        let active = self.active.as_ref().context("Conversation closed")?;
        let env = &self.environments[active.profile];
        ensure!(
            value["threadId"] == active.thread
                && value["projectId"] == self.metadata()["projectId"],
            "Review belongs to a different native source"
        );
        let source = json!({"profileId": env.id, "environmentId": env.environment_id, "projectId": value["projectId"], "threadId": active.thread});
        let review_digest = review_digest(&value);
        let saved = self.state.snapshot();
        let previous = array(&saved, "reviewPositions")
            .iter()
            .find(|p| source_matches(p, &source));
        let matching_position = review_digest
            .as_ref()
            .and_then(|hash| previous.filter(|p| p["digest"] == *hash));
        let offset = matching_position
            .and_then(|p| p["offset"].as_u64())
            .unwrap_or(0)
            .min(1_000_000) as usize;
        let diff = value["diff"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| {
                array(&value, "sources")
                    .iter()
                    .map(|source| source["diff"].as_str().unwrap_or_default())
                    .collect::<Vec<_>>()
                    .join("\n")
            });
        let mut text = format!(
            "Source: {} / {}\nWorkspace: {}\nBranch: {}\n\n{diff}",
            env.environment_id,
            active.thread,
            string(&value, "workspace"),
            string(&value, "branch"),
        );
        if flag(&value, "diffTruncated") {
            text.push_str("\n\nDiff shortened at native display limit; reading position will not be restored.");
        }
        if !string(&value, "unavailable").is_empty() {
            text.push_str(&format!("\n{}", string(&value, "unavailable")));
        }
        for file in array(&value, "files") {
            text.push_str(&format!(
                "\n{}  +{} −{}",
                string(file, "path"),
                file["additions"],
                file["deletions"]
            ));
        }
        for pr in array(&value, "pullRequests") {
            text.push_str(&format!(
                "\n\nPR #{} {}\n{}",
                pr["number"],
                string(pr, "title"),
                string(pr, "url")
            ));
        }
        if previous.is_some() && matching_position.is_none() {
            text.push_str("\n\nSaved reading coordinate was not applied: native diff hashes changed or are incomplete.");
        }
        let choices = self.workspace_review_choices(&value);
        self.detail("Native changes and pull requests", text);
        self.detail_choices(choices);
        if let Some(hash) = review_digest {
            if let Some(dialog) = &mut self.dialog {
                dialog.scroll = offset;
                self.workspace.review = Some(ReviewContext {
                    source,
                    digest: hash,
                    detail_digest: digest(&dialog.detail),
                });
            }
        } else {
            self.state.update(|saved| {
                let positions: Vec<_> = array(saved, "reviewPositions")
                    .iter()
                    .filter(|old| !source_matches(old, &source))
                    .cloned()
                    .collect();
                saved["reviewPositions"] = json!(positions);
                Ok(())
            })?;
        }
        Ok(())
    }
    pub(super) fn read_inspection(&mut self, value: Value) -> Result<()> {
        let environment = self.active_env()?.environment_id.clone();
        let source = format!(
            "{} / {} / {}",
            environment,
            string(&value, "sourceThreadId"),
            string(&value, "itemId")
        );
        let text = format!(
            "Source: {source}\nStatus: {}{}\n\nINPUT\n{}\n\nOUTPUT\n{}{}",
            string(&value, "status"),
            if flag(&value, "changed") {
                " · changed since listed revision"
            } else {
                ""
            },
            string(&value, "input"),
            string(&value, "output"),
            if flag(&value, "truncated") {
                "\n\nBounded native display; full source remains in T3."
            } else {
                ""
            }
        );
        self.detail(string(&value, "title"), text);
        self.workspace.inspected = Some((source, value));
        Ok(())
    }
    fn saved_launches(&mut self) -> Result<()> {
        let saved = self.state.snapshot();
        let mut choices = Vec::new();
        if let Some(launches) = saved["rustLaunchForms"].as_object() {
            for (key, draft) in launches {
                choices.push(Choice::new(
                    format!("Launch · {}", string(draft, "title")),
                    key.clone(),
                    Intent::Workspace(WorkspaceAction::RustLaunch {
                        key: key.clone(),
                        draft: draft.clone(),
                    }),
                ));
            }
        }
        if let Some(launches) = saved["launchDrafts"].as_object() {
            for (key, draft) in launches {
                choices.push(Choice::new(
                    format!("Saved launch · {}", string(draft, "title")),
                    key.clone(),
                    Intent::Workspace(WorkspaceAction::SavedLaunch {
                        key: key.clone(),
                        draft: draft.clone(),
                    }),
                ));
            }
        }
        if let Some(drafts) = saved["drafts"].as_object() {
            for (key, text) in drafts {
                if let Some(source) = ThreadIdentity::from_key(key)
                    .filter(|source| source.thread.starts_with("\0file-many/"))
                    && let Some(text) = text.as_str().filter(|text| !text.is_empty())
                {
                    choices.push(Choice::new(
                        "Unfiled task list",
                        format!(
                            "{} / {}",
                            source.environment,
                            source.thread.trim_start_matches('\0')
                        ),
                        Intent::Workspace(WorkspaceAction::SavedBatch {
                            key: key.clone(),
                            text: text.into(),
                        }),
                    ));
                }
            }
        }
        self.menu("Saved launch forms and task lists", "Imported forms keep their exact source. Opening restores editable text and requires a fresh native launch review; nothing is sent.", choices);
        Ok(())
    }
    fn restore_saved_launch(&mut self, key: String, draft: Value) -> Result<()> {
        ensure!(
            self.state.snapshot()["launchDrafts"][&key] == draft,
            "Saved launch changed; reopen saved forms"
        );
        let source =
            ThreadIdentity::from_key(&key).context("Saved launch has an invalid source")?;
        let project = string(&draft, "projectId");
        if source
            .thread
            .strip_prefix(&format!("project-launch/{project}/batch/"))
            .is_some_and(crate::state::is_batch_digest)
        {
            self.detail("Saved task draft", serde_json::to_string_pretty(&draft)?);
            return Ok(());
        }
        if source == ThreadIdentity::compact_launch() {
            self.workspace.legacy_launch = Some((source, draft));
            self.workspace.import_requested = true;
            return self.begin_new(NewPurpose::Launch);
        }
        let profile = self
            .environments
            .iter()
            .position(|env| env.environment_id == source.environment)
            .context("Original launch environment is unavailable; saved form remains untouched")?;
        self.workspace.legacy_launch = Some((source, draft));
        self.workspace.import_requested = true;
        if domain::valid_id(&project) {
            self.choose_project_result(
                profile,
                json!({"id": project, "title": project}),
                NewPurpose::Launch,
            )
        } else {
            self.choose_project(profile, NewPurpose::Launch)
        }
    }
    pub(super) fn imported_launch(&mut self, profile: usize, project: &Value) -> Option<Value> {
        let environment = &self.environments[profile].environment_id;
        let saved = self.state.snapshot();
        if self.workspace.legacy_launch.is_none() {
            let exact = ThreadIdentity::new(
                environment,
                format!("project-launch/{}", string(project, "id")),
            );
            self.workspace.legacy_launch = [exact, ThreadIdentity::compact_launch()]
                .into_iter()
                .find_map(|source| {
                    saved["launchDrafts"]
                        .get(source.key())
                        .map(|form| (source, form.clone()))
                });
        }
        let (source, form) = self.workspace.legacy_launch.as_ref()?;
        if (source.environment == *environment || *source == ThreadIdentity::compact_launch())
            && (string(form, "projectId").is_empty() || form["projectId"] == project["id"])
        {
            Some(form.clone())
        } else {
            None
        }
    }
    pub(super) fn take_import_request(&mut self) -> bool {
        std::mem::take(&mut self.workspace.import_requested)
    }
    pub(super) fn launch_form_key(&self, profile: usize, project: &Value) -> String {
        let env = &self.environments[profile];
        let canonical = json!([env.id, env.environment_id, string(project, "id")]).to_string();
        let native = json!([
            env.id,
            env.environment_id,
            string(project, "id"),
            "native-conversation"
        ])
        .to_string();
        let saved = self.state.snapshot();
        if saved["rustLaunchForms"][&canonical]["batchBinding"].is_object()
            || saved["rustLaunchForms"].get(&native).is_some()
        {
            native
        } else {
            canonical
        }
    }
    pub(super) fn restore_import_binding(&mut self, profile: usize, saved: &Value) {
        self.workspace.legacy_launch = None;
        let environment = &self.environments[profile].environment_id;
        if let Some(source) = saved["importedLaunchKey"]
            .as_str()
            .and_then(|key| ThreadIdentity::imported_launch(environment, key))
            && let Some(form) = self.state.snapshot()["launchDrafts"]
                .get(source.key())
                .filter(|form| digest(&form.to_string()) == string(saved, "importedLaunchDigest"))
        {
            self.workspace.legacy_launch = Some((source, form.clone()));
        }
    }
    pub(super) fn write_import_binding(&self, launch: &Launch, saved: &mut Value) {
        let environment = &self.environments[launch.profile].environment_id;
        if let Some((source, form)) = &self.workspace.legacy_launch
            && (source.environment == *environment || *source == ThreadIdentity::compact_launch())
            && (string(form, "projectId").is_empty() || form["projectId"] == launch.project["id"])
        {
            saved["importedLaunchKey"] = json!(source.legacy_key());
            saved["importedLaunchDigest"] = json!(digest(&form.to_string()));
        }
    }
    pub(super) fn bind_launch_submission(&self, launch: &Launch, fields: &mut Value) -> Result<()> {
        let form_key = launch.form_key.clone();
        let saved = self.state.snapshot();
        let form = saved["rustLaunchForms"]
            .get(&form_key)
            .context("Save this exact launch form before creating")?;
        fields["rustLaunchFormKey"] = json!(form_key);
        fields["rustLaunchFormDigest"] = json!(digest(&form.to_string()));
        for key in ["importedLaunchKey", "importedLaunchDigest"] {
            if let Some(value) = form.get(key) {
                fields[key] = value.clone();
            }
        }
        Ok(())
    }
    pub(super) fn batch_receipts(&mut self) -> Result<()> {
        let saved = self.state.snapshot();
        let mut receipts: Vec<_> = saved["batchReceipts"]
            .as_object()
            .into_iter()
            .flat_map(|m| m.values())
            .collect();
        receipts.sort_by_key(|receipt| std::cmp::Reverse(string(receipt, "createdAt")));
        let mut choices: Vec<_> = receipts
            .into_iter()
            .map(|receipt| {
                let items = array(receipt, "items");
                let acknowledged = items
                    .iter()
                    .filter(|item| item["state"] == "Acknowledged")
                    .count();
                Choice::new(
                    format!(
                        "{} · {acknowledged}/{} acknowledged",
                        string(receipt, "environmentId"),
                        items.len()
                    ),
                    string(receipt, "createdAt"),
                    Intent::Workspace(WorkspaceAction::BatchReceipt(string(receipt, "id"))),
                )
            })
            .collect();
        choices.push(Choice::new(
            "Saved launch forms and unfiled task lists",
            "Includes original imported drafts",
            Intent::Command("saved-launches".into()),
        ));
        self.menu("Task filing receipts", "Each item records its own native operation identity. Saved lists remain readable; new work uses native conversations.", choices);
        Ok(())
    }
    fn batch_receipt(&mut self, id: &str) -> Result<()> {
        let saved = self.state.snapshot();
        let receipt = saved["batchReceipts"]
            .get(id)
            .context("Receipt is unavailable")?;
        let original = string(receipt, "original");
        let mut choices = vec![Choice::new("Keep saved", "", Intent::Close)];
        let mut detail = format!(
            "Environment: {}\nReceipt: {id}\nCreated: {}\n\n",
            string(receipt, "environmentId"),
            string(receipt, "createdAt")
        );
        for (index, item) in array(receipt, "items").iter().enumerate() {
            let start = item["start"].as_u64().unwrap_or(0) as usize;
            let end = item["end"].as_u64().unwrap_or(0) as usize;
            let title = original.get(start..end).unwrap_or("").trim();
            detail.push_str(&format!(
                "{}. {} · {}\n   {} / {} / {}\n   Operation: {}\n\n",
                index + 1,
                string(item, "state"),
                title,
                string(item, "environmentId"),
                string(item, "projectId"),
                string(item, "threadId"),
                string(item, "operationId")
            ));
            if item["state"] == "Acknowledged"
                && let Some(profile) = self
                    .environments
                    .iter()
                    .position(|env| item["environmentId"] == env.environment_id)
            {
                choices.push(Choice::new(
                    format!("Open acknowledged task {}", index + 1),
                    title,
                    Intent::Open(profile, string(item, "threadId")),
                ));
            }
        }
        if array(receipt, "items")
            .iter()
            .any(|item| item["state"] == "Needs recovery")
        {
            choices.push(Choice::new(
                "Review unresolved operations",
                "Reconcile original IDs before continuing",
                Intent::Command("recover".into()),
            ));
        } else if array(receipt, "items")
            .iter()
            .any(|item| item["state"] == "Remaining draft")
        {
            choices.push(Choice::new(
                "View remaining draft",
                "Read the retained human list without filing tasks",
                Intent::Workspace(WorkspaceAction::ViewRemainingBatch(id.into())),
            ));
        }
        self.menu("Task receipt", "Native work and local draft status are shown independently. Acknowledged tasks are never automatically refiled.", choices);
        if let Some(dialog) = &mut self.dialog {
            dialog.detail = detail;
        }
        Ok(())
    }
    fn view_remaining_batch(&mut self, id: &str) -> Result<()> {
        let saved = self.state.snapshot();
        let receipt = saved["batchReceipts"]
            .get(id)
            .context("Receipt is unavailable")?;
        let environment = string(receipt, "environmentId");
        let source = string(receipt, "source");
        let remaining = self.state.draft(&environment, &source);
        self.detail(
            "Remaining task draft",
            format!("Environment: {environment}\nSource: {source}\nReceipt: {id}\n\n{remaining}"),
        );
        Ok(())
    }
    pub(super) fn preserve_workspace_position(&mut self) -> Result<()> {
        self.save_reading_position()?;
        self.save_review_position()
    }
    pub(super) fn capture_detail(&mut self, title: &str, text: &str) {
        self.workspace.last_detail = Some((title.to_owned(), text.to_owned()));
        self.workspace.review = None;
    }
    pub(super) fn save_reading_position(&self) -> Result<()> {
        if self.is_read_only_pane() {
            return Ok(());
        }
        let Some(active) = &self.active else {
            return Ok(());
        };
        let Some(snapshot) = active.projection.snapshot() else {
            return Ok(());
        };
        let source = ViewSource::active(self)?;
        let offset = if self.follow {
            self.transcript_layout.max
        } else {
            self.transcript_scroll
        };
        let Some((display_key, inner)) = self.transcript_layout.item_at(offset) else {
            return Ok(());
        };
        let prefix = source.display_key("");
        let Some(key) = display_key.strip_prefix(&prefix) else {
            return Ok(());
        };
        let Some(row) = snapshot.items.iter().find(|row| row.key == key) else {
            return Ok(());
        };
        let identity = json!([
            self.environments[active.profile].id,
            source.environment,
            source.thread
        ])
        .to_string();
        let position = json!({"rowKey": key, "digest": digest(&row.text), "offset": inner.min(1_000_000), "width": self.transcript_layout.width, "follow": self.follow});
        if self.state.snapshot()["rustReadingPositions"][&identity] == position {
            return Ok(());
        }
        self.state.update(|value| {
            if !value["rustReadingPositions"].is_object() {
                value["rustReadingPositions"] = json!({});
            }
            let positions = value["rustReadingPositions"].as_object_mut().unwrap();
            if !positions.contains_key(&identity)
                && positions.len() >= 64
                && let Some(old) = positions.keys().next().cloned()
            {
                positions.remove(&old);
            }
            positions.insert(identity, position);
            Ok(())
        })
    }
    pub(super) fn restore_reading_position_if_ready(&mut self) {
        let Some(active) = &self.active else { return };
        if active.navigation.is_some()
            || self.workspace.restored_generation == Some(active.generation)
        {
            return;
        }
        let Some(snapshot) = active.projection.snapshot() else {
            return;
        };
        self.workspace.restored_generation = Some(active.generation);
        let Ok(source) = ViewSource::active(self) else {
            return;
        };
        let key = json!([
            self.environments[active.profile].id,
            source.environment,
            source.thread
        ])
        .to_string();
        let saved = self.state.snapshot()["rustReadingPositions"][key].clone();
        if saved.is_null() || flag(&saved, "follow") {
            return;
        }
        let row_key = string(&saved, "rowKey");
        if let Some(row) = snapshot
            .items
            .iter()
            .find(|r| r.key == row_key && digest(&r.text) == string(&saved, "digest"))
        {
            let offset = if saved["width"].as_u64() == Some(u64::from(self.transcript_layout.width))
            {
                saved["offset"].as_u64().unwrap_or(0).min(1_000_000) as usize
            } else {
                0
            };
            self.workspace.pending_jump =
                Some((source, row.key.clone(), digest(&row.text), offset));
        }
    }
    pub(super) fn save_review_position(&self) -> Result<()> {
        if self.is_read_only_pane() {
            return Ok(());
        }
        let Some(context) = &self.workspace.review else {
            return Ok(());
        };
        let Some(dialog) = &self.dialog else {
            return Ok(());
        };
        if !matches!(dialog.kind, DialogKind::Detail)
            || digest(&dialog.detail) != context.detail_digest
        {
            return Ok(());
        }
        let mut position = context.source.clone();
        position["digest"] = json!(context.digest);
        position["offset"] = json!(dialog.scroll.min(1_000_000));
        if array(&self.state.snapshot(), "reviewPositions").contains(&position) {
            return Ok(());
        }
        self.state.update(|value| {
            let mut positions = array(value, "reviewPositions").to_vec();
            positions.retain(|old| !source_matches(old, &position));
            positions.push(position);
            if positions.len() > 64 {
                positions.remove(0);
            }
            value["reviewPositions"] = json!(positions);
            Ok(())
        })
    }
    pub(super) fn workspace_order(&mut self) {
        self.visible.retain(|(index, _)| {
            let thread = &self.threads[*index];
            let env = &self.environments[thread.profile];
            self.workspace.project_scope.as_ref().is_none_or(|scope| {
                scope["profileId"] == env.id
                    && scope["environmentId"] == env.environment_id
                    && scope["projectId"] == thread.project_id
            })
        });
        let present: HashSet<_> = self
            .visible
            .iter()
            .map(|(index, _)| {
                (
                    self.threads[*index].profile,
                    self.threads[*index].id.as_str(),
                )
            })
            .collect();
        let by_id: HashMap<_, _> = self
            .threads
            .iter()
            .map(|thread| ((thread.profile, thread.id.as_str()), thread))
            .collect();
        for (index, depth) in &mut self.visible {
            let mut thread = &self.threads[*index];
            let mut seen = HashSet::new();
            *depth = 0;
            while thread.kind() == "subagent" {
                let Some(parent) = thread
                    .parent()
                    .filter(|parent| present.contains(&(thread.profile, *parent)))
                else {
                    break;
                };
                if !seen.insert((thread.profile, parent)) {
                    *depth = 0;
                    break;
                }
                let Some(next) = by_id.get(&(thread.profile, parent)) else {
                    break;
                };
                *depth = (*depth + 1).min(12);
                thread = next;
            }
        }
        self.completed_count = 0;
        if self.lane == "Open" {
            let mut sections = std::mem::take(&mut self.visible);
            self.completed_count = sections
                .iter()
                .filter(|(index, _)| self.open_section(&self.threads[*index]) == "Completed")
                .count();
            sections.sort_by_key(
                |(index, _)| match self.open_section(&self.threads[*index]) {
                    "Unread" => 0,
                    _ => 2,
                },
            );
            sections.retain(|(index, _)| {
                !self.completed_collapsed || self.open_section(&self.threads[*index]) != "Completed"
            });
            for (_, depth) in &mut sections {
                *depth = 0;
            }
            self.visible = sections;
        }
    }
    pub(super) fn workspace_expansion(&self) -> Option<HashSet<String>> {
        (self.lane == "Open" || self.workspace.project_scope.is_some())
            .then(|| self.threads.iter().map(Thread::key).collect())
    }
    pub(super) fn workspace_scope_label(&self) -> String {
        if let Some(scope) = &self.workspace.project_scope {
            format!(
                "{} / {}",
                string(scope, "environmentId"),
                string(scope, "projectId")
            )
        } else {
            self.scope
                .map(|profile| self.environments[profile].label.clone())
                .unwrap_or_else(|| "All sources".into())
        }
    }
}

fn fenced_blocks(text: &str) -> Vec<(String, String)> {
    let mut blocks = Vec::new();
    let mut open: Option<(char, usize, String, String)> = None;
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\r', '\n']);
        let trimmed = body.trim_start_matches(' ');
        let indent = body.len() - trimmed.len();
        if let Some((marker, count, _, content)) = &mut open {
            if indent <= 3
                && trimmed.chars().take_while(|c| c == marker).count() >= *count
                && trimmed.trim_start_matches(*marker).trim().is_empty()
            {
                let (_, _, language, content) = open.take().unwrap();
                blocks.push((language, content));
                if blocks.len() == 32 {
                    break;
                }
            } else {
                content.push_str(line);
            }
        } else if indent <= 3
            && let Some(marker @ ('`' | '~')) = trimmed.chars().next()
        {
            let count = trimmed.chars().take_while(|c| *c == marker).count();
            if count >= 3 {
                let language = trimmed[count..].trim();
                open = Some((
                    marker,
                    count,
                    if language.is_empty() {
                        "text".into()
                    } else {
                        language.into()
                    },
                    String::new(),
                ));
            }
        }
    }
    blocks
}

fn review_digest(review: &Value) -> Option<String> {
    if flag(review, "diffTruncated") || !string(review, "unavailable").is_empty() {
        return None;
    }
    let sources = array(review, "sources");
    if sources.is_empty() {
        return None;
    }
    #[derive(serde::Serialize)]
    struct SourceHash<'a> {
        #[serde(rename = "Kind")]
        kind: &'a str,
        #[serde(rename = "Hash")]
        hash: &'a str,
    }
    let mut hashes = Vec::new();
    for source in sources {
        if flag(source, "truncated") {
            return None;
        }
        let kind = source["kind"].as_str()?;
        let hash = source["hash"].as_str()?;
        if hash.is_empty() {
            return None;
        }
        hashes.push(SourceHash { kind, hash });
    }
    Some(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&hashes).ok()?)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn code_copy_preserves_exact_complete_fences() {
        let text = "intro\n````rust\na\n```\nb\n````\n~~~sh\necho hi\n~~~\n```incomplete\nno";
        assert_eq!(
            fenced_blocks(text),
            vec![
                ("rust".into(), "a\n```\nb\n".into()),
                ("sh".into(), "echo hi\n".into())
            ]
        );
    }
    #[test]
    fn review_hash_matches_original_serialization_and_rejects_clipping() {
        let mut review = json!({"sources":[{"kind":"working","hash":"abc"},{"kind":"staged","hash":"def"}],"diffTruncated":false});
        assert_eq!(
            review_digest(&review),
            Some(digest(
                r#"[{"Kind":"working","Hash":"abc"},{"Kind":"staged","Hash":"def"}]"#
            ))
        );
        review["sources"][0]["truncated"] = json!(true);
        assert!(review_digest(&review).is_none());
    }
}
