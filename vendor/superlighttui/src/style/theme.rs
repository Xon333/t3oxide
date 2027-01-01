use super::*;

#[doc = " Spacing scale for consistent padding, margin, and gap values."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Spacing {
    #[doc = " Base unit in terminal cells. Defaults to 1."]
    pub base: u32,
}

impl Spacing {
    #[doc = " Create a spacing scale with the given base unit."]
    pub const fn new(base: u32) -> Self {
        Self { base }
    }

    #[doc = " Zero spacing."]
    pub const fn none(&self) -> u32 {
        0
    }

    #[doc = " Extra-small spacing (1× base)."]
    pub const fn xs(&self) -> u32 {
        self.base
    }

    #[doc = " Small spacing (2× base)."]
    pub const fn sm(&self) -> u32 {
        self.base * 2
    }

    #[doc = " Medium spacing (3× base)."]
    pub const fn md(&self) -> u32 {
        self.base * 3
    }

    #[doc = " Large spacing (4× base)."]
    pub const fn lg(&self) -> u32 {
        self.base * 4
    }

    #[doc = " Extra-large spacing (6× base)."]
    pub const fn xl(&self) -> u32 {
        self.base * 6
    }

    #[doc = " Double extra-large spacing (8× base)."]
    pub const fn xxl(&self) -> u32 {
        self.base * 8
    }
}

impl Default for Spacing {
    fn default() -> Self {
        Self { base: 1 }
    }
}

#[doc = " Semantic color token that resolves against the active [`Theme`]."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ThemeColor {
    #[doc = " Primary accent color."]
    Primary,
    #[doc = " Secondary accent color."]
    Secondary,
    #[doc = " Decorative accent color."]
    Accent,
    #[doc = " Default text color."]
    Text,
    #[doc = " Dimmed text color."]
    TextDim,
    #[doc = " Border color for unfocused containers."]
    Border,
    #[doc = " Background color."]
    Bg,
    #[doc = " Success indicator color."]
    Success,
    #[doc = " Warning indicator color."]
    Warning,
    #[doc = " Error indicator color."]
    Error,
    #[doc = " Selected item background."]
    SelectedBg,
    #[doc = " Selected item foreground."]
    SelectedFg,
    #[doc = " Surface background for elevated containers."]
    Surface,
    #[doc = " Surface hover state."]
    SurfaceHover,
    #[doc = " Text color readable on surface backgrounds."]
    SurfaceText,
    #[doc = " Informational indicator (resolves to primary)."]
    Info,
    #[doc = " Hyperlink color (resolves to primary)."]
    Link,
    #[doc = " Focus ring outline color (resolves to primary)."]
    FocusRing,
    #[doc = " A literal color value, not resolved from the theme."]
    Custom(Color),
}

#[doc = " Per-token-category colors for syntax highlighting, resolved through the [`Theme`]."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SyntaxPalette {
    #[doc = " Keywords (`fn`, `let`, `if`, `return`, ...)."]
    pub keyword: Color,
    #[doc = " String and char literals."]
    pub string: Color,
    #[doc = " Numeric literals."]
    pub number: Color,
    #[doc = " Function and method names."]
    pub function: Color,
    #[doc = " Macro invocations (e.g. `println!`)."]
    pub macro_: Color,
    #[doc = " Type names, builtins, and constructors."]
    pub type_: Color,
    #[doc = " Constants, builtin constants, and attribute values."]
    pub constant: Color,
    #[doc = " Object/struct properties and fields."]
    pub property: Color,
    #[doc = " Markup tags and tag-like builtin variables."]
    pub tag: Color,
}

impl SyntaxPalette {
    #[doc = " One Dark (Atom) palette — the historical default used by"]
    #[doc = " [`Theme::dark`] and [`Theme::one_dark`]."]
    pub const fn one_dark() -> Self {
        Self {
            keyword: Color::Rgb(198, 120, 221),
            string: Color::Rgb(152, 195, 121),
            number: Color::Rgb(209, 154, 102),
            function: Color::Rgb(97, 175, 239),
            macro_: Color::Rgb(86, 182, 194),
            type_: Color::Rgb(229, 192, 123),
            constant: Color::Rgb(209, 154, 102),
            property: Color::Rgb(97, 175, 239),
            tag: Color::Rgb(224, 108, 117),
        }
    }

    #[doc = " One Light palette — the historical light-variant default used by"]
    #[doc = " [`Theme::light`] and [`Theme::solarized_light`]."]
    pub const fn one_light() -> Self {
        Self {
            keyword: Color::Rgb(166, 38, 164),
            string: Color::Rgb(80, 161, 79),
            number: Color::Rgb(152, 104, 1),
            function: Color::Rgb(64, 120, 242),
            macro_: Color::Rgb(1, 132, 188),
            type_: Color::Rgb(152, 104, 1),
            constant: Color::Rgb(152, 104, 1),
            property: Color::Rgb(64, 120, 242),
            tag: Color::Rgb(166, 38, 164),
        }
    }

    #[doc = " Dracula palette."]
    pub const fn dracula() -> Self {
        Self {
            keyword: Color::Rgb(255, 121, 198),
            string: Color::Rgb(241, 250, 140),
            number: Color::Rgb(189, 147, 249),
            function: Color::Rgb(80, 250, 123),
            macro_: Color::Rgb(139, 233, 253),
            type_: Color::Rgb(139, 233, 253),
            constant: Color::Rgb(189, 147, 249),
            property: Color::Rgb(102, 217, 239),
            tag: Color::Rgb(255, 121, 198),
        }
    }

