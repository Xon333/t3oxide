use super::*;
use crate::event::{KeyCode, KeyEvent, KeyModifiers};
use crate::style::{Color, SyntaxPalette, Theme};

const DEFAULT_TAB_WIDTH: usize = 4;

pub(crate) const MAX_CHUNK_LINES: usize = 128;

const MAX_CACHED_CHUNKS: usize = 64;

#[doc = " State for [`Context::code_editor`](crate::Context::code_editor): an"]
#[doc = " editable, syntax-highlighted code field."]
#[derive(Debug, Clone)]
pub struct CodeEditorState {
    pub(crate) textarea: TextareaState,
    lang: Option<String>,
    tab_width: usize,
    hard_tabs: bool,
    tab_indents: bool,
    auto_indent: bool,
    pub(crate) hscroll: usize,
    pub(crate) last_cursor: Option<(usize, usize)>,
    pub(crate) layout: EditorLayout,
    pub(crate) highlight: HighlightCache,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct EditorLayout {
    pub(crate) gutter: u32,
    pub(crate) hscroll: usize,
    pub(crate) wrap: bool,
}

impl CodeEditorState {
    #[doc = " Create an editor holding `source` with the cursor at the start."]
    pub fn new(source: impl Into<String>) -> Self {
        let mut textarea = TextareaState::new();
        textarea.set_value(source);
        Self {
            textarea,
            lang: None,
            tab_width: DEFAULT_TAB_WIDTH,
            hard_tabs: false,
            tab_indents: true,
            auto_indent: true,
            hscroll: 0,
            last_cursor: None,
            layout: EditorLayout::default(),
            highlight: HighlightCache::default(),
        }
    }

    #[doc = " Builder: highlight language, such as `\"rust\"`, `\"py\"` or `\"json\"`"]
    #[doc = " (the names [`code_block`](crate::Context::code_block) accepts)."]
    #[must_use]
    pub fn lang(mut self, lang: impl Into<String>) -> Self {
        self.set_lang(Some(lang.into()));
        self
    }

    #[doc = " Change the highlight language (`None` for plain text)."]
    pub fn set_lang(&mut self, lang: Option<String>) {
        self.lang = lang;
        self.highlight.clear();
    }

    #[doc = " The highlight language, if one is set."]
    pub fn language(&self) -> Option<&str> {
        self.lang.as_deref()
    }

    #[doc = " Builder: spaces per indentation level and tab-stop spacing used to"]
    #[doc = " display `\\t` (default 4; `0` is treated as 1)."]
    #[must_use]
    pub fn tab_width(mut self, width: usize) -> Self {
        self.tab_width = width.max(1);
        self
    }

    #[doc = " The indentation width."]
    pub fn indent_width(&self) -> usize {
        self.tab_width
    }

    #[doc = " Builder: `Tab` inserts a `\\t` character instead of spaces (default"]
    #[doc = " `false`)."]
    #[must_use]
    pub fn hard_tabs(mut self, on: bool) -> Self {
        self.hard_tabs = on;
        self
    }

    #[doc = " Builder: whether `Tab` / `Shift+Tab` indent and dedent while the"]
    #[doc = " editor is focused (default `true`). With `false` they move focus like"]
    #[doc = " in any other widget."]
    #[must_use]
    pub fn tab_indents(mut self, on: bool) -> Self {
        self.tab_indents = on;
        self
    }

    #[doc = " Whether `Tab` / `Shift+Tab` indent (see [`tab_indents`](Self::tab_indents))."]
    pub fn tabs_indent(&self) -> bool {
        self.tab_indents
    }

    #[doc = " Builder: whether `Enter` copies the current line's indentation"]
    #[doc = " (default `true`)."]
    #[must_use]
    pub fn auto_indent(mut self, on: bool) -> Self {
        self.auto_indent = on;
        self
    }

    #[doc = " The document with lines joined by `\\n`."]
    pub fn value(&self) -> String {
        self.textarea.value()
    }

    #[doc = " Replace the document, moving the cursor to the start and clearing the"]
    #[doc = " undo history (like [`TextareaState::set_value`])."]
    pub fn set_value(&mut self, source: impl Into<String>) {
        self.textarea.set_value(source);
        self.hscroll = 0;
        self.last_cursor = None;
    }

    #[doc = " The document lines."]
    pub fn lines(&self) -> &[String] {
        &self.textarea.lines
    }

    #[doc = " Number of lines (at least 1)."]
    pub fn line_count(&self) -> usize {
        self.textarea.lines.len().max(1)
    }

    #[doc = " Cursor position as `(row, column)` in grapheme clusters."]
    pub fn cursor(&self) -> (usize, usize) {
        (self.textarea.cursor_row, self.textarea.cursor_col)
    }

