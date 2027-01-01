use super::*;

struct DeferredDrawClipGuard<'a> {
    buffer: &'a mut crate::buffer::Buffer,
    clip_depth: usize,
    kitty_clip_depth: usize,
    kitty_horizontal_clip_depth: usize,
}

impl<'a> DeferredDrawClipGuard<'a> {
    fn new(
        buffer: &'a mut crate::buffer::Buffer,
        rect: Rect,
        left_clip_cols: u32,
        top_clip_rows: u32,
        original_width: u32,
        original_height: u32,
    ) -> Self {
        let clip_depth = buffer.clip_stack.len();
        let kitty_clip_depth = buffer.kitty_clip_info_stack.len();
        let kitty_horizontal_clip_depth = buffer.kitty_horizontal_clip_stack.len();
        buffer.push_clip(rect);
        buffer.push_kitty_clip(crate::buffer::KittyClipInfo {
            top_clip_rows,
            original_height,
        });
        buffer.push_kitty_horizontal_clip(crate::buffer::KittyHorizontalClipInfo {
            left_clip_cols,
            original_width,
        });
        Self {
            buffer,
            clip_depth,
            kitty_clip_depth,
            kitty_horizontal_clip_depth,
        }
    }

    fn buffer(&mut self) -> &mut crate::buffer::Buffer {
        self.buffer
    }
}

impl Drop for DeferredDrawClipGuard<'_> {
    fn drop(&mut self) {
        self.buffer.clip_stack.truncate(self.clip_depth);
        self.buffer
            .kitty_clip_info_stack
            .truncate(self.kitty_clip_depth);
        self.buffer
            .kitty_horizontal_clip_stack
            .truncate(self.kitty_horizontal_clip_depth);
    }
}

pub(crate) fn invoke_deferred_draw(
    buffer: &mut crate::buffer::Buffer,
    rect: Rect,
    left_clip_cols: u32,
    top_clip_rows: u32,
    original_width: u32,
    original_height: u32,
    draw: impl FnOnce(&mut crate::buffer::Buffer, Rect),
) -> Result<(), Box<dyn std::any::Any + Send>> {
    let mut clips = DeferredDrawClipGuard::new(
        buffer,
        rect,
        left_clip_cols,
        top_clip_rows,
        original_width,
        original_height,
    );
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        draw(clips.buffer(), rect);
    }));
    drop(clips);
    result
}

#[inline]
pub(crate) fn byte_index_for_char(value: &str, char_index: usize) -> usize {
    if char_index == 0 {
        return 0;
    }
    value
        .char_indices()
        .nth(char_index)
        .map_or(value.len(), |(idx, _)| idx)
}

#[inline]
pub(crate) fn grapheme_count(s: &str) -> usize {
    s.graphemes(true).count()
}

#[inline]
pub(crate) fn byte_index_for_grapheme(s: &str, cluster_index: usize) -> usize {
    if cluster_index == 0 {
        return 0;
    }
    s.grapheme_indices(true)
        .nth(cluster_index)
        .map_or(s.len(), |(idx, _)| idx)
}

#[inline]
pub(crate) fn cluster_width(cluster: &str) -> u32 {
    crate::width::str_width(cluster) as u32
}

pub(crate) fn format_token_count(count: usize) -> String {
    if count >= 1_000_000 {
        format!("{:.1}M", count as f64 / 1_000_000.0)
    } else if count >= 1_000 {
        format!("{:.1}k", count as f64 / 1_000.0)
    } else {
        count.to_string()
    }
}

