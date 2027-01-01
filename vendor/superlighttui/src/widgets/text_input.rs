use super::*;

use crate::width::UnicodeSegmentation as _;

mod code_editor;
pub use code_editor::*;
mod history;
use history::{TextInputHistory, TextInputMeta, TextareaHistory, TextareaMeta};

pub(crate) fn grapheme_cursor_after(text: &str, byte: usize) -> usize {
    text.grapheme_indices(true)
        .take_while(|(start, _)| *start < byte)
        .count()
}

pub(crate) fn prepare_text_insert(
    value: &str,
    byte: usize,
    text: &str,
    max_length: Option<usize>,
) -> Option<(String, usize)> {
    if text.is_empty() {
        return None;
    }
    let build = |inserted: &str| {
        let mut result = String::with_capacity(value.len() + inserted.len());
        result.push_str(&value[..byte]);
        result.push_str(inserted);
        result.push_str(&value[byte..]);
        result
    };
    let result = build(text);
    if max_length.is_none_or(|max| result.graphemes(true).count() <= max) {
        return Some((result, byte + text.len()));
    }
    let max = max_length?;
    const MAX_JUNCTION_LOSS: usize = 2;
    let before = &value[..byte];
    let after = &value[byte..];
    let after_count = after.graphemes(true).count();
    let ends: Vec<usize> = text
        .grapheme_indices(true)
        .map(|(start, cluster)| start + cluster.len())
        .filter(|&end| end < text.len())
        .collect();
    let prefix_count = |end: usize| {
        let mut joined = String::with_capacity(before.len() + end);
        joined.push_str(before);
        joined.push_str(&text[..end]);
        joined.graphemes(true).count()
    };
    let ceiling = (max + MAX_JUNCTION_LOSS).checked_sub(after_count)?;
    let upper = ends.partition_point(|&end| prefix_count(end) <= ceiling);
    for &end in ends[..upper].iter().rev() {
        let candidate = build(&text[..end]);
        if candidate.graphemes(true).count() <= max {
            return Some((candidate, byte + end));
        }
    }
    None
}

#[cfg(test)]
mod insertion_regressions {
    use super::*;
    use proptest::prelude::*;

    fn text() -> impl Strategy<Value = String> {
        proptest::collection::vec(
            proptest::sample::select(vec![
                'a',
                'b',
                '\r',
                '\n',
                '\u{301}',
                '\u{200d}',
                '\u{600}',
                '\u{903}',
                '\u{915}',
                '\u{94d}',
                '\u{1100}',
                '\u{1161}',
                '\u{11a8}',
                '\u{1f1f0}',
                '\u{1f1f7}',
                '\u{1f1fa}',
                '\u{1f469}',
                '\u{1f4bb}',
                '\u{1f3fd}',
            ]),
            0..24,
        )
        .prop_map(|chars| chars.into_iter().collect())
    }

    fn reference(
        value: &str,
        cursor: usize,
        inserted: &str,
        max: usize,
    ) -> Option<(String, usize)> {
        let byte = value
            .grapheme_indices(true)
            .nth(cursor)
            .map_or(value.len(), |(byte, _)| byte);
        inserted
            .grapheme_indices(true)
            .map(|(start, cluster)| start + cluster.len())
            .filter_map(|end| {
                let candidate = format!("{}{}{}", &value[..byte], &inserted[..end], &value[byte..]);
                (candidate.graphemes(true).count() <= max).then_some((candidate, byte + end))
            })
            .next_back()
    }

    fn check(value: &str, cursor: usize, inserted: &str, max: usize) {
        let byte = value
            .grapheme_indices(true)
            .nth(cursor)
            .map_or(value.len(), |(byte, _)| byte);
        assert_eq!(
            prepare_text_insert(value, byte, inserted, Some(max)),
            reference(value, cursor, inserted, max),
            "value={value:?} cursor={cursor} inserted={inserted:?} max={max}"
        );
    }

    #[test]
    fn issue_496_zwj_and_jamo_joins_across_the_cursor() {
        check("aकककa👩ᅡ🇰कaᄀaᄀ", 6, "\u{200d}👩\raᆨकaaaᅡकaaᄀa", 24);
    }

    #[test]
    fn leading_jamo_at_cursor_joins_inserted_vowel() {
        check("ᄀx", 1, "ᅡbcd", 3);
        check("ᄀx", 1, "ᅡᆨbcd", 3);
    }

    #[test]
    fn vowel_and_trailing_jamo_join_across_the_cursor() {
        check("\u{1100}\u{1161}x", 1, "\u{11a8}yz", 2);
        check("\u{1100}\u{1161}\u{1100}", 1, "\u{11a8}\u{1161}q", 3);
    }

    #[test]
    fn limit_hit_mid_syllable() {
        check("ab", 1, "\u{1100}\u{1161}\u{11a8}\u{1100}\u{1161}", 3);
        check("ab", 1, "\u{1100}\u{1161}\u{11a8}\u{1100}\u{1161}", 4);
        check("a\u{1100}", 2, "\u{1161}\u{11a8}\u{1100}\u{1161}x", 2);
    }

    #[test]
    fn long_zwj_chain_merges_into_the_emoji_before_the_cursor() {
        let chain: String = "\u{200d}👩".repeat(40);
        check("👩b", 1, &format!("{chain}xyz"), 3);
        check("👩b", 1, &format!("{chain}xyz"), 2);
    }

