use super::*;
use crate::event::KeyCode;
use crate::style::{Color, SyntaxPalette};
use std::sync::Arc;

mod parse;

#[cfg(test)]
mod tests;

#[doc = " Kind of a single line inside a diff hunk."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiffLineKind {
    #[doc = " Unchanged line present on both sides (` ` prefix)."]
    Context,
    #[doc = " Line present only on the new side (`+` prefix)."]
    Added,
    #[doc = " Line present only on the old side (`-` prefix)."]
    Removed,
}

#[doc = " One line of a diff hunk, with its old/new line numbers."]
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DiffLine {
    #[doc = " Whether the line is context, added or removed."]
    pub kind: DiffLineKind,
    #[doc = " Line text without the leading `+` / `-` / ` ` marker and without the"]
    #[doc = " trailing newline (a trailing `\\r` from CRLF patches is stripped too)."]
    pub text: String,
    #[doc = " 1-based line number in the old file (`None` for added lines)."]
    pub old_line: Option<u32>,
    #[doc = " 1-based line number in the new file (`None` for removed lines)."]
    pub new_line: Option<u32>,
    #[doc = " `true` when the line was followed by `\\ No newline at end of file`."]
    pub no_newline: bool,
}

#[doc = " One `@@ -a,b +c,d @@` hunk of a file diff."]
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DiffHunk {
    #[doc = " First old-side line covered by the hunk (`a` in `-a,b`)."]
    pub old_start: u32,
    #[doc = " Number of old-side lines (context + removed) in the hunk."]
    pub old_count: u32,
    #[doc = " First new-side line covered by the hunk (`c` in `+c,d`)."]
    pub new_start: u32,
    #[doc = " Number of new-side lines (context + added) in the hunk."]
    pub new_count: u32,
    #[doc = " Optional section heading after the closing `@@` (often a function"]
    #[doc = " signature). Empty when absent."]
    pub section: String,
    #[doc = " Hunk body lines in patch order."]
    pub lines: Vec<DiffLine>,
}

impl DiffHunk {
    #[doc = " Number of added lines in this hunk."]
    pub fn added(&self) -> usize {
        self.lines
            .iter()
            .filter(|line| line.kind == DiffLineKind::Added)
            .count()
    }

    #[doc = " Number of removed lines in this hunk."]
    pub fn removed(&self) -> usize {
        self.lines
            .iter()
            .filter(|line| line.kind == DiffLineKind::Removed)
            .count()
    }
}

#[doc = " What happened to a file in a diff."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiffFileStatus {
    #[doc = " Content (or mode) changed in place."]
    Modified,
    #[doc = " File was created (`new file mode` or `--- /dev/null`)."]
    Added,
    #[doc = " File was deleted (`deleted file mode` or `+++ /dev/null`)."]
    Deleted,
    #[doc = " File was renamed (`rename from` / `rename to`)."]
    Renamed,
    #[doc = " File was copied (`copy from` / `copy to`)."]
    Copied,
}

#[doc = " One file section of a unified diff."]
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DiffFile {
    #[doc = " Path on the old side, `None` for created files. `a/` prefixes are"]
    #[doc = " stripped."]
    pub old_path: Option<String>,
    #[doc = " Path on the new side, `None` for deleted files. `b/` prefixes are"]
    #[doc = " stripped."]
    pub new_path: Option<String>,
    #[doc = " How the file changed."]
    pub status: DiffFileStatus,
    #[doc = " `true` for binary files (`Binary files ... differ` or a"]
    #[doc = " `GIT binary patch`). Binary content is reported but never rendered."]
    pub binary: bool,
    #[doc = " Text hunks in patch order."]
    pub hunks: Vec<DiffHunk>,
}

impl DiffFile {
    fn empty() -> Self {
        Self {
            old_path: None,
            new_path: None,
            status: DiffFileStatus::Modified,
            binary: false,
            hunks: Vec::new(),
        }
    }

    #[doc = " Display path: the new path, or the old path for deleted files."]
    pub fn path(&self) -> &str {
        self.new_path
            .as_deref()
            .or(self.old_path.as_deref())
            .unwrap_or("")
    }

    #[doc = " Language hint derived from the file extension (e.g. `\"rs\"`), suitable"]
    #[doc = " for the syntax highlighter. Empty when the path has no extension."]
    pub fn lang_hint(&self) -> &str {
        let path = self.path();
        let name = path.rsplit('/').next().unwrap_or(path);
        let Some((stem, ext)) = name.rsplit_once('.') else {
            return "";
        };
        if stem.is_empty() {
            return "";
        }
        match ext {
            "mjs" | "cjs" => "js",
            "pyi" => "py",
            "hh" | "hxx" => "cpp",
            "mts" | "cts" => "ts",
            other => other,
        }
    }
}

