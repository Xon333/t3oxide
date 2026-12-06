//! Source-qualified Markdown reports and bounded TermiFlow flowcharts (A4, B3).

mod inline;
mod table;

use crate::theme::surface_button;
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use sha2::{Digest, Sha256};
use slt::{Context, Style};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Arc,
};
use termiflow::{Config, FindingCode, FindingSeverity};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

const MAX_SOURCE_BYTES: usize = 16 * 1024;
const MAX_NODES: usize = 64;
const MAX_EDGES: usize = 128;
const MAX_GROUPS: usize = 32;
const MAX_LABEL_CELLS: usize = 256;
const MAX_CANVAS_ROWS: usize = 600;
const MAX_CANVAS_CELLS: usize = 120_000;
const MAX_CACHE_ENTRIES: usize = crate::projection::MAX_ROWS;
const AMBIENT_OVERRIDES: &[&str] = &[
    "TERMIFLOW_OPTIMIZE_RENDER",
    "TERMIFLOW_DISABLE_PORTALS",
    "TERMIFLOW_RENDER_REPAIR_PASSES",
    "TERMIFLOW_LAYOUT_REPAIR_PASSES",
    "TERMIFLOW_DEBUG_TIMING",
    "TERMIFLOW_DEBUG_ROUTES",
    "TERMIFLOW_DEBUG_CROSSING",
    "TERMIFLOW_DEBUG_CRITIC",
    "DEBUG_FANIN",
    "DEBUG_FANOUT",
    "DEBUG_CROSS",
];

/// Available report cells; resize participates in memoization and overflow checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geometry {
    pub prose_width: u32,
    pub width: u32,
    pub height: u32,
}

/// Full-content revision when the native projection has no per-item revision.
pub fn content_revision(content: &str) -> String {
    format!("sha256:{:x}", Sha256::digest(content.as_bytes()))
}

/// Native source data used to resolve links in a report.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinkContext {
    pub(crate) environment: Arc<str>,
    pub(crate) directory: Option<Arc<str>>,
    pub(crate) web_urls: Arc<HashMap<String, url::Url>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CacheKey {
    source: String,
    revision: String,
    content: Arc<str>,
    geometry: Geometry,
    runtime: String,
    links: LinkContext,
}

#[derive(Debug)]
struct Document {
    parts: Vec<Part>,
}

#[derive(Debug)]
enum Part {
    Markdown(Vec<MarkdownBlock>),
    Mermaid {
        offset: usize,
        original: String,
        rendered: Result<Diagram, String>,
    },
}

#[derive(Debug)]
struct Diagram {
    lines: Vec<String>,
    width: u32,
    height: u32,
    warnings: Vec<String>,
}

#[derive(Debug)]
struct RuntimeInputs {
    fingerprint: String,
    overrides: Vec<&'static str>,
}

impl RuntimeInputs {
    fn capture() -> Self {
        let mut digest = Sha256::new();
        let mut overrides = Vec::new();
        for name in AMBIENT_OVERRIDES
            .iter()
            .copied()
            .chain(["COLUMNS", "LINES"])
        {
            digest.update(name.as_bytes());
            if let Some(value) = std::env::var_os(name) {
                digest.update([1]);
                digest.update(value.to_string_lossy().as_bytes());
                if AMBIENT_OVERRIDES.contains(&name) {
                    overrides.push(name);
                }
            } else {
                digest.update([0]);
            }
            digest.update([0]);
        }
        Self {
            fingerprint: format!("{:x}", digest.finalize()),
            overrides,
        }
    }
}

/// Bounded source/geometry cache. It owns no terminal runtime or native state.
#[derive(Debug, Default)]
pub struct Cache {
    entries: VecDeque<(CacheKey, Arc<Document>)>,
    expanded: HashSet<String>,
}

impl Cache {
    /// Render existing Markdown and supported Mermaid flowcharts in the SLT frame.
    pub fn draw(
        &mut self,
        ctx: &mut Context,
        source: &str,
        revision: &str,
        markdown: &str,
        geometry: Geometry,
        links: &LinkContext,
    ) {
        let document = self.prepare(source, revision, markdown, geometry, links);
        ctx.container().w(geometry.width.max(1)).gap(0).col(|ctx| {
            for part in &document.parts {
                match part {
                    Part::Markdown(blocks) => {
                        draw_markdown_blocks(ctx, blocks, geometry.width);
                    }
                    Part::Mermaid {
                        offset,
                        original,
                        rendered,
                    } => {
                        let identity = format!("{source}\0{revision}\0{offset}");
                        let mut expanded = self.expanded.contains(&identity);
                        let warnings = rendered
                            .as_ref()
                            .map_or(&[][..], |diagram| diagram.warnings.as_slice());
                        let theme = *ctx.theme();
                        ctx.container().wrap().row(|ctx| {
                            ctx.text(if rendered.is_err() {
                                "Diagram source"
                            } else if warnings.is_empty() {
                                "Flowchart"
                            } else {
                                "Flowchart · review"
                            })
                            .fg(
                                if warnings.is_empty() && rendered.is_ok() {
                                    theme.text_dim
                                } else {
                                    theme.warning
                                },
                            );
                            let source_label = if expanded { "Hide source" } else { "Source" };
                            if surface_button(ctx, source_label, theme.primary) {
                                expanded = !expanded;
                            }
                            if surface_button(ctx, "Copy source", theme.primary) {
                                ctx.copy_to_clipboard(original);
                            }
                        });
                        if expanded {
                            self.expanded.insert(identity.clone());
                        } else {
                            self.expanded.remove(&identity);
                        }
                        match rendered {
                            Ok(diagram) => {
                                let style = Style::new().fg(ctx.theme().text);
                                // The containing report owns scrolling for the entire diagram.
                                // Normal text retains SLT's modal paint order.
                                ctx.container()
                                    .w(diagram.width)
                                    .h(diagram.height)
                                    .gap(0)
                                    .col(|ctx| {
                                        for line in &diagram.lines {
                                            ctx.styled(line, style).w(diagram.width).h(1);
                                        }
                                    });
                            }
                            Err(reason) => {
                                ctx.text(format!("Source · {reason}"))
                                    .fg(theme.warning)
                                    .wrap();
                            }
                        }
                        if expanded || rendered.is_err() {
                            ctx.text(format!("{source} @ {revision} · fence {offset}"))
                                .dim()
                                .wrap();
                            for warning in warnings {
                                ctx.text(warning).fg(theme.warning).wrap();
                            }
                            draw_source(ctx, original, geometry.prose_width);
                        }
                    }
                }
            }
        });
        // These are transient presentation caches; source text remains controller-owned.
        if self.expanded.len() > MAX_CACHE_ENTRIES * 4 {
            self.expanded.clear();
        }
    }

