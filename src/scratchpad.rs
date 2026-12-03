//! Shared scratchpad draft, local backlog and pointer intents.

use crate::state::State;
use anyhow::Result;
use serde::Deserialize;
use std::time::{Duration, Instant};

const SAVE_DELAY: Duration = Duration::from_millis(200);
const REFRESH_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub(crate) struct Scratchpad {
    pub draft: Draft,
    pub entries: Vec<Entry>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub(crate) struct Draft {
    pub revision: u64,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct Entry {
    pub id: String,
    pub text: String,
    pub kind: EntryKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum EntryKind {
    Note,
    RecoveredDraft,
}

#[derive(Debug)]
pub(crate) struct DraftSave {
    pub snapshot: Scratchpad,
    pub outcome: SaveOutcome,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SaveOutcome {
    Written,
    Unchanged,
    Recovered,
}

/// An explicit scratchpad edit, local capture, or read-only navigation request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Intent {
    DraftChanged(String),
    Capture,
    Find(String),
    Open(String),
    PullRequests(String),
    Help,
    Float,
    EditorLimitReached,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Pointer<'a> {
    Backlog,
    Note(&'a str),
    Intent(Intent),
    Unknown,
    Empty,
}

/// Resolve an explicitly activated pointer. Editing and pasting never run commands.
pub(crate) fn parse(text: &str) -> Pointer<'_> {
    let command = text.trim_start();
    if command.trim_end() == "?" {
        return Pointer::Intent(Intent::Help);
    }
    if !command.starts_with('/') {
        return if command.is_empty() {
            Pointer::Empty
        } else {
            Pointer::Note(text)
        };
    }
    let (name, rest) = command
        .split_once(char::is_whitespace)
        .unwrap_or((command, ""));
    match name {
        "/backlog" if rest.trim().is_empty() => Pointer::Backlog,
        "/backlog" => Pointer::Note(rest),
        "/pr" => Pointer::Intent(Intent::PullRequests(rest.trim().into())),
        "/find" => Pointer::Intent(Intent::Find(rest.trim().into())),
        "/open" => Pointer::Intent(Intent::Open(rest.trim().into())),
        _ => Pointer::Unknown,
    }
}

/// Keeps the last observed revision with the local edit until it reaches disk.
#[derive(Debug, Default)]
pub(crate) struct Session {
    pub snapshot: Scratchpad,
    pub status: Option<&'static str>,
    dirty: Option<String>,
    save_at: Option<Instant>,
    refresh_at: Option<Instant>,
    last_write: Option<(u64, u64)>,
}

impl Session {
    pub fn text(&self) -> &str {
        self.dirty.as_deref().unwrap_or(&self.snapshot.draft.text)
    }

    pub fn edit(&mut self, text: String) {
        self.status = None;
        self.dirty = (text != self.snapshot.draft.text).then_some(text);
        self.save_at = self.dirty.as_ref().map(|_| Instant::now() + SAVE_DELAY);
    }

    pub fn tick(&mut self, state: &State) -> Result<Option<Duration>> {
        let now = Instant::now();
        if self.save_at.is_some_and(|at| now >= at) {
            self.flush(state)?;
        }
        if self.refresh_at.is_none_or(|at| now >= at) {
            self.refresh_at = Some(now + REFRESH_INTERVAL);
            if self.dirty.is_none() {
                self.snapshot = state.scratchpad().inspect_err(|_| {
                    self.status = Some("Scratchpad refresh failed");
                })?;
            }
        }
        Ok(self
            .save_at
            .into_iter()
            .chain(self.refresh_at)
            .min()
            .map(|at| at.saturating_duration_since(Instant::now())))
    }

    pub fn flush(&mut self, state: &State) -> Result<()> {
        self.save_at = None;
        let Some(text) = &self.dirty else {
            return Ok(());
        };
        let base = self.snapshot.draft.revision;
        let saved = state.save_scratchpad_draft(base, text).inspect_err(|_| {
            self.status = Some("Scratchpad save failed · draft kept here");
        })?;
        self.last_write = (saved.outcome == SaveOutcome::Written)
            .then_some((base, saved.snapshot.draft.revision));
        self.snapshot = saved.snapshot;
        self.dirty = None;
        self.status =
            (saved.outcome == SaveOutcome::Recovered).then_some("Concurrent edit saved in Backlog");
        Ok(())
    }

    pub fn capture(
        &mut self,
        state: &State,
        staged_revision: u64,
        source: &str,
        note: &str,
    ) -> Result<()> {
        let current = &self.snapshot.draft;
        // A debounce may have committed the staged text while the user reviewed it.
        // Only this session's own write can advance the staged revision.
        let expected = if self.last_write == Some((staged_revision, current.revision))
            && current.text == source
        {
            current.revision
        } else {
            staged_revision
        };
        let (snapshot, cleared) = state.capture_scratchpad(expected, note)?;
        self.snapshot = snapshot;
        self.dirty = None;
        self.save_at = None;
        self.status = Some(if cleared {
            "Saved to local Backlog"
        } else {
            "Saved to local Backlog · newer draft kept"
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Intent, Pointer, parse};

    #[test]
    fn parses_only_complete_pointer_names_and_preserves_note_bytes() {
        assert_eq!(parse("/backlog"), Pointer::Backlog);
        assert_eq!(parse("/backlog  note\n\t "), Pointer::Note(" note\n\t "));
        assert_eq!(parse("  a note\n "), Pointer::Note("  a note\n "));
        assert_eq!(
            parse("/find  open draft "),
            Pointer::Intent(Intent::Find("open draft".into()))
        );
        assert_eq!(
            parse("/open thread"),
            Pointer::Intent(Intent::Open("thread".into()))
        );
        assert_eq!(
            parse("/pr"),
            Pointer::Intent(Intent::PullRequests(String::new()))
        );
        assert_eq!(parse(" ? "), Pointer::Intent(Intent::Help));
        assert_eq!(parse("/printer"), Pointer::Unknown);
        assert_eq!(parse(" \n "), Pointer::Empty);
    }
}