#[doc = " What kind of malformed input [`DiffState::from_unified`] rejected."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiffParseErrorKind {
    #[doc = " Non-empty input contained no file header and no hunk."]
    NotADiff,
    #[doc = " A line starting with `@@` is not a valid `@@ -a,b +c,d @@` header."]
    InvalidHunkHeader,
    #[doc = " A hunk body line has an unknown prefix, or more lines than the hunk"]
    #[doc = " header announced for one side."]
    UnexpectedLine,
    #[doc = " The input ended before a hunk had all the lines its header announced."]
    TruncatedHunk,
    #[doc = " `\\ No newline at end of file` appeared with no preceding hunk line."]
    OrphanNoNewlineMarker,
    #[doc = " A hunk range does not fit in `u32` line numbers."]
    LineNumberOverflow,
}

#[doc = " Error returned by [`DiffState::from_unified`] for malformed input."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffParseError {
    line: usize,
    kind: DiffParseErrorKind,
}

impl DiffParseError {
    pub(crate) fn new(line: usize, kind: DiffParseErrorKind) -> Self {
        Self { line, kind }
    }

    #[doc = " 1-based input line where the problem was detected."]
    pub fn line(&self) -> usize {
        self.line
    }

    #[doc = " What was wrong with the input."]
    pub fn kind(&self) -> DiffParseErrorKind {
        self.kind
    }
}

impl std::fmt::Display for DiffParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let what = match self.kind {
            DiffParseErrorKind::NotADiff => "input is not a unified diff",
            DiffParseErrorKind::InvalidHunkHeader => "invalid hunk header",
            DiffParseErrorKind::UnexpectedLine => "unexpected line in hunk",
            DiffParseErrorKind::TruncatedHunk => "hunk ended early",
            DiffParseErrorKind::OrphanNoNewlineMarker => {
                "`\\ No newline at end of file` without a preceding line"
            }
            DiffParseErrorKind::LineNumberOverflow => "hunk range overflows u32",
        };
        write!(f, "{what} at line {}", self.line)
    }
}

impl std::error::Error for DiffParseError {}

#[doc = " Identifies one hunk: file index and hunk index within that file, both"]
#[doc = " matching [`DiffState::files`]."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct HunkId {
    #[doc = " Index into [`DiffState::files`]."]
    pub file: usize,
    #[doc = " Index into that file's [`DiffFile::hunks`]."]
    pub hunk: usize,
}

#[doc = " Stored review decision for one hunk."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum HunkDecision {
    #[doc = " Not reviewed yet."]
    #[default]
    Pending,
    #[doc = " The user accepted the hunk."]
    Accepted,
    #[doc = " The user rejected the hunk."]
    Rejected,
}

#[doc = " A review action reported once in [`DiffResponse::hunk_actions`] on the"]
#[doc = " frame the decision changed."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HunkAction {
    #[doc = " The hunk was marked [`HunkDecision::Accepted`]."]
    Accept,
    #[doc = " The hunk was marked [`HunkDecision::Rejected`]."]
    Reject,
}

#[doc = " Diff layout passed to [`DiffView::layout`](crate::DiffView::layout)."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DiffLayout {
    #[doc = " One column with `+` / `-` markers and an old/new line-number gutter."]
    #[default]
    Unified,
    #[doc = " Old and new side by side, blank rows aligned. Falls back to"]
    #[doc = " [`DiffLayout::Unified`] below the"]
    #[doc = " [`split_min_width`](crate::DiffView::split_min_width) threshold."]
    Split,
}

#[doc = " Key bindings used by [`Context::diff`](crate::Context::diff) while the"]
#[doc = " viewer is focused."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffKeys {
    #[doc = " Move the cursor up one row. Default: `Up`, `k`."]
    pub up: Vec<KeyCode>,
    #[doc = " Move the cursor down one row. Default: `Down`, `j`."]
    pub down: Vec<KeyCode>,
    #[doc = " Jump to the next hunk header. Default: `]`, `n`."]
    pub next_hunk: Vec<KeyCode>,
    #[doc = " Jump to the previous hunk header. Default: `[`, `p`."]
    pub prev_hunk: Vec<KeyCode>,
    #[doc = " Collapse or expand the focused hunk. Default: `Enter`, `Space`."]
    pub toggle: Vec<KeyCode>,
    #[doc = " Accept the focused hunk. Default: `a`."]
    pub accept: Vec<KeyCode>,
    #[doc = " Reject the focused hunk. Default: `r`."]
    pub reject: Vec<KeyCode>,
}

