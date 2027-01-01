use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct GraphicsEmissionSupport {
    pub(super) real_terminal: bool,
    pub(super) capabilities: Capabilities,
    pub(super) force_kitty: bool,
    pub(super) force_sixel: bool,
    pub(super) force_iterm: bool,
}

impl GraphicsEmissionSupport {
    pub(crate) fn for_context(capabilities: Capabilities, real_terminal: bool) -> Self {
        Self {
            real_terminal,
            ..Self::detect(capabilities)
        }
    }

    pub(super) fn detect(capabilities: Capabilities) -> Self {
        let disable_kitty = force_env_enabled("SLT_DISABLE_KITTY");
        let disable_sixel = force_env_enabled("SLT_DISABLE_SIXEL");
        let disable_iterm = force_env_enabled("SLT_DISABLE_ITERM");
        Self {
            real_terminal: true,
            capabilities: Capabilities {
                kitty_graphics: (capabilities.kitty_graphics || term_is_kitty_graphics_host())
                    && !disable_kitty,
                sixel: (capabilities.sixel || term_is_sixel_host()) && !disable_sixel,
                iterm2: (capabilities.iterm2 || term_is_iterm_host()) && !disable_iterm,
                ..capabilities
            },
            force_kitty: force_env_enabled("SLT_FORCE_KITTY") && !disable_kitty,
            force_sixel: force_env_enabled("SLT_FORCE_SIXEL") && !disable_sixel,
            force_iterm: force_env_enabled("SLT_FORCE_ITERM") && !disable_iterm,
        }
    }

    #[cfg(any(test, feature = "pty-test"))]
    pub(super) fn capture() -> Self {
        Self::detect(probe_capabilities())
    }

    pub(crate) fn should_emit_kitty(self) -> bool {
        self.real_terminal && (self.capabilities.kitty_graphics || self.force_kitty)
    }

