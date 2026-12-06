//! Admission, dispatch, and receipt handling for explicit native mutations.
use super::*;
use crate::state::DraftAcknowledgement;
use base64::{Engine as _, engine::general_purpose::STANDARD};

impl App {
    pub(super) fn mutate(
        &mut self,
        profile: usize,
        op: Mutation,
        mut fields: Value,
        retry: Option<String>,
    ) -> Result<()> {
        ensure!(
            !self.is_read_only_pane(),
            "Open a conversation pane to make changes"
        );
        ensure!(profile < self.environments.len(), "Unknown mutation source");
        ensure!(fields.is_object(), "Invalid mutation payload");
        let env = self.environments[profile].clone();
        let id = retry.clone().unwrap_or_else(wire::new_id);
        let pending_lane = if retry.is_some() {
            self.state.recovery_lane(&env.environment_id, &id).context(
                "Original saved action changed or is unavailable; recovery cannot invent an operation",
            )?
        } else {
            PendingLane::for_new_operation(op)
        };
        let thread_id = string(&fields, "threadId");
        if retry.is_none() {
            ensure!(
                self.state
                    .pending_for_thread(&env.environment_id, &thread_id, pending_lane)
                    .is_none(),
                "This conversation has an unresolved action. Open Recovery before sending another."
            );
        }
        if pending_lane == PendingLane::Ordinary && retry.is_none() {
            self.flush_draft()?;
        }
        if retry.is_none() {
            ensure!(
                domain::valid_id(&string(&fields, "threadId")),
                "Mutation needs an exact thread identity"
            );
            if op == Mutation::ThreadAction {
                let target = self
                    .active_summary()
                    .filter(|thread| {
                        thread.profile == profile && thread.raw["id"] == fields["threadId"]
                    })
                    .or_else(|| {
                        self.threads.iter().find(|thread| {
                            thread.profile == profile && thread.raw["id"] == fields["threadId"]
                        })
                    })
                    .context(
                        "Refresh the displayed conversation before changing its disposition",
                    )?;
                ensure!(
                    !flag(&target.raw, "_metadataStale")
                        && target.inbox()["nativeRevision"] == fields["expectedRevision"]
                        && !string(target.inbox(), "nativeRevision").is_empty(),
                    "Native disposition revision changed; refresh before trying again"
                );
                ensure!(
                    self.hosts[profile].error.is_empty(),
                    "Host metadata unavailable; refresh before changing disposition"
                );
            } else if op != Mutation::LaunchProject {
                let active = self
                    .active
                    .as_ref()
                    .context("Open the target conversation first")?;
                ensure!(
                    active.profile == profile && fields["threadId"] == active.thread,
                    "Mutation target changed"
                );
                let connection = active
                    .connection
                    .as_ref()
                    .context("Host connection is not ready")?;
                ensure!(
                    flag(&active.hello, "writesEnabled")
                        && connection.is_verified()
                        && !connection.is_closed(),
                    "Host writes unavailable"
                );
                let snapshot = active
                    .projection
                    .snapshot()
                    .context("Wait for a verified conversation snapshot")?;
                let metadata = &snapshot.metadata;
                if !matches!(op, Mutation::Stop | Mutation::Answer) {
                    ensure!(
                        active.navigation.is_none()
                            && !active.projection.needs_resnapshot
                            && snapshot.is_live()
                            && !matches!(
                                active.status.as_str(),
                                "Connecting"
                                    | "Synchronizing"
                                    | "Resynchronizing"
                                    | "synchronizing"
                                    | "disconnected"
                            ),
                        "Return to Latest before changing this conversation"
                    );
                }
                if op == Mutation::Stop {
                    ensure!(
                        domain::valid_id(&string(&fields, "runId"))
                            && fields["runId"] == metadata["activeRunId"],
                        "The reviewed active run changed; refresh before Stop"
                    );
                }
                if op == Mutation::Answer {
                    ensure!(
                        active
                            .requests
                            .iter()
                            .any(|r| r["id"] == fields["requestId"]
                                && r["revision"] == fields["revision"]
                                && flag(r, "supported")),
                        "Request changed; reopen its exact native offer"
                    );
                }
                if env.allowed_provider_instance_ids.is_some() {
                    match op {
                        Mutation::Send | Mutation::Launch | Mutation::SelectModel => {
                            let selection = fields
                                .get("modelSelection")
                                .unwrap_or(&metadata["modelSelection"])
                                .clone();
                            crate::state::validate_selection(&selection)?;
                            env.check_provider_instance(&string(&selection, "instanceId"))?;
                            if fields.get("modelSelection").is_none()
                                && matches!(op, Mutation::Send | Mutation::Launch)
                            {
                                let capability = if op == Mutation::Send {
                                    "messageModelOverride"
                                } else {
                                    "launchModelSelection"
                                };
                                ensure!(
                                    flag(&active.hello["features"], capability),
                                    "Provider policy requires exact native model selection support"
                                );
                                fields["modelSelection"] = selection;
                            }
                        }
                        Mutation::Answer
                            if !matches!(
                                fields["decision"].as_str(),
                                Some("decline" | "cancel")
                            ) =>
                        {
                            let selection = &metadata["runtimeDetails"]["runModelSelection"];
                            crate::state::validate_selection(selection).context("Provider policy requires a reported run selection before resuming this request")?;
                            env.check_provider_instance(&string(selection, "instanceId"))?;
                        }
                        _ => {}
                    }
                }
            } else if env.allowed_provider_instance_ids.is_some() {
                crate::state::validate_selection(&fields["modelSelection"])?;
                env.check_provider_instance(&string(&fields["modelSelection"], "instanceId"))?;
            }
        }
        let mut record = fields.clone();
        record["id"] = json!(id);
        record["op"] = json!(op.name());
        record["environmentId"] = json!(env.environment_id);
        let operation_lease = self.state.claim_operation(&record, pending_lane)?;
        if retry.is_some() {
            self.state
                .verify_pending(&env.environment_id, pending_lane, &id, &record)?;
        }
        let submitted_version = self.draft_version;
        let saved = if op == Mutation::Send && retry.is_none() {
            // Hold the autosave cache lock across the durable handoff so an old
            // save cannot resurrect submitted text as the next draft.
            let key = ThreadIdentity::new(&env.environment_id, string(&fields, "threadId"));
            let mut cache = self.draft_cache.lock().unwrap();
            let saved = self
                .state
                .save_send_detaching_draft(&env.environment_id, record.clone());
            if saved.is_ok() {
                self.draft_version = self.draft_version.saturating_add(1);
                cache.insert(key, (self.draft_version, String::new()));
                self.composer.clear();
                self.save_at = None;
            }
            saved
        } else if retry.is_none() {
            self.state
                .save_pending(&env.environment_id, pending_lane, record.clone())
        } else {
            Ok(())
        };
        saved?;
        let active = self.active.as_ref().filter(|a| a.profile == profile);
        let reusable = active
            .and_then(|a| a.connection.as_ref())
            .filter(|c| c.is_verified() && !c.is_closed())
            .cloned();
        let verified_hello = active.map(|a| a.hello.clone()).unwrap_or(Value::Null);
        let tx = self.tx.clone();
        let state = self.state.clone();
        let cache = self.draft_cache.clone();
        let draft_lease = self
            .draft_lease
            .as_ref()
            .filter(|_| {
                self.active
                    .as_ref()
                    .is_some_and(|active| active.profile == profile && active.thread == thread_id)
            })
            .map(Arc::downgrade);
        if op == Mutation::Send
            && self
                .active
                .as_ref()
                .is_some_and(|a| a.profile == profile && fields["threadId"] == a.thread)
        {
            self.receipt = Some(
                json!({"id":id,"threadId":fields["threadId"],"messageId":format!("{id}:message"),"phase":"Sending"}),
            );
        }
        self.notice = format!("{op} awaiting native acknowledgement");
        let context = MutationContext {
            generation: self.generation,
            profile,
            draft_version: if op == Mutation::Send && retry.is_none() {
                Some(submitted_version)
            } else {
                None
            },
        };
        thread::spawn(move || {
            let mut attempted = false;
            let result = (|| -> Result<Value> {
                let owned = reusable.is_none();
                let connection = if let Some(c) = reusable {
                    c
                } else {
                    Connection::start(env.clone())?
                };
                let result = (|| -> Result<Value> {
                    let hello = if owned {
                        connection.hello()?
                    } else {
                        verified_hello
                    };
                    ensure!(
                        flag(&hello, "writesEnabled"),
                        "Host writes unavailable; original operation remains saved"
                    );
                    if op == Mutation::UploadImage || fields.get("attachments").is_some() {
                        ensure!(
                            flag(&hello["features"], "imageUpload"),
                            "Host does not support image uploads. The staged images are preserved."
                        );
                    }
                    if retry.is_none() {
                        let capability = match op {
                            Mutation::LaunchProject | Mutation::ThreadAction => {
                                Some("nativeWorkflows")
                            }
                            Mutation::SelectModel => Some("modelSelection"),
                            Mutation::Send if fields.get("modelSelection").is_some() => {
                                Some("messageModelOverride")
                            }
                            Mutation::Launch if fields.get("modelSelection").is_some() => {
                                Some("launchModelSelection")
                            }
                            _ => None,
                        };
                        if let Some(capability) = capability {
                            ensure!(
                                flag(&hello["features"], capability),
                                "This host does not advertise {capability}"
                            );
                        }
                        if op == Mutation::ThreadAction
                            && matches!(
                                fields["action"].as_str(),
                                Some("navigation-pin" | "navigation-unpin")
                            )
                        {
                            ensure!(
                                flag(&hello["features"], "navigationPins"),
                                "Navigation Pin is unavailable: this host has no verified thread.tag.set contract"
                            );
                        }
                    }
                    let mut request = fields.clone();
                    if op == Mutation::UploadImage {
                        if retry.is_some() {
                            request["reconcile"] = json!(true);
                        } else {
                            let bytes = state.staged_bytes(&record)?;
                            transfer_image(&connection, &id, &bytes)?;
                        }
                    }
                    attempted = true;
                    match connection.request(op.name(), request, Some(&id)) {
                        Err(error) => {
                            if retry.is_none() && !error.uncertain {
                                state.reject_pending(&env.environment_id, pending_lane, &id)?;
                            }
                            Err(error.into())
                        }
                        Ok(value) => {
                            validate_ack(op, &record, &value)?;
                            if op == Mutation::UploadImage {
                                state.accept_upload(&record, &string(&value, "attachmentId"))?;
                                return Ok(value);
                            }
                            let thread = string(&fields, "threadId");
                            let message = if op == Mutation::Send || op.is_launch() {
                                string(&fields, "message")
                            } else {
                                String::new()
                            };
                            let draft_lease =
                                draft_lease.as_ref().and_then(std::sync::Weak::upgrade);
                            let mut cached = cache.lock().unwrap();
                            let key = ThreadIdentity::new(&env.environment_id, &thread);
                            let preserved = if op == Mutation::Send && draft_lease.is_some() {
                                cached
                                    .get(&key)
                                    .filter(|(version, _)| context.draft_version != Some(*version))
                                    .map(|(_, text)| text.as_str())
                            } else {
                                None
                            };
                            // Receipt, recall, override retirement and newer human
                            // input commit together: no crash window between files.
                            state.acknowledge_operation(
                                &env.environment_id,
                                pending_lane,
                                &id,
                                &thread,
                                &message,
                                preserved.map_or(
                                    DraftAcknowledgement::Preserve,
                                    DraftAcknowledgement::Replace,
                                ),
                            )?;
                            if draft_lease.is_some()
                                && op == Mutation::Send
                                && let Some((version, text)) = cached.get_mut(&key)
                                && context.draft_version == Some(*version)
                                && text == &message
                                && !message.is_empty()
                            {
                                text.clear();
                                *version = version.saturating_add(1);
                            }
                            Ok(value)
                        }
                    }
                })();
                if owned {
                    connection.close();
                }
                result
            })();
            let result = if result.is_err() && !attempted && retry.is_none() {
                match state.reject_pending(&env.environment_id, pending_lane, &id) {
                    Ok(()) => result,
                    Err(e) => {
                        Err(e.context("Pre-dispatch failure; recovery state could not be retired"))
                    }
                }
            } else {
                result
            };
            drop(operation_lease);
            let result = result.map_err(|e| {
                format!(
                    "{e:#}{}",
                    if state
                        .pending_exact(&env.environment_id, pending_lane, &id)
                        .is_some()
                    {
                        " · original operation saved; Recover for explicit reconciliation"
                    } else {
                        ""
                    }
                )
            });
            let _ = tx.send(Background::Mutation {
                context,
                id,
                op,
                fields,
                result,
            });
        });
        Ok(())
    }