impl Default for DiffKeys {
    fn default() -> Self {
        Self {
            up: vec![KeyCode::Up, KeyCode::Char('k')],
            down: vec![KeyCode::Down, KeyCode::Char('j')],
            next_hunk: vec![KeyCode::Char(']'), KeyCode::Char('n')],
            prev_hunk: vec![KeyCode::Char('['), KeyCode::Char('p')],
            toggle: vec![KeyCode::Enter, KeyCode::Char(' ')],
            accept: vec![KeyCode::Char('a')],
            reject: vec![KeyCode::Char('r')],
        }
    }
}

#[doc = " Optional color overrides for the diff viewer."]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DiffColors {
    #[doc = " Background of added lines."]
    pub added_bg: Option<Color>,
    #[doc = " Background of removed lines."]
    pub removed_bg: Option<Color>,
    #[doc = " Foreground of hunk headers."]
    pub hunk_fg: Option<Color>,
}

#[doc = " Response from [`Context::diff`](crate::Context::diff)."]
#[derive(Debug, Clone, Default)]
#[must_use = "DiffResponse reports per-hunk decisions — check .hunk_actions"]
pub struct DiffResponse {
    #[doc = " Interaction response for the whole viewer."]
    pub response: Response,
    #[doc = " Decisions made this frame, in input order. A decision is reported"]
    #[doc = " exactly once — on the frame it changed — and stays readable through"]
    #[doc = " [`DiffState::decision`] afterwards."]
    pub hunk_actions: Vec<(HunkId, HunkAction)>,
    #[doc = " Hunks whose collapsed flag was toggled this frame (keyboard or click)."]
    pub toggled: Vec<HunkId>,
    #[doc = " Hunk under the cursor after this frame's input, if any."]
    pub focused_hunk: Option<HunkId>,
}

