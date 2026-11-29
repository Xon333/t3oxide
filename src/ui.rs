//! Frame data and editor text bridge for the SLT terminal.

use ratatui::style::{Color, Modifier, Style};
use ratatui_textarea::{TextArea, WrapMode};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Dev,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Focus {
    #[default]
    Navigator,
    Transcript,
    Composer,
    Inspector,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LayoutMode {
    #[default]
    Split,
    Focus,
    Wide,
}

#[derive(Clone, Debug, Default)]
pub struct View {
    pub title: String,
    pub theme: String,
    pub lane: String,
    pub rows: Vec<ThreadView>,
    pub selected: usize,
    pub messages: Vec<MessageView>,
    pub transcript_scroll: usize,
    pub follow: bool,
    pub status: String,
    pub notice: String,
    pub inspector: Vec<(String, String)>,
    pub requests: usize,
    pub pending: usize,
}

#[derive(Clone, Debug, Default)]
pub struct ThreadView {
    pub key: String,
    pub title: String,
    pub subtitle: String,
    pub status: String,
    pub depth: usize,
    pub pinned: bool,
    pub section: String,
}

#[derive(Clone, Debug, Default)]
pub struct MessageView {
    pub key: String,
    pub role: String,
    pub text: String,
    pub streaming: bool,
    pub truncated: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Modal {
    pub title: String,
    pub description: String,
    pub items: Vec<ModalItem>,
    pub selected: usize,
    pub scroll: usize,
    pub detail: String,
    pub editor: bool,
    pub multiline: bool,
    pub footer: String,
    pub action_stamp: u64,
}

#[derive(Clone, Debug, Default)]
pub struct ModalItem {
    pub label: String,
    pub description: String,
    pub checked: bool,
}

/// Measurements from SLT's last completed frame, in scroll-content rows.
#[derive(Clone, Debug, Default)]
pub(crate) struct TranscriptLayout {
    pub items: Vec<(String, usize, usize)>,
    pub top: usize,
    pub follow: bool,
    #[cfg(test)]
    pub visible: usize,
    pub max: usize,
    pub width: u16,
}

impl TranscriptLayout {
    pub(crate) fn item_offset(&self, key: &str) -> Option<usize> {
        self.items
            .iter()
            .find(|(id, _, _)| id == key)
            .map(|(_, start, _)| *start)
    }

    pub(crate) fn item_at(&self, offset: usize) -> Option<(&str, usize)> {
        self.items
            .iter()
            .find(|(_, start, height)| offset >= *start && offset < start.saturating_add(*height))
            .map(|(id, start, _)| (id.as_str(), offset - *start))
    }
}

#[derive(Clone, Copy, Debug)]
struct Theme {
    background: Color,
    panel: Color,
    text: Color,
    muted: Color,
    accent: Color,
    selection: Color,
}

impl Theme {
    fn named(name: &str) -> Self {
        let mut theme = Self {
            background: Color::Rgb(14, 19, 27),
            panel: Color::Rgb(19, 27, 38),
            text: Color::Rgb(218, 228, 239),
            muted: Color::Rgb(137, 153, 173),
            accent: Color::Rgb(187, 165, 242),
            selection: Color::Rgb(48, 43, 74),
        };
        match name.to_ascii_lowercase().as_str() {
            "terminal" => {
                theme.background = Color::Reset;
                theme.panel = Color::Reset;
                theme.text = Color::Reset;
                theme.muted = Color::DarkGray;
                theme.accent = Color::Cyan;
                theme.selection = Color::DarkGray;
            }
            "cyan" => {
                theme.accent = Color::Rgb(127, 221, 225);
                theme.selection = Color::Rgb(25, 58, 68);
            }
            "lime" => {
                theme.accent = Color::Rgb(191, 217, 141);
                theme.selection = Color::Rgb(48, 60, 39);
            }
            _ => {}
        }
        theme
    }

    fn base(self) -> Style {
        Style::default().fg(self.text).bg(self.background)
    }

    fn quiet(self) -> Style {
        Style::default().fg(self.muted)
    }
}

/// Shared editor construction for persistent composers and temporary forms.
pub fn editor(text: &str, theme: &str, placeholder: &str) -> TextArea<'static> {
    let mut editor = TextArea::new(text.split('\n').map(str::to_owned).collect());
    editor.set_wrap_mode(WrapMode::Word);
    editor.set_tab_length(4);
    editor.set_placeholder_text(placeholder);
    style_editor(&mut editor, theme);
    editor
}

pub fn style_editor(editor: &mut TextArea<'_>, theme: &str) {
    let theme = Theme::named(theme);
    editor.set_style(theme.base().bg(theme.panel));
    editor.set_cursor_line_style(Style::default());
    editor.set_cursor_style(Style::default().fg(theme.background).bg(theme.accent));
    editor.set_selection_style(
        Style::default()
            .bg(theme.selection)
            .add_modifier(Modifier::UNDERLINED),
    );
    editor.set_placeholder_style(theme.quiet());
}