pub(crate) fn push_usize(out: &mut String, mut n: usize) {
    let mut digits = [0u8; 20];
    let mut start = digits.len();
    loop {
        start -= 1;
        digits[start] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    for &digit in &digits[start..] {
        out.push(char::from(digit));
    }
}

#[cfg(test)]
pub(crate) fn format_table_row<S: AsRef<str>>(
    cells: &[S],
    widths: &[u32],
    separator: &str,
) -> String {
    let mut row = String::with_capacity(table_row_capacity(cells, widths, separator));
    push_table_row(&mut row, cells, widths, separator);
    row
}

pub(crate) fn table_row_capacity<S: AsRef<str>>(
    cells: &[S],
    widths: &[u32],
    separator: &str,
) -> usize {
    let mut capacity = separator
        .len()
        .saturating_mul(widths.len().saturating_sub(1));
    for (i, width) in widths.iter().enumerate() {
        let len = cells.get(i).map_or(0, |cell| cell.as_ref().len());
        capacity = capacity.saturating_add((*width as usize).max(len));
    }
    capacity
}

pub(crate) fn push_table_row<S: AsRef<str>>(
    row: &mut String,
    cells: &[S],
    widths: &[u32],
    separator: &str,
) {
    for (i, width) in widths.iter().enumerate() {
        if i > 0 {
            row.push_str(separator);
        }
        push_table_cell(row, cells.get(i).map(AsRef::as_ref).unwrap_or(""), *width);
    }
}

pub(crate) fn clamp_table_cell(cell: &str, width: u32) -> String {
    let mut out = String::with_capacity((width as usize).max(cell.len()));
    push_table_cell(&mut out, cell, width);
    out
}

pub(crate) fn push_table_cell(out: &mut String, cell: &str, width: u32) {
    let width = width as usize;
    if width == 0 {
        return;
    }
    let cell_width = crate::cell::display_width(cell);
    if cell_width <= width {
        out.push_str(cell);
        out.extend(std::iter::repeat_n(' ', width - cell_width));
        return;
    }
    if width == 1 {
        out.push('\u{2026}');
        return;
    }
    let start = out.len();
    let target = width - 1;
    let mut acc = 0usize;
    for grapheme in cell.graphemes(true) {
        let ch_width = crate::width::str_width(grapheme);
        if acc + ch_width > target {
            break;
        }
        out.push_str(grapheme);
        acc += ch_width;
    }
    out.push('\u{2026}');
    let out_width = crate::width::str_width(&out[start..]);
    out.extend(std::iter::repeat_n(' ', width.saturating_sub(out_width)));
}

pub(crate) fn fit_table_cell_owned(mut cell: String, width: u32) -> String {
    let width_usize = width as usize;
    if width_usize == 0 {
        cell.clear();
        return cell;
    }
    let cell_width = crate::width::str_width(cell.as_str());
    if cell_width <= width_usize {
        cell.extend(std::iter::repeat_n(' ', width_usize - cell_width));
        return cell;
    }
    clamp_table_cell(&cell, width)
}

pub(crate) fn push_table_separator(out: &mut String, widths: &[u32]) {
    for (i, width) in widths.iter().enumerate() {
        if i > 0 {
            out.push_str("─┼─");
        }
        out.extend(std::iter::repeat_n('─', *width as usize));
    }
}

#[cfg(test)]
mod table_truncation_tests {
    use super::*;

    #[test]
    fn truncation_keeps_clusters_and_exact_column_budgets() {
        for cluster in [
            "\u{1f469}\u{200d}\u{1f4bb}",
            "\u{1f1f0}\u{1f1f7}",
            "e\u{301}",
            "\u{915}\u{94d}\u{937}\u{93f}",
        ] {
            let source = format!("{cluster}abcd");
            for width in 0..=10 {
                let rendered = clamp_table_cell(&source, width);
                assert_eq!(
                    crate::width::str_width(rendered.as_str()),
                    width as usize,
                    "{source:?} width={width}"
                );
                if rendered.contains('\u{2026}') {
                    let prefix = rendered.split('\u{2026}').next().unwrap();
                    assert!(
                        source
                            .grapheme_indices(true)
                            .any(|(byte, _)| byte == prefix.len()),
                        "partial cluster: {rendered:?}"
                    );
                }
            }
        }
        assert_eq!(clamp_table_cell("abcdef", 4), "abc\u{2026}");
        assert_eq!(clamp_table_cell("\u{301}", 0), "");
        assert_eq!(
            format_table_row(
                &[
                    String::from("\u{1f469}\u{200d}\u{1f4bb}abcd"),
                    String::from("Z")
                ],
                &[4, 2],
                "|"
            ),
            "\u{1f469}\u{200d}\u{1f4bb}a\u{2026}|Z "
        );
    }

    #[test]
    fn in_place_row_builders_match_per_cell_clamp() {
        let cells = [
            "abc",
            "\u{1f469}\u{200d}\u{1f4bb}wide",
            "",
            "e\u{301}e\u{301}e\u{301}",
            "日本語テキスト",
        ];
        for width in 0..=9u32 {
            let widths = vec![width; cells.len()];
            let expected = cells
                .iter()
                .map(|cell| clamp_table_cell(cell, width))
                .collect::<Vec<_>>()
                .join(" │ ");
            assert_eq!(format_table_row(&cells, &widths, " │ "), expected);
            for cell in cells {
                assert_eq!(
                    fit_table_cell_owned(cell.to_string(), width),
                    clamp_table_cell(cell, width),
                    "{cell:?} width={width}"
                );
            }
        }
        assert_eq!(format_table_row(&["x"], &[2, 3], "|"), "x |   ");
        let mut rule = String::new();
        push_table_separator(&mut rule, &[2, 1]);
        assert_eq!(rule, "───┼──");
    }
}

pub(crate) fn table_visible_len(state: &TableState) -> usize {
    let visible = state.visible_indices();
    if state.page_size == 0 {
        return visible.len();
    }

    let start = state
        .page
        .saturating_mul(state.page_size)
        .min(visible.len());
    let end = (start + state.page_size).min(visible.len());
    end.saturating_sub(start)
}

pub(crate) fn handle_vertical_nav(
    selected: &mut usize,
    max_index: usize,
    key_code: KeyCode,
) -> bool {
    match key_code {
        KeyCode::Up | KeyCode::Char('k') if *selected > 0 => {
            *selected -= 1;
            true
        }
        KeyCode::Down | KeyCode::Char('j') if *selected < max_index => {
            *selected += 1;
            true
        }
        _ => false,
    }
}

pub(crate) fn format_compact_number(value: f64) -> String {
    if value.fract().abs() < f64::EPSILON {
        return format!("{value:.0}");
    }

    let mut s = format!("{value:.2}");
    while s.contains('.') && s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    s
}

pub(crate) fn center_text(text: &str, width: usize) -> String {
    let text_width = crate::width::str_width(text);
    if text_width >= width {
        return text.to_string();
    }

    let total = width - text_width;
    let left = total / 2;
    let right = total - left;
    let mut centered = String::with_capacity(width);
    centered.extend(std::iter::repeat_n(' ', left));
    centered.push_str(text);
    centered.extend(std::iter::repeat_n(' ', right));
    centered
}

pub(crate) struct TextareaVLine {
    pub(crate) logical_row: usize,
    pub(crate) char_start: usize,
    pub(crate) char_count: usize,
}

pub(crate) fn textarea_build_visual_lines(lines: &[String], wrap_width: u32) -> Vec<TextareaVLine> {
    let mut out = Vec::new();
    for (row, line) in lines.iter().enumerate() {
        if line.is_empty() || wrap_width == u32::MAX {
            out.push(TextareaVLine {
                logical_row: row,
                char_start: 0,
                char_count: grapheme_count(line),
            });
            continue;
        }
        let mut seg_start = 0usize;
        let mut seg_chars = 0usize;
        let mut seg_width = 0u32;
        let mut word_break = None;
        for (idx, g) in line.graphemes(true).enumerate() {
            let cw = cluster_width(g);
            while seg_width + cw > wrap_width && seg_chars > 0 {
                let (end, used_width) = word_break.take().unwrap_or((idx, seg_width));
                out.push(TextareaVLine {
                    logical_row: row,
                    char_start: seg_start,
                    char_count: end - seg_start,
                });
                seg_start = end;
                seg_chars = idx - end;
                seg_width -= used_width;
            }
            seg_chars += 1;
            seg_width += cw;
            if g.chars().all(char::is_whitespace) {
                word_break = Some((idx + 1, seg_width));
            }
        }
        out.push(TextareaVLine {
            logical_row: row,
            char_start: seg_start,
            char_count: seg_chars,
        });
    }
    out
}

pub(crate) fn textarea_logical_to_visual(
    vlines: &[TextareaVLine],
    logical_row: usize,
    logical_col: usize,
) -> (usize, usize) {
    for (i, vl) in vlines.iter().enumerate() {
        if vl.logical_row != logical_row {
            continue;
        }
        let seg_end = vl.char_start + vl.char_count;
        if logical_col >= vl.char_start && logical_col < seg_end {
            return (i, logical_col - vl.char_start);
        }
        if logical_col == seg_end {
            let is_last_seg = vlines
                .get(i + 1)
                .is_none_or(|next| next.logical_row != logical_row);
            if is_last_seg {
                return (i, logical_col - vl.char_start);
            }
        }
    }
    (vlines.len().saturating_sub(1), 0)
}

pub(crate) fn textarea_visual_to_logical(
    vlines: &[TextareaVLine],
    visual_row: usize,
    visual_col: usize,
) -> (usize, usize) {
    if let Some(vl) = vlines.get(visual_row) {
        let logical_col = vl.char_start + visual_col.min(vl.char_count);
        (vl.logical_row, logical_col)
    } else {
        (0, 0)
    }
}

impl Context {
    #[doc = " The intrinsic `(width, height_in_rows)` `text` would occupy, in cells."]
    pub fn measure_text(&self, text: &str, max_width: Option<u16>) -> (u16, u16) {
        let budget = match max_width {
            Some(w) if w > 0 => w as u32,
            _ => u32::MAX,
        };

        let lines = crate::layout::wrap_lines(text, budget);
        let height = lines.len().max(1);
        let width = lines
            .iter()
            .map(|line| crate::width::str_width(line.as_str()))
            .max()
            .unwrap_or(0);

        (clamp_u16(width), clamp_u16(height))
    }

    #[doc = " The [`Rect`] a named widget/container occupied on the **last completed"]
    #[doc = " frame**, or `None` if no group with that `name` was rendered."]
    pub fn measured_rect(&self, name: &str) -> Option<Rect> {
        self.prev_group_rects
            .iter()
            .find(|(group_name, _)| group_name.as_ref() == name)
            .map(|(_, rect)| *rect)
    }

    #[doc = " Full border-box layout of a named group on the previous completed frame."]
    pub fn measured_layout_rect(&self, name: &str) -> Option<Rect> {
        self.prev_geometry
            .groups
            .iter()
            .find(|(group, _)| group.as_ref() == name)
            .map(|(_, rect)| *rect)
    }

    #[doc = " Full previous-frame layout rectangle of the currently focused widget."]
    pub fn focused_layout_rect(&self) -> Option<Rect> {
        let id = self.rollback.focused_widget_id.unwrap_or_else(|| {
            if self.prev_focus_count > 0 {
                self.focus_index % self.prev_focus_count
            } else {
                self.focus_index
            }
        });
        self.prev_geometry
            .focus
            .get(id)
            .copied()
            .flatten()
            .map(|target| target.rect)
    }
}

#[inline]
fn clamp_u16(value: usize) -> u16 {
    value.min(u16::MAX as usize) as u16
}

const ALLOWED_LINK_SCHEMES: [&str; 3] = ["http", "https", "mailto"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LinkError {
    #[doc = " The URL is empty."]
    Empty,
    #[doc = " The URL contains whitespace, a control character or a double quote."]
    InvalidCharacter,
    #[doc = " The URL has no `scheme:` prefix."]
    MissingScheme,
    #[doc = " The scheme is not in the allow-list (`http`, `https`, `mailto`)."]
    UnsupportedScheme,
    #[doc = " The scheme is allowed but the rest of the URL is missing or malformed."]
    MalformedUrl,
}

impl std::fmt::Display for LinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let msg = match self {
            Self::Empty => "the URL is empty",
            Self::InvalidCharacter => "the URL contains whitespace or control characters",
            Self::MissingScheme => "the URL has no scheme",
            Self::UnsupportedScheme => "only http, https and mailto links can be opened",
            Self::MalformedUrl => "the URL is malformed",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for LinkError {}

#[derive(Debug)]
pub(crate) enum OpenUrlError {
    #[doc = " The URL was refused by [`validate_link_url`]; nothing was spawned."]
    Rejected(LinkError),
    #[doc = " The opener process could not be spawned."]
    Spawn(std::io::Error),
}

impl std::fmt::Display for OpenUrlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Rejected(e) => write!(f, "{e}"),
            Self::Spawn(e) => write!(f, "{e}"),
        }
    }
}