impl std::ops::Deref for DiffResponse {
    type Target = Response;
    fn deref(&self) -> &Response {
        &self.response
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DiffRow {
    #[doc = " File header for `files[i]`."]
    File(u32),
    #[doc = " \"binary file\" notice for `files[i]`."]
    Binary(u32),
    #[doc = " Header of global hunk `g`."]
    Hunk(u32),
    #[doc = " Unified layout: line `line` of global hunk `hunk`."]
    Line { hunk: u32, line: u32 },
    #[doc = " Split layout: aligned old / new line indices of global hunk `hunk`."]
    Pair {
        hunk: u32,
        old: Option<u32>,
        new: Option<u32>,
    },
}

#[derive(Debug, Clone, Default)]
pub(crate) struct DiffRows {
    pub(crate) built_for: Option<bool>,
    pub(crate) rows: Vec<DiffRow>,
    pub(crate) hunk_rows: Vec<usize>,
    pub(crate) file_rows: Vec<usize>,
}

type HighlightedLines = Vec<Vec<(String, Style)>>;

#[derive(Debug, Clone, Default)]
pub(crate) struct HunkHighlight {
    pub(crate) old: Option<Arc<HighlightedLines>>,
    pub(crate) new: Option<Arc<HighlightedLines>>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct DiffHighlightCache {
    pub(crate) key: Option<(Option<String>, Color, SyntaxPalette)>,
    pub(crate) hunks: Vec<Option<HunkHighlight>>,
}

#[doc = " State for the diff viewer widget ([`Context::diff`](crate::Context::diff))."]
#[derive(Debug, Clone, Default)]
pub struct DiffState {
    files: Vec<DiffFile>,
    hunk_ids: Vec<HunkId>,
    hunk_offsets: Vec<usize>,
    file_stats: Vec<(usize, usize)>,
    collapsed: Vec<bool>,
    decisions: Vec<HunkDecision>,
    line_no_width: usize,
    #[doc = " Key bindings used while the viewer is focused."]
    pub keys: DiffKeys,
    pub(crate) cursor: usize,
    pub(crate) scroll: usize,
    pub(crate) cursor_ready: bool,
    pub(crate) rows: DiffRows,
    pub(crate) highlight: DiffHighlightCache,
}

impl DiffState {
    #[doc = " Create an empty diff viewer state (no files)."]
    pub fn new() -> Self {
        Self::default()
    }

    #[doc = " Parse a unified diff."]
    pub fn from_unified(patch: &str) -> Result<Self, DiffParseError> {
        Ok(Self::from_files(parse::parse_unified(patch)?))
    }

    fn from_files(files: Vec<DiffFile>) -> Self {
        let mut hunk_ids = Vec::new();
        let mut hunk_offsets = Vec::with_capacity(files.len());
        let mut file_stats = Vec::with_capacity(files.len());
        let mut max_line: u64 = 1;
        for (file_idx, file) in files.iter().enumerate() {
            hunk_offsets.push(hunk_ids.len());
            let mut added = 0;
            let mut removed = 0;
            for (hunk_idx, hunk) in file.hunks.iter().enumerate() {
                hunk_ids.push(HunkId {
                    file: file_idx,
                    hunk: hunk_idx,
                });
                added += hunk.added();
                removed += hunk.removed();
                max_line = max_line
                    .max(u64::from(hunk.old_start) + u64::from(hunk.old_count))
                    .max(u64::from(hunk.new_start) + u64::from(hunk.new_count));
            }
            file_stats.push((added, removed));
        }
        let hunks = hunk_ids.len();
        Self {
            files,
            hunk_ids,
            hunk_offsets,
            file_stats,
            collapsed: vec![false; hunks],
            decisions: vec![HunkDecision::Pending; hunks],
            line_no_width: max_line.to_string().len(),
            ..Self::default()
        }
    }

    #[doc = " Serialize the model back to a git-style unified diff."]
    pub fn to_unified(&self) -> String {
        parse::write_unified(&self.files)
    }

    #[doc = " Parsed files in patch order."]
    pub fn files(&self) -> &[DiffFile] {
        &self.files
    }

    #[doc = " `true` when the patch has no files."]
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    #[doc = " Total number of hunks across all files."]
    pub fn hunk_count(&self) -> usize {
        self.hunk_ids.len()
    }

    #[doc = " Every hunk id in patch order."]
    pub fn hunk_ids(&self) -> impl Iterator<Item = HunkId> + '_ {
        self.hunk_ids.iter().copied()
    }

    #[doc = " The hunk for `id`, or `None` when out of range."]
    pub fn hunk(&self, id: HunkId) -> Option<&DiffHunk> {
        self.files.get(id.file)?.hunks.get(id.hunk)
    }

    #[doc = " Stored decision for `id`, or `None` when out of range."]
    pub fn decision(&self, id: HunkId) -> Option<HunkDecision> {
        self.global(id).map(|g| self.decisions[g])
    }

    #[doc = " Set the decision for `id`. Returns `false` when `id` is out of range."]
    #[doc = " Programmatic changes are not reported in [`DiffResponse::hunk_actions`]."]
    pub fn set_decision(&mut self, id: HunkId, decision: HunkDecision) -> bool {
        match self.global(id) {
            Some(g) => {
                self.decisions[g] = decision;
                true
            }
            None => false,
        }
    }

    #[doc = " Whether the body of `id` is hidden. `false` for out-of-range ids."]
    pub fn is_collapsed(&self, id: HunkId) -> bool {
        self.global(id).is_some_and(|g| self.collapsed[g])
    }

    #[doc = " Collapse or expand `id`. Returns `false` when `id` is out of range."]
    pub fn set_collapsed(&mut self, id: HunkId, collapsed: bool) -> bool {
        match self.global(id) {
            Some(g) => {
                self.set_collapsed_global(g, collapsed);
                true
            }
            None => false,
        }
    }

    #[doc = " Collapse every hunk."]
    pub fn collapse_all(&mut self) {
        self.collapsed.iter_mut().for_each(|c| *c = true);
        self.rows.built_for = None;
    }

    #[doc = " Expand every hunk."]
    pub fn expand_all(&mut self) {
        self.collapsed.iter_mut().for_each(|c| *c = false);
        self.rows.built_for = None;
    }

    #[doc = " Hunk under the cursor, or `None` when the cursor is on a file header"]
    #[doc = " or the viewer has not rendered yet."]
    pub fn focused_hunk(&self) -> Option<HunkId> {
        self.rows.built_for?;
        self.row_hunk(self.cursor)
            .map(|g| self.hunk_ids[g as usize])
    }

    #[doc = " Move the cursor to the header of `id` (scrolled into view on the next"]
    #[doc = " render). Returns `false` when `id` is out of range."]
    pub fn focus_hunk(&mut self, id: HunkId) -> bool {
        let Some(g) = self.global(id) else {
            return false;
        };
        let split = self.rows.built_for.unwrap_or(false);
        self.ensure_rows(split);
        self.cursor = self.rows.hunk_rows[g];
        true
    }

    pub(crate) fn global(&self, id: HunkId) -> Option<usize> {
        let offset = *self.hunk_offsets.get(id.file)?;
        if id.hunk < self.files[id.file].hunks.len() {
            Some(offset + id.hunk)
        } else {
            None
        }
    }

    pub(crate) fn id_of(&self, global: usize) -> HunkId {
        self.hunk_ids[global]
    }

    pub(crate) fn hunk_global(&self, global: usize) -> &DiffHunk {
        let id = self.hunk_ids[global];
        &self.files[id.file].hunks[id.hunk]
    }

    pub(crate) fn file_stats(&self, file: usize) -> (usize, usize) {
        self.file_stats.get(file).copied().unwrap_or((0, 0))
    }

    pub(crate) fn line_no_width(&self) -> usize {
        self.line_no_width.max(1)
    }

    pub(crate) fn collapsed_global(&self, global: usize) -> bool {
        self.collapsed[global]
    }

    pub(crate) fn decision_global(&self, global: usize) -> HunkDecision {
        self.decisions[global]
    }

    pub(crate) fn decide_global(&mut self, global: usize, decision: HunkDecision) -> bool {
        let changed = self.decisions[global] != decision;
        self.decisions[global] = decision;
        changed
    }

    pub(crate) fn set_collapsed_global(&mut self, global: usize, collapsed: bool) {
        if self.collapsed[global] != collapsed {
            self.collapsed[global] = collapsed;
            self.rows.built_for = None;
        }
    }

    pub(crate) fn row_hunk(&self, row: usize) -> Option<u32> {
        match self.rows.rows.get(row)? {
            DiffRow::Hunk(g) | DiffRow::Line { hunk: g, .. } | DiffRow::Pair { hunk: g, .. } => {
                Some(*g)
            }
            DiffRow::File(_) | DiffRow::Binary(_) => None,
        }
    }

    pub(crate) fn ensure_rows(&mut self, split: bool) {
        if self.rows.built_for == Some(split) {
            return;
        }
        let anchor = match self.rows.rows.get(self.cursor) {
            Some(DiffRow::File(f) | DiffRow::Binary(f)) => Some((true, *f as usize)),
            Some(
                DiffRow::Hunk(g) | DiffRow::Line { hunk: g, .. } | DiffRow::Pair { hunk: g, .. },
            ) => Some((false, *g as usize)),
            None => None,
        };
        self.build_rows(split);
        match anchor {
            Some((true, f)) => self.cursor = self.rows.file_rows.get(f).copied().unwrap_or(0),
            Some((false, g)) => self.cursor = self.rows.hunk_rows.get(g).copied().unwrap_or(0),
            None => {}
        }
        if !self.cursor_ready {
            self.cursor_ready = true;
            if let Some(&first) = self.rows.hunk_rows.first() {
                self.cursor = first;
            }
        }
        self.cursor = self.cursor.min(self.rows.rows.len().saturating_sub(1));
    }

    fn build_rows(&mut self, split: bool) {
        let rows = &mut self.rows;
        rows.rows.clear();
        rows.hunk_rows.clear();
        rows.file_rows.clear();
        let mut global = 0usize;
        for (file_idx, file) in self.files.iter().enumerate() {
            rows.file_rows.push(rows.rows.len());
            rows.rows.push(DiffRow::File(file_idx as u32));
            if file.binary {
                rows.rows.push(DiffRow::Binary(file_idx as u32));
            }
            for hunk in &file.hunks {
                let g = global as u32;
                rows.hunk_rows.push(rows.rows.len());
                rows.rows.push(DiffRow::Hunk(g));
                if !self.collapsed[global] {
                    if split {
                        push_split_rows(&mut rows.rows, g, &hunk.lines);
                    } else {
                        rows.rows
                            .extend((0..hunk.lines.len()).map(|line| DiffRow::Line {
                                hunk: g,
                                line: line as u32,
                            }));
                    }
                }
                global += 1;
            }
        }
        rows.built_for = Some(split);
    }
}

fn push_split_rows(out: &mut Vec<DiffRow>, hunk: u32, lines: &[DiffLine]) {
    let mut i = 0;
    while i < lines.len() {
        if lines[i].kind == DiffLineKind::Context {
            out.push(DiffRow::Pair {
                hunk,
                old: Some(i as u32),
                new: Some(i as u32),
            });
            i += 1;
            continue;
        }
        let removed_start = i;
        while i < lines.len() && lines[i].kind == DiffLineKind::Removed {
            i += 1;
        }
        let added_start = i;
        while i < lines.len() && lines[i].kind == DiffLineKind::Added {
            i += 1;
        }
        let removed = added_start - removed_start;
        let added = i - added_start;
        for k in 0..removed.max(added) {
            out.push(DiffRow::Pair {
                hunk,
                old: (k < removed).then(|| (removed_start + k) as u32),
                new: (k < added).then(|| (added_start + k) as u32),
            });
        }
    }
}
