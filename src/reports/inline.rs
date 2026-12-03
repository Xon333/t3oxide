//! Prepare inline Markdown as one word-wrapped flow. Every run retains its link target.
use super::LinkContext;
use percent_encoding::percent_decode_str;
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd, TextMergeStream};
use slt::{Context, Style, buffer::MAX_OSC8_URL_BYTES};
use std::path::Path;
use unicode_width::UnicodeWidthStr;
use url::Url;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Format {
    bold: bool,
    italic: bool,
    code: bool,
    strike: bool,
    link: Option<usize>,
}

type Runs = Vec<(String, Format)>;

#[derive(Debug, Default)]
pub(super) struct Flow {
    lines: Vec<(String, Runs)>,
    targets: Vec<LinkTarget>,
}

#[derive(Debug)]
struct LinkTarget {
    activation: String,
    preview: Option<String>,
}

impl LinkTarget {
    fn plain(activation: String) -> Self {
        Self {
            activation,
            preview: None,
        }
    }

    fn from_destination(raw: &str, context: &LinkContext, markdown: bool) -> Option<Self> {
        if raw.chars().any(char::is_control) {
            return None;
        }
        let native = if let Some(thread) = raw.strip_prefix("t3-thread://v1/") {
            Some((context.environment.as_ref(), thread, true))
        } else {
            raw.strip_prefix("t3-thread://v2/")
                .and_then(|route| route.split_once('/'))
                .map(|(environment, thread)| (environment, thread, false))
        };
        if let Some((environment, thread, legacy)) = native {
            if !environment.is_empty()
                && crate::domain::valid_id(thread)
                && !environment
                    .chars()
                    .chain(thread.chars())
                    .any(|ch| ch.is_control() || ch.is_whitespace())
            {
                let activation = if legacy && !environment.contains('/') {
                    format!("t3-thread://v2/{environment}/{thread}")
                } else {
                    raw.to_owned()
                };
                let preview = context.web_urls.get(environment).and_then(|base| {
                    if base.as_str().len() + environment.len() + thread.len() + 2
                        > MAX_OSC8_URL_BYTES
                        || [environment, thread]
                            .iter()
                            .any(|id| matches!(*id, "." | ".."))
                    {
                        return None;
                    }
                    let mut url = base.clone();
                    url.path_segments_mut()
                        .ok()?
                        .pop_if_empty()
                        .push(environment)
                        .push(thread);
                    (url.as_str().len() <= MAX_OSC8_URL_BYTES).then(|| url.into())
                });
                return Some(Self {
                    activation,
                    preview,
                });
            }
            return Some(Self::plain(raw.to_owned()));
        }
        if raw.starts_with("//") || has_uri_scheme(raw) {
            return Some(Self::plain(raw.to_owned()));
        }
        if raw.is_empty() || raw.starts_with(['#', '?']) {
            return None;
        }
        // CommonMark unescapes Markdown syntax. Decode URL escapes once for
        // destinations, while bare and code paths already name literal files.
        let path = if markdown {
            percent_decode_str(raw).decode_utf8().ok()?
        } else {
            std::borrow::Cow::Borrowed(raw)
        };
        if path.chars().any(char::is_control) {
            return None;
        }
        let path = Path::new(path.as_ref());
        let url = if raw.starts_with('/') {
            Url::from_file_path(path)
        } else if path.is_relative() {
            Url::from_file_path(Path::new(context.directory.as_deref()?).join(path))
        } else {
            return None;
        }
        .ok()?;
        (url.as_str().len() <= MAX_OSC8_URL_BYTES).then(|| Self::plain(url.into()))
    }
}

fn has_uri_scheme(raw: &str) -> bool {
    raw.split_once(':').is_some_and(|(scheme, _)| {
        let mut bytes = scheme.bytes();
        bytes
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic())
            && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'))
    })
}

