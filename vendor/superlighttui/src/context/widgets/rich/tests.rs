use crate::TestBackend;

#[test]
fn streaming_markdown_skips_state_writes_when_unchanged() {
    use crate::widgets::StreamingMarkdownState;

    let mut state = StreamingMarkdownState::new();
    state.start();
    state.push("hello world\n");
    state.streaming = false;

    let mut tb = TestBackend::new(40, 4);
    tb.render(|ui| {
        let _ = ui.streaming_markdown(&mut state);
    });
    assert!(!state.in_code_block);
    assert!(state.code_block_lang.is_empty());

    tb.render(|ui| {
        let _ = ui.streaming_markdown(&mut state);
    });
    assert!(!state.in_code_block);
    assert!(state.code_block_lang.is_empty());
}
