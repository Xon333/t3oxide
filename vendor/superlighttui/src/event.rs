#[cfg(feature = "crossterm")]
use crossterm::event as crossterm_event;

#[cfg(feature = "crossterm")]
pub(crate) mod reply;

#[cfg(all(feature = "crossterm", unix))]
mod native;

#[cfg(feature = "crossterm")]
pub(crate) use reply::{poll, read};

#[doc = " A terminal input event."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    #[doc = " A keyboard event."]
    Key(KeyEvent),
    #[doc = " A mouse event (requires `mouse: true` in [`crate::RunConfig`])."]
    Mouse(MouseEvent),
    #[doc = " The terminal was resized to the given `(columns, rows)`."]
    Resize(u32, u32),
    #[doc = " Pasted text (bracketed paste). May contain newlines."]
    Paste(String),
    #[doc = " The terminal window gained focus."]
    FocusGained,
    #[doc = " The terminal window lost focus. Used to clear hover state."]
    FocusLost,
}

impl Event {
    #[doc = " Create a key press event for a character."]
    pub fn key_char(c: char) -> Self {
        Event::Key(KeyEvent {
            code: KeyCode::Char(c),
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Press,
        })
    }

    #[doc = " Create a key press event for a special key."]
    pub fn key(code: KeyCode) -> Self {
        Event::Key(KeyEvent {
            code,
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Press,
        })
    }

    #[doc = " Create a key press event with Ctrl modifier."]
    pub fn key_ctrl(c: char) -> Self {
        Event::Key(KeyEvent {
            code: KeyCode::Char(c),
            modifiers: KeyModifiers::CONTROL,
            kind: KeyEventKind::Press,
        })
    }

    #[doc = " Create a key press event with custom modifiers."]
    pub fn key_mod(code: KeyCode, modifiers: KeyModifiers) -> Self {
        Event::Key(KeyEvent {
            code,
            modifiers,
            kind: KeyEventKind::Press,
        })
    }

    #[doc = " Create a terminal resize event."]
    pub fn resize(width: u32, height: u32) -> Self {
        Event::Resize(width, height)
    }

    #[doc = " Create a left mouse click event at (x, y)."]
    pub fn mouse_click(x: u32, y: u32) -> Self {
        Event::Mouse(MouseEvent {
            kind: MouseKind::Down(MouseButton::Left),
            x,
            y,
            modifiers: KeyModifiers::NONE,
            pixel_x: None,
            pixel_y: None,
        })
    }

    #[doc = " Create a mouse move event at the given position."]
    pub fn mouse_move(x: u32, y: u32) -> Self {
        Event::Mouse(MouseEvent {
            kind: MouseKind::Moved,
            x,
            y,
            modifiers: KeyModifiers::NONE,
            pixel_x: None,
            pixel_y: None,
        })
    }

    #[doc = " Create a left mouse drag event at (x, y)."]
    pub fn mouse_drag(x: u32, y: u32) -> Self {
        Event::Mouse(MouseEvent {
            kind: MouseKind::Drag(MouseButton::Left),
            x,
            y,
            modifiers: KeyModifiers::NONE,
            pixel_x: None,
            pixel_y: None,
        })
    }

    #[doc = " Create a left mouse button release event at (x, y)."]
    pub fn mouse_up(x: u32, y: u32) -> Self {
        Event::Mouse(MouseEvent {
            kind: MouseKind::Up(MouseButton::Left),
            x,
            y,
            modifiers: KeyModifiers::NONE,
            pixel_x: None,
            pixel_y: None,
        })
    }

    #[doc = " Create a scroll up event at the given position."]
    pub fn scroll_up(x: u32, y: u32) -> Self {
        Event::Mouse(MouseEvent {
            kind: MouseKind::ScrollUp,
            x,
            y,
            modifiers: KeyModifiers::NONE,
            pixel_x: None,
            pixel_y: None,
        })
    }

