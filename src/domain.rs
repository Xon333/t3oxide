//! Client projections and discoverable actions. Native facts remain native facts.
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

pub fn string(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}
pub fn flag(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(false)
}
pub fn array<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}
pub fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.len() <= 4096 && !value.chars().any(char::is_control)
}
pub fn plain(value: &str) -> String {
    value
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect()
}

/// A conversation's widget key is local to the current profile set.
pub(crate) fn thread_key(profile: usize, thread: &str) -> String {
    format!("{profile}\0{thread}")
}

/// Enabled T3 task projected for display. Native scheduling stays on the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduledTask {
    pub id: String,
    pub title: String,
    pub project_id: String,
    pub thread_id: Option<String>,
    pub schedule_kind: String,
    pub next_run_at: Option<OffsetDateTime>,
    pub blocked: bool,
}

/// Show an instant in the client’s local time zone when its offset is available.
pub(crate) fn local_schedule_time(at: OffsetDateTime) -> Option<OffsetDateTime> {
    time::UtcOffset::local_offset_at(at)
        .ok()
        .and_then(|offset| at.checked_to_offset(offset))
}

/// The last read state for a profile's scheduled tasks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScheduledTaskStatus {
    #[default]
    Pending,
    Ready,
    Unsupported,
    Unavailable,
}

/// Bounded task data for one verified environment. Unavailable feeds can retain stale rows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScheduledTaskFeed {
    pub status: ScheduledTaskStatus,
    pub tasks: Vec<ScheduledTask>,
    pub total_count: u32,
    pub more: bool,
}

impl ScheduledTaskFeed {
    pub(crate) fn parse(value: &Value) -> Result<Self> {
        let rows = value["tasks"]
            .as_array()
            .context("Missing scheduled tasks")?;
        ensure!(
            rows.len() <= 100 && serde_json::to_vec(rows)?.len() <= 64 * 1024,
            "Scheduled tasks exceed their bounds"
        );
        let more = value["more"]
            .as_bool()
            .context("Missing scheduled task completeness")?;
        let total_count: u32 = value["totalCount"]
            .as_u64()
            .context("Missing enabled schedule count")?
            .try_into()?;
        ensure!(
            total_count as usize >= rows.len() && more == (total_count as usize > rows.len()),
            "Inconsistent enabled schedule count"
        );
        let mut ids = HashSet::new();
        let mut tasks = Vec::with_capacity(rows.len());
        for row in rows {
            let id = string(row, "id");
            let title = string(row, "title");
            let project_id = string(row, "projectId");
            let schedule_kind = string(row, "scheduleKind");
            ensure!(
                valid_id(&id)
                    && !id.trim().is_empty()
                    && valid_id(&project_id)
                    && !project_id.trim().is_empty()
                    && ids.insert(id.clone())
                    && !title.trim().is_empty()
                    && title.len() <= 512
                    && !title.chars().any(char::is_control)
                    && schedule_kind.len() <= 32
                    && schedule_kind.starts_with(|c: char| c.is_ascii_lowercase())
                    && schedule_kind
                        .bytes()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_'),
                "Invalid or duplicate scheduled task fields"
            );
            let thread_id = match row.get("threadId") {
                Some(Value::Null) => None,
                Some(Value::String(id)) if valid_id(id) && !id.trim().is_empty() => {
                    Some(id.clone())
                }
                _ => bail!("Invalid scheduled task thread identity"),
            };
            let next_run_at = match row.get("nextRunAt") {
                Some(Value::Null) => None,
                Some(Value::String(value)) if value.len() <= 64 => Some(
                    OffsetDateTime::parse(value, &Rfc3339)
                        .context("Invalid scheduled task next-run time")?,
                ),
                _ => bail!("Invalid scheduled task next-run time"),
            };
            let blocked = row["blocked"]
                .as_bool()
                .context("Missing scheduled task policy state")?;
            tasks.push(ScheduledTask {
                id,
                title,
                project_id,
                thread_id,
                schedule_kind,
                next_run_at,
                blocked,
            });
        }
        Ok(Self {
            status: ScheduledTaskStatus::Ready,
            tasks,
            total_count,
            more,
        })
    }
}

/// Fleet's configured hub names, resolved against the native pin shelf.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct HubRouting {
    hubs: BTreeMap<String, Hub>,
    projects: BTreeMap<String, HubProject>,
}

#[derive(Clone, Debug, Deserialize)]
struct Hub {
    name: String,
    project: String,
    pin: String,
}

#[derive(Clone, Debug, Deserialize)]
struct HubProject {
    id: String,
    environment: Option<String>,
}

impl HubRouting {
    /// Read Fleet's existing manifest through an explicit path or alongside the profiles.
    pub fn load(environment_config: &Path) -> Result<Self> {
        let path = match std::env::var_os("T3OXIDE_HUB_ROUTING") {
            Some(path) => path.into(),
            None => {
                let path = environment_config.with_file_name("hub-routing.json");
                if !path.try_exists()? {
                    return Ok(Self::default());
                }
                path
            }
        };
        Self::read(&path)
    }

    fn read(path: &Path) -> Result<Self> {
        let mut routing: Self =
            serde_json::from_slice(&crate::config::read_bounded(path, 64 * 1024)?)
                .with_context(|| format!("decode Fleet hub manifest {}", path.display()))?;
        for hub in routing.hubs.values_mut() {
            hub.name = plain(&hub.name);
            ensure!(
                valid_id(&hub.name) && valid_id(&hub.pin),
                "invalid Fleet hub name or pin title"
            );
            ensure!(
                routing
                    .projects
                    .get(&hub.project)
                    .is_some_and(|project| valid_id(&project.id)),
                "Fleet hub refers to an invalid project"
            );
        }
        Ok(routing)
    }

    /// Give the companion exact hub targets so pagination keeps them on the first page.
    pub(crate) fn targets(&self, profile_id: &str) -> Vec<(&str, &str)> {
        self.hubs
            .values()
            .filter_map(|hub| {
                let project = self.projects.get(&hub.project)?;
                project
                    .environment
                    .as_deref()
                    .is_none_or(|environment| environment == profile_id)
                    .then_some((project.id.as_str(), hub.pin.as_str()))
            })
            .collect()
    }

    /// Resolve the same project ID and pin title used by Fleet's hubPin lookup.
    pub fn hub_name(&self, thread: &Thread, profile_id: &str) -> Option<&str> {
        if !thread.shelf_pinned_at(OffsetDateTime::now_utc()) {
            return None;
        }
        self.hubs.values().find_map(|hub| {
            let project = self.projects.get(&hub.project)?;
            (thread.project_id == project.id
                && thread.title == hub.pin
                && project
                    .environment
                    .as_deref()
                    .is_none_or(|environment| environment == profile_id))
            .then_some(hub.name.as_str())
        })
    }
}

