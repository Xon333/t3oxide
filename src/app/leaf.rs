//! Optional local reviews. The job manifest names its source before Leaf opens.
use super::*;
use crate::{config::read_bounded, github_queue::valid_pr_url, scratchpad::private_directory};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Source {
    environment: String,
    thread: String,
    item: String,
    revision: String,
}

#[derive(Clone, Debug)]
pub(crate) enum ReviewAction {
    Browser(String),
    InspectPr(String),
    ReviewPr(Source, String),
    Fetch(Source),
    Snapshot(Source, Arc<str>),
    Insert(PathBuf, Manifest, String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Pr,
    Patch,
    Plan,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Manifest {
    source: Source,
    kind: Kind,
    digest: String,
}

#[derive(Deserialize)]
#[serde(tag = "outcome", rename_all = "lowercase")]
enum Outcome {
    Closed,
    Sent { verdict: Verdict, text: String },
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Verdict {
    Approve,
    ApproveWithNotes,
    RequestChanges,
}

impl Verdict {
    fn label(&self) -> &'static str {
        match self {
            Self::Approve => "Approved",
            Self::ApproveWithNotes => "Approved with notes",
            Self::RequestChanges => "Changes requested",
        }
    }
}

pub(super) fn path_arg(path: &Path) -> Result<String> {
    Ok(path
        .to_str()
        .context("Leaf paths must be UTF-8")?
        .to_owned())
}

fn job_root(state: &Path, identity: &ThreadIdentity) -> Result<PathBuf> {
    let dir = std::path::absolute(state)?.with_added_extension("reviews");
    Ok(dir.join(workspace::digest(&identity.key())))
}

fn review_args(dir: &Path, kind: Kind, content: &str) -> Result<Vec<String>> {
    let command = if matches!(kind, Kind::Plan) {
        "plan"
    } else {
        "review"
    };
    let mut args = vec![
        command.into(),
        "--result".into(),
        path_arg(&dir.join("result.json"))?,
    ];
    match kind {
        Kind::Pr => {
            ensure!(valid_pr_url(content), "Invalid GitHub PR");
            args.push(content.into());
        }
        Kind::Plan | Kind::Patch => {
            let path = if matches!(kind, Kind::Plan) {
                dir.join("plan.md")
            } else {
                args.push("--patch".into());
                dir.join("change.patch")
            };
            fs::write(&path, content)?;
            args.push(path_arg(&path)?);
        }
    }
    Ok(args)
}

fn load_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    ensure!(
        path.symlink_metadata()?.is_file(),
        "Expected a regular review file"
    );
    Ok(serde_json::from_slice(&read_bounded(
        path,
        MAX_DRAFT_BYTES * 6 + 8192,
    )?)?)
}

fn append_review(draft: &str, text: &str) -> Result<String> {
    ensure!(!text.trim().is_empty(), "Leaf returned an empty review");
    let separator = if draft.is_empty() { "" } else { "\n\n" };
    let next = format!("{draft}{separator}{text}");
    ensure!(
        next.len() <= MAX_DRAFT_BYTES && next.split('\n').count() <= MAX_EDITOR_LINES,
        "The draft and review exceed the editor limit. The review is still saved."
    );
    Ok(next)
}

impl App {
    fn review_source(&self, item: String, revision: String) -> Option<Source> {
        let identity = self.draft_key()?;
        self.draft_lease.as_ref()?;
        Some(Source {
            environment: identity.environment,
            thread: identity.thread,
            item,
            revision,
        })
    }

    fn verify_review_source(&self, source: &Source) -> Result<ThreadIdentity> {
        let key = self.draft_key().context("Open the original conversation")?;
        ensure!(
            self.draft_lease.is_some()
                && key.environment == source.environment
                && key.thread == source.thread,
            "Open the writable pane for the original conversation"
        );
        Ok(key)
    }

