//! Private, fsynced client drafts and exact unresolved operation identities.
//! This is not a transcript store or an execution queue.
use crate::config::{default_directory, read_bounded, valid_id};
use crate::operation::Mutation;
use crate::scratchpad::{DraftSave, SaveOutcome, Scratchpad};
use crate::wire::{MAX_INPUT_BYTES, new_id};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

mod identity;
mod images;
pub(crate) use images::DraftImage;
#[cfg(any(target_os = "macos", test))]
pub(crate) use images::MAX_IMAGE;
mod lock;
pub(crate) use identity::{ThreadIdentity, is_batch_digest};
pub(crate) use lock::StateLease;

pub const MAX_STATE_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_DRAFT_BYTES: usize = 64 * 1024;
pub(crate) const MAX_EDITOR_LINES: usize = 9_999;
const MAX_THREAD_READS: usize = 1024;
const MAX_SCRATCHPAD_ENTRIES: usize = 256;

#[derive(Clone, Debug)]
pub struct PendingRecord {
    pub environment_id: String,
    pub lane: PendingLane,
    pub record: Value,
}

pub struct State {
    path: PathBuf,
    transaction_path: PathBuf,
    _compatibility: StateLease,
    saved: Mutex<SavedState>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct StateRevision {
    device: u64,
    inode: u64,
    mtime: i64,
    mtime_nsec: i64,
    len: u64,
}

impl From<&Metadata> for StateRevision {
    fn from(metadata: &Metadata) -> Self {
        Self {
            device: metadata.dev(),
            inode: metadata.ino(),
            mtime: metadata.mtime(),
            mtime_nsec: metadata.mtime_nsec(),
            len: metadata.len(),
        }
    }
}

struct SavedState {
    value: Value,
    revision: Option<StateRevision>,
}

pub fn default_state_path() -> PathBuf {
    default_directory().join("rust-state.json")
}

fn object<'a>(value: &'a Value, key: &str) -> Result<&'a Map<String, Value>> {
    value
        .get(key)
        .and_then(Value::as_object)
        .with_context(|| format!("saved {key} must be an object"))
}
fn object_mut<'a>(value: &'a mut Value, key: &str) -> Result<&'a mut Map<String, Value>> {
    value
        .get_mut(key)
        .and_then(Value::as_object_mut)
        .with_context(|| format!("saved {key} must be an object"))
}
fn key(environment: &str, thread: &str) -> String {
    ThreadIdentity::new(environment, thread).key()
}

#[derive(Clone, Debug)]
pub(crate) struct LegacyThreadInput {
    pub collection: &'static str,
    pub key: String,
    pub original: Value,
}

impl LegacyThreadInput {
    pub fn title(&self) -> &'static str {
        match self.collection {
            "drafts" => "Draft",
            "modelOverrides" => "One-message model",
            _ => "Launch form",
        }
    }
}
/// The journal slot is independent of the packet's transport priority.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PendingLane {
    Ordinary,
    Stop,
}

pub(crate) enum DraftAcknowledgement<'a> {
    ClearSubmitted,
    Preserve,
    Replace(&'a str),
}

impl PendingLane {
    const ALL: [Self; 2] = [Self::Ordinary, Self::Stop];

    fn key(self) -> &'static str {
        match self {
            Self::Ordinary => "pending",
            Self::Stop => "pendingStops",
        }
    }

    pub(crate) fn for_new_operation(op: Mutation) -> Self {
        if op == Mutation::Stop {
            Self::Stop
        } else {
            Self::Ordinary
        }
    }
}

// Historical three-part keys remain exact. A separate single-conversation slot
// avoids overwriting retained batch forms and their original pending identities.
pub(crate) fn valid_launch_form_ids(ids: &[String]) -> bool {
    (ids.len() == 3 || (ids.len() == 4 && ids[3] == "native-conversation"))
        && ids.iter().all(|id| valid_id(id, 4096))
}

