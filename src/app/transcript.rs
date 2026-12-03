//! Build display rows from the exact attached projection.
use super::*;
use crate::{
    projection::{Row, Snapshot},
    reports::LinkContext,
};
use std::borrow::Cow;

impl App {
    pub(super) fn report_links(
        &self,
        profile: usize,
        snapshot: &Snapshot,
        source_thread: &str,
    ) -> LinkContext {
        LinkContext {
            environment: Arc::from(self.environments[profile].environment_id.as_str()),
            directory: source_directory(snapshot, source_thread, &self.hosts[profile].projects)
                .map(Arc::from),
            web_urls: self.report_web_urls.clone(),
        }
    }

    pub(super) fn thread_context(&self) -> Vec<ui::ContextItem> {
        use crate::slt_ui::Action;
        let mut items = Vec::new();
        let Some((active, snapshot)) = self
            .active
            .as_ref()
            .and_then(|a| Some((a, a.projection.snapshot()?)))
        else {
            return items;
        };
        let attached_key = |key: &str| {
            workspace::transcript_key(active.profile, &active.thread, active.generation, key)
        };
        if snapshot.is_live() {
            for offer in array(&snapshot.metadata, "requests") {
                let Some(id) = offer["id"].as_str().filter(|id| domain::valid_id(id)) else {
                    continue;
                };
                items.push(ui::ContextItem {
                    heading: "Pending request",
                    summary: request_preview(offer)
                        .or_else(|| offer["kind"].as_str())
                        .unwrap_or("Request")
                        .chars()
                        .take(240)
                        .collect(),
                    actions: if offer["supported"] == true {
                        vec![("Review", Action::ReviewRequest(id.to_owned()))]
                    } else {
                        vec![]
                    },
                });
            }
        }
        let row_item = |heading, row: &Row| {
            let key = attached_key(&row.key);
            let summary = row
                .extra
                .get("card")
                .and_then(|card| card["summary"].as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| row.text.trim().lines().next().unwrap_or_default());
            let mut actions = vec![(
                "Open item",
                Action::TranscriptItem(key.clone(), workspace::digest(&row.text)),
            )];
            if let Some(label) = review_label(row, &active.thread, self.leaf.is_some()) {
                actions.push((label, Action::TranscriptReview(key)));
            }
            ui::ContextItem {
                heading,
                summary: summary.chars().take(240).collect(),
                actions,
            }
        };
        let context = context_rows(snapshot);
        let latest = |kinds: &[&str]| {
            if snapshot.metadata.get("contextRows").is_some() {
                let row = context
                    .iter()
                    .find(|row| kinds.contains(&row.kind.as_str()))?;
                Some(
                    snapshot
                        .items
                        .iter()
                        .find(|loaded| loaded.key == row.key)
                        .unwrap_or(row),
                )
            } else {
                snapshot.items.iter().rev().find(|row| {
                    row.source_thread_id == active.thread && kinds.contains(&row.kind.as_str())
                })
            }
        };
        let summary_item = |heading, field: &str| {
            snapshot.metadata[field]
                .as_str()
                .map(|text| ui::ContextItem {
                    heading,
                    summary: text.chars().take(240).collect(),
                    actions: vec![],
                })
        };
        if let Some(plan) = latest(&["proposed_plan"]) {
            items.push(row_item("Proposed plan", plan));
        } else if let Some(item) = summary_item("Proposed plan", "planSummary") {
            items.push(item);
        }
        for pr in array(&snapshot.metadata, "pullRequests") {
            let Some(url) = pr["url"]
                .as_str()
                .filter(|url| crate::github_queue::valid_pr_url(url))
            else {
                continue;
            };
            let mut summary = format!("#{} {}", pr["number"], string(pr, "title"));
            if let Some(ci) = pr["checksState"].as_str() {
                summary.push_str(&format!(" · CI {ci}"));
            }
            let action = snapshot
                .items
                .iter()
                .rev()
                .find(|row| {
                    row.source_thread_id == active.thread && pr_urls(row).any(|link| link == url)
                })
                .map_or_else(
                    || Action::LinkedPr(attached_key(url), url.to_owned()),
                    |row| Action::TranscriptReview(attached_key(&row.key)),
                );
            items.push(ui::ContextItem {
                heading: "Linked PR",
                summary,
                actions: vec![("PR actions", action)],
            });
        }
        if let Some(change) = latest(&["checkpoint", "file_change"]) {
            items.push(row_item("Checkpoint / files", change));
        } else if let Some(item) = summary_item("Checkpoint / files", "fileSummary") {
            items.push(item);
        }
        items
    }