    pub(crate) fn should_emit_sprixel(self, protocol: SprixelProtocol) -> bool {
        if !self.real_terminal {
            return false;
        }
        match protocol {
            SprixelProtocol::Sixel => self.capabilities.sixel || self.force_sixel,
            SprixelProtocol::Iterm2 => self.capabilities.iterm2 || self.force_iterm,
            SprixelProtocol::Unknown => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SprixelProtocol {
    Sixel,
    Iterm2,
    Unknown,
}

pub(super) fn sprixel_protocol(seq: &str) -> SprixelProtocol {
    if seq.starts_with("\x1bPq") {
        SprixelProtocol::Sixel
    } else if seq.starts_with("\x1b]1337;File=") {
        SprixelProtocol::Iterm2
    } else {
        SprixelProtocol::Unknown
    }
}

pub(super) fn flush_raw_sequences(
    stdout: &mut impl Write,
    current: &Buffer,
    previous: &Buffer,
    row_offset: u32,
) -> io::Result<()> {
    if current.raw_sequences == previous.raw_sequences {
        return Ok(());
    }

    for (x, y, seq) in &current.raw_sequences {
        queue!(
            stdout,
            cursor::MoveTo(sat_u16(*x), sat_u16(row_offset + *y)),
            Print(seq)
        )?;
    }

    Ok(())
}

type SprixelKey = (u64, u32, u32, u32, u32);

#[inline]
pub(super) fn sprixel_key(p: &crate::buffer::SprixelPlacement) -> SprixelKey {
    (p.content_hash, p.x, p.y, p.cols, p.rows)
}

pub(super) fn previous_only_sprixel_rows(
    current: &Buffer,
    previous: &Buffer,
    mut should_emit: impl FnMut(&crate::buffer::SprixelPlacement) -> bool,
) -> smallvec::SmallVec<[u32; 8]> {
    use crate::buffer::SprixelCell;

    if previous.sprixels.is_empty() {
        return smallvec::SmallVec::new();
    }
    let current_keys: std::collections::HashSet<SprixelKey> =
        current.sprixels.iter().map(sprixel_key).collect();
    let mut rows = smallvec::SmallVec::<[u32; 8]>::new();
    for placement in &previous.sprixels {
        if !should_emit(placement) || current_keys.contains(&sprixel_key(placement)) {
            continue;
        }
        let Ok(cols) = usize::try_from(placement.cols) else {
            continue;
        };
        for row in 0..placement.rows {
            let Ok(row_index) = usize::try_from(row) else {
                continue;
            };
            let Some(start) = row_index.checked_mul(cols) else {
                continue;
            };
            let end = start.saturating_add(cols).min(placement.cells.len());
            if placement.cells.get(start..end).is_some_and(|cells| {
                cells
                    .iter()
                    .any(|cell| matches!(cell, SprixelCell::Opaque | SprixelCell::Mixed))
            }) {
                let y = placement.y.saturating_add(row);
                if current.area.contains(current.area.x, y) {
                    rows.push(y);
                }
            }
        }
    }
    rows.sort_unstable();
    rows.dedup();
    rows
}

fn sprixel_intersects_rows(placement: &crate::buffer::SprixelPlacement, rows: &[u32]) -> bool {
    let end = placement.y.saturating_add(placement.rows);
    rows.iter().any(|row| *row >= placement.y && *row < end)
}

fn sprixel_needs_reblit(
    placement: &crate::buffer::SprixelPlacement,
    current: &Buffer,
    previous: &Buffer,
    prev_keys: &std::collections::HashSet<SprixelKey>,
    redrawn_rows: &[u32],
) -> bool {
    use crate::buffer::SprixelCell;

    if !prev_keys.contains(&sprixel_key(placement)) {
        return true;
    }

    if sprixel_intersects_rows(placement, redrawn_rows) {
        return true;
    }

    let layout_shared = crate::buffer::same_layout(current, previous);
    for row in 0..placement.rows {
        let y = placement.y + row;
        if layout_shared
            && y >= current.area.y
            && y < current.area.bottom()
            && crate::buffer::row_diff_range(current, previous, (y - current.area.y) as usize)
                .is_none()
        {
            continue;
        }
        for col in 0..placement.cols {
            let idx = (row * placement.cols + col) as usize;
            match placement.cells.get(idx) {
                Some(SprixelCell::Opaque) | Some(SprixelCell::Mixed) => {}
                _ => continue,
            }
            let x = placement.x + col;
            let (Some(cell), Some(prev)) = (current.try_get(x, y), previous.try_get(x, y)) else {
                continue;
            };
            if cell != prev && !cell.symbol.is_empty() {
                return true;
            }
        }
    }

    false
}

pub(super) fn flush_sprixels(
    stdout: &mut impl Write,
    current: &Buffer,
    previous: &Buffer,
    row_offset: u32,
) -> io::Result<()> {
    flush_sprixels_inner(stdout, current, previous, row_offset, |_| true, &[])
}

#[cfg(test)]
pub(super) fn flush_sprixels_checked(
    stdout: &mut impl Write,
    current: &Buffer,
    previous: &Buffer,
    row_offset: u32,
    graphics_support: GraphicsEmissionSupport,
) -> io::Result<()> {
    flush_sprixels_checked_with_rows(stdout, current, previous, row_offset, graphics_support, &[])
}

pub(super) fn flush_sprixels_checked_with_rows(
    stdout: &mut impl Write,
    current: &Buffer,
    previous: &Buffer,
    row_offset: u32,
    graphics_support: GraphicsEmissionSupport,
    redrawn_rows: &[u32],
) -> io::Result<()> {
    flush_sprixels_inner(
        stdout,
        current,
        previous,
        row_offset,
        |placement| graphics_support.should_emit_sprixel(sprixel_protocol(&placement.seq)),
        redrawn_rows,
    )
}

pub(super) fn flush_sprixels_inner(
    stdout: &mut impl Write,
    current: &Buffer,
    previous: &Buffer,
    row_offset: u32,
    mut should_emit: impl FnMut(&crate::buffer::SprixelPlacement) -> bool,
    redrawn_rows: &[u32],
) -> io::Result<()> {
    if current.sprixels.is_empty() {
        return Ok(());
    }

    let prev_keys: std::collections::HashSet<SprixelKey> =
        previous.sprixels.iter().map(sprixel_key).collect();

    for placement in &current.sprixels {
        if should_emit(placement)
            && sprixel_needs_reblit(placement, current, previous, &prev_keys, redrawn_rows)
        {
            queue!(
                stdout,
                cursor::MoveTo(sat_u16(placement.x), sat_u16(row_offset + placement.y)),
                Print(&placement.seq)
            )?;
        }
    }
    Ok(())
}

pub(super) type RedrawnRows = smallvec::SmallVec<[u32; 8]>;

pub(crate) struct GraphicsPasses {
    pub(super) redrawn_rows: fn(&Buffer, &Buffer, GraphicsEmissionSupport) -> RedrawnRows,
    pub(super) kitty:
        fn(&mut KittyImageManager, &mut Sink, &[KittyPlacement], u32) -> io::Result<()>,
    pub(super) sprixels: SprixelPass,
}

type SprixelPass =
    fn(&mut Sink, &Buffer, &Buffer, u32, GraphicsEmissionSupport, &[u32]) -> io::Result<()>;

static GRAPHICS_PASSES: std::sync::OnceLock<GraphicsPasses> = std::sync::OnceLock::new();

pub(crate) fn enable_graphics_passes() {
    GRAPHICS_PASSES.get_or_init(|| GraphicsPasses {
        redrawn_rows: |current, previous, support| {
            previous_only_sprixel_rows(current, previous, |placement| {
                support.should_emit_sprixel(sprixel_protocol(&placement.seq))
            })
        },
        kitty: |manager, sink, placements, row_offset| manager.flush(sink, placements, row_offset),
        sprixels: |sink, current, previous, row_offset, support, rows| {
            flush_sprixels_checked_with_rows(sink, current, previous, row_offset, support, rows)
        },
    });
}

#[inline]
pub(super) fn graphics_passes() -> Option<&'static GraphicsPasses> {
    GRAPHICS_PASSES.get()
}