impl State {
    /// Import the former client state once, without changing its file or host journals.
    /// Existing Rust state always wins, including an intentionally empty state.
    pub fn open(path: &Path) -> Result<Self> {
        let directory = prepare_parent(path)?;
        // The previous client takes an exclusive lock on this path for its
        // entire lifetime. Updated clients share it and serialize only commits.
        let compatibility = StateLease::shared(
            &lock::sibling(path, ".lock"),
            "Close the previous t3oxide client before opening shared state",
        )?;
        let transaction_path = lock::sibling(path, ".txn.lock");
        let _transaction = StateLease::transaction(&transaction_path)?;
        let source = directory.join("go-drafts.json");
        let existing = state_revision(path)?.is_some();
        // Keep the Go writer excluded through validation and publication.
        let import_lease = if !existing && source != path && source.try_exists()? {
            Some(StateLease::shared(
                &lock::sibling(&source, ".lock"),
                "Close the previous client before importing its drafts and recovery records",
            )?)
        } else {
            None
        };
        let mut saved = if existing {
            read_state(path)?.0
        } else if import_lease.is_some() {
            let bytes = read_bounded(&source, MAX_STATE_BYTES)?;
            let mut value: Value = serde_json::from_slice(&bytes)
                .context("original drafts/actions could not be imported; original preserved")?;
            import_prompt_sidecar(&source, &bytes, &mut value)?;
            import_inbox_preferences(&source, &mut value)?;
            value
        } else {
            json!({"drafts":{}, "pending":{}, "pendingStops":{}})
        };
        normalize(&mut saved)?;
        let migrated = identity::migrate(&mut saved)?;
        validate(&saved)?;
        if import_lease.is_some() || (existing && migrated) {
            write_state(path, &saved)?;
        }
        Ok(Self {
            path: path.to_owned(),
            transaction_path,
            _compatibility: compatibility,
            saved: Mutex::new(SavedState {
                value: saved,
                revision: state_revision(path)?,
            }),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn snapshot(&self) -> Value {
        self.inspect(Value::clone)
    }

    /// Reserve the writable prompt and native request form for one exact source.
    pub(crate) fn claim_draft(&self, source: &ThreadIdentity) -> Result<Arc<StateLease>> {
        ensure!(source.is_valid(), "Draft ownership needs an exact source");
        let lease = StateLease::draft(&self.path, &source.key())?;
        self.refresh(&mut self.saved.lock().unwrap())?;
        Ok(Arc::new(lease))
    }

    pub(crate) fn draft_owner(path: &Path, source: &ThreadIdentity) -> Result<Option<Value>> {
        ensure!(source.is_valid(), "Pane lookup needs an exact source");
        StateLease::lookup_draft_owner(path, &source.key())
    }

    /// Read pane metadata without contending with an in-progress draft claim.
    /// The caller must validate the reported Rex process before using it.
    pub(crate) fn published_draft_owner(path: &Path, source: &ThreadIdentity) -> Option<Value> {
        StateLease::published_draft_owner(path, &source.key())
    }

    pub(crate) fn rex_launch_lock(path: &Path) -> Result<StateLease> {
        prepare_parent(path)?;
        StateLease::transaction(&lock::sibling(path, ".rex-launch.lock"))
    }

    /// Reserve the editable native launch form while a pane has it open.
    pub(crate) fn claim_launch_form(&self, key: &str) -> Result<Arc<StateLease>> {
        let ids: Vec<String> = serde_json::from_str(key).context("Invalid launch form source")?;
        ensure!(
            valid_launch_form_ids(&ids) && serde_json::to_string(&ids)? == key,
            "Launch form ownership needs an exact source"
        );
        let lease = StateLease::source(
            &self.path,
            "launch",
            key,
            "Another pane is editing this launch form",
        )?;
        self.refresh(&mut self.saved.lock().unwrap())?;
        Ok(Arc::new(lease))
    }

    fn refresh(&self, saved: &mut SavedState) -> Result<()> {
        let revision = state_revision(&self.path)?;
        if revision == saved.revision {
            return Ok(());
        }
        ensure!(
            revision.is_some(),
            "Client state disappeared; restore the original file before saving"
        );
        let (mut value, revision) = read_state(&self.path)?;
        normalize(&mut value)?;
        validate(&value)?;
        *saved = SavedState {
            value,
            revision: Some(revision),
        };
        Ok(())
    }

    fn inspect<T>(&self, read: impl FnOnce(&Value) -> T) -> T {
        let mut saved = self.saved.lock().unwrap();
        // Keep rendering the last valid view. Writes independently fail closed
        // when they cannot load the latest committed state.
        let _ = self.refresh(&mut saved);
        read(&saved.value)
    }

    pub(crate) fn legacy_thread_inputs(&self) -> Vec<LegacyThreadInput> {
        self.inspect(|saved| {
            identity::COLLECTIONS
                .into_iter()
                .flat_map(|collection| {
                    saved[identity::UNBOUND][collection]
                        .as_object()
                        .into_iter()
                        .flatten()
                        .map(move |(key, original)| LegacyThreadInput {
                            collection,
                            key: key.clone(),
                            original: original.clone(),
                        })
                })
                .collect()
        })
    }

    pub(crate) fn model_override(&self, source: &ThreadIdentity) -> Option<Value> {
        self.inspect(|saved| saved["modelOverrides"].get(source.key()).cloned())
    }

    pub(crate) fn set_model_override(
        &self,
        source: &ThreadIdentity,
        selection: Value,
    ) -> Result<()> {
        self.update(|value| {
            object_mut(value, "modelOverrides")?
                .insert(source.key(), json!({"id":new_id(),"selection":selection}));
            Ok(())
        })
    }

    pub(crate) fn clear_model_override(&self, source: &ThreadIdentity) -> Result<()> {
        self.update(|value| {
            object_mut(value, "modelOverrides")?.remove(&source.key());
            Ok(())
        })
    }
    /// Retain observed substantive events across lifecycle-only metadata and restart.
    pub fn observe_thread_activity(
        &self,
        environment: &str,
        events: &[(String, String)],
    ) -> Result<()> {
        let events: Vec<_> = events
            .iter()
            .map(|(thread, generation)| (thread.clone(), generation.clone(), None))
            .collect();
        self.observe_native_thread_activity(environment, &events)
    }

    /// Retain the newest source event when concurrent panes observe pages out of order.
    pub(crate) fn observe_native_thread_activity(
        &self,
        environment: &str,
        events: &[(String, String, Option<OffsetDateTime>)],
    ) -> Result<()> {
        let changed = self.inspect(|saved| {
            events.iter().any(|(thread, generation, at)| {
                activity_changed(
                    observed_activity(saved, environment, thread),
                    generation,
                    *at,
                )
            })
        });
        if !changed {
            return Ok(());
        }
        self.update(|saved| {
            let observed = saved["threadActivity"]
                .as_array_mut()
                .context("invalid thread activity")?;
            for (thread, generation, at) in events {
                let previous = observed.iter().rev().find(|event| {
                    event["environmentId"] == environment && event["threadId"] == *thread
                });
                if !activity_changed(previous, generation, *at) {
                    continue;
                }
                observed.retain(|event| {
                    event["environmentId"] != environment || event["threadId"] != *thread
                });
                let mut event =
                    json!({"environmentId":environment,"threadId":thread,"generation":generation});
                if let Some(at) = at {
                    event["at"] = json!(at.format(&Rfc3339)?);
                }
                observed.push(event);
            }
            if observed.len() > MAX_THREAD_READS {
                let expired: Vec<_> = observed
                    .drain(..observed.len() - MAX_THREAD_READS)
                    .collect();
                // Losing a newer observation must not revive an older read marker.
                // Expire both compatibility marker sets in this same transaction.
                for field in ["threadReads", "completionReads"] {
                    saved[field]
                        .as_array_mut()
                        .context("invalid thread read markers")?
                        .retain(|read| {
                            !expired.iter().any(|event| {
                                read["environmentId"] == event["environmentId"]
                                    && read["threadId"] == event["threadId"]
                            })
                        });
                }
            }
            Ok(())
        })
    }
    /// Reading qualifies one exact source event and never changes native state.
    pub fn is_thread_unread(
        &self,
        environment: &str,
        thread: &str,
        generation: Option<&str>,
    ) -> bool {
        let saved = self.saved.lock().unwrap();
        thread_unread(&saved.value, environment, thread, generation)
    }

    /// Persist an explicit verified open; absent events record only the open.
    pub fn mark_thread_read(
        &self,
        environment: &str,
        thread: &str,
        generation: Option<&str>,
    ) -> Result<()> {
        ensure!(
            valid_id(environment, 4096) && valid_id(thread, 4096),
            "read marker needs exact source identity"
        );
        self.update(|value| {
            if !thread_unread(value, environment, thread, generation) {
                return Ok(());
            }
            let generation = generation.or_else(|| observed_generation(value, environment, thread));
            let read =
                json!({"environmentId":environment,"threadId":thread,"generation":generation});
            let reads = value["threadReads"]
                .as_array_mut()
                .context("invalid thread reads")?;
            if !reads.contains(&read) {
                reads.push(read);
                if reads.len() > MAX_THREAD_READS {
                    reads.remove(0);
                }
            }
            Ok(())
        })
    }
    pub fn completion_read(&self, environment: &str, thread: &str, generation: &str) -> bool {
        self.inspect(|saved| {
            saved["completionReads"].as_array().is_some_and(|reads| {
                reads.iter().any(|read| {
                    read["environmentId"] == environment
                        && read["threadId"] == thread
                        && read["generation"] == generation
                })
            })
        })
    }
    pub fn save_completion_read(
        &self,
        environment: &str,
        thread: &str,
        generation: &str,
    ) -> Result<()> {
        if self.completion_read(environment, thread, generation) {
            return Ok(());
        }
        self.update(|value| {
            let reads = value["completionReads"]
                .as_array_mut()
                .context("invalid completion reads")?;
            reads.push(
                json!({"environmentId":environment,"threadId":thread,"generation":generation}),
            );
            if reads.len() > 512 {
                reads.remove(0);
            }
            Ok(())
        })
    }

    /// Read the global scratchpad from the latest committed client state.
    pub(crate) fn scratchpad(&self) -> Result<Scratchpad> {
        let mut saved = self.saved.lock().expect("client state lock poisoned");
        self.refresh(&mut saved)?;
        read_scratchpad(&saved.value)
    }

    /// Keep a stale editor's exact bytes in the backlog without replacing the newer draft.
    pub(crate) fn save_scratchpad_draft(
        &self,
        expected_revision: u64,
        text: &str,
    ) -> Result<DraftSave> {
        validate_scratchpad_text(text)?;
        self.transact(|value| {
            let draft = read_scratchpad(value)?.draft;
            let outcome = if draft.text == text {
                SaveOutcome::Unchanged
            } else if draft.revision == expected_revision {
                replace_scratchpad_draft(value, draft.revision, text)?;
                SaveOutcome::Written
            } else {
                append_scratchpad_entry(value, "recoveredDraft", text)?;
                SaveOutcome::Recovered
            };
            Ok(DraftSave {
                snapshot: read_scratchpad(value)?,
                outcome,
            })
        })
    }

    /// Append the note and clear only the draft revision from which it was staged.
    pub(crate) fn capture_scratchpad(
        &self,
        expected_revision: u64,
        text: &str,
    ) -> Result<(Scratchpad, bool)> {
        validate_scratchpad_text(text)?;
        ensure!(!text.trim().is_empty(), "Backlog notes need text");
        self.transact(|value| {
            let draft = read_scratchpad(value)?.draft;
            let cleared = draft.revision == expected_revision;
            append_scratchpad_entry(value, "note", text)?;
            if cleared {
                replace_scratchpad_draft(value, draft.revision, "")?;
            }
            Ok((read_scratchpad(value)?, cleared))
        })
    }

    /// One copy-on-write transaction. Unknown schema fields survive every commit.
    pub fn update(&self, change: impl FnOnce(&mut Value) -> Result<()>) -> Result<()> {
        self.transact(change)
    }

    fn transact<T>(&self, change: impl FnOnce(&mut Value) -> Result<T>) -> Result<T> {
        let mut saved = self.saved.lock().unwrap();
        let _transaction = StateLease::transaction(&self.transaction_path)?;
        self.refresh(&mut saved)?;
        let mut next = saved.value.clone();
        let result = change(&mut next)?;
        if next == saved.value && saved.revision.is_some() {
            return Ok(result);
        }
        normalize(&mut next)?;
        validate(&next)?;
        // If directory fsync fails after rename, the next operation reloads the
        // published revision before it can touch the journal again.
        write_state(&self.path, &next)?;
        saved.revision = state_revision(&self.path)?;
        saved.value = next;
        Ok(result)
    }

    pub fn draft(&self, environment: &str, thread: &str) -> String {
        self.inspect(|saved| {
            saved["drafts"][key(environment, thread)]
                .as_str()
                .unwrap_or("")
                .to_owned()
        })
    }
    pub fn set_draft(&self, environment: &str, thread: &str, text: &str) -> Result<()> {
        ensure!(text.len() <= MAX_DRAFT_BYTES, "draft exceeds 64 KiB");
        let identity = ThreadIdentity::new(environment, thread);
        ensure!(identity.is_valid(), "draft needs exact source identity");
        let key = identity.key();
        self.update(|value| {
            let drafts = object_mut(value, "drafts")?;
            if text.is_empty() {
                drafts.remove(&key);
            } else {
                drafts.insert(key, json!(text));
            }
            Ok(())
        })
    }

    /// Advance the exact form slot and preserve fields from newer clients.
    pub(crate) fn save_launch_form(&self, key: &str, fields: Value) -> Result<()> {
        let Value::Object(mut fields) = fields else {
            bail!("Launch form must be an object");
        };
        self.update(|state| {
            if !state["rustLaunchForms"].is_object() {
                state["rustLaunchForms"] = json!({});
            }
            let form = object_mut(state, "rustLaunchForms")?
                .entry(key)
                .or_insert_with(|| json!({}));
            ensure!(
                !form["batchBinding"].is_object(),
                "Saved task forms are retained for readback and recovery only"
            );
            let revision = form["revision"]
                .as_u64()
                .unwrap_or(0)
                .checked_add(1)
                .context("Launch form revision exhausted")?;
            let form = form
                .as_object_mut()
                .context("Saved launch form is invalid")?;
            for key in ["importedLaunchKey", "importedLaunchDigest"] {
                form.remove(key);
            }
            fields.insert("revision".into(), json!(revision));
            fields.insert("revisionId".into(), json!(new_id()));
            form.extend(fields);
            Ok(())
        })
    }
    /// Discard a reviewed form while its caller holds the exact form lease.
    pub(crate) fn discard_launch_form(&self, key: &str, expected: &Value) -> Result<()> {
        self.update(|value| {
            ensure!(
                !PendingLane::ALL.into_iter().any(|lane| {
                    value[lane.key()].as_object().is_some_and(|pending| {
                        pending
                            .values()
                            .any(|record| record["rustLaunchFormKey"] == key)
                    })
                }),
                "An unresolved operation uses this form. Open Recovery before discarding it."
            );
            let forms = object_mut(value, "rustLaunchForms")?;
            ensure!(
                forms.get(key) == Some(expected),
                "Saved form changed; reopen it before discarding"
            );
            forms.remove(key);
            Ok(())
        })
    }
    pub fn clear_draft_if_equal(&self, environment: &str, thread: &str, text: &str) -> Result<()> {
        self.update(|value| {
            let drafts = object_mut(value, "drafts")?;
            if drafts
                .get(&key(environment, thread))
                .and_then(Value::as_str)
                == Some(text)
            {
                drafts.remove(&key(environment, thread));
            }
            Ok(())
        })
    }
    pub fn pending(&self, environment: &str, lane: PendingLane) -> Option<Value> {
        self.inspect(|saved| {
            let mut records = pending_in_environment(saved, environment, lane);
            let (_, record) = records.next()?;
            records.next().is_none().then(|| record.clone())
        })
    }
    pub(crate) fn pending_for_thread(
        &self,
        environment: &str,
        thread: &str,
        lane: PendingLane,
    ) -> Option<Value> {
        self.inspect(|saved| {
            pending_in_environment(saved, environment, lane)
                .find(|(_, record)| record["threadId"] == thread)
                .map(|(_, record)| record.clone())
        })
    }
    pub(crate) fn pending_exact(
        &self,
        environment: &str,
        lane: PendingLane,
        id: &str,
    ) -> Option<Value> {
        self.inspect(|saved| {
            pending_slot(saved, environment, lane, id)
                .ok()
                .map(|(_, record)| record.clone())
        })
    }
    pub(crate) fn claim_operation(&self, record: &Value, lane: PendingLane) -> Result<StateLease> {
        let environment = record["environmentId"]
            .as_str()
            .context("Operation needs an environment")?;
        let operation = validate_record(environment, record)?;
        if operation.is_launch()
            && let Some(form) = record["rustLaunchFormKey"].as_str()
        {
            validate_launch_source(environment, form, record)?;
            return StateLease::source(
                &self.path,
                "pending-launch",
                form,
                "An action on this launch form is still awaiting acknowledgement",
            );
        }
        let thread = record["threadId"]
            .as_str()
            .context("Operation needs a thread")?;
        StateLease::source(
            &self.path,
            lane.key(),
            &key(environment, thread),
            "An action on this conversation is still awaiting acknowledgement",
        )
    }
    /// Return the unique original slot, including old Stop records in Ordinary.
    pub(crate) fn recovery_lane(&self, environment: &str, id: &str) -> Option<PendingLane> {
        self.inspect(|saved| {
            let mut lanes = PendingLane::ALL.into_iter().flat_map(|lane| {
                pending_in_environment(saved, environment, lane)
                    .filter(|(_, record)| record["id"] == id)
                    .map(move |_| lane)
            });
            lanes.next().filter(|_| lanes.next().is_none())
        })
    }
    pub fn has_pending(&self) -> bool {
        self.inspect(|saved| {
            PendingLane::ALL
                .into_iter()
                .any(|lane| saved[lane.key()].as_object().is_some_and(|v| !v.is_empty()))
        })
    }
    pub(crate) fn recovery_count(&self) -> usize {
        self.inspect(|saved| {
            let count = |value: &Value| value.as_object().map_or(0, Map::len);
            PendingLane::ALL
                .into_iter()
                .map(|lane| count(&saved[lane.key()]))
                .sum::<usize>()
                + identity::COLLECTIONS
                    .into_iter()
                    .map(|collection| count(&saved[identity::UNBOUND][collection]))
                    .sum::<usize>()
        })
    }
    pub fn pending_records(&self) -> Vec<PendingRecord> {
        let mut records: Vec<_> = self.inspect(|saved| {
            PendingLane::ALL
                .into_iter()
                .flat_map(|lane| {
                    saved[lane.key()]
                        .as_object()
                        .into_iter()
                        .flat_map(|values| values.values())
                        .filter_map(move |record| {
                            Some(PendingRecord {
                                environment_id: record["environmentId"].as_str()?.to_owned(),
                                lane,
                                record: record.clone(),
                            })
                        })
                })
                .collect()
        });
        records.sort_by(|a, b| (&a.environment_id, a.lane).cmp(&(&b.environment_id, b.lane)));
        records
    }
    /// Refuses replacement of any unresolved operation, even if its ID is reused.
    pub fn save_pending(&self, environment: &str, lane: PendingLane, record: Value) -> Result<()> {
        self.stage_pending(environment, lane, record, false)
    }

    /// Persist a new send and its recall before starting a separate next draft.
    /// A rejection may retire the operation, but never its recoverable human text.
    pub fn save_send_detaching_draft(&self, environment: &str, record: Value) -> Result<()> {
        self.stage_pending(environment, PendingLane::Ordinary, record, true)
    }

    fn stage_pending(
        &self,
        environment: &str,
        lane: PendingLane,
        record: Value,
        detach_draft: bool,
    ) -> Result<()> {
        let op = validate_record(environment, &record)?;
        let source = ThreadIdentity::new(
            environment,
            record["threadId"]
                .as_str()
                .context("Operation needs a thread")?,
        );
        let thread = source.thread.as_str();
        ensure!(
            lane != PendingLane::Stop || op == Mutation::Stop,
            "only Stop may use the reserved recovery lane"
        );
        ensure!(
            lane != PendingLane::Ordinary || op != Mutation::Stop,
            "new Stop operations must use the reserved recovery lane"
        );
        let source_key = source.key();
        self.update(|value| {
            if let Some((_, existing)) = pending_in_environment(value, environment, lane)
                .find(|(_, existing)| existing["threadId"] == thread)
            {
                ensure!(
                    !detach_draft && existing == &record,
                    "This conversation has an unresolved action. Open Recovery before sending another."
                );
                return Ok(());
            }
            ensure!(
                !PendingLane::ALL.into_iter().any(|lane| {
                    pending_in_environment(value, environment, lane)
                        .any(|(_, existing)| existing["id"] == record["id"])
                }),
                "Another saved action already uses this operation ID"
            );
            if op.is_launch()
                && let Some(form_key) = record["rustLaunchFormKey"].as_str()
            {
                validate_launch_source(environment, form_key, &record)?;
                ensure!(
                    !pending_in_environment(value, environment, PendingLane::Ordinary)
                        .any(|(_, old)| old["rustLaunchFormKey"] == form_key),
                    "This launch form has an unresolved action. Open Recovery before submitting it again."
                );
                let form = value["rustLaunchForms"].get(form_key)
                    .context("The reviewed launch form is no longer saved")?;
                ensure!(
                    record["rustLaunchFormDigest"] == form_digest(form)?,
                    "The saved launch form changed; review it before creating"
                );
            }
            if op == Mutation::Stop {
                ensure!(
                    !pending_in_environment(value, environment, PendingLane::Ordinary)
                        .any(|(_, old)| old["threadId"] == thread && old["op"] == "stop"),
                    "An older Stop remains saved for this conversation. Recover its exact identity first."
                );
            }
            if detach_draft || op == Mutation::UploadImage {
                images::bind_images(value, &source_key, &record)?;
            }
            if detach_draft {
                let message = record["message"].as_str().context("send needs text")?;
                ensure!(
                    op == Mutation::Send && value["drafts"][&source_key].as_str().unwrap_or("") == message,
                    "submitted draft changed; preserve it before sending"
                );
                remember_prompt(value, environment, thread, "attempt", message)?;
                object_mut(value, "drafts")?.remove(&source_key);
            }
            update_batch_receipt(value, &record, "Needs recovery")?;
            object_mut(value, lane.key())?
                .insert(pending_source_key(&source_key, detach_draft), record);
            Ok(())
        })
    }
    /// Validate the exact originally saved request again while holding its lane.
    pub(crate) fn verify_pending(
        &self,
        environment: &str,
        lane: PendingLane,
        id: &str,
        record: &Value,
    ) -> Result<()> {
        let mut saved = self.saved.lock().unwrap();
        self.refresh(&mut saved)?;
        let (_, current) = pending_slot(&saved.value, environment, lane, id)?;
        ensure!(current == record, "Saved action changed; reopen Recovery");
        Ok(())
    }

    /// Clear only the exact reviewed record. A live worker retains its lane.
    pub(crate) fn clear_pending_reviewed(&self, lane: PendingLane, record: &Value) -> Result<()> {
        let _operation = self.claim_operation(record, lane)?;
        let environment = record["environmentId"]
            .as_str()
            .context("Operation needs an environment")?;
        let id = record["id"].as_str().context("Operation needs an ID")?;
        self.update(|value| {
            let (slot, current) = pending_slot(value, environment, lane, id)?;
            ensure!(current == record, "Saved action changed; reopen Recovery");
            let slot = slot.to_owned();
            images::release_images(value, record);
            object_mut(value, lane.key())?.remove(&slot);
            Ok(())
        })
    }
    /// Only a definite rejection (or an explicitly reviewed local-clear action) may call this.
    pub fn clear_pending(&self, environment: &str, lane: PendingLane, id: &str) -> Result<()> {
        let record = self
            .pending_exact(environment, lane, id)
            .context("No matching saved action to clear")?;
        self.clear_pending_reviewed(lane, &record)
    }
    pub fn reject_pending(&self, environment: &str, lane: PendingLane, id: &str) -> Result<()> {
        self.update(|value| {
            let (slot, old) = pending_slot(value, environment, lane, id)?;
            let (slot, old) = (slot.to_owned(), old.clone());
            images::release_images(value, &old);
            update_batch_receipt(value, &old, "Remaining draft")?;
            object_mut(value, lane.key())?.remove(&slot);
            Ok(())
        })
    }
    /// Atomically retire this exact operation and only its unchanged submitted draft.
    pub fn acknowledge(
        &self,
        environment: &str,
        lane: PendingLane,
        id: &str,
        thread: &str,
        message: &str,
    ) -> Result<()> {
        self.acknowledge_preserving_draft(environment, lane, id, thread, message, None)
    }

    /// A newer cached edit, including a same-byte replacement, is committed in
    /// the same fsynced transaction as acknowledgement and override retirement.
    /// `None` retains the ordinary exact-submitted-draft clearing semantics.
    pub fn acknowledge_preserving_draft(
        &self,
        environment: &str,
        lane: PendingLane,
        id: &str,
        thread: &str,
        message: &str,
        draft_after_ack: Option<&str>,
    ) -> Result<()> {
        self.acknowledge_operation(
            environment,
            lane,
            id,
            thread,
            message,
            draft_after_ack.map_or(
                DraftAcknowledgement::ClearSubmitted,
                DraftAcknowledgement::Replace,
            ),
        )
    }

    pub(crate) fn acknowledge_operation(
        &self,
        environment: &str,
        lane: PendingLane,
        id: &str,
        thread: &str,
        message: &str,
        draft: DraftAcknowledgement<'_>,
    ) -> Result<()> {
        ensure!(
            !matches!(draft, DraftAcknowledgement::Replace(text) if text.len() > MAX_DRAFT_BYTES),
            "draft exceeds 64 KiB"
        );
        let mut retired_images = Vec::new();
        self.update(|value| {
            let (slot, old) = pending_slot(value, environment, lane, id)?;
            let slot = slot.to_owned();
            let old = old.clone();
            ensure!(
                thread.is_empty() || old["threadId"] == thread,
                "saved operation identity changed; refusing another action's acknowledgement"
            );
            let op = old["op"]
                .as_str()
                .and_then(Mutation::parse)
                .context("unsupported saved operation")?;
            object_mut(value, lane.key())?.remove(&slot);
            if op == Mutation::Send {
                if let Some(rows) = value["draftImages"]
                    .get_mut(key(environment, thread))
                    .and_then(Value::as_object_mut)
                {
                    rows.retain(|generation, row| {
                        if row["sendOperation"] == id {
                            retired_images.push(generation.clone());
                            false
                        } else {
                            true
                        }
                    });
                }
                if !message.is_empty() && old["message"] == message {
                    remember_prompt(value, environment, thread, "sent", message)?;
                }
                let overrides = object_mut(value, "modelOverrides")?;
                let override_key = key(environment, thread);
                if overrides.get(&override_key).is_some_and(|v| {
                    v["id"] == old["modelOverrideId"] && !old["modelOverrideId"].is_null()
                }) {
                    overrides.remove(&override_key);
                }
            }
            if (op == Mutation::Send
                && matches!(draft, DraftAcknowledgement::ClearSubmitted)
                && !slot.starts_with(DETACHED_DRAFT_PREFIX))
                || op == Mutation::Launch
            {
                let draft_thread = if op == Mutation::Launch {
                    format!("\0new/{thread}")
                } else {
                    thread.into()
                };
                let drafts = object_mut(value, "drafts")?;
                if !message.is_empty()
                    && drafts
                        .get(&key(environment, &draft_thread))
                        .and_then(Value::as_str)
                        == Some(message)
                {
                    drafts.remove(&key(environment, &draft_thread));
                }
            }
            if op.is_launch() {
                if let Some(form_key) = old["rustLaunchFormKey"].as_str() {
                    validate_launch_source(environment, form_key, &old)?;
                    if let Some(form) = value["rustLaunchForms"].get(form_key) {
                        let hash = form_digest(form)?;
                        if old["rustLaunchFormDigest"] == hash {
                            value["rustLaunchForms"]
                                .as_object_mut()
                                .unwrap()
                                .remove(form_key);
                        }
                    }
                }
                let source = old["formSource"].as_str().unwrap_or(thread);
                clear_matching_launch(value, environment, source, &old)?;
                if old["compactMessageDraft"] == true {
                    clear_matching_launch(value, "t3oxide-client", "new-message", &old)?;
                }
                if let Some(imported_key) = old["importedLaunchKey"].as_str() {
                    let source = ThreadIdentity::imported_launch(environment, imported_key)
                        .context(
                            "imported launch acknowledgement has a different original source",
                        )?;
                    let form_key = source.key();
                    if let Some(form) = value["launchDrafts"].get(&form_key).cloned() {
                        let hash = format!("{:x}", Sha256::digest(serde_json::to_vec(&form)?));
                        if old["importedLaunchDigest"] == hash {
                            object_mut(value, "launchDrafts")?.remove(&form_key);
                            let draft_key =
                                key(&source.environment, &format!("\0new/{}", source.thread));
                            if value["drafts"][&draft_key] == form["message"] {
                                object_mut(value, "drafts")?.remove(&draft_key);
                            }
                        }
                    }
                }
                update_batch_receipt(value, &old, "Acknowledged")?;
                advance_batch_draft(value, &old)?;
            }
            if let DraftAcknowledgement::Replace(text) = draft {
                ensure!(
                    op == Mutation::Send,
                    "only a human send acknowledgement can retain a newer composer draft"
                );
                let drafts = object_mut(value, "drafts")?;
                if text.is_empty() {
                    drafts.remove(&key(environment, thread));
                } else {
                    drafts.insert(key(environment, thread), json!(text));
                }
            }
            Ok(())
        })?;
        for generation in retired_images {
            // A committed native acknowledgement must survive a local unlink failure.
            let _ = self.remove_sent_blob(&generation);
        }
        Ok(())
    }

    pub fn remember_prompt(
        &self,
        environment: &str,
        thread: &str,
        kind: &str,
        text: &str,
    ) -> Result<()> {
        self.update(|value| remember_prompt(value, environment, thread, kind, text))
    }
}

const THREAD_PENDING_PREFIX: &str = "\0thread/";
const DETACHED_DRAFT_PREFIX: &str = "\0detached-draft/";
const MAX_THREAD_PENDING_PER_LANE: usize = 40;

fn pending_source_key(source: &str, detached: bool) -> String {
    let prefix = if detached {
        DETACHED_DRAFT_PREFIX
    } else {
        THREAD_PENDING_PREFIX
    };
    format!("{prefix}{source}")
}

fn validate_launch_source(environment: &str, key: &str, record: &Value) -> Result<()> {
    let ids: Vec<String> = serde_json::from_str(key).context("invalid saved launch form source")?;
    ensure!(
        valid_launch_form_ids(&ids)
            && ids[1] == environment
            && record["projectId"] == ids[2]
            && serde_json::to_string(&ids)? == key,
        "launch form source differs from the saved action"
    );
    Ok(())
}

fn form_digest(form: &Value) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(serde_json::to_vec(form)?)))
}

