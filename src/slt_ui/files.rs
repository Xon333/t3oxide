//! Cursor-local file completion. A result belongs to one token on one attached host.
use super::{Action, TextareaState};
use std::time::{Duration, Instant};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FileScope {
    pub environment: String,
    pub thread: String,
    pub root: String,
    pub generation: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Token {
    row: usize,
    start: usize,
    end: usize,
    query: String,
}

impl Token {
    fn at(editor: &TextareaState) -> Option<Self> {
        if editor.selection().is_some() {
            return None;
        }
        let row = editor.cursor_row;
        let line = editor.lines.get(row)?;
        let caret = line
            .grapheme_indices(true)
            .nth(editor.cursor_col)
            .map_or(line.len(), |(byte, _)| byte);
        let prefix = &line[..caret];
        let start = prefix.trim_end_matches(|c: char| !c.is_whitespace()).len();
        let query = prefix[start..].strip_prefix('@')?;
        if query.encode_utf16().count() > 256 || query.chars().any(char::is_control) {
            return None;
        }
        let end = caret
            + line[caret..]
                .find(char::is_whitespace)
                .unwrap_or(line.len() - caret);
        Some(Self {
            row,
            start: line[..start].graphemes(true).count(),
            end: line[..end].graphemes(true).count(),
            query: query.to_owned(),
        })
    }
}

#[derive(Debug)]
pub(crate) struct FileQuery {
    pub id: String,
    token: Token,
    pub ready: Instant,
    pub dispatched: bool,
    pub paths: Vec<String>,
    pub selected: usize,
}

impl FileQuery {
    pub(crate) fn text(&self) -> &str {
        &self.token.query
    }
}

#[derive(Debug, Default)]
pub(crate) struct FilePopup {
    pub scope: Option<FileScope>,
    pub query: Option<FileQuery>,
    pub armed: bool,
}

impl FilePopup {
    pub(crate) fn set_scope(&mut self, scope: Option<FileScope>) {
        if self.scope != scope {
            self.dismiss();
            self.scope = scope;
        }
    }

    pub(super) fn dismiss(&mut self) {
        self.query = None;
        self.armed = false;
    }

    pub(super) fn update(&mut self, editor: &TextareaState) {
        let token = (self.armed && self.scope.is_some())
            .then(|| Token::at(editor))
            .flatten();
        if self.query.as_ref().map(|q| &q.token) == token.as_ref() {
            return;
        }
        self.query = token.map(|token| FileQuery {
            token,
            id: crate::wire::new_id(),
            ready: Instant::now() + Duration::from_millis(100),
            dispatched: false,
            paths: Vec::new(),
            selected: 0,
        });
    }

    pub(crate) fn receive(&mut self, id: &str, paths: Vec<String>) {
        if let Some(q) = &mut self.query
            && q.id == id
        {
            q.paths = paths;
        }
    }

    pub(super) fn accept(&mut self, editor: &mut TextareaState, index: usize) -> Option<Action> {
        let query = self.query.as_ref()?;
        let token = &query.token;
        if Token::at(editor).as_ref() != Some(token) {
            return None;
        }
        let path = query.paths.get(index)?;
        // T3 also treats some bare nested paths and decorator calls as plain text.
        let mut mention = if path.contains(|c: char| {
            c.is_whitespace() || matches!(c, '\u{FEFF}' | '@' | '"' | '\\' | '/' | '(')
        }) {
            format!("@\"{}\"", path.replace('\\', "\\\\").replace('"', "\\\""))
        } else {
            format!("@{path}")
        };
        if token.row + 1 == editor.lines.len()
            && token.end == editor.lines[token.row].graphemes(true).count()
        {
            mention.push(' ');
        }
        let original = (editor.cursor_row, editor.cursor_col);
        editor.set_selection((token.row, token.start), (token.row, token.end));
        let changed = editor.replace_selection(&mention);
        self.dismiss();
        if changed {
            Some(Action::DraftChanged)
        } else {
            editor.set_selection(original, original);
            editor.take_limit_rejection();
            Some(Action::EditorLimitReached)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scope(thread: &str) -> FileScope {
        FileScope {
            environment: "remote".into(),
            root: "/fixture/worktree".into(),
            generation: 1,
            thread: thread.into(),
        }
    }

    #[test]
    fn replace_only_the_active_token_at_a_grapheme_cursor() {
        let mut editor = super::super::bounded_editor();
        let prefix = "日本語 e\u{301} 👩‍💻 ";
        editor.set_value(format!("line one\n{prefix}@résumé tail @other"));
        editor.cursor_row = 1;
        editor.cursor_col = prefix.graphemes(true).count() + 3;
        let mut popup = FilePopup::default();
        popup.set_scope(Some(scope("a")));
        popup.armed = true;
        popup.update(&editor);
        let q = popup.query.as_mut().unwrap();
        assert_eq!(q.text(), "ré");
        q.paths.push("docs/é 日本.md".into());
        assert!(matches!(
            popup.accept(&mut editor, 0),
            Some(Action::DraftChanged)
        ));
        assert_eq!(
            editor.value(),
            format!("line one\n{prefix}@\"docs/é 日本.md\" tail @other")
        );
        assert_eq!(
            editor.cursor_col,
            format!("{prefix}@\"docs/é 日本.md\"")
                .graphemes(true)
                .count()
        );
    }

    #[test]
    fn completion_uses_t3_mention_escaping_and_a_trailing_separator() {
        for (path, expected) in [
            ("docs/日本語 file.md", "@\"docs/日本語 file.md\" "),
            (r#"日"本\語.md"#, r#"@"日\"本\\語.md" "#),
            ("日本語.md", "@日本語.md "),
            ("docs/readme.md", "@\"docs/readme.md\" "),
        ] {
            let mut editor = super::super::bounded_editor();
            super::super::sync_editor(&mut editor, "@file");
            let mut popup = FilePopup::default();
            popup.set_scope(Some(scope("a")));
            popup.armed = true;
            popup.update(&editor);
            popup.query.as_mut().unwrap().paths.push(path.into());

            assert!(matches!(
                popup.accept(&mut editor, 0),
                Some(Action::DraftChanged)
            ));
            assert_eq!(editor.value(), expected);
            assert_eq!(editor.cursor_col, expected.graphemes(true).count());
        }
    }

    #[test]
    fn completion_round_trips_a_path_with_a_byte_order_mark() {
        let path = "file\u{FEFF}name.md";
        let mut editor = super::super::bounded_editor();
        super::super::sync_editor(&mut editor, "@file");
        let mut popup = FilePopup::default();
        popup.set_scope(Some(scope("a")));
        popup.armed = true;
        popup.update(&editor);
        popup.query.as_mut().unwrap().paths.push(path.into());

        assert!(matches!(
            popup.accept(&mut editor, 0),
            Some(Action::DraftChanged)
        ));
        // T3's bare mention stops at a JavaScript whitespace character, including U+FEFF.
        // Its quoted branch preserves the full path and requires a trailing separator.
        let draft = editor.value();
        let parsed_path = draft
            .strip_prefix("@\"")
            .and_then(|quoted| quoted.strip_suffix("\" "));
        assert_eq!(parsed_path, Some(path));
    }

    #[test]
    fn switching_threads_and_retyping_reject_late_file_results() {
        let mut editor = super::super::bounded_editor();
        super::super::sync_editor(&mut editor, "@ab");
        let mut popup = FilePopup::default();
        popup.set_scope(Some(scope("first")));
        popup.armed = true;
        popup.update(&editor);
        let first = popup.query.as_ref().unwrap().id.clone();
        popup.set_scope(Some(scope("second")));
        popup.armed = true;
        popup.update(&editor);
        let second = popup.query.as_ref().unwrap().id.clone();
        popup.receive(&first, vec!["wrong thread".into()]);
        assert!(popup.query.as_ref().unwrap().paths.is_empty());
        super::super::sync_editor(&mut editor, "@abc");
        popup.update(&editor);
        popup.receive(&second, vec!["old query".into()]);
        assert!(popup.query.as_ref().unwrap().paths.is_empty());
        popup.dismiss();
        popup.receive(&second, vec!["dismissed".into()]);
        popup.update(&editor);
        assert!(popup.query.is_none());
    }
}