    fn prepare(
        &mut self,
        source: &str,
        revision: &str,
        markdown: &str,
        geometry: Geometry,
        links: &LinkContext,
    ) -> Arc<Document> {
        let runtime = RuntimeInputs::capture();
        if let Some(index) = self.entries.iter().position(|(key, _)| {
            key.source == source
                && key.revision == revision
                && key.geometry == geometry
                && key.links == *links
                && key.runtime == runtime.fingerprint
                && key.content.as_ref() == markdown
        }) {
            let entry = self
                .entries
                .remove(index)
                .expect("cache position came from its entries");
            let document = Arc::clone(&entry.1);
            self.entries.push_back(entry);
            return document;
        }
        let document = Arc::new(prepare_document(markdown, geometry, &runtime, links));
        let key = CacheKey {
            source: source.into(),
            revision: revision.into(),
            content: Arc::from(markdown),
            geometry,
            runtime: runtime.fingerprint,
            links: links.clone(),
        };
        self.entries.push_back((key, Arc::clone(&document)));
        while self.entries.len() > MAX_CACHE_ENTRIES {
            self.entries.pop_front();
        }
        document
    }
}

/// Render Markdown within an allocated pane. SLT retains inline links and
/// tui-markdown supplies table layout.
pub fn draw_markdown(ctx: &mut Context, markdown: &str, width: u32) {
    let width = width.max(1);
    draw_markdown_blocks(
        ctx,
        &prepare_markdown(markdown, width, width, &LinkContext::default()),
        width,
    );
}

#[derive(Debug)]
enum MarkdownBlock {
    Inline(inline::Flow),
    Heading(inline::Flow),
    Quote(Vec<MarkdownBlock>),
    Code(Vec<String>),
    Table(table::Table),
}

fn prepare_markdown(
    markdown: &str,
    width: u32,
    prose_width: u32,
    links: &LinkContext,
) -> Vec<MarkdownBlock> {
    let mut blocks = Vec::new();
    let mut preceding = 0;
    let mut depth = 0usize;
    let mut block: Option<(usize, usize, TagEnd)> = None;
    let mut code_width = prose_width;
    let mut code = String::new();
    for (event, range) in Parser::new_ext(markdown, Options::ENABLE_TABLES).into_offset_iter() {
        match event {
            Event::Start(tag) => {
                if block.is_none()
                    && matches!(
                        tag,
                        Tag::CodeBlock(_)
                            | Tag::Heading { .. }
                            | Tag::BlockQuote(_)
                            | Tag::Table(_)
                    )
                {
                    code_width = match &tag {
                        Tag::CodeBlock(CodeBlockKind::Fenced(lang))
                            if matches!(lang.as_ref(), "diff" | "patch") =>
                        {
                            width
                        }
                        _ => prose_width,
                    };
                    block = Some((range.start, depth, tag.to_end()));
                    code.clear();
                }
                depth += 1;
            }
            Event::Text(text) if matches!(block, Some((_, _, TagEnd::CodeBlock))) => {
                code.push_str(&text)
            }
            Event::End(_) => {
                depth = depth.saturating_sub(1);
                if let Some((start, _, kind)) = block.take_if(|(_, level, _)| *level == depth) {
                    if !markdown[preceding..start].trim().is_empty() {
                        blocks.push(MarkdownBlock::Inline(inline::Flow::prepare(
                            &markdown[preceding..start],
                            prose_width,
                            links,
                        )));
                    }
                    let source = &markdown[start..range.end];
                    let block = match kind {
                        TagEnd::CodeBlock => MarkdownBlock::Code(source_lines(&code, code_width)),
                        TagEnd::Heading(_) => {
                            let mut first = source.len();
                            let mut last = 0;
                            for (event, range) in Parser::new(source).into_offset_iter() {
                                if !matches!(
                                    event,
                                    Event::Start(Tag::Heading { .. })
                                        | Event::End(TagEnd::Heading(_))
                                ) {
                                    first = first.min(range.start);
                                    last = last.max(range.end);
                                }
                            }
                            MarkdownBlock::Heading(inline::Flow::prepare(
                                source.get(first..last).unwrap_or_default(),
                                prose_width,
                                links,
                            ))
                        }
                        TagEnd::BlockQuote(_) => {
                            let text = source
                                .lines()
                                .map(|line| {
                                    let mut text = line.trim_start();
                                    while let Some(rest) = text.strip_prefix('>') {
                                        text = rest.strip_prefix(' ').unwrap_or(rest).trim_start();
                                    }
                                    text
                                })
                                .collect::<Vec<_>>()
                                .join("\n");
                            MarkdownBlock::Quote(prepare_markdown(&text, width, prose_width, links))
                        }
                        TagEnd::Table => {
                            MarkdownBlock::Table(table::Table::prepare(source, width, links))
                        }
                        _ => unreachable!("only bounded Markdown blocks are captured"),
                    };
                    blocks.push(block);
                    preceding = range.end;
                }
            }
            _ => {}
        }
    }
    if !markdown[preceding..].trim().is_empty() {
        blocks.push(MarkdownBlock::Inline(inline::Flow::prepare(
            &markdown[preceding..],
            prose_width,
            links,
        )));
    }
    blocks
}

