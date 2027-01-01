mod color;
mod theme;
#[cfg(feature = "serde")]
mod theme_io;
#[cfg(feature = "crossterm")]
pub(crate) use color::effective_color_depth;
pub use color::{Color, ColorDepth, ColorParseError};
pub use theme::{Spacing, SyntaxPalette, Theme, ThemeBuilder, ThemeColor};
#[cfg(feature = "theme-watch")]
#[cfg_attr(docsrs, doc(cfg(feature = "theme-watch")))]
pub use theme_io::ThemeWatcher;
#[cfg(feature = "serde")]
#[cfg_attr(docsrs, doc(cfg(feature = "serde")))]
pub use theme_io::{ThemeFile, ThemeLoadError};

#[doc = " Terminal size breakpoint for responsive layouts."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Breakpoint {
    #[doc = " Width < 40 columns (phone-sized)"]
    Xs,
    #[doc = " Width 40-79 columns (small terminal)"]
    Sm,
    #[doc = " Width 80-119 columns (standard terminal)"]
    Md,
    #[doc = " Width 120-159 columns (wide terminal)"]
    Lg,
    #[doc = " Width >= 160 columns (ultra-wide)"]
    Xl,
}

#[doc = " Border style for containers."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Border {
    #[doc = " Single-line box: `┌─┐│└─┘`"]
    Single,
    #[doc = " Double-line box: `╔═╗║╚═╝`"]
    Double,
    #[doc = " Rounded corners: `╭─╮│╰─╯`"]
    Rounded,
    #[doc = " Thick single-line box: `┏━┓┃┗━┛`"]
    Thick,
    #[doc = " Single-line corners and horizontal edges with an inset vertical bar."]
    Inset,
    #[doc = " Dashed border using light dash characters: ┄╌┄╌"]
    Dashed,
    #[doc = " Heavy dashed border: ┅╍┅╍"]
    DashedThick,
}

#[doc = " Character set for a specific border style."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BorderChars {
    #[doc = " Top-left corner character."]
    pub tl: char,
    #[doc = " Top-right corner character."]
    pub tr: char,
    #[doc = " Bottom-left corner character."]
    pub bl: char,
    #[doc = " Bottom-right corner character."]
    pub br: char,
    #[doc = " Horizontal line character."]
    pub h: char,
    #[doc = " Vertical line character."]
    pub v: char,
}

#[doc = " Controls which sides of a border are visible."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct BorderSides {
    #[doc = " Top border visible."]
    pub top: bool,
    #[doc = " Right border visible."]
    pub right: bool,
    #[doc = " Bottom border visible."]
    pub bottom: bool,
    #[doc = " Left border visible."]
    pub left: bool,
}

impl BorderSides {
    #[doc = " All four sides visible (default)."]
    pub const fn all() -> Self {
        Self {
            top: true,
            right: true,
            bottom: true,
            left: true,
        }
    }

    #[doc = " No sides visible."]
    pub const fn none() -> Self {
        Self {
            top: false,
            right: false,
            bottom: false,
            left: false,
        }
    }

    #[doc = " Top and bottom sides only."]
    pub const fn horizontal() -> Self {
        Self {
            top: true,
            right: false,
            bottom: true,
            left: false,
        }
    }

    #[doc = " Left and right sides only."]
    pub const fn vertical() -> Self {
        Self {
            top: false,
            right: true,
            bottom: false,
            left: true,
        }
    }

    #[doc = " Returns true if top or bottom is visible."]
    pub fn has_horizontal(&self) -> bool {
        self.top || self.bottom
    }

    #[doc = " Returns true if left or right is visible."]
    pub fn has_vertical(&self) -> bool {
        self.left || self.right
    }
}

impl Default for BorderSides {
    fn default() -> Self {
        Self::all()
    }
}

impl Border {
    #[doc = " Return the [`BorderChars`] for this border style."]
    pub const fn chars(self) -> BorderChars {
        match self {
            Self::Single => BorderChars {
                tl: '┌',
                tr: '┐',
                bl: '└',
                br: '┘',
                h: '─',
                v: '│',
            },
            Self::Double => BorderChars {
                tl: '╔',
                tr: '╗',
                bl: '╚',
                br: '╝',
                h: '═',
                v: '║',
            },
            Self::Rounded => BorderChars {
                tl: '╭',
                tr: '╮',
                bl: '╰',
                br: '╯',
                h: '─',
                v: '│',
            },
            Self::Thick => BorderChars {
                tl: '┏',
                tr: '┓',
                bl: '┗',
                br: '┛',
                h: '━',
                v: '┃',
            },
            Self::Inset => BorderChars {
                v: '▎',
                ..Self::Single.chars()
            },
            Self::Dashed => BorderChars {
                tl: '┌',
                tr: '┐',
                bl: '└',
                br: '┘',
                h: '┄',
                v: '┆',
            },
            Self::DashedThick => BorderChars {
                tl: '┏',
                tr: '┓',
                bl: '┗',
                br: '┛',
                h: '┅',
                v: '┇',
            },
        }
    }
}

#[doc = " Padding inside a container border."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Padding {
    #[doc = " Padding on the top edge."]
    pub top: u32,
    #[doc = " Padding on the right edge."]
    pub right: u32,
    #[doc = " Padding on the bottom edge."]
    pub bottom: u32,
    #[doc = " Padding on the left edge."]
    pub left: u32,
}

impl Padding {
    #[doc = " Create uniform padding on all four sides."]
    pub const fn all(v: u32) -> Self {
        Self::new(v, v, v, v)
    }

    #[doc = " Create padding with `x` on left/right and `y` on top/bottom."]
    pub const fn xy(x: u32, y: u32) -> Self {
        Self::new(y, x, y, x)
    }

    #[doc = " Create padding with explicit values for each side."]
    pub const fn new(top: u32, right: u32, bottom: u32, left: u32) -> Self {
        Self {
            top,
            right,
            bottom,
            left,
        }
    }

    #[doc = " Total horizontal padding (`left + right`)."]
    pub const fn horizontal(self) -> u32 {
        self.left + self.right
    }

    #[doc = " Total vertical padding (`top + bottom`)."]
    pub const fn vertical(self) -> u32 {
        self.top + self.bottom
    }
}

#[doc = " Margin outside a container."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Margin {
    #[doc = " Margin on the top edge."]
    pub top: u32,
    #[doc = " Margin on the right edge."]
    pub right: u32,
    #[doc = " Margin on the bottom edge."]
    pub bottom: u32,
    #[doc = " Margin on the left edge."]
    pub left: u32,
}

impl Margin {
    #[doc = " Create uniform margin on all four sides."]
    pub const fn all(v: u32) -> Self {
        Self::new(v, v, v, v)
    }

    #[doc = " Create margin with `x` on left/right and `y` on top/bottom."]
    pub const fn xy(x: u32, y: u32) -> Self {
        Self::new(y, x, y, x)
    }