    pub(super) fn mutation_done(
        &mut self,
        context: MutationContext,
        id: &str,
        op: Mutation,
        fields: &Value,
        value: Value,
    ) -> Result<()> {
        let MutationContext {
            generation,
            profile,
            draft_version,
        } = context;
        if op == Mutation::Send
            && self
                .active
                .as_ref()
                .is_some_and(|a| a.profile == profile && fields["threadId"] == a.thread)
        {
            // Only the submitted edit generation may be cleared. A new draft
            // with identical bytes is still new human input, not this receipt.
            if draft_version == Some(self.draft_version) && self.text() == string(fields, "message")
            {
                self.composer.clear();
                self.changed_draft();
            }
            if let Some(receipt) = &mut self.receipt
                && receipt["id"] == id
            {
                receipt["phase"] = json!("Accepted by T3");
                receipt["sequence"] = value["sequence"].clone();
            }
        }
        self.notice = if op == Mutation::Stop {
            "Stop accepted · native queue held".into()
        } else {
            format!("{op} accepted by T3")
        };
        if op.is_launch() {
            let thread = string(&value, "threadId");
            let current = self.launch.as_ref().is_none_or(|l| {
                l.profile == profile
                    && l.project["id"] == fields["projectId"]
                    && l.title == string(fields, "title")
                    && l.message == string(fields, "message")
                    && l.selection == fields["modelSelection"]
                    && l.defaults["revision"] == fields["defaultsRevision"]
                    && l.workspace.as_deref() == fields.get("workspaceMode").and_then(Value::as_str)
            });
            if current && generation == self.generation && self.dialog.is_none() {
                self.launch = None;
                self.open(profile, thread)?;
            } else {
                self.notice = format!(
                    "Conversation created on {}: {}",
                    self.environments[profile].label, thread
                );
            }
        }
        if op == Mutation::ThreadAction {
            self.apply_action_metadata(profile, fields, &value);
        } else if op.is_launch() {
            self.refresh(false, false)?;
        }
        if op == Mutation::SelectModel
            && self
                .active
                .as_ref()
                .is_some_and(|a| a.profile == profile && fields["threadId"] == a.thread)
        {
            self.navigate(false)?;
        }
        self.observe_receipt();
        Ok(())
    }
    fn apply_action_metadata(&mut self, profile: usize, fields: &Value, value: &Value) {
        let metadata = &value["metadata"];
        let thread = string(fields, "threadId");
        let fresh = (|| -> Result<Thread> {
            ensure!(
                metadata["status"] == "fresh"
                    && metadata["environmentId"] == self.environments[profile].environment_id
                    && metadata["threadId"] == thread,
                "Affected metadata is stale or belongs to another source"
            );
            let row = Thread::parse(profile, metadata["row"].clone())?;
            ensure!(
                row.id == thread && !string(row.inbox(), "nativeRevision").is_empty(),
                "Affected metadata has no exact native revision"
            );
            Ok(row)
        })()
        .ok();
        let host = &mut self.hosts[profile];
        // A page begun before this snapshot cannot put old disposition back.
        // Preserve a user's pending query and rerun that read only.
        let pending = if host.loading {
            host.generation += 1;
            host.loading = false;
            host.queued.take().or_else(|| host.request.take())
        } else {
            None
        };
        for row in &mut host.page.threads {
            if row.id == thread {
                if let Some(fresh) = &fresh {
                    *row = fresh.clone();
                } else {
                    row.raw["_metadataStale"] = json!(true);
                }
            }
        }
        if let Some(active) = self
            .active
            .as_mut()
            .filter(|active| active.profile == profile && active.thread == thread)
        {
            if let Some(fresh) = &fresh {
                active.summary = Some(fresh.clone());
            } else if let Some(row) = &mut active.summary {
                row.raw["_metadataStale"] = json!(true);
            }
        }
        if fresh.is_none() {
            self.notice = "Action accepted by T3 · source metadata stale; Refresh before another disposition action".into();
        }
        self.rebuild();
        if let Some((append, search, query, refresh_loaded)) = pending
            && let Err(error) = self.refresh_profile(profile, append, search, query, refresh_loaded)
        {
            self.hosts[profile].error = error.to_string();
        }
    }