    pub(super) fn displayed_row(&self, key: &str) -> Result<Cow<'_, Row>> {
        let active = self.active.as_ref().context("Conversation closed")?;
        let source = workspace::ViewSource::active(self)?;
        let snapshot = active
            .projection
            .snapshot()
            .context("Conversation unavailable")?;
        snapshot
            .items
            .iter()
            .find(|r| source.display_key(&r.key) == key)
            .map(Cow::Borrowed)
            .or_else(|| {
                context_rows(snapshot)
                    .into_iter()
                    .find(|r| source.display_key(&r.key) == key)
                    .map(Cow::Owned)
            })
            .context("Select the current item again")
    }

    pub(super) fn open_transcript_item(&mut self, display_key: &str, digest: String) -> Result<()> {
        let source = workspace::ViewSource::active(self)?;
        match self.displayed_row(display_key)? {
            Cow::Borrowed(row) => {
                self.workspace_dispatch(workspace::WorkspaceAction::Row {
                    source,
                    key: row.key.clone(),
                    digest,
                })?;
            }
            Cow::Owned(row) => {
                ensure!(workspace::digest(&row.text) == digest, "Item changed");
                self.detail(
                    row.kind,
                    if row.truncated {
                        format!("{}\n…", row.text)
                    } else {
                        row.text
                    },
                );
            }
        }
        Ok(())
    }

    pub(super) fn transcript_messages(&mut self) -> Arc<[ui::MessageView]> {
        let Some((active, snapshot)) = self.active.as_ref().and_then(|active| {
            active
                .projection
                .snapshot()
                .map(|snapshot| (active, snapshot))
        }) else {
            self.transcript_revision = None;
            self.transcript_messages = Arc::default();
            self.thread_context = Arc::default();
            return self.transcript_messages.clone();
        };
        let generation = active.generation;
        let epoch = active.projection.epoch();
        let directory = source_directory(
            snapshot,
            &active.thread,
            &self.hosts[active.profile].projects,
        );
        if self.transcript_revision.as_ref().is_some_and(
            |(cached_generation, cached_epoch, cached_directory)| {
                (
                    *cached_generation,
                    *cached_epoch,
                    cached_directory.as_deref(),
                ) == (generation, epoch, directory)
            },
        ) {
            return self.transcript_messages.clone();
        }
        let attached = self.report_links(active.profile, snapshot, &active.thread);
        let links = |source_thread: &str| LinkContext {
            directory: if source_thread == active.thread {
                attached.directory.clone()
            } else {
                None
            },
            ..attached.clone()
        };
        let previous: HashMap<_, _> = self
            .transcript_messages
            .iter()
            .map(|item| (item.key.as_str(), item))
            .collect();
        let mut messages: Vec<_> = snapshot
            .items
            .iter()
            .map(|row| {
                let key = workspace::transcript_key(
                    active.profile,
                    &active.thread,
                    active.generation,
                    &row.key,
                );
                let role = match row.kind.as_str() {
                    "user_message" => "You",
                    "assistant_message" if row.source_thread_id == active.thread => {
                        match snapshot.metadata["lineage"]["relationshipToParent"].as_str() {
                            Some("subagent") => "Subagent",
                            Some("fork") => "Agent · fork",
                            _ => "Agent",
                        }
                    }
                    "assistant_message" => "Agent",
                    "system_notice" => "System",
                    "notification" => "Notification",
                    "run_interrupt_result" => "Stop receipt",
                    "proposed_plan" => "Plan",
                    "error" => "Error",
                    "tool" | "tool_call" | "tool_result" => "Tool",
                    other => other,
                };
                let (text, revision) = previous
                    .get(key.as_str())
                    .filter(|item| item.text.as_ref() == row.text)
                    .map_or_else(
                        || {
                            (
                                Arc::from(row.text.as_str()),
                                Arc::from(crate::reports::content_revision(&row.text)),
                            )
                        },
                        |item| (item.text.clone(), item.revision.clone()),
                    );
                ui::MessageView {
                    key,
                    links: links(&row.source_thread_id),
                    role: role.to_owned(),
                    review_label: review_label(row, &active.thread, self.leaf.is_some()),
                    card: transcript_card(row, snapshot, &active.thread),
                    time: row
                        .extra
                        .get("recordedAt")
                        .and_then(Value::as_str)
                        .and_then(|at| {
                            time::OffsetDateTime::parse(
                                at,
                                &time::format_description::well_known::Rfc3339,
                            )
                            .ok()
                        })
                        .and_then(|at| {
                            let offset = time::UtcOffset::local_offset_at(at).ok()?;
                            let local = at.checked_to_offset(offset)?;
                            Some(format!("{:02}:{:02}", local.hour(), local.minute()))
                        }),
                    text,
                    revision,
                    streaming: row.streaming,
                    truncated: row.truncated,
                }
            })
            .collect();
        let context = &snapshot.metadata["precedingTurn"];
        if let (Some(key), Some(text), Some(label)) = (
            context["key"].as_str(),
            context["text"].as_str(),
            context["label"].as_str(),
        ) && !text.is_empty()
            && text.len() <= 768
        {
            messages.insert(
                0,
                ui::MessageView {
                    key: workspace::transcript_key(
                        active.profile,
                        &active.thread,
                        active.generation,
                        key,
                    ),
                    links: links(context["sourceThreadId"].as_str().unwrap_or_default()),
                    role: label.into(),
                    text: text.into(),
                    revision: crate::reports::content_revision(text).into(),
                    truncated: context["truncated"] == true,
                    ..Default::default()
                },
            );
        }
        if snapshot.is_live() {
            for offer in array(&snapshot.metadata, "requests") {
                let Some(id) = offer["id"].as_str().filter(|id| domain::valid_id(id)) else {
                    continue;
                };
                if snapshot.items.iter().any(|row| {
                    row.source_thread_id == active.thread
                        && row.extra.get("card").is_some_and(|card| {
                            card["kind"] == "request" && card["requestId"] == id
                        })
                }) {
                    continue;
                }
                let title = match offer["kind"].as_str() {
                    Some("approval_request") => "Approval",
                    Some("user_input_request") => "Question",
                    _ => continue,
                };
                // The live offer can predate the loaded transcript page.
                let prompt = request_preview(offer).unwrap_or_default();
                let supported = offer["supported"] == true;
                messages.push(ui::MessageView {
                    key: format!(
                        "{}\0{}\0{}\0offer\0{id}",
                        active.profile, active.thread, active.generation
                    ),
                    links: attached.clone(),
                    role: title.into(),
                    revision: string(offer, "revision").into(),
                    text: Arc::from(prompt),
                    card: Some(ui::NativeCard {
                        kind: ui::CardKind::Request,
                        title: title.into(),
                        badge: if supported { "Pending" } else { "Open in T3" }.into(),
                        summary: first_line(prompt),
                        source: active.thread.clone(),
                        run: String::new(),
                        request_id: supported.then(|| id.to_owned()),
                    }),
                    ..Default::default()
                });
            }
        }
        self.thread_context = self.thread_context().into();
        self.transcript_messages = messages.into();
        self.transcript_revision = Some((generation, epoch, attached.directory));
        self.transcript_messages.clone()
    }
}

