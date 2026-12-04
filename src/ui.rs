//! Frame data shared by the controller and SLT terminal.

use std::sync::Arc;
use time::OffsetDateTime;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Dev,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Focus {
    #[default]
    Navigator,
    Transcript,
    Composer,
    Inspector,
}

#[derive(Clone, Debug, Default)]
pub struct View {
    pub title: String,
    pub loading: bool,
    pub lane: String,
    pub rows: Arc<[ThreadView]>,
    pub environments: Vec<EnvironmentStatus>,
    pub browse_incomplete: bool,
    pub selected: usize,
    pub messages: Arc<[MessageView]>,
    pub(crate) context: Arc<[ContextItem]>,
    pub transcript_scroll: usize,
    pub follow: bool,
    pub status: String,
    pub notice: String,
    pub inspector: Vec<(String, String)>,
    pub requests: usize,
    pub pending: usize,
}

#[derive(Clone, Debug)]
pub(crate) struct ContextItem {
    pub heading: &'static str,
    pub summary: String,
    pub actions: Vec<(&'static str, crate::slt_ui::Action)>,
}

#[derive(Clone, Debug)]
pub struct EnvironmentStatus {
    pub label: String,
    pub badge: String,
    pub online: bool,
}

/// A read-only queue row, keyed by its native URL or source-qualified schedule ID.
#[derive(Clone, Debug)]
pub(crate) struct QueueRow {
    pub key: String,
    pub title: String,
    pub meta: String,
    pub detail: String,
    pub pr: Option<PullRequestRow>,
}

#[derive(Clone, Debug)]
pub(crate) struct PullRequestRow {
    pub number: u64,
    pub repository: String,
    pub ci: Option<crate::github_queue::CiStatus>,
}

/// A schedule row and its next runnable occurrence, if known.
#[derive(Clone, Debug)]
pub(crate) struct ScheduleRow {
    pub row: QueueRow,
    pub next_run_at: Option<OffsetDateTime>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct DashboardQueue {
    pub reviews: Vec<QueueRow>,
    pub authored_open: Vec<QueueRow>,
    pub failures: Vec<QueueRow>,
    pub merged: Vec<QueueRow>,
    pub schedules: Vec<ScheduleRow>,
    pub review_count: Option<u64>,
    pub authored_open_count: Option<u64>,
    pub merged_total: Option<u64>,
    pub github_status: String,
    pub schedule_count: Option<usize>,
    pub schedules_status: String,
}

/// Stable source shared by conversation tabs and actual human requests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Source {
    pub profile: usize,
    pub thread: String,
    pub environment: String,
    pub environment_label: String,
    pub environment_badge: String,
    pub project_id: String,
    pub project: String,
}

impl Source {
    pub(crate) fn project_key(&self) -> String {
        format!("{}\0{}", self.environment, self.project_id)
    }
}

#[derive(Clone, Debug, Default)]
pub struct ThreadView {
    pub key: String,
    pub title: String,
    pub source: Source,
    pub hide_from_browse_projects: bool,
    pub failed: bool,
    pub pinned: bool,
    pub hub: bool,
    pub host_badge: bool,
    pub project_host_badge: bool,
    pub needs_you: bool,
    pub working: bool,
    pub subagent_count: u64,
    pub snooze_wake_at: Option<OffsetDateTime>,
    pub action_label: String,
    pub section: String,
}

#[derive(Clone, Debug, Default)]
pub struct MessageView {
    pub key: String,
    pub(crate) links: crate::reports::LinkContext,
    pub role: String,
    pub card: Option<NativeCard>,
    pub(crate) review_label: Option<&'static str>,
    pub time: Option<String>,
    pub text: Arc<str>,
    pub revision: Arc<str>,
    pub streaming: bool,
    pub truncated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardKind {
    Tool,
    Delegate,
    Request,
    Rollover,
    PullRequest,
    Diff,
}

#[derive(Clone, Debug)]
pub struct NativeCard {
    pub kind: CardKind,
    pub title: String,
    pub badge: String,
    pub summary: String,
    pub source: String,
    pub run: String,
    /// Present only for a supported offer on this exact live conversation.
    pub request_id: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Modal {
    pub title: String,
    pub description: String,
    pub items: Vec<ModalItem>,
    pub selected: usize,
    pub scroll: usize,
    pub detail: String,
    pub editor: bool,
    pub multiline: bool,
    pub footer: String,
    pub action_stamp: u64,
    pub question: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ModalItem {
    pub label: String,
    pub description: String,
    pub checked: bool,
}

/// Measurements from SLT's last completed frame, in scroll-content rows.
#[derive(Clone, Debug, Default)]
pub(crate) struct TranscriptLayout {
    pub items: Vec<(String, usize, usize)>,
    pub top: usize,
    pub follow: bool,
    #[cfg(test)]
    pub visible: usize,
    pub max: usize,
    pub width: u16,
}

impl TranscriptLayout {
    pub(crate) fn item_offset(&self, key: &str) -> Option<usize> {
        self.items
            .iter()
            .find(|(id, _, _)| id == key)
            .map(|(_, start, _)| *start)
    }

    pub(crate) fn item_at(&self, offset: usize) -> Option<(&str, usize)> {
        self.items
            .iter()
            .find(|(_, start, height)| offset >= *start && offset < start.saturating_add(*height))
            .map(|(id, start, _)| (id.as_str(), offset - *start))
    }
}