pub(crate) fn validate_link_url(url: &str) -> Result<&str, LinkError> {
    if url.is_empty() {
        return Err(LinkError::Empty);
    }
    if url
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || c == '"')
    {
        return Err(LinkError::InvalidCharacter);
    }

    let (scheme, rest) = url.split_once(':').ok_or(LinkError::MissingScheme)?;
    let mut scheme_chars = scheme.chars();
    let scheme_is_valid = scheme_chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && scheme_chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    if !scheme_is_valid {
        return Err(LinkError::MissingScheme);
    }
    let Some(allowed) = ALLOWED_LINK_SCHEMES
        .iter()
        .find(|allowed| scheme.eq_ignore_ascii_case(allowed))
    else {
        return Err(LinkError::UnsupportedScheme);
    };

    let well_formed = if *allowed == "mailto" {
        !rest.is_empty()
    } else {
        rest.strip_prefix("//")
            .and_then(|after| after.split(['/', '?', '#']).next())
            .is_some_and(|authority| !authority.is_empty())
    };
    if !well_formed {
        return Err(LinkError::MalformedUrl);
    }
    Ok(url)
}

pub(crate) fn opener_command(url: &str) -> Option<(&'static str, Vec<&str>)> {
    #[cfg(target_os = "macos")]
    {
        Some(("open", vec![url]))
    }
    #[cfg(target_os = "linux")]
    {
        Some(("xdg-open", vec![url]))
    }
    #[cfg(target_os = "windows")]
    {
        Some(("rundll32.exe", vec!["url.dll,FileProtocolHandler", url]))
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        let _ = url;
        None
    }
}