fn context_rows(snapshot: &Snapshot) -> Vec<Row> {
    array(&snapshot.metadata, "contextRows")
        .iter()
        .take(2)
        .filter_map(|v| serde_json::from_value::<Row>(v.clone()).ok())
        .filter(|r| {
            r.source_thread_id == snapshot.thread_id()
                && domain::valid_id(&r.item_id)
                && r.key == format!("{}/{}", r.source_thread_id, r.item_id)
                && r.text.len() <= 1024
                && matches!(
                    r.kind.as_str(),
                    "proposed_plan" | "file_change" | "checkpoint"
                )
        })
        .collect()
}

fn review_label(row: &Row, thread: &str, leaf: bool) -> Option<&'static str> {
    if pr_urls(row).next().is_some() {
        Some("PR actions")
    } else if row.source_thread_id == thread
        && leaf
        && row
            .extra
            .get("reviewRevision")
            .and_then(Value::as_str)
            .is_some()
    {
        Some(if row.kind == "proposed_plan" {
            "Review plan in Leaf"
        } else {
            "Review patch in Leaf"
        })
    } else {
        None
    }
}

pub(super) fn pr_urls(row: &crate::projection::Row) -> impl Iterator<Item = &str> {
    row.extra
        .get("card")
        .and_then(|card| card["prUrls"].as_array())
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|url| crate::github_queue::valid_pr_url(url))
}