    fn cases() -> u32 {
        std::env::var("PROPTEST_CASES")
            .ok()
            .and_then(|cases| cases.parse().ok())
            .unwrap_or(2048)
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(cases()))]
        #[test]
        fn limited_insert_matches_exhaustive_resulting_grapheme_reference(
            value in text(), inserted in text(), cursor in 0usize..24, max in 0usize..30,
        ) {
            let byte = value.grapheme_indices(true).nth(cursor).map_or(value.len(), |(byte, _)| byte);
            let expected = reference(&value, cursor, &inserted, max);
            prop_assert_eq!(prepare_text_insert(&value, byte, &inserted, Some(max)), expected);
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct PointerSelect {
    pub(crate) dragging: bool,
    clicks: u8,
    last_at: Option<crate::clock::Instant>,
    last_pos: Option<(u32, u32)>,
}

impl PointerSelect {
    pub(crate) fn register_click(&mut self, now: crate::clock::Instant, pos: (u32, u32)) -> u8 {
        let repeat = self.last_pos == Some(pos)
            && self
                .last_at
                .is_some_and(|at| now.duration_since(at) <= crate::DOUBLE_CLICK_WINDOW);
        self.clicks = if repeat { (self.clicks + 1).min(3) } else { 1 };
        self.last_at = Some(now);
        self.last_pos = Some(pos);
        self.clicks
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct TextInputEditing {
    pub(crate) anchor: Option<usize>,
    history: TextInputHistory,
    pub(crate) last_typing: bool,
    pub(crate) pointer: PointerSelect,
    pub(crate) ctrl_a_disabled: bool,
    pub(crate) visual: Vec<(u32, usize)>,
}

pub(crate) fn normalized_range(anchor: usize, cursor: usize) -> Option<std::ops::Range<usize>> {
    match anchor.cmp(&cursor) {
        std::cmp::Ordering::Less => Some(anchor..cursor),
        std::cmp::Ordering::Greater => Some(cursor..anchor),
        std::cmp::Ordering::Equal => None,
    }
}

pub(crate) fn grapheme_byte(text: &str, index: usize) -> usize {
    text.grapheme_indices(true)
        .nth(index)
        .map_or(text.len(), |(byte, _)| byte)
}

pub(crate) fn cluster_is_word(cluster: &str) -> bool {
    cluster
        .chars()
        .next()
        .is_some_and(|c| c.is_alphanumeric() || c == '_')
}

pub(crate) fn word_range_at(text: &str, index: usize) -> std::ops::Range<usize> {
    let clusters: Vec<&str> = text.graphemes(true).collect();
    if clusters.is_empty() {
        return 0..0;
    }
    let index = index.min(clusters.len() - 1);
    let class = |cluster: &str| {
        if cluster_is_word(cluster) {
            0u8
        } else if cluster.chars().all(char::is_whitespace) {
            1
        } else {
            2
        }
    };
    let target = class(clusters[index]);
    let mut start = index;
    while start > 0 && class(clusters[start - 1]) == target {
        start -= 1;
    }
    let mut end = index + 1;
    while end < clusters.len() && class(clusters[end]) == target {
        end += 1;
    }
    start..end
}

#[doc = " State for a single-line text input widget."]
pub struct TextInputState {
    #[doc = " The current input text."]
    pub value: String,
    #[doc = " Cursor position as a grapheme-cluster index into `value`."]
    pub cursor: usize,
    #[doc = " Placeholder text shown when `value` is empty."]
    pub placeholder: String,
    #[doc = " Maximum grapheme-cluster count. Input is rejected beyond this limit."]
    pub max_length: Option<usize>,
    #[doc = " The most recent validation error message, if any."]
    pub validation_error: Option<String>,
    #[doc = " When `true`, input is displayed as `•` characters (for passwords)."]
    pub masked: bool,
    #[doc = " Autocomplete candidates shown below the input."]
    pub suggestions: Vec<String>,
    #[doc = " Highlighted index within the currently shown suggestions."]
    pub suggestion_index: usize,
    #[doc = " Whether the suggestions popup should be rendered."]
    pub show_suggestions: bool,
    validators: Vec<TextInputValidator>,
    validation_errors: Vec<String>,
    focus_key: u64,
    pub(crate) editing: TextInputEditing,
}

impl std::fmt::Debug for TextInputState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextInputState")
            .field("value", &self.value)
            .field("cursor", &self.cursor)
            .field("placeholder", &self.placeholder)
            .field("max_length", &self.max_length)
            .field("validation_error", &self.validation_error)
            .field("masked", &self.masked)
            .field("suggestions", &self.suggestions)
            .field("suggestion_index", &self.suggestion_index)
            .field("show_suggestions", &self.show_suggestions)
            .field("validators_len", &self.validators.len())
            .field("validation_errors", &self.validation_errors)
            .field("focus_key", &self.focus_key)
            .field("selection", &self.selection())
            .finish()
    }
}

impl Clone for TextInputState {
    fn clone(&self) -> Self {
        Self {
            value: self.value.clone(),
            cursor: self.cursor,
            placeholder: self.placeholder.clone(),
            max_length: self.max_length,
            validation_error: self.validation_error.clone(),
            masked: self.masked,
            suggestions: self.suggestions.clone(),
            suggestion_index: self.suggestion_index,
            show_suggestions: self.show_suggestions,
            validators: Vec::new(),
            validation_errors: self.validation_errors.clone(),
            focus_key: crate::runtime::next_state_focus_key(),
            editing: TextInputEditing {
                pointer: PointerSelect::default(),
                ..self.editing.clone()
            },
        }
    }
}

impl TextInputState {
    #[doc = " Create an empty text input state."]
    pub fn new() -> Self {
        Self {
            value: String::new(),
            cursor: 0,
            placeholder: String::new(),
            max_length: None,
            validation_error: None,
            masked: false,
            suggestions: Vec::new(),
            suggestion_index: 0,
            show_suggestions: false,
            validators: Vec::new(),
            validation_errors: Vec::new(),
            focus_key: crate::runtime::next_state_focus_key(),
            editing: TextInputEditing::default(),
        }
    }

    #[doc = " Stable focus identity of this input (issue #454)."]
    pub fn focus_key(&self) -> u64 {
        self.focus_key
    }

    #[doc = " Create a text input with placeholder text shown when the value is empty."]
    pub fn with_placeholder(p: impl Into<String>) -> Self {
        Self {
            placeholder: p.into(),
            ..Self::new()
        }
    }

    #[doc = " Set the maximum allowed grapheme-cluster count."]
    #[must_use]
    pub fn max_length(mut self, len: usize) -> Self {
        self.max_length = Some(len);
        self
    }

    #[doc = " Create an empty masked input for passwords: shorthand for"]
    #[doc = " `TextInputState::new().masked(true)`."]
    pub fn password() -> Self {
        Self::new().masked(true)
    }

    #[doc = " Builder: display the value as `•` glyphs (`true`) or as plain text."]
    #[must_use]
    pub fn masked(mut self, on: bool) -> Self {
        self.masked = on;
        self
    }

    #[doc = " Clear the input: empties the value, moves the cursor to the start and"]
    #[doc = " resets validation errors and the suggestion popup."]
    pub fn clear(&mut self) {
        self.value.clear();
        self.cursor = 0;
        self.reset_editing();
        self.validation_error = None;
        self.validation_errors.clear();
        self.suggestion_index = 0;
        self.show_suggestions = false;
    }

    #[doc = " Replace the value and move the cursor to its end."]
    pub fn set_value(&mut self, value: impl Into<String>) {
        let mut value: String = value.into();
        if value.contains(['\r', '\n']) {
            value = value.replace("\r\n", " ").replace(['\r', '\n'], " ");
        }
        if let Some(max) = self.max_length
            && let Some((byte, _)) = value.grapheme_indices(true).nth(max)
        {
            value.truncate(byte);
        }
        self.cursor = value.graphemes(true).count();
        self.value = value;
        self.reset_editing();
    }

    fn reset_editing(&mut self) {
        self.editing.anchor = None;
        self.editing.history.clear();
        self.editing.last_typing = false;
    }

    #[doc = " The selected range as grapheme-cluster indices into"]
    #[doc = " [`value`](Self::value), normalized so `start <= end`. `None` when"]
    #[doc = " nothing is selected."]
    pub fn selection(&self) -> Option<std::ops::Range<usize>> {
        let len = self.value.graphemes(true).count();
        let anchor = self.editing.anchor?.min(len);
        normalized_range(anchor, self.cursor.min(len))
    }

    #[doc = " The selected text, or `None` when nothing is selected. For a"]
    #[doc = " [`masked`](Self::masked) input this is still the plaintext; the widget"]
    #[doc = " itself never copies it to the clipboard."]
    pub fn selected_text(&self) -> Option<&str> {
        let range = self.selection()?;
        let start = grapheme_byte(&self.value, range.start);
        let end = grapheme_byte(&self.value, range.end);
        Some(&self.value[start..end])
    }

    #[doc = " Select the whole value (cursor at the end)."]
    pub fn select_all(&mut self) {
        let len = self.value.graphemes(true).count();
        self.editing.anchor = Some(0);
        self.cursor = len;
    }

    #[doc = " Select from `anchor` to `cursor` (grapheme indices, clamped to the"]
    #[doc = " value). The cursor ends at `cursor`; `anchor == cursor` clears the"]
    #[doc = " selection."]
    pub fn set_selection(&mut self, anchor: usize, cursor: usize) {
        let len = self.value.graphemes(true).count();
        let (anchor, cursor) = (anchor.min(len), cursor.min(len));
        self.editing.anchor = (anchor != cursor).then_some(anchor);
        self.cursor = cursor;
    }

    #[doc = " Drop the selection, keeping the cursor where it is."]
    pub fn clear_selection(&mut self) {
        self.editing.anchor = None;
    }

    #[doc = " Builder: whether `Ctrl+A` selects all text while focused (default"]
    #[doc = " `true`). Set `false` to leave `Ctrl+A` to app shortcuts."]
    #[must_use]
    pub fn ctrl_a_select_all(mut self, on: bool) -> Self {
        self.editing.ctrl_a_disabled = !on;
        self
    }

    pub(crate) fn ctrl_a_selects_all(&self) -> bool {
        !self.editing.ctrl_a_disabled
    }

    fn history_meta(&self) -> TextInputMeta {
        TextInputMeta {
            cursor: self.cursor,
            anchor: self.editing.anchor,
        }
    }

    fn restore(&mut self, meta: TextInputMeta) {
        self.cursor = meta.cursor;
        self.editing.anchor = meta.anchor;
        self.editing.last_typing = false;
    }

    pub(crate) fn push_undo(&mut self) {
        let meta = self.history_meta();
        self.editing.history.push(
            &self.value,
            meta,
            DEFAULT_TEXTAREA_HISTORY_MAX,
            history::DEFAULT_HISTORY_MAX_BYTES,
        );
    }

    pub(crate) fn undo(&mut self) -> bool {
        let live = self.history_meta();
        let Some(meta) = self.editing.history.undo(&mut self.value, live) else {
            return false;
        };
        self.restore(meta);
        true
    }

    pub(crate) fn redo(&mut self) -> bool {
        let live = self.history_meta();
        let Some(meta) = self.editing.history.redo(&mut self.value, live) else {
            return false;
        };
        self.restore(meta);
        true
    }

    pub(crate) fn move_cursor(&mut self, target: usize, extend: bool) {
        if extend {
            self.editing.anchor.get_or_insert(self.cursor);
        } else {
            self.editing.anchor = None;
        }
        self.cursor = target;
        self.editing.last_typing = false;
    }

    pub(crate) fn delete_selection(&mut self) -> bool {
        let Some(range) = self.selection() else {
            self.editing.anchor = None;
            return false;
        };
        self.push_undo();
        let start = grapheme_byte(&self.value, range.start);
        let end = grapheme_byte(&self.value, range.end);
        self.value.replace_range(start..end, "");
        self.cursor = grapheme_cursor_after(&self.value, start);
        self.editing.anchor = None;
        self.editing.last_typing = false;
        true
    }

    pub(crate) fn insert_text(&mut self, text: &str) -> bool {
        self.insert_text_as(text, false)
    }

    pub(crate) fn type_text(&mut self, text: &str) -> bool {
        self.insert_text_as(text, true)
    }

    fn insert_text_as(&mut self, text: &str, typing: bool) -> bool {
        if let Some(range) = self.selection() {
            let start = grapheme_byte(&self.value, range.start);
            let end = grapheme_byte(&self.value, range.end);
            let mut base = String::with_capacity(self.value.len());
            base.push_str(&self.value[..start]);
            base.push_str(&self.value[end..]);
            self.push_undo();
            match prepare_text_insert(&base, start, text, self.max_length) {
                Some((value, caret)) => {
                    self.cursor = grapheme_cursor_after(&value, caret);
                    self.value = value;
                }
                None => {
                    self.cursor = grapheme_cursor_after(&base, start);
                    self.value = base;
                }
            }
            self.editing.anchor = None;
            self.editing.last_typing = typing;
            return true;
        }
        self.editing.anchor = None;
        let byte = grapheme_byte(&self.value, self.cursor);
        let Some((value, caret)) = prepare_text_insert(&self.value, byte, text, self.max_length)
        else {
            return false;
        };
        if !(typing && self.editing.last_typing) {
            self.push_undo();
        }
        self.cursor = grapheme_cursor_after(&value, caret);
        self.value = value;
        self.editing.last_typing = typing;
        true
    }

    pub(crate) fn delete_backward(&mut self) -> bool {
        if self.delete_selection() {
            return true;
        }
        self.editing.last_typing = false;
        if self.cursor == 0 {
            return false;
        }
        self.push_undo();
        let start = grapheme_byte(&self.value, self.cursor - 1);
        let end = grapheme_byte(&self.value, self.cursor);
        self.value.replace_range(start..end, "");
        self.cursor = grapheme_cursor_after(&self.value, start);
        true
    }

    pub(crate) fn delete_forward(&mut self) -> bool {
        if self.delete_selection() {
            return true;
        }
        self.editing.last_typing = false;
        if self.cursor >= self.value.graphemes(true).count() {
            return false;
        }
        self.push_undo();
        let start = grapheme_byte(&self.value, self.cursor);
        let end = grapheme_byte(&self.value, self.cursor + 1);
        self.value.replace_range(start..end, "");
        self.cursor = grapheme_cursor_after(&self.value, start);
        true
    }

    #[doc = " Run `validator` against the current value once, now, and store the"]
    #[doc = " result in [`validation_error`](TextInputState::validation_error)"]
    #[doc = " (`None` on success)."]
    pub fn validate_now(&mut self, validator: impl Fn(&str) -> Result<(), String>) {
        self.validation_error = validator(&self.value).err();
    }

    #[doc = " Deprecated name of [`validate_now`](Self::validate_now)."]
    #[deprecated(
        since = "0.26.0",
        note = "renamed to `validate_now`; `FormField::validate` attaches a validator instead of running it"
    )]
    pub fn validate(&mut self, validator: impl Fn(&str) -> Result<(), String>) {
        self.validate_now(validator);
    }

    #[doc = " Add a validator function that produces its own error message."]
    pub fn add_validator(&mut self, f: impl Fn(&str) -> Result<(), String> + 'static) {
        self.validators.push(Box::new(f));
    }

    #[doc = " Run all registered validators and collect their error messages."]
    pub fn run_validators(&mut self) {
        self.validation_errors.clear();
        for validator in &self.validators {
            if let Err(err) = validator(&self.value) {
                self.validation_errors.push(err);
            }
        }
        self.validation_error = self.validation_errors.first().cloned();
    }

    #[doc = " Get all current validation errors from all validators."]
    pub fn errors(&self) -> &[String] {
        &self.validation_errors
    }

    #[doc = " Set autocomplete suggestions and reset popup state."]
    pub fn set_suggestions(&mut self, suggestions: Vec<String>) {
        self.suggestions = suggestions;
        self.suggestion_index = 0;
        self.show_suggestions = !self.suggestions.is_empty();
    }

    #[doc = " Return suggestions that start with the current input (case-insensitive)."]
    pub fn matched_suggestions(&self) -> Vec<&str> {
        if self.value.is_empty() {
            return Vec::new();
        }
        let lower = self.value.to_lowercase();
        self.suggestions
            .iter()
            .filter(|s| s.to_lowercase().starts_with(&lower))
            .map(|s| s.as_str())
            .collect()
    }
}