    pub(super) fn launch_leaf(
        &mut self,
        args: Vec<String>,
        review: Option<(ThreadIdentity, PathBuf)>,
    ) -> Result<()> {
        let program = self
            .leaf
            .as_deref()
            .context("Optional Leaf executable not found")?;
        let command = rex::LeafCommand::new(program, args);
        if rex::is_available() {
            let tx = self.tx.clone();
            self.rex_pool.submit(move || {
                let event = match (command.open_in_rex(review.is_some()), review) {
                    (Ok(Some(waiter)), Some((key, path))) => {
                        Background::LeafWaiting(key, path, waiter)
                    }
                    (Ok(_), _) => Background::RexOpened(Ok(())),
                    (Err(error), _) => Background::RexOpened(Err(error.to_string())),
                };
                let _ = tx.send(event);
            })?;
        } else {
            self.preserve_open_form()?;
            self.flush_draft()?;
            self.foreground_leaf = Some(command);
            if let Some((key, path)) = review {
                self.leaf_watch.push((key, path, None));
                self.next_leaf_check = Instant::now();
            }
        }
        Ok(())
    }

    fn launch_review(&mut self, source: Source, kind: Kind, content: &str) -> Result<()> {
        ensure!(self.leaf.is_some(), "Optional Leaf executable not found");
        let key = self.verify_review_source(&source)?;
        let root = job_root(self.state.path(), &key)?;
        private_directory(root.parent().context("Missing review directory")?)?;
        private_directory(&root)?;
        let dir = root.join(uuid::Uuid::new_v4().to_string());
        private_directory(&dir)?;
        let manifest = Manifest {
            source,
            kind,
            digest: workspace::digest(content),
        };
        fs::write(dir.join("source.json"), serde_json::to_vec(&manifest)?)?;
        let args = review_args(&dir, kind, content)?;
        self.launch_leaf(args, Some((key, dir.join("result.json"))))?;
        self.notice = "Use Leaf review returns to insert the verdict into this draft".into();
        Ok(())
    }

    pub(super) fn launch_review_item(&mut self, source: Source, value: Value) -> Result<()> {
        ensure!(
            value["threadId"] == source.thread
                && value["itemId"] == source.item
                && value["revision"] == source.revision,
            "Review item changed"
        );
        let kind = match value["kind"].as_str() {
            Some("plan") => Kind::Plan,
            Some("patch") => Kind::Patch,
            _ => bail!("Unknown review item"),
        };
        self.launch_review(
            source,
            kind,
            value["content"]
                .as_str()
                .filter(|s| !s.is_empty())
                .context("Missing complete review content")?,
        )
    }

    pub(super) fn leaf_action(&mut self, action: ReviewAction) -> Result<()> {
        match action {
            ReviewAction::Browser(url) => {
                let tx = self.tx.clone();
                self.rex_pool.submit(move || {
                    let result = rex::open_github(&url).map_err(|e| e.to_string());
                    let _ = tx.send(Background::RexOpened(result));
                })
            }
            ReviewAction::InspectPr(url) => {
                ensure!(valid_pr_url(&url), "Invalid GitHub PR");
                self.launch_leaf(vec!["pr".into(), url], None)
            }
            ReviewAction::ReviewPr(source, url) => self.launch_review(source, Kind::Pr, &url),
            ReviewAction::Fetch(source) => {
                self.verify_review_source(&source)?;
                self.read(
                    "review-item",
                    json!({"threadId":source.thread, "itemId":source.item,
                    "revision":source.revision}),
                    ReadKind::ReviewItem(source),
                )
            }
            ReviewAction::Snapshot(source, patch) => {
                self.launch_review(source, Kind::Patch, &patch)
            }
            ReviewAction::Insert(dir, expected, digest) => {
                let identity = self.verify_review_source(&expected.source)?;
                ensure!(
                    dir.parent() == Some(job_root(self.state.path(), &identity)?.as_path()),
                    "Review directory changed"
                );
                let manifest: Manifest = load_json(&dir.join("source.json"))?;
                ensure!(manifest == expected, "Review source changed");
                let result = dir.join("result.json");
                let Outcome::Sent { text, .. } = load_json(&result)? else {
                    bail!("Leaf closed without sending a review");
                };
                ensure!(
                    workspace::digest(&text) == digest,
                    "Review changed. Open the return again."
                );
                self.flush_draft()?;
                let next = append_review(self.text(), &text)?;
                let job = dir
                    .file_name()
                    .and_then(|name| name.to_str())
                    .context("Missing review ID")?;
                let key = identity.key();
                // Block autosave and send acknowledgements until they can see the new draft.
                let mut cache = self.draft_cache.lock().unwrap();
                // Commit the append and its ID together. A failed archive or a crash cannot
                // offer a second append of the same result after a restart.
                self.state.update(|state| {
                    ensure!(
                        state["drafts"][&key].as_str().unwrap_or("") == self.text(),
                        "Draft changed. Open the return again."
                    );
                    let receipts = state
                        .as_object_mut()
                        .context("Invalid client state")?
                        .entry("leafDraftInserts")
                        .or_insert_with(|| json!({}))
                        .as_object_mut()
                        .context("Invalid Leaf insert receipts")?;
                    ensure!(!receipts.contains_key(job), "Review was already inserted");
                    receipts.insert(job.into(), json!(true));
                    state["drafts"][&key] = json!(&next);
                    Ok(())
                })?;
                self.draft_version = self
                    .draft_version
                    .max(cache.get(&identity).map_or(0, |(version, _)| *version))
                    .saturating_add(1);
                cache.insert(identity, (self.draft_version, next.clone()));
                self.composer = next;
                drop(cache);
                fs::rename(result, dir.join("inserted.json"))?;
                fs::File::open(&dir)?.sync_all()?;
                self.state.update(|state| {
                    if let Some(receipts) = state["leafDraftInserts"].as_object_mut() {
                        receipts.remove(job);
                    }
                    Ok(())
                })?;
                self.notice = "Review inserted into the draft".into();
                Ok(())
            }
        }
    }

