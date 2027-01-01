use super::*;
use crate::event::KeyEvent;
use crate::runtime::TextEntryKind;

fn text_entry_owns(kind: TextEntryKind, chords: u8, key: &KeyEvent) -> bool {
    use crate::runtime::{CHORD_COPY_CUT, CHORD_HISTORY, CHORD_KILL_LINE, CHORD_SELECT_ALL};
    match key.code {
        KeyCode::Char(ch) if has_global_shortcut_modifier(key.modifiers) => {
            let command = key.modifiers.contains(KeyModifiers::CONTROL)
                || key.modifiers.contains(KeyModifiers::SUPER);
            let bit = match ch.to_ascii_lowercase() {
                'a' => CHORD_SELECT_ALL,
                'c' | 'x' if !key.modifiers.contains(KeyModifiers::SHIFT) => CHORD_COPY_CUT,
                'z' | 'y' => CHORD_HISTORY,
                'k' => CHORD_KILL_LINE,
                _ => 0,
            };
            command && chords & bit != 0
        }
        KeyCode::Char(_) => true,
        KeyCode::Backspace
        | KeyCode::Delete
        | KeyCode::Left
        | KeyCode::Right
        | KeyCode::Home
        | KeyCode::End => true,
        KeyCode::Enter | KeyCode::Up | KeyCode::Down => kind != TextEntryKind::SingleLine,
        KeyCode::Tab | KeyCode::BackTab | KeyCode::PageUp | KeyCode::PageDown => {
            kind == TextEntryKind::Code
        }
        _ => false,
    }
}

impl Context {
    fn shortcuts_blocked_by_modal(&self) -> bool {
        (self.rollback.modal_active || self.prev_modal_active) && self.rollback.overlay_depth == 0
    }

