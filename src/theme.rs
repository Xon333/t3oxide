//! Terminal palette, built-in presets and local theme overrides.
use anyhow::{Context as _, Result, anyhow, bail};
use slt::{ButtonVariant, Color, Context, SyntaxPalette, Theme, WidgetColors};
use std::{collections::BTreeMap, path::Path, str::FromStr};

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
    let raised = Color::Rgb(31, 34, 39);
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
        .surface(raised)
        .surface_hover(Color::Reset)
        .surface_text(Color::LightWhite)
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

pub(crate) fn surface_button(ctx: &mut Context, label: &str, color: Color) -> bool {
    let theme = *ctx.theme();
    let button = ctx.button(label);
    let colors = WidgetColors {
        bg: Some(if theme.selected_bg == Color::Reset {
            theme.bg
        } else {
            theme.surface
        }),
        fg: Some(if button.hovered {
            theme.selected_fg
        } else {
            color
        }),
        accent: Some(theme.surface_hover),
        ..WidgetColors::default()
    };
    button
        .variant(ButtonVariant::Primary)
        .colors(&colors)
        .clicked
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