pub(super) fn source_directory<'a>(
    snapshot: &'a Snapshot,
    source_thread: &str,
    projects: &'a [Value],
) -> Option<&'a str> {
    if source_thread.is_empty() || source_thread != snapshot.thread_id() {
        return None;
    }
    let directory = match snapshot.metadata["workspace"].as_str()? {
        "root" => {
            let project_id = snapshot.metadata["projectId"].as_str()?;
            projects
                .iter()
                .find(|project| project["id"] == project_id)?["workspaceRoot"]
                .as_str()?
        }
        worktree => worktree,
    };
    (directory.starts_with('/')
        && !directory.starts_with("//")
        && directory.len() <= 4096
        && !directory.chars().any(char::is_control))
    .then_some(directory)
}

fn transcript_card(
    row: &crate::projection::Row,
    snapshot: &crate::projection::Snapshot,
    thread: &str,
) -> Option<ui::NativeCard> {
    let card = row.extra.get("card")?;
    let kind = match card["kind"].as_str()? {
        "tool" => ui::CardKind::Tool,
        "delegate" => ui::CardKind::Delegate,
        "request" => ui::CardKind::Request,
        "rollover" => ui::CardKind::Rollover,
        "pr" => ui::CardKind::PullRequest,
        "diff" => ui::CardKind::Diff,
        _ => return None,
    };
    let offer = card["requestId"].as_str().and_then(|id| {
        (kind == ui::CardKind::Request && row.source_thread_id == thread && snapshot.is_live())
            .then(|| {
                array(&snapshot.metadata, "requests")
                    .iter()
                    .find(|offer| offer["id"] == id && offer["kind"] == row.kind)
            })
            .flatten()
    });
    let label = |field: &str| {
        card[field]
            .as_str()
            .unwrap_or_default()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    Some(ui::NativeCard {
        kind,
        title: if kind == ui::CardKind::Request && row.kind == "user_input_request" {
            "Question".into()
        } else {
            label("title")
        },
        badge: label("badge"),
        summary: offer
            .filter(|_| row.kind == "user_input_request")
            .and_then(request_preview)
            .map_or_else(|| label("summary"), first_line),
        source: row.source_thread_id.clone(),
        run: row.run_id.clone().unwrap_or_default(),
        request_id: offer
            .filter(|offer| offer["supported"] == true)
            .map(|offer| string(offer, "id")),
    })
}

fn first_line(text: &str) -> String {
    text.trim().lines().next().unwrap_or_default().to_owned()
}

pub(super) fn request_preview(offer: &Value) -> Option<&str> {
    array(offer, "questions")
        .iter()
        .filter_map(|question| question["question"].as_str())
        .find(|text| !text.trim().is_empty())
        .or_else(|| {
            offer["prompt"].as_str().filter(|prompt| {
                !prompt.trim().is_empty() && *prompt != "Review this request in T3."
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_directory_uses_the_exact_native_workspace() {
        let projects = [json!({"id": "p", "workspaceRoot": "/fixture/project"})];
        let mut snapshot = Snapshot {
            revision: 1,
            items: vec![],
            metadata: json!({"threadId": "source", "workspace": "root", "projectId": "p"}),
        };
        assert_eq!(
            source_directory(&snapshot, "source", &projects),
            Some("/fixture/project")
        );
        assert_eq!(source_directory(&snapshot, "inherited", &projects), None);
        snapshot.metadata["workspace"] = json!("/fixture/worktree");
        assert_eq!(
            source_directory(&snapshot, "source", &projects),
            Some("/fixture/worktree")
        );
        for missing in [json!("relative/worktree"), Value::Null] {
            snapshot.metadata["workspace"] = missing;
            assert_eq!(source_directory(&snapshot, "source", &projects), None);
        }
        snapshot.metadata["workspace"] = json!("root");
        snapshot.metadata["projectId"] = json!("other");
        assert_eq!(source_directory(&snapshot, "source", &projects), None);
    }

    #[test]
    fn question_preview_uses_native_wording() {
        let mut offer = json!({
            "prompt": "Review this request in T3.",
            "questions": [{"question": " "}, {"question": "Run the checks?"}]
        });
        assert_eq!(request_preview(&offer), Some("Run the checks?"));
        offer["questions"] = json!([]);
        assert_eq!(request_preview(&offer), None);
        offer["prompt"] = json!("Run the checks here?");
        assert_eq!(request_preview(&offer), Some("Run the checks here?"));
    }
}