impl Default for TextInputState {
    fn default() -> Self {
        Self::new()
    }
}

#[doc = " A boxed, state-capturing field validator."]
pub struct Validator(TextInputValidator);

impl Validator {
    #[doc = " Wrap a closure as a [`Validator`]."]
    pub fn new(f: impl Fn(&str) -> Result<(), String> + 'static) -> Self {
        Self(Box::new(f))
    }

    #[doc = " Run the validator against `value`, returning its `Err` message on"]
    #[doc = " failure."]
    pub fn run(&self, value: &str) -> Result<(), String> {
        (self.0)(value)
    }
}

impl std::fmt::Debug for Validator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Validator(<fn>)")
    }
}

#[doc = " One in-flight asynchronous field validation."]
#[cfg(feature = "async")]
#[cfg_attr(docsrs, doc(cfg(feature = "async")))]
pub struct AsyncValidation {
    rx: tokio::sync::oneshot::Receiver<Result<(), String>>,
    join: tokio::task::JoinHandle<()>,
}

#[cfg(feature = "async")]
impl std::fmt::Debug for AsyncValidation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AsyncValidation(<pending>)")
    }
}

#[cfg(feature = "async")]
impl Drop for AsyncValidation {
    fn drop(&mut self) {
        self.join.abort();
    }
}