fn draw_markdown_blocks(ctx: &mut Context, blocks: &[MarkdownBlock], width: u32) {
    ctx.container().w(width).gap(0).col(|ctx| {
        for (i, block) in blocks.iter().enumerate() {
            if i > 0 {
                ctx.text(" ");
            }
            match block {
                MarkdownBlock::Inline(text) => {
                    text.draw(ctx);
                }
                MarkdownBlock::Heading(text) => {
                    let mut theme = *ctx.theme();
                    theme.text = theme.primary;
                    ctx.container().w(width).gap(0).theme(theme).col(|ctx| {
                        text.draw(ctx);
                    });
                }
                MarkdownBlock::Quote(blocks) => {
                    let mut theme = *ctx.theme();
                    theme.text = theme.text_dim;
                    ctx.container().w(width).gap(0).theme(theme).col(|ctx| {
                        draw_markdown_blocks(ctx, blocks, width);
                    });
                }
                MarkdownBlock::Code(lines) => draw_source_lines(ctx, lines, width),
                MarkdownBlock::Table(table) => table.draw(ctx, width),
            }
        }
    });
}

fn draw_source(ctx: &mut Context, source: &str, width: u32) {
    draw_source_lines(ctx, &source_lines(source, width), width);
}

fn draw_source_lines(ctx: &mut Context, lines: &[String], width: u32) {
    let style = Style::new().fg(ctx.theme().accent);
    for line in lines {
        ctx.styled(if line.is_empty() { " " } else { line }, style)
            .w(width.max(1))
            .h(1);
    }
}

fn source_lines(source: &str, width: u32) -> Vec<String> {
    let mut out = Vec::new();
    for logical in source.split('\n') {
        let mut line = String::new();
        let mut cells = 0;
        for grapheme in logical.graphemes(true) {
            let count = UnicodeWidthStr::width(grapheme) as u32;
            if cells + count > width.max(1) && !line.is_empty() {
                out.push(std::mem::take(&mut line));
                cells = 0;
            }
            line.push_str(grapheme);
            cells += count;
        }
        out.push(line);
    }
    out
}

fn prepare_document(
    markdown: &str,
    geometry: Geometry,
    runtime: &RuntimeInputs,
    links: &LinkContext,
) -> Document {
    let mut parts = Vec::new();
    let mut preceding = 0;
    let mut fence: Option<(usize, String)> = None;
    for (event, range) in Parser::new(markdown).into_offset_iter() {
        match event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(language)))
                if language.trim() == "mermaid" =>
            {
                fence = Some((range.start, String::new()));
            }
            Event::Text(text) if fence.is_some() => {
                if let Some((_, code)) = &mut fence {
                    code.push_str(&text);
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some((start, code)) = fence.take() {
                    if start > preceding {
                        parts.push(Part::Markdown(prepare_markdown(
                            &markdown[preceding..start],
                            geometry.width,
                            geometry.prose_width,
                            links,
                        )));
                    }
                    let original = markdown[start..range.end].to_owned();
                    parts.push(Part::Mermaid {
                        offset: start,
                        original,
                        rendered: render_flowchart(
                            &code,
                            Geometry {
                                width: geometry.prose_width.min(geometry.width),
                                ..geometry
                            },
                            runtime,
                        ),
                    });
                    preceding = range.end;
                }
            }
            _ => {}
        }
    }
    if preceding < markdown.len() {
        parts.push(Part::Markdown(prepare_markdown(
            &markdown[preceding..],
            geometry.width,
            geometry.prose_width,
            links,
        )));
    }
    Document { parts }
}