fn pending_in_environment<'a>(
    value: &'a Value,
    environment: &str,
    lane: PendingLane,
) -> impl Iterator<Item = (&'a str, &'a Value)> {
    value[lane.key()]
        .as_object()
        .into_iter()
        .flatten()
        .filter(move |(_, record)| record["environmentId"] == environment)
        .map(|(slot, record)| (slot.as_str(), record))
}

fn pending_slot<'a>(
    value: &'a Value,
    environment: &str,
    lane: PendingLane,
    id: &str,
) -> Result<(&'a str, &'a Value)> {
    let mut matches =
        pending_in_environment(value, environment, lane).filter(|(_, record)| record["id"] == id);
    let exact = matches.next().context("No matching saved action")?;
    ensure!(
        matches.next().is_none(),
        "Saved action identity is ambiguous"
    );
    Ok(exact)
}

fn observed_generation<'a>(saved: &'a Value, environment: &str, thread: &str) -> Option<&'a str> {
    observed_activity(saved, environment, thread)?["generation"].as_str()
}

fn observed_activity<'a>(saved: &'a Value, environment: &str, thread: &str) -> Option<&'a Value> {
    saved["threadActivity"]
        .as_array()?
        .iter()
        .rev()
        .find(|event| event["environmentId"] == environment && event["threadId"] == thread)
}

fn activity_changed(
    previous: Option<&Value>,
    generation: &str,
    at: Option<OffsetDateTime>,
) -> bool {
    let Some(previous) = previous else {
        return true;
    };
    let previous_at = previous["at"]
        .as_str()
        .and_then(|value| OffsetDateTime::parse(value, &Rfc3339).ok());
    if previous_at.is_some() && at < previous_at {
        return false;
    }
    previous["generation"] != generation || (at.is_some() && previous_at.is_none())
}

fn thread_unread(saved: &Value, environment: &str, thread: &str, generation: Option<&str>) -> bool {
    let generation = generation.or_else(|| observed_generation(saved, environment, thread));
    !["threadReads", "completionReads"].iter().any(|field| {
        saved[*field].as_array().is_some_and(|reads| {
            reads.iter().any(|read| {
                read["environmentId"] == environment
                    && read["threadId"] == thread
                    && generation.is_none_or(|generation| read["generation"] == generation)
            })
        })
    })
}

fn read_scratchpad(value: &Value) -> Result<Scratchpad> {
    value.get("scratchpad").map_or_else(
        || Ok(Scratchpad::default()),
        |saved| Scratchpad::deserialize(saved).context("invalid saved scratchpad"),
    )
}

fn validate_scratchpad_text(text: &str) -> Result<()> {
    ensure!(
        text.len() <= MAX_DRAFT_BYTES
            && text.bytes().filter(|byte| *byte == b'\n').count() < MAX_EDITOR_LINES,
        "scratchpad text exceeds editor limits"
    );
    Ok(())
}

fn scratchpad_value(value: &mut Value) -> &mut Value {
    value
        .as_object_mut()
        .expect("validated client state is an object")
        .entry("scratchpad")
        .or_insert_with(|| json!({"draft":{"revision":0,"text":""},"entries":[]}))
}

fn append_scratchpad_entry(value: &mut Value, kind: &str, text: &str) -> Result<()> {
    let entries = scratchpad_value(value)["entries"]
        .as_array_mut()
        .context("invalid scratchpad backlog")?;
    ensure!(
        entries.len() < MAX_SCRATCHPAD_ENTRIES,
        "Scratchpad backlog is full; draft preserved"
    );
    entries.push(json!({"id": new_id(), "kind": kind, "text": text}));
    Ok(())
}

fn replace_scratchpad_draft(value: &mut Value, revision: u64, text: &str) -> Result<()> {
    let revision = revision
        .checked_add(1)
        .context("scratchpad revision exhausted")?;
    let draft = &mut scratchpad_value(value)["draft"];
    draft["revision"] = json!(revision);
    draft["text"] = json!(text);
    Ok(())
}

