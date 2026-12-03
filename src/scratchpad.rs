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
    Board(String),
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
        "/board" => Pointer::Intent(Intent::Board(rest.trim().into())),
        "/backlog" if rest.trim().is_empty() => Pointer::Backlog,
        "/backlog" => Pointer::Note(rest),
        "/pr" => Pointer::Intent(Intent::PullRequests(rest.trim().into())),
        "/find" => Pointer::Intent(Intent::Find(rest.trim().into())),
        "/open" => Pointer::Intent(Intent::Open(rest.trim().into())),
        _ => Pointer::Unknown,
    }
}

/// Use a private sibling of the state file. Refuse an existing link or shared directory.
pub(crate) fn private_directory(path: &std::path::Path) -> Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    match std::fs::DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.into()),
    }
    let metadata = path.symlink_metadata()?;
    anyhow::ensure!(
        metadata.is_dir() && metadata.permissions().mode() & 0o077 == 0,
        "Expected a private local directory"
    );
    Ok(())
}

pub(crate) fn board_path(state: &std::path::Path, name: &str) -> Result<std::path::PathBuf> {
    use std::io::Write;
    let name = if name.is_empty() { "scratchpad" } else { name };
    anyhow::ensure!(
        name.len() <= 100
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')),
        "Use letters, numbers, spaces, hyphens or underscores for the board name"
    );
    let dir = std::path::absolute(state)?.with_added_extension("boards");
    private_directory(&dir)?;
    let path = dir.join(format!("{name}.excalidraw"));
    if !path.try_exists()? {
        let mut file = tempfile::NamedTempFile::new_in(&dir)?;
        file.write_all(br#"{"type":"excalidraw","version":2,"source":"t3oxide","elements":[],"appState":{},"files":{}}"#)?;
        file.as_file().sync_all()?;
        if let Err(e) = file.persist_noclobber(&path)
            && e.error.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(e.error.into());
        }
    }
    anyhow::ensure!(
        path.symlink_metadata()?.is_file(),
        "Expected a regular board file"
    );
    Ok(path)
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
    fn boards_are_private_scoped_and_reopen_without_overwriting() {
        use std::{
            fs,
            os::unix::fs::{PermissionsExt, symlink},
        };
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state.json");
        assert_eq!(
            parse("/board"),
            Pointer::Intent(Intent::Board(String::new()))
        );
        let path = super::board_path(&state, "").unwrap();
        assert!(path.ends_with("state.json.boards/scratchpad.excalidraw"));
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o077, 0);
        fs::write(&path, "edited").unwrap();
        assert_eq!(super::board_path(&state, "scratchpad").unwrap(), path);
        assert_eq!(fs::read_to_string(&path).unwrap(), "edited");
        for name in ["..", "../outside", "/absolute", "a/b", "a\nb"] {
            assert!(super::board_path(&state, name).is_err());
        }
        let linked = path.with_file_name("link.excalidraw");
        symlink(&path, linked).unwrap();
        assert!(super::board_path(&state, "link").is_err());
        let second = dir.path().join("other.json");
        symlink(
            path.parent().unwrap(),
            second.with_added_extension("boards"),
        )
        .unwrap();
        assert!(super::board_path(&second, "escape").is_err());
    }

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