    #[doc = " Create margin with explicit values for each side."]
    pub const fn new(top: u32, right: u32, bottom: u32, left: u32) -> Self {
        Self {
            top,
            right,
            bottom,
            left,
        }
    }

    #[doc = " Total horizontal margin (`left + right`)."]
    pub const fn horizontal(self) -> u32 {
        self.left + self.right
    }

    #[doc = " Total vertical margin (`top + bottom`)."]
    pub const fn vertical(self) -> u32 {
        self.top + self.bottom
    }
}

#[doc = " Width specification for a flexbox item."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum WidthSpec {
    #[doc = " Unconstrained — sizes from content and available space."]
    Auto,
    #[doc = " Exact cell width."]
    Fixed(u32),
    #[doc = " Percentage of parent width (`0..=100`)."]
    Pct(u8),
    #[doc = " Exact integer fraction of parent (numerator, denominator)."]
    Ratio(u16, u16),
    #[doc = " Min and/or max bounds. Sentinels are used so that the variant fits"]
    #[doc = " in 12 bytes (24 bytes total for the two-axis [`Constraints`] struct):"]
    MinMax {
        #[doc = " Minimum width. `0` means unbounded below."]
        min: u32,
        #[doc = " Maximum width. `u32::MAX` means unbounded above."]
        max: u32,
    },
}

impl Default for WidthSpec {
    #[inline]
    fn default() -> Self {
        Self::Auto
    }
}

#[doc = " Height specification for a flexbox item."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum HeightSpec {
    #[doc = " Unconstrained — sizes from content and available space."]
    Auto,
    #[doc = " Exact cell height."]
    Fixed(u32),
    #[doc = " Percentage of parent height (`0..=100`)."]
    Pct(u8),
    #[doc = " Exact integer fraction of parent (numerator, denominator)."]
    Ratio(u16, u16),
    #[doc = " Min and/or max bounds. Sentinels: `min = 0` and `max = u32::MAX`"]
    #[doc = " represent \"no bound\". See [`WidthSpec::MinMax`] for full rationale."]
    MinMax {
        #[doc = " Minimum height. `0` means unbounded below."]
        min: u32,
        #[doc = " Maximum height. `u32::MAX` means unbounded above."]
        max: u32,
    },
}

impl Default for HeightSpec {
    #[inline]
    fn default() -> Self {
        Self::Auto
    }
}

#[doc = " Size constraints for layout computation."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[must_use = "configure constraints using the returned value"]
pub struct Constraints {
    #[doc = " Width specification."]
    pub width: WidthSpec,
    #[doc = " Height specification."]
    pub height: HeightSpec,
}

const _ASSERT_CONSTRAINTS_SIZE: () = assert!(
    std::mem::size_of::<Constraints>() == 24,
    "Constraints must be 24 bytes"
);

impl Constraints {
    #[doc = " Set the minimum width constraint."]
    pub const fn min_w(mut self, min_width: u32) -> Self {
        let max = match self.width {
            WidthSpec::MinMax { max, .. } => max,
            WidthSpec::Fixed(v) => v,
            _ => u32::MAX,
        };
        self.width = WidthSpec::MinMax {
            min: min_width,
            max,
        };
        self
    }

    #[doc = " Set the maximum width constraint."]
    pub const fn max_w(mut self, max_width: u32) -> Self {
        let min = match self.width {
            WidthSpec::MinMax { min, .. } => min,
            WidthSpec::Fixed(v) => v,
            _ => 0,
        };
        self.width = WidthSpec::MinMax {
            min,
            max: max_width,
        };
        self
    }

    #[doc = " Set the minimum height constraint."]
    pub const fn min_h(mut self, min_height: u32) -> Self {
        let max = match self.height {
            HeightSpec::MinMax { max, .. } => max,
            HeightSpec::Fixed(v) => v,
            _ => u32::MAX,
        };
        self.height = HeightSpec::MinMax {
            min: min_height,
            max,
        };
        self
    }

    #[doc = " Set the maximum height constraint."]
    pub const fn max_h(mut self, max_height: u32) -> Self {
        let min = match self.height {
            HeightSpec::MinMax { min, .. } => min,
            HeightSpec::Fixed(v) => v,
            _ => 0,
        };
        self.height = HeightSpec::MinMax {
            min,
            max: max_height,
        };
        self
    }

    #[doc = " Set min and max width together."]
    pub const fn w_minmax(mut self, min: u32, max: u32) -> Self {
        self.width = WidthSpec::MinMax { min, max };
        self
    }

    #[doc = " Set min and max height together."]
    pub const fn h_minmax(mut self, min: u32, max: u32) -> Self {
        self.height = HeightSpec::MinMax { min, max };
        self
    }

    #[doc = " Set a fixed width (replaces any existing width spec)."]
    pub const fn w(mut self, width: u32) -> Self {
        self.width = WidthSpec::Fixed(width);
        self
    }

    #[doc = " Set a fixed height (replaces any existing height spec)."]
    pub const fn h(mut self, height: u32) -> Self {
        self.height = HeightSpec::Fixed(height);
        self
    }

    #[doc = " Set width as a percentage (`0..=100`) of the parent container."]
    pub const fn w_pct(mut self, pct: u8) -> Self {
        self.width = WidthSpec::Pct(pct);
        self
    }

    #[doc = " Set height as a percentage (`0..=100`) of the parent container."]
    pub const fn h_pct(mut self, pct: u8) -> Self {
        self.height = HeightSpec::Pct(pct);
        self
    }

    #[doc = " Set width as an exact integer fraction of the parent (numerator, denominator)."]
    pub const fn w_ratio(mut self, num: u16, den: u16) -> Self {
        self.width = WidthSpec::Ratio(num, den);
        self
    }

    #[doc = " Set height as an exact integer fraction of the parent (numerator, denominator)."]
    pub const fn h_ratio(mut self, num: u16, den: u16) -> Self {
        self.height = HeightSpec::Ratio(num, den);
        self
    }

    #[doc = " Minimum width derived from the current [`WidthSpec`]."]
    pub const fn min_width(&self) -> Option<u32> {
        match self.width {
            WidthSpec::Fixed(v) => Some(v),
            WidthSpec::MinMax { min, .. } if min > 0 => Some(min),
            _ => None,
        }
    }

    #[doc = " Maximum width derived from the current [`WidthSpec`]."]
    pub const fn max_width(&self) -> Option<u32> {
        match self.width {
            WidthSpec::Fixed(v) => Some(v),
            WidthSpec::MinMax { max, .. } if max < u32::MAX => Some(max),
            _ => None,
        }
    }

    #[doc = " Minimum height derived from the current [`HeightSpec`]."]
    pub const fn min_height(&self) -> Option<u32> {
        match self.height {
            HeightSpec::Fixed(v) => Some(v),
            HeightSpec::MinMax { min, .. } if min > 0 => Some(min),
            _ => None,
        }
    }