    #[doc = " Move the cursor to `(row, column)` (clamped) and drop the selection."]
    pub fn set_cursor(&mut self, row: usize, col: usize) {
        let row = row.min(self.textarea.lines.len().saturating_sub(1));
        let len = self
            .textarea
            .lines
            .get(row)
            .map_or(0, |line| line.graphemes(true).count());
        self.textarea.cursor_row = row;
        self.textarea.cursor_col = col.min(len);
        self.textarea.anchor = None;
        self.textarea.navigation = None;
        self.textarea.last_was_char_insert = false;
    }

    #[doc = " The editing core (text, cursor, selection, history)."]
    pub fn textarea(&self) -> &TextareaState {
        &self.textarea
    }

    #[doc = " Mutable access to the editing core. Edits made through it are picked"]
    #[doc = " up by the highlighter on the next frame."]
    pub fn textarea_mut(&mut self) -> &mut TextareaState {
        &mut self.textarea
    }

    pub(crate) fn indent_config(&self) -> IndentConfig {
        IndentConfig {
            tab_width: self.tab_width,
            hard_tabs: self.hard_tabs,
            tab_indents: self.tab_indents,
            auto_indent: self.auto_indent,
        }
    }

    pub(crate) fn prepare_highlight(&mut self, rows: std::ops::Range<usize>, theme: &Theme) {
        let lang = self.lang.as_deref();
        self.highlight
            .prepare(&self.textarea.lines, rows, lang, theme);
    }
}

impl Default for CodeEditorState {
    fn default() -> Self {
        Self::new("")
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct IndentConfig {
    pub(crate) tab_width: usize,
    pub(crate) hard_tabs: bool,
    pub(crate) tab_indents: bool,
    pub(crate) auto_indent: bool,
}

pub(crate) fn tab_cells(col: usize, tab_width: usize) -> usize {
    let tab_width = tab_width.max(1);
    tab_width - col % tab_width
}

pub(crate) fn display_cols(line: &str, cols: usize, tab_width: usize) -> usize {
    let mut cells = 0;
    for cluster in line.graphemes(true).take(cols) {
        cells += cluster_cells(cluster, cells, tab_width);
    }
    cells
}

pub(crate) fn cluster_cells(cluster: &str, col: usize, tab_width: usize) -> usize {
    if is_printable_ascii(cluster) {
        1
    } else if cluster == "\t" {
        tab_cells(col, tab_width)
    } else {
        crate::width::str_width(&crate::cell::normalize_cell_symbol(cluster))
    }
}

pub(crate) fn is_printable_ascii(cluster: &str) -> bool {
    matches!(cluster.as_bytes(), [byte] if (0x20..0x7f).contains(byte))
}

fn leading_ws(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t']).len()
}

fn closer_for(open: char) -> Option<char> {
    match open {
        '{' => Some('}'),
        '(' => Some(')'),
        '[' => Some(']'),
        _ => None,
    }
}

impl IndentConfig {
    fn unit(&self) -> String {
        if self.hard_tabs {
            "\t".to_string()
        } else {
            " ".repeat(self.tab_width)
        }
    }

    pub(crate) fn handle_key(&self, state: &mut TextareaState, key: &KeyEvent) -> bool {
        let mods = key.modifiers;
        if mods.contains(KeyModifiers::CONTROL)
            || mods.contains(KeyModifiers::ALT)
            || mods.contains(KeyModifiers::SUPER)
        {
            return false;
        }
        let shift = mods.contains(KeyModifiers::SHIFT);
        match key.code {
            KeyCode::Tab if self.tab_indents && !shift => {
                self.indent(state);
                true
            }
            KeyCode::BackTab | KeyCode::Tab if self.tab_indents => {
                self.dedent(state);
                true
            }
            KeyCode::Enter if self.auto_indent => {
                self.newline(state);
                true
            }
            _ => false,
        }
    }

    fn target_rows(state: &TextareaState) -> std::ops::RangeInclusive<usize> {
        match state.selection() {
            Some(range) => {
                let (r1, r2) = (range.start.0, range.end.0);
                let last = if r2 > r1 && range.end.1 == 0 {
                    r2 - 1
                } else {
                    r2
                };
                r1..=last
            }
            None => state.cursor_row..=state.cursor_row,
        }
    }

    pub(crate) fn indent(&self, state: &mut TextareaState) {
        let multi_line = state
            .selection()
            .is_some_and(|range| range.start.0 != range.end.0);
        if !multi_line {
            let text = if self.hard_tabs {
                "\t".to_string()
            } else {
                let line = &state.lines[state.cursor_row];
                let col = match state.selection() {
                    Some(range) => range.start.1,
                    None => state.cursor_col,
                };
                " ".repeat(tab_cells(
                    display_cols(line, col, self.tab_width),
                    self.tab_width,
                ))
            };
            state.replace_selection_or_insert(&text, false);
            state.last_was_char_insert = false;
            return;
        }
        let rows = Self::target_rows(state);
        let unit = self.unit();
        let added = unit.len() * rows.clone().count();
        if state
            .max_length
            .is_some_and(|max| state.grapheme_len().saturating_add(added) > max)
        {
            return;
        }
        state.push_history();
        for row in rows.clone() {
            state.lines[row].insert_str(0, &unit);
        }
        let shift = |(row, col): (usize, usize)| {
            if rows.contains(&row) && col > 0 {
                (row, col + unit.len())
            } else {
                (row, col)
            }
        };
        (state.cursor_row, state.cursor_col) = shift((state.cursor_row, state.cursor_col));
        state.anchor = state.anchor.map(shift);
        state.last_was_char_insert = false;
    }

    pub(crate) fn dedent(&self, state: &mut TextareaState) {
        let rows = Self::target_rows(state);
        let removals: Vec<(usize, usize)> = rows
            .map(|row| {
                let line = &state.lines[row];
                let remove = if line.starts_with('\t') {
                    1
                } else {
                    line.bytes()
                        .take(self.tab_width)
                        .take_while(|&byte| byte == b' ')
                        .count()
                };
                (row, remove)
            })
            .filter(|&(_, remove)| remove > 0)
            .collect();
        state.last_was_char_insert = false;
        if removals.is_empty() {
            return;
        }
        state.push_history();
        for &(row, remove) in &removals {
            state.lines[row].replace_range(..remove, "");
        }
        let shift = |(row, col): (usize, usize)| match removals.iter().find(|(r, _)| *r == row) {
            Some(&(_, remove)) => (row, col.saturating_sub(remove)),
            None => (row, col),
        };
        (state.cursor_row, state.cursor_col) = shift((state.cursor_row, state.cursor_col));
        state.anchor = state.anchor.map(shift);
    }

    pub(crate) fn newline(&self, state: &mut TextareaState) {
        let (start, end) = match state.selection() {
            Some(range) => (range.start, range.end),
            None => {
                let cursor = (state.cursor_row, state.cursor_col);
                (cursor, cursor)
            }
        };
        let line = &state.lines[start.0];
        let split = grapheme_byte(line, start.1);
        let indent = line[..leading_ws(line).min(split)].to_string();
        let opener = line[..split].trim_end().chars().last().and_then(closer_for);
        let end_line = &state.lines[end.0];
        let after = end_line[grapheme_byte(end_line, end.1)..].trim_start();
        let split_closer = opener.is_some_and(|closer| after.starts_with(closer));
        let mut text = String::with_capacity(indent.len() * 2 + self.tab_width + 2);
        text.push('\n');
        text.push_str(&indent);
        if opener.is_none() {
            state.replace_selection_or_insert(&text, false);
            state.last_was_char_insert = false;
            return;
        }
        let unit = self.unit();
        text.push_str(&unit);
        if split_closer {
            text.push('\n');
            text.push_str(&indent);
        }
        if state.replace_selection_or_insert(&text, false) && split_closer {
            state.cursor_row -= 1;
            state.cursor_col = indent.len() + unit.len();
        }
        state.last_was_char_insert = false;
    }
}

fn is_blank(line: &str) -> bool {
    line.bytes()
        .all(|byte| matches!(byte, b' ' | b'\t' | b'\r'))
}

fn natural_start(lines: &[String], row: usize) -> bool {
    if row == 0 {
        return true;
    }
    let Some(&first) = lines[row].as_bytes().first() else {
        return false;
    };
    !first.is_ascii_whitespace()
        && !matches!(first, b'}' | b')' | b']')
        && is_blank(&lines[row - 1])
}

fn chunk_end(lines: &[String], start: usize) -> usize {
    let len = lines.len();
    let cap = start + MAX_CHUNK_LINES;
    if let Some(row) = (start + 1..cap.min(len)).find(|&row| natural_start(lines, row)) {
        return row;
    }
    if cap >= len {
        return len;
    }
    (start + MAX_CHUNK_LINES / 2 + 1..=cap)
        .rev()
        .find(|&row| is_blank(&lines[row - 1]) && !is_blank(&lines[row]))
        .unwrap_or(cap)
}

pub(crate) fn chunk_ranges(
    lines: &[String],
    rows: std::ops::Range<usize>,
) -> Vec<std::ops::Range<usize>> {
    let len = lines.len();
    let end = rows.end.min(len);
    if rows.start >= end {
        return Vec::new();
    }
    let mut start = rows.start;
    while !natural_start(lines, start) {
        start -= 1;
    }
    let mut out = Vec::new();
    while start < end {
        let chunk_end = chunk_end(lines, start);
        if chunk_end > rows.start {
            out.push(start..chunk_end);
        }
        start = chunk_end;
    }
    out
}

fn hash_lines(lines: &[String]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    lines.hash(&mut hasher);
    hasher.finish()
}

pub(crate) type LineSpans = Vec<(String, Style)>;

#[derive(Debug, Clone)]
struct CachedChunk {
    hash: u64,
    lines: Vec<String>,
    spans: Vec<LineSpans>,
    used: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct HighlightStats {
    pub(crate) runs: u64,
    pub(crate) hits: u64,
    pub(crate) lines: u64,
}

type HighlightKey = (String, Color, Color, SyntaxPalette);

#[derive(Debug, Clone, Default)]
pub(crate) struct HighlightCache {
    key: Option<HighlightKey>,
    chunks: Vec<CachedChunk>,
    window: Vec<(std::ops::Range<usize>, usize)>,
    clock: u64,
    pub(crate) stats: HighlightStats,
}

impl HighlightCache {
    pub(crate) fn clear(&mut self) {
        self.key = None;
        self.chunks.clear();
        self.window.clear();
    }

    pub(crate) fn prepare(
        &mut self,
        lines: &[String],
        rows: std::ops::Range<usize>,
        lang: Option<&str>,
        theme: &Theme,
    ) {
        self.window.clear();
        let Some(lang) = lang.filter(|lang| crate::syntax::is_language_supported(lang)) else {
            return;
        };
        let key_matches = self.key.as_ref().is_some_and(|(l, text, dim, syntax)| {
            l == lang && *text == theme.text && *dim == theme.text_dim && *syntax == theme.syntax
        });
        if !key_matches {
            self.chunks.clear();
            self.key = Some((lang.to_string(), theme.text, theme.text_dim, theme.syntax));
        }
        self.clock += 1;
        for range in chunk_ranges(lines, rows) {
            let source = &lines[range.clone()];
            let hash = hash_lines(source);
            let index = match self
                .chunks
                .iter()
                .position(|chunk| chunk.hash == hash && chunk.lines == source)
            {
                Some(index) => {
                    self.stats.hits += 1;
                    index
                }
                None => {
                    let code = source.join("\n");
                    let mut spans =
                        crate::syntax::highlight_lines(&code, lang, theme).unwrap_or_default();
                    spans.resize_with(source.len(), Vec::new);
                    self.stats.runs += 1;
                    self.stats.lines += source.len() as u64;
                    self.chunks.push(CachedChunk {
                        hash,
                        lines: source.to_vec(),
                        spans,
                        used: 0,
                    });
                    self.chunks.len() - 1
                }
            };
            self.chunks[index].used = self.clock;
            self.window.push((range, index));
        }
        self.evict();
    }

    fn evict(&mut self) {
        let in_use = self.window.len();
        if self.chunks.len() <= MAX_CACHED_CHUNKS + in_use {
            return;
        }
        let clock = self.clock;
        let mut stale: Vec<(u64, usize)> = self
            .chunks
            .iter()
            .enumerate()
            .filter(|(_, chunk)| chunk.used != clock)
            .map(|(index, chunk)| (chunk.used, index))
            .collect();
        stale.sort_unstable();
        let excess = self.chunks.len() - (MAX_CACHED_CHUNKS + in_use);
        let mut keep = vec![true; self.chunks.len()];
        for (_, index) in stale.into_iter().take(excess) {
            keep[index] = false;
        }
        let mut remap = vec![usize::MAX; self.chunks.len()];
        let mut kept = Vec::with_capacity(self.chunks.len() - excess);
        for (index, chunk) in self.chunks.drain(..).enumerate() {
            if keep[index] {
                remap[index] = kept.len();
                kept.push(chunk);
            }
        }
        self.chunks = kept;
        for (_, chunk) in &mut self.window {
            *chunk = remap[*chunk];
        }
    }

    pub(crate) fn line_spans(&self, row: usize) -> Option<&[(String, Style)]> {
        let (range, index) = self.window.iter().find(|(range, _)| range.contains(&row))?;
        self.chunks[*index]
            .spans
            .get(row - range.start)
            .map(Vec::as_slice)
    }

    #[cfg(all(test, feature = "syntax-rust"))]
    pub(crate) fn cached_chunks(&self) -> usize {
        self.chunks.len()
    }
}

#[cfg(test)]
mod tests;