pub(crate) fn terminal_is_remote_env(
    has_ssh_connection: bool,
    has_ssh_tty: bool,
    has_mosh_ip: bool,
) -> bool {
    has_ssh_connection || has_ssh_tty || has_mosh_ip
}

pub(crate) fn session_is_remote() -> bool {
    terminal_is_remote_env(
        std::env::var_os("SSH_CONNECTION").is_some(),
        std::env::var_os("SSH_TTY").is_some(),
        std::env::var_os("MOSH_IP").is_some(),
    )
}

pub(crate) fn open_url(url: &str) -> Result<(), OpenUrlError> {
    let url = validate_link_url(url).map_err(OpenUrlError::Rejected)?;
    if session_is_remote() {
        return Ok(());
    }
    let Some((program, args)) = opener_command(url) else {
        return Ok(());
    };
    std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(drop)
        .map_err(OpenUrlError::Spawn)
}

#[cfg(test)]
mod link_url_tests {
    use super::{LinkError, opener_command, validate_link_url};

    #[test]
    fn allows_http_https_and_mailto() {
        for url in [
            "http://example.com",
            "https://example.com",
            "HTTPS://Example.com/Path",
            "https://example.com/search?q=a&b=c|d^e%20f",
            "https://user@example.com:8443/a/b#frag",
            "https://[::1]:8080/",
            "mailto:someone@example.com",
            "MailTo:someone@example.com?subject=hi&body=x",
        ] {
            assert_eq!(validate_link_url(url), Ok(url), "{url}");
        }
    }