    #[doc = " Catppuccin Mocha palette."]
    pub const fn catppuccin() -> Self {
        Self {
            keyword: Color::Rgb(203, 166, 247),
            string: Color::Rgb(166, 227, 161),
            number: Color::Rgb(250, 179, 135),
            function: Color::Rgb(137, 180, 250),
            macro_: Color::Rgb(245, 194, 231),
            type_: Color::Rgb(249, 226, 175),
            constant: Color::Rgb(250, 179, 135),
            property: Color::Rgb(137, 220, 235),
            tag: Color::Rgb(243, 139, 168),
        }
    }

    #[doc = " Nord palette."]
    pub const fn nord() -> Self {
        Self {
            keyword: Color::Rgb(180, 142, 173),
            string: Color::Rgb(163, 190, 140),
            number: Color::Rgb(180, 142, 173),
            function: Color::Rgb(136, 192, 208),
            macro_: Color::Rgb(143, 188, 187),
            type_: Color::Rgb(143, 188, 187),
            constant: Color::Rgb(208, 135, 112),
            property: Color::Rgb(129, 161, 193),
            tag: Color::Rgb(191, 97, 106),
        }
    }

    #[doc = " Solarized Dark palette."]
    pub const fn solarized_dark() -> Self {
        Self {
            keyword: Color::Rgb(133, 153, 0),
            string: Color::Rgb(42, 161, 152),
            number: Color::Rgb(211, 54, 130),
            function: Color::Rgb(38, 139, 210),
            macro_: Color::Rgb(203, 75, 22),
            type_: Color::Rgb(181, 137, 0),
            constant: Color::Rgb(211, 54, 130),
            property: Color::Rgb(38, 139, 210),
            tag: Color::Rgb(220, 50, 47),
        }
    }

    #[doc = " Solarized Light palette."]
    pub const fn solarized_light() -> Self {
        Self {
            keyword: Color::Rgb(133, 153, 0),
            string: Color::Rgb(42, 161, 152),
            number: Color::Rgb(211, 54, 130),
            function: Color::Rgb(38, 139, 210),
            macro_: Color::Rgb(203, 75, 22),
            type_: Color::Rgb(181, 137, 0),
            constant: Color::Rgb(211, 54, 130),
            property: Color::Rgb(38, 139, 210),
            tag: Color::Rgb(220, 50, 47),
        }
    }

    #[doc = " Tokyo Night palette."]
    pub const fn tokyo_night() -> Self {
        Self {
            keyword: Color::Rgb(187, 154, 247),
            string: Color::Rgb(158, 206, 106),
            number: Color::Rgb(255, 158, 100),
            function: Color::Rgb(122, 162, 247),
            macro_: Color::Rgb(125, 207, 255),
            type_: Color::Rgb(43, 178, 187),
            constant: Color::Rgb(255, 158, 100),
            property: Color::Rgb(115, 218, 202),
            tag: Color::Rgb(247, 118, 142),
        }
    }

    #[doc = " Gruvbox Dark palette."]
    pub const fn gruvbox_dark() -> Self {
        Self {
            keyword: Color::Rgb(251, 73, 52),
            string: Color::Rgb(184, 187, 38),
            number: Color::Rgb(211, 134, 155),
            function: Color::Rgb(184, 187, 38),
            macro_: Color::Rgb(142, 192, 124),
            type_: Color::Rgb(250, 189, 47),
            constant: Color::Rgb(211, 134, 155),
            property: Color::Rgb(131, 165, 152),
            tag: Color::Rgb(251, 73, 52),
        }
    }
}

impl Default for SyntaxPalette {
    fn default() -> Self {
        Self::one_dark()
    }
}

#[doc = " A color theme that flows through all widgets automatically."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct Theme {
    #[doc = " Primary accent color, used for focused borders and highlights."]
    pub primary: Color,
    #[doc = " Secondary accent color, used for less prominent highlights."]
    pub secondary: Color,
    #[doc = " Accent color for decorative elements."]
    pub accent: Color,
    #[doc = " Default foreground text color."]
    pub text: Color,
    #[doc = " Dimmed text color for secondary labels and hints."]
    pub text_dim: Color,
    #[doc = " Border color for unfocused containers."]
    pub border: Color,
    #[doc = " Background color. Typically [`Color::Reset`] to inherit the terminal background."]
    pub bg: Color,
    #[doc = " Color for success states (e.g., toast notifications)."]
    pub success: Color,
    #[doc = " Color for warning states."]
    pub warning: Color,
    #[doc = " Color for error states."]
    pub error: Color,
    #[doc = " Background color for selected list/table rows."]
    pub selected_bg: Color,
    #[doc = " Foreground color for selected list/table rows."]
    pub selected_fg: Color,
    #[doc = " Background for selected text inside `text_input` / `textarea`"]
    #[doc = " (issue #465). `None` (the default for every preset) uses"]
    #[doc = " [`selected_bg`](Self::selected_bg) with"]
    #[doc = " [`selected_fg`](Self::selected_fg); see"]
    #[doc = " [`text_selection_style`](Self::text_selection_style)."]
    #[cfg_attr(feature = "serde", serde(default))]
    pub selection_bg: Option<Color>,
    #[doc = " Subtle surface color for card backgrounds and elevated containers."]
    pub surface: Color,
    #[doc = " Hover/active surface color, one step brighter than `surface`."]
    pub surface_hover: Color,
    #[doc = " Secondary text color guaranteed readable on `surface` backgrounds."]
    pub surface_text: Color,
    #[doc = " Whether this theme is a dark theme. Used to initialize dark mode in Context."]
    pub is_dark: bool,
    #[doc = " Spacing scale for consistent padding, margin, and gap values."]
    pub spacing: Spacing,
    #[doc = " Per-token-category colors used to drive syntax highlighting."]
    pub syntax: SyntaxPalette,
}