    #[doc = " Create a scroll down event at the given position."]
    pub fn scroll_down(x: u32, y: u32) -> Self {
        Event::Mouse(MouseEvent {
            kind: MouseKind::ScrollDown,
            x,
            y,
            modifiers: KeyModifiers::NONE,
            pixel_x: None,
            pixel_y: None,
        })
    }

    #[doc = " Create a key release event for a character."]
    pub fn key_release(c: char) -> Self {
        Event::Key(KeyEvent {
            code: KeyCode::Char(c),
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Release,
        })
    }

    #[doc = " Create a paste event with the given text."]
    pub fn paste(text: impl Into<String>) -> Self {
        Event::Paste(text.into())
    }

    #[doc = " Returns the key event data if this is a `Key` variant."]
    pub fn as_key(&self) -> Option<&KeyEvent> {
        match self {
            Event::Key(k) => Some(k),
            _ => None,
        }
    }

    #[doc = " Returns the mouse event data if this is a `Mouse` variant."]
    pub fn as_mouse(&self) -> Option<&MouseEvent> {
        match self {
            Event::Mouse(m) => Some(m),
            _ => None,
        }
    }

    #[doc = " Returns `(columns, rows)` if this is a `Resize` variant."]
    pub fn as_resize(&self) -> Option<(u32, u32)> {
        match self {
            Event::Resize(w, h) => Some((*w, *h)),
            _ => None,
        }
    }

    #[doc = " Returns the pasted text if this is a `Paste` variant."]
    pub fn as_paste(&self) -> Option<&str> {
        match self {
            Event::Paste(s) => Some(s),
            _ => None,
        }
    }

    #[doc = " Returns `true` if this is a `Key` event."]
    pub fn is_key(&self) -> bool {
        matches!(self, Event::Key(_))
    }

    #[doc = " Returns `true` if this is a `Mouse` event."]
    pub fn is_mouse(&self) -> bool {
        matches!(self, Event::Mouse(_))
    }
}

#[doc = " A keyboard event with key code and modifiers."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyEvent {
    #[doc = " The key that was pressed."]
    pub code: KeyCode,
    #[doc = " Modifier keys held at the time of the press."]
    pub modifiers: KeyModifiers,
    #[doc = " The type of key event. Always `Press` without Kitty keyboard protocol."]
    pub kind: KeyEventKind,
}

impl KeyEvent {
    #[doc = " Returns `true` if this is a press of the given character (no modifiers)."]
    pub fn is_char(&self, c: char) -> bool {
        self.code == KeyCode::Char(c)
            && self.modifiers == KeyModifiers::NONE
            && self.kind == KeyEventKind::Press
    }

    #[doc = " Returns `true` if this is Ctrl+`c`."]
    pub fn is_ctrl_char(&self, c: char) -> bool {
        self.code == KeyCode::Char(c)
            && self.modifiers == KeyModifiers::CONTROL
            && self.kind == KeyEventKind::Press
    }

    #[doc = " Returns `true` if this is a press of the given key code (no modifiers)."]
    pub fn is_code(&self, code: KeyCode) -> bool {
        self.code == code
            && self.modifiers == KeyModifiers::NONE
            && self.kind == KeyEventKind::Press
    }
}

#[doc = " The type of key event."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyEventKind {
    #[doc = " Key was pressed."]
    Press,
    #[doc = " Key was released (requires Kitty keyboard protocol)."]
    Release,
    #[doc = " Key is being held/repeated (requires Kitty keyboard protocol)."]
    Repeat,
}