    #[test]
    fn rejects_disallowed_schemes() {
        for url in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,<b>x</b>",
            "custom-scheme:payload",
            "ms-settings:display",
            "vbscript:msgbox",
            "ftp://example.com",
            "C:\\Windows\\System32\\calc.exe",
        ] {
            assert_eq!(
                validate_link_url(url),
                Err(LinkError::UnsupportedScheme),
                "{url}"
            );
        }
    }

    #[test]
    fn rejects_empty_and_missing_scheme() {
        assert_eq!(validate_link_url(""), Err(LinkError::Empty));
        for url in [
            "example.com",
            "//example.com",
            ":foo",
            "1http://example.com",
            "/tmp/x",
        ] {
            assert_eq!(
                validate_link_url(url),
                Err(LinkError::MissingScheme),
                "{url}"
            );
        }
    }

    #[test]
    fn rejects_whitespace_control_chars_and_quotes() {
        for url in [
            " https://example.com",
            "https://example.com ",
            "https://example.com/a b",
            "https://example.com/\ta",
            "https://example.com/\na",
            "https://example.com/\ra",
            "https://example.com/\u{0}",
            "https://example.com/\u{1b}]8;;x",
            "https://example.com/\u{7f}",
            "https://example.com/\u{85}",
            "https://example.com/\u{9b}",
            "https://example.com/\u{a0}",
            "https://example.com/\u{2028}",
            "https://example.com/\"&calc",
        ] {
            assert_eq!(
                validate_link_url(url),
                Err(LinkError::InvalidCharacter),
                "{url:?}"
            );
        }
    }

    #[test]
    fn rejects_malformed_allowed_urls() {
        for url in [
            "https:",
            "https:example.com",
            "https://",
            "https:///path",
            "http://?q",
            "https:\\\\example.com",
            "mailto:",
        ] {
            assert_eq!(
                validate_link_url(url),
                Err(LinkError::MalformedUrl),
                "{url}"
            );
        }
    }

    #[test]
    fn opener_never_uses_a_shell() {
        let url = "https://example.com/?a=1&b=2";
        let command = opener_command(url);

        #[cfg(target_os = "windows")]
        assert_eq!(
            command,
            Some(("rundll32.exe", vec!["url.dll,FileProtocolHandler", url]))
        );
        #[cfg(target_os = "macos")]
        assert_eq!(command, Some(("open", vec![url])));
        #[cfg(target_os = "linux")]
        assert_eq!(command, Some(("xdg-open", vec![url])));
        #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
        assert_eq!(command, None);

        if let Some((program, args)) = opener_command(url) {
            let program = program.to_ascii_lowercase();
            assert!(!program.contains("cmd"), "{program}");
            assert!(!program.contains("powershell"), "{program}");
            assert!(!program.ends_with("sh"), "{program}");
            assert_eq!(args.last(), Some(&url), "URL must be one argv entry");
        }
    }
}

