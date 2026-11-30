//! Terminal palette, built-in presets and local theme overrides.
use anyhow::{Context, Result, anyhow, bail};
use slt::{Color, SyntaxPalette, Theme};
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
            Self::Violet => Theme::catppuccin(),
            Self::Cyan => Theme::nord(),
            Self::Lime => {
                let dark = Theme::one_dark();
                Theme::builder_from(dark)
                    .primary(dark.success)
                    .selected_bg(dark.success)
                    .selected_fg(dark.bg)
                    .build()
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

fn rex_native() -> Theme {
    Theme::builder()
        .primary(Color::Cyan)
        .secondary(Color::LightBlue)
        .accent(Color::LightCyan)
        .text(Color::Reset)
        .text_dim(Color::Reset)
        .border(Color::Reset)
        .bg(Color::Reset)
        .success(Color::Green)
        .warning(Color::Yellow)
        .error(Color::Red)
        .selected_bg(Color::Cyan)
        .selected_fg(Color::Black)
        .surface(Color::Reset)
        .surface_hover(Color::Reset)
        .surface_text(Color::Reset)
        .syntax(SyntaxPalette {
            keyword: Color::Magenta,
            string: Color::Green,
            number: Color::Yellow,
            function: Color::Cyan,
            macro_: Color::Magenta,
            type_: Color::Cyan,
            constant: Color::Yellow,
            property: Color::LightBlue,
            tag: Color::LightMagenta,
        })
        .build()
}

fn custom(path: &Path) -> Result<Theme> {
    let overrides: BTreeMap<String, String> =
        serde_json::from_slice(&crate::config::read_bounded(path, 8 * 1024)?)?;
    let mut theme = rex_native();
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
