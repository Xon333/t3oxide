use super::*;

#[test]
fn underline_extended_to_plain_never_reenables() {
    for style in [
        UnderlineStyle::Straight,
        UnderlineStyle::Double,
        UnderlineStyle::Curly,
        UnderlineStyle::Dotted,
        UnderlineStyle::Dashed,
    ] {
        let old = Style {
            modifiers: Modifiers::UNDERLINE,
            underline_style: style,
            ..Style::default()
        };
        let bytes = delta_bytes(&old, &Style::default());
        assert!(contains_seq(&bytes, b"\x1b[24m"));
        assert!(!contains_seq(&bytes, b"\x1b[4:"));
        let bytes = delta_bytes(&Style::default(), &old);
        if style == UnderlineStyle::Straight {
            assert!(contains_seq(&bytes, b"\x1b[4m"));
            assert!(!contains_seq(&bytes, b"\x1b[4:"));
        } else {
            assert!(
                String::from_utf8_lossy(&bytes)
                    .contains(&format!("\x1b[4:{}m", underline_style_param(style)))
            );
        }
        let bytes = delta_bytes(
            &old,
            &Style {
                underline_style: UnderlineStyle::Straight,
                ..old
            },
        );
        if style != UnderlineStyle::Straight {
            assert!(contains_seq(&bytes, b"\x1b[4:1m"));
        }
    }
}

fn count_move_tos(s: &str) -> usize {
    let bytes = s.as_bytes();
    let mut count = 0;
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] == 0x1b && bytes[i + 1] == b'[' {
            let mut j = i + 2;
            while j < bytes.len() && !(0x40..=0x7e).contains(&bytes[j]) {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'H' {
                count += 1;
            }
            i = j + 1;
        } else {
            i += 1;
        }
    }
    count
}

#[test]
fn flush_coalesces_consecutive_same_style_cells_into_one_run() {
    let area = Rect::new(0, 0, 20, 1);
    let mut current = Buffer::empty(area);
    let previous = Buffer::empty(area);
    let style = Style::new().fg(Color::Red);
    for x in 0..10u32 {
        let cell = current.get_mut(x, 0);
        cell.set_char('X');
        cell.set_style(style);
    }

    let mut out: Vec<u8> = Vec::new();
    flush_buffer_diff(
        &mut out,
        &current,
        &previous,
        ColorDepth::TrueColor,
        0,
        &mut String::new(),
    )
    .unwrap();
    let s = String::from_utf8(out).unwrap();

    assert_eq!(
        count_move_tos(&s),
        1,
        "expected 1 MoveTo for a coalesced run, got {} in {:?}",
        count_move_tos(&s),
        s
    );
    assert!(
        s.contains("XXXXXXXXXX"),
        "expected contiguous run 'XXXXXXXXXX' in {:?}",
        s
    );
}

#[test]
fn flush_normalizes_directly_mutated_cell_symbols() {
    let area = Rect::new(0, 0, 2, 1);
    let mut current = Buffer::empty(area);
    let previous = Buffer::empty(area);
    current.get_mut(0, 0).symbol = compact_str::CompactString::new("\x1b]52;c;payload");

    let mut out = Vec::new();
    flush_buffer_diff(
        &mut out,
        &current,
        &previous,
        ColorDepth::TrueColor,
        0,
        &mut String::new(),
    )
    .unwrap();

    let output = String::from_utf8(out).unwrap();
    assert!(output.contains('\u{FFFD}'));
    assert!(!output.contains("]52;c;payload"));
}

#[test]
fn flush_breaks_run_on_style_change() {
    let area = Rect::new(0, 0, 20, 1);
    let mut current = Buffer::empty(area);
    let previous = Buffer::empty(area);
    let red = Style::new().fg(Color::Red);
    let blue = Style::new().fg(Color::Blue);
    for x in 0..5u32 {
        let cell = current.get_mut(x, 0);
        cell.set_char('R');
        cell.set_style(red);
    }
    for x in 5..10u32 {
        let cell = current.get_mut(x, 0);
        cell.set_char('B');
        cell.set_style(blue);
    }

    let mut out: Vec<u8> = Vec::new();
    flush_buffer_diff(
        &mut out,
        &current,
        &previous,
        ColorDepth::TrueColor,
        0,
        &mut String::new(),
    )
    .unwrap();
    let s = String::from_utf8(out).unwrap();

    let moves = count_move_tos(&s);
    assert!(
        moves <= 2,
        "expected at most 2 MoveTos across a style boundary, got {} in {:?}",
        moves,
        s
    );
    assert!(s.contains("RRRRR"), "missing 'RRRRR' run in {:?}", s);
    assert!(s.contains("BBBBB"), "missing 'BBBBB' run in {:?}", s);
}