#[doc = " When [`Context::form_field`](crate::Context::form_field) runs a field's"]
#[doc = " validators."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ValidateTrigger {
    #[doc = " Validate on every value change (each keystroke)."]
    OnChange,
    #[doc = " Validate when the field loses focus. The default."]
    #[default]
    OnBlur,
    #[doc = " Never auto-validate; the app calls"]
    #[doc = " [`FormState::validate_all`] or [`FormField::run_validators`] manually."]
    Manual,
}

#[doc = " A single form field with a label, an input, and its own validators."]
#[derive(Debug, Default)]
pub struct FormField {
    #[doc = " Field label shown above the input."]
    pub label: String,
    #[doc = " Text input state for this field."]
    pub input: TextInputState,
    #[doc = " Validation error shown below the input when present."]
    pub error: Option<String>,
    #[doc = " When the field's validators run. Defaults to"]
    #[doc = " [`ValidateTrigger::OnBlur`]."]
    pub trigger: ValidateTrigger,
    key: Option<String>,
    validators: Vec<Validator>,
    was_focused: bool,
    #[cfg(feature = "async")]
    pending: Option<AsyncValidation>,
}

impl FormField {
    #[doc = " Create a new form field with the given label."]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            input: TextInputState::new(),
            error: None,
            trigger: ValidateTrigger::default(),
            key: None,
            validators: Vec::new(),
            was_focused: false,
            #[cfg(feature = "async")]
            pending: None,
        }
    }

    #[doc = " Set placeholder text for this field's input."]
    #[must_use]
    pub fn placeholder(mut self, p: impl Into<String>) -> Self {
        self.input.placeholder = p.into();
        self
    }

    #[doc = " Builder: mask this field's input as `•` glyphs (passwords, PINs)."]
    #[must_use]
    pub fn masked(mut self, on: bool) -> Self {
        self.input.masked = on;
        self
    }

    #[doc = " Builder: shorthand for [`masked(true)`](Self::masked)."]
    #[must_use]
    pub fn password(self) -> Self {
        self.masked(true)
    }

    #[doc = " Builder: set the key [`FormState::get`] and"]
    #[doc = " [`FormState::field_mut`] look this field up by. Defaults to the"]
    #[doc = " label, so set it when labels are translated or may change."]
    #[must_use]
    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    #[doc = " The key this field is looked up by: the one set with"]
    #[doc = " [`key`](Self::key), or the label."]
    pub fn lookup_key(&self) -> &str {
        self.key.as_deref().unwrap_or(&self.label)
    }

    #[doc = " Attach a validator closure (chainable; call multiple times to stack"]
    #[doc = " validators — the first failure becomes the field error)."]
    #[must_use]
    pub fn validate(mut self, f: impl Fn(&str) -> Result<(), String> + 'static) -> Self {
        self.validators.push(Validator::new(f));
        self
    }

    #[doc = " Run this field's validators on every change (each keystroke)."]
    #[must_use]
    pub fn on_change(mut self) -> Self {
        self.trigger = ValidateTrigger::OnChange;
        self
    }

    #[doc = " Run this field's validators when it loses focus (the default)."]
    #[must_use]
    pub fn on_blur(mut self) -> Self {
        self.trigger = ValidateTrigger::OnBlur;
        self
    }

    #[doc = " Disable automatic validation; the app must call"]
    #[doc = " [`run_validators`](Self::run_validators) or"]
    #[doc = " [`FormState::validate_all`] explicitly."]
    #[must_use]
    pub fn manual(mut self) -> Self {
        self.trigger = ValidateTrigger::Manual;
        self
    }

    #[doc = " Number of validators attached to this field."]
    pub fn validator_count(&self) -> usize {
        self.validators.len()
    }

    #[doc = " Run this field's validators now, setting [`error`](Self::error) to the"]
    #[doc = " first failure (or clearing it on success)."]
    pub fn run_validators(&mut self) -> bool {
        self.error = self
            .validators
            .iter()
            .find_map(|v| v.run(&self.input.value).err());
        self.error.is_none()
    }

    pub(crate) fn observe_focus(&mut self, focused: bool) -> bool {
        let lost = self.was_focused && !focused;
        self.was_focused = focused;
        lost
    }

    #[doc = " Spawn an asynchronous validation of the current value, replacing any"]
    #[doc = " previously pending check."]
    #[cfg(feature = "async")]
    #[cfg_attr(docsrs, doc(cfg(feature = "async")))]
    pub fn validate_async<F>(&mut self, future: F)
    where
        F: std::future::Future<Output = Result<(), String>> + Send + 'static,
    {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let join = tokio::spawn(async move {
            let result = future.await;
            let _ = tx.send(result);
        });
        self.pending = Some(AsyncValidation { rx, join });
    }

    #[doc = " Whether an async validation is currently in flight."]
    #[cfg(feature = "async")]
    #[cfg_attr(docsrs, doc(cfg(feature = "async")))]
    pub fn is_validating(&self) -> bool {
        self.pending.is_some()
    }

    #[doc = " Poll the in-flight async validation (if any) without blocking."]
    #[cfg(feature = "async")]
    #[cfg_attr(docsrs, doc(cfg(feature = "async")))]
    pub fn poll_async(&mut self) -> bool {
        use tokio::sync::oneshot::error::TryRecvError;
        let Some(pending) = self.pending.as_mut() else {
            return false;
        };
        match pending.rx.try_recv() {
            Ok(result) => {
                self.error = result.err();
                self.pending = None;
                true
            }
            Err(TryRecvError::Empty) => false,
            Err(TryRecvError::Closed) => {
                self.pending = None;
                true
            }
        }
    }
}