    fn shortcut_key_presses(&self) -> impl Iterator<Item = (usize, &KeyEvent)> + '_ {
        let owner = self.text_entry_owner();
        self.available_key_presses().filter(move |(_, key)| {
            !owner.is_some_and(|(kind, chords)| text_entry_owns(kind, chords, key))
        })
    }

    #[doc = " Check if a character key was pressed this frame."]
    pub fn key(&self, c: char) -> bool {
        if self.shortcuts_blocked_by_modal() {
            return false;
        }
        self.shortcut_key_presses()
            .any(|(_, k)| k.code == KeyCode::Char(c))
    }

    #[doc = " Check if a character key was pressed this frame, ignoring the modal"]
    #[doc = " guard and text-entry ownership."]
    pub fn raw_key(&self, c: char) -> bool {
        self.available_key_presses()
            .any(|(_, k)| k.code == KeyCode::Char(c))
    }

    #[doc = " Order-independent keyboard shortcut: `code` pressed with exactly"]
    #[doc = " `modifiers` this frame."]
    pub fn shortcut(&self, code: KeyCode, modifiers: KeyModifiers) -> bool {
        if self.shortcuts_blocked_by_modal() {
            return false;
        }
        let ignore_shift = matches!(code, KeyCode::Char(_));
        let normalize = |mods: KeyModifiers| {
            if ignore_shift {
                KeyModifiers(mods.0 & !KeyModifiers::SHIFT.0)
            } else {
                mods
            }
        };
        let wanted = normalize(modifiers);
        self.shortcut_key_presses()
            .any(|(_, k)| k.code == code && normalize(k.modifiers) == wanted)
    }

    #[doc = " Check if a specific key code was pressed this frame."]
    pub fn key_code(&self, code: KeyCode) -> bool {
        if self.shortcuts_blocked_by_modal() {
            return false;
        }
        self.shortcut_key_presses().any(|(_, k)| k.code == code)
    }

    #[doc = " Check if a specific key code was pressed this frame, ignoring modal/overlay state."]
    pub fn raw_key_code(&self, code: KeyCode) -> bool {
        self.events.iter().enumerate().any(|(i, e)| {
            !self.consumed[i]
                && matches!(e, Event::Key(k) if k.kind == KeyEventKind::Press && k.code == code)
        })
    }

    #[doc = " Check if a character key was released this frame."]
    pub fn key_release(&self, c: char) -> bool {
        if (self.rollback.modal_active || self.prev_modal_active)
            && self.rollback.overlay_depth == 0
        {
            return false;
        }
        self.events.iter().enumerate().any(|(i, e)| {
            !self.consumed[i]
                && matches!(e, Event::Key(k) if k.kind == KeyEventKind::Release && k.code == KeyCode::Char(c))
        })
    }

    #[doc = " Check if a specific key code was released this frame."]
    pub fn key_code_release(&self, code: KeyCode) -> bool {
        if (self.rollback.modal_active || self.prev_modal_active)
            && self.rollback.overlay_depth == 0
        {
            return false;
        }
        self.events.iter().enumerate().any(|(i, e)| {
            !self.consumed[i]
                && matches!(e, Event::Key(k) if k.kind == KeyEventKind::Release && k.code == code)
        })
    }

    #[doc = " Check for a character key press and consume the event, preventing other"]
    #[doc = " handlers from seeing it."]
    pub fn consume_key(&mut self, c: char) -> bool {
        if self.shortcuts_blocked_by_modal() {
            return false;
        }
        let index = self.shortcut_key_presses().find_map(|(i, key)| {
            if key.code == KeyCode::Char(c) {
                Some(i)
            } else {
                None
            }
        });
        if let Some(index) = index {
            self.consume_indices([index]);
            true
        } else {
            false
        }
    }

    #[doc = " Check for a special key press and consume the event, preventing other"]
    #[doc = " handlers from seeing it."]
    pub fn consume_key_code(&mut self, code: KeyCode) -> bool {
        if self.shortcuts_blocked_by_modal() {
            return false;
        }
        let index = self
            .shortcut_key_presses()
            .find_map(|(i, key)| if key.code == code { Some(i) } else { None });
        if let Some(index) = index {
            self.consume_indices([index]);
            true
        } else {
            false
        }
    }

    #[doc = " Check if a character key with specific modifiers was pressed this frame."]
    pub fn key_mod(&self, c: char, modifiers: KeyModifiers) -> bool {
        if self.shortcuts_blocked_by_modal() {
            return false;
        }
        self.shortcut_key_presses()
            .any(|(_, k)| k.code == KeyCode::Char(c) && k.modifiers.contains(modifiers))
    }

    #[doc = " Like [`key_mod`](Self::key_mod) but bypasses the modal/overlay guard"]
    #[doc = " and text-entry ownership."]
    pub fn raw_key_mod(&self, c: char, modifiers: KeyModifiers) -> bool {
        self.events.iter().enumerate().any(|(i, e)| {
            !self.consumed[i]
                && matches!(e, Event::Key(k) if k.kind == KeyEventKind::Press && k.code == KeyCode::Char(c) && k.modifiers.contains(modifiers))
        })
    }

    #[doc = " Return the position of a left mouse button down event this frame, if any."]
    pub fn mouse_down(&self) -> Option<(u32, u32)> {
        if (self.rollback.modal_active || self.prev_modal_active)
            && self.rollback.overlay_depth == 0
        {
            return None;
        }
        self.events.iter().enumerate().find_map(|(i, event)| {
            if self.consumed[i] {
                return None;
            }
            if let Event::Mouse(mouse) = event
                && matches!(mouse.kind, MouseKind::Down(MouseButton::Left))
            {
                return Some((mouse.x, mouse.y));
            }
            None
        })
    }

    #[doc = " Return the position of a left mouse button drag event this frame, if any."]
    pub fn mouse_drag(&self) -> Option<(u32, u32)> {
        if (self.rollback.modal_active || self.prev_modal_active)
            && self.rollback.overlay_depth == 0
        {
            return None;
        }
        self.events.iter().enumerate().find_map(|(i, event)| {
            if self.consumed[i] {
                return None;
            }
            if let Event::Mouse(mouse) = event
                && matches!(mouse.kind, MouseKind::Drag(MouseButton::Left))
            {
                return Some((mouse.x, mouse.y));
            }
            None
        })
    }

    #[doc = " Return the position of a left mouse button release event this frame, if any."]
    pub fn mouse_up(&self) -> Option<(u32, u32)> {
        if (self.rollback.modal_active || self.prev_modal_active)
            && self.rollback.overlay_depth == 0
        {
            return None;
        }
        self.events.iter().enumerate().find_map(|(i, event)| {
            if self.consumed[i] {
                return None;
            }
            if let Event::Mouse(mouse) = event
                && matches!(mouse.kind, MouseKind::Up(MouseButton::Left))
            {
                return Some((mouse.x, mouse.y));
            }
            None
        })
    }

    #[doc = " Return the position of a mouse button down event for the specified button."]
    pub fn mouse_down_button(&self, button: MouseButton) -> Option<(u32, u32)> {
        if (self.rollback.modal_active || self.prev_modal_active)
            && self.rollback.overlay_depth == 0
        {
            return None;
        }
        self.events.iter().enumerate().find_map(|(i, event)| {
            if self.consumed[i] {
                return None;
            }
            if let Event::Mouse(mouse) = event
                && matches!(&mouse.kind, MouseKind::Down(b) if *b == button)
            {
                return Some((mouse.x, mouse.y));
            }
            None
        })
    }

    #[doc = " Return the position of a mouse drag event for the specified button."]
    pub fn mouse_drag_button(&self, button: MouseButton) -> Option<(u32, u32)> {
        if (self.rollback.modal_active || self.prev_modal_active)
            && self.rollback.overlay_depth == 0
        {
            return None;
        }
        self.events.iter().enumerate().find_map(|(i, event)| {
            if self.consumed[i] {
                return None;
            }
            if let Event::Mouse(mouse) = event
                && matches!(&mouse.kind, MouseKind::Drag(b) if *b == button)
            {
                return Some((mouse.x, mouse.y));
            }
            None
        })
    }

    #[doc = " Return the position of a mouse button release event for the specified button."]
    pub fn mouse_up_button(&self, button: MouseButton) -> Option<(u32, u32)> {
        if (self.rollback.modal_active || self.prev_modal_active)
            && self.rollback.overlay_depth == 0
        {
            return None;
        }
        self.events.iter().enumerate().find_map(|(i, event)| {
            if self.consumed[i] {
                return None;
            }
            if let Event::Mouse(mouse) = event
                && matches!(&mouse.kind, MouseKind::Up(b) if *b == button)
            {
                return Some((mouse.x, mouse.y));
            }
            None
        })
    }

    #[doc = " Return the current mouse cursor position, if known."]
    pub fn mouse_pos(&self) -> Option<(u32, u32)> {
        self.mouse_pos
    }

    #[doc = " Return the first unconsumed paste event text, if any."]
    pub fn paste(&self) -> Option<&str> {
        if (self.rollback.modal_active || self.prev_modal_active)
            && self.rollback.overlay_depth == 0
        {
            return None;
        }
        self.events.iter().enumerate().find_map(|(i, event)| {
            if self.consumed[i] {
                return None;
            }
            if let Event::Paste(text) = event {
                return Some(text.as_str());
            }
            None
        })
    }

    #[doc = " Check if an unconsumed scroll-up event occurred this frame."]
    pub fn scroll_up(&self) -> bool {
        if (self.rollback.modal_active || self.prev_modal_active)
            && self.rollback.overlay_depth == 0
        {
            return false;
        }
        self.events.iter().enumerate().any(|(i, event)| {
            !self.consumed[i]
                && matches!(event, Event::Mouse(mouse) if matches!(mouse.kind, MouseKind::ScrollUp))
        })
    }

    #[doc = " Check if an unconsumed scroll-down event occurred this frame."]
    pub fn scroll_down(&self) -> bool {
        if (self.rollback.modal_active || self.prev_modal_active)
            && self.rollback.overlay_depth == 0
        {
            return false;
        }
        self.events.iter().enumerate().any(|(i, event)| {
            !self.consumed[i]
                && matches!(event, Event::Mouse(mouse) if matches!(mouse.kind, MouseKind::ScrollDown))
        })
    }

    #[doc = " Check if an unconsumed scroll-left event occurred this frame."]
    pub fn scroll_left(&self) -> bool {
        if (self.rollback.modal_active || self.prev_modal_active)
            && self.rollback.overlay_depth == 0
        {
            return false;
        }
        self.events.iter().enumerate().any(|(i, event)| {
            !self.consumed[i]
                && matches!(event, Event::Mouse(mouse) if matches!(mouse.kind, MouseKind::ScrollLeft))
        })
    }

    #[doc = " Check if an unconsumed scroll-right event occurred this frame."]
    pub fn scroll_right(&self) -> bool {
        if (self.rollback.modal_active || self.prev_modal_active)
            && self.rollback.overlay_depth == 0
        {
            return false;
        }
        self.events.iter().enumerate().any(|(i, event)| {
            !self.consumed[i]
                && matches!(event, Event::Mouse(mouse) if matches!(mouse.kind, MouseKind::ScrollRight))
        })
    }

    #[doc = " Iterate over unconsumed events this frame, respecting the modal guard."]
    pub fn events(&self) -> impl Iterator<Item = &Event> {
        let blocked = (self.rollback.modal_active || self.prev_modal_active)
            && self.rollback.overlay_depth == 0;
        self.events.iter().enumerate().filter_map(move |(i, e)| {
            if blocked || self.consumed[i] {
                None
            } else {
                Some(e)
            }
        })
    }

    #[doc = " Iterate over all unconsumed events, bypassing the modal guard."]
    pub fn raw_events(&self) -> impl Iterator<Item = &Event> + '_ {
        self.events
            .iter()
            .enumerate()
            .filter_map(|(i, e)| if self.consumed[i] { None } else { Some(e) })
    }

    #[doc = " Signal the run loop to exit after this frame."]
    pub fn quit(&mut self) {
        self.should_quit = true;
    }

    #[doc = " Copy text to the system clipboard via OSC 52."]
    pub fn copy_to_clipboard(&mut self, text: impl Into<String>) {
        self.clipboard_text = Some(text.into());
    }

    #[doc = " Get the current theme."]
    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    #[doc = " Resolve a [`ThemeColor`] token against the current theme."]
    pub fn color(&self, token: ThemeColor) -> Color {
        self.theme.resolve(token)
    }

    #[doc = " Get the current spacing scale from the theme."]
    pub fn spacing(&self) -> Spacing {
        self.theme.spacing
    }

    #[doc = " Change the theme for subsequent rendering."]
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
    }

    #[doc = " Check if dark mode is active."]
    pub fn is_dark_mode(&self) -> bool {
        self.rollback.dark_mode
    }

    #[doc = " Set dark mode. When true, dark_* style variants are applied."]
    pub fn set_dark_mode(&mut self, dark: bool) {
        self.rollback.dark_mode = dark;
    }

    #[doc = " Get the terminal width in cells."]
    pub fn width(&self) -> u32 {
        self.area_width
    }

    #[doc = " Get the current terminal width breakpoint."]
    pub fn breakpoint(&self) -> Breakpoint {
        let w = self.area_width;
        if w < 40 {
            Breakpoint::Xs
        } else if w < 80 {
            Breakpoint::Sm
        } else if w < 120 {
            Breakpoint::Md
        } else if w < 160 {
            Breakpoint::Lg
        } else {
            Breakpoint::Xl
        }
    }

    #[doc = " Get the terminal height in cells."]
    pub fn height(&self) -> u32 {
        self.area_height
    }

    #[doc = " Get the current tick count (increments each frame)."]
    pub fn tick(&self) -> u64 {
        self.tick
    }

    #[doc = " Return whether the layout debugger is enabled."]
    pub fn debug_enabled(&self) -> bool {
        self.debug
    }

    #[doc = " Return which layers the F12 debug overlay outlines (issue #201)."]
    pub fn debug_layer(&self) -> crate::DebugLayer {
        self.debug_layer
    }

    #[doc = " Choose which layers the F12 debug overlay outlines (issue #201)."]
    pub fn set_debug_layer(&mut self, layer: crate::DebugLayer) {
        self.debug_layer = layer;
    }

    #[doc = " Return whether the devtools inspector panel is active (issue #268)."]
    pub fn inspector(&self) -> bool {
        self.inspector_mode
    }

    #[doc = " Show or hide the devtools inspector panel (issue #268)."]
    pub fn set_inspector(&mut self, on: bool) {
        self.inspector_mode = on;
    }
}