    #[doc = " Maximum height derived from the current [`HeightSpec`]."]
    pub const fn max_height(&self) -> Option<u32> {
        match self.height {
            HeightSpec::Fixed(v) => Some(v),
            HeightSpec::MinMax { max, .. } if max < u32::MAX => Some(max),
            _ => None,
        }
    }

    #[doc = " Width percentage if the variant is [`WidthSpec::Pct`]."]
    pub const fn width_pct(&self) -> Option<u8> {
        match self.width {
            WidthSpec::Pct(p) => Some(p),
            _ => None,
        }
    }

    #[doc = " Height percentage if the variant is [`HeightSpec::Pct`]."]
    pub const fn height_pct(&self) -> Option<u8> {
        match self.height {
            HeightSpec::Pct(p) => Some(p),
            _ => None,
        }
    }

    #[doc = " Set the minimum width as `Option<u32>`."]
    pub fn set_min_width(&mut self, value: Option<u32>) {
        let max = match self.width {
            WidthSpec::MinMax { max, .. } => max,
            WidthSpec::Fixed(v) => v,
            _ => u32::MAX,
        };
        let min = value.unwrap_or(0);
        self.width = if min == 0 && max == u32::MAX {
            WidthSpec::Auto
        } else {
            WidthSpec::MinMax { min, max }
        };
    }

    #[doc = " Set the maximum width as `Option<u32>`."]
    pub fn set_max_width(&mut self, value: Option<u32>) {
        let min = match self.width {
            WidthSpec::MinMax { min, .. } => min,
            WidthSpec::Fixed(v) => v,
            _ => 0,
        };
        let max = value.unwrap_or(u32::MAX);
        self.width = if min == 0 && max == u32::MAX {
            WidthSpec::Auto
        } else {
            WidthSpec::MinMax { min, max }
        };
    }

    #[doc = " Set the minimum height as `Option<u32>`."]
    pub fn set_min_height(&mut self, value: Option<u32>) {
        let max = match self.height {
            HeightSpec::MinMax { max, .. } => max,
            HeightSpec::Fixed(v) => v,
            _ => u32::MAX,
        };
        let min = value.unwrap_or(0);
        self.height = if min == 0 && max == u32::MAX {
            HeightSpec::Auto
        } else {
            HeightSpec::MinMax { min, max }
        };
    }

    #[doc = " Set the maximum height as `Option<u32>`."]
    pub fn set_max_height(&mut self, value: Option<u32>) {
        let min = match self.height {
            HeightSpec::MinMax { min, .. } => min,
            HeightSpec::Fixed(v) => v,
            _ => 0,
        };
        let max = value.unwrap_or(u32::MAX);
        self.height = if min == 0 && max == u32::MAX {
            HeightSpec::Auto
        } else {
            HeightSpec::MinMax { min, max }
        };
    }

    #[doc = " Set the width percentage as `Option<u8>`."]
    pub fn set_width_pct(&mut self, value: Option<u8>) {
        self.width = match value {
            Some(p) => WidthSpec::Pct(p),
            None => WidthSpec::Auto,
        };
    }

    #[doc = " Set the height percentage as `Option<u8>`."]
    pub fn set_height_pct(&mut self, value: Option<u8>) {
        self.height = match value {
            Some(p) => HeightSpec::Pct(p),
            None => HeightSpec::Auto,
        };
    }
}

#[doc = " Cross-axis alignment within a container."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Align {
    #[doc = " Align children to the start of the cross axis (default)."]
    #[default]
    Start,
    #[doc = " Center children on the cross axis."]
    Center,
    #[doc = " Align children to the end of the cross axis."]
    End,
}

#[doc = " Main-axis content distribution within a container."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Justify {
    #[doc = " Pack children at the start (default). Uses `gap` for spacing."]
    #[default]
    Start,
    #[doc = " Center children along the main axis with `gap` spacing."]
    Center,
    #[doc = " Pack children at the end with `gap` spacing."]
    End,
    #[doc = " First child at start, last at end, equal space between."]
    SpaceBetween,
    #[doc = " Equal space around each child (half-size space at edges)."]
    SpaceAround,
    #[doc = " Equal space between all children and at both edges."]
    SpaceEvenly,
}

#[doc = " Text modifier bitflags stored as a `u8`."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct Modifiers(pub u8);

impl Modifiers {
    #[doc = " No modifiers set."]
    pub const NONE: Self = Self(0);
    #[doc = " Enable bold text."]
    pub const BOLD: Self = Self(1 << 0);
    #[doc = " Enable dimmed/faint text."]
    pub const DIM: Self = Self(1 << 1);
    #[doc = " Enable italic text."]
    pub const ITALIC: Self = Self(1 << 2);
    #[doc = " Enable underlined text."]
    pub const UNDERLINE: Self = Self(1 << 3);
    #[doc = " Enable reversed foreground/background colors."]
    pub const REVERSED: Self = Self(1 << 4);
    #[doc = " Enable strikethrough text."]
    pub const STRIKETHROUGH: Self = Self(1 << 5);
    #[doc = " Enable slow blinking text (SGR 5)."]
    pub const BLINK: Self = Self(1 << 6);
    #[doc = " Enable an overline above the text (SGR 53)."]
    pub const OVERLINE: Self = Self(1 << 7);

    #[doc = " Returns `true` if all bits in `other` are set in `self`."]
    #[inline]
    pub fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    #[doc = " Set all bits from `other` into `self`."]
    #[inline]
    pub fn insert(&mut self, other: Self) {
        self.0 |= other.0;
    }

    #[doc = " Unset all bits from `other`."]
    #[inline]
    pub fn remove(&mut self, other: Self) {
        self.0 &= !other.0;
    }

