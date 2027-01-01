use super::*;

#[doc = " Benchmark-only entry point for the per-frame buffer flush."]
#[doc(hidden)]
pub fn __bench_flush_buffer_diff<W: Write>(
    w: &mut W,
    current: &Buffer,
    previous: &Buffer,
    color_depth: ColorDepth,
) -> io::Result<()> {
    let mut run_buf = String::with_capacity(RUN_BUF_INITIAL_CAPACITY);
    flush_buffer_diff(w, current, previous, color_depth, 0, &mut run_buf)
}

#[doc = " Mutable-buffer variant of [`__bench_flush_buffer_diff`] (issue #171)."]
#[doc(hidden)]
pub fn __bench_flush_buffer_diff_mut<W: Write>(
    w: &mut W,
    current: &mut Buffer,
    previous: &mut Buffer,
    color_depth: ColorDepth,
) -> io::Result<()> {
    let mut run_buf = String::with_capacity(RUN_BUF_INITIAL_CAPACITY);
    __bench_flush_buffer_diff_mut_with_buf(w, current, previous, color_depth, &mut run_buf)
}

#[doc = " Reuse-aware variant of [`__bench_flush_buffer_diff_mut`] that threads a"]
#[doc = " caller-owned `run_buf` (issue #269), mirroring how the real backends carry"]
#[doc = " the buffer across frames."]
#[doc(hidden)]
pub fn __bench_flush_buffer_diff_mut_with_buf<W: Write>(
    w: &mut W,
    current: &mut Buffer,
    previous: &mut Buffer,
    color_depth: ColorDepth,
    run_buf: &mut String,
) -> io::Result<()> {
    flush_buffer_diff(w, current, previous, color_depth, 0, run_buf)
}

#[doc = " Opaque test fixture wrapping `KittyImageManager` + a placements list."]
#[doc(hidden)]
pub struct __BenchKittyFixture {
    mgr: KittyImageManager,
    placements: Vec<KittyPlacement>,
}

#[doc = " Build a self-contained kitty-flush fixture for the perf alloc suite"]
#[doc = " (issue #206). `n` is the number of distinct images."]
#[doc(hidden)]
pub fn __bench_new_kitty_fixture(n: usize) -> __BenchKittyFixture {
    let mut placements = Vec::with_capacity(n);
    for i in 0..n {
        let mut rgba = vec![0u8; 256];
        rgba[0] = i as u8;
        let content_hash = crate::buffer::hash_rgba(&rgba);
        placements.push(KittyPlacement {
            content_hash,
            rgba: std::sync::Arc::new(rgba),
            src_width: 8,
            src_height: 8,
            x: (i as u32) * 4,
            y: (i as u32) * 2,
            cols: 4,
            rows: 2,
            crop_y: 0,
            crop_h: 0,
        });
    }
    __BenchKittyFixture {
        mgr: KittyImageManager::new(),
        placements,
    }
}

impl __BenchKittyFixture {
    #[doc = " Strong-count snapshot of the inner `Arc<Vec<u8>>` for each placement."]
    #[doc = " Used by the alloc-budget tests to confirm no extra Arc clones leak"]
    #[doc = " past the manager's stored `prev_placements`."]
    #[doc(hidden)]
    pub fn rgba_strong_counts(&self) -> Vec<usize> {
        self.placements
            .iter()
            .map(|p| std::sync::Arc::strong_count(&p.rgba))
            .collect()
    }

    #[doc = " Run the inline-mode flush path with the given row offset. Writes"]
    #[doc = " terminal escapes into `sink` and updates the internal manager state."]
    #[doc(hidden)]
    pub fn flush_inline<W: Write>(&mut self, sink: &mut W, row_offset: u32) -> io::Result<()> {
        self.mgr.flush(sink, &self.placements, row_offset)
    }

    #[doc = " Number of placements in this fixture."]
    #[doc(hidden)]
    pub fn len(&self) -> usize {
        self.placements.len()
    }

    #[doc = " Whether this fixture has zero placements."]
    #[doc(hidden)]
    pub fn is_empty(&self) -> bool {
        self.placements.is_empty()
    }
}

#[doc = " Benchmark-only entry point for the Kitty image flush path."]
#[doc(hidden)]
pub fn __bench_flush_kitty<W: Write>(sink: &mut W, n: usize, row_offset: u32) -> io::Result<()> {
    let mut fixture = __bench_new_kitty_fixture(n);
    fixture.flush_inline(sink, row_offset)
}

#[doc = " Opaque test/bench fixture wrapping two `Buffer`s populated with structurally"]
#[doc = " identical sprixel placements, used to drive the [`flush_sprixels`] re-blit"]
#[doc = " path. `SprixelPlacement` is `pub(crate)`, so this fixture owns construction"]
#[doc = " and exposes only `Write`-based flush entry points across the crate boundary."]
#[doc(hidden)]
pub struct __BenchSprixelFixture {
    current: Buffer,
    previous: Buffer,
}

#[doc = " Build a self-contained sprixel-reblit fixture for the perf suite."]
#[doc(hidden)]
pub fn __bench_new_sprixel_fixture(n: usize) -> __BenchSprixelFixture {
    use crate::buffer::{SprixelCell, SprixelPlacement};

    let height = (n as u32 * 3).max(1);
    let area = Rect::new(0, 0, 8, height);
    let mut current = Buffer::empty(area);
    let mut previous = Buffer::empty(area);

    for i in 0..n {
        let placement = SprixelPlacement {
            content_hash: 0x5000 + i as u64,
            seq: "<SIXEL>".into(),
            x: 0,
            y: i as u32 * 3,
            cols: 4,
            rows: 2,
            cells: vec![SprixelCell::Opaque; 8],
        };
        current.sprixels.push(placement.clone());
        previous.sprixels.push(placement);
    }

    __BenchSprixelFixture { current, previous }
}

impl __BenchSprixelFixture {
    #[doc = " Run [`flush_sprixels`] once, writing any re-blitted graphics into `sink`."]
    #[doc = " A steady-state fixture emits nothing; this measures the no-damage scan"]
    #[doc = " cost (hash-set build + per-row shortcut) on the hot path."]
    #[doc(hidden)]
    pub fn flush<W: Write>(&self, sink: &mut W, row_offset: u32) -> io::Result<()> {
        flush_sprixels(sink, &self.current, &self.previous, row_offset)
    }

    #[doc = " Number of sprixel placements in this fixture."]
    #[doc(hidden)]
    pub fn len(&self) -> usize {
        self.current.sprixels.len()
    }

    #[doc = " Whether this fixture has zero placements."]
    #[doc(hidden)]
    pub fn is_empty(&self) -> bool {
        self.current.sprixels.is_empty()
    }
}

#[doc = " Benchmark-only entry point for the optimized sprixel re-blit scan."]
#[doc(hidden)]
pub fn __bench_flush_sprixels<W: Write>(sink: &mut W, n: usize, row_offset: u32) -> io::Result<()> {
    let fixture = __bench_new_sprixel_fixture(n);
    if fixture.is_empty() {
        return Ok(());
    }
    debug_assert_eq!(fixture.len(), n);
    fixture.flush(sink, row_offset)
}
