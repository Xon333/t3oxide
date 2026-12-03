//! Build display rows from the exact attached projection.
use super::*;

impl App {
    pub(super) fn transcript_messages(&mut self) -> Arc<[ui::MessageView]> {
        let Some((active, snapshot)) = self.active.as_ref().and_then(|active| {
            active
                .projection
                .snapshot()
                .map(|snapshot| (active, snapshot))
        }) else {
            self.transcript_revision = None;
            self.transcript_messages = Arc::default();
            return self.transcript_messages.clone();
        };
        let revision = (active.generation, active.projection.epoch());
        if self.transcript_revision == Some(revision) {
            return self.transcript_messages.clone();
        }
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
                    role: role.to_owned(),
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
                let prompt = offer["prompt"].as_str().unwrap_or_default();
                let supported = offer["supported"] == true;
                messages.push(ui::MessageView {
                    key: format!(
                        "{}\0{}\0{}\0offer\0{id}",
                        active.profile, active.thread, active.generation
                    ),
                    role: title.into(),
                    revision: string(offer, "revision").into(),
                    text: Arc::from(prompt),
                    card: Some(ui::NativeCard {
                        kind: ui::CardKind::Request,
                        title: title.into(),
                        badge: if supported { "Pending" } else { "Open in T3" }.into(),
                        summary: prompt.lines().next().unwrap_or_default().into(),
                        source: active.thread.clone(),
                        run: String::new(),
                        request_id: supported.then(|| id.to_owned()),
                    }),
                    ..Default::default()
                });
            }
        }
        self.transcript_messages = messages.into();
        self.transcript_revision = Some(revision);
        self.transcript_messages.clone()
    }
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
    let request_id = card["requestId"].as_str().filter(|id| {
        kind == ui::CardKind::Request
            && row.source_thread_id == thread
            && snapshot.is_live()
            && array(&snapshot.metadata, "requests").iter().any(|offer| {
                offer["id"] == *id && offer["kind"] == row.kind && offer["supported"] == true
            })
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
        title: label("title"),
        badge: label("badge"),
        summary: label("summary"),
        source: row.source_thread_id.clone(),
        run: row.run_id.clone().unwrap_or_default(),
        request_id: request_id.map(str::to_owned),
    })
}