#[doc = " State for a form with multiple fields."]
#[derive(Debug)]
pub struct FormState {
    #[doc = " Ordered list of form fields."]
    pub fields: Vec<FormField>,
    #[doc = " Whether the form has been successfully submitted."]
    pub submitted: bool,
    cross_field_errors: std::collections::HashMap<usize, String>,
}

impl FormState {
    #[doc = " Create an empty form state."]
    pub fn new() -> Self {
        Self {
            fields: Vec::new(),
            submitted: false,
            cross_field_errors: std::collections::HashMap::new(),
        }
    }

    #[doc = " Add a field and return the updated form for chaining."]
    #[must_use]
    pub fn field(mut self, field: FormField) -> Self {
        self.fields.push(field);
        self
    }

    #[doc = " Whether the form is currently valid — no field holds an error."]
    pub fn is_valid(&self) -> bool {
        self.fields.iter().all(|f| f.error.is_none())
    }

    #[doc = " Collect every current field error as `(field_index, message)` pairs."]
    pub fn errors(&self) -> Vec<(usize, &str)> {
        self.fields
            .iter()
            .enumerate()
            .filter_map(|(i, f)| f.error.as_deref().map(|e| (i, e)))
            .collect()
    }

    #[doc = " Run every field's own validators, returning `true` when all pass."]
    pub fn validate_all(&mut self) -> bool {
        let mut ok = true;
        for field in &mut self.fields {
            ok &= field.run_validators();
        }
        ok
    }

    #[doc = " Apply cross-field validation rules."]
    pub fn validate_with(&mut self, f: impl Fn(&FormState) -> Vec<(usize, String)>) -> bool {
        for (index, message) in self.cross_field_errors.drain() {
            if let Some(field) = self.fields.get_mut(index)
                && field.error.as_deref() == Some(message.as_str())
            {
                field.error = None;
            }
        }

        let extra = f(self);
        for (i, msg) in &extra {
            if let Some(field) = self.fields.get_mut(*i) {
                field.error = Some(msg.clone());
                self.cross_field_errors.insert(*i, msg.clone());
            }
        }
        extra.is_empty()
    }

    #[doc = " Get field value by index."]
    pub fn value(&self, index: usize) -> &str {
        self.fields
            .get(index)
            .map(|f| f.input.value.as_str())
            .unwrap_or("")
    }

    #[doc = " Get a field's value by its [`key`](FormField::key); fields without an"]
    #[doc = " explicit key are matched by label. Returns `None` when no field"]
    #[doc = " matches."]
    pub fn get(&self, key: &str) -> Option<&str> {
        self.field_index(key)
            .map(|index| self.fields[index].input.value.as_str())
    }

    #[doc = " Get a field mutably by its [`key`](FormField::key); fields without an"]
    #[doc = " explicit key are matched by label."]
    pub fn field_mut(&mut self, key: &str) -> Option<&mut FormField> {
        self.field_index(key).map(|index| &mut self.fields[index])
    }

    fn field_index(&self, key: &str) -> Option<usize> {
        self.fields
            .iter()
            .position(|field| field.key.as_deref() == Some(key))
            .or_else(|| {
                self.fields
                    .iter()
                    .position(|field| field.key.is_none() && field.label == key)
            })
    }
}

impl Default for FormState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(all(test, feature = "async"))]
mod async_validation_tests {
    use super::FormField;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    #[tokio::test]
    async fn replacing_async_validation_aborts_previous_task() {
        let completed = Arc::new(AtomicBool::new(false));
        let completed_in_task = Arc::clone(&completed);
        let mut field = FormField::new("Username");

        field.validate_async(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            completed_in_task.store(true, Ordering::SeqCst);
            Ok(())
        });
        field.validate_async(async { Ok(()) });

        tokio::time::sleep(Duration::from_millis(120)).await;
        assert!(
            !completed.load(Ordering::SeqCst),
            "superseded validation task must be aborted"
        );
    }

    #[tokio::test]
    async fn dropping_field_aborts_pending_validation_task() {
        let completed = Arc::new(AtomicBool::new(false));
        let completed_in_task = Arc::clone(&completed);
        let mut field = FormField::new("Username");

        field.validate_async(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            completed_in_task.store(true, Ordering::SeqCst);
            Ok(())
        });
        drop(field);

        tokio::time::sleep(Duration::from_millis(120)).await;
        assert!(
            !completed.load(Ordering::SeqCst),
            "dropping a field must abort its pending validation task"
        );
    }
}

pub(crate) const DEFAULT_TEXTAREA_HISTORY_MAX: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TextareaNavigation {
    pub(crate) row: usize,
    pub(crate) col: usize,
    pub(crate) wrap_width: Option<u32>,
    pub(crate) upstream: bool,
    pub(crate) desired_cells: usize,
}

#[derive(Default)]
pub(crate) struct TextareaWrapCache {
    width: u32,
    text: String,
    ends: Vec<usize>,
    vlines: Vec<crate::context::TextareaVLine>,
    built: bool,
}

impl std::fmt::Debug for TextareaWrapCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextareaWrapCache")
            .field("width", &self.width)
            .field("rows", &self.ends.len())
            .field("visual_lines", &self.vlines.len())
            .finish_non_exhaustive()
    }
}