impl Theme {
    #[doc = " Resolve a [`ThemeColor`] token to a concrete [`Color`]."]
    pub fn resolve(&self, token: ThemeColor) -> Color {
        match token {
            ThemeColor::Primary => self.primary,
            ThemeColor::Secondary => self.secondary,
            ThemeColor::Accent => self.accent,
            ThemeColor::Text => self.text,
            ThemeColor::TextDim => self.text_dim,
            ThemeColor::Border => self.border,
            ThemeColor::Bg => self.bg,
            ThemeColor::Success => self.success,
            ThemeColor::Warning => self.warning,
            ThemeColor::Error => self.error,
            ThemeColor::SelectedBg => self.selected_bg,
            ThemeColor::SelectedFg => self.selected_fg,
            ThemeColor::Surface => self.surface,
            ThemeColor::SurfaceHover => self.surface_hover,
            ThemeColor::SurfaceText => self.surface_text,
            ThemeColor::Info | ThemeColor::Link | ThemeColor::FocusRing => self.primary,
            ThemeColor::Custom(c) => c,
        }
    }

    #[doc = " Return a text color with guaranteed contrast against the given background."]
    pub fn contrast_text_on(&self, bg: Color) -> Color {
        Color::contrast_fg(bg)
    }

    #[doc = " Style for selected text inside `text_input` / `textarea` (issue #465)."]
    pub fn text_selection_style(&self) -> crate::style::Style {
        match self.selection_bg {
            Some(bg) => crate::style::Style::new()
                .bg(bg)
                .fg(self.contrast_text_on(bg)),
            None => crate::style::Style::new()
                .bg(self.selected_bg)
                .fg(self.selected_fg),
        }
    }

    #[doc = " Blend a color with the theme's background at the given alpha."]
    pub fn overlay_f64(&self, color: Color, alpha: f64) -> Color {
        color.blend_f64(self.bg, alpha)
    }

    #[doc = " Create a dark theme with cyan primary and white text."]
    pub const fn dark() -> Self {
        Self {
            primary: Color::Cyan,
            secondary: Color::Blue,
            accent: Color::Magenta,
            text: Color::White,
            text_dim: Color::Indexed(245),
            border: Color::Indexed(240),
            bg: Color::Reset,
            success: Color::Green,
            warning: Color::Yellow,
            error: Color::Red,
            selected_bg: Color::Cyan,
            selected_fg: Color::Black,
            selection_bg: None,
            surface: Color::Indexed(236),
            surface_hover: Color::Indexed(238),
            surface_text: Color::Indexed(250),
            is_dark: true,
            spacing: Spacing::new(1),
            syntax: SyntaxPalette::one_dark(),
        }
    }

    #[doc = " Create a light theme with high-contrast dark text on light backgrounds."]
    pub const fn light() -> Self {
        Self {
            primary: Color::Rgb(37, 99, 235),
            secondary: Color::Rgb(14, 116, 144),
            accent: Color::Rgb(147, 51, 234),
            text: Color::Rgb(15, 23, 42),
            text_dim: Color::Rgb(100, 116, 139),
            border: Color::Rgb(203, 213, 225),
            bg: Color::Rgb(248, 250, 252),
            success: Color::Rgb(22, 163, 74),
            warning: Color::Rgb(202, 138, 4),
            error: Color::Rgb(220, 38, 38),
            selected_bg: Color::Rgb(37, 99, 235),
            selected_fg: Color::White,
            selection_bg: None,
            surface: Color::Rgb(241, 245, 249),
            surface_hover: Color::Rgb(226, 232, 240),
            surface_text: Color::Rgb(51, 65, 85),
            is_dark: false,
            spacing: Spacing::new(1),
            syntax: SyntaxPalette::one_light(),
        }
    }

    #[doc = " Create a [`ThemeBuilder`] for configuring a custom theme."]
    pub const fn builder() -> ThemeBuilder {
        ThemeBuilder {
            primary: None,
            secondary: None,
            accent: None,
            text: None,
            text_dim: None,
            border: None,
            bg: None,
            success: None,
            warning: None,
            error: None,
            selected_bg: None,
            selected_fg: None,
            selection_bg: None,
            surface: None,
            surface_hover: None,
            surface_text: None,
            is_dark: None,
            spacing: None,
            syntax: None,
        }
    }

    #[doc = " Create a [`ThemeBuilder`] pre-filled with every field from `base`."]
    pub const fn builder_from(base: Theme) -> ThemeBuilder {
        ThemeBuilder {
            primary: Some(base.primary),
            secondary: Some(base.secondary),
            accent: Some(base.accent),
            text: Some(base.text),
            text_dim: Some(base.text_dim),
            border: Some(base.border),
            bg: Some(base.bg),
            success: Some(base.success),
            warning: Some(base.warning),
            error: Some(base.error),
            selected_bg: Some(base.selected_bg),
            selected_fg: Some(base.selected_fg),
            selection_bg: base.selection_bg,
            surface: Some(base.surface),
            surface_hover: Some(base.surface_hover),
            surface_text: Some(base.surface_text),
            is_dark: Some(base.is_dark),
            spacing: Some(base.spacing),
            syntax: Some(base.syntax),
        }
    }

    #[doc = " Convenience: builder pre-filled with all [`Theme::light()`] fields."]
    pub const fn light_builder() -> ThemeBuilder {
        Self::builder_from(Self::light())
    }

