//! Project read-only launcher data and route explicitly activated pointers.
use super::*;
use crate::{
    github_queue::{GithubQueue, QueueKind, QueueState},
    scratchpad::Intent as Pointer,
    slt_ui::SurfaceState,
    ui::{DashboardQueue, QueueRow},
};

impl DashboardQueue {
    pub(super) fn update_github(&mut self, github: &GithubQueue) {
        use QueueKind::{FailingCi, RecentlyMerged, ReviewRequested};
        self.review_count = github.state(ReviewRequested).live_count();
        self.merged_total = github
            .state(RecentlyMerged)
            .last_success()
            .map(|snapshot| snapshot.total_count);
        let mut status = Vec::new();
        for (kind, label, rows) in [
            (ReviewRequested, "Review requested", &mut self.reviews),
            (FailingCi, "Failing CI", &mut self.failures),
            (RecentlyMerged, "Recently merged", &mut self.merged),
        ] {
            let category = github.state(kind);
            rows.clear();
            if let QueueState::Unavailable { error, cached } = category {
                let reason = error.to_string();
                if !status.contains(&reason) {
                    status.push(reason);
                }
                if cached.is_some() {
                    status.push(format!("{label} cached"));
                }
            }
            if let Some(snapshot) = category.last_success() {
                if kind != RecentlyMerged && snapshot.total_count > snapshot.rows.len() as u64 {
                    status.push(format!(
                        "{label}: {} of {}",
                        snapshot.rows.len(),
                        snapshot.total_count
                    ));
                }
                for pr in &snapshot.rows {
                    let meta = format!("{}#{}", pr.repository, pr.number);
                    rows.push(QueueRow {
                        key: pr.url.clone(),
                        title: pr.title.clone(),
                        meta: meta.clone(),
                        detail: format!("{label} · {meta}\n{}\n{}", pr.title, pr.url),
                    });
                }
            }
        }
        self.github_status = status.join(" · ");
    }

    fn pr_report(&self, query: &str) -> String {
        let (scope, search) = query.split_once(char::is_whitespace).unwrap_or((query, ""));
        let (indices, search): (&[usize], &str) = match scope {
            "open" => (&[0, 1], search),
            "waiting" | "reviews" => (&[0], search),
            "ci" | "failures" => (&[1], search),
            "merged" => (&[2], search),
            _ => (&[0, 1, 2], query),
        };
        let term = search.trim().to_lowercase();
        let mut sections = Vec::new();
        let groups = [
            ("PRs waiting", &self.reviews),
            ("CI failures", &self.failures),
            ("Recently merged", &self.merged),
        ];
        for index in indices {
            let (label, rows) = groups[*index];
            let matches: Vec<_> = rows
                .iter()
                .filter(|row| row.detail.to_lowercase().contains(&term))
                .map(|row| format!("{} · {}\n{}", row.meta, row.title, row.key))
                .collect();
            if !matches.is_empty() {
                sections.push(format!("{label}\n{}", matches.join("\n\n")));
            }
        }
        if sections.is_empty() {
            sections.push("No matching PRs in the loaded queue.".into());
        }
        if let Some(total) = self.merged_total
            && indices.contains(&2)
            && total > self.merged.len() as u64
        {
            sections.push(format!("Recently merged: {} of {total}", self.merged.len()));
        }
        if !self.github_status.is_empty() {
            sections.push(self.github_status.clone());
        }
        sections.join("\n\n")
    }
}

impl App {
    pub(super) fn update_dashboard_schedules(&self, queue: &mut DashboardQueue) {
        queue.schedules.clear();
        queue.schedule_count = None;
        let mut notes = Vec::new();
        for (profile, feed) in self
            .scheduled_task_feeds()
            .filter(|(p, _)| self.scope.is_none_or(|selected| selected == *p))
        {
            let env = &self.environments[profile];
            let note = match feed.status {
                ScheduledTaskStatus::Ready => {
                    *queue.schedule_count.get_or_insert(0) += feed.total_count as usize;
                    feed.more.then_some("more schedules available")
                }
                ScheduledTaskStatus::Pending => Some("checking schedules"),
                ScheduledTaskStatus::Unsupported => Some("schedules unsupported"),
                ScheduledTaskStatus::Unavailable if feed.tasks.is_empty() => {
                    Some("schedules unavailable")
                }
                ScheduledTaskStatus::Unavailable => Some("schedules cached"),
            };
            if let Some(note) = note {
                notes.push(format!("{} · {note}", env.label));
            }
            for task in &feed.tasks {
                let next = if task.blocked {
                    "Blocked".into()
                } else if let Some(at) = task.next_run_at {
                    match time::UtcOffset::local_offset_at(at)
                        .ok()
                        .and_then(|offset| at.checked_to_offset(offset))
                    {
                        Some(local) => {
                            format!("{} {:02}:{:02}", local.date(), local.hour(), local.minute())
                        }
                        None => format!("{} {:02}:{:02} UTC", at.date(), at.hour(), at.minute()),
                    }
                } else {
                    "Next run pending".into()
                };
                let hub = self.scheduled_task_hub(profile, task).unwrap_or(&env.label);
                queue.schedules.push(QueueRow {
                    key: format!("{}\0{}", env.id, task.id),
                    title: task.title.clone(),
                    meta: if feed.status == ScheduledTaskStatus::Ready {
                        next.clone()
                    } else {
                        format!("cached · {next}")
                    },
                    detail: format!(
                        "{} · {}\n{}\nSchedule ON · {}\nNext run: {next}",
                        env.label, hub, task.title, task.schedule_kind
                    ),
                });
            }
        }
        queue.schedules_status = notes.join(" · ");
    }

    pub(super) fn scratchpad_pointer(
        &mut self,
        intent: Pointer,
        surface: &mut SurfaceState,
    ) -> Result<()> {
        match intent {
            Pointer::Find(query) | Pointer::Open(query) if !query.starts_with("t3-thread://") => {
                self.switcher();
                self.modal_editor = query;
                self.filter_switcher();
            }
            Pointer::Open(link) | Pointer::Find(link) => {
                let source =
                    super::thread_link::resolve(&link, None, &self.environments, &self.threads)?;
                self.open_selected_source(source, surface)?;
            }
            Pointer::PullRequests(query) => {
                self.detail("Pull requests", surface.queue.pr_report(&query))
            }
            Pointer::Help => surface.show_help(),
            Pointer::Float => {
                surface.scratchpad.flush(&self.state)?;
                self.open_rex(None, rex::Placement::Float, PaneView::Scratchpad)?;
            }
            Pointer::EditorLimitReached => {
                self.notice = "Scratchpad edit exceeds the draft limit".into()
            }
            Pointer::Capture | Pointer::DraftChanged(_) => {
                unreachable!("scratchpad consumes local edits")
            }
        }
        Ok(())
    }
}