#[test]
fn flush_breaks_run_on_column_gap() {
    let area = Rect::new(0, 0, 20, 1);
    let mut current = Buffer::empty(area);
    let previous = Buffer::empty(area);
    let style = Style::new().fg(Color::Green);
    for x in 0..3u32 {
        current.get_mut(x, 0).set_char('A').set_style(style);
    }
    for x in 6..9u32 {
        current.get_mut(x, 0).set_char('B').set_style(style);
    }

    let mut out: Vec<u8> = Vec::new();
    flush_buffer_diff(
        &mut out,
        &current,
        &previous,
        ColorDepth::TrueColor,
        0,
        &mut String::new(),
    )
    .unwrap();
    let s = String::from_utf8(out).unwrap();

    assert_eq!(
        count_move_tos(&s),
        2,
        "expected 2 MoveTos across a column gap, got {} in {:?}",
        count_move_tos(&s),
        s
    );
    assert!(s.contains("AAA"), "missing 'AAA' run in {:?}", s);
    assert!(s.contains("BBB"), "missing 'BBB' run in {:?}", s);
}

#[test]
fn bufwriter_output_identical_to_direct_write() {
    let area = Rect::new(0, 0, 5, 1);
    let mut current = Buffer::empty(area);
    let previous = Buffer::empty(area);
    let style = Style::new().fg(Color::Rgb(255, 128, 0));
    for x in 0..5u32 {
        current.get_mut(x, 0).set_char('X').set_style(style);
    }

    let mut direct: Vec<u8> = Vec::new();
    flush_buffer_diff(
        &mut direct,
        &current,
        &previous,
        ColorDepth::TrueColor,
        0,
        &mut String::new(),
    )
    .unwrap();

    let mut buffered: BufWriter<Vec<u8>> = BufWriter::with_capacity(65536, Vec::new());
    flush_buffer_diff(
        &mut buffered,
        &current,
        &previous,
        ColorDepth::TrueColor,
        0,
        &mut String::new(),
    )
    .unwrap();
    buffered.flush().unwrap();
    let via_buf = buffered.into_inner().unwrap();

    assert_eq!(
        direct, via_buf,
        "BufWriter output must be byte-for-byte identical to direct write"
    );
}

