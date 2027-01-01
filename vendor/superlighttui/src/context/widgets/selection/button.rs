use super::*;

struct ButtonLook {
    bracketed: bool,
    label_style: Style,
    bg_color: Option<Color>,
    border: Option<Border>,
    border_style: Style,
    centered: bool,
}

fn button_look(
    theme: &Theme,
    variant: Option<ButtonVariant>,
    colors: &WidgetColors,
    focused: bool,
    hovered: bool,
) -> ButtonLook {
    let Some(variant) = variant else {
        let base_fg = colors.fg.unwrap_or(theme.text);
        let accent = colors.accent.unwrap_or(theme.accent);
        let base_bg = colors.bg.unwrap_or(theme.surface_hover);
        let label_style = if focused {
            Style::new().fg(accent).bold()
        } else if hovered {
            Style::new().fg(accent)
        } else {
            Style::new().fg(base_fg)
        };
        return ButtonLook {
            bracketed: true,
            label_style,
            bg_color: (colors.bg.is_some() || hovered || focused).then_some(base_bg),
            border: None,
            border_style: Style::new().fg(colors.border.unwrap_or(theme.border)),
            centered: false,
        };
    };

    let active = hovered || focused;
    let surface_bg = if colors.bg.is_some() {
        colors.bg
    } else {
        active.then_some(theme.surface_hover)
    };
    let hover_bg = active.then_some(theme.surface_hover);
    let focus_fg = colors.accent.unwrap_or(theme.primary);
    let hover_fg = colors.accent.unwrap_or(theme.accent);
    let plain = |base: Color| {
        if focused {
            Style::new().fg(focus_fg).bold()
        } else if hovered {
            Style::new().fg(hover_fg)
        } else {
            Style::new().fg(base)
        }
    };
    let filled = |fill: Color, hover_fill: Color| {
        let text = colors.fg.unwrap_or(theme.bg);
        if focused {
            Style::new().fg(text).bg(fill).bold()
        } else if hovered {
            Style::new().fg(text).bg(hover_fill)
        } else {
            Style::new().fg(text).bg(fill)
        }
    };
    let look = |bracketed, label_style, bg_color| ButtonLook {
        bracketed,
        label_style,
        bg_color,
        border: None,
        border_style: Style::new(),
        centered: true,
    };
    match variant {
        ButtonVariant::Primary => look(
            false,
            filled(
                colors.bg.unwrap_or(theme.primary),
                colors.accent.unwrap_or(theme.accent),
            ),
            hover_bg,
        ),
        ButtonVariant::Danger => look(
            false,
            filled(
                colors.bg.unwrap_or(theme.error),
                colors.accent.unwrap_or(theme.warning),
            ),
            hover_bg,
        ),
        ButtonVariant::Outline => {
            let border_color = if focused {
                focus_fg
            } else if hovered {
                hover_fg
            } else {
                colors.border.unwrap_or(theme.border)
            };
            ButtonLook {
                border: Some(Border::Rounded),
                border_style: Style::new().fg(border_color),
                ..look(false, plain(colors.fg.unwrap_or(theme.text)), surface_bg)
            }
        }
        _ => look(true, plain(colors.fg.unwrap_or(theme.text)), surface_bg),
    }
}

fn frame_label(out: &mut String, label: &str, bracketed: bool) {
    out.clear();
    if bracketed {
        out.push_str("[ ");
        out.push_str(label);
        out.push_str(" ]");
    } else {
        out.push(' ');
        out.push_str(label);
        out.push(' ');
    }
}

fn reframe(content: &mut String, bracketed: bool) {
    let was_bracketed = content.starts_with('[');
    if was_bracketed == bracketed {
        return;
    }
    if bracketed {
        content.replace_range(..1, "[ ");
        let end = content.len() - 1;
        content.replace_range(end.., " ]");
    } else {
        content.replace_range(..2, " ");
        let end = content.len() - 2;
        content.replace_range(end.., " ");
    }
}

