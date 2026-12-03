//! Project read-only launcher data and route explicitly activated pointers.
use super::*;
use crate::{
    github_queue::{CiStatus, GithubQueue, QueueKind, QueuePr, QueueState},
    scratchpad::Intent as Pointer,
    slt_ui::SurfaceState,
    ui::{DashboardQueue, PullRequestRow, QueueRow, ScheduleRow},
};

impl DashboardQueue {
    pub(super) fn update_github(&mut self, github: &GithubQueue) {
        use QueueKind::{AuthoredOpen, FailingCi, RecentlyMerged, ReviewRequested};
        self.review_count = github.state(ReviewRequested).live_count();
        self.authored_open_count = github.state(AuthoredOpen).live_count();
        self.merged_total = github
            .state(RecentlyMerged)
            .last_success()
            .map(|snapshot| snapshot.total_count);
        let mut status = Vec::new();
        for (kind, label, rows) in [
            (ReviewRequested, "Review requested", &mut self.reviews),
            (AuthoredOpen, "My open PRs", &mut self.authored_open),
            (FailingCi, "CI failures", &mut self.failures),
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
                    let ci = matches!(kind, AuthoredOpen | FailingCi).then_some(match category {
                        QueueState::Live(_) if kind == FailingCi => CiStatus::Failed,
                        QueueState::Live(_) => pr.ci,
                        _ => CiStatus::Unknown,
                    });
                    let label = if kind == AuthoredOpen { "" } else { label };
                    rows.push(pull_request_row(pr, label, ci));
                }
            }
        }
        self.github_status = status.join(" · ");
    }

    fn pr_report(&self, query: &str) -> String {
        let (scope, search) = query.split_once(char::is_whitespace).unwrap_or((query, ""));
        use QueueKind::{AuthoredOpen, FailingCi, RecentlyMerged, ReviewRequested};
        let (groups, search): (&[QueueKind], &str) = match scope {
            "open" => (&[AuthoredOpen, ReviewRequested, FailingCi], search),
            "waiting" | "reviews" => (&[ReviewRequested], search),
            "ci" | "failures" => (&[FailingCi], search),
            "merged" => (&[RecentlyMerged], search),
            _ => (
                &[ReviewRequested, AuthoredOpen, FailingCi, RecentlyMerged],
                query,
            ),
        };
        let term = search.trim().to_lowercase();
        let mut sections = Vec::new();
        for group in groups {
            let (label, rows) = match group {
                ReviewRequested => ("PRs waiting", &self.reviews),
                FailingCi => ("CI failures", &self.failures),
                AuthoredOpen => ("My open PRs", &self.authored_open),
                RecentlyMerged => ("Recently merged", &self.merged),
            };
            let matches: Vec<_> = rows
                .iter()
                .filter(|row| {
                    row.title.to_lowercase().contains(&term)
                        || row.detail.to_lowercase().contains(&term)
                })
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
            && groups.contains(&RecentlyMerged)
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

fn pull_request_row(pr: &QueuePr, category: &str, ci: Option<CiStatus>) -> QueueRow {
    let meta = format!("{}#{}", pr.repository, pr.number);
    let status = ci.map_or(String::new(), |ci| format!(" · {}", ci.label()));
    let category = if category.is_empty() {
        String::new()
    } else {
        format!("{category} · ")
    };
    QueueRow {
        key: pr.url.clone(),
        title: pr.title.clone(),
        detail: format!("{category}{meta}{status}\n\n{}", pr.url),
        meta,
        pr: Some(PullRequestRow {
            number: pr.number,
            repository: pr.repository.clone(),
            ci,
        }),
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
                    let local = domain::local_schedule_time(at);
                    let suffix = if local.is_some() { "" } else { " UTC" };
                    let at = local.unwrap_or(at);
                    format!("{} {:02}:{:02}{suffix}", at.date(), at.hour(), at.minute())
                } else {
                    "Next run pending".into()
                };
                let location = self
                    .scheduled_task_hub(profile, task)
                    .filter(|hub| !hub.eq_ignore_ascii_case(&env.label))
                    .map_or_else(|| env.label.clone(), |hub| format!("{} · {hub}", env.label));
                queue.schedules.push(ScheduleRow {
                    next_run_at: task.next_run_at.filter(|_| !task.blocked),
                    row: QueueRow {
                        pr: None,
                        key: format!("{}\0{}", env.id, task.id),
                        title: task.title.clone(),
                        meta: if feed.status == ScheduledTaskStatus::Ready {
                            next.clone()
                        } else {
                            format!("cached · {next}")
                        },
                        detail: format!(
                            "{location}\n{}\nSchedule ON · {}\nNext run: {next}",
                            task.title, task.schedule_kind
                        ),
                    },
                });
            }
        }
        queue.schedules.sort_by(|left, right| {
            (left.next_run_at.is_none(), left.next_run_at, &left.row.key).cmp(&(
                right.next_run_at.is_none(),
                right.next_run_at,
                &right.row.key,
            ))
        });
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
            Pointer::Board(name) => {
                if self.leaf.is_none() {
                    surface.scratchpad.session.status = Some("Board needs optional Leaf");
                    self.notice = "Board needs optional Leaf".into();
                } else {
                    let path = crate::scratchpad::board_path(self.state.path(), &name)?;
                    self.launch_leaf(vec!["board".into(), leaf::path_arg(&path)?], None)?;
                }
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

#[cfg(test)]
mod tests {
    use super::{CiStatus, DashboardQueue, QueuePr, pull_request_row};

    #[test]
    fn authored_pr_detail_keeps_identity_and_ci_without_repeating_the_title() {
        let pr = QueuePr {
            repository: "acme/app".into(),
            number: 8,
            title: "Handle canceled checks".into(),
            url: "https://github.com/acme/app/pull/8".into(),
            ci: CiStatus::Passed,
        };
        let row = pull_request_row(&pr, "", Some(pr.ci));
        assert_eq!(row.title, pr.title);
        assert_eq!(
            row.detail,
            "acme/app#8 · CI passed\n\nhttps://github.com/acme/app/pull/8"
        );

        let queue = DashboardQueue {
            authored_open: vec![row],
            ..Default::default()
        };
        for query in ["open canceled", "open acme/app", "open CI passed"] {
            assert!(queue.pr_report(query).contains(&pr.title), "{query}");
        }
    }
}
