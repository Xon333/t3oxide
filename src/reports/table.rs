//! Pane-width table layout shared by transcripts and reports.
use super::{Context, Event, Options, Parser, Style, Tag, TagEnd, UnicodeWidthStr};

fn table_rows(markdown: &str) -> Vec<Vec<&str>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    for (event, range) in Parser::new_ext(markdown, Options::ENABLE_TABLES).into_offset_iter() {
        match event {
            Event::Start(Tag::TableCell) => row.push(markdown[range].trim()),
            Event::End(TagEnd::TableHead | TagEnd::TableRow) => rows.push(std::mem::take(&mut row)),
            _ => {}
        }
    }
    rows
}

#[derive(Debug)]
pub(super) enum Table {
    Grid(ratatui::text::Text<'static>),
    LinkedGrid {
        rows: Vec<Vec<String>>,
        widths: Vec<usize>,
        align: Vec<pulldown_cmark::Alignment>,
    },
    Records(Vec<Vec<String>>),
}

impl Table {
    pub(super) fn prepare(markdown: &str, width: u32) -> Self {
        let mut align = Vec::new();
        let mut links = false;
        for event in Parser::new_ext(markdown, Options::ENABLE_TABLES) {
            match event {
                Event::Start(Tag::Table(a)) => align = a,
                Event::Start(Tag::Link { .. }) => links = true,
                _ => {}
            }
        }
        let rows = table_rows(markdown);
        let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
        let mut widths = vec![0; columns];
        for row in &rows {
            for (index, cell) in row.iter().enumerate() {
                let label = cell_label(cell);
                widths[index] = widths[index].max(UnicodeWidthStr::width(label.as_str()));
            }
        }
        let natural = widths.iter().sum::<usize>() + columns * 3 + 1;
        let owned_rows = || {
            rows.iter()
                .map(|row| row.iter().map(|s| s.to_string()).collect())
                .collect()
        };
        if links && natural <= width as usize {
            return Self::LinkedGrid {
                rows: owned_rows(),
                widths,
                align,
            };
        }
        // If even short words would wrap into slivers, show one labelled field per line.
        let readable = widths.iter().map(|w| (*w).min(8)).sum::<usize>() + columns * 3 + 1;
        if links || readable > width as usize {
            return Self::Records(owned_rows());
        }
        let options = tui_markdown::Options::new(TableStyles)
            .table_width(u16::try_from(width).unwrap_or(u16::MAX))
            .table_row_dividers(natural > width as usize);
        let text = tui_markdown::from_str_with_options(markdown, &options);
        if text.width() > width as usize {
            Self::Records(owned_rows())
        } else {
            let lines = text
                .lines
                .into_iter()
                .map(|line| {
                    ratatui::text::Line::from(
                        line.spans
                            .into_iter()
                            .map(|span| {
                                ratatui::text::Span::styled(span.content.into_owned(), span.style)
                            })
                            .collect::<Vec<_>>(),
                    )
                })
                .collect::<Vec<_>>();
            Self::Grid(lines.into())
        }
    }

    pub(super) fn draw(&self, ctx: &mut Context, width: u32) {
        match self {
            Self::Grid(text) => draw_grid(ctx, text),
            Self::Records(rows) => {
                if let Some(header) = rows.first() {
                    if rows.len() == 1 {
                        for cell in header {
                            ctx.markdown(cell);
                        }
                    }
                    for (i, row) in rows.iter().skip(1).enumerate() {
                        if i > 0 {
                            ctx.text(" ");
                        }
                        for (label, cell) in header.iter().zip(row) {
                            if !label.is_empty() {
                                ctx.markdown(label);
                            }
                            ctx.container().pl(1).w(width).col(|ctx| {
                                ctx.markdown(cell);
                            });
                        }
                    }
                }
            }
            Self::LinkedGrid {
                rows,
                widths,
                align,
            } => {
                for (index, row) in rows.iter().enumerate() {
                    ctx.row(|ctx| {
                        for (col, cell) in row.iter().enumerate() {
                            let space = widths[col].saturating_sub(cell_label(cell).width());
                            let pad = match align.get(col) {
                                Some(pulldown_cmark::Alignment::Right) => space,
                                Some(pulldown_cmark::Alignment::Center) => space / 2,
                                _ => 0,
                            };
                            ctx.container()
                                .w(widths[col] as u32 + 3)
                                .pl(pad as u32 + 1)
                                .col(|ctx| {
                                    ctx.markdown(cell);
                                });
                        }
                    });
                    if index == 0 {
                        ctx.text("─".repeat(widths.iter().sum::<usize>() + widths.len() * 3))
                            .dim();
                    }
                }
            }
        }
    }
}
fn cell_label(cell: &str) -> String {
    Parser::new(cell)
        .filter_map(|event| match event {
            Event::Text(text) | Event::Code(text) => Some(text),
            _ => None,
        })
        .fold(String::new(), |mut value, text| {
            value.push_str(&text);
            value
        })
}
fn draw_grid(ctx: &mut Context, text: &ratatui::text::Text<'_>) {
    use ratatui::style::Modifier;
    for line in &text.lines {
        if line.spans.is_empty() {
            ctx.text(" ");
        } else {
            ctx.line(|ctx| {
                for span in &line.spans {
                    let mut style = Style::new().fg(ctx.theme().text);
                    for (source, target) in [
                        (Modifier::BOLD, slt::Modifiers::BOLD),
                        (Modifier::ITALIC, slt::Modifiers::ITALIC),
                        (Modifier::DIM, slt::Modifiers::DIM),
                        (Modifier::UNDERLINED, slt::Modifiers::UNDERLINE),
                        (Modifier::CROSSED_OUT, slt::Modifiers::STRIKETHROUGH),
                    ] {
                        if span.style.add_modifier.contains(source) {
                            style.modifiers |= target;
                        }
                    }
                    ctx.styled(span.content.as_ref(), style);
                }
            });
        }
    }
}

#[derive(Clone)]
struct TableStyles;

impl tui_markdown::StyleSheet for TableStyles {
    fn table_border(&self) -> ratatui::style::Style {
        ratatui::style::Style::new().add_modifier(ratatui::style::Modifier::DIM)
    }
    fn code(&self) -> ratatui::style::Style {
        ratatui::style::Style::new()
    }
}