    #[doc = " Returns `true` if no modifiers are set."]
    #[inline]
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl std::ops::BitOr for Modifiers {
    type Output = Self;
    #[inline]
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl std::ops::BitOrAssign for Modifiers {
    #[inline]
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

#[doc = " Underline rendering style, emitted as the `CSI 4:Nm` subparameter."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum UnderlineStyle {
    #[doc = " Plain straight underline (`CSI 4:1m`, the `SGR 4` default)."]
    #[default]
    Straight,
    #[doc = " Double underline (`CSI 4:2m`)."]
    Double,
    #[doc = " Curly / \"squiggly\" underline (`CSI 4:3m`), commonly used for errors."]
    Curly,
    #[doc = " Dotted underline (`CSI 4:4m`)."]
    Dotted,
    #[doc = " Dashed underline (`CSI 4:5m`)."]
    Dashed,
}

#[doc = " Visual style for a terminal cell (foreground, background, modifiers)."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[must_use = "build and pass the returned Style value"]
pub struct Style {
    #[doc = " Foreground color, or `None` to use the terminal default."]
    pub fg: Option<Color>,
    #[doc = " Background color, or `None` to use the terminal default."]
    pub bg: Option<Color>,
    #[doc = " Text modifiers (bold, italic, underline, etc.)."]
    pub modifiers: Modifiers,
    #[doc = " Underline color, or `None` to use the same color as the foreground."]
    pub underline_color: Option<Color>,
    #[doc = " Underline rendering style (straight, curly, dotted, etc.)."]
    pub underline_style: UnderlineStyle,
}

impl Style {
    #[doc = " Create a new style with no color or modifiers set."]
    pub const fn new() -> Self {
        Self {
            fg: None,
            bg: None,
            modifiers: Modifiers::NONE,
            underline_color: None,
            underline_style: UnderlineStyle::Straight,
        }
    }

    #[doc = " Set the foreground color."]
    pub const fn fg(mut self, color: Color) -> Self {
        self.fg = Some(color);
        self
    }

    #[doc = " Set the background color."]
    pub const fn bg(mut self, color: Color) -> Self {
        self.bg = Some(color);
        self
    }

    #[doc = " Add the bold modifier."]
    pub fn bold(mut self) -> Self {
        self.modifiers |= Modifiers::BOLD;
        self
    }

    #[doc = " Add the dim modifier."]
    pub fn dim(mut self) -> Self {
        self.modifiers |= Modifiers::DIM;
        self
    }

    #[doc = " Add the italic modifier."]
    pub fn italic(mut self) -> Self {
        self.modifiers |= Modifiers::ITALIC;
        self
    }

    #[doc = " Add the underline modifier."]
    pub fn underline(mut self) -> Self {
        self.modifiers |= Modifiers::UNDERLINE;
        self
    }

    #[doc = " Add the reversed (inverted colors) modifier."]
    pub fn reversed(mut self) -> Self {
        self.modifiers |= Modifiers::REVERSED;
        self
    }

    #[doc = " Add the strikethrough modifier."]
    pub fn strikethrough(mut self) -> Self {
        self.modifiers |= Modifiers::STRIKETHROUGH;
        self
    }

    #[doc = " Add the slow-blink modifier (SGR 5)."]
    pub fn blink(mut self) -> Self {
        self.modifiers |= Modifiers::BLINK;
        self
    }

    #[doc = " Add the overline modifier (SGR 53)."]
    pub fn overline(mut self) -> Self {
        self.modifiers |= Modifiers::OVERLINE;
        self
    }

    #[doc = " Set a separate underline color."]
    pub const fn underline_color(mut self, color: Color) -> Self {
        self.underline_color = Some(color);
        self.modifiers = Modifiers(self.modifiers.0 | Modifiers::UNDERLINE.0);
        self
    }

    #[doc = " Set the underline rendering style (straight, curly, dotted, etc.)."]
    pub const fn underline_style(mut self, style: UnderlineStyle) -> Self {
        self.underline_style = style;
        self.modifiers = Modifiers(self.modifiers.0 | Modifiers::UNDERLINE.0);
        self
    }
}

#[doc = " Reusable container style recipe."]
#[derive(Debug, Clone, Copy, Default)]
#[must_use = "builder methods return a new value; bind or pass it"]
pub struct ContainerStyle {
    #[doc = " Border style for the container."]
    pub border: Option<Border>,
    #[doc = " Which sides of the border are visible."]
    pub border_sides: Option<BorderSides>,
    #[doc = " Style (color and modifiers) for the border."]
    pub border_style: Option<Style>,
    #[doc = " Background color."]
    pub bg: Option<Color>,
    #[doc = " Foreground (text) color."]
    pub text_color: Option<Color>,
    #[doc = " Background color in dark mode."]
    pub dark_bg: Option<Color>,
    #[doc = " Border style in dark mode."]
    pub dark_border_style: Option<Style>,
    #[doc = " Padding inside the container."]
    pub padding: Option<Padding>,
    #[doc = " Margin outside the container."]
    pub margin: Option<Margin>,
    #[doc = " Gap between children (both row and column)."]
    pub gap: Option<u32>,
    #[doc = " Gap between rows."]
    pub row_gap: Option<u32>,
    #[doc = " Gap between columns."]
    pub col_gap: Option<u32>,
    #[doc = " Flex grow factor."]
    pub grow: Option<u16>,
    #[doc = " Cross-axis alignment."]
    pub align: Option<Align>,
    #[doc = " Self alignment (overrides parent align)."]
    pub align_self: Option<Align>,
    #[doc = " Main-axis content distribution."]
    pub justify: Option<Justify>,
    #[doc = " Fixed width."]
    pub w: Option<u32>,
    #[doc = " Fixed height."]
    pub h: Option<u32>,
    #[doc = " Minimum width."]
    pub min_w: Option<u32>,
    #[doc = " Maximum width."]
    pub max_w: Option<u32>,
    #[doc = " Minimum height."]
    pub min_h: Option<u32>,
    #[doc = " Maximum height."]
    pub max_h: Option<u32>,
    #[doc = " Width as percentage of parent."]
    pub w_pct: Option<u8>,
    #[doc = " Height as percentage of parent."]
    pub h_pct: Option<u8>,
    #[doc = " Theme-aware background color. Takes precedence over [`Self::bg`] when set."]
    pub theme_bg: Option<ThemeColor>,
    #[doc = " Theme-aware text color. Takes precedence over [`Self::text_color`] when set."]
    pub theme_text_color: Option<ThemeColor>,
    #[doc = " Theme-aware border foreground color. Takes precedence over"]
    #[doc = " [`Self::border_style`]'s foreground when set."]
    pub theme_border_fg: Option<ThemeColor>,
    #[doc = " Base style to inherit from. Fields in the base are applied first,"]
    #[doc = " then overridden by any `Some` fields in this style."]
    pub extends: Option<&'static ContainerStyle>,
    #[doc = " Background while hovered (CSS `:hover`)."]
    pub hover_bg: Option<Color>,
    #[doc = " Default child text color while hovered."]
    pub hover_fg: Option<Color>,
    #[doc = " Border color while hovered."]
    pub hover_border_fg: Option<Color>,
    #[doc = " Background while the container is the focused slot (CSS `:focus`)."]
    pub focus_bg: Option<Color>,
    #[doc = " Default child text color while focused."]
    pub focus_fg: Option<Color>,
    #[doc = " Border color while focused."]
    pub focus_border_fg: Option<Color>,
    #[doc = " Background while focus is inside the container (CSS `:focus-within`)."]
    pub focus_within_bg: Option<Color>,
    #[doc = " Border color while focus is inside the container."]
    pub focus_within_border_fg: Option<Color>,
    #[doc = " Background while pressed (CSS `:active`)."]
    pub active_bg: Option<Color>,
    #[doc = " Default child text color while pressed."]
    pub active_fg: Option<Color>,
    #[doc = " Border color while pressed."]
    pub active_border_fg: Option<Color>,
}

impl ContainerStyle {
    #[doc = " Create an empty container style with no overrides."]
    pub const fn new() -> Self {
        Self {
            border: None,
            border_sides: None,
            border_style: None,
            bg: None,
            text_color: None,
            dark_bg: None,
            dark_border_style: None,
            padding: None,
            margin: None,
            gap: None,
            row_gap: None,
            col_gap: None,
            grow: None,
            align: None,
            align_self: None,
            justify: None,
            w: None,
            h: None,
            min_w: None,
            max_w: None,
            min_h: None,
            max_h: None,
            w_pct: None,
            h_pct: None,
            theme_bg: None,
            theme_text_color: None,
            theme_border_fg: None,
            extends: None,
            hover_bg: None,
            hover_fg: None,
            hover_border_fg: None,
            focus_bg: None,
            focus_fg: None,
            focus_border_fg: None,
            focus_within_bg: None,
            focus_within_border_fg: None,
            active_bg: None,
            active_fg: None,
            active_border_fg: None,
        }
    }

    #[doc = " Create a style that inherits all fields from a base style."]
    pub const fn extending(base: &'static ContainerStyle) -> Self {
        let mut s = Self::new();
        s.extends = Some(base);
        s
    }

    #[doc = " Set the border style."]
    pub const fn border(mut self, border: Border) -> Self {
        self.border = Some(border);
        self
    }

    #[doc = " Set which border sides to render."]
    pub const fn border_sides(mut self, sides: BorderSides) -> Self {
        self.border_sides = Some(sides);
        self
    }

    #[doc = " Set the background color."]
    pub const fn bg(mut self, color: Color) -> Self {
        self.bg = Some(color);
        self
    }

    #[doc = " Set default text color inherited by child text widgets."]
    pub const fn text_color(mut self, color: Color) -> Self {
        self.text_color = Some(color);
        self
    }

    #[doc = " Set the dark-mode background color."]
    pub const fn dark_bg(mut self, color: Color) -> Self {
        self.dark_bg = Some(color);
        self
    }

    #[doc = " Set uniform padding on all sides."]
    pub const fn p(mut self, value: u32) -> Self {
        self.padding = Some(Padding {
            top: value,
            bottom: value,
            left: value,
            right: value,
        });
        self
    }

    #[doc = " Set horizontal padding."]
    pub const fn px(mut self, value: u32) -> Self {
        let p = match self.padding {
            Some(p) => Padding {
                left: value,
                right: value,
                ..p
            },
            None => Padding {
                top: 0,
                bottom: 0,
                left: value,
                right: value,
            },
        };
        self.padding = Some(p);
        self
    }

    #[doc = " Set vertical padding."]
    pub const fn py(mut self, value: u32) -> Self {
        let p = match self.padding {
            Some(p) => Padding {
                top: value,
                bottom: value,
                ..p
            },
            None => Padding {
                top: value,
                bottom: value,
                left: 0,
                right: 0,
            },
        };
        self.padding = Some(p);
        self
    }

    #[doc = " Set uniform margin on all sides."]
    pub const fn m(mut self, value: u32) -> Self {
        self.margin = Some(Margin {
            top: value,
            bottom: value,
            left: value,
            right: value,
        });
        self
    }

    #[doc = " Set horizontal margin (left + right). Top and bottom are preserved if"]
    #[doc = " margin was previously set, otherwise default to 0."]
    pub const fn mx(mut self, value: u32) -> Self {
        let m = match self.margin {
            Some(m) => Margin {
                left: value,
                right: value,
                ..m
            },
            None => Margin {
                top: 0,
                bottom: 0,
                left: value,
                right: value,
            },
        };
        self.margin = Some(m);
        self
    }

    #[doc = " Set vertical margin (top + bottom). Left and right are preserved if"]
    #[doc = " margin was previously set, otherwise default to 0."]
    pub const fn my(mut self, value: u32) -> Self {
        let m = match self.margin {
            Some(m) => Margin {
                top: value,
                bottom: value,
                ..m
            },
            None => Margin {
                top: value,
                bottom: value,
                left: 0,
                right: 0,
            },
        };
        self.margin = Some(m);
        self
    }

    #[doc = " Set the gap between children."]
    pub const fn gap(mut self, value: u32) -> Self {
        self.gap = Some(value);
        self
    }

    #[doc = " Set row gap for column layouts."]
    pub const fn row_gap(mut self, value: u32) -> Self {
        self.row_gap = Some(value);
        self
    }

    #[doc = " Set column gap for row layouts."]
    pub const fn col_gap(mut self, value: u32) -> Self {
        self.col_gap = Some(value);
        self
    }

    #[doc = " Set the flex-grow factor."]
    pub const fn grow(mut self, value: u16) -> Self {
        self.grow = Some(value);
        self
    }

    #[doc = " Set fixed width."]
    pub const fn w(mut self, value: u32) -> Self {
        self.w = Some(value);
        self
    }

    #[doc = " Set fixed height."]
    pub const fn h(mut self, value: u32) -> Self {
        self.h = Some(value);
        self
    }

    #[doc = " Set minimum width."]
    pub const fn min_w(mut self, value: u32) -> Self {
        self.min_w = Some(value);
        self
    }

    #[doc = " Set maximum width."]
    pub const fn max_w(mut self, value: u32) -> Self {
        self.max_w = Some(value);
        self
    }

    #[doc = " Set cross-axis alignment."]
    pub const fn align(mut self, value: Align) -> Self {
        self.align = Some(value);
        self
    }

    #[doc = " Set per-child cross-axis alignment override."]
    pub const fn align_self(mut self, value: Align) -> Self {
        self.align_self = Some(value);
        self
    }

    #[doc = " Set main-axis justification."]
    pub const fn justify(mut self, value: Justify) -> Self {
        self.justify = Some(value);
        self
    }

    #[doc = " Set minimum height."]
    pub const fn min_h(mut self, value: u32) -> Self {
        self.min_h = Some(value);
        self
    }

    #[doc = " Set maximum height."]
    pub const fn max_h(mut self, value: u32) -> Self {
        self.max_h = Some(value);
        self
    }

    #[doc = " Set width as percentage of parent (1-100)."]
    pub const fn w_pct(mut self, value: u8) -> Self {
        self.w_pct = Some(value);
        self
    }

    #[doc = " Set height as percentage of parent (1-100)."]
    pub const fn h_pct(mut self, value: u8) -> Self {
        self.h_pct = Some(value);
        self
    }

    #[doc = " Set a theme-aware background color that resolves at apply time."]
    pub const fn theme_bg(mut self, color: ThemeColor) -> Self {
        self.theme_bg = Some(color);
        self
    }

    #[doc = " Set a theme-aware text color that resolves at apply time."]
    pub const fn theme_text_color(mut self, color: ThemeColor) -> Self {
        self.theme_text_color = Some(color);
        self
    }

    #[doc = " Set a theme-aware border foreground color that resolves at apply time."]
    pub const fn theme_border_fg(mut self, color: ThemeColor) -> Self {
        self.theme_border_fg = Some(color);
        self
    }

    #[doc = " Background while hovered (CSS `:hover`). See"]
    #[doc = " [`ContainerBuilder::hover_bg`](crate::ContainerBuilder::hover_bg)."]
    pub const fn hover_bg(mut self, color: Color) -> Self {
        self.hover_bg = Some(color);
        self
    }

    #[doc = " Default child text color while hovered."]
    pub const fn hover_fg(mut self, color: Color) -> Self {
        self.hover_fg = Some(color);
        self
    }

    #[doc = " Border color while hovered."]
    pub const fn hover_border_fg(mut self, color: Color) -> Self {
        self.hover_border_fg = Some(color);
        self
    }

    #[doc = " Background while the container is the focused slot (CSS `:focus`)."]
    pub const fn focus_bg(mut self, color: Color) -> Self {
        self.focus_bg = Some(color);
        self
    }

    #[doc = " Default child text color while focused."]
    pub const fn focus_fg(mut self, color: Color) -> Self {
        self.focus_fg = Some(color);
        self
    }

    #[doc = " Border color while focused."]
    pub const fn focus_border_fg(mut self, color: Color) -> Self {
        self.focus_border_fg = Some(color);
        self
    }

    #[doc = " Background while focus is inside the container (CSS `:focus-within`)."]
    pub const fn focus_within_bg(mut self, color: Color) -> Self {
        self.focus_within_bg = Some(color);
        self
    }

    #[doc = " Border color while focus is inside the container."]
    pub const fn focus_within_border_fg(mut self, color: Color) -> Self {
        self.focus_within_border_fg = Some(color);
        self
    }

    #[doc = " Background while pressed (CSS `:active`)."]
    pub const fn active_bg(mut self, color: Color) -> Self {
        self.active_bg = Some(color);
        self
    }

    #[doc = " Default child text color while pressed."]
    pub const fn active_fg(mut self, color: Color) -> Self {
        self.active_fg = Some(color);
        self
    }

    #[doc = " Border color while pressed."]
    pub const fn active_border_fg(mut self, color: Color) -> Self {
        self.active_border_fg = Some(color);
        self
    }
}

#[derive(Debug, Clone, Copy, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
#[doc = " Per-widget color overrides that fall back to the active theme."]
#[must_use = "builder methods return a new value; bind or pass it"]
pub struct WidgetColors {
    #[doc = " Foreground color override."]
    pub fg: Option<Color>,
    #[doc = " Background color override."]
    pub bg: Option<Color>,
    #[doc = " Border color override."]
    pub border: Option<Color>,
    #[doc = " Accent color override."]
    pub accent: Option<Color>,
    #[doc = " Theme-aware foreground (takes precedence over [`Self::fg`])."]
    pub theme_fg: Option<ThemeColor>,
    #[doc = " Theme-aware background (takes precedence over [`Self::bg`])."]
    pub theme_bg: Option<ThemeColor>,
    #[doc = " Theme-aware border (takes precedence over [`Self::border`])."]
    pub theme_border: Option<ThemeColor>,
    #[doc = " Theme-aware accent (takes precedence over [`Self::accent`])."]
    pub theme_accent: Option<ThemeColor>,
}

impl WidgetColors {
    #[doc = " Create a new WidgetColors with all fields set to None (theme defaults)."]
    pub const fn new() -> Self {
        Self {
            fg: None,
            bg: None,
            border: None,
            accent: None,
            theme_fg: None,
            theme_bg: None,
            theme_border: None,
            theme_accent: None,
        }
    }

    #[doc = " Set the foreground color override."]
    pub const fn fg(mut self, color: Color) -> Self {
        self.fg = Some(color);
        self
    }

    #[doc = " Set the background color override."]
    pub const fn bg(mut self, color: Color) -> Self {
        self.bg = Some(color);
        self
    }

    #[doc = " Set the border color override."]
    pub const fn border(mut self, color: Color) -> Self {
        self.border = Some(color);
        self
    }

    #[doc = " Set the accent color override."]
    pub const fn accent(mut self, color: Color) -> Self {
        self.accent = Some(color);
        self
    }

    #[doc = " Set a theme-aware foreground color."]
    pub const fn theme_fg(mut self, color: ThemeColor) -> Self {
        self.theme_fg = Some(color);
        self
    }

    #[doc = " Set a theme-aware background color."]
    pub const fn theme_bg(mut self, color: ThemeColor) -> Self {
        self.theme_bg = Some(color);
        self
    }

    #[doc = " Set a theme-aware border color."]
    pub const fn theme_border(mut self, color: ThemeColor) -> Self {
        self.theme_border = Some(color);
        self
    }

    #[doc = " Set a theme-aware accent color."]
    pub const fn theme_accent(mut self, color: ThemeColor) -> Self {
        self.theme_accent = Some(color);
        self
    }

    #[doc = " Resolve the foreground color, preferring theme color, then literal, then fallback."]
    pub fn resolve_fg(&self, theme: &Theme, fallback: Color) -> Color {
        self.theme_fg
            .map(|tc| theme.resolve(tc))
            .or(self.fg)
            .unwrap_or(fallback)
    }

    #[doc = " Resolve the background color, preferring theme color, then literal, then fallback."]
    pub fn resolve_bg(&self, theme: &Theme, fallback: Color) -> Color {
        self.theme_bg
            .map(|tc| theme.resolve(tc))
            .or(self.bg)
            .unwrap_or(fallback)
    }

    #[doc = " Resolve the border color, preferring theme color, then literal, then fallback."]
    pub fn resolve_border(&self, theme: &Theme, fallback: Color) -> Color {
        self.theme_border
            .map(|tc| theme.resolve(tc))
            .or(self.border)
            .unwrap_or(fallback)
    }

    #[doc = " Resolve the accent color, preferring theme color, then literal, then fallback."]
    pub fn resolve_accent(&self, theme: &Theme, fallback: Color) -> Color {
        self.theme_accent
            .map(|tc| theme.resolve(tc))
            .or(self.accent)
            .unwrap_or(fallback)
    }
}

#[doc = " Default widget colors applied to all instances of a widget type."]
#[derive(Debug, Clone, Copy, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
#[must_use = "builder methods return a new value; bind or pass it"]
pub struct WidgetTheme {
    #[doc = " Default colors for buttons."]
    pub button: WidgetColors,
    #[doc = " Default colors for tables."]
    pub table: WidgetColors,
    #[doc = " Default colors for lists."]
    pub list: WidgetColors,
    #[doc = " Default colors for tabs."]
    pub tabs: WidgetColors,
    #[doc = " Default colors for select dropdowns."]
    pub select: WidgetColors,
    #[doc = " Default colors for radio groups."]
    pub radio: WidgetColors,
    #[doc = " Default colors for checkboxes."]
    pub checkbox: WidgetColors,
    #[doc = " Default colors for toggles."]
    pub toggle: WidgetColors,
    #[doc = " Default colors for text inputs."]
    pub text_input: WidgetColors,
    #[doc = " Default colors for color pickers."]
    pub color_picker: WidgetColors,
}

impl WidgetTheme {
    #[doc = " Create a WidgetTheme with all defaults (no overrides)."]
    pub const fn new() -> Self {
        Self {
            button: WidgetColors::new(),
            table: WidgetColors::new(),
            list: WidgetColors::new(),
            tabs: WidgetColors::new(),
            select: WidgetColors::new(),
            radio: WidgetColors::new(),
            checkbox: WidgetColors::new(),
            toggle: WidgetColors::new(),
            text_input: WidgetColors::new(),
            color_picker: WidgetColors::new(),
        }
    }

    #[doc = " Set default button colors."]
    pub const fn button(mut self, colors: WidgetColors) -> Self {
        self.button = colors;
        self
    }

    #[doc = " Set default table colors."]
    pub const fn table(mut self, colors: WidgetColors) -> Self {
        self.table = colors;
        self
    }

    #[doc = " Set default list colors."]
    pub const fn list(mut self, colors: WidgetColors) -> Self {
        self.list = colors;
        self
    }

    #[doc = " Set default tabs colors."]
    pub const fn tabs(mut self, colors: WidgetColors) -> Self {
        self.tabs = colors;
        self
    }

    #[doc = " Set default select colors."]
    pub const fn select(mut self, colors: WidgetColors) -> Self {
        self.select = colors;
        self
    }

    #[doc = " Set default radio colors."]
    pub const fn radio(mut self, colors: WidgetColors) -> Self {
        self.radio = colors;
        self
    }

    #[doc = " Set default checkbox colors."]
    pub const fn checkbox(mut self, colors: WidgetColors) -> Self {
        self.checkbox = colors;
        self
    }

    #[doc = " Set default toggle colors."]
    pub const fn toggle(mut self, colors: WidgetColors) -> Self {
        self.toggle = colors;
        self
    }

    #[doc = " Set default text input colors."]
    pub const fn text_input(mut self, colors: WidgetColors) -> Self {
        self.text_input = colors;
        self
    }

    #[doc = " Set default color picker colors."]
    pub const fn color_picker(mut self, colors: WidgetColors) -> Self {
        self.color_picker = colors;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_new_is_default() {
        let style = Style::new();
        assert_eq!(style.fg, None);
        assert_eq!(style.bg, None);
        assert_eq!(style.modifiers, Modifiers::NONE);
        assert_eq!(style, Style::default());
    }

    #[test]
    fn style_bold_and_fg_set_expected_fields() {
        let style = Style::new().bold().fg(Color::Red);
        assert_eq!(style.fg, Some(Color::Red));
        assert_eq!(style.bg, None);
        assert!(style.modifiers.contains(Modifiers::BOLD));
    }

    #[test]
    fn style_multiple_modifiers_accumulate() {
        let style = Style::new().italic().underline().dim();
        assert!(style.modifiers.contains(Modifiers::ITALIC));
        assert!(style.modifiers.contains(Modifiers::UNDERLINE));
        assert!(style.modifiers.contains(Modifiers::DIM));
    }

    #[test]
    fn modifiers_blink_overline_occupy_high_bits() {
        assert_eq!(Modifiers::BLINK.0, 1 << 6);
        assert_eq!(Modifiers::OVERLINE.0, 1 << 7);
        let existing = [
            Modifiers::BOLD,
            Modifiers::DIM,
            Modifiers::ITALIC,
            Modifiers::UNDERLINE,
            Modifiers::REVERSED,
            Modifiers::STRIKETHROUGH,
        ];
        for m in existing {
            assert_eq!(m.0 & Modifiers::BLINK.0, 0);
            assert_eq!(m.0 & Modifiers::OVERLINE.0, 0);
        }
        assert_eq!(Modifiers::BLINK.0 & Modifiers::OVERLINE.0, 0);
    }

    #[test]
    fn style_blink_and_overline_accumulate() {
        let style = Style::new().blink().overline();
        assert!(style.modifiers.contains(Modifiers::BLINK));
        assert!(style.modifiers.contains(Modifiers::OVERLINE));
    }

    #[test]
    fn underline_style_default_is_straight() {
        assert_eq!(UnderlineStyle::default(), UnderlineStyle::Straight);
        let s = Style::default();
        assert_eq!(s.underline_style, UnderlineStyle::Straight);
        assert_eq!(s.underline_color, None);
    }

    #[test]
    fn underline_color_sets_field_and_implies_underline() {
        let s = Style::new().underline_color(Color::Red);
        assert_eq!(s.underline_color, Some(Color::Red));
        assert!(s.modifiers.contains(Modifiers::UNDERLINE));
    }

    #[test]
    fn underline_style_sets_field_and_implies_underline() {
        let s = Style::new().underline_style(UnderlineStyle::Curly);
        assert_eq!(s.underline_style, UnderlineStyle::Curly);
        assert!(s.modifiers.contains(Modifiers::UNDERLINE));
    }

    #[test]
    fn style_repeated_fg_overrides_previous_color() {
        let style = Style::new().fg(Color::Blue).fg(Color::Green);
        assert_eq!(style.fg, Some(Color::Green));
    }

    #[test]
    fn style_repeated_bg_overrides_previous_color() {
        let style = Style::new().bg(Color::Blue).bg(Color::Green);
        assert_eq!(style.bg, Some(Color::Green));
    }

    #[test]
    fn style_override_preserves_existing_modifiers() {
        let style = Style::new().bold().fg(Color::Red).fg(Color::Yellow);
        assert_eq!(style.fg, Some(Color::Yellow));
        assert!(style.modifiers.contains(Modifiers::BOLD));
    }

    #[test]
    fn padding_all_sets_all_sides() {
        let p = Padding::all(3);
        assert_eq!(p.top, 3);
        assert_eq!(p.right, 3);
        assert_eq!(p.bottom, 3);
        assert_eq!(p.left, 3);
    }

    #[test]
    fn padding_xy_sets_axis_values() {
        let p = Padding::xy(4, 2);
        assert_eq!(p.top, 2);
        assert_eq!(p.bottom, 2);
        assert_eq!(p.left, 4);
        assert_eq!(p.right, 4);
    }

    #[test]
    fn padding_new_and_totals_are_correct() {
        let p = Padding::new(1, 2, 3, 4);
        assert_eq!(p.top, 1);
        assert_eq!(p.right, 2);
        assert_eq!(p.bottom, 3);
        assert_eq!(p.left, 4);
        assert_eq!(p.horizontal(), 6);
        assert_eq!(p.vertical(), 4);
    }

    #[test]
    fn margin_all_and_xy_are_correct() {
        let all = Margin::all(5);
        assert_eq!(all, Margin::new(5, 5, 5, 5));

        let xy = Margin::xy(7, 1);
        assert_eq!(xy.top, 1);
        assert_eq!(xy.bottom, 1);
        assert_eq!(xy.left, 7);
        assert_eq!(xy.right, 7);
    }

    #[test]
    fn margin_new_and_totals_are_correct() {
        let m = Margin::new(2, 4, 6, 8);
        assert_eq!(m.horizontal(), 12);
        assert_eq!(m.vertical(), 8);
    }

    #[test]
    fn constraints_min_max_builder_sets_values() {
        let c = Constraints::default()
            .min_w(10)
            .max_w(40)
            .min_h(5)
            .max_h(20);
        assert_eq!(c.min_width(), Some(10));
        assert_eq!(c.max_width(), Some(40));
        assert_eq!(c.min_height(), Some(5));
        assert_eq!(c.max_height(), Some(20));
        assert_eq!(c.width, WidthSpec::MinMax { min: 10, max: 40 });
    }

    #[test]
    fn constraints_percentage_builder_sets_values() {
        let c = Constraints::default().w_pct(50).h_pct(80);
        assert_eq!(c.width_pct(), Some(50));
        assert_eq!(c.height_pct(), Some(80));
        assert_eq!(c.width, WidthSpec::Pct(50));
        assert_eq!(c.height, HeightSpec::Pct(80));
    }

    #[test]
    fn constraints_default_is_auto() {
        let c = Constraints::default();
        assert_eq!(c.width, WidthSpec::Auto);
        assert_eq!(c.height, HeightSpec::Auto);
    }

    #[test]
    fn constraints_fixed_w_h() {
        let c = Constraints::default().w(20).h(10);
        assert_eq!(c.width, WidthSpec::Fixed(20));
        assert_eq!(c.height, HeightSpec::Fixed(10));
        assert_eq!(c.min_width(), Some(20));
        assert_eq!(c.max_width(), Some(20));
    }

    #[test]
    fn constraints_size_24_bytes() {
        assert_eq!(std::mem::size_of::<Constraints>(), 24);
    }

    #[test]
    fn constraints_set_min_width_promotes_to_minmax() {
        let mut c = Constraints::default();
        c.set_min_width(Some(10));
        assert_eq!(
            c.width,
            WidthSpec::MinMax {
                min: 10,
                max: u32::MAX,
            }
        );
        c.set_max_width(Some(40));
        assert_eq!(c.width, WidthSpec::MinMax { min: 10, max: 40 });
    }

    #[test]
    fn constraints_w_ratio_builder() {
        let c = Constraints::default().w_ratio(1, 3);
        assert_eq!(c.width, WidthSpec::Ratio(1, 3));
    }

    #[test]
    fn border_sides_all_has_both_axes() {
        let sides = BorderSides::all();
        assert!(sides.top && sides.right && sides.bottom && sides.left);
        assert!(sides.has_horizontal());
        assert!(sides.has_vertical());
    }

    #[test]
    fn border_sides_none_has_no_axes() {
        let sides = BorderSides::none();
        assert!(!sides.top && !sides.right && !sides.bottom && !sides.left);
        assert!(!sides.has_horizontal());
        assert!(!sides.has_vertical());
    }

    #[test]
    fn border_sides_horizontal_only() {
        let sides = BorderSides::horizontal();
        assert!(sides.top);
        assert!(sides.bottom);
        assert!(!sides.left);
        assert!(!sides.right);
        assert!(sides.has_horizontal());
        assert!(!sides.has_vertical());
    }

    #[test]
    fn border_sides_vertical_only() {
        let sides = BorderSides::vertical();
        assert!(!sides.top);
        assert!(!sides.bottom);
        assert!(sides.left);
        assert!(sides.right);
        assert!(!sides.has_horizontal());
        assert!(sides.has_vertical());
    }

    #[test]
    fn container_style_new_is_empty() {
        let s = ContainerStyle::new();
        assert_eq!(s.border, None);
        assert_eq!(s.bg, None);
        assert_eq!(s.padding, None);
        assert_eq!(s.margin, None);
        assert_eq!(s.gap, None);
        assert_eq!(s.align, None);
        assert_eq!(s.justify, None);
    }

    #[test]
    fn container_style_const_construction_and_fields() {
        const CARD: ContainerStyle = ContainerStyle::new()
            .border(Border::Rounded)
            .border_sides(BorderSides::horizontal())
            .p(2)
            .m(1)
            .gap(3)
            .align(Align::Center)
            .justify(Justify::SpaceBetween)
            .w(60)
            .h(20);

        assert_eq!(CARD.border, Some(Border::Rounded));
        assert_eq!(CARD.border_sides, Some(BorderSides::horizontal()));
        assert_eq!(CARD.padding, Some(Padding::all(2)));
        assert_eq!(CARD.margin, Some(Margin::all(1)));
        assert_eq!(CARD.gap, Some(3));
        assert_eq!(CARD.align, Some(Align::Center));
        assert_eq!(CARD.justify, Some(Justify::SpaceBetween));
        assert_eq!(CARD.w, Some(60));
        assert_eq!(CARD.h, Some(20));
    }

    #[test]
    fn widget_colors_new_is_empty() {
        let colors = WidgetColors::new();
        assert_eq!(colors.fg, None);
        assert_eq!(colors.bg, None);
        assert_eq!(colors.border, None);
        assert_eq!(colors.accent, None);

        let defaults = WidgetColors::default();
        assert_eq!(defaults.fg, None);
        assert_eq!(defaults.bg, None);
        assert_eq!(defaults.border, None);
        assert_eq!(defaults.accent, None);
    }

    #[test]
    fn widget_colors_builder_sets_all_fields() {
        let colors = WidgetColors::new()
            .fg(Color::White)
            .bg(Color::Black)
            .border(Color::Cyan)
            .accent(Color::Yellow);

        assert_eq!(colors.fg, Some(Color::White));
        assert_eq!(colors.bg, Some(Color::Black));
        assert_eq!(colors.border, Some(Color::Cyan));
        assert_eq!(colors.accent, Some(Color::Yellow));
    }

    #[test]
    fn align_default_is_start() {
        assert_eq!(Align::default(), Align::Start);
    }

    #[test]
    fn justify_default_is_start() {
        assert_eq!(Justify::default(), Justify::Start);
    }

    #[test]
    fn align_and_justify_variants_are_distinct() {
        assert_ne!(Align::Start, Align::Center);
        assert_ne!(Align::Center, Align::End);

        assert_ne!(Justify::Start, Justify::Center);
        assert_ne!(Justify::Center, Justify::End);
        assert_ne!(Justify::SpaceBetween, Justify::SpaceAround);
        assert_ne!(Justify::SpaceAround, Justify::SpaceEvenly);
    }
}
