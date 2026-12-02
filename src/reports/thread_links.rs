//! Make native autolinks interactive in SLT's inline Markdown widget.
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};
use std::borrow::Cow;

pub(super) fn markdown(input: &str) -> Cow<'_, str> {
    if !input.contains("t3-thread://") {
        return Cow::Borrowed(input);
    }
    let mut out = String::new();
    let mut copied = 0;
    let mut protected = 0;
    let mut link = |start: usize, end: usize, url: &str| {
        out.push_str(&input[copied..start]);
        out.push_str(&format!("[{url}]({url})"));
        copied = end;
    };
    for (event, range) in Parser::new_ext(input, Options::ENABLE_TABLES).into_offset_iter() {
        match event {
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                ..
            }) => {
                if protected == 0
                    && link_type == LinkType::Autolink
                    && dest_url.starts_with("t3-thread://")
                {
                    link(range.start, range.end, &dest_url);
                }
                protected += 1;
            }
            Event::Start(Tag::Image { .. } | Tag::CodeBlock(_)) => protected += 1,
            Event::End(TagEnd::Link | TagEnd::Image | TagEnd::CodeBlock) => protected -= 1,
            Event::Text(_) if protected == 0 => {
                let text = &input[range.clone()];
                let mut offset = range.start;
                for word in text.split_inclusive(char::is_whitespace) {
                    let url = word.trim_end().trim_end_matches(['.', ',', ';']);
                    if url.starts_with("t3-thread://") && !url.contains(['[', ']', '<', '>']) {
                        link(offset, offset + url.len(), url);
                    }
                    offset += word.len();
                }
            }
            _ => {}
        }
    }
    if copied == 0 {
        return Cow::Borrowed(input);
    }
    out.push_str(&input[copied..]);
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_markdown_links_and_code_and_recognizes_native_targets() {
        let url = "t3-thread://v2/env/run:123";
        let input = format!("Open <{url}> or {url}. Use `{url}` or [a label]({url}).");
        let target = format!("[{url}]({url})");
        assert_eq!(
            markdown(&input),
            format!("Open {target} or {target}. Use `{url}` or [a label]({url}).")
        );
    }
}