fn render_flowchart(
    source: &str,
    geometry: Geometry,
    runtime: &RuntimeInputs,
) -> Result<Diagram, String> {
    let render = || -> anyhow::Result<Diagram> {
        anyhow::ensure!(
            runtime.overrides.is_empty(),
            "renderer process overrides active: {}",
            runtime.overrides.join(", ")
        );
        anyhow::ensure!(
            source.len() <= MAX_SOURCE_BYTES,
            "diagram source exceeds 16 KiB render budget"
        );
        let header = source
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty() && !line.starts_with("%%"))
            .unwrap_or("");
        anyhow::ensure!(
            matches!(
                header.split_whitespace().next(),
                Some("graph" | "flowchart")
            ),
            "only Mermaid graph/flowchart diagrams render"
        );
        let parsed = termiflow::parse(source, true)?;
        let mut graph = parsed.graph;
        anyhow::ensure!(
            !graph.nodes.is_empty()
                && graph.nodes.len() <= MAX_NODES
                && graph.edges.len() <= MAX_EDGES
                && graph.subgraphs.len() <= MAX_GROUPS,
            "diagram exceeds 64-node/128-edge/32-group render budget"
        );
        let directives = parsed.config;
        anyhow::ensure!(
            directives.style.is_none()
                && directives.max_label.is_none()
                && directives.max_edge_label.is_none()
                && directives.wrap_labels.is_none()
                && directives.max_label_lines.is_none()
                && directives.spacing_mode.is_none()
                && directives.optimize_render.is_none()
                && directives.render_repair_passes.is_none()
                && directives.layout_repair_passes.is_none()
                && directives.debug_critic.is_none(),
            "TermiFlow configuration directives require source review"
        );
        let node_width = graph
            .nodes
            .iter()
            .map(|node| termiflow::display_width(&node.label))
            .max()
            .unwrap_or(1)
            .max(1);
        let edge_width = graph
            .edges
            .iter()
            .filter_map(|edge| edge.label.as_ref())
            .map(|label| termiflow::display_width(label))
            .max()
            .unwrap_or(1)
            .max(1);
        let group_width = graph
            .subgraphs
            .iter()
            .filter_map(|group| group.title.as_deref())
            .map(termiflow::display_width)
            .max()
            .unwrap_or(0);
        anyhow::ensure!(
            node_width.max(edge_width).max(group_width) <= MAX_LABEL_CELLS,
            "label exceeds 256 terminal cells; source retained"
        );
        let mut config = Config {
            max_label_width: node_width,
            max_edge_label_width: edge_width,
            wrap_labels: true,
            max_label_lines: MAX_SOURCE_BYTES,
            strict_parsing: true,
            ..Config::default()
        };
        config.spacing = config.spacing.for_direction(graph.direction);
        config.spacing.max_label_width = config.max_label_width;
        config.spacing.max_canvas_width = geometry.width.max(1) as usize;
        config.spacing.max_canvas_height =
            MAX_CANVAS_ROWS.min(MAX_CANVAS_CELLS / geometry.width.max(1) as usize);
        termiflow::measure::measure_graph(&mut graph, &config);
        let graph = termiflow::layout::coarse_waterfall_with_config(
            graph,
            termiflow::layout::CoarseLayoutConfig::from_spacing(&config.spacing),
        )?;
        let width = graph
            .nodes
            .iter()
            .map(|node| node.x + node.width)
            .chain(
                graph
                    .subgraphs
                    .iter()
                    .map(|group| group.bounds.x + group.bounds.width),
            )
            .max()
            .unwrap_or(0);
        let height = graph
            .nodes
            .iter()
            .map(|node| node.y + node.height)
            .chain(
                graph
                    .subgraphs
                    .iter()
                    .map(|group| group.bounds.y + group.bounds.height),
            )
            .max()
            .unwrap_or(0);
        anyhow::ensure!(
            width <= geometry.width as usize,
            "flowchart needs {width} cells; available {}",
            geometry.width
        );
        anyhow::ensure!(
            height <= config.spacing.max_canvas_height,
            "flowchart exceeds bounded canvas rows"
        );
        let outcome = termiflow::render_canvas_with_feedback(&graph, &config)?;
        anyhow::ensure!(
            !outcome
                .critic_report
                .findings
                .iter()
                .any(|finding| finding.code == FindingCode::CanvasClipped
                    || finding.severity == FindingSeverity::Error),
            "renderer reported clipped or invalid geometry"
        );
        let lines: Vec<_> = outcome.output.lines().map(str::to_owned).collect();
        let width = lines
            .iter()
            .map(|line| UnicodeWidthStr::width(line.as_str()))
            .max()
            .unwrap_or(0);
        anyhow::ensure!(
            width > 0
                && width <= geometry.width as usize
                && lines.len() <= config.spacing.max_canvas_height,
            "rendered flowchart exceeds available geometry"
        );
        anyhow::ensure!(
            RuntimeInputs::capture().fingerprint == runtime.fingerprint,
            "renderer process inputs changed during layout"
        );
        let mut warnings = graph.warnings;
        warnings.extend(outcome.warnings);
        warnings.extend(
            outcome
                .critic_report
                .findings
                .iter()
                .map(|finding| format!("{:?}: {}", finding.severity, finding.message)),
        );
        warnings.sort();
        warnings.dedup();
        Ok(Diagram {
            width: width as u32,
            height: lines.len() as u32,
            lines,
            warnings,
        })
    };
    render().map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use slt::{EventBuilder, TestBackend};

    const FLOWCHART: &str = "Before\n\n```mermaid\nflowchart TD\n A[Complete source revision label] --> B[日本語 🦀 ready]\n```\n\nAfter";
    const GEOMETRY: Geometry = Geometry {
        width: 100,
        prose_width: 100,
        height: 35,
    };

    fn diagram(document: &Document) -> Result<&Diagram, &str> {
        document
            .parts
            .iter()
            .find_map(|part| match part {
                Part::Mermaid { rendered, .. } => Some(rendered.as_ref().map_err(String::as_str)),
                _ => None,
            })
            .expect("test contains a Mermaid fence")
    }

    #[test]
    fn outer_report_scroll_reaches_complete_diagram_before_remaining() {
        let mut cache = Cache::default();
        let mut outer = slt::ScrollState::default();
        outer.follow_focus = false;
        outer.anchor = false;
        let mut backend = TestBackend::new(86, 24);
        let markdown = "```mermaid\nflowchart TD\n A[Review source] --> B[Check draft]\n B --> C[Submit answer]\n C --> D[Wait for receipt]\n D --> E[Native acknowledgement]\n```\n\n## Remaining\nEnd of report";
        let geometry = Geometry {
            width: 80,
            prose_width: 80,
            height: 8,
        };
        let document = cache.prepare(
            "original-source",
            "original-revision",
            markdown,
            geometry,
            &LinkContext::default(),
        );
        let expected_height = diagram(&document).expect("flowchart renders").height;
        assert!(
            expected_height > 18,
            "fixture must exceed the old nested cap"
        );
        let mut render = |ctx: &mut Context, outer: &mut slt::ScrollState| {
            ctx.scrollable(outer).h(22).col(|ctx| {
                cache.draw(
                    ctx,
                    "original-source",
                    "original-revision",
                    markdown,
                    geometry,
                    &LinkContext::default(),
                );
            });
        };
        for _ in 0..3 {
            backend.render(|ctx| render(ctx, &mut outer));
        }
        assert!(
            outer.content_height() >= expected_height,
            "outer scroll must own the full diagram"
        );
        outer.scroll_down(usize::MAX);
        for _ in 0..3 {
            backend.render(|ctx| render(ctx, &mut outer));
        }
        backend.assert_contains("Native acknowledgement");
        backend.assert_contains("End of report");
        let (_, ack) = backend.find_text("Native acknowledgement").unwrap();
        let (_, remaining) = backend.find_text("Remaining").unwrap();
        assert!(
            remaining > ack + 1,
            "closing node must precede the next section"
        );
        let closing: String = (0..86)
            .map(|x| backend.buffer().get(x, ack + 1).symbol.as_str())
            .collect();
        assert!(
            closing.contains('─') || closing.contains('━'),
            "missing closing node: {closing}"
        );
    }

    #[test]
    fn markdown_uses_pane_width_and_keeps_heading_quote_table_and_code_tails() {
        let mut cache = Cache::default();
        let mut backend = TestBackend::new(64, 44);
        let markdown = "## A heading that must wrap completely to its headingtail\n\n> A quote with enough detail to reach the final quotetail\n\n| Check | Evidence |\n| --- | --- |\n| Width | A carefully wrapped decision with complete evidence tail |\n\n```rust\nlet original_source = keep_every_character_and_the_final_suffix;\n```";
        for _ in 0..3 {
            backend.render(|ctx| {
                ctx.container().gap(0).row(|ctx| {
                    cache.draw(
                        ctx,
                        "source",
                        "revision",
                        markdown,
                        Geometry {
                            width: 28,
                            prose_width: 28,
                            height: 44,
                        },
                        &LinkContext::default(),
                    );
                    ctx.container().w(30).col(|ctx| {
                        ctx.text("Adjacent Context");
                    });
                });
            });
        }
        for tail in [
            "headingtail",
            "quotetail",
            "tail",
            "suffix;",
            "Adjacent Context",
        ] {
            backend.assert_contains(tail);
        }
        for y in 1..44 {
            for x in 28..64 {
                assert!(
                    backend.buffer().get(x, y).symbol.trim().is_empty(),
                    "report escaped its pane at {x},{y}"
                );
            }
        }
    }

    #[test]
    fn linked_table_keeps_header_targets_and_right_aligns_values() {
        let mut backend = TestBackend::new(44, 12);
        let source = "| [Guide](t3-thread://v1/docs) | Count |\n| --- | ---: |\n| Delta | 9 |\n| Echo | 1200 |";
        backend.render(|ctx| draw_markdown(ctx, source, 36));
        let (x, y) = backend.find_text("Guide").unwrap();
        assert_eq!(
            backend.buffer().get(x, y).hyperlink.as_deref(),
            Some("t3-thread://v1/docs")
        );
        let (short, _) = backend.find_text("9").unwrap();
        let (long, _) = backend.find_text("1200").unwrap();
        assert_eq!(short, long + 3);
    }

    #[test]
    fn narrow_linked_table_keeps_native_link_without_duplicate_destination() {
        let mut backend = TestBackend::new(50, 30);
        let markdown = "Read [the guide](https://example.com/guide).\n\n| Check | Evidence |\n| --- | --- |\n| A long decision label | [evidence](https://example.com/check) and the complete sourcetail |";
        for _ in 0..3 {
            backend.render(|ctx| {
                ctx.container().gap(0).row(|ctx| {
                    draw_markdown(ctx, markdown, 24);
                    ctx.container().w(20).col(|ctx| {
                        ctx.text("Adjacent Context");
                    });
                });
            });
        }
        backend.assert_contains("sourcetail");
        backend.assert_not_contains("https://example.com");
        let (x, y) = backend
            .find_text("evidence")
            .expect("linked label remains visible");
        assert_eq!(
            backend.buffer().get(x, y).hyperlink.as_deref(),
            Some("https://example.com/check")
        );
        let (x, y) = backend
            .find_text("the guide")
            .expect("ordinary native link remains visible");
        assert_eq!(
            backend.buffer().get(x, y).hyperlink.as_deref(),
            Some("https://example.com/guide")
        );
        for y in 1..30 {
            for x in 24..50 {
                assert!(
                    backend.buffer().get(x, y).symbol.trim().is_empty(),
                    "linked table escaped its pane at {x},{y}"
                );
            }
        }
    }

    #[test]
    fn list_markers_stay_on_the_first_row_and_continuations_align() {
        let mut backend = TestBackend::new(40, 16);
        let source = "- First body words continuation\n- [linked item wraps here](https://example.test/path) followed by prose\n12. Ordered body continuation";
        backend.render(|ctx| draw_markdown(ctx, source, 20));

        let (first_x, first_y) = backend.find_text("First body words").unwrap();
        assert_eq!(backend.buffer().get(first_x - 2, first_y).symbol, "•");
        assert_eq!(
            backend.find_text("continuation"),
            Some((first_x, first_y + 1))
        );

        let (link_x, link_y) = backend.find_text("linked item").unwrap();
        assert_eq!(backend.buffer().get(link_x - 2, link_y).symbol, "•");
        assert_eq!(
            backend.buffer().get(link_x, link_y).hyperlink.as_deref(),
            Some("https://example.test/path"),
        );
        let (ordered_x, ordered_y) = backend.find_text("Ordered body").unwrap();
        assert_eq!(backend.find_text("12."), Some((ordered_x - 4, ordered_y)));
        assert_eq!(backend.buffer().get(ordered_x, ordered_y + 1).symbol, "c");
    }

    #[test]
    fn inline_formats_links_and_paragraphs_survive_reflow() {
        let mut backend = TestBackend::new(54, 25);
        let source = "**Watch**\n\n**14 [Adopt](https://example.test/1) &\nTrial**\n\n`C1`–`C14`\n\n| [A](t3-thread://v2/env/thread)cards | B |\n| --- | --- |\n| [file](</work/review notes.md>) | https://github.com/example/client/issues/12 |";
        backend.render(|ctx| draw_markdown(ctx, source, 50));
        for label in ["Watch", "14", "Adopt", "Trial"] {
            backend.assert_styled_contains(label, |s| s.modifiers.contains(slt::Modifiers::BOLD));
        }
        backend.assert_contains("C1–C14");
        backend.assert_contains("A cards");
        backend.assert_not_contains("**");
        backend.assert_not_contains("`");
        let (_, watch) = backend.find_text("Watch").unwrap();
        let (_, next) = backend.find_text("14 Adopt &").unwrap();
        assert_eq!(next, watch + 2);
        for (label, url) in [
            ("A cards", "t3-thread://v2/env/thread"),
            ("Adopt", "https://example.test/1"),
            ("file", "file:///work/review%20notes.md"),
            (
                "https://github",
                "https://github.com/example/client/issues/12",
            ),
        ] {
            let (x, y) = backend.find_text(label).unwrap();
            assert_eq!(backend.buffer().get(x, y).hyperlink.as_deref(), Some(url));
        }
    }

    #[test]
    fn native_autolinks_and_absolute_files_preserve_literal_code() {
        let mut backend = TestBackend::new(68, 15);
        let source = "Read t3-thread://v2/env/run:123 or <t3-thread://v2/env/next>.\n\nUse `t3-thread://v2/env/example`. Open `/work/report notes.md`. See https://example.com/doc_(v1)).";
        backend.render(|ctx| draw_markdown(ctx, source, 64));
        for (label, target) in [
            ("run:123", Some("t3-thread://v2/env/run:123")),
            ("env/next", Some("t3-thread://v2/env/next")),
            ("env/example", None),
            ("report notes", Some("file:///work/report%20notes.md")),
            ("doc_(v1)", Some("https://example.com/doc_(v1)")),
        ] {
            let (x, y) = backend.find_text(label).unwrap();
            assert_eq!(backend.buffer().get(x, y).hyperlink.as_deref(), target);
        }
    }

    #[test]
    fn link_targets_follow_source_changes_and_preserve_escaped_paths() {
        let mut cache = Cache::default();
        let mut backend = TestBackend::new(72, 24);
        let source = r"## [Heading](./docs/review\(draft\).md)

> [Quote](<./notes/space here.md>)

| Thread | Evidence |
| --- | --- |
| [Review](t3-thread://v1/team/a%2Fb) | [File](../docs/caf%C3%A9%20%23100%25.md) |";
        let initial = LinkContext::default();
        let project = LinkContext {
            environment: Arc::from("fixture-env"),
            directory: Some(Arc::from("/fixture/project")),
            ..LinkContext::default()
        };
        let worktree = LinkContext {
            directory: Some(Arc::from("/fixture/worktree")),
            ..project.clone()
        };

        for (context, heading, quote, thread, file) in [
            (&initial, None, None, "t3-thread://v1/team/a%2Fb", None),
            (
                &project,
                Some("file:///fixture/project/docs/review(draft).md"),
                Some("file:///fixture/project/notes/space%20here.md"),
                "t3-thread://v2/fixture-env/team/a%2Fb",
                Some("file:///fixture/project/../docs/caf%C3%A9%20%23100%25.md"),
            ),
            (
                &worktree,
                Some("file:///fixture/worktree/docs/review(draft).md"),
                Some("file:///fixture/worktree/notes/space%20here.md"),
                "t3-thread://v2/fixture-env/team/a%2Fb",
                Some("file:///fixture/worktree/../docs/caf%C3%A9%20%23100%25.md"),
            ),
        ] {
            backend.render(|ctx| cache.draw(ctx, "source", "revision", source, GEOMETRY, context));
            for (label, target) in [
                ("Heading", heading),
                ("Quote", quote),
                ("Review", Some(thread)),
                ("File", file),
            ] {
                let (x, y) = backend.find_text(label).unwrap();
                assert_eq!(
                    backend.buffer().get(x, y).hyperlink.as_deref(),
                    target,
                    "{label}"
                );
            }
        }
    }

    #[test]
    fn thread_link_previews_use_the_target_host_and_clicks_keep_native_identity() {
        let context = LinkContext {
            environment: Arc::from("source"),
            web_urls: Arc::new(HashMap::from([
                (
                    "source".into(),
                    url::Url::parse("https://source.example.test").unwrap(),
                ),
                (
                    "peer".into(),
                    url::Url::parse("https://peer.example.test/t3/").unwrap(),
                ),
            ])),
            ..LinkContext::default()
        };
        let report = "[Peer](t3-thread://v2/peer/run/with%2Fliteral) [Legacy](t3-thread://v1/run:3) [Fallback](t3-thread://v2/native/run:4)";
        let mut backend = TestBackend::new(72, 10);
        let flow = inline::Flow::prepare(report, 72, &context);
        backend.render(|ctx| flow.draw(ctx));
        for (label, preview, activation) in [
            (
                "Peer",
                "https://peer.example.test/t3/peer/run%2Fwith%252Fliteral",
                "t3-thread://v2/peer/run/with%2Fliteral",
            ),
            (
                "Legacy",
                "https://source.example.test/source/run:3",
                "t3-thread://v2/source/run:3",
            ),
            (
                "Fallback",
                "t3-thread://v2/native/run:4",
                "t3-thread://v2/native/run:4",
            ),
        ] {
            let (x, y) = backend.find_text(label).unwrap();
            assert_eq!(
                backend.buffer().get(x, y).hyperlink.as_deref(),
                Some(preview)
            );
            let mut activated = Vec::new();
            backend.run_with_events(EventBuilder::new().click(x, y).build(), |ctx| {
                ctx.capture_all_links();
                flow.draw(ctx);
                activated.extend(ctx.take_activated_links());
            });
            assert_eq!(activated, [activation]);
        }
    }

    #[test]
    fn narrow_markdown_keeps_the_full_url_target() {
        // Adapted from Codex OSS TUI wrapping.rs, Apache-2.0.
        let url = "https://example.test/a-very-long-path-with-many-segments-and-query?x=1&y=2";
        let mut backend = TestBackend::new(48, 10);
        let source = format!("See [full release report]({url}) for verification.");
        backend.render(|ctx| draw_markdown(ctx, &source, 20));
        backend.assert_contains("verification.");
        let (x, y) = backend
            .find_text("full release")
            .expect("wrapped link visible");
        assert_eq!(backend.buffer().get(x, y).hyperlink.as_deref(), Some(url));
        assert_eq!(source_lines(url, 20).concat(), url);
    }

    #[test]
    fn bounded_headings_and_quotes_retain_inline_links_and_formatting() {
        let mut backend = TestBackend::new(60, 24);
        let markdown = "## Review [heading link](https://example.com/heading) with complete headingtail\n\n> Quoted **important** context with [quote link](https://example.com/quote) and quotetail";
        for _ in 0..3 {
            backend.render(|ctx| {
                ctx.container().gap(0).row(|ctx| {
                    draw_markdown(ctx, markdown, 28);
                    ctx.container().w(28).col(|ctx| {
                        ctx.text("Adjacent Context");
                    });
                });
            });
        }
        for tail in ["headingtail", "quotetail", "important"] {
            backend.assert_contains(tail);
        }
        backend.assert_not_contains("https://example.com");
        backend.assert_not_contains("**important**");
        for (label, target) in [
            ("heading link", "https://example.com/heading"),
            ("quote link", "https://example.com/quote"),
        ] {
            let (x, y) = backend
                .find_text(label)
                .expect("native inline link remains visible");
            assert_eq!(
                backend.buffer().get(x, y).hyperlink.as_deref(),
                Some(target)
            );
        }
        for y in 1..24 {
            for x in 28..60 {
                assert!(
                    backend.buffer().get(x, y).symbol.trim().is_empty(),
                    "heading or quote escaped pane at {x},{y}"
                );
            }
        }
    }

    #[test]
    fn unsupported_diagram_source_wraps_to_pane_and_retains_unicode_suffix() {
        let mut cache = Cache::default();
        let mut backend = TestBackend::new(60, 32);
        let markdown = "```mermaid\nsequenceDiagram\n Alice->>Bob: Keep_the_complete_original_message_and_sourcetail\n 日本語->>Bob: 🙂 grapheme\n```";
        for _ in 0..3 {
            backend.render(|ctx| {
                ctx.container().gap(0).row(|ctx| {
                    cache.draw(
                        ctx,
                        "source",
                        "revision",
                        markdown,
                        Geometry {
                            width: 28,
                            prose_width: 28,
                            height: 32,
                        },
                        &LinkContext::default(),
                    );
                    ctx.container().w(30).col(|ctx| {
                        ctx.text("Adjacent Context");
                    });
                });
            });
        }
        let visible = (0..32)
            .map(|y| {
                (0..28)
                    .map(|x| backend.buffer().get(x, y).symbol.as_str())
                    .collect::<String>()
                    .trim_end()
                    .to_owned()
            })
            .collect::<String>();
        assert!(visible.contains("sourcetail"), "{visible}");
        backend.assert_contains("日本語");
        backend.assert_contains("🙂");
        for y in 1..32 {
            for x in 28..60 {
                assert!(
                    backend.buffer().get(x, y).symbol.trim().is_empty(),
                    "diagram source escaped its pane at {x},{y}"
                );
            }
        }
    }

    #[test]
    fn termiflow_unicode_labels_reach_slt_and_source_remains_available() {
        let mut cache = Cache::default();
        let document = cache.prepare(
            "env/thread/item",
            "native-revision",
            FLOWCHART,
            GEOMETRY,
            &LinkContext::default(),
        );
        let rendered = diagram(&document).expect("actual TermiFlow flowchart renders");
        let text = rendered.lines.join("\n");
        assert!(text.contains("Complete source revision label"), "{text}");
        assert!(text.contains("日本語 🦀 ready"), "{text}");
        let mut backend = TestBackend::new(100, 45);
        for _ in 0..2 {
            backend.render(|ctx| {
                cache.draw(
                    ctx,
                    "env/thread/item",
                    "native-revision",
                    FLOWCHART,
                    GEOMETRY,
                    &LinkContext::default(),
                )
            });
        }
        backend.assert_contains("Complete source revision label");
        backend.assert_contains("日本語 🦀 ready");
        let (x, y) = backend.find_text("Source").expect("source toggle rendered");
        backend.run_with_events(EventBuilder::new().click(x, y).build(), |ctx| {
            cache.draw(
                ctx,
                "env/thread/item",
                "native-revision",
                FLOWCHART,
                GEOMETRY,
                &LinkContext::default(),
            );
        });
        backend.render(|ctx| {
            cache.draw(
                ctx,
                "env/thread/item",
                "native-revision",
                FLOWCHART,
                GEOMETRY,
                &LinkContext::default(),
            )
        });
        backend.assert_contains("env/thread/item @ native-revision");
        backend.assert_contains("flowchart TD");
    }

    #[test]
    fn flowchart_respects_opaque_modal_painting_and_dismissal() {
        let mut cache = Cache::default();
        let mut backend = TestBackend::new(100, 45);
        for modal in [false, true, false] {
            for _ in 0..2 {
                backend.render(|ctx| {
                    cache.draw(
                        ctx,
                        "source",
                        "revision",
                        FLOWCHART,
                        GEOMETRY,
                        &LinkContext::default(),
                    );
                    if modal {
                        ctx.modal(|ctx| {
                            ctx.container()
                                .w(100)
                                .h(45)
                                .bg(slt::Color::Blue)
                                .col(|ctx| {
                                    ctx.text("Opaque modal");
                                });
                        });
                    }
                });
            }
            if modal {
                backend.assert_contains("Opaque modal");
                backend.assert_not_contains("Complete source revision label");
                backend.assert_not_contains("日本語 🦀 ready");
                backend.assert_style_at(20, 10, Style::new().bg(slt::Color::Blue));
            } else {
                backend.assert_contains("Complete source revision label");
                backend.assert_contains("日本語 🦀 ready");
            }
        }
    }

    #[test]
    fn cache_qualifies_source_revision_content_geometry_and_preserves_overflow() {
        let mut cache = Cache::default();
        let first = cache.prepare(
            "source",
            "revision",
            FLOWCHART,
            GEOMETRY,
            &LinkContext::default(),
        );
        let again = cache.prepare(
            "source",
            "revision",
            FLOWCHART,
            GEOMETRY,
            &LinkContext::default(),
        );
        assert!(Arc::ptr_eq(&first, &again));
        assert!(diagram(&first).is_ok());
        for changed in [
            cache.prepare(
                "other-source",
                "revision",
                FLOWCHART,
                GEOMETRY,
                &LinkContext::default(),
            ),
            cache.prepare(
                "source",
                "other-revision",
                FLOWCHART,
                GEOMETRY,
                &LinkContext::default(),
            ),
            cache.prepare(
                "source",
                "revision",
                &FLOWCHART.replace("Before", "New content"),
                GEOMETRY,
                &LinkContext::default(),
            ),
        ] {
            assert!(!Arc::ptr_eq(&first, &changed));
        }
        let narrow = cache.prepare(
            "source",
            "revision",
            FLOWCHART,
            Geometry {
                width: 10,
                ..GEOMETRY
            },
            &LinkContext::default(),
        );
        assert!(!Arc::ptr_eq(&first, &narrow));
        assert!(diagram(&narrow).unwrap_err().contains("available"));
        assert!(
            matches!(&narrow.parts[1], Part::Mermaid { original, .. } if original.contains("日本語 🦀 ready"))
        );
        assert!(Arc::ptr_eq(
            &first,
            &cache.prepare(
                "source",
                "revision",
                FLOWCHART,
                GEOMETRY,
                &LinkContext::default()
            )
        ));
    }

    #[test]
    fn unsupported_diagram_and_ambient_overrides_keep_original_source() {
        let markdown = "```mermaid\nsequenceDiagram\n Alice->>Bob: Question\n```";
        let runtime = RuntimeInputs::capture();
        let document = prepare_document(markdown, GEOMETRY, &runtime, &LinkContext::default());
        assert!(
            diagram(&document)
                .unwrap_err()
                .contains("only Mermaid graph/flowchart")
        );
        assert!(
            matches!(&document.parts[0], Part::Mermaid { original, .. } if original == markdown)
        );
        let blocked_runtime = RuntimeInputs {
            fingerprint: runtime.fingerprint,
            overrides: vec!["TERMIFLOW_DEBUG_ROUTES"],
        };
        let document = prepare_document(
            FLOWCHART,
            GEOMETRY,
            &blocked_runtime,
            &LinkContext::default(),
        );
        assert!(
            diagram(&document)
                .unwrap_err()
                .contains("TERMIFLOW_DEBUG_ROUTES")
        );
    }
}