#[cfg(test)]
mod measure_tests {
    use crate::test_utils::TestBackend;
    use crate::{Border, Context, FrameState, Theme};

    #[test]
    fn measure_text_unwrapped_reports_widest_line_and_line_count() {
        let mut state = FrameState::default();
        let ui = Context::new(Vec::new(), 40, 10, &mut state, Theme::dark());

        let (w, h) = ui.measure_text("hello\nworld!", None);
        assert_eq!((w, h), (6, 2));

        assert_eq!(ui.measure_text("abc", None), (3, 1));

        assert_eq!(ui.measure_text("", None), (0, 1));
    }

    #[test]
    fn measure_text_wraps_to_budget_and_never_exceeds_it() {
        let mut state = FrameState::default();
        let ui = Context::new(Vec::new(), 40, 10, &mut state, Theme::dark());

        let (w, h) = ui.measure_text("alpha beta gamma", Some(5));
        assert!(w <= 5, "wrapped width {w} must not exceed the budget");
        assert_eq!(h, 3, "three 5-wide words wrap onto three rows");
        assert_eq!(w, 5);

        let (w, h) = ui.measure_text("abcdefghij", Some(4));
        assert!(w <= 4);
        assert!(h >= 3, "10 chars at width 4 need at least 3 rows, got {h}");
    }

