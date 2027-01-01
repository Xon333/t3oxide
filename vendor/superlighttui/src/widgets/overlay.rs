use crate::context::{Placement, Response};
use crate::rect::Rect;

#[doc = " One entry of a [`MenuState`] or [`MenuBarState`] menu."]
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct MenuItem {
    #[doc = " Identifier returned when the entry is activated."]
    pub id: String,
    #[doc = " Visible label."]
    pub label: String,
    #[doc = " Optional shortcut hint rendered right-aligned (display only)."]
    pub shortcut: Option<String>,
    #[doc = " Disabled entries are dimmed, skipped by the keyboard and ignore clicks."]
    pub disabled: bool,
    #[doc = " Entries of the nested menu this entry opens; empty for actions."]
    pub children: Vec<MenuItem>,
    separator: bool,
}

impl MenuItem {
    #[doc = " An action entry returning `id` when activated."]
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            shortcut: None,
            disabled: false,
            children: Vec::new(),
            separator: false,
        }
    }

    #[doc = " A horizontal separator line. Never focusable or clickable."]
    pub fn separator() -> Self {
        Self {
            separator: true,
            ..Self::new("", "")
        }
    }

    #[doc = " An entry that opens `children` as a nested menu (Right / Enter / click)."]
    pub fn submenu(
        id: impl Into<String>,
        label: impl Into<String>,
        children: Vec<MenuItem>,
    ) -> Self {
        Self {
            children,
            ..Self::new(id, label)
        }
    }

    #[doc = " Show a shortcut hint such as `\"Ctrl+S\"` on the right of the entry."]
    #[must_use]
    pub fn shortcut(mut self, hint: impl Into<String>) -> Self {
        self.shortcut = Some(hint.into());
        self
    }

    #[doc = " Disable or enable the entry."]
    #[must_use]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    #[doc = " Whether this entry is a separator line."]
    pub fn is_separator(&self) -> bool {
        self.separator
    }

    #[doc = " Whether this entry opens a nested menu."]
    pub fn has_submenu(&self) -> bool {
        !self.children.is_empty()
    }

    pub(crate) fn selectable(&self) -> bool {
        !self.separator && !self.disabled
    }
}

pub(crate) fn step_selectable(
    items: &[MenuItem],
    from: usize,
    forward: bool,
    include_from: bool,
) -> Option<usize> {
    let len = items.len();
    if len == 0 {
        return None;
    }
    let start = from.min(len - 1);
    for step in 0..len {
        let offset = if include_from { step } else { step + 1 };
        let index = if forward {
            (start + offset) % len
        } else {
            (start + len - offset % len) % len
        };
        if items[index].selectable() {
            return Some(index);
        }
    }
    None
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct MenuCursor {
    #[doc = " Highlighted entry per open level: `path[0]` in the root menu,"]
    #[doc = " `path[1]` in the submenu opened from `path[0]`, and so on. Empty"]
    #[doc = " while closed."]
    pub path: Vec<usize>,
}

impl MenuCursor {
    pub(crate) fn open(&mut self, items: &[MenuItem]) {
        self.path.clear();
        self.path
            .push(step_selectable(items, 0, true, true).unwrap_or(0));
    }

    pub(crate) fn close(&mut self) {
        self.path.clear();
    }

    pub(crate) fn is_open(&self) -> bool {
        !self.path.is_empty()
    }
}

pub(crate) fn level_items<'a>(
    items: &'a [MenuItem],
    path: &[usize],
    level: usize,
) -> &'a [MenuItem] {
    let mut current = items;
    for &index in path.iter().take(level) {
        match current.get(index) {
            Some(item) => current = &item.children,
            None => return &[],
        }
    }
    current
}

#[doc = " State for a right-click / keyboard context menu"]
#[doc = " ([`Context::context_menu`](crate::Context::context_menu))."]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MenuState {
    #[doc = " Menu entries. Edit freely while the menu is closed."]
    pub items: Vec<MenuItem>,
    pub(crate) cursor: MenuCursor,
    pub(crate) anchor: Rect,
    pub(crate) placement: Placement,
    pub(crate) drawn_tick: Option<u64>,
}

impl MenuState {
    #[doc = " Create a closed menu with `items`."]
    pub fn new(items: Vec<MenuItem>) -> Self {
        Self {
            items,
            ..Self::default()
        }
    }

    #[doc = " Whether the menu is open."]
    pub fn is_open(&self) -> bool {
        self.cursor.is_open()
    }

