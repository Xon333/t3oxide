//! Terminal palette, built-in presets and local theme overrides.
use anyhow::{Context as _, Result, anyhow, bail};
use slt::{Color, Context, SyntaxPalette, Theme};
use std::{collections::BTreeMap, path::Path, str::FromStr};
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Choice {
    #[default]
    RexNative,
    Violet,
    Cyan,
    Lime,
    Custom,
}

impl FromStr for Choice {
    type Err = anyhow::Error;

    fn from_str(name: &str) -> Result<Self> {
        Ok(match name {
            "rex-native" | "terminal" => Self::RexNative,
            "violet" => Self::Violet,
            "cyan" => Self::Cyan,
            "lime" => Self::Lime,
            "custom" => Self::Custom,
            _ => bail!("theme must be rex-native, violet, cyan, lime or custom"),
        })
    }
}

impl Choice {
    pub(crate) const ALL: [Self; 5] = [
        Self::RexNative,
        Self::Violet,
        Self::Cyan,
        Self::Lime,
        Self::Custom,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::RexNative => "rex-native",
            Self::Violet => "violet",
            Self::Cyan => "cyan",
            Self::Lime => "lime",
            Self::Custom => "custom",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::RexNative => "Rex Native",
            Self::Violet => "Violet",
            Self::Cyan => "Cyan",
            Self::Lime => "Lime",
            Self::Custom => "Custom",
        }
    }

    pub(crate) fn description(self) -> &'static str {
        match self {
            Self::RexNative => "Use the terminal foreground, background and ANSI colors",
            Self::Violet => "Lavender accents on a dark base",
            Self::Cyan => "Frost blue accents on a dark base",
            Self::Lime => "Green accents on a dark base",
            Self::Custom => "Read theme.json beside the environment profiles",
        }
    }

    pub(crate) fn load(self, config: &Path) -> Result<Selection> {
        let colors = match self {
            Self::RexNative => rex_native(),
            Self::Violet => preset(Theme::catppuccin()),
            Self::Cyan => preset(Theme::nord()),
            Self::Lime => {
                let dark = Theme::one_dark();
                preset(
                    Theme::builder_from(dark)
                        .primary(dark.success)
                        .selected_bg(dark.success)
                        .build(),
                )
            }
            Self::Custom => {
                let path = config.with_file_name("theme.json");
                custom(&path).map_err(|error| anyhow!("{error:#} ({})", path.display()))?
            }
        };
        Ok(Selection {
            choice: self,
            colors,
        })
    }
}

pub(crate) struct Selection {
    pub(crate) choice: Choice,
    pub(crate) colors: Theme,
}

impl Default for Selection {
    fn default() -> Self {
        Self {
            choice: Choice::RexNative,
            colors: rex_native(),
        }
    }
}

fn preset(base: Theme) -> Theme {
    Theme::builder_from(base)
        .selection_bg(base.selected_bg)
        .selected_bg(base.surface_hover)
        .selected_fg(base.text)
        .surface_text(base.text)
        .build()
}

fn rex_native() -> Theme {
    // Let Rex supply the default canvas and resolve the ANSI foreground slots.
    Theme::builder()
        .primary(Color::LightCyan)
        .secondary(Color::LightBlue)
        .accent(Color::LightMagenta)
        .text(Color::Reset)
        .text_dim(Color::White)
        .border(Color::DarkGray)
        .bg(Color::Reset)
        .success(Color::LightGreen)
        .warning(Color::LightYellow)
        .error(Color::LightRed)
        .selected_bg(Color::Reset)
        .selected_fg(Color::Reset)
        .selection_bg(Color::DarkGray)
        .surface(Color::Reset)
        .surface_hover(Color::Reset)
        .surface_text(Color::Reset)
        .syntax(SyntaxPalette {
            keyword: Color::Magenta,
            string: Color::Green,
            number: Color::Yellow,
            function: Color::Cyan,
            macro_: Color::Red,
            type_: Color::Blue,
            constant: Color::LightGreen,
            property: Color::LightBlue,
            tag: Color::LightMagenta,
        })
        .build()
}