impl Context {
    #[doc = " Render a clickable button. Activation fires via Enter, Space, or mouse click."]
    pub fn button(&mut self, label: impl Into<String>) -> Button<'_> {
        let colors = self.widget_theme.button;
        self.button_begin(label.into(), colors, None)
    }

    #[doc = " Render a clickable button with custom widget colors."]
    #[deprecated(since = "0.26.0", note = "use `ui.button(label).colors(&colors)`")]
    #[must_use = "a button's only output is its Response: check `.clicked` or chain `.on_click(ui, ..)`"]
    pub fn button_colored(&mut self, label: impl Into<String>, colors: &WidgetColors) -> Response {
        self.button_begin(label.into(), *colors, None).show()
    }

    #[doc = " Render a styled button variant."]
    #[deprecated(since = "0.26.0", note = "use `ui.button(label).variant(variant)`")]
    #[must_use = "a button's only output is its Response: check `.clicked` or chain `.on_click(ui, ..)`"]
    pub fn button_with(&mut self, label: impl Into<String>, variant: ButtonVariant) -> Response {
        self.button(label).variant(variant).show()
    }

    #[doc = " Draw a transparent action with an optional muted shortcut. Both share one hit target."]
    pub fn inline_button(&mut self, shortcut: &str, label: &str, color: Color) -> Response {
        let caption = if shortcut.is_empty() {
            label.to_owned()
        } else {
            format!("{shortcut} {label}")
        };
        self.button_begin(
            caption,
            self.widget_theme.button,
            Some((shortcut.len(), color)),
        )
        .show()
    }

    fn button_begin(
        &mut self,
        label: String,
        colors: WidgetColors,
        inline: Option<(usize, Color)>,
    ) -> Button<'_> {
        let focused = self.register_focusable();
        let mut a11y = self.a11y_begin(focused);
        let (_interaction_id, mut response) = self.begin_widget_interaction(focused);

        let activated = response.clicked
            || self.consume_activation_keys(focused)
            || A11yBegin::take_activate(a11y.as_mut());

        let look = button_look(&self.theme, None, &colors, focused, response.hovered);
        let begin = self.commands.len();
        self.commands
            .push(Command::BeginContainer(BeginContainerArgs {
                direction: Direction::Row,
                gap: 0,
                align: Align::Start,
                align_self: None,
                justify: Justify::Start,
                border: look.border,
                border_sides: BorderSides::all(),
                border_style: look.border_style,
                bg_color: if inline.is_some() {
                    None
                } else {
                    look.bg_color
                },
                padding: Padding::default(),
                margin: Margin::default(),
                constraints: Constraints::default(),
                title: None,
                grow: 0,
                group_name: None,
            }));
        if let Some((hint_len, color)) = inline {
            let (hint, caption) = label.split_at(hint_len);
            let mut style = Style::new().fg(color);
            if focused {
                style = style.bold();
            }
            if response.hovered {
                style = style.underline();
            }
            if hint.is_empty() {
                self.styled(format!(" {caption} "), style);
            } else {
                self.styled(
                    format!(" {hint}"),
                    Style::new().fg(self.theme.text_dim).dim(),
                );
                self.styled(format!("{caption} "), style);
            }
        } else {
            let mut label_text = String::with_capacity(label.len() + 4);
            frame_label(&mut label_text, &label, look.bracketed);
            self.styled(label_text, look.label_style);
        }
        self.commands.push(Command::EndContainer);
        self.rollback.last_text_idx = None;
        if let Some(begin) = a11y {
            self.a11y_end_labelled(begin, A11yRole::Button, &label, None);
        }

        response.clicked = activated;
        Button {
            ctx: self,
            response,
            begin,
            variant: None,
            colors,
            focused,
        }
    }
}

#[doc = " Scoped builder for one button, returned by [`Context::button`]."]
#[must_use = "a button's only output is its Response: check `.clicked`, chain `.on_click(ui, ..)` or call `.show()`"]
pub struct Button<'a> {
    ctx: &'a mut Context,
    response: Response,
    begin: usize,
    variant: Option<ButtonVariant>,
    colors: WidgetColors,
    focused: bool,
}

impl Button<'_> {
    #[doc = " Use a [`ButtonVariant`] look: `Primary` (filled call to action),"]
    #[doc = " `Danger` (filled, destructive), `Outline` (bordered) or `Default`."]
    #[inline]
    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = Some(variant);
        self.restyle();
        self
    }

    #[doc = " Override the theme colors for this button."]
    #[inline]
    pub fn colors(mut self, colors: &WidgetColors) -> Self {
        self.colors = *colors;
        self.restyle();
        self
    }

    #[doc = " Return the button's [`Response`]."]
    #[inline]
    pub fn show(self) -> Response {
        self.response
    }

    fn restyle(&mut self) {
        let look = button_look(
            &self.ctx.theme,
            self.variant,
            &self.colors,
            self.focused,
            self.response.hovered,
        );
        if let Some(Command::BeginContainer(args)) = self.ctx.commands.get_mut(self.begin) {
            args.border = look.border;
            args.border_style = look.border_style;
            args.bg_color = look.bg_color;
            let (align, justify) = if look.centered {
                (Align::Center, Justify::Center)
            } else {
                (Align::Start, Justify::Start)
            };
            args.align = align;
            args.justify = justify;
        }
        if let Some(Command::Text { content, style, .. }) =
            self.ctx.commands.get_mut(self.begin + 1)
        {
            reframe(content, look.bracketed);
            *style = look.label_style;
        }
    }
}

impl std::ops::Deref for Button<'_> {
    type Target = Response;

    #[inline]
    fn deref(&self) -> &Response {
        &self.response
    }
}

#[cfg(test)]
mod tests {
    use super::{frame_label, reframe};

    #[test]
    fn reframe_round_trips_both_frames() {
        let mut s = String::new();
        frame_label(&mut s, "Save", true);
        assert_eq!(s, "[ Save ]");
        reframe(&mut s, false);
        assert_eq!(s, " Save ");
        reframe(&mut s, true);
        assert_eq!(s, "[ Save ]");
        reframe(&mut s, true);
        assert_eq!(s, "[ Save ]");
        frame_label(&mut s, "[x]", false);
        assert_eq!(s, " [x] ");
        reframe(&mut s, true);
        assert_eq!(s, "[ [x] ]");
    }
}