impl Flow {
    pub(super) fn prepare(source: &str, width: u32, context: &LinkContext) -> Self {
        let mut flow = Self::default();
        let mut format = Format::default();
        let mut parents = Vec::new();
        let mut lists = Vec::new();
        let mut marker = String::new();
        let mut line = Vec::new();
        let mut paragraph_gap = false;
        let mut in_link = false;
        let events = Parser::new_ext(source, Options::ENABLE_STRIKETHROUGH);
        for event in TextMergeStream::new(events) {
            match event {
                Event::Start(Tag::List(start)) => {
                    if lists.is_empty() && paragraph_gap {
                        flow.lines.push(Default::default());
                        paragraph_gap = false;
                    }
                    lists.push(start);
                }
                Event::End(TagEnd::List(_)) => {
                    lists.pop();
                    paragraph_gap = lists.is_empty();
                    if lists.is_empty() {
                        marker.clear();
                    }
                }
                Event::Start(Tag::Item) => {
                    flow.finish_line(&mut line, &mut marker, width);
                    if lists.len() == 1
                        && flow.lines.last().is_some_and(|(_, runs)| !runs.is_empty())
                    {
                        flow.lines.push(Default::default());
                    }
                    paragraph_gap = false;
                    marker = "  ".repeat(lists.len().saturating_sub(1).min(8));
                    if let Some(Some(ordinal)) = lists.last_mut() {
                        marker.push_str(&format!("{ordinal}. "));
                        *ordinal = ordinal.saturating_add(1);
                    } else {
                        marker.push_str("• ");
                    }
                }
                Event::Start(Tag::Paragraph) if paragraph_gap => {
                    flow.lines.push(Default::default());
                    paragraph_gap = false;
                }
                Event::End(TagEnd::Paragraph) => {
                    flow.finish_line(&mut line, &mut marker, width);
                    paragraph_gap = true;
                }
                Event::End(TagEnd::Item) => {
                    flow.finish_line(&mut line, &mut marker, width);
                    paragraph_gap = lists.is_empty();
                    marker.clear();
                }
                Event::Start(
                    tag @ (Tag::Strong | Tag::Emphasis | Tag::Strikethrough | Tag::Link { .. }),
                ) => {
                    parents.push(format);
                    match tag {
                        Tag::Strong => format.bold = true,
                        Tag::Emphasis => format.italic = true,
                        Tag::Strikethrough => format.strike = true,
                        Tag::Link { dest_url, .. } => {
                            in_link = true;
                            format.link = flow.target(&dest_url, context, true);
                        }
                        _ => unreachable!(),
                    }
                }
                Event::End(
                    end
                    @ (TagEnd::Strong | TagEnd::Emphasis | TagEnd::Strikethrough | TagEnd::Link),
                ) => {
                    if end == TagEnd::Link {
                        in_link = false;
                    }
                    format = parents.pop().unwrap_or_default();
                }
                Event::Text(text) if !in_link => {
                    for word in text.split_inclusive(char::is_whitespace) {
                        let token = word.trim_end();
                        let token = if token.starts_with("t3-thread://") {
                            token
                        } else {
                            let token = token.trim_end_matches(['.', ',', ';', '!', '?']);
                            let unmatched = token
                                .matches(')')
                                .count()
                                .saturating_sub(token.matches('(').count());
                            let trailing = token.len() - token.trim_end_matches(')').len();
                            &token[..token.len() - trailing.min(unmatched)]
                        };
                        if is_bare_target(token) {
                            let linked = Format {
                                link: flow.target(token, context, false),
                                ..format
                            };
                            push(&mut line, token, linked);
                            push(&mut line, &word[token.len()..], format);
                        } else {
                            push(&mut line, word, format);
                        }
                    }
                }
                Event::Code(text) => {
                    let mut code = Format {
                        code: true,
                        ..format
                    };
                    if !in_link && is_absolute_path(&text) {
                        code.link = flow.target(&text, context, false);
                    }
                    push(&mut line, &text, code);
                }
                Event::Text(text) | Event::InlineHtml(text) | Event::Html(text) => {
                    push(&mut line, &text, format)
                }
                Event::HardBreak | Event::SoftBreak => {
                    flow.finish_line(&mut line, &mut marker, width)
                }
                Event::Rule => flow.lines.push((
                    String::new(),
                    vec![("─".repeat(width.min(40) as usize), format)],
                )),
                _ => {}
            }
        }
        flow.finish_line(&mut line, &mut marker, width);
        flow
    }