#[derive(Clone, Debug)]
pub struct Thread {
    pub profile: usize,
    pub id: String,
    pub title: String,
    pub project: String,
    pub project_id: String,
    pub status: String,
    pub model: String,
    pub updated_at: String,
    pub raw: Value,
}
impl Thread {
    pub fn parse(profile: usize, raw: Value) -> Result<Self> {
        let id = string(&raw, "id");
        ensure!(valid_id(&id), "invalid native thread identity");
        for (key, limit) in [
            ("title", 512),
            ("project", 256),
            ("status", 64),
            ("model", 256),
            ("updatedAt", 64),
        ] {
            ensure!(
                raw.get(key)
                    .is_none_or(|v| v.is_string() && v.as_str().unwrap().len() <= limit),
                "invalid thread field {key}"
            );
        }
        let project_id = string(&raw, "projectId");
        ensure!(
            project_id.is_empty() || valid_id(&project_id),
            "invalid project identity"
        );
        Ok(Self {
            profile,
            id,
            title: plain(&string(&raw, "title")),
            project: plain(&string(&raw, "project")),
            project_id,
            status: string(&raw, "status"),
            model: string(&raw, "model"),
            updated_at: string(&raw, "updatedAt"),
            raw,
        })
    }
    pub fn key(&self) -> String {
        thread_key(self.profile, &self.id)
    }
    pub fn inbox(&self) -> &Value {
        &self.raw["inbox"]
    }
    pub fn kind(&self) -> &str {
        match self.raw["lineage"]["relationshipToParent"].as_str() {
            Some("subagent") => "subagent",
            Some("fork") => "fork",
            None if self.raw["lineage"].is_object()
                && self.raw["lineage"]["parentThreadId"].is_null() =>
            {
                "main"
            }
            _ => "unknown",
        }
    }
    pub fn parent(&self) -> Option<&str> {
        self.raw["lineage"]["parentThreadId"]
            .as_str()
            .filter(|s| valid_id(s))
    }
    pub fn reviewed(&self) -> bool {
        flag(self.inbox(), "settled")
    }
    pub fn pinned(&self) -> bool {
        self.native_pinned() || self.navigation_pinned()
    }
    pub(crate) fn shelf_pinned_at(&self, now: OffsetDateTime) -> bool {
        self.native_shelf_pin() && !self.archived_or_deleted() && !self.snoozed_at(now)
    }
    fn native_shelf_pin(&self) -> bool {
        self.native_pinned()
            && !self.nested_lineage()
            && !flag(&self.raw, "delegatedUnderParent")
            && !self.reviewed()
    }
    fn archived_or_deleted(&self) -> bool {
        ["archivedAt", "deletedAt"]
            .iter()
            .any(|field| self.raw[*field].as_str().is_some_and(|at| !at.is_empty()))
    }
    /// Native shelf membership and legacy navigation tags are independent.
    pub fn native_pinned(&self) -> bool {
        self.pin_field("pinnedAt").is_some()
    }
    pub fn navigation_pinned(&self) -> bool {
        flag(self.inbox(), "navigationPinned")
    }
    fn pin_field(&self, field: &str) -> Option<&str> {
        self.inbox()[field].as_str().filter(|text| !text.is_empty())
    }
    fn pin_key(&self) -> Option<&str> {
        if self.native_shelf_pin() {
            self.pin_field("pinOrderKey")
        } else {
            None
        }
    }
    /// Preserve T3 shelf order.
    pub fn pin_order(&self, other: &Self) -> Ordering {
        // Ported from T3 Code's sortPinnedThreadsByOrderKey
        // (packages/client-runtime/src/state/threadSort.ts, MIT, see NOTICE).
        let created = |row: &Self| {
            row.raw["createdAt"]
                .as_str()
                .and_then(|at| OffsetDateTime::parse(at, &Rfc3339).ok())
        };
        let native = other.native_shelf_pin().cmp(&self.native_shelf_pin());
        native
            .then_with(|| match (self.pin_key(), other.pin_key()) {
                (Some(left), Some(right)) => left.cmp(right),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => created(other).cmp(&created(self)),
            })
            .then_with(|| self.id.cmp(&other.id))
            .then_with(|| self.profile.cmp(&other.profile))
    }
    pub fn working(&self) -> bool {
        !self.attention()
            && self.inbox()["working"].as_bool().unwrap_or_else(|| {
                matches!(
                    self.status.as_str(),
                    "preparing" | "queued" | "starting" | "running"
                ) || self.status == "waiting"
                    && self.inbox()["activeRunId"].as_str().is_some_and(valid_id)
            })
    }
    fn nested_lineage(&self) -> bool {
        self.kind() == "subagent"
            || flag(&self.raw["lineage"], "sideChat")
            || flag(&self.raw["lineage"], "workflowStep")
    }
    fn nested_agent(&self) -> bool {
        self.nested_lineage()
            || flag(&self.raw, "delegated")
            || flag(&self.raw, "delegatedUnderParent")
    }
    pub(crate) fn browse_project_at(&self, now: OffsetDateTime) -> bool {
        !self.nested_agent()
            && !self.archived_or_deleted()
            && !self.reviewed()
            && !self.snoozed_at(now)
    }
    pub fn attention(&self) -> bool {
        self.inbox()["pendingRequestCount"].as_u64().unwrap_or(0) > 0
            || flag(self.inbox(), "pendingChildRequest")
            || flag(self.inbox(), "pendingReview")
            || self.status == "failed"
    }
    pub(crate) fn owner_queue_allows(&self, approval: bool) -> bool {
        !self.reviewed()
            && !self.archived_or_deleted()
            && !self.later()
            && (!self.nested_agent()
                || approval
                    && matches!(
                        self.status.as_str(),
                        "preparing" | "starting" | "running" | "waiting"
                    ))
    }
    pub fn human_request(&self) -> Option<(&str, &str)> {
        let id = self.inbox()["pendingRequestId"]
            .as_str()
            .filter(|id| valid_id(id))?;
        match self.inbox()["pendingRequestType"].as_str()? {
            "user_input" => Some((id, "user_input")),
            "approval" | "command" | "file-read" | "file-change" | "permission" => {
                Some((id, "approval"))
            }
            _ => None,
        }
    }
    /// The owner can act on a pending native request, child request or plan review.
    pub fn needs_you(&self) -> bool {
        self.action_label_at(OffsetDateTime::now_utc()).is_some()
    }
    pub(crate) fn action_label_at(&self, now: OffsetDateTime) -> Option<&'static str> {
        if !self.browse_project_at(now) {
            return None;
        }
        let label = match self.human_request() {
            Some((_, "approval")) => "Approval",
            None if self.inbox()["pendingRequestType"] == "secret"
                && self.inbox()["pendingRequestId"]
                    .as_str()
                    .is_some_and(valid_id) =>
            {
                "Secret"
            }
            Some(_) => "Question",
            None if flag(self.inbox(), "pendingChildRequest") => "Child request",
            None if flag(self.inbox(), "pendingReview") => "Plan review",
            None => return None,
        };
        // A shell refresh is not native activity. Older offers stay in Requests.
        let active = matches!(self.status.as_str(), "preparing" | "starting" | "running")
            && self.inbox()["activeRunId"].as_str().is_some_and(valid_id);
        // Even a shell revision older than the cutoff can rule out recent work
        // when an older companion lacks native event timestamps.
        let last = OffsetDateTime::parse(self.activity_at(), &Rfc3339)
            .or_else(|_| OffsetDateTime::parse(&self.updated_at, &Rfc3339))
            .ok();
        (active || last.is_none_or(|at| now - at <= time::Duration::days(14))).then_some(label)
    }
    /// Running view membership is independent of read and settlement state.
    pub fn running(&self) -> bool {
        self.working() || self.attention()
    }
    /// Native meaningful-event time; adapter observations never promote a row.
    pub fn activity_at(&self) -> &str {
        if let Some(at) = self.inbox()["activityAt"]
            .as_str()
            .filter(|at| !at.is_empty())
        {
            return at;
        }
        // Older adapters may expose fewer lifecycle timestamps. Missing native
        // evidence stays unordered rather than promoting on observation churn.
        [
            "latestRunCompletedAt",
            "latestUserMessageAt",
            "pendingRequestCreatedAt",
            "latestRunStartedAt",
            "latestRunRequestedAt",
        ]
        .iter()
        .filter_map(|field| self.inbox()[*field].as_str())
        .chain(self.raw["createdAt"].as_str())
        .max()
        .unwrap_or("")
    }
    /// A source-qualified reply, request or failure marker, never token churn.
    pub fn activity_generation(&self) -> Option<String> {
        if let Some(generation) = self.inbox().get("activityGeneration") {
            return generation
                .as_str()
                .filter(|generation| valid_generation(generation))
                .map(str::to_owned);
        }
        use sha2::{Digest, Sha256};
        let request = string(self.inbox(), "pendingRequestId");
        if !request.is_empty() {
            return Some(format!(
                "{:x}",
                Sha256::digest(format!("{}\0request\0{request}", self.id))
            ));
        }
        if self.status == "failed" {
            let run = string(self.inbox(), "runId");
            if !run.is_empty() {
                return Some(format!(
                    "{:x}",
                    Sha256::digest(format!("{}\0failure\0{run}", self.id))
                ));
            }
        }
        (!string(self.inbox(), "runId").is_empty()
            || !string(self.inbox(), "latestRunCompletedAt").is_empty())
        .then(|| self.completion_generation())
        .flatten()
    }
    /// Full-shell direct subagent count; absence stays distinct from zero.
    pub fn child_count(&self) -> Option<u64> {
        self.raw["knownChildCount"].as_u64()
    }
    pub fn completion_generation(&self) -> Option<String> {
        use sha2::{Digest, Sha256};
        if self.status != "completed"
            || self.attention()
            || self.working()
            || self.inbox()["queuedCount"].as_u64().unwrap_or(0) > 0
        {
            return None;
        }
        let run = string(self.inbox(), "runId");
        let completed = string(self.inbox(), "latestRunCompletedAt");
        let fallback = if run.is_empty() && completed.is_empty() {
            self.updated_at.clone()
        } else {
            String::new()
        };
        if run.is_empty() && completed.is_empty() && fallback.is_empty() {
            return None;
        }
        Some(format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&[run, completed, fallback]).ok()?)
        ))
    }
    pub fn later(&self) -> bool {
        self.snoozed_at(OffsetDateTime::now_utc())
    }
    fn snoozed_at(&self, now: OffsetDateTime) -> bool {
        self.snooze_wake_at().is_some_and(|at| at > now)
    }

    /// The native wake time after applying any newer wake condition.
    pub(crate) fn snooze_wake_at(&self) -> Option<OffsetDateTime> {
        self.inbox()["effectiveSnoozeUntil"]
            .as_str()
            .or_else(|| self.inbox()["snoozedUntil"].as_str())
            .and_then(|value| OffsetDateTime::parse(value, &Rfc3339).ok())
    }

    pub fn lane(&self) -> &'static str {
        if self.inbox().is_null() {
            "Unknown"
        } else if self.attention() {
            "Attention"
        } else if self.working() {
            "Working"
        } else if self.later() {
            "Later"
        } else if self.inbox()["queuedCount"].as_i64().unwrap_or(0) > 0 {
            "Queued"
        } else if self.reviewed() {
            "Reviewed"
        } else {
            "Inbox"
        }
    }
    pub fn matches_lane(&self, lane: &str) -> bool {
        self.matches_lane_at(lane, OffsetDateTime::now_utc())
    }
    fn matches_lane_at(&self, lane: &str, now: OffsetDateTime) -> bool {
        match lane {
            "Browse" => {
                !self.reviewed()
                    || self.shelf_pinned_at(now)
                    || self.working()
                    || self.action_label_at(now).is_some()
            }
            "Needs you" => self.action_label_at(now).is_some(),
            "Open" | "Unread / Completed" => !self.reviewed() && !self.running(),
            "Running" => self.running(),
            "Pins" => self.shelf_pinned_at(now),
            "Settled" => self.reviewed(),
            "All" => true,
            "Unreviewed" => !self.reviewed(),
            "Inbox" => matches!(self.lane(), "Inbox" | "Attention"),
            other => self.lane() == other,
        }
    }
}