    #[doc = " Dracula theme — purple primary on dark gray."]
    pub fn dracula() -> Self {
        Self {
            primary: Color::Rgb(189, 147, 249),
            secondary: Color::Rgb(139, 233, 253),
            accent: Color::Rgb(255, 121, 198),
            text: Color::Rgb(248, 248, 242),
            text_dim: Color::Rgb(98, 114, 164),
            border: Color::Rgb(68, 71, 90),
            bg: Color::Rgb(40, 42, 54),
            success: Color::Rgb(80, 250, 123),
            warning: Color::Rgb(241, 250, 140),
            error: Color::Rgb(255, 85, 85),
            selected_bg: Color::Rgb(189, 147, 249),
            selected_fg: Color::Rgb(40, 42, 54),
            selection_bg: None,
            surface: Color::Rgb(68, 71, 90),
            surface_hover: Color::Rgb(98, 100, 120),
            surface_text: Color::Rgb(191, 194, 210),
            is_dark: true,
            spacing: Spacing::new(1),
            syntax: SyntaxPalette::dracula(),
        }
    }

    #[doc = " Catppuccin Mocha theme — lavender primary on dark base."]
    pub fn catppuccin() -> Self {
        Self {
            primary: Color::Rgb(180, 190, 254),
            secondary: Color::Rgb(137, 180, 250),
            accent: Color::Rgb(245, 194, 231),
            text: Color::Rgb(205, 214, 244),
            text_dim: Color::Rgb(127, 132, 156),
            border: Color::Rgb(88, 91, 112),
            bg: Color::Rgb(30, 30, 46),
            success: Color::Rgb(166, 227, 161),
            warning: Color::Rgb(249, 226, 175),
            error: Color::Rgb(243, 139, 168),
            selected_bg: Color::Rgb(180, 190, 254),
            selected_fg: Color::Rgb(30, 30, 46),
            selection_bg: None,
            surface: Color::Rgb(49, 50, 68),
            surface_hover: Color::Rgb(69, 71, 90),
            surface_text: Color::Rgb(166, 173, 200),
            is_dark: true,
            spacing: Spacing::new(1),
            syntax: SyntaxPalette::catppuccin(),
        }
    }

    #[doc = " Nord theme — frost blue primary on polar night."]
    pub fn nord() -> Self {
        Self {
            primary: Color::Rgb(136, 192, 208),
            secondary: Color::Rgb(129, 161, 193),
            accent: Color::Rgb(180, 142, 173),
            text: Color::Rgb(236, 239, 244),
            text_dim: Color::Rgb(216, 222, 233),
            border: Color::Rgb(59, 66, 82),
            bg: Color::Rgb(46, 52, 64),
            success: Color::Rgb(163, 190, 140),
            warning: Color::Rgb(235, 203, 139),
            error: Color::Rgb(191, 97, 106),
            selected_bg: Color::Rgb(136, 192, 208),
            selected_fg: Color::Rgb(46, 52, 64),
            selection_bg: None,
            surface: Color::Rgb(59, 66, 82),
            surface_hover: Color::Rgb(67, 76, 94),
            surface_text: Color::Rgb(216, 222, 233),
            is_dark: true,
            spacing: Spacing::new(1),
            syntax: SyntaxPalette::nord(),
        }
    }

    #[doc = " Solarized Dark theme — blue primary on dark base."]
    pub fn solarized_dark() -> Self {
        Self {
            primary: Color::Rgb(38, 139, 210),
            secondary: Color::Rgb(42, 161, 152),
            accent: Color::Rgb(211, 54, 130),
            text: Color::Rgb(131, 148, 150),
            text_dim: Color::Rgb(101, 123, 131),
            border: Color::Rgb(7, 54, 66),
            bg: Color::Rgb(0, 43, 54),
            success: Color::Rgb(133, 153, 0),
            warning: Color::Rgb(181, 137, 0),
            error: Color::Rgb(220, 50, 47),
            selected_bg: Color::Rgb(38, 139, 210),
            selected_fg: Color::Rgb(253, 246, 227),
            selection_bg: None,
            surface: Color::Rgb(7, 54, 66),
            surface_hover: Color::Rgb(23, 72, 85),
            surface_text: Color::Rgb(147, 161, 161),
            is_dark: true,
            spacing: Spacing::new(1),
            syntax: SyntaxPalette::solarized_dark(),
        }
    }

    #[doc = " Solarized Light theme — warm ochre primary on light base."]
    pub fn solarized_light() -> Self {
        Self {
            primary: Color::Rgb(38, 139, 210),
            secondary: Color::Rgb(42, 161, 152),
            accent: Color::Rgb(211, 54, 130),
            text: Color::Rgb(101, 123, 131),
            text_dim: Color::Rgb(88, 110, 117),
            border: Color::Rgb(238, 232, 213),
            bg: Color::Rgb(253, 246, 227),
            success: Color::Rgb(133, 153, 0),
            warning: Color::Rgb(181, 137, 0),
            error: Color::Rgb(220, 50, 47),
            selected_bg: Color::Rgb(38, 139, 210),
            selected_fg: Color::Rgb(253, 246, 227),
            selection_bg: None,
            surface: Color::Rgb(238, 232, 213),
            surface_hover: Color::Rgb(227, 221, 201),
            surface_text: Color::Rgb(88, 110, 117),
            is_dark: false,
            spacing: Spacing::new(1),
            syntax: SyntaxPalette::solarized_light(),
        }
    }