    pub(super) fn pr_choices(&self, url: &str, source: Option<Source>) -> Vec<Choice> {
        if !valid_pr_url(url) {
            return vec![];
        }
        let choice = |name, action| Choice::new(name, url, Intent::Leaf(action));
        let mut choices = vec![choice("Open on GitHub", ReviewAction::Browser(url.into()))];
        if self.leaf.is_some() {
            choices.push(choice(
                "Inspect PR in Leaf",
                ReviewAction::InspectPr(url.into()),
            ));
            if let Some(source) = source {
                choices.push(choice(
                    "Review PR in Leaf",
                    ReviewAction::ReviewPr(source, url.into()),
                ));
            }
        }
        choices
    }

    pub(super) fn pr_detail(&mut self, title: String, text: String, url: &str) {
        let choices = self.pr_choices(url, None);
        self.detail(title, text);
        self.detail_choices(choices);
    }

    pub(super) fn detail_choices(&mut self, choices: Vec<Choice>) {
        if !choices.is_empty()
            && let Some(dialog) = &mut self.dialog
        {
            dialog.choices = choices;
            dialog.footer = "↑↓ choose · Enter open · Esc close".into();
        }
    }

    pub(super) fn workspace_review_choices(&self, value: &Value) -> Vec<Choice> {
        let revision = string(value, "revision");
        let source = self.review_source("workspace-diff".into(), revision.clone());
        let mut choices = vec![];
        if self.leaf.is_some()
            && let Some(source) = source
            && value["unavailable"].as_str().is_none_or(str::is_empty)
        {
            for patch in array(value, "sources") {
                if patch["completePatch"] != true || patch["truncated"] != false {
                    continue;
                }
                let (kind, label) = match patch["kind"].as_str() {
                    Some("working-tree") => ("working-tree", "Review working tree in Leaf"),
                    Some("branch-range") => ("branch-range", "Review branch range in Leaf"),
                    _ => continue,
                };
                if let Some(diff) = patch["diff"].as_str().filter(|s| !s.trim().is_empty()) {
                    let mut source = source.clone();
                    source.item = format!("workspace-diff/{kind}");
                    choices.push(Choice::new(
                        label,
                        "",
                        Intent::Leaf(ReviewAction::Snapshot(source, Arc::from(diff))),
                    ));
                }
            }
        }
        for pr in array(value, "pullRequests") {
            if let Some(url) = pr["url"].as_str() {
                choices
                    .extend(self.pr_choices(url, self.review_source(url.into(), revision.clone())));
            }
        }
        choices
    }