fn normalize(value: &mut Value) -> Result<()> {
    let root = value.as_object_mut().context("state must be an object")?;
    ensure!(
        root.get("drafts").is_some_and(Value::is_object)
            && root.get("pending").is_some_and(Value::is_object),
        "unsupported saved state; drafts/actions preserved"
    );
    for name in [
        "draftImages",
        "pendingStops",
        "modelOverrides",
        "modelPresets",
        "launchDrafts",
        "batchReceipts",
    ] {
        if root.get(name).is_none_or(Value::is_null) {
            root.insert(name.into(), json!({}));
        }
    }
    if root.get("promptHistory").is_none_or(Value::is_null) {
        root.insert("promptHistory".into(), json!([]));
    }
    if root.get("completionReads").is_none_or(Value::is_null) {
        root.insert("completionReads".into(), json!([]));
    }
    if root.get("threadReads").is_none_or(Value::is_null) {
        root.insert("threadReads".into(), json!([]));
    }
    if root.get("threadActivity").is_none_or(Value::is_null) {
        root.insert("threadActivity".into(), json!([]));
    }
    Ok(())
}

fn validate_record(environment: &str, record: &Value) -> Result<Mutation> {
    ensure!(
        valid_id(environment, 4096) && record.is_object() && record["environmentId"] == environment,
        "saved operation environment does not match its key"
    );
    for field in ["id", "threadId", "op"] {
        ensure!(
            record[field].as_str().is_some_and(|v| valid_id(v, 4096)),
            "saved operation has invalid {field}"
        );
    }
    let op = record["op"]
        .as_str()
        .and_then(Mutation::parse)
        .context("unsupported saved operation")?;
    ensure!(
        serde_json::to_vec(record)?.len() <= MAX_INPUT_BYTES,
        "saved operation exceeds 96 KiB"
    );
    Ok(op)
}

fn validate(value: &Value) -> Result<()> {
    images::validate_images(value)?;
    identity::validate_collections(value)?;
    let scratchpad = read_scratchpad(value)?;
    validate_scratchpad_text(&scratchpad.draft.text)?;
    ensure!(
        scratchpad.entries.len() <= MAX_SCRATCHPAD_ENTRIES,
        "scratchpad backlog limit exceeded"
    );
    let mut entry_ids = HashSet::new();
    for entry in &scratchpad.entries {
        validate_scratchpad_text(&entry.text)?;
        ensure!(
            valid_id(&entry.id, 128) && entry_ids.insert(&entry.id),
            "invalid scratchpad entry identity"
        );
    }
    let observed = value["threadActivity"]
        .as_array()
        .context("invalid thread activity")?;
    ensure!(
        observed.len() <= MAX_THREAD_READS,
        "thread activity limit exceeded"
    );
    let mut sources = HashSet::new();
    for event in observed {
        let environment = event["environmentId"].as_str().unwrap_or("");
        let thread = event["threadId"].as_str().unwrap_or("");
        let generation = event["generation"].as_str().unwrap_or("");
        ensure!(
            valid_id(environment, 4096)
                && valid_id(thread, 4096)
                && generation.len() == 64
                && generation
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
                && event.get("at").is_none_or(|at| at
                    .as_str()
                    .is_some_and(|value| OffsetDateTime::parse(value, &Rfc3339).is_ok()))
                && sources.insert((environment, thread)),
            "invalid thread activity identity"
        );
    }
    let thread_reads = value["threadReads"]
        .as_array()
        .context("invalid thread reads")?;
    ensure!(
        thread_reads.len() <= MAX_THREAD_READS,
        "thread read limit exceeded"
    );
    let mut seen = HashSet::new();
    for read in thread_reads {
        let environment = read["environmentId"].as_str().unwrap_or("");
        let thread = read["threadId"].as_str().unwrap_or("");
        let generation = read["generation"].as_str();
        ensure!(
            valid_id(environment, 4096)
                && valid_id(thread, 4096)
                && (read["generation"].is_null()
                    || generation.is_some_and(|generation| {
                        generation.len() == 64
                            && generation
                                .bytes()
                                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
                    }))
                && seen.insert((environment, thread, generation)),
            "invalid thread read identity"
        );
    }
    let reads = value["completionReads"]
        .as_array()
        .context("invalid completion reads")?;
    ensure!(reads.len() <= 512, "completion read limit exceeded");
    let mut seen = HashSet::new();
    for read in reads {
        let environment = read["environmentId"].as_str().unwrap_or("");
        let thread = read["threadId"].as_str().unwrap_or("");
        let generation = read["generation"].as_str().unwrap_or("");
        ensure!(
            valid_id(environment, 4096)
                && valid_id(thread, 4096)
                && generation.len() == 64
                && generation
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
                && seen.insert((environment, thread, generation)),
            "invalid completion read identity"
        );
    }
    let drafts = object(value, "drafts")?;
    ensure!(
        drafts.len() <= 40,
        "saved state exceeds 40 draft slots; preserve existing text"
    );
    for text in drafts.values().chain(legacy_values(value, "drafts")) {
        ensure!(
            text.as_str().is_some_and(|v| v.len() <= MAX_DRAFT_BYTES),
            "invalid or oversized saved draft"
        );
    }
    for lane in PendingLane::ALL {
        let records = object(value, lane.key())?;
        ensure!(
            records.len() <= 8 + MAX_THREAD_PENDING_PER_LANE,
            "saved state exceeds operation limits"
        );
        let mut legacy_slots = 0;
        let mut sources = HashSet::new();
        for (slot, record) in records {
            let environment = record["environmentId"]
                .as_str()
                .context("saved operation needs an exact environment")?;
            let op = validate_record(environment, record)?;
            let thread = record["threadId"]
                .as_str()
                .context("saved operation needs an exact thread")?;
            if slot == environment {
                legacy_slots += 1;
            } else {
                let detached = slot.starts_with(DETACHED_DRAFT_PREFIX);
                ensure!(
                    slot == &pending_source_key(&key(environment, thread), detached)
                        && (!detached || op == Mutation::Send),
                    "saved operation scope does not match its exact source"
                );
            }
            ensure!(
                (lane != PendingLane::Stop || op == Mutation::Stop)
                    && sources.insert((environment, thread)),
                "invalid or duplicate saved operation lane"
            );
        }
        ensure!(
            legacy_slots <= 8 && records.len() - legacy_slots <= MAX_THREAD_PENDING_PER_LANE,
            "saved state exceeds operation limits"
        );
    }
    let launches = object(value, "launchDrafts")?;
    ensure!(launches.len() <= 40, "launch draft limit exceeded");
    for draft in launches
        .values()
        .chain(legacy_values(value, "launchDrafts"))
    {
        ensure!(draft.is_object(), "invalid launch draft identity");
        for (field, limit) in [
            ("title", 512),
            ("message", MAX_DRAFT_BYTES),
            ("projectId", 4096),
            ("workspace", 4096),
            ("runtimeMode", 64),
            ("interactionMode", 64),
        ] {
            ensure!(
                draft
                    .get(field)
                    .is_none_or(|v| v.as_str().is_some_and(|s| s.len() <= limit)),
                "invalid launch draft {field}"
            );
        }
        if let Some(strategy) = draft.get("workspaceStrategy").filter(|v| !v.is_null()) {
            validate_workspace(strategy)?;
        }
        if let Some(selection) = draft.get("selection").filter(|v| !v.is_null()) {
            validate_selection(selection)?;
        }
    }
    let overrides = object(value, "modelOverrides")?;
    ensure!(overrides.len() <= 40, "model override limit exceeded");
    for v in overrides
        .values()
        .chain(legacy_values(value, "modelOverrides"))
    {
        ensure!(
            v["id"].as_str().is_some_and(|s| valid_id(s, 128)),
            "invalid saved model override identity"
        );
        validate_selection(&v["selection"])?;
    }
    let presets = object(value, "modelPresets")?;
    ensure!(
        presets.len() <= 8,
        "model preset environment limit exceeded"
    );
    for (environment, list) in presets {
        ensure!(valid_id(environment, 4096), "invalid preset environment");
        let list = list.as_array().context("presets must be a list")?;
        ensure!(list.len() <= 32, "preset limit exceeded");
        let mut seen = HashSet::new();
        for preset in list {
            let name = preset["name"].as_str().context("missing preset name")?;
            ensure!(
                valid_id(name, 80) && seen.insert(name.to_lowercase()),
                "invalid or duplicate preset name"
            );
            validate_selection(&preset["selection"])?;
        }
    }
    if let Some(destination) = value.get("creationDestination").filter(|v| !v.is_null()) {
        for field in ["profileId", "environmentId"] {
            ensure!(
                destination[field]
                    .as_str()
                    .is_some_and(|s| valid_id(s, 4096)),
                "creation destination needs exact source identities"
            );
        }
        ensure!(
            destination.get("projectId").is_none_or(|v| v
                .as_str()
                .is_some_and(|s| s.is_empty() || valid_id(s, 4096))),
            "invalid destination project"
        );
    }
    if let Some(preferences) = value.get("browserPreferences").filter(|v| !v.is_null()) {
        let ids = preferences["profileIds"]
            .as_array()
            .context("browser profile scope must be a list")?;
        let mut seen = HashSet::new();
        ensure!(ids.len() <= 40, "browser preference limit exceeded");
        for id in ids {
            ensure!(
                id.as_str()
                    .is_some_and(|s| valid_id(s, 4096) && seen.insert(s)),
                "invalid or duplicate browser profile scope"
            );
        }
        let last = preferences
            .get("lastProfileId")
            .and_then(Value::as_str)
            .unwrap_or("");
        ensure!(
            last.is_empty() || seen.contains(last),
            "last browser profile must belong to selected scope"
        );
    }
    let history = value["promptHistory"]
        .as_array()
        .context("prompt history must be a list")?;
    // Imports may retain two interrupted checkpoints. New recall is compacted to 24.
    validate_prompt_entries(history, 48, 1024 * 1024)?;
    let receipts = object(value, "batchReceipts")?;
    ensure!(receipts.len() <= 16, "batch receipt limit exceeded");
    for (id, receipt) in receipts {
        validate_batch_receipt(id, receipt)?;
    }
    if let Some(positions) = value.get("reviewPositions").filter(|v| !v.is_null()) {
        let positions = positions
            .as_array()
            .context("review positions must be a list")?;
        ensure!(positions.len() <= 64, "review position limit exceeded");
        let mut seen = HashSet::new();
        for position in positions {
            for field in [
                "profileId",
                "environmentId",
                "projectId",
                "threadId",
                "digest",
            ] {
                ensure!(
                    position[field].as_str().is_some_and(|s| valid_id(s, 4096)),
                    "review position needs exact source/hash identity"
                );
            }
            ensure!(
                position["digest"].as_str().unwrap().len() == 64
                    && position["offset"].as_u64().is_some_and(|v| v <= 1_000_000),
                "invalid review position"
            );
            ensure!(
                seen.insert(format!(
                    "{}\0{}\0{}\0{}",
                    position["profileId"],
                    position["environmentId"],
                    position["projectId"],
                    position["threadId"]
                )),
                "duplicate review position"
            );
        }
    }
    if let Some(preferences) = value.get("inboxPreferences") {
        validate_inbox_preferences(preferences)?;
    }
    if let Some(forms) = value.get("rustLaunchForms") {
        let forms = forms
            .as_object()
            .context("launch forms must be an object")?;
        ensure!(
            forms.len() <= 40,
            "launch form limit exceeded; existing drafts preserved"
        );
        for (key, form) in forms {
            let ids: Vec<String> =
                serde_json::from_str(key).context("launch form needs exact source identity")?;
            ensure!(
                valid_launch_form_ids(&ids)
                    && serde_json::to_string(&ids)? == *key
                    && form["projectId"] == ids[2],
                "invalid launch form source"
            );
            ensure!(
                form["title"].as_str().is_some_and(|s| s.len() <= 512)
                    && form["message"]
                        .as_str()
                        .is_some_and(|s| s.len() <= MAX_DRAFT_BYTES),
                "oversized launch form text"
            );
            if !form["selection"].is_null() {
                validate_selection(&form["selection"])?;
            }
            ensure!(
                form["workspace"].is_null()
                    || matches!(form["workspace"].as_str(), Some("local" | "worktree")),
                "invalid staged workspace mode"
            );
            ensure!(
                form.get("revision")
                    .is_none_or(|v| v.as_u64().is_some_and(|n| n <= 9_007_199_254_740_991)),
                "invalid launch form revision"
            );
        }
    }
    if let Some(scope) = value.get("rustBrowserScope") {
        for field in ["profileId", "environmentId", "projectId"] {
            ensure!(
                scope[field].as_str().is_some_and(|id| valid_id(id, 4096)),
                "invalid browsing source"
            );
        }
    }
    if let Some(positions) = value.get("rustReadingPositions") {
        let positions = positions
            .as_object()
            .context("reading coordinates must be an object")?;
        ensure!(positions.len() <= 64, "reading coordinate limit exceeded");
        for (key, position) in positions {
            let ids: Vec<String> =
                serde_json::from_str(key).context("reading coordinate needs exact source")?;
            ensure!(
                ids.len() == 3
                    && ids.iter().all(|id| valid_id(id, 4096))
                    && serde_json::to_string(&ids)? == *key,
                "invalid reading source"
            );
            ensure!(
                position["rowKey"]
                    .as_str()
                    .is_some_and(|s| valid_id(s, 8193))
                    && position["digest"]
                        .as_str()
                        .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                    && position["offset"].as_u64().is_some_and(|n| n <= 1_000_000)
                    && position["width"]
                        .as_u64()
                        .is_some_and(|n| n <= u16::MAX.into())
                    && position["follow"].is_boolean(),
                "invalid bounded reading coordinate"
            );
        }
    }
    Ok(())
}