#[doc = " Key identifier."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyCode {
    #[doc = " A printable character (letter, digit, symbol, space, etc.)."]
    Char(char),
    #[doc = " Enter / Return key."]
    Enter,
    #[doc = " Backspace key."]
    Backspace,
    #[doc = " Tab key (forward tab)."]
    Tab,
    #[doc = " Shift+Tab (back tab)."]
    BackTab,
    #[doc = " Escape key."]
    Esc,
    #[doc = " Up arrow key."]
    Up,
    #[doc = " Down arrow key."]
    Down,
    #[doc = " Left arrow key."]
    Left,
    #[doc = " Right arrow key."]
    Right,
    #[doc = " Home key."]
    Home,
    #[doc = " End key."]
    End,
    #[doc = " Page Up key."]
    PageUp,
    #[doc = " Page Down key."]
    PageDown,
    #[doc = " Delete (forward delete) key."]
    Delete,
    #[doc = " Insert key."]
    Insert,
    #[doc = " Null key (Ctrl+Space on some terminals)."]
    Null,
    #[doc = " Caps Lock key (Kitty keyboard protocol only)."]
    CapsLock,
    #[doc = " Scroll Lock key (Kitty keyboard protocol only)."]
    ScrollLock,
    #[doc = " Num Lock key (Kitty keyboard protocol only)."]
    NumLock,
    #[doc = " Print Screen key (Kitty keyboard protocol only)."]
    PrintScreen,
    #[doc = " Pause/Break key (Kitty keyboard protocol only)."]
    Pause,
    #[doc = " Menu / context menu key."]
    Menu,
    #[doc = " Keypad center key (numpad 5 without NumLock)."]
    KeypadBegin,
    #[doc = " Function key `F1`..`F12` (and beyond). The inner `u8` is the number."]
    F(u8),
    #[doc = " A modifier key pressed on its own (a bare Ctrl/Shift/Alt/Super press"]
    #[doc = " or release, with no accompanying character)."]
    Modifier(ModifierKey),
}

#[doc = " A modifier key reported on its own (no character), e.g. a bare Ctrl press."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModifierKey {
    #[doc = " Left Shift key."]
    LeftShift,
    #[doc = " Left Control key."]
    LeftCtrl,
    #[doc = " Left Alt / Option key."]
    LeftAlt,
    #[doc = " Left Super key (Cmd on macOS, Win on Windows)."]
    LeftSuper,
    #[doc = " Right Shift key."]
    RightShift,
    #[doc = " Right Control key."]
    RightCtrl,
    #[doc = " Right Alt / Option key."]
    RightAlt,
    #[doc = " Right Super key (Cmd on macOS, Win on Windows)."]
    RightSuper,
    #[doc = " Left Hyper key."]
    LeftHyper,
    #[doc = " Left Meta key."]
    LeftMeta,
    #[doc = " Right Hyper key."]
    RightHyper,
    #[doc = " Right Meta key."]
    RightMeta,
    #[doc = " ISO Level 3 Shift key (AltGr)."]
    IsoLevel3Shift,
    #[doc = " ISO Level 5 Shift key."]
    IsoLevel5Shift,
}

#[doc = " Modifier keys held during a key press."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KeyModifiers(pub u8);

impl KeyModifiers {
    #[doc = " No modifier keys held."]
    pub const NONE: Self = Self(0);
    #[doc = " Shift key held."]
    pub const SHIFT: Self = Self(1 << 0);
    #[doc = " Control key held."]
    pub const CONTROL: Self = Self(1 << 1);
    #[doc = " Alt / Option key held."]
    pub const ALT: Self = Self(1 << 2);
    #[doc = " Super key (Cmd on macOS, Win on Windows). Kitty keyboard protocol only."]
    pub const SUPER: Self = Self(1 << 3);
    #[doc = " Hyper modifier. Kitty keyboard protocol only."]
    pub const HYPER: Self = Self(1 << 4);
    #[doc = " Meta modifier. Kitty keyboard protocol only."]
    pub const META: Self = Self(1 << 5);

    #[doc = " Returns `true` if all bits in `other` are set in `self`."]
    #[inline]
    pub fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }
}

#[doc = " A mouse event with position and kind."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MouseEvent {
    #[doc = " The type of mouse action that occurred."]
    pub kind: MouseKind,
    #[doc = " Column (horizontal position), zero-based."]
    pub x: u32,
    #[doc = " Row (vertical position), zero-based."]
    pub y: u32,
    #[doc = " Modifier keys held at the time of the event."]
    pub modifiers: KeyModifiers,
    #[doc = " Pixel-level x coordinate (reserved)."]
    pub pixel_x: Option<u16>,
    #[doc = " Pixel-level y coordinate (reserved)."]
    pub pixel_y: Option<u16>,
}

