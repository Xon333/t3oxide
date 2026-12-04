//! File completion reads share the verified thread transport and never enter a mutation lane.
use super::*;
use crate::slt_ui::files::{FilePopup, FileScope};
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) struct Pending {
    id: String,
    connection: Connection,
    cancelled: Arc<AtomicBool>,
}

impl Pending {
    fn cancel(self) {
        self.cancelled.store(true, Ordering::Release);
        self.connection.cancel_read(&self.id);
    }
}

impl App {
    pub(super) fn file_scope(&self) -> Option<FileScope> {
        let active = self.active.as_ref()?;
        if active.navigation.is_some()
            || !flag(&active.hello["features"], "fileSearch")
            || !active.connection.as_ref()?.is_verified()
            || active.projection.needs_resnapshot
        {
            return None;
        }
        let snapshot = active.projection.snapshot().filter(|s| s.is_live())?;
        let root = transcript::source_directory(
            snapshot,
            &active.thread,
            &self.hosts[active.profile].projects,
        )?;
        Some(FileScope {
            environment: self.environments[active.profile].environment_id.clone(),
            thread: active.thread.clone(),
            generation: active.generation,
            root: root.into(),
        })
    }

    pub(super) fn drive_file_search(
        &mut self,
        popup: &mut FilePopup,
        ctx: &::slt::Context,
    ) -> Result<()> {
        if let Some(pending) = &self.file_read
            && popup.query.as_ref().is_none_or(|q| q.id != pending.id)
            && let Some(pending) = self.file_read.take()
        {
            pending.cancel();
        }
        let Some(q) = popup.query.as_mut().filter(|q| !q.dispatched) else {
            return Ok(());
        };
        let delay = q.ready.saturating_duration_since(Instant::now());
        if !delay.is_zero() {
            ctx.request_frame_after(delay);
            return Ok(());
        }
        q.dispatched = true;
        let Some(scope) = &popup.scope else {
            return Ok(());
        };
        if self.file_scope().as_ref() != Some(scope) {
            return Ok(());
        }
        let Some(c) = self.active.as_ref().and_then(|a| a.connection.clone()) else {
            return Ok(());
        };
        let fields = json!({"cwd": scope.root, "threadId": scope.thread, "query": q.text()});
        let id = q.id.clone();
        let cancelled = Arc::new(AtomicBool::new(false));
        let pending = Pending {
            id: id.clone(),
            connection: c.clone(),
            cancelled: cancelled.clone(),
        };
        let tx = self.tx.clone();
        self.pool.submit(move || {
            let paths = c
                .request_cancellable(
                    "search-files",
                    fields.clone(),
                    &id,
                    Duration::from_secs(4),
                    &cancelled,
                )
                .ok()
                .and_then(|v| decode_paths(&v, &fields))
                .unwrap_or_default();
            let _ = tx.send(Background::Files { id, paths });
        })?;
        self.file_read = Some(pending);
        Ok(())
    }

    pub(super) fn file_reply(&mut self, id: String, paths: Vec<String>) {
        if self.file_read.as_ref().is_some_and(|p| p.id == id) {
            self.file_read = None;
            self.file_result = Some((id, paths));
        }
    }
}

fn decode_paths(value: &Value, request: &Value) -> Option<Vec<String>> {
    if value["cwd"] != request["cwd"] || value["threadId"] != request["threadId"] {
        return None;
    }
    value["paths"]
        .as_array()
        .filter(|paths| paths.len() <= 16)?
        .iter()
        .map(|path| {
            let path = path.as_str()?;
            (path.len() <= 4096
                && !path.chars().any(char::is_control)
                && path.split('/').all(|part| !matches!(part, "" | "." | "..")))
            .then(|| path.to_owned())
        })
        .collect()
}