    #[doc = " Tokyo Night theme — blue primary on dark storm base."]
    pub fn tokyo_night() -> Self {
        Self {
            primary: Color::Rgb(122, 162, 247),
            secondary: Color::Rgb(125, 207, 255),
            accent: Color::Rgb(187, 154, 247),
            text: Color::Rgb(169, 177, 214),
            text_dim: Color::Rgb(86, 95, 137),
            border: Color::Rgb(54, 58, 79),
            bg: Color::Rgb(26, 27, 38),
            success: Color::Rgb(158, 206, 106),
            warning: Color::Rgb(224, 175, 104),
            error: Color::Rgb(247, 118, 142),
            selected_bg: Color::Rgb(122, 162, 247),
            selected_fg: Color::Rgb(26, 27, 38),
            selection_bg: None,
            surface: Color::Rgb(36, 40, 59),
            surface_hover: Color::Rgb(41, 46, 66),
            surface_text: Color::Rgb(192, 202, 245),
            is_dark: true,
            spacing: Spacing::new(1),
            syntax: SyntaxPalette::tokyo_night(),
        }
    }

    #[doc = " Gruvbox Dark theme — warm, retro tones on dark background."]
    pub fn gruvbox_dark() -> Self {
        Self {
            primary: Color::Rgb(215, 153, 33),
            secondary: Color::Rgb(69, 133, 136),
            accent: Color::Rgb(177, 98, 134),
            text: Color::Rgb(235, 219, 178),
            text_dim: Color::Rgb(146, 131, 116),
            border: Color::Rgb(80, 73, 69),
            bg: Color::Rgb(40, 40, 40),
            success: Color::Rgb(152, 151, 26),
            warning: Color::Rgb(250, 189, 47),
            error: Color::Rgb(204, 36, 29),
            selected_bg: Color::Rgb(215, 153, 33),
            selected_fg: Color::Rgb(40, 40, 40),
            selection_bg: None,
            surface: Color::Rgb(60, 56, 54),
            surface_hover: Color::Rgb(80, 73, 69),
            surface_text: Color::Rgb(189, 174, 147),
            is_dark: true,
            spacing: Spacing::new(1),
            syntax: SyntaxPalette::gruvbox_dark(),
        }
    }

    #[doc = " Compact density preset: base spacing = 1."]
    pub const fn compact() -> Self {
        let base = Self::dark();
        Self {
            spacing: Spacing::new(1),
            ..base
        }
    }

    #[doc = " Comfortable density preset — base spacing = 2."]
    pub const fn comfortable() -> Self {
        let base = Self::dark();
        Self {
            spacing: Spacing::new(2),
            ..base
        }
    }

    #[doc = " Spacious density preset — base spacing = 3."]
    pub const fn spacious() -> Self {
        let base = Self::dark();
        Self {
            spacing: Spacing::new(3),
            ..base
        }
    }

    #[doc = " Apply a [`Spacing`] scale on top of the current theme, returning a new theme."]
    #[must_use]
    pub const fn with_spacing(mut self, spacing: Spacing) -> Self {
        self.spacing = spacing;
        self
    }

    #[doc = " One Dark theme (Atom) — cool blues and purples on dark gray."]
    pub fn one_dark() -> Self {
        Self {
            primary: Color::Rgb(97, 175, 239),
            secondary: Color::Rgb(86, 182, 194),
            accent: Color::Rgb(198, 120, 221),
            text: Color::Rgb(171, 178, 191),
            text_dim: Color::Rgb(92, 99, 112),
            border: Color::Rgb(62, 68, 81),
            bg: Color::Rgb(40, 44, 52),
            success: Color::Rgb(152, 195, 121),
            warning: Color::Rgb(229, 192, 123),
            error: Color::Rgb(224, 108, 117),
            selected_bg: Color::Rgb(97, 175, 239),
            selected_fg: Color::Rgb(40, 44, 52),
            selection_bg: None,
            surface: Color::Rgb(50, 55, 65),
            surface_hover: Color::Rgb(62, 68, 81),
            surface_text: Color::Rgb(152, 159, 172),
            is_dark: true,
            spacing: Spacing::new(1),
            syntax: SyntaxPalette::one_dark(),
        }
    }

    #[doc = " Parse a [`Theme`] from a TOML document, ignoring any `[widgets]` block."]
    #[cfg(feature = "serde")]
    #[cfg_attr(docsrs, doc(cfg(feature = "serde")))]
    pub fn from_toml_str(src: &str) -> Result<Theme, ThemeLoadError> {
        ThemeFile::from_toml_str(src).map(|tf| tf.theme)
    }

    #[doc = " Load a [`Theme`] from a TOML file at `path`, ignoring `[widgets]`."]
    #[cfg(feature = "serde")]
    #[cfg_attr(docsrs, doc(cfg(feature = "serde")))]
    pub fn load(path: impl AsRef<std::path::Path>) -> Result<Theme, ThemeLoadError> {
        ThemeFile::load(path).map(|tf| tf.theme)
    }
}

#[doc = " Builder for creating custom themes with defaults from `Theme::dark()`."]
#[must_use = "ThemeBuilder does nothing until .build() is called"]
pub struct ThemeBuilder {
    primary: Option<Color>,
    secondary: Option<Color>,
    accent: Option<Color>,
    text: Option<Color>,
    text_dim: Option<Color>,
    border: Option<Color>,
    bg: Option<Color>,
    success: Option<Color>,
    warning: Option<Color>,
    error: Option<Color>,
    selected_bg: Option<Color>,
    selected_fg: Option<Color>,
    selection_bg: Option<Color>,
    surface: Option<Color>,
    surface_hover: Option<Color>,
    surface_text: Option<Color>,
    is_dark: Option<bool>,
    spacing: Option<Spacing>,
    syntax: Option<SyntaxPalette>,
}