fn valid_generation(generation: &str) -> bool {
    generation.len() == 64
        && generation
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[derive(Clone, Debug, Default)]
pub struct ThreadPage {
    pub threads: Vec<Thread>,
    pub more: bool,
    pub next_cursor: Option<u64>,
    pub observed_at: String,
    pub next_snooze_wake_at: Option<OffsetDateTime>,
    pub search: bool,
    pub query: String,
    pub navigation_pins_only: bool,
    pub browse_priority: bool,
}
impl ThreadPage {
    pub fn parse(profile: usize, value: Value) -> Result<Self> {
        let Some(items) = value["threads"].as_array() else {
            bail!("host returned no conversation list")
        };
        ensure!(
            items.len() <= 200,
            "host conversation page exceeds 200 rows"
        );
        let mut ids = HashSet::new();
        let mut threads = Vec::with_capacity(items.len());
        for item in items {
            let row = Thread::parse(profile, item.clone())?;
            ensure!(
                ids.insert(row.id.clone()),
                "duplicate native thread identity"
            );
            threads.push(row);
        }
        let next = value["nextCursor"].as_u64();
        ensure!(
            next.is_none_or(|n| n <= 1_000_000),
            "invalid conversation cursor"
        );
        Ok(Self {
            threads,
            more: flag(&value, "more") || flag(&value, "searchIncomplete"),
            next_cursor: next,
            observed_at: string(&value, "observedAt"),
            next_snooze_wake_at: value["nextSnoozeWakeAt"]
                .as_str()
                .and_then(|at| OffsetDateTime::parse(at, &Rfc3339).ok()),
            search: flag(&value, "serverSearch"),
            query: string(&value, "_clientQuery"),
            navigation_pins_only: flag(&value, "navigationPinsOnly"),
            browse_priority: flag(&value, "_clientBrowsePriority"),
        })
    }
}

/// Produce a stable, source-qualified local tree. Filtering includes collapsed
/// children; no title can retarget a click or join identities across hosts.
pub fn visible_threads(
    threads: &[Thread],
    query: &str,
    lane: &str,
    kind: &str,
    profile: Option<usize>,
    expanded: &HashSet<String>,
) -> Vec<(usize, usize)> {
    visible_threads_with_unread(
        threads,
        query,
        lane,
        kind,
        profile,
        expanded,
        &HashSet::new(),
    )
}

/// View-one unread priority uses exact qualified keys and retains native lineage.
pub fn visible_threads_with_unread(
    threads: &[Thread],
    query: &str,
    lane: &str,
    kind: &str,
    profile: Option<usize>,
    expanded: &HashSet<String>,
    unread: &HashSet<String>,
) -> Vec<(usize, usize)> {
    let q = query.trim().to_lowercase();
    let browse = lane == "Browse";
    let priority = matches!(lane, "Browse" | "Open" | "Unread / Completed");
    let is_unread: Vec<_> = threads
        .iter()
        .map(|thread| priority && unread.contains(&thread.key()))
        .collect();
    let now = OffsetDateTime::now_utc();
    let shelves: Vec<_> = threads
        .iter()
        .map(|t| {
            if (browse || lane == "Pins") && t.shelf_pinned_at(now) {
                0
            } else if browse && t.action_label_at(now).is_some() {
                1
            } else if browse && t.browse_project_at(now) && t.working() {
                2
            } else {
                3
            }
        })
        .collect();
    let shared_project_tree =
        |a: usize, b: usize| shelves[a] == 3 && shelves[b] == 3 && is_unread[a] == is_unread[b];
    let by_id: HashMap<(usize, &str), usize> = threads
        .iter()
        .enumerate()
        .map(|(i, t)| ((t.profile, t.id.as_str()), i))
        .collect();
    let eligible: HashSet<usize> = threads
        .iter()
        .enumerate()
        .filter(|(_, t)| {
            profile.is_none_or(|p| p == t.profile)
                && t.matches_lane_at(lane, now)
                && (kind == "all" || t.kind() == kind.trim_end_matches('s'))
                && (q.is_empty()
                    || format!("{} {} {}", t.title, t.project, t.id)
                        .to_lowercase()
                        .contains(&q))
        })
        .map(|(i, _)| i)
        .collect();
    let mut roots: Vec<usize> = eligible
        .iter()
        .copied()
        .filter(|i| {
            let t = &threads[*i];
            t.kind() != "subagent"
                || t.parent()
                    .and_then(|id| by_id.get(&(t.profile, id)))
                    .is_none_or(|p| !eligible.contains(p) || !shared_project_tree(*i, *p))
        })
        .collect();
    let sort = |a: &usize, b: &usize| {
        let (left, right) = (&threads[*a], &threads[*b]);
        shelves[*a].cmp(&shelves[*b]).then_with(|| {
            if shelves[*a] == 0 {
                return left.pin_order(right);
            }
            is_unread[*b]
                .cmp(&is_unread[*a])
                .then_with(|| right.activity_at().cmp(left.activity_at()))
                .then_with(|| (left.profile, &left.id).cmp(&(right.profile, &right.id)))
        })
    };
    roots.sort_by(sort);
    let mut children: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in &eligible {
        let t = &threads[*i];
        if t.kind() == "subagent"
            && let Some(p) = t
                .parent()
                .and_then(|id| by_id.get(&(t.profile, id)))
                .filter(|p| eligible.contains(p) && shared_project_tree(*i, **p))
        {
            children.entry(*p).or_default().push(*i);
        }
    }
    for items in children.values_mut() {
        items.sort_by(sort);
    }
    let mut result = Vec::new();
    let mut visited = HashSet::new();
    let mut stack: Vec<(usize, usize)> = roots.into_iter().rev().map(|i| (i, 0)).collect();
    while let Some((i, depth)) = stack.pop() {
        if !visited.insert(i) {
            continue;
        }
        result.push((i, depth));
        if (!q.is_empty() || expanded.contains(&threads[i].key()))
            && let Some(kids) = children.get(&i)
        {
            for kid in kids.iter().rev() {
                stack.push((*kid, (depth + 1).min(12)));
            }
        }
    }
    // Malformed/cyclic native lineage remains reachable without inventing ancestry.
    let mut cycles: Vec<usize> = eligible
        .iter()
        .copied()
        .filter(|i| {
            !visited.contains(i) && {
                let mut current = *i;
                let mut seen = HashSet::new();
                while let Some(p) = threads[current]
                    .parent()
                    .and_then(|id| by_id.get(&(threads[current].profile, id)))
                {
                    if !seen.insert(current) {
                        return true;
                    }
                    if !eligible.contains(p) {
                        return false;
                    }
                    current = *p;
                }
                false
            }
        })
        .collect();
    cycles.sort_by(sort);
    result.extend(cycles.into_iter().map(|i| (i, 0)));
    result
}

pub struct Action {
    pub name: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub key: &'static str,
}
pub const ACTIONS: &[Action] = &[
    Action {
        name: "answer-drafts",
        label: "Saved answers",
        description: "Review retained answers and original source revisions",
        key: "",
    },
    Action {
        name: "new",
        label: "New",
        description: "Choose native project and defaults; review before creating",
        key: "",
    },
    Action {
        name: "commands",
        label: "Commands",
        description: "Find any action",
        key: "Ctrl+P",
    },
    Action {
        name: "command",
        label: "Enter command",
        description: "Enter an explicit slash command with arguments",
        key: "",
    },
    Action {
        name: "views",
        label: "Conversation filters",
        description: "Threads, unread, active, pinned and settled",
        key: "",
    },
    Action {
        name: "env",
        label: "Environment scope",
        description: "Browse one or all configured environments",
        key: "",
    },
    Action {
        name: "filter",
        label: "Thread type",
        description: "All, main conversations, subagents or forks",
        key: "",
    },
    Action {
        name: "refresh",
        label: "Refresh conversations",
        description: "Read native metadata independently for every host",
        key: "Ctrl+R",
    },
    Action {
        name: "more",
        label: "More conversations",
        description: "Load the next bounded native metadata pages",
        key: "",
    },
    Action {
        name: "search",
        label: "Switch",
        description: "Find loaded conversations; Search T3 for more",
        key: "Ctrl+F",
    },
    Action {
        name: "preview",
        label: "Preview highlighted conversation",
        description: "Read-only preview; does not change the attached thread",
        key: "",
    },
    Action {
        name: "parent",
        label: "Open parent conversation",
        description: "Use authoritative native lineage",
        key: "",
    },
    Action {
        name: "recent",
        label: "Recent conversations",
        description: "Return to an exact source and draft",
        key: "",
    },
    Action {
        name: "requests",
        label: "Pending requests",
        description: "Review exact native approval or question revisions",
        key: "Ctrl+Y",
    },
    Action {
        name: "needs-you",
        label: "Needs you",
        description: "Find native questions, approvals, and pending reviews across projects",
        key: "F2",
    },
    Action {
        name: "attach-image",
        label: "Attach image",
        description: "Stage a local PNG, JPEG, GIF, or WebP",
        key: "Ctrl+G",
    },
    Action {
        name: "paste-image",
        label: "Paste image",
        description: "Stage a bitmap from the local macOS clipboard",
        key: "Ctrl+Alt+V",
    },
    Action {
        name: "upload-image",
        label: "Upload staged image",
        description: "Start an upload for a staged image",
        key: "",
    },
    Action {
        name: "restore-image",
        label: "Restore image",
        description: "Use an image from a rejected or cleared send in the current draft",
        key: "",
    },
    Action {
        name: "remove-image",
        label: "Remove image",
        description: "Remove an image from this draft",
        key: "",
    },
    Action {
        name: "send",
        label: "Send draft",
        description: "Send the human message with native delivery semantics",
        key: "Ctrl+Enter | Ctrl+] | Ctrl+\\",
    },
    Action {
        name: "stop",
        label: "Stop active turn",
        description: "Independent Stop lane; native queue hold",
        key: "Ctrl+S",
    },
    Action {
        name: "delivery",
        label: "Delivery mode",
        description: "Auto, queue after active, or steer",
        key: "",
    },
    Action {
        name: "earlier",
        label: "Earlier messages",
        description: "Read an earlier native page; pause live detail",
        key: "",
    },
    Action {
        name: "latest",
        label: "Latest live conversation",
        description: "Resume the current native subscription",
        key: "",
    },
    Action {
        name: "activity",
        label: "Activity",
        description: "Inspect bounded tool source, arguments and results",
        key: "F5",
    },
    Action {
        name: "leaf-returns",
        label: "Leaf review returns",
        description: "Insert a returned review into this conversation’s draft",
        key: "",
    },
    Action {
        name: "review",
        label: "Changes and pull requests",
        description: "Read native workspace diff and linked PRs",
        key: "",
    },
    Action {
        name: "reviewed",
        label: "Mark reviewed / Settle",
        description: "Settle the selected or attached conversation; retained in Settled, not deleted",
        key: "Ctrl+T",
    },
    Action {
        name: "unreviewed",
        label: "Restore to inbox / Unsettle",
        description: "Unsettle the selected or attached conversation using its native revision",
        key: "",
    },
    Action {
        name: "snooze",
        label: "Move to Later",
        description: "Use native snooze; no client scheduler",
        key: "",
    },
    Action {
        name: "unsnooze",
        label: "Return from Later",
        description: "Clear native snooze with the current revision",
        key: "",
    },
    Action {
        name: "pin",
        label: "Navigation pin",
        description: "Toggle the compatibility navigation tag using the current native revision",
        key: "",
    },
    Action {
        name: "model",
        label: "Model",
        description: "Choose model, reasoning effort and speed from the native catalog",
        key: "",
    },
    Action {
        name: "editor-keys",
        label: "Editor keys",
        description: "Newline, send, selection, copy and focus",
        key: "",
    },
    Action {
        name: "override",
        label: "One-message model override",
        description: "Stage model/options for just the next message",
        key: "",
    },
    Action {
        name: "runtime",
        label: "Effective runtime",
        description: "Compare saved, requested and provider-reported selections",
        key: "",
    },
    Action {
        name: "destination",
        label: "Creation destination",
        description: "Pin exact environment/project independently of navigation",
        key: "",
    },
    Action {
        name: "native-defaults",
        label: "Native defaults",
        description: "Inspect inherited project and environment settings",
        key: "",
    },
    Action {
        name: "new-same",
        label: "New in same project",
        description: "Carry project identity; resolve native defaults afresh",
        key: "",
    },
    Action {
        name: "batch-receipts",
        label: "Task filing receipts",
        description: "Inspect acknowledged launches and remaining drafts",
        key: "",
    },
    Action {
        name: "recover",
        label: "Recovery",
        description: "Reconcile pending or unconfirmed operations by original identity",
        key: "",
    },
    Action {
        name: "reconnect",
        label: "Reconnect",
        description: "Replace this adapter connection; never replay writes",
        key: "",
    },
    Action {
        name: "recall",
        label: "Recall a sent prompt",
        description: "Restore a source-qualified human prompt into the composer",
        key: "",
    },
    Action {
        name: "edit",
        label: "Edit draft externally",
        description: "Use VISUAL or EDITOR; save back to the same conversation",
        key: "",
    },
    Action {
        name: "browse",
        label: "Threads",
        description: "Open pinned hubs, requests and projects",
        key: "F3",
    },
    Action {
        name: "theme",
        label: "Theme",
        description: "Choose Rex Native, a built-in preset or a custom theme",
        key: "",
    },
    Action {
        name: "details",
        label: "Details",
        description: "Inspect and copy the exact conversation source",
        key: "F4",
    },
    Action {
        name: "rex-tab",
        label: "Open in Rex tab",
        description: "Focus the highlighted conversation or open a new tab",
        key: "",
    },
    Action {
        name: "rex-split",
        label: "Open in Rex split",
        description: "Focus the highlighted conversation or open a native split",
        key: "",
    },
    Action {
        name: "rex-float",
        label: "Open in Rex float",
        description: "Focus the highlighted conversation or open a native float",
        key: "",
    },
    Action {
        name: "mouse",
        label: "Toggle mouse",
        description: "Mouse interaction or native terminal selection",
        key: "",
    },
    Action {
        name: "web",
        label: "Full T3 address",
        description: "Show the configured source environment URL",
        key: "",
    },
    Action {
        name: "help",
        label: "Keyboard help",
        description: "Show keyboard shortcuts for this view",
        key: "? / F8",
    },
    Action {
        name: "quit",
        label: "Exit",
        description: "Save drafts; native work continues",
        key: "Ctrl+Q",
    },
    Action {
        name: "find",
        label: "Find",
        description: "Search the current bounded transcript page",
        key: "",
    },
    Action {
        name: "find-next",
        label: "Next loaded message match",
        description: "Jump through the current page without a host request",
        key: "",
    },
    Action {
        name: "find-previous",
        label: "Previous loaded message match",
        description: "Return to the previous local match",
        key: "",
    },
    Action {
        name: "outline",
        label: "Loaded message outline",
        description: "Inspect or jump to exact source-qualified messages",
        key: "",
    },
    Action {
        name: "copy-draft",
        label: "Copy whole draft",
        description: "Copy exact draft text without moving the caret",
        key: "Ctrl+Alt+C",
    },
    Action {
        name: "copy",
        label: "Copy exact text",
        description: "Choose answer, draft, page, detail, code or inspected tool text",
        key: "",
    },
    Action {
        name: "project",
        label: "Browse project",
        description: "Scope loaded conversations without changing creation destination",
        key: "",
    },
    Action {
        name: "saved-launches",
        label: "Saved launch forms and task lists",
        description: "Restore imported unsent forms and remaining human task lists",
        key: "",
    },
    Action {
        name: "clear",
        label: "Clear draft with recall",
        description: "Keep cleared text in durable human prompt recall",
        key: "",
    },
    Action {
        name: "launch-defaults-reset",
        label: "Refresh staged launch defaults",
        description: "Explicitly reset model and workspace while preserving human text",
        key: "",
    },
];

/// Local context for the first screen of the action picker.
#[derive(Clone, Copy, Debug, Default)]
pub struct ActionContext {
    pub conversation: bool,
    pub requests: bool,
    pub running: bool,
    pub recovery: bool,
}

/// Recommend a short list on open, or search the action index.
pub fn ranked_actions(query: &str, context: ActionContext) -> Vec<usize> {
    use nucleo_matcher::{
        Config, Matcher, Utf32Str,
        pattern::{AtomKind, CaseMatching, Normalization, Pattern},
    };
    let query = query.trim().trim_start_matches('/');
    if query.is_empty() {
        return recommended_actions(context);
    }
    let pattern = Pattern::new(
        query,
        CaseMatching::Ignore,
        Normalization::Smart,
        AtomKind::Fuzzy,
    );
    let mut matcher = Matcher::new(Config::DEFAULT);
    let mut scratch = Vec::new();
    let mut matches: Vec<_> = ACTIONS
        .iter()
        .enumerate()
        .filter(|(_, action)| action.name != "commands")
        .filter_map(|(index, action)| {
            let text = format!(
                "{} {} {} {}",
                action.name, action.label, action.description, action.key
            );
            pattern
                .score(Utf32Str::new(&text, &mut scratch), &mut matcher)
                .map(|score| (action.name != query, std::cmp::Reverse(score), index))
        })
        .collect();
    matches.sort_unstable();
    matches.truncate(12);
    matches.into_iter().map(|(_, _, index)| index).collect()
}

/// Slash names complete by prefix using the same action index as the picker.
pub fn slash_actions(prefix: &str, context: ActionContext) -> Vec<usize> {
    if prefix.is_empty() {
        return recommended_actions(context);
    }
    ACTIONS
        .iter()
        .enumerate()
        .filter(|(_, action)| action.name.starts_with(prefix))
        .map(|(index, _)| index)
        .take(12)
        .collect()
}

fn recommended_actions(context: ActionContext) -> Vec<usize> {
    [
        ("search", true),
        ("new", true),
        ("find", context.conversation),
        ("model", context.conversation),
        ("requests", context.requests),
        ("stop", context.running),
        ("recover", context.recovery),
        ("browse", true),
        ("needs-you", true),
        ("details", context.conversation),
        ("activity", context.conversation),
    ]
    .into_iter()
    .filter(|(_, visible)| *visible)
    .filter_map(|(name, _)| ACTIONS.iter().position(|action| action.name == name))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn thread(profile: usize, id: &str, parent: Option<&str>) -> Thread {
        Thread::parse(profile,json!({"id":id,"title":id,"lineage":{"parentThreadId":parent,"relationshipToParent":parent.map(|_|"subagent")},"inbox":{"settled":false}})).unwrap()
    }

    #[test]
    fn scheduled_tasks_decode_nullable_times_and_require_native_metadata() {
        let task = json!({
            "id": "task", "title": "Review releases", "projectId": "project",
            "threadId": "hub-thread", "scheduleKind": "fixed_time",
            "nextRunAt": "2030-01-02T09:00:00.000Z", "blocked": false,
        });
        let page = json!({"tasks": [task.clone()], "totalCount": 3, "more": true});
        let feed = ScheduledTaskFeed::parse(&page).unwrap();
        assert_eq!(feed.status, ScheduledTaskStatus::Ready);
        assert!(feed.more);
        assert_eq!(feed.total_count, 3);
        assert_eq!(feed.tasks[0].next_run_at.unwrap().hour(), 9);
        assert_eq!(feed.tasks[0].thread_id.as_deref(), Some("hub-thread"));

        let mut webhook = task.clone();
        webhook["scheduleKind"] = json!("webhook");
        webhook["nextRunAt"] = Value::Null;
        webhook["threadId"] = Value::Null;
        webhook["blocked"] = json!(true);
        let feed =
            ScheduledTaskFeed::parse(&json!({"tasks": [webhook], "totalCount": 1, "more": false}))
                .unwrap();
        assert!(feed.tasks[0].next_run_at.is_none());
        assert!(feed.tasks[0].thread_id.is_none());
        assert!(feed.tasks[0].blocked);

        let mut missing = task.clone();
        missing.as_object_mut().unwrap().remove("nextRunAt");
        let mut invalid = task.clone();
        invalid["nextRunAt"] = json!("2030-02-30T09:00:00Z");
        for bad in [
            json!({"tasks": [missing], "totalCount": 1, "more": false}),
            json!({"tasks": [invalid], "totalCount": 1, "more": false}),
            json!({"tasks": [task.clone(), task], "totalCount": 2, "more": false}),
            json!({"tasks": []}),
            json!({"tasks": vec![Value::Null; 101], "more": true}),
        ] {
            assert!(ScheduledTaskFeed::parse(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn hub_titles_bind_only_to_a_pinned_thread_in_the_configured_project() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("hub-routing.json");
        std::fs::write(
            &path,
            r#"{"hubs":{"sample":{"name":"Work","project":"fleet","pin":"Fleet Hub"}},
                "projects":{"fleet":{"id":"project-a","environment":"desk","path":"/ignored"}}}"#,
        )
        .unwrap();
        let hubs = HubRouting::read(&path).unwrap();
        let mut row = Thread::parse(
            0,
            json!({"id":"hub","title":"Fleet Hub","projectId":"project-a",
                "inbox":{"pinnedAt":"2026-11-29T14:00:00Z"}}),
        )
        .unwrap();
        assert_eq!(hubs.hub_name(&row, "desk"), Some("Work"));
        assert_eq!(hubs.hub_name(&row, "server"), None);
        row.project_id = "project-b".into();
        assert_eq!(hubs.hub_name(&row, "desk"), None);
        row.project_id = "project-a".into();
        row.raw["inbox"]["pinnedAt"] = Value::Null;
        assert_eq!(hubs.hub_name(&row, "desk"), None);
        row.raw["inbox"]["navigationPinned"] = json!(true);
        assert_eq!(hubs.hub_name(&row, "desk"), None);
    }

    #[test]
    fn browse_keeps_pin_order_and_keeps_child_questions_inside_the_thread() {
        let mut rows = vec![
            thread(0, "parent", None),
            thread(0, "legacy", Some("parent")),
            thread(0, "later-key", None),
            thread(0, "early-key", None),
            thread(0, "needs-you", Some("parent")),
            thread(0, "closed", None),
        ];
        rows[1].raw["inbox"] = json!({"navigationPinned":true,"settled":true});
        for (index, key) in [(2, "t"), (3, "g")] {
            rows[index].raw["inbox"] = json!({"pinnedAt":"2026-11-29T14:00:00Z","pinOrderKey":key});
        }
        rows[4].raw["inbox"] = json!({"pendingRequestCount":1,"pendingRequestId":"q","pendingRequestType":"user_input"});
        rows[5].raw["inbox"] = json!({"settled":true});
        assert_eq!(
            visible_threads(&rows, "", "Browse", "all", None, &HashSet::new()),
            vec![(3, 0), (2, 0), (0, 0)]
        );
        assert_eq!(rows[4].human_request(), Some(("q", "user_input")));
        assert_eq!(
            visible_threads(&rows, "", "Needs you", "all", None, &HashSet::new()),
            vec![]
        );
        rows[0].raw["inbox"] = rows[4].raw["inbox"].clone();
        assert_eq!(
            visible_threads(&rows, "", "Needs you", "all", None, &HashSet::new()),
            vec![(0, 0)]
        );
        rows[0].raw["inbox"]["pendingRequestId"] = json!("");
        assert_eq!(
            visible_threads(&rows, "", "Needs you", "all", None, &HashSet::new()),
            vec![]
        );
    }

    #[test]
    fn shelves_exclude_nested_and_snoozed_pins_but_keep_native_offers() {
        let wake = "2099-12-03T13:00:00Z";
        let wake_at = OffsetDateTime::parse(wake, &Rfc3339).unwrap();
        let marker = json!({"pinnedAt":"2026-12-03T12:00:00Z"});
        let mut rows = vec![
            thread(0, "sleeping", None),
            thread(0, "child", Some("listed")),
            thread(0, "side-chat", None),
            thread(0, "settled", None),
            thread(0, "archived", None),
            thread(0, "deleted", None),
            thread(0, "listed", None),
            thread(1, "listed", None),
            thread(0, "legacy-only", None),
        ];
        for row in &mut rows {
            row.raw["inbox"] = marker.clone();
        }
        rows[0].raw["inbox"] = json!({
            "pinnedAt": marker["pinnedAt"], "snoozedUntil": wake, "effectiveSnoozeUntil": wake,
            "pendingRequestId": "question", "pendingRequestType": "user_input", "activeRunId": "run",
        });
        rows[0].status = "running".into();
        rows[2].raw["lineage"]["sideChat"] = json!(true);
        rows[3].raw["inbox"]["settled"] = json!(true);
        rows[4].raw["archivedAt"] = marker["pinnedAt"].clone();
        rows[5].raw["deletedAt"] = marker["pinnedAt"].clone();
        rows[8].raw["inbox"] = json!({"navigationPinned":true});
        assert_eq!(
            visible_threads(&rows, "", "Pins", "all", None, &HashSet::new()),
            vec![(6, 0), (7, 0)]
        );
        assert_eq!(
            rows[0].action_label_at(wake_at - time::Duration::seconds(1)),
            None
        );
        assert!(!rows[0].shelf_pinned_at(wake_at - time::Duration::seconds(1)));
        assert!(rows[0].shelf_pinned_at(wake_at));
        assert_eq!(rows[0].human_request(), Some(("question", "user_input")));
        assert_eq!(rows[0].action_label_at(wake_at), Some("Question"));
        rows[0].raw["inbox"]["effectiveSnoozeUntil"] = json!("");
        assert_eq!(
            rows[0].action_label_at(wake_at - time::Duration::seconds(1)),
            Some("Question")
        );
        rows[0].raw["inbox"]["settled"] = json!(true);
        assert_eq!(rows[0].action_label_at(wake_at), None);
        assert!(rows[0].human_request().is_some());
        assert!(rows[8].navigation_pinned());
    }

    #[test]
    fn old_shell_attention_stays_out_of_the_dashboard_without_losing_its_offer() {
        let now = OffsetDateTime::parse("2026-03-15T12:00:00Z", &Rfc3339).unwrap();
        let mut row = thread(0, "waiting", None);
        row.raw["inbox"] = json!({
            "pendingRequestId":"approval","pendingRequestType":"approval",
            "activityAt":"2026-03-01T11:59:59Z","updatedAt":"2026-03-15T12:00:00Z"
        });
        assert_eq!(row.action_label_at(now), None);
        assert!(row.human_request().is_some());
        row.raw["inbox"]["activityAt"] = Value::Null;
        row.updated_at = "2026-03-01T11:59:59Z".into();
        assert_eq!(row.action_label_at(now), None);
        row.raw["inbox"]["activityAt"] = json!("2026-03-01T12:00:00Z");
        assert_eq!(row.action_label_at(now), Some("Approval"));
        row.raw["inbox"]["activityAt"] = json!("2026-01-01T12:00:00Z");
        row.status = "running".into();
        row.raw["inbox"]["activeRunId"] = json!("native-run");
        assert_eq!(row.action_label_at(now), Some("Approval"));
    }

    #[test]
    fn palette_shows_recovery_only_when_available_or_searched() {
        let context = ActionContext::default();
        let names = |indices: Vec<usize>| {
            indices
                .into_iter()
                .map(|index| ACTIONS[index].name)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(ranked_actions("", context)),
            ["search", "new", "browse", "needs-you"]
        );
        let full_context = ActionContext {
            conversation: true,
            running: true,
            recovery: true,
            requests: false,
        };
        let recommendations = names(ranked_actions("", full_context));
        assert_eq!(recommendations[..4], ["search", "new", "find", "model"]);
        assert!(recommendations.contains(&"recover"));
        assert!(recommendations.contains(&"stop"));
        assert_eq!(names(ranked_actions("recover", context))[0], "recover");
        assert_eq!(
            names(slash_actions("reco", context)),
            ["recover", "reconnect"]
        );
        assert!(ranked_actions("conversation", context).len() <= 12);
    }
    #[test]
    fn running_honors_native_background_work_and_older_adapter_fallback() {
        for status in ["completed", "waiting"] {
            let row = Thread::parse(
                0,
                json!({"id":"background","status":status,"inbox":{"working":true}}),
            )
            .unwrap();
            assert!(row.running(), "native background work: {status}");
            assert!(
                !row.matches_lane("Open"),
                "background work is not Completed"
            );
        }
        for status in [
            "completed",
            "stopped",
            "interrupted",
            "idle",
            "failed",
            "waiting",
        ] {
            let row = Thread::parse(
                0,
                json!({"id":"exact","status":status,"inbox":{"working":false,"runId":"old-run"}}),
            )
            .unwrap();
            assert!(!row.working(), "{status}");
        }
        for status in ["preparing", "queued", "starting", "running", "waiting"] {
            let mut row = Thread::parse(
                0,
                json!({"id":"exact","status":status,"inbox":{"activeRunId":"active-run"}}),
            )
            .unwrap();
            assert!(row.working(), "{status}");
            row.raw["inbox"]["pendingRequestCount"] = json!(1);
            assert!(!row.working() && row.attention());
        }
        let mut row = Thread::parse(0, json!({"id":"done","status":"completed","updatedAt":"2026-11-02T12:00:00Z","inbox":{"runId":"native-run","latestRunCompletedAt":"2026-11-02T11:59:00Z"}})).unwrap();
        let original = row.completion_generation().unwrap();
        row.updated_at = "2026-11-02T13:00:00Z".into();
        assert_eq!(row.completion_generation().as_ref(), Some(&original));
        row.raw["inbox"]["latestRunCompletedAt"] = json!("2026-11-02T12:01:00Z");
        assert_ne!(row.completion_generation().as_ref(), Some(&original));
    }

    #[test]
    fn collapsed_children_remain_searchable_and_hosts_do_not_alias() {
        let rows = vec![
            thread(0, "root", None),
            thread(0, "needle", Some("root")),
            thread(1, "root", None),
        ];
        assert_eq!(
            visible_threads(&rows, "", "All", "all", None, &HashSet::new()).len(),
            2
        );
        assert_eq!(
            visible_threads(&rows, "needle", "All", "all", None, &HashSet::new()),
            vec![(1, 0)]
        );
        let open = HashSet::from([rows[0].key()]);
        assert_eq!(
            visible_threads(&rows, "", "All", "all", None, &open).len(),
            3
        );
    }
    #[test]
    fn newest_order_uses_meaningful_activity_and_pins_have_a_separate_scope() {
        let mut rows: Vec<_> = [
            ("completed", "2026-11-02T10:00:00Z"),
            ("running", "2026-11-02T09:00:00Z"),
            ("completed", "2026-11-02T08:00:00Z"),
        ]
        .into_iter()
        .enumerate()
        .map(|(index, (status, updated))| {
            Thread::parse(
                0,
                json!({"id":format!("thread-{index}"),"status":status,"updatedAt":updated,
                    "lineage":{"parentThreadId":null},"inbox":{"settled":false,"activityAt":updated}}),
            )
            .unwrap()
        })
        .collect();
        let visible = |threads: &[Thread]| {
            visible_threads(threads, "", "Unreviewed", "all", None, &HashSet::new())
        };
        assert_eq!(visible(&rows), vec![(0, 0), (1, 0), (2, 0)]);
        rows[1].updated_at = "2026-11-02T11:00:00Z".into();
        assert_eq!(visible(&rows), vec![(0, 0), (1, 0), (2, 0)]);
        rows[1].raw["inbox"]["activityAt"] = json!("2026-11-02T11:00:00Z");
        assert_eq!(visible(&rows), vec![(1, 0), (0, 0), (2, 0)]);
        rows[2].raw["inbox"]["navigationPinned"] = json!(true);
        assert_eq!(visible(&rows), vec![(1, 0), (0, 0), (2, 0)]);
        let pins =
            |threads: &[Thread]| visible_threads(threads, "", "Pins", "all", None, &HashSet::new());
        assert!(pins(&rows).is_empty());
        rows[2].raw["inbox"]["pinnedAt"] = json!("2026-11-02T11:00:00Z");
        assert_eq!(pins(&rows), vec![(2, 0)]);
        rows[2].raw["inbox"]["settled"] = json!(true);
        assert_eq!(visible(&rows), vec![(1, 0), (0, 0)]);
        assert!(pins(&rows).is_empty());
    }

    #[test]
    fn read_priority_is_independent_of_running_and_settlement() {
        let rows: Vec<_> = [
            ("completed", false, 0, "2026-11-02T10:00:00Z"),
            ("idle", false, 0, "2026-11-02T08:00:00Z"),
            ("running", false, 0, "2026-11-02T11:00:00Z"),
            ("waiting", false, 1, "2026-11-02T12:00:00Z"),
            ("failed", true, 0, "2026-11-02T13:00:00Z"),
        ]
        .into_iter()
        .enumerate()
        .map(|(index, (status, settled, requests, at))| {
            Thread::parse(
                0,
                json!({"id":format!("thread-{index}"),"status":status,
                "lineage":{"parentThreadId":null},"inbox":{"settled":settled,
                "pendingRequestCount":requests,"activityAt":at}}),
            )
            .unwrap()
        })
        .collect();
        let unread = HashSet::from([rows[1].key()]);
        assert_eq!(
            visible_threads_with_unread(&rows, "", "Open", "all", None, &HashSet::new(), &unread),
            vec![(1, 0), (0, 0)]
        );
        assert_eq!(
            visible_threads(&rows, "", "Running", "all", None, &HashSet::new()),
            vec![(4, 0), (3, 0), (2, 0)]
        );
        assert_eq!(
            visible_threads(&rows, "", "Settled", "all", None, &HashSet::new()),
            vec![(4, 0)]
        );
        assert!(rows[4].reviewed() && rows[4].running());
    }

    #[test]
    fn unread_child_stays_reachable_ahead_of_its_read_parent() {
        let rows = vec![
            thread(0, "parent", None),
            thread(0, "child", Some("parent")),
        ];
        let unread = HashSet::from([rows[1].key()]);
        assert_eq!(
            visible_threads_with_unread(&rows, "", "Open", "all", None, &HashSet::new(), &unread),
            vec![(1, 0), (0, 0)]
        );
    }

    #[test]
    fn viewing_does_not_settle_and_unknown_is_explicit() {
        let t = thread(0, "x", None);
        assert_eq!(t.lane(), "Inbox");
        assert!(!t.reviewed());
        let t = Thread::parse(0, json!({"id":"x"})).unwrap();
        assert_eq!(t.lane(), "Unknown");
    }
    #[test]
    fn duplicate_identity_is_rejected() {
        assert!(ThreadPage::parse(0, json!({"threads":[{"id":"x"},{"id":"x"}]})).is_err());
    }
    #[test]
    fn cycle_is_reachable() {
        let rows = vec![thread(0, "a", Some("b")), thread(0, "b", Some("a"))];
        assert_eq!(
            visible_threads(&rows, "", "All", "all", None, &HashSet::new()).len(),
            2
        );
    }
}