fn legacy_values<'a>(value: &'a Value, collection: &str) -> impl Iterator<Item = &'a Value> {
    value[identity::UNBOUND][collection]
        .as_object()
        .into_iter()
        .flat_map(|saved| saved.values())
}

/// Local presentation ranks are separate from native task/run disposition.
/// Import the Go sidecar once under its already-held process lock.
fn import_inbox_preferences(source: &Path, value: &mut Value) -> Result<()> {
    let path = PathBuf::from(format!("{}.inbox-v1.json", source.display()));
    if !path.exists() || value.get("inboxPreferences").is_some() {
        return Ok(());
    }
    let preferences: Value = serde_json::from_slice(&read_bounded(&path, 256 * 1024)?)
        .context("invalid original inbox preferences; source preserved")?;
    validate_inbox_preferences(&preferences)?;
    value["inboxPreferences"] = preferences;
    Ok(())
}

pub fn validate_inbox_preferences(value: &Value) -> Result<()> {
    ensure!(
        value["version"] == 1
            && value["revision"]
                .as_u64()
                .is_some_and(|v| v <= 9_007_199_254_740_991),
        "unsupported inbox presentation preferences"
    );
    for (field, count, max_rank, project) in [
        ("taskPriorities", 1000, 3, false),
        ("projectRanks", 200, 200, true),
    ] {
        let ranks = value[field]
            .as_object()
            .context("inbox ranks must be an object")?;
        ensure!(
            ranks.len() <= count,
            "inbox presentation rank limit exceeded"
        );
        for (key, rank) in ranks {
            let ids: Vec<String> =
                serde_json::from_str(key).context("invalid inbox source identity")?;
            ensure!(
                ids.len() == 3
                    && valid_id(&ids[0], 4096)
                    && valid_id(&ids[1], 4096)
                    && (if project {
                        ids[2].is_empty()
                    } else {
                        valid_id(&ids[2], 4096)
                    })
                    && serde_json::to_string(&ids)? == *key,
                "inbox rank needs exact canonical environment/project/thread identity"
            );
            ensure!(
                rank.as_u64().is_some_and(|n| n <= max_rank),
                "invalid inbox presentation rank"
            );
        }
    }
    ensure!(
        serde_json::to_vec(value)?.len() <= 256 * 1024,
        "inbox preferences exceed 256 KiB"
    );
    Ok(())
}

fn validate_batch_receipt(id: &str, receipt: &Value) -> Result<()> {
    ensure!(
        valid_id(id, 4096)
            && receipt["id"] == id
            && receipt["environmentId"]
                .as_str()
                .is_some_and(|s| valid_id(s, 4096)),
        "invalid batch receipt identity"
    );
    ensure!(
        receipt["source"]
            .as_str()
            .is_some_and(|s| s.starts_with("\0file-many/") && s.len() <= 4096),
        "invalid batch source"
    );
    let original = receipt["original"]
        .as_str()
        .context("invalid original batch text")?;
    let items = receipt["items"].as_array().context("invalid batch items")?;
    ensure!(
        original.len() <= 32 * 1024 && !items.is_empty() && items.len() <= 20,
        "batch receipt exceeds its limits"
    );
    ensure!(
        receipt
            .get("pauseReason")
            .is_none_or(|v| v.as_str().is_some_and(|s| s.len() <= 1024)),
        "invalid batch pause reason"
    );
    ensure!(
        receipt["createdAt"]
            .as_str()
            .is_some_and(|s| !s.is_empty() && s.len() <= 128),
        "invalid batch receipt time"
    );
    let mut previous = 0;
    for item in items {
        let start = item["start"].as_u64().context("invalid batch start")? as usize;
        let end = item["end"].as_u64().context("invalid batch end")? as usize;
        ensure!(
            start == previous && end > start && original.get(start..end).is_some(),
            "invalid batch input range"
        );
        previous = end;
        let state = item["state"].as_str().context("invalid batch state")?;
        ensure!(
            matches!(state, "Remaining draft" | "Acknowledged" | "Needs recovery"),
            "invalid batch disposition"
        );
        for field in ["operationId", "environmentId", "projectId", "threadId"] {
            let text = item.get(field).and_then(Value::as_str).unwrap_or("");
            ensure!(
                text.is_empty() || valid_id(text, 4096),
                "invalid batch action identity"
            );
            ensure!(
                state == "Remaining draft" || !text.is_empty(),
                "batch action lacks exact native identity"
            );
        }
    }
    ensure!(
        original
            .get(previous..)
            .is_some_and(|s| s.trim().is_empty()),
        "batch receipt omits human task text"
    );
    Ok(())
}

pub fn validate_selection(selection: &Value) -> Result<()> {
    ensure!(selection.is_object(), "model selection must be an object");
    ensure!(
        selection["instanceId"]
            .as_str()
            .is_some_and(|s| valid_id(s, 4096)),
        "invalid native provider instance"
    );
    ensure!(
        selection["model"]
            .as_str()
            .is_some_and(|s| valid_id(s, 256) && s.trim() == s),
        "invalid native model"
    );
    if let Some(options) = selection.get("options").filter(|v| !v.is_null()) {
        let options = options.as_array().context("model options must be a list")?;
        ensure!(options.len() <= 64, "model option limit exceeded");
        let mut seen = HashSet::new();
        for option in options {
            let id = option["id"]
                .as_str()
                .context("model option needs identity")?;
            ensure!(
                valid_id(id, 128) && seen.insert(id),
                "invalid or duplicate model option"
            );
            ensure!(
                option["value"].is_boolean()
                    || option["value"].as_str().is_some_and(|s| valid_id(s, 1024)),
                "unsupported model option value"
            );
        }
    }
    ensure!(
        serde_json::to_vec(selection)?.len() <= 16 * 1024,
        "model selection exceeds 16 KiB"
    );
    Ok(())
}
pub fn validate_workspace(value: &Value) -> Result<()> {
    match value["type"].as_str() {
        Some("root") => ensure!(
            value.get("baseRef").is_none_or(|v| v == ""),
            "root workspace cannot carry a base ref"
        ),
        Some("worktree") => ensure!(
            value["baseRef"].as_str().is_some_and(|s| valid_id(s, 4096)
                && s.trim() == s
                && !s.contains(['\0', '\r', '\n'])),
            "worktree needs exact base ref"
        ),
        _ => bail!("invalid native workspace strategy"),
    }
    Ok(())
}

fn prepare_parent(path: &Path) -> Result<&Path> {
    let directory = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(directory)?;
    Ok(directory)
}

fn state_revision(path: &Path) -> Result<Option<StateRevision>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            ensure!(metadata.is_file(), "state must be a regular file");
            Ok(Some(StateRevision::from(&metadata)))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).context("Reading client state revision"),
    }
}

fn read_state(path: &Path) -> Result<(Value, StateRevision)> {
    read_json_record(path, MAX_STATE_BYTES)
        .with_context(|| format!("preserve and repair invalid state {}", path.display()))
}

fn read_json_record(path: &Path, limit: usize) -> Result<(Value, StateRevision)> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let metadata = file.metadata()?;
    ensure!(metadata.is_file(), "saved data must be a regular file");
    ensure!(
        metadata.len() <= limit as u64,
        "saved data exceeds its byte limit"
    );
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= limit, "saved data exceeds its byte limit");
    let value = serde_json::from_slice(&bytes)?;
    Ok((value, StateRevision::from(&metadata)))
}

fn write_state(path: &Path, value: &Value) -> Result<()> {
    let mut encoded = serde_json::to_vec(value)?;
    encoded.push(b'\n');
    ensure!(
        encoded.len() <= MAX_STATE_BYTES,
        "saved drafts/actions exceed 2 MiB; previous state preserved"
    );
    atomic_write(path, &encoded)
}

fn atomic_write(path: &Path, encoded: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let temp = parent.join(format!(".t3oxide-state-{}", new_id()));
    let result = (|| -> Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)?;
        file.write_all(encoded)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)?;
        File::open(parent)?.sync_all()?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result.context("could not save drafts/recovery state")
}