impl MouseEvent {
    #[doc = " Create a new MouseEvent with all fields."]
    pub fn new(
        kind: MouseKind,
        x: u32,
        y: u32,
        modifiers: KeyModifiers,
        pixel_x: Option<u16>,
        pixel_y: Option<u16>,
    ) -> Self {
        Self {
            kind,
            x,
            y,
            modifiers,
            pixel_x,
            pixel_y,
        }
    }

    #[doc = " Returns true if this is a scroll event."]
    pub fn is_scroll(&self) -> bool {
        matches!(
            self.kind,
            MouseKind::ScrollUp
                | MouseKind::ScrollDown
                | MouseKind::ScrollLeft
                | MouseKind::ScrollRight
        )
    }
}

#[doc = " The type of mouse event."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MouseKind {
    #[doc = " A mouse button was pressed."]
    Down(MouseButton),
    #[doc = " A mouse button was released."]
    Up(MouseButton),
    #[doc = " The mouse was moved while a button was held."]
    Drag(MouseButton),
    #[doc = " The scroll wheel was rotated upward."]
    ScrollUp,
    #[doc = " The scroll wheel was rotated downward."]
    ScrollDown,
    #[doc = " The scroll wheel was rotated leftward (horizontal scroll)."]
    ScrollLeft,
    #[doc = " The scroll wheel was rotated rightward (horizontal scroll)."]
    ScrollRight,
    #[doc = " The mouse was moved without any button held."]
    Moved,
}

#[doc = " Mouse button identifier."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    #[doc = " Primary (left) mouse button."]
    Left,
    #[doc = " Secondary (right) mouse button."]
    Right,
    #[doc = " Middle mouse button (scroll wheel click)."]
    Middle,
}

#[cfg(feature = "crossterm")]
fn convert_modifiers(modifiers: crossterm_event::KeyModifiers) -> KeyModifiers {
    let mut out = KeyModifiers::NONE;
    if modifiers.contains(crossterm_event::KeyModifiers::SHIFT) {
        out.0 |= KeyModifiers::SHIFT.0;
    }
    if modifiers.contains(crossterm_event::KeyModifiers::CONTROL) {
        out.0 |= KeyModifiers::CONTROL.0;
    }
    if modifiers.contains(crossterm_event::KeyModifiers::ALT) {
        out.0 |= KeyModifiers::ALT.0;
    }
    if modifiers.contains(crossterm_event::KeyModifiers::SUPER) {
        out.0 |= KeyModifiers::SUPER.0;
    }
    if modifiers.contains(crossterm_event::KeyModifiers::HYPER) {
        out.0 |= KeyModifiers::HYPER.0;
    }
    if modifiers.contains(crossterm_event::KeyModifiers::META) {
        out.0 |= KeyModifiers::META.0;
    }
    out
}

#[cfg(feature = "crossterm")]
fn convert_modifier_key(mk: crossterm_event::ModifierKeyCode) -> ModifierKey {
    use crossterm_event::ModifierKeyCode as C;
    match mk {
        C::LeftShift => ModifierKey::LeftShift,
        C::LeftControl => ModifierKey::LeftCtrl,
        C::LeftAlt => ModifierKey::LeftAlt,
        C::LeftSuper => ModifierKey::LeftSuper,
        C::RightShift => ModifierKey::RightShift,
        C::RightControl => ModifierKey::RightCtrl,
        C::RightAlt => ModifierKey::RightAlt,
        C::RightSuper => ModifierKey::RightSuper,
        C::LeftHyper => ModifierKey::LeftHyper,
        C::LeftMeta => ModifierKey::LeftMeta,
        C::RightHyper => ModifierKey::RightHyper,
        C::RightMeta => ModifierKey::RightMeta,
        C::IsoLevel3Shift => ModifierKey::IsoLevel3Shift,
        C::IsoLevel5Shift => ModifierKey::IsoLevel5Shift,
    }
}