    pub(super) fn observe_receipt(&mut self) {
        let Some(receipt) = &mut self.receipt else {
            return;
        };
        let Some(a) = &self.active else { return };
        let Some(s) = a.projection.snapshot() else {
            return;
        };
        if receipt["threadId"] != a.thread || !flag(&s.metadata, "live") {
            return;
        }
        if s.metadata["runtimeDetails"]["runMessageId"] == receipt["messageId"]
            && receipt["messageId"].is_string()
        {
            receipt["phase"] = json!(match s.metadata["runtimeDetails"]["status"]
                .as_str()
                .unwrap_or("")
            {
                "completed" => "Response completed",
                "failed" => "Run failed",
                "interrupted" | "cancelled" => "Run interrupted",
                "running" | "starting" | "preparing" => "Responding",
                "waiting" => "Waiting for input",
                _ => "Native run observed",
            });
        } else if s
            .items
            .iter()
            .any(|row| row.message_id.as_deref() == receipt["messageId"].as_str())
            && receipt["phase"] == "Accepted by T3"
        {
            receipt["phase"] = json!("Message observed · awaiting native run");
        }
    }
}

// One acknowledged frame in flight leaves the writer and the host Stop lane available.
fn transfer_image(connection: &Connection, id: &str, bytes: &[u8]) -> Result<()> {
    let mut offset = 0;
    for chunk in bytes.chunks(48 * 1024) {
        let result = connection.request(
            "image-chunk",
            json!({"uploadId":id, "offset":offset,
            "sizeBytes":bytes.len(),"data":STANDARD.encode(chunk)}),
            None,
        )?;
        offset += chunk.len();
        ensure!(
            result["offset"] == offset,
            "Host returned an invalid image chunk offset"
        );
    }
    Ok(())
}