impl TextareaWrapCache {
    fn matches(&self, lines: &[String], width: u32) -> bool {
        if !self.built || self.width != width || self.ends.len() != lines.len() {
            return false;
        }
        let text = self.text.as_bytes();
        let mut start = 0;
        lines.iter().zip(&self.ends).all(|(line, &end)| {
            let same = text.get(start..end) == Some(line.as_bytes());
            start = end;
            same
        })
    }

    pub(crate) fn visual_lines(
        &mut self,
        lines: &[String],
        width: u32,
    ) -> &[crate::context::TextareaVLine] {
        if !self.matches(lines, width) {
            self.vlines = crate::context::textarea_build_visual_lines(lines, width);
            self.text.clear();
            self.ends.clear();
            for line in lines {
                self.text.push_str(line);
                self.ends.push(self.text.len());
            }
            self.width = width;
            self.built = true;
        }
        &self.vlines
    }
}

#[doc = " State for a multi-line text area widget."]
#[derive(Debug)]
pub struct TextareaState {
    #[doc = " The lines of text, one entry per line."]
    pub lines: Vec<String>,
    #[doc = " Row index of the cursor (0-based, logical line)."]
    pub cursor_row: usize,
    #[doc = " Column index of the cursor within the current row (grapheme-cluster index)."]
    pub cursor_col: usize,
    #[doc = " Maximum grapheme-cluster count, including logical newline separators."]
    pub max_length: Option<usize>,
    #[doc = " When set, lines longer than this display-column width are soft-wrapped."]
    pub wrap_width: Option<u32>,
    text_limits: Option<(usize, usize)>,
    limit_rejected: bool,
    #[doc = " First visible visual line (managed internally by `textarea()`)."]
    pub scroll_offset: usize,
    pub(crate) history: TextareaHistory,
    pub(crate) last_was_char_insert: bool,
    pub(crate) navigation: Option<TextareaNavigation>,
    focus_key: u64,
    pub(crate) anchor: Option<(usize, usize)>,
    pub(crate) pointer: PointerSelect,
    pub(crate) ctrl_a_disabled: bool,
    pub(crate) caret_glyph: Option<(usize, usize)>,
    pub(crate) wrap_cache: TextareaWrapCache,
}

impl Clone for TextareaState {
    fn clone(&self) -> Self {
        Self {
            lines: self.lines.clone(),
            cursor_row: self.cursor_row,
            cursor_col: self.cursor_col,
            max_length: self.max_length,
            wrap_width: self.wrap_width,
            text_limits: self.text_limits,
            limit_rejected: false,
            scroll_offset: self.scroll_offset,
            history: self.history.clone(),
            last_was_char_insert: self.last_was_char_insert,
            navigation: self.navigation,
            focus_key: crate::runtime::next_state_focus_key(),
            anchor: self.anchor,
            pointer: PointerSelect::default(),
            ctrl_a_disabled: self.ctrl_a_disabled,
            caret_glyph: None,
            wrap_cache: TextareaWrapCache::default(),
        }
    }
}

impl TextareaState {
    #[doc = " Create an empty text area state with one blank line."]
    pub fn new() -> Self {
        Self {
            lines: vec![String::new()],
            cursor_row: 0,
            cursor_col: 0,
            max_length: None,
            wrap_width: None,
            text_limits: None,
            limit_rejected: false,
            scroll_offset: 0,
            history: TextareaHistory::new(DEFAULT_TEXTAREA_HISTORY_MAX),
            last_was_char_insert: false,
            navigation: None,
            focus_key: crate::runtime::next_state_focus_key(),
            anchor: None,
            pointer: PointerSelect::default(),
            ctrl_a_disabled: false,
            caret_glyph: None,
            wrap_cache: TextareaWrapCache::default(),
        }
    }

    #[doc = " Stable focus identity of this text area (issue #454). See"]
    #[doc = " [`TextInputState::focus_key`]."]
    pub fn focus_key(&self) -> u64 {
        self.focus_key
    }

    #[doc = " Return all lines joined with newline characters."]
    pub fn value(&self) -> String {
        self.lines.join("\n")
    }

    #[doc = " Return the grapheme-cluster count, including logical newlines."]
    pub fn grapheme_len(&self) -> usize {
        self.lines
            .iter()
            .map(|line| line.graphemes(true).count())
            .sum::<usize>()
            .saturating_add(self.lines.len().saturating_sub(1))
    }

    #[doc = " Reject interactive edits that would grow past these UTF-8 byte and logical line limits."]
    #[doc = " Existing text loaded with `set_value` can still be edited down to the limit."]
    #[must_use]
    pub fn with_text_limits(mut self, bytes: usize, lines: usize) -> Self {
        self.text_limits = Some((bytes, lines));
        self
    }

    #[doc = " Report a limit rejection once so the caller can explain it to the user."]
    pub fn take_limit_rejection(&mut self) -> bool {
        std::mem::take(&mut self.limit_rejected)
    }

    fn permits_replacement(&mut self, text: &str, replaced: &str) -> bool {
        let Some((max_bytes, max_lines)) = self.text_limits else {
            return true;
        };
        let count_breaks = |text: &str| text.bytes().filter(|byte| *byte == b'\n').count();
        let current_lines = self.lines.len();
        let next_lines = current_lines - count_breaks(replaced) + count_breaks(text);
        let current_bytes =
            self.lines.iter().map(String::len).sum::<usize>() + current_lines.saturating_sub(1);
        let next_bytes = current_bytes - replaced.len() + text.len();
        let permits = next_bytes <= max_bytes.max(current_bytes)
            && next_lines <= max_lines.max(current_lines);
        self.limit_rejected |= !permits;
        permits
    }

    pub(crate) fn accepts_value(&mut self, text: &str) -> bool {
        self.text_limits.is_none() || self.permits_replacement(text, &self.value())
    }

    #[doc = " Replace the content with the given text, splitting on newlines."]
    pub fn set_value(&mut self, text: impl Into<String>) {
        let value = text.into();
        self.lines = value.split('\n').map(str::to_string).collect();
        if self.lines.is_empty() {
            self.lines.push(String::new());
        }
        self.cursor_row = 0;
        self.cursor_col = 0;
        self.scroll_offset = 0;
        self.history.clear();
        self.last_was_char_insert = false;
        self.navigation = None;
        self.anchor = None;
    }

    fn clamp_pos(&self, (row, col): (usize, usize)) -> (usize, usize) {
        let row = row.min(self.lines.len().saturating_sub(1));
        let len = self
            .lines
            .get(row)
            .map_or(0, |line| line.graphemes(true).count());
        (row, col.min(len))
    }