#[cfg(feature = "crossterm")]
fn convert_button(button: crossterm_event::MouseButton) -> MouseButton {
    match button {
        crossterm_event::MouseButton::Left => MouseButton::Left,
        crossterm_event::MouseButton::Right => MouseButton::Right,
        crossterm_event::MouseButton::Middle => MouseButton::Middle,
    }
}

#[doc = " Convert a raw crossterm event into SLT's lightweight [`Event`]."]
#[cfg(feature = "crossterm")]
pub fn from_crossterm(raw: crossterm_event::Event) -> Option<Event> {
    match raw {
        crossterm_event::Event::Key(k) => {
            let code = match k.code {
                crossterm_event::KeyCode::Char(c) => KeyCode::Char(c),
                crossterm_event::KeyCode::Enter => KeyCode::Enter,
                crossterm_event::KeyCode::Backspace => KeyCode::Backspace,
                crossterm_event::KeyCode::Tab => KeyCode::Tab,
                crossterm_event::KeyCode::BackTab => KeyCode::BackTab,
                crossterm_event::KeyCode::Esc => KeyCode::Esc,
                crossterm_event::KeyCode::Up => KeyCode::Up,
                crossterm_event::KeyCode::Down => KeyCode::Down,
                crossterm_event::KeyCode::Left => KeyCode::Left,
                crossterm_event::KeyCode::Right => KeyCode::Right,
                crossterm_event::KeyCode::Home => KeyCode::Home,
                crossterm_event::KeyCode::End => KeyCode::End,
                crossterm_event::KeyCode::PageUp => KeyCode::PageUp,
                crossterm_event::KeyCode::PageDown => KeyCode::PageDown,
                crossterm_event::KeyCode::Delete => KeyCode::Delete,
                crossterm_event::KeyCode::Insert => KeyCode::Insert,
                crossterm_event::KeyCode::Null => KeyCode::Null,
                crossterm_event::KeyCode::CapsLock => KeyCode::CapsLock,
                crossterm_event::KeyCode::ScrollLock => KeyCode::ScrollLock,
                crossterm_event::KeyCode::NumLock => KeyCode::NumLock,
                crossterm_event::KeyCode::PrintScreen => KeyCode::PrintScreen,
                crossterm_event::KeyCode::Pause => KeyCode::Pause,
                crossterm_event::KeyCode::Menu => KeyCode::Menu,
                crossterm_event::KeyCode::KeypadBegin => KeyCode::KeypadBegin,
                crossterm_event::KeyCode::F(n) => KeyCode::F(n),
                crossterm_event::KeyCode::Modifier(mk) => {
                    KeyCode::Modifier(convert_modifier_key(mk))
                }
                _ => return None,
            };
            let modifiers = convert_modifiers(k.modifiers);
            let kind = match k.kind {
                crossterm_event::KeyEventKind::Press => KeyEventKind::Press,
                crossterm_event::KeyEventKind::Repeat => KeyEventKind::Repeat,
                crossterm_event::KeyEventKind::Release => KeyEventKind::Release,
            };
            Some(Event::Key(KeyEvent {
                code,
                modifiers,
                kind,
            }))
        }
        crossterm_event::Event::Mouse(m) => {
            let kind = match m.kind {
                crossterm_event::MouseEventKind::Down(btn) => MouseKind::Down(convert_button(btn)),
                crossterm_event::MouseEventKind::Up(btn) => MouseKind::Up(convert_button(btn)),
                crossterm_event::MouseEventKind::Drag(btn) => MouseKind::Drag(convert_button(btn)),
                crossterm_event::MouseEventKind::Moved => MouseKind::Moved,
                crossterm_event::MouseEventKind::ScrollUp => MouseKind::ScrollUp,
                crossterm_event::MouseEventKind::ScrollDown => MouseKind::ScrollDown,
                crossterm_event::MouseEventKind::ScrollLeft => MouseKind::ScrollLeft,
                crossterm_event::MouseEventKind::ScrollRight => MouseKind::ScrollRight,
            };

            Some(Event::Mouse(MouseEvent {
                kind,
                x: m.column as u32,
                y: m.row as u32,
                modifiers: convert_modifiers(m.modifiers),
                pixel_x: None,
                pixel_y: None,
            }))
        }
        crossterm_event::Event::Resize(cols, rows) => Some(Event::Resize(cols as u32, rows as u32)),
        crossterm_event::Event::Paste(mut s) => {
            const MAX_PASTE_BYTES: usize = 1 << 20;
            if s.len() > MAX_PASTE_BYTES {
                let mut end = MAX_PASTE_BYTES;
                while end > 0 && !s.is_char_boundary(end) {
                    end -= 1;
                }
                s.truncate(end);
                s.push('…');
            }
            Some(Event::Paste(s))
        }
        crossterm_event::Event::FocusGained => Some(Event::FocusGained),
        crossterm_event::Event::FocusLost => Some(Event::FocusLost),
    }
}