impl ThemeBuilder {
    #[doc = " Set the primary color."]
    pub const fn primary(mut self, color: Color) -> Self {
        self.primary = Some(color);
        self
    }

    #[doc = " Set the secondary color."]
    pub const fn secondary(mut self, color: Color) -> Self {
        self.secondary = Some(color);
        self
    }

    #[doc = " Set the accent color."]
    pub const fn accent(mut self, color: Color) -> Self {
        self.accent = Some(color);
        self
    }

    #[doc = " Set the main text color."]
    pub const fn text(mut self, color: Color) -> Self {
        self.text = Some(color);
        self
    }

    #[doc = " Set the dimmed text color."]
    pub const fn text_dim(mut self, color: Color) -> Self {
        self.text_dim = Some(color);
        self
    }

    #[doc = " Set the border color."]
    pub const fn border(mut self, color: Color) -> Self {
        self.border = Some(color);
        self
    }

    #[doc = " Set the background color."]
    pub const fn bg(mut self, color: Color) -> Self {
        self.bg = Some(color);
        self
    }

    #[doc = " Set the success indicator color."]
    pub const fn success(mut self, color: Color) -> Self {
        self.success = Some(color);
        self
    }

    #[doc = " Set the warning indicator color."]
    pub const fn warning(mut self, color: Color) -> Self {
        self.warning = Some(color);
        self
    }

    #[doc = " Set the error indicator color."]
    pub const fn error(mut self, color: Color) -> Self {
        self.error = Some(color);
        self
    }

    #[doc = " Set the selected item background color."]
    pub const fn selected_bg(mut self, color: Color) -> Self {
        self.selected_bg = Some(color);
        self
    }

    #[doc = " Set the selected item foreground color."]
    pub const fn selected_fg(mut self, color: Color) -> Self {
        self.selected_fg = Some(color);
        self
    }

    #[doc = " Set the background of selected text in `text_input` / `textarea`"]
    #[doc = " (issue #465). Without it, text selection uses `selected_bg` /"]
    #[doc = " `selected_fg`."]
    pub const fn selection_bg(mut self, color: Color) -> Self {
        self.selection_bg = Some(color);
        self
    }

    #[doc = " Set the surface background color."]
    pub const fn surface(mut self, color: Color) -> Self {
        self.surface = Some(color);
        self
    }

    #[doc = " Set the surface hover color."]
    pub const fn surface_hover(mut self, color: Color) -> Self {
        self.surface_hover = Some(color);
        self
    }

    #[doc = " Set the surface text color."]
    pub const fn surface_text(mut self, color: Color) -> Self {
        self.surface_text = Some(color);
        self
    }

    #[doc = " Set the dark mode flag."]
    pub const fn is_dark(mut self, is_dark: bool) -> Self {
        self.is_dark = Some(is_dark);
        self
    }

    #[doc = " Set the spacing scale."]
    pub const fn spacing(mut self, spacing: Spacing) -> Self {
        self.spacing = Some(spacing);
        self
    }

    #[doc = " Set the syntax-highlighting palette."]
    pub const fn syntax(mut self, syntax: SyntaxPalette) -> Self {
        self.syntax = Some(syntax);
        self
    }

