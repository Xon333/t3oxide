use super::*;

#[doc = " State for a dropdown select widget."]
#[derive(Debug, Clone, Default)]
pub struct SelectState {
    items: Vec<String>,
    #[doc = " Selected option, as a data index into [`items`](SelectState::items)."]
    #[doc = " The type-to-filter query only narrows the open dropdown; it never"]
    #[doc = " changes what this index refers to."]
    pub selected: usize,
    #[doc = " Whether the dropdown list is currently open."]
    pub open: bool,
    #[doc = " Placeholder text shown when `items` is empty."]
    pub placeholder: String,
    cursor: usize,
    #[doc = " Type-to-filter query, active only while the dropdown is open. Reset on"]
    #[doc = " open/close and on selection. Printable keys append; Backspace pops."]
    #[doc = " Public so callers can pre-fill or inspect the live query."]
    pub filter: String,
    pub(crate) dropdown_drawn: bool,
}

impl SelectState {
    #[doc = " Create select state with the provided options."]
    pub fn new(items: Vec<impl Into<String>>) -> Self {
        Self {
            items: items.into_iter().map(Into::into).collect(),
            selected: 0,
            open: false,
            placeholder: String::new(),
            cursor: 0,
            filter: String::new(),
            dropdown_drawn: false,
        }
    }

    #[doc = " Return all selectable option labels."]
    pub fn items(&self) -> &[String] {
        &self.items
    }

    #[doc = " Return the number of options."]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    #[doc = " Return whether there are no options."]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    #[doc = " Replace all options and clamp selection state immediately."]
    pub fn set_items(&mut self, items: Vec<impl Into<String>>) {
        self.items = items.into_iter().map(Into::into).collect();
        self.selected = self.selected.min(self.items.len().saturating_sub(1));
        self.cursor = self.cursor.min(self.items.len().saturating_sub(1));
        if self.items.is_empty() {
            self.selected = 0;
            self.cursor = 0;
            self.open = false;
        }
    }

    pub(crate) fn filtered_indices(&self) -> Vec<usize> {
        if self.filter.is_empty() {
            return (0..self.items.len()).collect();
        }
        (0..self.items.len())
            .filter(|&i| {
                crate::widgets::CommandPaletteState::fuzzy_score(&self.filter, &self.items[i])
                    .is_some()
            })
            .collect()
    }

    #[doc = " Set placeholder text shown when no item can be displayed."]
    #[must_use]
    pub fn placeholder(mut self, p: impl Into<String>) -> Self {
        self.placeholder = p.into();
        self
    }

    #[doc = " Returns the currently selected item label, or `None` if empty."]
    pub fn selected_item(&self) -> Option<&str> {
        self.items.get(self.selected).map(String::as_str)
    }

    pub(crate) fn cursor(&self) -> usize {
        self.cursor
    }

    pub(crate) fn set_cursor(&mut self, c: usize) {
        self.cursor = c;
    }
}

#[doc = " State for a radio button group."]
#[derive(Debug, Clone, Default)]
pub struct RadioState {
    #[doc = " Radio option labels."]
    pub items: Vec<String>,
    #[doc = " Selected option, as an index into [`items`](RadioState::items)."]
    pub selected: usize,
}

impl RadioState {
    #[doc = " Create radio state with the provided options."]
    pub fn new(items: Vec<impl Into<String>>) -> Self {
        Self {
            items: items.into_iter().map(Into::into).collect(),
            selected: 0,
        }
    }

    #[doc = " Returns the currently selected option label, or `None` if empty."]
    pub fn selected_item(&self) -> Option<&str> {
        self.items.get(self.selected).map(String::as_str)
    }
}

#[doc = " State for a multi-select list."]
#[derive(Debug, Clone)]
pub struct MultiSelectState {
    items: Vec<String>,
    #[doc = " Focused option index used for keyboard navigation."]
    pub cursor: usize,
    #[doc = " Set of selected option indices."]
    pub selected: HashSet<usize>,
}

impl MultiSelectState {
    #[doc = " Create multi-select state with the provided options."]
    pub fn new(items: Vec<impl Into<String>>) -> Self {
        Self {
            items: items.into_iter().map(Into::into).collect(),
            cursor: 0,
            selected: HashSet::new(),
        }
    }

    #[doc = " Return all option labels."]
    pub fn items(&self) -> &[String] {
        &self.items
    }

    #[doc = " Return the number of options."]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    #[doc = " Return whether there are no options."]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    #[doc = " Replace all options and prune stale selected indices."]
    pub fn set_items(&mut self, items: Vec<impl Into<String>>) {
        self.items = items.into_iter().map(Into::into).collect();
        self.selected.retain(|index| *index < self.items.len());
        self.cursor = self.cursor.min(self.items.len().saturating_sub(1));
        if self.items.is_empty() {
            self.cursor = 0;
        }
    }