#[cfg(test)]
mod event_constructor_tests {
    use super::*;

    #[cfg(feature = "crossterm")]
    #[test]
    fn issue_278_backend_and_conversion_are_public() {
        fn _accepts_terminal(_t: Option<crate::Terminal>) {}
        fn _accepts_inline(_t: Option<crate::InlineTerminal>) {}
        let _convert: fn(crate::crossterm::event::Event) -> Option<Event> =
            crate::event::from_crossterm;
    }

    #[test]
    fn test_key_char() {
        let e = Event::key_char('q');
        if let Event::Key(k) = e {
            assert!(matches!(k.code, KeyCode::Char('q')));
            assert_eq!(k.modifiers, KeyModifiers::NONE);
            assert!(matches!(k.kind, KeyEventKind::Press));
        } else {
            panic!("Expected Key event");
        }
    }

    #[test]
    fn test_key() {
        let e = Event::key(KeyCode::Enter);
        if let Event::Key(k) = e {
            assert!(matches!(k.code, KeyCode::Enter));
            assert_eq!(k.modifiers, KeyModifiers::NONE);
            assert!(matches!(k.kind, KeyEventKind::Press));
        } else {
            panic!("Expected Key event");
        }
    }

    #[test]
    fn test_key_ctrl() {
        let e = Event::key_ctrl('s');
        if let Event::Key(k) = e {
            assert!(matches!(k.code, KeyCode::Char('s')));
            assert_eq!(k.modifiers, KeyModifiers::CONTROL);
            assert!(matches!(k.kind, KeyEventKind::Press));
        } else {
            panic!("Expected Key event");
        }
    }

    #[test]
    fn test_key_mod() {
        let modifiers = KeyModifiers(KeyModifiers::SHIFT.0 | KeyModifiers::ALT.0);
        let e = Event::key_mod(KeyCode::Tab, modifiers);
        if let Event::Key(k) = e {
            assert!(matches!(k.code, KeyCode::Tab));
            assert_eq!(k.modifiers, modifiers);
            assert!(matches!(k.kind, KeyEventKind::Press));
        } else {
            panic!("Expected Key event");
        }
    }

    #[test]
    fn test_resize() {
        let e = Event::resize(80, 24);
        assert!(matches!(e, Event::Resize(80, 24)));
    }

    #[test]
    fn test_mouse_click() {
        let e = Event::mouse_click(10, 5);
        if let Event::Mouse(m) = e {
            assert!(matches!(m.kind, MouseKind::Down(MouseButton::Left)));
            assert_eq!(m.x, 10);
            assert_eq!(m.y, 5);
            assert_eq!(m.modifiers, KeyModifiers::NONE);
        } else {
            panic!("Expected Mouse event");
        }
    }