    pub(super) fn linked_pr(&mut self, key: &str, url: &str) -> Result<()> {
        let source = workspace::ViewSource::active(self)?;
        ensure!(source.display_key(url) == key, "Conversation changed");
        let active = self.active.as_ref().context("Conversation closed")?;
        let snapshot = active
            .projection
            .snapshot()
            .context("Conversation unavailable")?;
        let pr = array(&snapshot.metadata, "pullRequests")
            .iter()
            .find(|pr| pr["url"] == url)
            .context("Pull request is no longer linked")?;
        let choices = self.pr_choices(
            url,
            self.review_source(url.into(), workspace::digest(&pr.to_string())),
        );
        self.menu("Pull request", url, choices);
        Ok(())
    }

    pub(super) fn transcript_review(&mut self, key: &str) -> Result<()> {
        let active = self.active.as_ref().context("Conversation closed")?;
        let row = self.displayed_row(key)?;
        let revision = row.extra.get("reviewRevision").and_then(Value::as_str);
        let source = if row.source_thread_id == active.thread {
            self.review_source(
                row.item_id.clone(),
                revision.map_or_else(|| workspace::digest(&row.text), str::to_owned),
            )
        } else {
            None
        };
        let mut choices: Vec<_> = transcript::pr_urls(&row)
            .flat_map(|url| self.pr_choices(url, source.clone()))
            .collect();
        if let Some(source) = source
            && revision.is_some()
            && self.leaf.is_some()
        {
            let fetch = ReviewAction::Fetch(source);
            if choices.is_empty() {
                return self.leaf_action(fetch);
            }
            choices.push(Choice::new(
                "Review exact patch in Leaf",
                "",
                Intent::Leaf(fetch),
            ));
        }
        self.menu("Pull request", "", choices);
        Ok(())
    }

    fn returned_reviews(&self) -> Result<Vec<Choice>> {
        let key = self.draft_key().context("Open the original conversation")?;
        let root = job_root(self.state.path(), &key)?;
        if !root.try_exists()? {
            return Ok(vec![]);
        }
        private_directory(root.parent().context("Missing review directory")?)?;
        private_directory(&root)?;
        let mut choices = vec![];
        let saved = self.state.snapshot();
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            if !entry.file_type()?.is_dir()
                || saved["leafDraftInserts"]
                    .get(entry.file_name().to_string_lossy().as_ref())
                    .is_some()
            {
                continue;
            }
            let dir = entry.path();
            let result = dir.join("result.json");
            if !result.try_exists()? {
                continue;
            }
            // One invalid or oversized job must not hide another valid return.
            match self.return_choice(dir) {
                Ok(Some(choice)) => choices.push(choice),
                Ok(None) => (),
                Err(error) => choices.push(Choice::new(
                    "Unreadable Leaf return",
                    error.to_string(),
                    Intent::Close,
                )),
            }
        }
        Ok(choices)
    }

    fn return_choice(&self, dir: PathBuf) -> Result<Option<Choice>> {
        let manifest: Manifest = load_json(&dir.join("source.json"))?;
        self.verify_review_source(&manifest.source)?;
        let Outcome::Sent { verdict, text } = load_json(&dir.join("result.json"))? else {
            return Ok(None);
        };
        Ok(Some(Choice::new(
            "Insert review into draft",
            format!(
                "{} · {} · {}",
                verdict.label(),
                manifest.source.item,
                manifest.digest.chars().take(12).collect::<String>()
            ),
            Intent::Leaf(ReviewAction::Insert(
                dir,
                manifest,
                workspace::digest(&text),
            )),
        )))
    }

    pub(super) fn leaf_returns(&mut self) -> Result<()> {
        let choices = self.returned_reviews()?;
        let prompt = if choices.is_empty() {
            "No returned Leaf reviews for this conversation"
        } else {
            "Append to the current draft"
        };
        self.menu("Leaf review returns", prompt, choices);
        Ok(())
    }