fn prompt_entry(environment: &str, thread: &str, kind: &str, text: &str) -> Value {
    let id = format!(
        "{:x}",
        Sha256::digest(format!("{environment}\0{thread}\0{kind}\0{text}").as_bytes())
    );
    json!({"id":id,"environment":environment,"thread":thread,"kind":kind,"text":text})
}
fn validate_prompt_entries(entries: &[Value], count: usize, bytes: usize) -> Result<()> {
    ensure!(entries.len() <= count, "prompt recall count exceeded");
    let mut size = 0;
    let mut seen = HashSet::new();
    for entry in entries {
        let text = entry["text"].as_str().context("invalid prompt text")?;
        size += text.len();
        ensure!(
            text.len() <= MAX_DRAFT_BYTES
                && entry["environment"].is_string()
                && entry["thread"].is_string()
                && matches!(entry["kind"].as_str(), Some("sent" | "attempt" | "cleared")),
            "invalid prompt recall entry"
        );
        ensure!(
            entry["id"].as_str().is_some_and(|s| seen.insert(s)),
            "duplicate prompt recall identity"
        );
        ensure!(
            entry["environment"].as_str().is_some_and(|s| !s.is_empty())
                && entry["thread"].as_str().is_some_and(|s| !s.is_empty()),
            "missing prompt recall source"
        );
        ensure!(
            entry
                == &prompt_entry(
                    entry["environment"].as_str().unwrap(),
                    entry["thread"].as_str().unwrap(),
                    entry["kind"].as_str().unwrap(),
                    text
                ),
            "prompt recall identity mismatch"
        );
    }
    ensure!(size <= bytes, "prompt recall byte limit exceeded");
    Ok(())
}
fn remember_prompt(
    value: &mut Value,
    environment: &str,
    thread: &str,
    kind: &str,
    text: &str,
) -> Result<()> {
    if text.is_empty() {
        return Ok(());
    }
    ensure!(
        matches!(kind, "sent" | "attempt" | "cleared") && text.len() <= MAX_DRAFT_BYTES,
        "invalid prompt recall"
    );
    let entry = prompt_entry(environment, thread, kind, text);
    let old = value["promptHistory"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut entries = vec![entry.clone()];
    let mut size = text.len();
    for existing in old {
        if existing["id"] == entry["id"] {
            continue;
        }
        let next_size = existing["text"].as_str().unwrap_or("").len();
        if entries.len() >= 24 || size + next_size > 512 * 1024 {
            break;
        }
        size += next_size;
        entries.push(existing);
    }
    value["promptHistory"] = json!(entries);
    Ok(())
}
fn import_prompt_sidecar(source: &Path, main: &[u8], value: &mut Value) -> Result<()> {
    let path = PathBuf::from(format!("{}.prompts.json", source.display()));
    if !path.exists() {
        return Ok(());
    }
    let saved: Value = serde_json::from_slice(&read_bounded(&path, 6 * 1024 * 1024)?)?;
    ensure!(
        saved["version"] == 1,
        "unsupported prompt recall checkpoint; original preserved"
    );
    let committed = saved["committed"]
        .as_array()
        .context("invalid committed prompt recall")?;
    let prepared = saved
        .get("prepared")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    validate_prompt_entries(committed, 48, 1024 * 1024)?;
    validate_prompt_entries(&prepared, 24, 512 * 1024)?;
    let checkpoint = saved
        .get("stateSHA256")
        .and_then(Value::as_str)
        .unwrap_or("");
    ensure!(
        (checkpoint.is_empty() && prepared.is_empty())
            || (checkpoint.len() == 64 && checkpoint.bytes().all(|b| b.is_ascii_hexdigit())),
        "invalid prepared prompt checkpoint digest"
    );
    let main_entries = value
        .get("promptHistory")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let digest = format!("{:x}", Sha256::digest(main));
    if saved["stateSHA256"].as_str() == Some(&digest) {
        ensure!(
            prepared == main_entries,
            "prepared prompt recall does not match its main transaction"
        );
        return Ok(());
    }
    let confirmed: HashSet<_> = main_entries
        .iter()
        .chain(committed.iter())
        .filter_map(|v| v["id"].as_str())
        .collect();
    let mut entries = main_entries.clone();
    for mut entry in prepared {
        if entry["kind"] == "sent" && !confirmed.contains(entry["id"].as_str().unwrap_or("")) {
            entry = prompt_entry(
                entry["environment"].as_str().unwrap(),
                entry["thread"].as_str().unwrap(),
                "attempt",
                entry["text"].as_str().unwrap(),
            );
        }
        if !entries.iter().any(|v| v["id"] == entry["id"]) {
            entries.push(entry);
        }
    }
    for entry in committed {
        if !entries.iter().any(|v| v["id"] == entry["id"]) {
            entries.push(entry.clone());
        }
    }
    validate_prompt_entries(&entries, 48, 1024 * 1024)?;
    value["promptHistory"] = json!(entries);
    Ok(())
}

fn clear_matching_launch(
    value: &mut Value,
    environment: &str,
    source: &str,
    old: &Value,
) -> Result<()> {
    let form_key = key(environment, source);
    let Some(draft) = value["launchDrafts"].get(&form_key).cloned() else {
        return Ok(());
    };
    let matches = draft["title"] == old["title"]
        && draft["message"] == old["message"]
        && ((old["op"] == "launch" && draft["selection"] == old["modelSelection"])
            || environment == "t3oxide-client"
            || (draft["projectId"] == old["projectId"]
                && draft["nativeDefaultsRevision"] == old["defaultsRevision"]
                && draft["selection"] == old["modelSelection"]
                && draft["workspaceStrategy"] == old["workspaceStrategy"]));
    if matches {
        object_mut(value, "launchDrafts")?.remove(&form_key);
        let message_key = key(environment, &format!("\0new/{source}"));
        let drafts = object_mut(value, "drafts")?;
        if drafts.get(&message_key) == Some(&draft["message"]) {
            drafts.remove(&message_key);
        }
    }
    Ok(())
}
fn update_batch_receipt(value: &mut Value, record: &Value, status: &str) -> Result<()> {
    let Some(batch) = record.get("batchDraft").filter(|v| v.is_object()) else {
        return Ok(());
    };
    let Some(receipt_id) = batch.get("receiptId") else {
        return Ok(());
    };
    let receipt_id = receipt_id
        .as_str()
        .context("invalid saved batch receipt identity")?;
    let receipt = value["batchReceipts"]
        .get_mut(receipt_id)
        .context("saved batch receipt is missing; preserve original action")?;
    let index = batch["itemIndex"]
        .as_u64()
        .context("invalid saved batch item")? as usize;
    let original = receipt["original"]
        .as_str()
        .context("invalid batch original")?
        .to_owned();
    let source = receipt["source"].clone();
    let environment = receipt["environmentId"].clone();
    let items = receipt["items"]
        .as_array_mut()
        .context("invalid batch items")?;
    ensure!(index < items.len(), "invalid saved batch item index");
    let start = items[index]["start"]
        .as_u64()
        .context("invalid batch range")? as usize;
    let end = items[index]["end"]
        .as_u64()
        .context("invalid batch range")? as usize;
    ensure!(
        batch["environment"] == environment
            && batch["source"] == source
            && original
                .get(start..end)
                .is_some_and(|s| batch["consumed"] == s)
            && original.get(start..).is_some_and(|s| batch["before"] == s),
        "saved batch receipt source/input mismatch"
    );
    if status == "Needs recovery" {
        ensure!(
            items[..index]
                .iter()
                .all(|item| item["state"] == "Acknowledged"),
            "earlier batch item is not acknowledged; further filing stays paused"
        );
    }
    let item = &mut items[index];
    ensure!(
        item["operationId"]
            .as_str()
            .is_none_or(|v| v.is_empty() || record["id"] == v),
        "batch receipt belongs to another operation"
    );
    ensure!(
        item["state"] != "Acknowledged" || status == "Acknowledged",
        "acknowledged batch item cannot be replayed"
    );
    item["state"] = json!(status);
    item["operationId"] = record["id"].clone();
    item["environmentId"] = record["environmentId"].clone();
    item["projectId"] = record["projectId"].clone();
    item["threadId"] = record["newThreadId"].clone();
    Ok(())
}
fn advance_batch_draft(value: &mut Value, record: &Value) -> Result<()> {
    let Some(batch) = record.get("batchDraft") else {
        return Ok(());
    };
    let environment = batch["environment"]
        .as_str()
        .context("invalid batch environment")?;
    let source = batch["source"].as_str().context("invalid batch source")?;
    let before = batch["before"].as_str().context("invalid batch original")?;
    let consumed = batch["consumed"]
        .as_str()
        .context("invalid consumed batch item")?;
    ensure!(
        !environment.is_empty()
            && environment.len() <= 1024
            && source.starts_with("\0file-many/")
            && source.len() <= 4096
            && before.len() <= 32 * 1024
            && !consumed.is_empty()
            && before.starts_with(consumed)
            && (consumed == before || consumed.ends_with('\n'))
            && consumed.lines().filter(|v| !v.trim().is_empty()).count() == 1,
        "invalid saved batch draft binding"
    );
    let drafts = object_mut(value, "drafts")?;
    if drafts
        .get(&key(environment, source))
        .and_then(Value::as_str)
        == Some(before)
    {
        let rest = &before[consumed.len()..];
        if rest.trim().is_empty() {
            drafts.remove(&key(environment, source));
        } else {
            drafts.insert(key(environment, source), json!(rest));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    fn temp() -> PathBuf {
        let p = std::env::temp_dir().join(format!("t3oxide-state-test-{}", new_id()));
        fs::create_dir(&p).unwrap();
        p
    }
    #[test]
    fn scratchpad_concurrent_saves_recover_exact_losing_text() {
        use crate::scratchpad::EntryKind;
        use std::sync::Barrier;

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("rust-state.json");
        let dashboard = State::open(&path).unwrap();
        let float = State::open(&path).unwrap();
        let barrier = Barrier::new(2);
        let first = "dashboard draft  \n";
        let second = "  float draft 📝\n\t";
        let (left, right) = std::thread::scope(|scope| {
            let left = scope.spawn(|| {
                let base = dashboard.scratchpad().unwrap().draft.revision;
                barrier.wait();
                dashboard
                    .save_scratchpad_draft(base, first)
                    .unwrap()
                    .outcome
            });
            let right = scope.spawn(|| {
                let base = float.scratchpad().unwrap().draft.revision;
                barrier.wait();
                float.save_scratchpad_draft(base, second).unwrap().outcome
            });
            (left.join().unwrap(), right.join().unwrap())
        });
        let (winner, earlier_edit) = match (left, right) {
            (SaveOutcome::Written, SaveOutcome::Recovered) => (first, second),
            (SaveOutcome::Recovered, SaveOutcome::Written) => (second, first),
            other => panic!("expected one write and one recovery, got {other:?}"),
        };
        let persisted = State::open(&path).unwrap().scratchpad().unwrap();
        assert_eq!(persisted.draft.text, winner);
        assert_eq!(persisted.entries.len(), 1);
        assert_eq!(persisted.entries[0].kind, EntryKind::RecoveredDraft);
        assert_eq!(persisted.entries[0].text, earlier_edit);
        assert_eq!(dashboard.scratchpad().unwrap(), persisted);
        assert_eq!(float.scratchpad().unwrap(), persisted);
    }

    #[test]
    fn scratchpad_stale_capture_keeps_a_new_revision_with_identical_text() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("rust-state.json");
        let dashboard = State::open(&path).unwrap();
        let float = State::open(&path).unwrap();
        let original = "draft to capture\n";
        let draft = dashboard
            .save_scratchpad_draft(0, original)
            .unwrap()
            .snapshot
            .draft;
        let newer = float
            .save_scratchpad_draft(draft.revision, "another draft")
            .unwrap();
        let restored = float
            .save_scratchpad_draft(newer.snapshot.draft.revision, original)
            .unwrap();
        let (persisted, cleared) = dashboard
            .capture_scratchpad(draft.revision, original)
            .unwrap();
        assert!(!cleared);
        assert_eq!(persisted.draft, restored.snapshot.draft);
        assert_eq!(persisted.entries[0].text, original);

        let (persisted, cleared) = float
            .capture_scratchpad(persisted.draft.revision, original)
            .unwrap();
        assert!(cleared);
        assert!(persisted.draft.text.is_empty());
        assert_eq!(persisted.entries.len(), 2);
    }

    #[test]
    fn scratchpad_full_backlog_preserves_the_staged_draft() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("rust-state.json");
        let state = State::open(&path).unwrap();
        let draft = state
            .save_scratchpad_draft(0, "keep this")
            .unwrap()
            .snapshot
            .draft;
        state
            .update(|value| {
                scratchpad_value(value)["entries"] = json!(
                (0..MAX_SCRATCHPAD_ENTRIES)
                    .map(|index| json!({"id": index.to_string(), "kind":"note", "text":"existing"}))
                    .collect::<Vec<_>>()
            );
                Ok(())
            })
            .unwrap();
        assert!(
            state
                .capture_scratchpad(draft.revision, "keep this")
                .is_err()
        );
        let persisted = State::open(&path).unwrap().scratchpad().unwrap();
        assert_eq!(persisted.draft, draft);
        assert_eq!(persisted.entries.len(), MAX_SCRATCHPAD_ENTRIES);
    }

    fn operation(id: &str, op: &str) -> Value {
        json!({"id":id,"environmentId":"env","threadId":"thread","op":op,"message":"submitted"})
    }
    #[test]
    fn source_event_reads_survive_reopen_without_settling_or_losing_recovery() {
        let directory = temp();
        let path = directory.join("rust-state.json");
        let state = State::open(&path).unwrap();
        state
            .set_draft("env", "thread", "unsent human text")
            .unwrap();
        state
            .save_pending("env", PendingLane::Ordinary, operation("original", "send"))
            .unwrap();
        state
            .update(|value| {
                value["futureNativePresentation"] = json!({"preserve":"exact"});
                Ok(())
            })
            .unwrap();
        let first = "a".repeat(64);
        let next = "b".repeat(64);
        assert!(state.is_thread_unread("env", "thread", None));
        state
            .mark_thread_read("env", "thread", Some(&first))
            .unwrap();
        assert!(!state.is_thread_unread("env", "thread", None));
        assert!(!state.is_thread_unread("env", "thread", Some(&first)));
        assert!(state.is_thread_unread("env", "thread", Some(&next)));
        assert!(state.is_thread_unread("other-env", "thread", Some(&first)));
        state
            .mark_thread_read("env", "thread", Some(&next))
            .unwrap();
        state
            .mark_thread_read("env", "thread", Some(&next))
            .unwrap();
        assert_eq!(state.snapshot()["threadReads"].as_array().unwrap().len(), 2);
        drop(state);
        let reopened = State::open(&path).unwrap();
        assert!(!reopened.is_thread_unread("env", "thread", Some(&first)));
        assert!(!reopened.is_thread_unread("env", "thread", Some(&next)));
        assert_eq!(reopened.draft("env", "thread"), "unsent human text");
        assert_eq!(
            reopened.pending("env", PendingLane::Ordinary).unwrap()["id"],
            "original"
        );
        assert_eq!(
            reopened.snapshot()["futureNativePresentation"]["preserve"],
            "exact"
        );
        assert!(reopened.snapshot().get("settled").is_none());
        drop(reopened);
        fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn lifecycle_only_updates_retain_unopened_event_until_exact_read_and_restart() {
        let directory = tempfile::TempDir::new().unwrap();
        let path = directory.path().join("state.json");
        let state = State::open(&path).unwrap();
        let first = "a".repeat(64);
        let next = "b".repeat(64);
        state
            .observe_thread_activity("env", &[("thread".into(), first.clone())])
            .unwrap();
        state
            .mark_thread_read("env", "thread", Some(&first))
            .unwrap();
        assert!(
            !state.is_thread_unread("env", "thread", None),
            "a running shell must not invent an event"
        );
        state
            .observe_thread_activity("env", &[("thread".into(), next.clone())])
            .unwrap();
        assert!(
            state.is_thread_unread("env", "thread", None),
            "starting another run cannot clear unopened G1"
        );
        assert!(state.is_thread_unread("other-env", "thread", None));
        drop(state);
        let state = State::open(&path).unwrap();
        assert!(state.is_thread_unread("env", "thread", None));
        state.mark_thread_read("env", "thread", None).unwrap();
        assert!(!state.is_thread_unread("env", "thread", Some(&next)));
        assert_eq!(state.snapshot()["threadReads"][1]["generation"], next);
        assert!(state.pending_records().is_empty());
    }
    #[test]
    fn concurrent_clients_share_the_previous_client_guard() {
        let directory = tempfile::TempDir::new().unwrap();
        let path = directory.path().join("state.json");
        let old_lock = lock::sibling(&path, ".lock");
        let old = StateLease::exclusive(&old_lock, "busy").unwrap();
        assert!(
            State::open(&path).is_err(),
            "an older client still has exclusive access"
        );
        drop(old);
        let first = State::open(&path).unwrap();
        let second = State::open(&path).unwrap();
        drop(first);
        assert!(StateLease::exclusive(&old_lock, "busy").is_err());
        drop(second);
        assert!(StateLease::exclusive(&old_lock, "busy").is_ok());
    }

    #[test]
    fn draft_and_form_leases_qualify_exact_sources_and_advertise_only_live_ownership() {
        let directory = tempfile::TempDir::new().unwrap();
        let path = directory.path().join("state.json");
        let first = State::open(&path).unwrap();
        let second = State::open(&path).unwrap();
        let source = ThreadIdentity::new("env/a", "thread");
        let another = ThreadIdentity::new("env", "a/thread");
        let owner = json!({"session":"session-id","block":"block-id"});
        assert_eq!(State::draft_owner(&path, &source).unwrap(), None);
        let lease = first.claim_draft(&source).unwrap();
        assert_eq!(
            State::draft_owner(&path, &source).unwrap(),
            Some(Value::Null)
        );
        lease.publish_owner(&owner).unwrap();
        assert_eq!(
            State::draft_owner(&path, &source).unwrap(),
            Some(owner.clone())
        );
        assert_eq!(State::published_draft_owner(&path, &source), Some(owner));
        assert!(second.claim_draft(&source).is_err());
        assert!(second.claim_draft(&another).is_ok());

        let form = json!(["profile", "env/a", "project"]).to_string();
        let launch = first.claim_launch_form(&form).unwrap();
        assert!(second.claim_launch_form(&form).is_err());
        assert!(
            second
                .claim_launch_form(&json!(["profile", "env/a", "other-project"]).to_string())
                .is_ok()
        );
        drop(launch);
        assert!(second.claim_launch_form(&form).is_ok());

        drop(lease);
        assert_eq!(State::draft_owner(&path, &source).unwrap(), None);
        assert!(State::published_draft_owner(&path, &source).is_none());
        assert!(second.claim_draft(&source).is_ok());
    }

    #[test]
    fn stale_inventory_cannot_replace_a_newer_observed_event_from_another_pane() {
        let directory = tempfile::TempDir::new().unwrap();
        let path = directory.path().join("state.json");
        let first = State::open(&path).unwrap();
        let second = State::open(&path).unwrap();
        let old = OffsetDateTime::from_unix_timestamp(1).unwrap();
        let new = OffsetDateTime::from_unix_timestamp(2).unwrap();
        first
            .observe_native_thread_activity("env", &[("thread".into(), "a".repeat(64), Some(old))])
            .unwrap();
        first.mark_thread_read("env", "thread", None).unwrap();
        second
            .observe_native_thread_activity("env", &[("thread".into(), "b".repeat(64), Some(new))])
            .unwrap();
        first
            .observe_native_thread_activity("env", &[("thread".into(), "a".repeat(64), Some(old))])
            .unwrap();
        assert!(first.is_thread_unread("env", "thread", None));
        assert_eq!(
            first.snapshot()["threadActivity"][0]["generation"],
            "b".repeat(64)
        );
    }

    #[test]
    fn activity_eviction_expires_stale_read_markers_atomically_across_restart() {
        let directory = tempfile::TempDir::new().unwrap();
        let path = directory.path().join("state.json");
        let state = State::open(&path).unwrap();
        let first = "a".repeat(64);
        let next = "b".repeat(64);
        state
            .mark_thread_read("env", "thread", Some(&first))
            .unwrap();
        state.save_completion_read("env", "thread", &first).unwrap();
        state
            .mark_thread_read("other-env", "thread", Some(&first))
            .unwrap();
        state
            .observe_thread_activity("env", &[("thread".into(), next)])
            .unwrap();
        for start in (0..MAX_THREAD_READS).step_by(200) {
            let page: Vec<_> = (start..(start + 200).min(MAX_THREAD_READS))
                .map(|index| (format!("thread-{index}"), first.clone()))
                .collect();
            state.observe_thread_activity("env", &page).unwrap();
        }
        assert!(state.is_thread_unread("env", "thread", None));
        assert!(!state.completion_read("env", "thread", &first));
        assert!(!state.is_thread_unread("other-env", "thread", None));
        drop(state);
        let state = State::open(&path).unwrap();
        assert!(state.is_thread_unread("env", "thread", None));
        assert!(!state.is_thread_unread("other-env", "thread", None));
        state.mark_thread_read("env", "thread", None).unwrap();
        assert!(!state.is_thread_unread("env", "thread", None));
    }

    #[test]
    fn ack_atomically_preserves_newer_same_byte_draft_and_newer_override() {
        let directory = temp();
        let path = directory.join("rust-state.json");
        let state = State::open(&path).unwrap();
        state.set_draft("env", "thread", "submitted").unwrap();
        let mut record = operation("send-original", "send");
        record["modelOverrideId"] = json!("old-override");
        state
            .save_pending("env", PendingLane::Ordinary, record)
            .unwrap();
        state
            .update(|value| {
                value["modelOverrides"][key("env", "thread")] =
                    json!({"id":"new-override","selection":{"instanceId":"provider","model":"m"}});
                Ok(())
            })
            .unwrap();
        state
            .acknowledge_preserving_draft(
                "env",
                PendingLane::Ordinary,
                "send-original",
                "thread",
                "submitted",
                Some("submitted"),
            )
            .unwrap();
        drop(state);
        let reopened = State::open(&path).unwrap();
        assert_eq!(reopened.draft("env", "thread"), "submitted");
        assert!(reopened.pending("env", PendingLane::Ordinary).is_none());
        assert_eq!(
            reopened.snapshot()["modelOverrides"][key("env", "thread")]["id"],
            "new-override"
        );
        assert_eq!(reopened.snapshot()["promptHistory"][0]["kind"], "sent");
        drop(reopened);
        fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn imports_exact_local_priorities_without_changing_original_sidecar() {
        let directory = temp();
        let source = directory.join("go-drafts.json");
        fs::write(&source, r#"{"drafts":{},"pending":{}}"#).unwrap();
        let key = json!(["env", "project", "thread"]).to_string();
        let preferences =
            json!({"version":1,"revision":7,"taskPriorities":{key.clone():3},"projectRanks":{}})
                .to_string();
        let sidecar = directory.join("go-drafts.json.inbox-v1.json");
        fs::write(&sidecar, &preferences).unwrap();
        let state = State::open(&directory.join("rust-state.json")).unwrap();
        assert_eq!(
            state.snapshot()["inboxPreferences"]["taskPriorities"][&key],
            3
        );
        assert_eq!(fs::read_to_string(sidecar).unwrap(), preferences);
        drop(state);
        fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn imported_form_ack_retires_only_unchanged_original_and_preserves_newer_text() {
        let directory = temp();
        let state = State::open(&directory.join("rust-state.json")).unwrap();
        let source = ThreadIdentity::new("env", "project-launch/project");
        let key = source.key();
        let form = json!({"title":"Original","message":"old text","projectId":"project"});
        state
            .update(|value| {
                value["launchDrafts"][&key] = form.clone();
                Ok(())
            })
            .unwrap();
        let mut record = operation("launch-original", "launch-project");
        record["projectId"] = json!("project");
        record["newThreadId"] = json!("thread");
        record["title"] = json!("Reviewed");
        record["importedLaunchKey"] = json!(source.legacy_key());
        record["importedLaunchDigest"] = json!(format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&form).unwrap())
        ));
        state
            .save_pending("env", PendingLane::Ordinary, record)
            .unwrap();
        state
            .update(|value| {
                value["launchDrafts"][&key]["message"] = json!("newer text");
                Ok(())
            })
            .unwrap();
        state
            .acknowledge(
                "env",
                PendingLane::Ordinary,
                "launch-original",
                "thread",
                "submitted",
            )
            .unwrap();
        assert_eq!(
            state.snapshot()["launchDrafts"][&key]["message"],
            "newer text"
        );
        drop(state);
        fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn locking_ack_and_separate_stop_preserve_concurrent_edits() {
        let directory = temp();
        let path = directory.join("rust-state.json");
        let state = State::open(&path).unwrap();
        let second = State::open(&path).unwrap();
        state.set_draft("env", "thread", "submitted").unwrap();
        state
            .save_pending("env", PendingLane::Ordinary, operation("send-1", "send"))
            .unwrap();
        state
            .save_pending("env", PendingLane::Stop, operation("stop-1", "stop"))
            .unwrap();
        assert!(
            state
                .save_pending("env", PendingLane::Ordinary, operation("send-2", "send"))
                .is_err()
        );
        assert!(
            state
                .clear_pending("env", PendingLane::Ordinary, "other")
                .is_err()
        );
        second.set_draft("env", "thread", "newer edit").unwrap();
        state
            .acknowledge(
                "env",
                PendingLane::Ordinary,
                "send-1",
                "thread",
                "submitted",
            )
            .unwrap();
        assert_eq!(state.draft("env", "thread"), "newer edit");
        assert!(state.pending("env", PendingLane::Stop).is_some());
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        drop(state);
        let reopened = State::open(&path).unwrap();
        assert_eq!(reopened.draft("env", "thread"), "newer edit");
        drop(reopened);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn independent_writers_keep_both_same_environment_operations_and_new_drafts() {
        let directory = tempfile::TempDir::new().unwrap();
        let path = directory.path().join("state.json");
        let first = State::open(&path).unwrap();
        let second = State::open(&path).unwrap();
        let mut one = operation("send-one", "send");
        one["threadId"] = json!("one");
        let mut two = operation("send-two", "send");
        two["threadId"] = json!("two");
        let simultaneous = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            for (writer, record, thread, draft) in [
                (&first, &one, "one", "Next draft"),
                (&second, &two, "two", "submitted"),
            ] {
                let simultaneous = &simultaneous;
                scope.spawn(move || {
                    let _editor = writer
                        .claim_draft(&ThreadIdentity::new("env", thread))
                        .unwrap();
                    let _operation = writer
                        .claim_operation(record, PendingLane::Ordinary)
                        .unwrap();
                    writer.set_draft("env", thread, "submitted").unwrap();
                    simultaneous.wait();
                    writer
                        .save_send_detaching_draft("env", record.clone())
                        .unwrap();
                    writer.set_draft("env", thread, draft).unwrap();
                });
            }
        });
        let reopened = State::open(&path).unwrap();
        assert_eq!(reopened.pending_records().len(), 2);
        assert_eq!(
            reopened.pending_for_thread("env", "one", PendingLane::Ordinary),
            Some(one.clone())
        );
        assert_eq!(
            reopened.pending_for_thread("env", "two", PendingLane::Ordinary),
            Some(two.clone())
        );

        let inflight = first.claim_operation(&one, PendingLane::Ordinary).unwrap();
        assert!(
            second
                .clear_pending_reviewed(PendingLane::Ordinary, &one)
                .is_err()
        );
        let stop = json!({"id":"stop-one","environmentId":"env","threadId":"one","op":"stop"});
        let _stop = second.claim_operation(&stop, PendingLane::Stop).unwrap();
        second.save_pending("env", PendingLane::Stop, stop).unwrap();
        second
            .acknowledge("env", PendingLane::Stop, "stop-one", "one", "")
            .unwrap();
        drop(inflight);

        // An out-of-pane acknowledgement cannot clear a replacement of equal bytes.
        first
            .acknowledge("env", PendingLane::Ordinary, "send-two", "two", "submitted")
            .unwrap();
        assert_eq!(second.draft("env", "two"), "submitted");
        assert_eq!(second.draft("env", "one"), "Next draft");
        assert_eq!(reopened.pending_records().len(), 1);
        assert_eq!(
            reopened.pending_exact("env", PendingLane::Ordinary, "send-one"),
            Some(one)
        );
    }

    #[test]
    fn an_unresolved_launch_blocks_the_same_form_and_late_ack_preserves_new_edits() {
        let directory = tempfile::TempDir::new().unwrap();
        let path = directory.path().join("state.json");
        let first = State::open(&path).unwrap();
        let second = State::open(&path).unwrap();
        let form_key = json!(["profile", "env", "project"]).to_string();
        let fields = json!({"title":"Project plan","projectId":"project","message":"Human draft"});
        let first_lease = first.claim_launch_form(&form_key).unwrap();
        first.save_launch_form(&form_key, fields.clone()).unwrap();
        let form = first.snapshot()["rustLaunchForms"][&form_key].clone();
        let original = json!({"id":"launch-one","environmentId":"env","threadId":"new-thread-one",
            "op":"launch-project","projectId":"project","rustLaunchFormKey":form_key,
            "rustLaunchFormDigest":form_digest(&form).unwrap()});
        first
            .save_pending("env", PendingLane::Ordinary, original.clone())
            .unwrap();
        drop(first_lease);

        let _second_lease = second.claim_launch_form(&form_key).unwrap();
        second.save_launch_form(&form_key, fields).unwrap();
        let edited = second.snapshot()["rustLaunchForms"][&form_key].clone();
        let mut another = original.clone();
        another["id"] = json!("launch-two");
        another["threadId"] = json!("new-thread-two");
        another["rustLaunchFormDigest"] = json!(form_digest(&edited).unwrap());
        assert!(
            second
                .save_pending("env", PendingLane::Ordinary, another.clone())
                .is_err()
        );
        assert_eq!(
            second.pending_exact("env", PendingLane::Ordinary, "launch-one"),
            Some(original)
        );

        first
            .acknowledge(
                "env",
                PendingLane::Ordinary,
                "launch-one",
                "new-thread-one",
                "",
            )
            .unwrap();
        assert_eq!(second.snapshot()["rustLaunchForms"][&form_key], edited);
        second
            .save_pending("env", PendingLane::Ordinary, another)
            .unwrap();
    }
    #[test]
    fn go_import_requires_an_idle_writer_and_preserves_original_data() {
        let directory = temp();
        let source = directory.join("go-drafts.json");
        let original=json!({"drafts":{"env/thread":"exact 🦀"},"pending":{"env":operation("original","send")},"future":{"opaque":9007199254740991u64}}).to_string();
        fs::write(&source, &original).unwrap();
        let path = directory.join("rust-state.json");
        let go_lock = lock::sibling(&source, ".lock");
        let writer = StateLease::exclusive(&go_lock, "Go writer owns the source").unwrap();
        assert!(State::open(&path).is_err());
        assert!(!path.exists());
        drop(writer);

        let state = State::open(&path).unwrap();
        assert!(StateLease::exclusive(&go_lock, "Import has finished").is_ok());
        assert_eq!(state.draft("env", "thread"), "exact 🦀");
        state.set_draft("env", "other", "different").unwrap();
        assert_eq!(fs::read_to_string(&source).unwrap(), original);
        assert_eq!(state.snapshot()["future"]["opaque"], 9007199254740991u64);
        assert_eq!(
            state.pending("env", PendingLane::Ordinary).unwrap()["id"],
            "original"
        );
        drop(state);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn migrates_bound_legacy_input_and_retains_ambiguous_originals_and_lanes() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("rust-state.json");
        let override_record =
            json!({"id":"override","selection":{"instanceId":"p","model":"m"},"future":true});
        let old_form = json!({"title":"Unassigned title","message":"Unassigned text","unknown":42});
        let project_form = json!({"title":"Saved project launch","message":"Exact text","projectId":"p/q","nativeDefaultsRevision":"revision","unknown":42});
        let pending = json!({"id":"original-stop","op":"stop","environmentId":"a/b","threadId":"c","runId":"run"});
        let stop = json!({"id":"independent-stop","op":"stop","environmentId":"a","threadId":"b/c","runId":"another-run"});
        let original = json!({
            "drafts":{"a/b/c":"Ambiguous 🦀","host/thread":"Exact draft","a/b/\0file-many/p/q":"one\ntwo\n"},
            "modelOverrides":{"a/b/c":override_record,"host/thread":override_record},
            "launchDrafts":{"a/b/c":old_form,"a/b/project-launch/p/q":project_form},
            "pending":{"a/b":pending},
            "pendingStops":{"a":stop},
            "unknownRoot":{"preserve":[1,"two"]},
        });
        fs::write(&path, serde_json::to_vec(&original).unwrap()).unwrap();

        let state = State::open(&path).unwrap();
        let saved = state.snapshot();
        assert_eq!(saved["threadIdentityVersion"], 1);
        assert_eq!(saved["unknownRoot"], original["unknownRoot"]);
        assert_eq!(saved["pending"], original["pending"]);
        assert_eq!(saved["pendingStops"], original["pendingStops"]);
        assert_eq!(
            state.recovery_lane("a/b", "original-stop"),
            Some(PendingLane::Ordinary)
        );
        assert_eq!(
            state.recovery_lane("a", "independent-stop"),
            Some(PendingLane::Stop)
        );
        assert_eq!(state.draft("host", "thread"), "Exact draft");
        assert_eq!(state.draft("a/b", "\0file-many/p/q"), "one\ntwo\n");
        assert!(state.draft("a/b", "c").is_empty());
        assert!(state.draft("a", "b/c").is_empty());
        assert!(
            state
                .model_override(&ThreadIdentity::new("a", "b/c"))
                .is_none()
        );
        assert_eq!(
            state.model_override(&ThreadIdentity::new("host", "thread")),
            Some(override_record)
        );
        assert_eq!(
            saved["launchDrafts"][key("a/b", "project-launch/p/q")],
            project_form
        );
        assert_eq!(
            saved[identity::UNBOUND],
            json!({
                "drafts":{"a/b/c":"Ambiguous 🦀"},
                "modelOverrides":{"a/b/c":original["modelOverrides"]["a/b/c"]},
                "launchDrafts":{"a/b/c":old_form},
            })
        );

        let published = fs::read(&path).unwrap();
        assert_eq!(serde_json::from_slice::<Value>(&published).unwrap(), saved);
        drop(state);
        let reopened = State::open(&path).unwrap();
        assert_eq!(reopened.snapshot(), saved);
        assert_eq!(fs::read(&path).unwrap(), published);

        let same_source =
            json!({"id":"duplicate-stop","op":"stop","environmentId":"a/b","threadId":"c"});
        assert!(
            reopened
                .save_pending("a/b", PendingLane::Stop, same_source)
                .is_err()
        );
        let fresh_stop =
            json!({"id":"new-stop","op":"stop","environmentId":"a/b","threadId":"independent"});
        let fresh_send =
            json!({"id":"new-send","op":"send","environmentId":"a/b","threadId":"independent"});
        reopened
            .save_pending("a/b", PendingLane::Stop, fresh_stop)
            .unwrap();
        reopened
            .save_pending("a/b", PendingLane::Ordinary, fresh_send.clone())
            .unwrap();
        assert_eq!(
            reopened.pending_exact("a/b", PendingLane::Ordinary, "original-stop"),
            Some(original["pending"]["a/b"].clone()),
        );
        assert_eq!(
            reopened.pending_for_thread("a/b", "independent", PendingLane::Ordinary),
            Some(fresh_send),
        );
    }

    #[test]
    fn slash_collisions_keep_canonical_drafts_overrides_and_acknowledgements_separate() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("rust-state.json");
        let first = ThreadIdentity::new("a/b", "c");
        let second = ThreadIdentity::new("a", "b/c");
        assert_ne!(first.key(), second.key());
        let state = State::open(&path).unwrap();
        state
            .set_draft(&first.environment, &first.thread, "submit first")
            .unwrap();
        state
            .set_draft(&second.environment, &second.thread, "keep second")
            .unwrap();
        state
            .set_model_override(&first, json!({"instanceId":"p","model":"one"}))
            .unwrap();
        state
            .set_model_override(&second, json!({"instanceId":"p","model":"two"}))
            .unwrap();
        let override_id = state.model_override(&first).unwrap()["id"].clone();
        let exact = json!({"id":"send-first","op":"send","environmentId":"a/b","threadId":"c","message":"submit first","modelOverrideId":override_id});
        state
            .save_send_detaching_draft(&first.environment, exact.clone())
            .unwrap();
        assert_eq!(
            state.pending(&first.environment, PendingLane::Ordinary),
            Some(exact)
        );
        assert_eq!(
            state.draft(&second.environment, &second.thread),
            "keep second"
        );
        state
            .acknowledge_preserving_draft(
                &first.environment,
                PendingLane::Ordinary,
                "send-first",
                &first.thread,
                "submit first",
                Some("newer first"),
            )
            .unwrap();
        drop(state);

        let reopened = State::open(&path).unwrap();
        assert_eq!(
            reopened.draft(&first.environment, &first.thread),
            "newer first"
        );
        assert_eq!(
            reopened.draft(&second.environment, &second.thread),
            "keep second"
        );
        assert!(reopened.model_override(&first).is_none());
        assert_eq!(
            reopened.model_override(&second).unwrap()["selection"]["model"],
            "two"
        );
    }

    #[test]
    fn unsupported_identity_version_and_invalid_migration_preserve_original_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("rust-state.json");
        for value in [
            json!({"threadIdentityVersion":2,"drafts":{"a/b/c":"Keep"},"pending":{}}),
            json!({"drafts":{"a/b/c":true},"pending":{},"unknown":"Keep"}),
        ] {
            let bytes = serde_json::to_vec_pretty(&value).unwrap();
            fs::write(&path, &bytes).unwrap();
            assert!(State::open(&path).is_err());
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
    }
    #[test]
    fn failed_update_preserves_memory_and_disk() {
        let directory = temp();
        let path = directory.join("rust-state.json");
        let state = State::open(&path).unwrap();
        state.set_draft("env", "thread", "safe").unwrap();
        let before = fs::read(&path).unwrap();
        assert!(
            state
                .update(|v| {
                    v["drafts"][key("env", "thread")] = json!("x".repeat(MAX_DRAFT_BYTES + 1));
                    Ok(())
                })
                .is_err()
        );
        assert_eq!(state.draft("env", "thread"), "safe");
        assert_eq!(fs::read(&path).unwrap(), before);
        drop(state);
        fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn same_id_with_changed_payload_is_rejected() {
        let directory = temp();
        let state = State::open(&directory.join("rust-state.json")).unwrap();
        let record = operation("one", "answer");
        state
            .save_pending("env", PendingLane::Ordinary, record.clone())
            .unwrap();
        state
            .save_pending("env", PendingLane::Ordinary, record.clone())
            .unwrap();
        let mut changed = record;
        changed["message"] = json!("changed");
        assert!(
            state
                .save_pending("env", PendingLane::Ordinary, changed)
                .is_err()
        );
        drop(state);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn recovery_identity_cannot_choose_between_two_saved_lanes() {
        let directory = tempfile::tempdir().unwrap();
        let state = State::open(&directory.path().join("state.json")).unwrap();
        let send = operation("same-id", "send");
        let stop = operation("same-id", "stop");
        state
            .save_pending("env", PendingLane::Ordinary, send.clone())
            .unwrap();
        assert_eq!(
            state.recovery_lane("env", "same-id"),
            Some(PendingLane::Ordinary)
        );
        assert!(
            state
                .save_pending("env", PendingLane::Stop, stop.clone())
                .is_err()
        );
        // Files produced before thread-scoped recovery could already contain
        // both lanes with a colliding ID. Preserve both and refuse replay.
        state
            .update(|saved| {
                saved["pendingStops"]["env"] = stop.clone();
                Ok(())
            })
            .unwrap();
        assert_eq!(state.recovery_lane("env", "same-id"), None);
        assert_eq!(state.pending("env", PendingLane::Ordinary), Some(send));
        assert_eq!(state.pending("env", PendingLane::Stop), Some(stop));
    }
    #[test]
    fn interrupted_prompt_checkpoint_imports_attempt_without_touching_source() {
        let directory = temp();
        let source = directory.join("go-drafts.json");
        let acknowledged = prompt_entry("env", "thread", "sent", "old prompt");
        let staged = prompt_entry("env", "thread", "sent", "lost acknowledgement prompt");
        let main =
            json!({"drafts":{},"pending":{},"promptHistory":[acknowledged.clone()]}).to_string();
        fs::write(&source, &main).unwrap();
        let sidecar=json!({"version":1,"committed":[acknowledged],"prepared":[staged],"stateSHA256":"a".repeat(64)}).to_string();
        let sidecar_path = directory.join("go-drafts.json.prompts.json");
        fs::write(&sidecar_path, &sidecar).unwrap();
        let state = State::open(&directory.join("rust-state.json")).unwrap();
        let history = state.snapshot()["promptHistory"]
            .as_array()
            .unwrap()
            .clone();
        assert!(
            history
                .iter()
                .any(|v| v["text"] == "lost acknowledgement prompt" && v["kind"] == "attempt")
        );
        assert_eq!(fs::read_to_string(&source).unwrap(), main);
        assert_eq!(fs::read_to_string(sidecar_path).unwrap(), sidecar);
        drop(state);
        fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn malformed_checkpoint_blocks_import_and_preserves_pending() {
        let directory = temp();
        let source = directory.join("go-drafts.json");
        fs::write(
            &source,
            json!({"drafts":{},"pending":{"env":operation("lost","send")}}).to_string(),
        )
        .unwrap();
        fs::write(
            directory.join("go-drafts.json.prompts.json"),
            json!({"version":1,"committed":[],"prepared":[],"stateSHA256":"bad"}).to_string(),
        )
        .unwrap();
        let path = directory.join("rust-state.json");
        assert!(State::open(&path).is_err());
        assert!(!path.exists());
        assert!(source.exists());
        fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn model_presets_and_launches_use_the_native_selection_schema() {
        let directory = temp();
        let state = State::open(&directory.join("rust-state.json")).unwrap();
        let selection = json!({"instanceId":"account-1","model":"native-model","options":[{"id":"effort","value":"high"},{"id":"fastMode","value":true}]});
        state
            .update(|v| {
                v["modelPresets"]["env"] = json!([{"name":"Work","selection":selection}]);
                Ok(())
            })
            .unwrap();
        let mut invalid = selection.clone();
        invalid["options"][1]["id"] = json!("effort");
        assert!(validate_selection(&invalid).is_err());
        assert!(
            state.snapshot()["modelPresets"]["env"][0]["selection"]["options"][1]["value"] == true
        );
        drop(state);
        fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn acknowledged_batch_advances_only_its_exact_human_text() {
        let directory = temp();
        let state = State::open(&directory.join("rust-state.json")).unwrap();
        let source = "\0file-many/project";
        let original = "one\ntwo\n";
        state.set_draft("env", source, original).unwrap();
        state.update(|v|{v["batchReceipts"]["batch"]=json!({"id":"batch","environmentId":"env","source":source,"original":original,"createdAt":"2026-11-02T00:00:00Z","items":[{"start":0,"end":4,"state":"Remaining draft"},{"start":4,"end":8,"state":"Remaining draft"}]});Ok(())}).unwrap();
        let record = json!({"id":"launch-first","op":"launch-project","environmentId":"env","threadId":"source-thread","newThreadId":"new-thread","projectId":"project","batchDraft":{"receiptId":"batch","itemIndex":0,"environment":"env","source":source,"before":original,"consumed":"one\n"}});
        state
            .save_pending("env", PendingLane::Ordinary, record)
            .unwrap();
        assert_eq!(
            state.snapshot()["batchReceipts"]["batch"]["items"][0]["state"],
            "Needs recovery"
        );
        state
            .acknowledge(
                "env",
                PendingLane::Ordinary,
                "launch-first",
                "source-thread",
                "",
            )
            .unwrap();
        assert_eq!(state.draft("env", source), "two\n");
        assert_eq!(
            state.snapshot()["batchReceipts"]["batch"]["items"][0]["state"],
            "Acknowledged"
        );
        drop(state);
        fs::remove_dir_all(directory).unwrap();
    }
}