    #[test]
    fn test_mouse_move() {
        let e = Event::mouse_move(10, 5);
        if let Event::Mouse(m) = e {
            assert!(matches!(m.kind, MouseKind::Moved));
            assert_eq!(m.x, 10);
            assert_eq!(m.y, 5);
            assert_eq!(m.modifiers, KeyModifiers::NONE);
        } else {
            panic!("Expected Mouse event");
        }
    }

    #[test]
    fn test_paste() {
        let e = Event::paste("hello");
        assert!(matches!(e, Event::Paste(s) if s == "hello"));
    }
}

#[cfg(all(test, feature = "crossterm"))]
mod crossterm_conversion_tests {
    use super::*;
    use crossterm_event::{
        Event as CtEvent, KeyCode as CtKeyCode, KeyEvent as CtKeyEvent,
        KeyEventKind as CtKeyEventKind, KeyEventState, KeyModifiers as CtKeyModifiers,
        ModifierKeyCode,
    };

    fn ct_modifier_event(mk: ModifierKeyCode, kind: CtKeyEventKind) -> CtEvent {
        CtEvent::Key(CtKeyEvent {
            code: CtKeyCode::Modifier(mk),
            modifiers: CtKeyModifiers::NONE,
            kind,
            state: KeyEventState::NONE,
        })
    }

    #[test]
    fn from_crossterm_maps_modifier_key() {
        let raw = ct_modifier_event(ModifierKeyCode::LeftControl, CtKeyEventKind::Press);
        let converted = from_crossterm(raw);
        match converted {
            Some(Event::Key(k)) => {
                assert_eq!(k.code, KeyCode::Modifier(ModifierKey::LeftCtrl));
                assert!(matches!(k.kind, KeyEventKind::Press));
            }
            other => panic!("expected modifier key event, got {other:?}"),
        }
    }

    #[test]
    fn from_crossterm_modifier_release() {
        let raw = ct_modifier_event(ModifierKeyCode::LeftControl, CtKeyEventKind::Release);
        let converted = from_crossterm(raw);
        match converted {
            Some(Event::Key(k)) => {
                assert_eq!(k.code, KeyCode::Modifier(ModifierKey::LeftCtrl));
                assert!(matches!(k.kind, KeyEventKind::Release));
            }
            other => panic!("expected modifier release event, got {other:?}"),
        }
    }

    #[test]
    fn from_crossterm_modifier_key_exhaustive() {
        let cases: [(ModifierKeyCode, ModifierKey); 14] = [
            (ModifierKeyCode::LeftShift, ModifierKey::LeftShift),
            (ModifierKeyCode::LeftControl, ModifierKey::LeftCtrl),
            (ModifierKeyCode::LeftAlt, ModifierKey::LeftAlt),
            (ModifierKeyCode::LeftSuper, ModifierKey::LeftSuper),
            (ModifierKeyCode::RightShift, ModifierKey::RightShift),
            (ModifierKeyCode::RightControl, ModifierKey::RightCtrl),
            (ModifierKeyCode::RightAlt, ModifierKey::RightAlt),
            (ModifierKeyCode::RightSuper, ModifierKey::RightSuper),
            (ModifierKeyCode::LeftHyper, ModifierKey::LeftHyper),
            (ModifierKeyCode::LeftMeta, ModifierKey::LeftMeta),
            (ModifierKeyCode::RightHyper, ModifierKey::RightHyper),
            (ModifierKeyCode::RightMeta, ModifierKey::RightMeta),
            (ModifierKeyCode::IsoLevel3Shift, ModifierKey::IsoLevel3Shift),
            (ModifierKeyCode::IsoLevel5Shift, ModifierKey::IsoLevel5Shift),
        ];
        for (ct, expected) in cases {
            let raw = ct_modifier_event(ct, CtKeyEventKind::Press);
            match from_crossterm(raw) {
                Some(Event::Key(k)) => {
                    assert_eq!(k.code, KeyCode::Modifier(expected), "mismatch for {ct:?}")
                }
                other => panic!("expected modifier event for {ct:?}, got {other:?}"),
            }
        }
    }
}
