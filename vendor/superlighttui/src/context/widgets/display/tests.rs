use super::*;
use crate::TestBackend;
use std::time::Duration;

#[test]
fn gradient_text_renders_content() {
    let mut backend = TestBackend::new(20, 4);
    backend.render(|ui| {
        ui.text("ABCD").gradient(Color::Red, Color::Blue);
    });

    backend.assert_contains("ABCD");
}

#[test]
fn timer_display_formats_minutes_seconds_centis() {
    let mut backend = TestBackend::new(20, 4);
    backend.render(|ui| {
        ui.timer_display(Duration::from_secs(83) + Duration::from_millis(450));
    });

    backend.assert_contains("01:23.45");
}

#[test]
fn divider_text_centers_label_evenly() {
    let mut backend = TestBackend::new(20, 4);
    backend.render(|ui| {
        let _ = ui.divider_text("Hi");
    });

    let buf = backend.buffer();
    let row: String = (0..20).map(|x| buf.get(x, 0).symbol.clone()).collect();
    assert_eq!(row, "──────── Hi ────────", "label should be centered");
}

#[test]
fn divider_text_odd_width_right_takes_extra() {
    let mut backend = TestBackend::new(21, 4);
    backend.render(|ui| {
        let _ = ui.divider_text("Hi");
    });

    let buf = backend.buffer();
    let row: String = (0..21).map(|x| buf.get(x, 0).symbol.clone()).collect();
    assert_eq!(
        row, "──────── Hi ─────────",
        "right side gets +1 on odd width"
    );
}