    #[doc = " Open the menu programmatically with its top-left corner below `anchor`"]
    #[doc = " (flipping above / clamping at the screen edges). A zero-size anchor at"]
    #[doc = " `(x, y)` opens the menu at that cell, as a right click does."]
    pub fn open_at(&mut self, anchor: Rect) {
        self.anchor = anchor;
        self.placement = Placement::Below;
        self.drawn_tick = None;
        self.cursor.open(&self.items);
    }

    #[doc = " Close the menu (and any open submenu)."]
    pub fn close(&mut self) {
        self.cursor.close();
        self.drawn_tick = None;
    }

    #[doc = " Index of the highlighted entry in the innermost open menu level."]
    pub fn cursor(&self) -> Option<usize> {
        self.cursor.path.last().copied()
    }
}

#[doc = " State for an application menu bar ([`Context::menu_bar`](crate::Context::menu_bar))."]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MenuBarState {
    #[doc = " `(title, entries)` per menu, in display order."]
    pub menus: Vec<(String, Vec<MenuItem>)>,
    pub(crate) active: bool,
    pub(crate) selected: usize,
    pub(crate) cursor: MenuCursor,
}

impl MenuBarState {
    #[doc = " Create an inactive menu bar from `(title, entries)` pairs."]
    pub fn new<S: Into<String>>(menus: impl IntoIterator<Item = (S, Vec<MenuItem>)>) -> Self {
        Self {
            menus: menus
                .into_iter()
                .map(|(title, items)| (title.into(), items))
                .collect(),
            ..Self::default()
        }
    }

    #[doc = " Menu titles in display order."]
    pub fn titles(&self) -> impl Iterator<Item = &str> {
        self.menus.iter().map(|(title, _)| title.as_str())
    }

    #[doc = " Whether the bar holds the keyboard (after `F10`, `Alt+letter` or a"]
    #[doc = " click on a title)."]
    pub fn is_active(&self) -> bool {
        self.active
    }

    #[doc = " Whether a dropdown is open."]
    pub fn is_open(&self) -> bool {
        self.active && self.cursor.is_open()
    }

    #[doc = " Index of the selected (highlighted) title."]
    pub fn selected(&self) -> usize {
        self.selected
    }

    #[doc = " Deactivate the bar and close any dropdown."]
    pub fn close(&mut self) {
        self.active = false;
        self.cursor.close();
    }
}

#[doc = " Response of [`Context::popover`](crate::Context::popover)."]
#[derive(Debug, Clone, Default)]
#[must_use = "PopoverResponse reports `dismissed`; close the popover when it is set"]
pub struct PopoverResponse {
    #[doc = " Response of the floating panel."]
    pub response: Response,
    #[doc = " Side the panel was placed on after flipping."]
    pub placement: Placement,
    #[doc = " `Esc` was pressed, or a press landed outside the panel and anchor."]
    pub dismissed: bool,
}

impl std::ops::Deref for PopoverResponse {
    type Target = Response;

    fn deref(&self) -> &Response {
        &self.response
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items() -> Vec<MenuItem> {
        vec![
            MenuItem::new("a", "A").disabled(true),
            MenuItem::new("b", "B"),
            MenuItem::separator(),
            MenuItem::new("c", "C"),
        ]
    }

    #[test]
    fn step_selectable_skips_disabled_and_separators() {
        let items = items();
        assert_eq!(step_selectable(&items, 0, true, true), Some(1));
        assert_eq!(step_selectable(&items, 1, true, false), Some(3));
        assert_eq!(step_selectable(&items, 3, true, false), Some(1));
        assert_eq!(step_selectable(&items, 1, false, false), Some(3));
        assert_eq!(step_selectable(&items, 3, false, false), Some(1));
        let none = vec![
            MenuItem::separator(),
            MenuItem::new("x", "X").disabled(true),
        ];
        assert_eq!(step_selectable(&none, 0, true, true), None);
        assert_eq!(step_selectable(&[], 0, true, true), None);
    }

    #[test]
    fn level_items_follows_the_open_path() {
        let items = vec![MenuItem::submenu(
            "more",
            "More",
            vec![MenuItem::new("x", "X"), MenuItem::new("y", "Y")],
        )];
        assert_eq!(level_items(&items, &[0], 0).len(), 1);
        assert_eq!(level_items(&items, &[0, 1], 1).len(), 2);
        assert!(level_items(&items, &[5, 0], 1).is_empty());
    }

    #[test]
    fn menu_opens_on_first_selectable_entry() {
        let mut menu = MenuState::new(items());
        menu.open_at(Rect::new(1, 1, 0, 0));
        assert_eq!(menu.cursor(), Some(1));
        menu.close();
        assert_eq!(menu.cursor(), None);
    }
}