    #[doc = " Return selected item labels in ascending index order."]
    pub fn selected_items(&self) -> Vec<&str> {
        let mut indices: Vec<usize> = self.selected.iter().copied().collect();
        indices.sort();
        indices
            .iter()
            .filter_map(|&i| self.items.get(i).map(String::as_str))
            .collect()
    }

    #[doc = " Toggle selection state for `index`."]
    pub fn toggle(&mut self, index: usize) {
        if index >= self.items.len() {
            return;
        }
        if self.selected.contains(&index) {
            self.selected.remove(&index);
        } else {
            self.selected.insert(index);
        }
    }
}

#[doc = " State for a tab navigation widget."]
#[derive(Debug, Clone, Default)]
pub struct TabsState {
    #[doc = " The tab labels displayed in the bar."]
    pub labels: Vec<String>,
    #[doc = " Index of the currently active tab."]
    pub selected: usize,
}

impl TabsState {
    #[doc = " Create tabs with the given labels. The first tab is active initially."]
    pub fn new(labels: Vec<impl Into<String>>) -> Self {
        Self {
            labels: labels.into_iter().map(Into::into).collect(),
            selected: 0,
        }
    }

    #[doc = " Get the currently selected tab label, or `None` if there are no tabs."]
    pub fn selected_label(&self) -> Option<&str> {
        self.labels.get(self.selected).map(String::as_str)
    }
}

#[doc = " Visual variant for buttons."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ButtonVariant {
    #[doc = " Standard button style."]
    #[default]
    Default,
    #[doc = " Filled button with primary background color."]
    Primary,
    #[doc = " Filled button with error/danger background color."]
    Danger,
    #[doc = " Bordered button without background fill."]
    Outline,
}

#[doc = " Interaction mode of a [`ColorPickerState`]."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PickerMode {
    #[doc = " Navigate the 2D swatch grid with the arrow keys / `hjkl`."]
    #[default]
    Palette,
    #[doc = " Enter a `#RRGGBB` or `#RGB` hex string in the embedded text field."]
    Hex,
}

#[doc = " State for an interactive color picker over the [`Color`](crate::Color) model."]
#[derive(Debug, Clone)]
pub struct ColorPickerState {
    #[doc = " Swatch colors laid out row-major."]
    pub colors: Vec<crate::Color>,
    #[doc = " Number of swatches per row (minimum 1, default 8)."]
    pub columns: usize,
    #[doc = " Flat index of the selected swatch into [`colors`](Self::colors)."]
    pub selected: usize,
    #[doc = " Whether the picker is in palette-grid or hex-entry mode."]
    pub mode: PickerMode,
    #[doc = " Backing text field used in [`PickerMode::Hex`]."]
    pub hex_input: TextInputState,
}

impl ColorPickerState {
    #[doc = " Create a picker over the given swatches with the first one selected."]
    pub fn new(colors: Vec<crate::Color>) -> Self {
        Self {
            colors,
            columns: 8,
            selected: 0,
            mode: PickerMode::Palette,
            hex_input: TextInputState::with_placeholder("#RRGGBB"),
        }
    }

    #[doc = " Build a picker from the Tailwind `c500` shades in"]
    #[doc = " [`crate::palette::tailwind`]."]
    pub fn tailwind() -> Self {
        use crate::palette::tailwind;
        let colors = vec![
            tailwind::SLATE.c500,
            tailwind::GRAY.c500,
            tailwind::ZINC.c500,
            tailwind::NEUTRAL.c500,
            tailwind::STONE.c500,
            tailwind::RED.c500,
            tailwind::ORANGE.c500,
            tailwind::AMBER.c500,
            tailwind::YELLOW.c500,
            tailwind::LIME.c500,
            tailwind::GREEN.c500,
            tailwind::EMERALD.c500,
            tailwind::TEAL.c500,
            tailwind::CYAN.c500,
            tailwind::SKY.c500,
            tailwind::BLUE.c500,
            tailwind::INDIGO.c500,
            tailwind::VIOLET.c500,
            tailwind::PURPLE.c500,
            tailwind::FUCHSIA.c500,
            tailwind::PINK.c500,
            tailwind::ROSE.c500,
        ];
        Self::new(colors)
    }

    #[doc = " Set the number of swatches per row (clamped to at least 1)."]
    #[must_use]
    pub fn columns(mut self, n: usize) -> Self {
        self.columns = n.max(1);
        self
    }

    #[doc = " Return the currently selected color."]
    pub fn selected(&self) -> crate::Color {
        if self.mode == PickerMode::Hex
            && let Some(c) = parse_hex_color(&self.hex_input.value)
        {
            return c;
        }
        self.colors
            .get(self.selected)
            .copied()
            .unwrap_or(crate::Color::Reset)
    }
}

pub(crate) fn parse_hex_color(input: &str) -> Option<crate::Color> {
    crate::Color::from_hex(input.trim())
}

pub(crate) fn color_hex_label(color: crate::Color) -> Option<String> {
    match color {
        crate::Color::Rgb(r, g, b) => Some(format!("#{r:02X}{g:02X}{b:02X}")),
        _ => None,
    }
}