/// Keep floating cards distinct when Rex owns the canvas and ANSI palette.
pub(crate) fn floating_card_theme(mut theme: Theme) -> Theme {
    if theme.bg == Color::Reset && theme.surface == Color::Reset {
        theme.surface = Color::Black;
        theme.surface_text = Color::LightWhite;
        theme.text = Color::White;
        theme.selected_fg = Color::LightWhite;
        theme.selected_bg = theme.surface;
        theme.surface_hover = theme.surface;
    }
    theme
}

/// Measure the visible label and both cells of SLT button padding.
pub(crate) fn surface_button_width(label: &str) -> usize {
    label.width() + 2
}

/// Draw a compact, focusable action on the current terminal canvas.
pub(crate) fn surface_button(ctx: &mut Context, label: &str, color: Color) -> bool {
    let (hint, caption) = label
        .split_once(' ')
        .filter(|(hint, _)| {
            matches!(
                *hint,
                "F1" | "F2" | "F3" | "F4" | "F5" | "/" | "?" | "^⏎" | "⌘B"
            )
        })
        .unwrap_or(("", label));
    ctx.inline_button(hint, caption, color).clicked
}

fn custom(path: &Path) -> Result<Theme> {
    let overrides: BTreeMap<String, String> =
        serde_json::from_slice(&crate::config::read_bounded(path, 8 * 1024)?)?;
    let mut theme = rex_native();
    if overrides.contains_key("selected_bg") || overrides.contains_key("selected_fg") {
        theme.selection_bg = None;
    }
    for (role, value) in overrides {
        let color = match role.as_str() {
            "primary" => &mut theme.primary,
            "secondary" => &mut theme.secondary,
            "accent" => &mut theme.accent,
            "text" => &mut theme.text,
            "text_dim" => &mut theme.text_dim,
            "border" => &mut theme.border,
            "bg" => &mut theme.bg,
            "success" => &mut theme.success,
            "warning" => &mut theme.warning,
            "error" => &mut theme.error,
            "selected_bg" => &mut theme.selected_bg,
            "selected_fg" => &mut theme.selected_fg,
            "surface" => &mut theme.surface,
            "surface_hover" => &mut theme.surface_hover,
            "surface_text" => &mut theme.surface_text,
            _ => bail!("unknown color role {role}"),
        };
        *color = value
            .parse()
            .with_context(|| format!("invalid color for {role}"))?;
    }
    Ok(theme)
}

#[cfg(test)]
mod tests {
    use super::*;
    use slt::{EventBuilder, KeyCode, TestBackend};

    #[test]
    fn button_hits_cover_keycap_label_and_padding_only() {
        let mut backend = TestBackend::new(23, 3);
        let label = "^⏎ Run";
        let draw = |ctx: &mut Context| {
            let mut fired = (false, false);
            ctx.container().gap(1).row(|ctx| {
                fired.0 = surface_button(ctx, label, ctx.theme().primary);
                fired.1 = surface_button(ctx, "Backlog", ctx.theme().primary);
            });
            fired
        };
        backend.render(|ctx| {
            assert_eq!(draw(ctx), (false, false));
        });
        let (x, y) = backend
            .find_text(label)
            .expect("keycap and action are visible");
        assert_eq!(x, 1, "leading padding occupies one cell");
        backend.assert_styled_contains("^⏎", |s| s.modifiers.contains(slt::Modifiers::DIM));
        backend.assert_styled_contains("Run", |s| !s.modifiers.contains(slt::Modifiers::DIM));
        backend.assert_not_contains("[ ^⏎ Run ]");
        let edge = surface_button_width(label) as u32;
        for (column, expected) in [
            (0, (true, false)),
            (edge - 1, (true, false)),
            (edge, (false, false)),
            (edge + 1, (false, true)),
        ] {
            backend.run_with_events(EventBuilder::new().click(column, y).build(), |ctx| {
                assert_eq!(draw(ctx), expected, "click at column {column}");
            });
        }
        for code in [KeyCode::Enter, KeyCode::Char(' ')] {
            backend.run_with_events(EventBuilder::new().key_code(code).build(), |ctx| {
                assert_eq!(
                    draw(ctx),
                    (false, true),
                    "focused button activates from the keyboard"
                );
            });
        }
    }
}
