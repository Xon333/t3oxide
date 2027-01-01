use super::*;
use std::collections::VecDeque;

pub(crate) const DEFAULT_HISTORY_MAX_BYTES: usize = 8 * 1024 * 1024;

const STRING_OVERHEAD: usize = std::mem::size_of::<String>();

pub(crate) trait HistoryDoc: Clone + PartialEq {
    #[doc = " One edit between two documents."]
    type Delta: Clone + std::fmt::Debug;

    #[doc = " The edit turning `from` into `to`."]
    fn diff(from: &Self, to: &Self) -> Self::Delta;

    #[doc = " Apply `delta` forward (its `from` side to its `to` side) or backward."]
    #[doc = " `self` must equal the side being replaced."]
    fn apply(&mut self, delta: &Self::Delta, forward: bool);

    #[doc = " Approximate retained heap bytes of `delta`."]
    fn delta_bytes(delta: &Self::Delta) -> usize;
}

fn common_prefix(a: &str, b: &str) -> usize {
    let mut len = a
        .as_bytes()
        .iter()
        .zip(b.as_bytes())
        .take_while(|(x, y)| x == y)
        .count();
    while !a.is_char_boundary(len) {
        len -= 1;
    }
    len
}

fn common_suffix(a: &str, b: &str, limit: usize) -> usize {
    let mut len = a
        .as_bytes()
        .iter()
        .rev()
        .zip(b.as_bytes().iter().rev())
        .take(limit)
        .take_while(|(x, y)| x == y)
        .count();
    while !a.is_char_boundary(a.len() - len) {
        len -= 1;
    }
    len
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct RowsDelta {
    row: usize,
    prefix: usize,
    suffix: usize,
    old: Vec<String>,
    new: Vec<String>,
}

fn trimmed(rows: &[String], prefix: usize, suffix: usize) -> Vec<String> {
    let last = rows.len() - 1;
    rows.iter()
        .enumerate()
        .map(|(i, row)| {
            let start = if i == 0 { prefix } else { 0 };
            let end = if i == last {
                row.len() - suffix
            } else {
                row.len()
            };
            row[start..end].to_string()
        })
        .collect()
}

fn splice_rows(
    doc: &mut Vec<String>,
    row: usize,
    prefix: usize,
    suffix: usize,
    remove: &[String],
    insert: &[String],
) {
    if remove.is_empty() || insert.is_empty() {
        debug_assert!(prefix == 0 && suffix == 0);
        doc.splice(row..row + remove.len(), insert.iter().cloned());
        return;
    }
    let last = row + remove.len() - 1;
    if remove.len() == 1 && insert.len() == 1 {
        let line = &mut doc[row];
        let end = line.len() - suffix;
        line.replace_range(prefix..end, &insert[0]);
        return;
    }
    let tail = {
        let line = &mut doc[last];
        line.split_off(line.len() - suffix)
    };
    let first = &mut doc[row];
    first.truncate(prefix);
    first.push_str(&insert[0]);
    doc.splice(row + 1..=last, insert[1..].iter().cloned());
    doc[row + insert.len() - 1].push_str(&tail);
}

impl HistoryDoc for Vec<String> {
    type Delta = RowsDelta;

    fn diff(from: &Self, to: &Self) -> RowsDelta {
        let common = from.len().min(to.len());
        let top = from.iter().zip(to).take_while(|(a, b)| a == b).count();
        if top == from.len() && top == to.len() {
            return RowsDelta::default();
        }
        let bottom = from[top..]
            .iter()
            .rev()
            .zip(to[top..].iter().rev())
            .take(common - top)
            .take_while(|(a, b)| a == b)
            .count();
        let old = &from[top..from.len() - bottom];
        let new = &to[top..to.len() - bottom];
        if old.is_empty() || new.is_empty() {
            return RowsDelta {
                row: top,
                prefix: 0,
                suffix: 0,
                old: old.to_vec(),
                new: new.to_vec(),
            };
        }
        let prefix = common_prefix(&old[0], &new[0]);
        let room = |rows: &[String]| {
            let last = rows[rows.len() - 1].len();
            if rows.len() == 1 { last - prefix } else { last }
        };
        let suffix = common_suffix(
            &old[old.len() - 1],
            &new[new.len() - 1],
            room(old).min(room(new)),
        );
        RowsDelta {
            row: top,
            prefix,
            suffix,
            old: trimmed(old, prefix, suffix),
            new: trimmed(new, prefix, suffix),
        }
    }

    fn apply(&mut self, delta: &RowsDelta, forward: bool) {
        let (remove, insert) = if forward {
            (&delta.old, &delta.new)
        } else {
            (&delta.new, &delta.old)
        };
        splice_rows(self, delta.row, delta.prefix, delta.suffix, remove, insert);
    }

    fn delta_bytes(delta: &RowsDelta) -> usize {
        std::mem::size_of::<RowsDelta>()
            + delta
                .old
                .iter()
                .chain(&delta.new)
                .map(|row| row.len() + STRING_OVERHEAD)
                .sum::<usize>()
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct TextDelta {
    at: usize,
    old: String,
    new: String,
}

impl HistoryDoc for String {
    type Delta = TextDelta;

    fn diff(from: &Self, to: &Self) -> TextDelta {
        let at = common_prefix(from, to);
        let room = from.len().min(to.len()) - at;
        let suffix = common_suffix(from, to, room);
        TextDelta {
            at,
            old: from[at..from.len() - suffix].to_string(),
            new: to[at..to.len() - suffix].to_string(),
        }
    }

    fn apply(&mut self, delta: &TextDelta, forward: bool) {
        let (remove, insert) = if forward {
            (&delta.old, &delta.new)
        } else {
            (&delta.new, &delta.old)
        };
        self.replace_range(delta.at..delta.at + remove.len(), insert);
    }

    fn delta_bytes(delta: &TextDelta) -> usize {
        std::mem::size_of::<TextDelta>() + delta.old.len() + delta.new.len()
    }
}

#[derive(Clone)]
pub(crate) struct DeltaHistory<D: HistoryDoc, M> {
    metas: VecDeque<M>,
    deltas: VecDeque<D::Delta>,
    delta_bytes: usize,
    base: Option<D>,
    base_index: usize,
}

impl<D: HistoryDoc, M> Default for DeltaHistory<D, M> {
    fn default() -> Self {
        Self {
            metas: VecDeque::new(),
            deltas: VecDeque::new(),
            delta_bytes: 0,
            base: None,
            base_index: 0,
        }
    }
}

impl<D: HistoryDoc, M> std::fmt::Debug for DeltaHistory<D, M> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeltaHistory")
            .field("states", &self.metas.len())
            .field("delta_bytes", &self.delta_bytes)
            .finish_non_exhaustive()
    }
}

impl<D: HistoryDoc, M: Clone> DeltaHistory<D, M> {
    pub(crate) fn len(&self) -> usize {
        self.metas.len()
    }

    pub(crate) fn delta_bytes(&self) -> usize {
        self.delta_bytes
    }

    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    fn walk(&mut self, target: usize, mut live: Option<&mut D>) {
        let Some(base) = self.base.as_mut() else {
            return;
        };
        while self.base_index < target {
            let delta = &self.deltas[self.base_index];
            base.apply(delta, true);
            if let Some(live) = live.as_deref_mut() {
                live.apply(delta, true);
            }
            self.base_index += 1;
        }
        while self.base_index > target {
            self.base_index -= 1;
            let delta = &self.deltas[self.base_index];
            base.apply(delta, false);
            if let Some(live) = live.as_deref_mut() {
                live.apply(delta, false);
            }
        }
    }

    pub(crate) fn truncate(&mut self, len: usize) {
        if len >= self.metas.len() {
            return;
        }
        if len == 0 {
            self.clear();
            return;
        }
        if self.base_index >= len {
            self.walk(len - 1, None);
        }
        self.metas.truncate(len);
        while self.deltas.len() > len - 1 {
            if let Some(delta) = self.deltas.pop_back() {
                self.delta_bytes -= D::delta_bytes(&delta);
            }
        }
    }

    pub(crate) fn push_back(&mut self, live: &D, meta: M) {
        if self.metas.is_empty() {
            self.base = Some(live.clone());
            self.base_index = 0;
            self.metas.push_back(meta);
            return;
        }
        let last = self.metas.len() - 1;
        self.walk(last, None);
        let Some(base) = self.base.as_mut() else {
            return;
        };
        let delta = D::diff(base, live);
        base.apply(&delta, true);
        debug_assert!(base == live);
        self.delta_bytes += D::delta_bytes(&delta);
        self.deltas.push_back(delta);
        self.metas.push_back(meta);
        self.base_index = last + 1;
    }

    pub(crate) fn pop_front(&mut self) {
        if self.metas.len() <= 1 {
            self.clear();
            return;
        }
        if self.base_index == 0 {
            self.walk(1, None);
        }
        self.metas.pop_front();
        if let Some(delta) = self.deltas.pop_front() {
            self.delta_bytes -= D::delta_bytes(&delta);
        }
        self.base_index -= 1;
    }

    pub(crate) fn load(&mut self, target: usize, live: &mut D, live_is_base: bool) -> M {
        let in_sync = live_is_base || self.base.as_ref() == Some(&*live);
        if in_sync {
            self.walk(target, Some(live));
        } else {
            self.walk(target, None);
            if let Some(base) = &self.base {
                live.clone_from(base);
            }
        }
        self.metas[target].clone()
    }

    pub(crate) fn swap_with_live(&mut self, index: usize, live: &mut D, meta: M) -> M {
        self.walk(index, None);
        let Some(base) = self.base.as_mut() else {
            return meta;
        };
        std::mem::swap(base, live);
        if index > 0 {
            let old = &self.deltas[index - 1];
            live.apply(old, false);
            let left = D::diff(live, base);
            live.apply(old, true);
            self.delta_bytes = self.delta_bytes - D::delta_bytes(old) + D::delta_bytes(&left);
            self.deltas[index - 1] = left;
        }
        if index + 1 < self.metas.len() {
            let old = &self.deltas[index];
            live.apply(old, true);
            let right = D::diff(base, live);
            live.apply(old, false);
            self.delta_bytes = self.delta_bytes - D::delta_bytes(old) + D::delta_bytes(&right);
            self.deltas[index] = right;
        }
        std::mem::replace(&mut self.metas[index], meta)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TextareaMeta {
    pub(crate) cursor_row: usize,
    pub(crate) cursor_col: usize,
    pub(crate) navigation: Option<TextareaNavigation>,
}

#[derive(Debug, Clone)]
pub(crate) struct TextareaHistory {
    states: DeltaHistory<Vec<String>, TextareaMeta>,
    index: usize,
    has_tip: bool,
    pub(crate) max: usize,
    pub(crate) max_bytes: usize,
}

impl TextareaHistory {
    pub(crate) fn new(max: usize) -> Self {
        Self {
            states: DeltaHistory::default(),
            index: 0,
            has_tip: false,
            max,
            max_bytes: DEFAULT_HISTORY_MAX_BYTES,
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.states.len() - usize::from(self.has_tip)
    }

    pub(crate) fn bytes(&self) -> usize {
        self.states.delta_bytes()
    }

    pub(crate) fn clear(&mut self) {
        self.states.clear();
        self.index = 0;
        self.has_tip = false;
    }

    pub(crate) fn push(&mut self, lines: &Vec<String>, meta: TextareaMeta) {
        if self.max == 0 {
            return;
        }
        self.states.truncate(self.index);
        self.has_tip = false;
        self.states.push_back(lines, meta);
        while self.states.len() > self.max {
            self.states.pop_front();
        }
        while self.states.delta_bytes() > self.max_bytes && self.states.len() > 1 {
            self.states.pop_front();
        }
        self.index = self.states.len();
    }

    pub(crate) fn undo(
        &mut self,
        lines: &mut Vec<String>,
        live: TextareaMeta,
    ) -> Option<TextareaMeta> {
        let past = self.len();
        if past == 0 || self.index == 0 {
            return None;
        }
        let mut live_is_base = false;
        if self.index == past {
            self.states.truncate(past);
            self.states.push_back(lines, live);
            self.has_tip = true;
            live_is_base = true;
        }
        self.index -= 1;
        Some(self.states.load(self.index, lines, live_is_base))
    }

    pub(crate) fn redo(&mut self, lines: &mut Vec<String>) -> Option<TextareaMeta> {
        let past = self.len();
        if self.index + 1 < past {
            self.index += 1;
            return Some(self.states.load(self.index, lines, false));
        }
        if self.index + 1 != past || !self.has_tip {
            return None;
        }
        self.index = past;
        Some(self.states.load(past, lines, false))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TextInputMeta {
    pub(crate) cursor: usize,
    pub(crate) anchor: Option<usize>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct TextInputHistory {
    states: DeltaHistory<String, TextInputMeta>,
    boundary: usize,
}

impl TextInputHistory {
    pub(crate) fn clear(&mut self) {
        self.states.clear();
        self.boundary = 0;
    }

    pub(crate) fn push(
        &mut self,
        value: &String,
        meta: TextInputMeta,
        max: usize,
        max_bytes: usize,
    ) {
        self.states.truncate(self.boundary);
        self.states.push_back(value, meta);
        while self.states.len() > max {
            self.states.pop_front();
        }
        while self.states.delta_bytes() > max_bytes && self.states.len() > 1 {
            self.states.pop_front();
        }
        self.boundary = self.states.len();
    }

    pub(crate) fn undo(
        &mut self,
        value: &mut String,
        live: TextInputMeta,
    ) -> Option<TextInputMeta> {
        if self.boundary == 0 {
            return None;
        }
        self.boundary -= 1;
        Some(self.states.swap_with_live(self.boundary, value, live))
    }

    pub(crate) fn redo(
        &mut self,
        value: &mut String,
        live: TextInputMeta,
    ) -> Option<TextInputMeta> {
        if self.boundary == self.states.len() {
            return None;
        }
        let meta = self.states.swap_with_live(self.boundary, value, live);
        self.boundary += 1;
        Some(meta)
    }

    #[cfg(test)]
    pub(crate) fn undo_len(&self) -> usize {
        self.boundary
    }

    #[cfg(test)]
    pub(crate) fn bytes(&self) -> usize {
        self.states.delta_bytes()
    }
}

#[cfg(test)]
mod tests;