    /// Only wake while a launched review can return. Saved results can also be opened after restart.
    pub(super) fn check_leaf_returns(&mut self) -> Result<Option<Duration>> {
        let now = Instant::now();
        // A native read can schedule the foreground command earlier in this same frame.
        if self.foreground_leaf.is_some() || self.leaf_watch.is_empty() {
            return Ok(None);
        }
        if now < self.next_leaf_check {
            return Ok(Some(self.next_leaf_check - now));
        }
        self.next_leaf_check = now + Duration::from_secs(1);
        let key = self.draft_key();
        let can_offer = self.dialog.is_none() && self.draft_lease.is_some();
        let mut returned = Vec::new();
        let mut failure = None;
        self.leaf_watch.retain_mut(|(source, path, waiter)| {
            if let Some(child) = waiter {
                match child.try_wait() {
                    Ok(None) => return true,
                    Ok(Some(code)) if code != 0 && !path.is_file() => {
                        failure = Some(if code == -1 {
                            anyhow::anyhow!("Leaf exited without an exit code")
                        } else {
                            anyhow::anyhow!("Leaf exited with exit status: {code}")
                        });
                    }
                    Ok(Some(_)) => (),
                    Err(error) => failure = Some(error),
                }
                *waiter = None;
            }
            if !path.is_file() {
                return false;
            }
            if !can_offer || key.as_ref() != Some(source) {
                return true;
            }
            if let Some(dir) = path.parent() {
                returned.push(dir.to_owned());
            }
            false
        });
        if let Some(error) = failure {
            self.error(error);
        }
        let mut choices = Vec::new();
        for dir in returned {
            match self.return_choice(dir) {
                Ok(Some(choice)) => choices.push(choice),
                Ok(None) => (),
                Err(error) => self.error(error),
            }
        }
        if !choices.is_empty() {
            choices.insert(0, Choice::new("Keep for later", "", Intent::Close));
            self.menu(
                "Leaf review returns",
                "Append to the current draft",
                choices,
            );
        }
        // Completed jobs for other drafts wait for navigation, which already wakes SLT.
        Ok(self
            .leaf_watch
            .iter()
            .any(|(_, _, waiter)| waiter.is_some())
            .then_some(Duration::from_secs(1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_review_argv_keeps_paths_and_snapshots_literal() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("space ; $(ignored)");
        private_directory(&dir).unwrap();
        let result = path_arg(&dir.join("result.json")).unwrap();
        let url = "https://github.com/acme/repo/pull/42";
        assert_eq!(
            review_args(&dir, Kind::Pr, url).unwrap(),
            ["review", "--result", &result, url]
        );
        assert!(review_args(&dir, Kind::Pr, "https://github.com/acme/repo/pull/42;test").is_err());
        let patch = "diff --git a/a b/a\n+$(literal)\n";
        let snapshot = path_arg(&dir.join("change.patch")).unwrap();
        assert_eq!(
            review_args(&dir, Kind::Patch, patch).unwrap(),
            ["review", "--result", &result, "--patch", &snapshot]
        );
        assert_eq!(fs::read_to_string(snapshot).unwrap(), patch);
        let plan = "Exact plan\n\nLast line\n";
        let snapshot = path_arg(&dir.join("plan.md")).unwrap();
        assert_eq!(
            review_args(&dir, Kind::Plan, plan).unwrap(),
            ["plan", "--result", &result, &snapshot]
        );
        assert_eq!(fs::read_to_string(snapshot).unwrap(), plan);
    }

    #[test]
    fn only_sent_results_offer_bounded_draft_text() {
        let parse = |s: &str| serde_json::from_str::<Outcome>(s);
        assert!(matches!(
            parse(r#"{"outcome":"closed"}"#),
            Ok(Outcome::Closed)
        ));
        assert!(parse(r#"{"outcome":"sent","verdict":"unknown","text":"ok"}"#).is_err());
        let Ok(Outcome::Sent { text, .. }) =
            parse(r#"{"outcome":"sent","verdict":"approve","text":"ok"}"#)
        else {
            panic!("missing sent result");
        };
        assert_eq!(
            append_review(" draft \n", &text).unwrap(),
            " draft \n\n\nok"
        );
        assert_eq!(append_review("", &text).unwrap(), "ok");
        assert!(append_review(&"x".repeat(MAX_DRAFT_BYTES), &text).is_err());
        assert!(append_review("", &"\nx".repeat(MAX_EDITOR_LINES)).is_err());
    }
}