    #[doc = " The selected range as `(row, col)` grapheme positions, normalized so"]
    #[doc = " `start <= end`. `None` when nothing is selected."]
    pub fn selection(&self) -> Option<std::ops::Range<(usize, usize)>> {
        let anchor = self.clamp_pos(self.anchor?);
        let cursor = self.clamp_pos((self.cursor_row, self.cursor_col));
        match anchor.cmp(&cursor) {
            std::cmp::Ordering::Less => Some(anchor..cursor),
            std::cmp::Ordering::Greater => Some(cursor..anchor),
            std::cmp::Ordering::Equal => None,
        }
    }

    #[doc = " The selected text with `\\n` between lines, or `None` when nothing is"]
    #[doc = " selected."]
    pub fn selected_text(&self) -> Option<String> {
        let range = self.selection()?;
        let ((r1, c1), (r2, c2)) = (range.start, range.end);
        let b1 = grapheme_byte(&self.lines[r1], c1);
        let b2 = grapheme_byte(&self.lines[r2], c2);
        if r1 == r2 {
            return Some(self.lines[r1][b1..b2].to_string());
        }
        let mut out = String::from(&self.lines[r1][b1..]);
        for line in &self.lines[r1 + 1..r2] {
            out.push('\n');
            out.push_str(line);
        }
        out.push('\n');
        out.push_str(&self.lines[r2][..b2]);
        Some(out)
    }

    #[doc = " Select the whole document (cursor at the end)."]
    pub fn select_all(&mut self) {
        self.anchor = Some((0, 0));
        self.cursor_row = self.lines.len().saturating_sub(1);
        self.cursor_col = self
            .lines
            .last()
            .map_or(0, |line| line.graphemes(true).count());
        self.navigation = None;
    }

    #[doc = " Select from `anchor` to `cursor` (`(row, col)` grapheme positions,"]
    #[doc = " clamped). The cursor ends at `cursor`; `anchor == cursor` clears the"]
    #[doc = " selection."]
    pub fn set_selection(&mut self, anchor: (usize, usize), cursor: (usize, usize)) {
        let (anchor, cursor) = (self.clamp_pos(anchor), self.clamp_pos(cursor));
        self.anchor = (anchor != cursor).then_some(anchor);
        (self.cursor_row, self.cursor_col) = cursor;
        self.navigation = None;
    }

    #[doc = " Drop the selection, keeping the cursor where it is."]
    pub fn clear_selection(&mut self) {
        self.anchor = None;
    }

    #[doc = " Builder: whether `Ctrl+A` selects all text while focused (default"]
    #[doc = " `true`)."]
    #[must_use]
    pub fn ctrl_a_select_all(mut self, on: bool) -> Self {
        self.ctrl_a_disabled = !on;
        self
    }

    pub(crate) fn delete_selection(&mut self) -> bool {
        let Some(range) = self.selection() else {
            self.anchor = None;
            return false;
        };
        self.push_history();
        self.remove_range(range);
        true
    }

    fn remove_range(&mut self, range: std::ops::Range<(usize, usize)>) {
        let ((r1, c1), (r2, c2)) = (range.start, range.end);
        let b1 = grapheme_byte(&self.lines[r1], c1);
        let b2 = grapheme_byte(&self.lines[r2], c2);
        let mut joined = String::with_capacity(b1 + self.lines[r2].len() - b2);
        joined.push_str(&self.lines[r1][..b1]);
        joined.push_str(&self.lines[r2][b2..]);
        self.lines.splice(r1..=r2, std::iter::once(joined));
        self.cursor_row = r1;
        self.cursor_col = grapheme_cursor_after(&self.lines[r1], b1);
        self.anchor = None;
        self.last_was_char_insert = false;
        self.navigation = None;
    }

    #[doc = " Replace the selected text as one undoable edit, respecting the editor limits."]
    pub fn replace_selection(&mut self, text: &str) -> bool {
        self.replace_selection_or_insert(text, false)
    }

    pub(crate) fn replace_selection_or_insert(&mut self, text: &str, typing: bool) -> bool {
        if self.text_limits.is_some()
            && !self.permits_replacement(text, &self.selected_text().unwrap_or_default())
        {
            return false;
        }
        let Some(range) = self.selection() else {
            self.anchor = None;
            return self.insert_text(text, typing);
        };
        self.push_history();
        self.remove_range(range);
        self.last_was_char_insert = true;
        self.insert_text(text, true);
        self.last_was_char_insert = typing;
        true
    }

    pub(crate) fn insert_text(&mut self, text: &str, typing: bool) -> bool {
        let line = &self.lines[self.cursor_row];
        let byte = line
            .grapheme_indices(true)
            .nth(self.cursor_col)
            .map_or(line.len(), |(byte, _)| byte);
        let max = self.max_length.map(|max| {
            max.saturating_sub(
                self.grapheme_len()
                    .saturating_sub(line.graphemes(true).count()),
            )
        });
        let max = if line[..byte].ends_with('\r') && text.starts_with('\n') {
            max.map(|max| max.saturating_sub(1))
        } else {
            max
        };
        let Some((result, end)) = prepare_text_insert(line, byte, text, max) else {
            return false;
        };
        let prefix = &result[..end];
        let added_rows = prefix.bytes().filter(|byte| *byte == b'\n').count();
        let line_start = prefix.rfind('\n').map_or(0, |byte| byte + 1);
        let last_line = result[line_start..].split('\n').next().unwrap_or("");
        let col = grapheme_cursor_after(last_line, end - line_start);
        if !typing || !self.last_was_char_insert {
            self.push_history();
        }
        if result.contains('\n') {
            self.lines.splice(
                self.cursor_row..=self.cursor_row,
                result.split('\n').map(str::to_owned),
            );
        } else {
            self.lines[self.cursor_row] = result;
        }
        self.cursor_row += added_rows;
        self.cursor_col = col;
        self.last_was_char_insert = typing;
        self.navigation = None;
        true
    }

    #[doc = " Set the maximum grapheme-cluster count, including logical newlines."]
    #[must_use]
    pub fn max_length(mut self, len: usize) -> Self {
        self.max_length = Some(len);
        self
    }

    #[doc = " Enable soft word-wrap at the given display-column width."]
    #[must_use]
    pub fn word_wrap(mut self, width: u32) -> Self {
        self.wrap_width = Some(width);
        self
    }

    #[doc = " Count visual rows using the same cached, whitespace-preserving layout as the textarea."]
    pub fn visual_line_count(&mut self) -> usize {
        match self.wrap_width {
            Some(width) => self
                .wrap_cache
                .visual_lines(&self.lines, width)
                .len()
                .max(1),
            None => self.lines.len().max(1),
        }
    }

    #[doc = " Override the maximum number of undo steps kept (default `100`)."]
    #[must_use]
    pub fn history_max(mut self, cap: usize) -> Self {
        self.history.max = cap;
        self
    }

    #[doc = " Override the byte budget for retained undo records (default 8 MiB)."]
    #[must_use]
    pub fn history_max_bytes(mut self, bytes: usize) -> Self {
        self.history.max_bytes = bytes;
        self
    }