    #[test]
    fn measure_text_some_zero_is_treated_as_unbounded() {
        let mut state = FrameState::default();
        let ui = Context::new(Vec::new(), 40, 10, &mut state, Theme::dark());
        assert_eq!(
            ui.measure_text("a b c\nlonger line", Some(0)),
            ui.measure_text("a b c\nlonger line", None),
        );
    }

    #[test]
    fn measure_text_counts_wide_cjk_glyphs_as_two_cells() {
        let mut state = FrameState::default();
        let ui = Context::new(Vec::new(), 40, 10, &mut state, Theme::dark());
        assert_eq!(ui.measure_text("한글", None), (4, 1));
    }

    #[test]
    fn measured_rect_is_none_on_first_frame() {
        let mut state = FrameState::default();
        let ui = Context::new(Vec::new(), 40, 10, &mut state, Theme::dark());
        assert!(ui.measured_rect("panel").is_none());
    }

    #[test]
    fn measured_rect_returns_group_geometry_after_a_render() {
        let mut backend = TestBackend::new(40, 10);

        backend.render(|ui| {
            let _ = ui.group("panel").border(Border::Rounded).col(|ui| {
                ui.text("hi");
            });
        });

        let mut seen: Option<crate::Rect> = None;
        backend.render(|ui| {
            seen = ui.measured_rect("panel");
            assert!(ui.measured_rect("does-not-exist").is_none());
        });

        let rect = seen.expect("named group must have a measured rect after render");
        assert!(
            rect.width > 0 && rect.height > 0,
            "measured rect must be non-empty, got {rect:?}"
        );
        assert!(rect.x + rect.width <= 40);
        assert!(rect.y + rect.height <= 10);
    }
}

#[cfg(test)]
mod deferred_draw_tests {
    use super::invoke_deferred_draw;
    use crate::buffer::{Buffer, KittyClipInfo};
    use crate::{Rect, Style};

    #[test]
    fn nested_draw_panic_restores_both_clip_stacks() {
        let mut buffer = Buffer::empty(Rect::new(0, 0, 20, 10));
        let outer_clip = Rect::new(1, 1, 18, 8);
        let outer_kitty = KittyClipInfo {
            top_clip_rows: 1,
            original_height: 12,
        };
        let outer_horizontal = crate::buffer::KittyHorizontalClipInfo {
            left_clip_cols: 1,
            original_width: 20,
        };
        buffer.push_clip(outer_clip);
        buffer.push_kitty_clip(outer_kitty);
        buffer.push_kitty_horizontal_clip(outer_horizontal);

        let result = invoke_deferred_draw(
            &mut buffer,
            Rect::new(2, 2, 10, 4),
            0,
            2,
            10,
            8,
            |buf, _| {
                let inner =
                    invoke_deferred_draw(buf, Rect::new(3, 3, 4, 2), 0, 0, 4, 2, |buf, rect| {
                        buf.set_string(rect.x, rect.y, "partial", Style::new());
                        panic!("nested raw draw failed");
                    });
                std::panic::resume_unwind(inner.expect_err("inner draw should panic"));
            },
        );

        assert!(result.is_err());
        assert_eq!(buffer.clip_stack, vec![outer_clip]);
        assert_eq!(buffer.kitty_clip_info_stack, vec![outer_kitty]);
        assert_eq!(buffer.kitty_horizontal_clip_stack, vec![outer_horizontal]);
    }

    #[test]
    fn multiple_regions_leave_no_clip_state_after_success() {
        let mut buffer = Buffer::empty(Rect::new(0, 0, 20, 10));
        for x in [0, 10] {
            invoke_deferred_draw(
                &mut buffer,
                Rect::new(x, 0, 10, 5),
                0,
                0,
                10,
                5,
                |buf, rect| {
                    buf.set_string(rect.x, rect.y, "ok", Style::new());
                },
            )
            .expect("draw should succeed");
        }

        assert!(buffer.clip_stack.is_empty());
        assert!(buffer.kitty_clip_info_stack.is_empty());
    }
}