#[test]
fn bufwriter_coalesces_writes_into_single_flush() {
    #[derive(Debug)]
    struct CountingWriter {
        buf: Vec<u8>,
        write_call_count: usize,
    }
    impl Write for CountingWriter {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            self.write_call_count += 1;
            self.buf.extend_from_slice(data);
            Ok(data.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let area = Rect::new(0, 0, 10, 1);
    let mut current = Buffer::empty(area);
    let previous = Buffer::empty(area);
    for x in 0..10u32 {
        let color = if x % 2 == 0 {
            Color::Rgb(255, 0, 0)
        } else {
            Color::Rgb(0, 255, 0)
        };
        current
            .get_mut(x, 0)
            .set_char('Z')
            .set_style(Style::new().fg(color));
    }

    let sink = CountingWriter {
        buf: Vec::new(),
        write_call_count: 0,
    };
    let mut bw = BufWriter::with_capacity(65536, sink);
    flush_buffer_diff(
        &mut bw,
        &current,
        &previous,
        ColorDepth::TrueColor,
        0,
        &mut String::new(),
    )
    .unwrap();
    bw.flush().unwrap();
    let inner = bw.into_inner().unwrap();

    assert_eq!(
        inner.write_call_count, 1,
        "expected 1 write syscall to sink, got {}",
        inner.write_call_count
    );
}

#[test]
fn flush_skips_unchanged_rows() {
    let area = Rect::new(0, 0, 20, 4);
    let mut current = Buffer::empty(area);
    let mut previous = Buffer::empty(area);
    for y in 0..4u32 {
        current.set_string(0, y, "identical-row-content", Style::new());
        previous.set_string(0, y, "identical-row-content", Style::new());
    }

    let mut out: Vec<u8> = Vec::new();
    flush_buffer_diff(
        &mut out,
        &current,
        &previous,
        ColorDepth::TrueColor,
        0,
        &mut String::new(),
    )
    .unwrap();
    assert!(
        out.is_empty(),
        "identical buffers must emit zero flush bytes; got {} bytes: {:?}",
        out.len(),
        out
    );
}

#[test]
fn flush_skips_only_matching_rows_in_mixed_diff() {
    let area = Rect::new(0, 0, 6, 3);
    let mut current = Buffer::empty(area);
    let mut previous = Buffer::empty(area);
    current.set_string(0, 0, "abcdef", Style::new());
    previous.set_string(0, 0, "abcdef", Style::new());
    current.set_string(0, 1, "xxxxxx", Style::new());
    previous.set_string(0, 1, "yyyyyy", Style::new());
    current.set_string(0, 2, "zzzzzz", Style::new());
    previous.set_string(0, 2, "zzzzzz", Style::new());

    let mut out: Vec<u8> = Vec::new();
    flush_buffer_diff(
        &mut out,
        &current,
        &previous,
        ColorDepth::TrueColor,
        0,
        &mut String::new(),
    )
    .unwrap();
    let s = String::from_utf8_lossy(&out);
    assert!(s.contains("xxxxxx"), "differing row must flush: {s:?}");
    assert!(
        !s.contains("abcdef"),
        "matching row 0 must not flush: {s:?}"
    );
    assert!(
        !s.contains("zzzzzz"),
        "matching row 2 must not flush: {s:?}"
    );
}

fn delta_bytes(old: &Style, new: &Style) -> Vec<u8> {
    let mut out = Vec::new();
    apply_style_delta(&mut out, old, new, ColorDepth::TrueColor).unwrap();
    out
}

#[test]
fn apply_style_delta_emits_blink_set_and_reset() {
    let on = delta_bytes(&Style::new(), &Style::new().blink());
    assert!(contains_seq(&on, b"\x1b[5m"), "blink set: {on:?}");
    let off = delta_bytes(&Style::new().blink(), &Style::new());
    assert!(contains_seq(&off, b"\x1b[25m"), "blink reset: {off:?}");
}

#[test]
fn apply_style_delta_emits_overline_set_and_reset() {
    let on = delta_bytes(&Style::new(), &Style::new().overline());
    assert!(contains_seq(&on, b"\x1b[53m"), "overline set: {on:?}");
    let off = delta_bytes(&Style::new().overline(), &Style::new());
    assert!(contains_seq(&off, b"\x1b[55m"), "overline reset: {off:?}");
}

#[test]
fn apply_style_delta_emits_curly_underline_subparameter() {
    let out = delta_bytes(
        &Style::new(),
        &Style::new().underline_style(UnderlineStyle::Curly),
    );
    assert!(contains_seq(&out, b"\x1b[4:3m"), "curly underline: {out:?}");
}

#[test]
fn apply_style_delta_emits_underline_color_and_reset() {
    let set = delta_bytes(
        &Style::new(),
        &Style::new().underline_color(Color::Rgb(255, 0, 0)),
    );
    assert!(
        contains_seq(&set, b"\x1b[58:2::255:0:0m"),
        "underline color set: {set:?}"
    );
    let clear = delta_bytes(
        &Style::new().underline_color(Color::Rgb(255, 0, 0)),
        &Style::new(),
    );
    assert!(
        contains_seq(&clear, b"\x1b[59m"),
        "underline color reset: {clear:?}"
    );
}

#[test]
fn apply_style_delta_underline_color_indexed_uses_sgr_58_5() {
    let out = delta_bytes(
        &Style::new(),
        &Style::new().underline_color(Color::Indexed(42)),
    );
    assert!(
        contains_seq(&out, b"\x1b[58:5:42m"),
        "indexed underline: {out:?}"
    );
}

#[test]
fn apply_style_full_emits_blink_overline_and_underline() {
    let mut out = Vec::new();
    let style = Style::new()
        .blink()
        .overline()
        .underline_style(UnderlineStyle::Dotted)
        .underline_color(Color::Rgb(0, 0, 255));
    apply_style(&mut out, &style, ColorDepth::TrueColor).unwrap();
    assert!(contains_seq(&out, b"\x1b[5m"), "blink: {out:?}");
    assert!(contains_seq(&out, b"\x1b[53m"), "overline: {out:?}");
    assert!(
        contains_seq(&out, b"\x1b[4:4m"),
        "dotted underline: {out:?}"
    );
    assert!(
        contains_seq(&out, b"\x1b[58:2::0:0:255m"),
        "underline color: {out:?}"
    );
}

#[test]
fn with_sink_captures_flush_bytes_and_drops_clean() {
    let mut term = Terminal::with_sink(10, 1, ColorDepth::TrueColor);
    term.buffer_mut()
        .set_string(0, 0, "Z", Style::new().fg(Color::Rgb(200, 50, 50)));
    term.flush().unwrap();
    let bytes = term.take_sink_bytes();
    let s = String::from_utf8_lossy(&bytes);
    assert!(s.contains("\u{1b}["), "missing CSI: {s:?}");
    assert!(s.contains('Z'), "missing glyph: {s:?}");
    assert!(term.take_sink_bytes().is_empty());
    drop(term);
}

#[test]
fn reused_run_buf_byte_identical_across_frames() {
    let area = Rect::new(0, 0, 12, 2);
    let make_frame = || {
        let mut current = Buffer::empty(area);
        let previous = Buffer::empty(area);
        current.set_string(0, 0, "hello world", Style::new().fg(Color::Rgb(1, 2, 3)));
        current.set_string(0, 1, "second line", Style::new().fg(Color::Rgb(4, 5, 6)));
        (current, previous)
    };

    let mut baseline: Vec<u8> = Vec::new();
    {
        let (mut a, mut b) = make_frame();
        __bench_flush_buffer_diff_mut_with_buf(
            &mut baseline,
            &mut a,
            &mut b,
            ColorDepth::TrueColor,
            &mut String::with_capacity(RUN_BUF_INITIAL_CAPACITY),
        )
        .unwrap();
    }

    let mut shared = String::with_capacity(RUN_BUF_INITIAL_CAPACITY);
    {
        let mut warm: Vec<u8> = Vec::new();
        let (mut a, mut b) = make_frame();
        __bench_flush_buffer_diff_mut_with_buf(
            &mut warm,
            &mut a,
            &mut b,
            ColorDepth::TrueColor,
            &mut shared,
        )
        .unwrap();
    }
    let cap_after_warm = shared.capacity();

    let mut reused: Vec<u8> = Vec::new();
    let (mut current, mut previous) = make_frame();
    __bench_flush_buffer_diff_mut_with_buf(
        &mut reused,
        &mut current,
        &mut previous,
        ColorDepth::TrueColor,
        &mut shared,
    )
    .unwrap();

    assert_eq!(
        baseline, reused,
        "reused run_buf must emit byte-identical output"
    );
    assert!(
        shared.capacity() >= cap_after_warm,
        "run_buf capacity must persist across frames"
    );
}

#[test]
fn osc8_hyperlink_emitted_verbatim_after_write_rewrite() {
    let area = Rect::new(0, 0, 8, 1);
    let mut current = Buffer::empty(area);
    let previous = Buffer::empty(area);
    let url = "https://example.com/x";
    current.set_string_linked(0, 0, "link", Style::new(), url);

    let mut out: Vec<u8> = Vec::new();
    flush_buffer_diff(
        &mut out,
        &current,
        &previous,
        ColorDepth::TrueColor,
        0,
        &mut String::new(),
    )
    .unwrap();

    let open = format!("\x1b]8;;{url}\x1b\\");
    assert!(
        contains_seq(&out, open.as_bytes()),
        "OSC 8 open must appear verbatim: {:?}",
        String::from_utf8_lossy(&out)
    );
    assert!(
        contains_seq(&out, b"\x1b]8;;\x1b\\"),
        "OSC 8 close must appear: {:?}",
        String::from_utf8_lossy(&out)
    );
}

pub(super) fn apply_ansi_to_screen(screen: &mut [Vec<String>], bytes: &[u8]) {
    apply_ansi_to_screen_with(screen, bytes, &|grapheme| UnicodeWidthStr::width(grapheme));
}

pub(super) fn apply_ansi_to_screen_with(
    screen: &mut [Vec<String>],
    bytes: &[u8],
    width_of: &dyn Fn(&str) -> usize,
) {
    use crate::width::UnicodeSegmentation;

    let put_text = |screen: &mut [Vec<String>], text: &str, row: usize, col: &mut usize| {
        for grapheme in text.graphemes(true) {
            let width = width_of(grapheme).max(1);
            if let Some(line) = screen.get_mut(row) {
                if let Some(cell) = line.get_mut(*col) {
                    *cell = grapheme.to_string();
                }
                for offset in 1..width {
                    if let Some(cell) = line.get_mut(*col + offset) {
                        cell.clear();
                    }
                }
            }
            *col += width;
        }
    };

    let mut row = 0usize;
    let mut col = 0usize;
    let mut i = 0usize;
    let mut text_start = None;
    while i < bytes.len() {
        if bytes[i] != 0x1b {
            text_start.get_or_insert(i);
            i += 1;
            continue;
        }
        if let Some(start) = text_start.take() {
            let text = std::str::from_utf8(&bytes[start..i]).expect("utf-8 text run");
            put_text(screen, text, row, &mut col);
        }
        match bytes.get(i + 1) {
            Some(b'[') => {
                let mut j = i + 2;
                while j < bytes.len() && !(0x40..=0x7e).contains(&bytes[j]) {
                    j += 1;
                }
                if bytes.get(j) == Some(&b'H') {
                    let params = std::str::from_utf8(&bytes[i + 2..j]).expect("ascii params");
                    let mut parts = params.split(';');
                    let r: usize = parts.next().and_then(|p| p.parse().ok()).unwrap_or(1);
                    let c: usize = parts.next().and_then(|p| p.parse().ok()).unwrap_or(1);
                    row = r.saturating_sub(1);
                    col = c.saturating_sub(1);
                }
                i = j + 1;
            }
            Some(b']') => {
                let mut j = i + 2;
                while j < bytes.len() && bytes[j] != 0x07 {
                    j += 1;
                }
                i = j + 1;
            }
            _ => i += 2,
        }
    }
    if let Some(start) = text_start {
        let text = std::str::from_utf8(&bytes[start..]).expect("utf-8 text run");
        put_text(screen, text, row, &mut col);
    }
}

pub(super) fn buffer_symbols(buffer: &Buffer) -> Vec<Vec<String>> {
    (buffer.area.y..buffer.area.bottom())
        .map(|y| {
            (buffer.area.x..buffer.area.right())
                .map(|x| buffer.get(x, y).symbol.to_string())
                .collect()
        })
        .collect()
}

#[test]
fn crlf_write_leaves_no_stale_glyph_after_flush() {
    let area = Rect::new(0, 0, 6, 1);
    let mut screen = vec![vec![" ".to_string(); 6]];
    let mut previous = Buffer::empty(area);
    previous.set_string(0, 0, "aXYb", Style::new());
    let mut out = Vec::new();
    let mut blank = Buffer::empty(area);
    __bench_flush_buffer_diff_mut_with_buf(
        &mut out,
        &mut previous,
        &mut blank,
        ColorDepth::TrueColor,
        &mut String::new(),
    )
    .unwrap();
    apply_ansi_to_screen(&mut screen, &out);
    assert_eq!(screen, buffer_symbols(&previous));

    let mut current = Buffer::empty(area);
    current.set_string(0, 0, "a\r\nb", Style::new());
    assert_eq!(current.get(1, 0).symbol, "\u{FFFD}");
    assert!(!current.get(2, 0).is_continuation());
    assert_eq!(current.get(2, 0).symbol, "b");

    out.clear();
    __bench_flush_buffer_diff_mut_with_buf(
        &mut out,
        &mut current,
        &mut previous,
        ColorDepth::TrueColor,
        &mut String::new(),
    )
    .unwrap();
    apply_ansi_to_screen(&mut screen, &out);
    assert_eq!(
        screen,
        buffer_symbols(&current),
        "stale glyph left on screen"
    );
}

#[test]
fn vs16_cluster_is_repositioned_not_padded() {
    let area = Rect::new(0, 0, 8, 1);
    let mut current = Buffer::empty(area);
    current.set_string(0, 0, "A\u{2764}\u{FE0F}BC", Style::new());
    let mut out = Vec::new();
    flush_buffer_diff(
        &mut out,
        &current,
        &Buffer::empty(area),
        ColorDepth::TrueColor,
        0,
        &mut String::new(),
    )
    .unwrap();
    let text = String::from_utf8(out).unwrap();
    assert_eq!(
        text,
        "\x1b[1;1HA\x1b[1;3H \x1b[1;2H\u{2764}\u{FE0F}\x1b[1;4HBC\x1b[0m"
    );
    assert!(
        !text.contains("\u{FE0F} "),
        "no padding space after the cluster"
    );
}

#[test]
fn tmux_vs16_fallback_emits_text_presentation() {
    let area = Rect::new(0, 0, 8, 1);
    let mut current = Buffer::empty(area);
    current.set_string(0, 0, "A\u{2764}\u{FE0F}BC", Style::new());
    let policy = WidthPolicy {
        conservative: true,
        ..WidthPolicy::default()
    }
    .with_tmux_vs16_fallback(true);
    assert!(policy.text_presentation);
    let mut out = Vec::new();
    flush_buffer_diff_rows(
        &mut out,
        &current,
        &Buffer::empty(area),
        ColorDepth::TrueColor,
        0,
        &mut String::new(),
        &[],
        policy,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "\x1b[1;1HA\x1b[1;3H \x1b[1;2H\u{2764}\x1b[1;4HBC\x1b[0m"
    );

    let trusting = WidthPolicy::default().with_tmux_vs16_fallback(true);
    assert!(!trusting.text_presentation);
}

#[test]
fn vs16_row_stays_in_sync_on_one_and_two_column_terminals() {
    for vs16_columns in [1usize, 2] {
        let width_of = |grapheme: &str| {
            if grapheme.contains('\u{FE0F}') {
                vs16_columns
            } else {
                UnicodeWidthStr::width(grapheme)
            }
        };
        let area = Rect::new(0, 0, 8, 1);
        let mut screen = vec![vec![" ".to_string(); 8]];
        let mut previous = Buffer::empty(area);
        for tail in ["x", "y", "x"] {
            let mut current = Buffer::empty(area);
            current.set_string(0, 0, &format!("|A\u{2764}\u{FE0F}B{tail}|"), Style::new());
            let mut out = Vec::new();
            flush_buffer_diff(
                &mut out,
                &current,
                &previous,
                ColorDepth::TrueColor,
                0,
                &mut String::new(),
            )
            .unwrap();
            apply_ansi_to_screen_with(&mut screen, &out, &width_of);
            let mut expected = buffer_symbols(&current);
            if vs16_columns == 1 {
                expected[0][3] = " ".to_string();
            }
            assert_eq!(
                screen, expected,
                "{vs16_columns}-column terminal, tail {tail}"
            );
            previous = current;
        }
    }
}

#[test]
fn ascii_and_cjk_rows_keep_golden_bytes() {
    let area = Rect::new(0, 0, 10, 2);
    let mut current = Buffer::empty(area);
    current.set_string(0, 0, "AB\u{4E16}C", Style::new());
    current.set_string(2, 1, "hi \u{D55C}\u{AE00}", Style::new().fg(Color::Red));
    let mut out = Vec::new();
    flush_buffer_diff(
        &mut out,
        &current,
        &Buffer::empty(area),
        ColorDepth::TrueColor,
        0,
        &mut String::new(),
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "\x1b[1;1HAB\u{4E16}C\x1b[2;3H\x1b[0m\x1b[31mhi \u{D55C}\u{AE00}\x1b[0m"
    );
}

#[test]
fn conservative_width_policy_repositions_after_emoji() {
    let area = Rect::new(0, 0, 8, 1);
    let mut current = Buffer::empty(area);
    current.set_string(0, 0, "\u{1F600}ab", Style::new());
    let policy = WidthPolicy {
        conservative: true,
        ..WidthPolicy::default()
    };
    let mut out = Vec::new();
    flush_buffer_diff_rows(
        &mut out,
        &current,
        &Buffer::empty(area),
        ColorDepth::TrueColor,
        0,
        &mut String::new(),
        &[],
        policy,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "\x1b[1;1H\u{1F600}\x1b[1;3Hab\x1b[0m"
    );
}