    #[doc = " Build the theme. Unfilled fields use [`Theme::dark()`] defaults."]
    pub const fn build(self) -> Theme {
        let d = Theme::dark();
        Theme {
            primary: match self.primary {
                Some(c) => c,
                None => d.primary,
            },
            secondary: match self.secondary {
                Some(c) => c,
                None => d.secondary,
            },
            accent: match self.accent {
                Some(c) => c,
                None => d.accent,
            },
            text: match self.text {
                Some(c) => c,
                None => d.text,
            },
            text_dim: match self.text_dim {
                Some(c) => c,
                None => d.text_dim,
            },
            border: match self.border {
                Some(c) => c,
                None => d.border,
            },
            bg: match self.bg {
                Some(c) => c,
                None => d.bg,
            },
            success: match self.success {
                Some(c) => c,
                None => d.success,
            },
            warning: match self.warning {
                Some(c) => c,
                None => d.warning,
            },
            error: match self.error {
                Some(c) => c,
                None => d.error,
            },
            selected_bg: match self.selected_bg {
                Some(c) => c,
                None => d.selected_bg,
            },
            selected_fg: match self.selected_fg {
                Some(c) => c,
                None => d.selected_fg,
            },
            selection_bg: match self.selection_bg {
                Some(c) => Some(c),
                None => d.selection_bg,
            },
            surface: match self.surface {
                Some(c) => c,
                None => d.surface,
            },
            surface_hover: match self.surface_hover {
                Some(c) => c,
                None => d.surface_hover,
            },
            surface_text: match self.surface_text {
                Some(c) => c,
                None => d.surface_text,
            },
            is_dark: match self.is_dark {
                Some(b) => b,
                None => d.is_dark,
            },
            spacing: match self.spacing {
                Some(s) => s,
                None => d.spacing,
            },
            syntax: match self.syntax {
                Some(s) => s,
                None => d.syntax,
            },
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_dark_preset_builds() {
        let t = Theme::dark();
        assert_eq!(t.primary, Color::Cyan);
        assert!(t.is_dark);
    }

    #[test]
    fn dark_preset_uses_one_dark_syntax_palette() {
        assert_eq!(Theme::dark().syntax, SyntaxPalette::one_dark());
        assert_eq!(Theme::one_dark().syntax, SyntaxPalette::one_dark());
    }

    #[test]
    fn presets_carry_distinct_syntax_palettes() {
        assert_ne!(
            Theme::nord().syntax.keyword,
            SyntaxPalette::one_dark().keyword
        );
        assert_ne!(
            Theme::nord().syntax.keyword,
            Theme::catppuccin().syntax.keyword
        );
    }

    #[test]
    fn builder_syntax_setter_overrides_palette() {
        let custom = SyntaxPalette {
            keyword: Color::Rgb(1, 2, 3),
            ..SyntaxPalette::one_dark()
        };
        let theme = Theme::builder().syntax(custom).build();
        assert_eq!(theme.syntax.keyword, Color::Rgb(1, 2, 3));
    }

    #[test]
    fn builder_from_threads_syntax_palette() {
        let theme = Theme::builder_from(Theme::nord())
            .primary(Color::Rgb(255, 0, 0))
            .build();
        assert_eq!(theme.syntax, Theme::nord().syntax);
    }

    #[test]
    fn syntax_palette_default_is_one_dark() {
        assert_eq!(SyntaxPalette::default(), SyntaxPalette::one_dark());
    }

    #[test]
    fn theme_light_preset_builds() {
        let t = Theme::light();
        assert_eq!(t.selected_fg, Color::White);
        assert!(!t.is_dark);
    }

    #[test]
    fn theme_dracula_preset_builds() {
        let t = Theme::dracula();
        assert_eq!(t.bg, Color::Rgb(40, 42, 54));
        assert!(t.is_dark);
    }

    #[test]
    fn theme_catppuccin_preset_builds() {
        let t = Theme::catppuccin();
        assert_eq!(t.bg, Color::Rgb(30, 30, 46));
        assert!(t.is_dark);
    }

    #[test]
    fn theme_nord_preset_builds() {
        let t = Theme::nord();
        assert_eq!(t.bg, Color::Rgb(46, 52, 64));
        assert!(t.is_dark);
    }

    #[test]
    fn theme_solarized_dark_preset_builds() {
        let t = Theme::solarized_dark();
        assert_eq!(t.bg, Color::Rgb(0, 43, 54));
        assert!(t.is_dark);
    }

    #[test]
    fn theme_tokyo_night_preset_builds() {
        let t = Theme::tokyo_night();
        assert_eq!(t.bg, Color::Rgb(26, 27, 38));
        assert!(t.is_dark);
    }

    #[test]
    fn theme_builder_sets_primary_and_accent() {
        let theme = Theme::builder()
            .primary(Color::Red)
            .accent(Color::Yellow)
            .build();

        assert_eq!(theme.primary, Color::Red);
        assert_eq!(theme.accent, Color::Yellow);
    }

    #[test]
    fn theme_builder_defaults_to_dark_for_unset_fields() {
        let defaults = Theme::dark();
        let theme = Theme::builder().primary(Color::Green).build();

        assert_eq!(theme.primary, Color::Green);
        assert_eq!(theme.secondary, defaults.secondary);
        assert_eq!(theme.text, defaults.text);
        assert_eq!(theme.text_dim, defaults.text_dim);
        assert_eq!(theme.border, defaults.border);
        assert_eq!(theme.surface_hover, defaults.surface_hover);
        assert_eq!(theme.is_dark, defaults.is_dark);
    }

    #[test]
    fn theme_builder_can_override_is_dark() {
        let theme = Theme::builder().is_dark(false).build();
        assert!(!theme.is_dark);
    }

    #[test]
    fn theme_default_matches_dark() {
        let default_theme = Theme::default();
        let dark = Theme::dark();
        assert_eq!(default_theme.primary, dark.primary);
        assert_eq!(default_theme.bg, dark.bg);
        assert_eq!(default_theme.is_dark, dark.is_dark);
    }

    #[test]
    fn theme_solarized_light_preset_builds() {
        let t = Theme::solarized_light();
        assert_eq!(t.bg, Color::Rgb(253, 246, 227));
        assert!(!t.is_dark);
    }

    #[test]
    fn theme_gruvbox_dark_preset_builds() {
        let t = Theme::gruvbox_dark();
        assert_eq!(t.bg, Color::Rgb(40, 40, 40));
        assert!(t.is_dark);
    }

    #[test]
    fn theme_one_dark_preset_builds() {
        let t = Theme::one_dark();
        assert_eq!(t.bg, Color::Rgb(40, 44, 52));
        assert!(t.is_dark);
    }

    #[test]
    fn theme_text_dim_ne_border() {
        for theme in [
            Theme::nord(),
            Theme::solarized_dark(),
            Theme::solarized_light(),
        ] {
            assert_ne!(theme.text_dim, theme.border, "text_dim == border in theme");
        }
    }

    #[test]
    fn spacing_scale_values() {
        let sp = Spacing::new(1);
        assert_eq!(sp.none(), 0);
        assert_eq!(sp.xs(), 1);
        assert_eq!(sp.sm(), 2);
        assert_eq!(sp.md(), 3);
        assert_eq!(sp.lg(), 4);
        assert_eq!(sp.xl(), 6);
        assert_eq!(sp.xxl(), 8);
    }

    #[test]
    fn spacing_custom_base() {
        let sp = Spacing::new(2);
        assert_eq!(sp.xs(), 2);
        assert_eq!(sp.sm(), 4);
        assert_eq!(sp.md(), 6);
    }

    #[test]
    fn theme_color_resolve_maps_correctly() {
        let t = Theme::dark();
        assert_eq!(t.resolve(ThemeColor::Primary), t.primary);
        assert_eq!(t.resolve(ThemeColor::Secondary), t.secondary);
        assert_eq!(t.resolve(ThemeColor::Accent), t.accent);
        assert_eq!(t.resolve(ThemeColor::Text), t.text);
        assert_eq!(t.resolve(ThemeColor::TextDim), t.text_dim);
        assert_eq!(t.resolve(ThemeColor::Border), t.border);
        assert_eq!(t.resolve(ThemeColor::Bg), t.bg);
        assert_eq!(t.resolve(ThemeColor::Success), t.success);
        assert_eq!(t.resolve(ThemeColor::Warning), t.warning);
        assert_eq!(t.resolve(ThemeColor::Error), t.error);
        assert_eq!(t.resolve(ThemeColor::SelectedBg), t.selected_bg);
        assert_eq!(t.resolve(ThemeColor::SelectedFg), t.selected_fg);
        assert_eq!(t.resolve(ThemeColor::Surface), t.surface);
        assert_eq!(t.resolve(ThemeColor::SurfaceHover), t.surface_hover);
        assert_eq!(t.resolve(ThemeColor::SurfaceText), t.surface_text);
    }

    #[test]
    fn theme_color_aliases_resolve_to_primary() {
        let t = Theme::dark();
        assert_eq!(t.resolve(ThemeColor::Info), t.primary);
        assert_eq!(t.resolve(ThemeColor::Link), t.primary);
        assert_eq!(t.resolve(ThemeColor::FocusRing), t.primary);
    }

    #[test]
    fn theme_color_custom_passes_through() {
        let t = Theme::dark();
        let custom = Color::Rgb(42, 42, 42);
        assert_eq!(t.resolve(ThemeColor::Custom(custom)), custom);
    }

    #[test]
    fn theme_builder_spacing() {
        let sp = Spacing::new(3);
        let theme = Theme::builder().spacing(sp).build();
        assert_eq!(theme.spacing, sp);
    }

    #[test]
    fn theme_contrast_text_on_dark_bg() {
        let t = Theme::dark();
        let fg = t.contrast_text_on(Color::Rgb(0, 0, 0));
        assert_eq!(fg, Color::Rgb(255, 255, 255));
    }

    #[test]
    fn theme_contrast_text_on_light_bg() {
        let t = Theme::dark();
        let fg = t.contrast_text_on(Color::Rgb(255, 255, 255));
        assert_eq!(fg, Color::Rgb(0, 0, 0));
    }

    const _CONST_THEME: Theme = Theme::builder()
        .primary(Color::Rgb(255, 100, 100))
        .bg(Color::Rgb(20, 20, 20))
        .is_dark(true)
        .spacing(Spacing::new(2))
        .build();

    #[test]
    fn theme_builder_const_eval() {
        assert_eq!(_CONST_THEME.primary, Color::Rgb(255, 100, 100));
        assert_eq!(_CONST_THEME.bg, Color::Rgb(20, 20, 20));
        assert_eq!(_CONST_THEME.spacing, Spacing::new(2));
        let dark = Theme::dark();
        assert_eq!(_CONST_THEME.text, dark.text);
        assert_eq!(_CONST_THEME.border, dark.border);
        assert_eq!(_CONST_THEME.surface, dark.surface);
    }

    #[test]
    fn builder_from_preserves_base_fields() {
        let nord = Theme::nord();
        let t = Theme::builder_from(nord).build();
        assert_eq!(t.primary, nord.primary);
        assert_eq!(t.secondary, nord.secondary);
        assert_eq!(t.accent, nord.accent);
        assert_eq!(t.text, nord.text);
        assert_eq!(t.text_dim, nord.text_dim);
        assert_eq!(t.border, nord.border);
        assert_eq!(t.bg, nord.bg);
        assert_eq!(t.success, nord.success);
        assert_eq!(t.warning, nord.warning);
        assert_eq!(t.error, nord.error);
        assert_eq!(t.selected_bg, nord.selected_bg);
        assert_eq!(t.selected_fg, nord.selected_fg);
        assert_eq!(t.surface, nord.surface);
        assert_eq!(t.surface_hover, nord.surface_hover);
        assert_eq!(t.surface_text, nord.surface_text);
        assert_eq!(t.is_dark, nord.is_dark);
        assert_eq!(t.spacing, nord.spacing);
    }

    #[test]
    fn builder_from_overrides_only_specified_fields() {
        let t = Theme::builder_from(Theme::nord())
            .primary(Color::Rgb(255, 0, 0))
            .build();
        assert_eq!(t.primary, Color::Rgb(255, 0, 0));
        assert_eq!(t.bg, Theme::nord().bg);
        assert_eq!(t.text, Theme::nord().text);
        assert_ne!(t.primary, Theme::nord().primary);
    }

    #[test]
    fn light_builder_starts_from_light_preset() {
        let t = Theme::light_builder()
            .primary(Color::Rgb(0, 100, 200))
            .build();
        let light = Theme::light();
        assert_eq!(t.primary, Color::Rgb(0, 100, 200));
        assert_eq!(t.bg, light.bg);
        assert_eq!(t.text, light.text);
        assert_eq!(t.surface, light.surface);
        assert!(!t.is_dark);
    }

    const _CONST_LIGHT: Theme = Theme::light_builder().primary(Color::Rgb(1, 2, 3)).build();

    #[test]
    fn light_builder_is_const_evaluable() {
        assert_eq!(_CONST_LIGHT.primary, Color::Rgb(1, 2, 3));
        assert_eq!(_CONST_LIGHT.bg, Theme::light().bg);
        const { assert!(!_CONST_LIGHT.is_dark) };
    }
}