    #[doc = " Number of undo steps currently retained."]
    pub fn history_len(&self) -> usize {
        self.history.len()
    }

    #[doc = " Maximum number of undo steps retained."]
    pub fn history_cap(&self) -> usize {
        self.history.max
    }

    #[doc = " Approximate bytes retained by undo records (the changed rows of each"]
    #[doc = " step plus per-record overhead), excluding the history's one copy of"]
    #[doc = " the document. Bounded by"]
    #[doc = " [`history_max_bytes`](Self::history_max_bytes) except for the newest"]
    #[doc = " step."]
    pub fn history_bytes(&self) -> usize {
        self.history.bytes()
    }

    #[doc = " Byte budget for undo records, as set by"]
    #[doc = " [`history_max_bytes`](Self::history_max_bytes)."]
    pub fn history_bytes_cap(&self) -> usize {
        self.history.max_bytes
    }

    fn history_meta(&self) -> TextareaMeta {
        TextareaMeta {
            cursor_row: self.cursor_row,
            cursor_col: self.cursor_col,
            navigation: self.navigation,
        }
    }

    fn restore_meta(&mut self, meta: TextareaMeta) {
        self.cursor_row = meta.cursor_row;
        self.cursor_col = meta.cursor_col;
        self.navigation = meta.navigation;
    }

    pub(crate) fn push_history(&mut self) {
        let meta = self.history_meta();
        self.history.push(&self.lines, meta);
    }

    pub(crate) fn undo(&mut self) -> bool {
        let live = self.history_meta();
        let Some(meta) = self.history.undo(&mut self.lines, live) else {
            return false;
        };
        self.restore_meta(meta);
        true
    }

    pub(crate) fn redo(&mut self) -> bool {
        let Some(meta) = self.history.redo(&mut self.lines) else {
            return false;
        };
        self.restore_meta(meta);
        true
    }
}

impl Default for TextareaState {
    fn default() -> Self {
        Self::new()
    }
}

const FINITE_NUMERIC_LIMIT: f64 = f64::MAX / 4.0;

pub(crate) fn normalize_numeric_range(start: f64, end: f64) -> (f64, f64) {
    let normalize_bound = |value: f64| {
        if value.is_nan() {
            0.0
        } else if value == f64::INFINITY {
            FINITE_NUMERIC_LIMIT
        } else if value == f64::NEG_INFINITY {
            -FINITE_NUMERIC_LIMIT
        } else {
            value.clamp(-FINITE_NUMERIC_LIMIT, FINITE_NUMERIC_LIMIT)
        }
    };
    let start = normalize_bound(start);
    let end = normalize_bound(end);
    if start <= end {
        (start, end)
    } else {
        (end, start)
    }
}

pub(crate) fn normalize_numeric_value(value: f64, min: f64, max: f64) -> f64 {
    let value = if value.is_nan() {
        0.0
    } else if value == f64::INFINITY {
        max
    } else if value == f64::NEG_INFINITY {
        min
    } else {
        value.clamp(-FINITE_NUMERIC_LIMIT, FINITE_NUMERIC_LIMIT)
    };
    value.clamp(min, max)
}

pub(crate) fn normalize_numeric_step(step: f64) -> f64 {
    if step.is_finite() && step > 0.0 {
        step.min(FINITE_NUMERIC_LIMIT)
    } else {
        0.0
    }
}

#[doc = " State for a numeric stepper field (clamp + step, integer or float)."]
#[derive(Debug, Clone)]
pub struct NumberInputState {
    #[doc = " Committed numeric value, always within `[min, max]`."]
    pub value: f64,
    #[doc = " Inclusive lower bound."]
    pub min: f64,
    #[doc = " Inclusive upper bound."]
    pub max: f64,
    #[doc = " Increment applied per Up/Down/scroll tick."]
    pub step: f64,
    #[doc = " When true, the value is whole-number only and rendered without a decimal point."]
    pub integer: bool,
    #[doc = " In-progress typed text; `Some` while the user is editing the field."]
    pub editing: Option<String>,
    #[doc = " Last parse failure from `Enter` on an invalid buffer, if any."]
    pub parse_error: Option<String>,
}

impl NumberInputState {
    #[doc = " Float stepper with the given starting value and inclusive range."]
    pub fn new(value: f64, min: f64, max: f64) -> Self {
        let (min, max) = normalize_numeric_range(min, max);
        Self {
            value: normalize_numeric_value(value, min, max),
            min,
            max,
            step: 1.0,
            integer: false,
            editing: None,
            parse_error: None,
        }
    }

    #[doc = " Integer stepper (rounds value, renders without a decimal point)."]
    pub fn integer(value: i64, min: i64, max: i64) -> Self {
        let mut s = Self::new(value as f64, min as f64, max as f64);
        s.integer = true;
        s
    }

    #[doc = " Set the per-tick increment (consumes self, builder style)."]
    #[must_use]
    pub fn step(mut self, step: f64) -> Self {
        self.step = normalize_numeric_step(step);
        self
    }

    #[doc = " Normalize bounds, value, and step after direct public-field mutation."]
    pub fn normalize(&mut self) {
        (self.min, self.max) = normalize_numeric_range(self.min, self.max);
        self.value = normalize_numeric_value(self.value, self.min, self.max);
        self.step = normalize_numeric_step(self.step);
        if self.integer {
            self.value = self.value.round().clamp(self.min, self.max);
        }
    }

    #[doc = " Clamp `value` into `[min, max]` (and round if `integer`)."]
    pub fn clamped(&self) -> f64 {
        let (min, max) = normalize_numeric_range(self.min, self.max);
        let v = normalize_numeric_value(self.value, min, max);
        if self.integer {
            v.round().clamp(min, max)
        } else {
            v
        }
    }
}

impl Default for NumberInputState {
    fn default() -> Self {
        Self::new(0.0, 0.0, 100.0)
    }
}

#[doc = " Response from [`Context::form_field_response`](crate::Context::form_field_response)."]
#[derive(Debug, Clone, Default)]
#[must_use = "FormFieldResponse contains focus, validation and layout feedback"]
pub struct FormFieldResponse {
    #[doc = " Field-level hit rectangle with the input's focus/edit/submit flags."]
    pub response: Response,
    #[doc = " The input's own interaction response and clipped hit rectangle."]
    pub input: Response,
    #[doc = " Previous-frame full field border box, before scroll offsets or clipping."]
    #[doc = " Uses root/overlay logical coordinates, not local scroll coordinates."]
    #[doc = " `None` before measurement, after resize, or for an empty layout area."]
    pub layout_rect: Option<crate::Rect>,
}

impl std::ops::Deref for FormFieldResponse {
    type Target = Response;
    fn deref(&self) -> &Response {
        &self.response
    }
}