    fn target(&mut self, raw: &str, context: &LinkContext, markdown: bool) -> Option<usize> {
        let target = LinkTarget::from_destination(raw, context, markdown)?;
        let index = self.targets.len();
        self.targets.push(target);
        Some(index)
    }

    fn finish_line(&mut self, line: &mut Runs, marker: &mut String, width: u32) {
        if line.is_empty() {
            return;
        }
        if marker.width() >= width as usize {
            marker.clear();
        }
        let indent = marker.width();
        for runs in slt::layout::wrap_segments_paragraph(
            line,
            width.saturating_sub(marker.width() as u32).max(1),
        ) {
            self.lines
                .push((std::mem::replace(marker, " ".repeat(indent)), runs));
        }
        line.clear();
    }

    pub(super) fn width(&self) -> usize {
        self.lines
            .iter()
            .map(|(prefix, runs)| {
                prefix.width() + runs.iter().map(|(s, _)| s.width()).sum::<usize>()
            })
            .max()
            .unwrap_or(0)
    }

    pub(super) fn has_links(&self) -> bool {
        !self.targets.is_empty()
    }

    pub(super) fn draw(&self, ctx: &mut Context) {
        let theme = *ctx.theme();
        for (marker, runs) in &self.lines {
            if runs.is_empty() {
                ctx.text(" ");
                continue;
            }
            ctx.line(|ctx| {
                if !marker.is_empty() {
                    ctx.text(marker).fg(theme.secondary);
                }
                for (text, format) in runs {
                    let field = if let Some(target) = format.link {
                        let target = &self.targets[target];
                        ctx.link_with_preview(
                            text,
                            &target.activation,
                            target.preview.as_deref().unwrap_or(&target.activation),
                        )
                        .fg(
                            if target.activation.starts_with("t3-thread:") {
                                theme.accent
                            } else if target.activation.starts_with("file:") {
                                theme.syntax.string
                            } else {
                                theme.secondary
                            },
                        )
                    } else {
                        ctx.styled(
                            text,
                            Style::new().fg(if format.code {
                                theme.syntax.string
                            } else {
                                theme.text
                            }),
                        )
                    };
                    let field = if format.bold { field.bold() } else { field };
                    let field = if format.italic { field.italic() } else { field };
                    if format.strike {
                        field.strikethrough();
                    }
                }
            });
        }
    }
}

fn is_absolute_path(text: &str) -> bool {
    text.strip_prefix('/').is_some_and(|path| {
        !path.starts_with('/')
            && (path.contains('/') || path.contains('.'))
            && !text.chars().any(char::is_control)
    })
}

fn is_bare_target(text: &str) -> bool {
    is_absolute_path(text)
        || ["https://", "http://", "file://", "t3-thread://"]
            .iter()
            .any(|prefix| text.starts_with(prefix))
}

fn push(line: &mut Runs, text: &str, format: Format) {
    if text.is_empty() {
        return;
    }
    if let Some((previous, before)) = line.last_mut() {
        if *before == format {
            previous.push_str(text);
            return;
        }
        if before.link != format.link
            && previous.ends_with(char::is_alphanumeric)
            && text.starts_with(|c: char| c.is_alphanumeric() || c == '&')
        {
            line.push((" ".into(), Format::default()));
        }
    }
    line.push((text.to_owned(), format));
}