pub(super) fn validate_ack(op: Mutation, fields: &Value, value: &Value) -> Result<()> {
    ensure!(
        value.is_object(),
        "Unrecognized acknowledgement; operation remains saved"
    );
    if op == Mutation::UploadImage {
        let id = string(value, "attachmentId");
        ensure!(
            !id.is_empty()
                && id.len() <= 128
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')),
            "Unrecognized upload acknowledgement; recover the original operation"
        );
    } else if op.is_launch() {
        let expected = if op == Mutation::LaunchProject {
            string(fields, "newThreadId")
        } else {
            fields
                .get("newThreadId")
                .and_then(Value::as_str)
                .unwrap_or_else(|| fields["id"].as_str().unwrap_or(""))
                .to_owned()
        };
        ensure!(
            domain::valid_id(&expected) && value["threadId"] == expected,
            "Launch acknowledgement changed its exact thread identity; operation remains saved"
        );
    } else {
        ensure!(
            value["sequence"]
                .as_u64()
                .is_some_and(|v| v <= 9_007_199_254_740_991),
            "Unrecognized acknowledgement sequence; operation remains saved"
        );
    }
    if op == Mutation::Answer {
        let source = crate::attention::Source {
            environment_id: string(fields, "environmentId"),
            thread_id: string(fields, "threadId"),
            request_id: string(fields, "requestId"),
            revision: string(fields, "revision"),
        };
        ensure!(
            crate::attention::acknowledged(&source, &string(fields, "id"), value),
            "Answer acknowledgement changed source, revision or operation; original operation remains saved"
        );
    }
    if op == Mutation::ThreadAction {
        ensure!(
            value["threadId"] == fields["threadId"] && value["action"] == fields["action"],
            "Native action acknowledgement changed its target"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn acknowledgements_require_the_original_target_and_a_safe_sequence() {
        for (mutation, fields) in [
            (Mutation::Launch, json!({"id":"a"})),
            (Mutation::LaunchProject, json!({"newThreadId":"a"})),
        ] {
            assert!(validate_ack(mutation, &fields, &json!({"threadId":"a"})).is_ok());
            assert!(validate_ack(mutation, &fields, &json!({"threadId":"b"})).is_err());
        }
        assert!(
            validate_ack(
                Mutation::ThreadAction,
                &json!({"threadId":"a","action":"settle"}),
                &json!({"sequence":2,"threadId":"a","action":"unsettle"})
            )
            .is_err()
        );
        for sequence in [json!(-1), json!(2.5), json!(9_007_199_254_740_992u64)] {
            assert!(
                validate_ack(Mutation::Send, &json!({}), &json!({"sequence":sequence})).is_err()
            );
        }
    }
}
