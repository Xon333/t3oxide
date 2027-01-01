use std::time::Duration;

use crate::clock::Instant;
#[cfg(feature = "crossterm")]
use crate::terminal;
use crate::{Event, ToastLevel, context, layout, rect, widgets};

#[derive(Default)]
pub(crate) struct FocusState {
    pub scroll: layout::FocusScrollState,
    pub screen_ranges: std::collections::HashMap<u64, context::ScreenFocusRange>,
    pub screen_scopes_buf: Vec<context::ScreenFocusScope>,
    pub focus_index: usize,
    pub prev_focus_count: usize,
    pub prev_modal_active: bool,
    pub prev_modal_focus_start: usize,
    pub prev_modal_focus_count: usize,
    pub prev_modal_id: Option<usize>,
    pub modal_restore_index: Option<usize>,
    #[doc = " Issue #208: focus index at the end of the previous frame. `None` on"]
    #[doc = " the first frame so widgets do not falsely report `gained_focus`."]
    pub prev_focus_index: Option<usize>,
    #[doc = " Issue #217: persisted `name → focus_index` map from the most recent"]
    #[doc = " completed frame. Used at frame start to resolve a pending"]
    #[doc = " `focus_by_name(...)` against the previous render's registrations."]
    pub focus_name_map_prev: std::collections::HashMap<String, usize>,
    pub focus_name_map_buf: std::collections::HashMap<String, usize>,
    #[doc = " Issue #217: a name passed to `focus_by_name(...)` that has not yet"]
    #[doc = " been resolved. Consumed once the matching registration is found in"]
    #[doc = " `focus_name_map_prev`."]
    pub pending_focus_name: Option<String>,
    #[doc = " Issue #453: focus-slot metadata carried between frames."]
    pub identity: FocusIdentityCarry,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TextEntryKind {
    #[doc = " Single-line editor: printable keys plus Backspace, Delete, Left,"]
    #[doc = " Right, Home and End."]
    SingleLine,
    #[doc = " Multi-line editor: everything `SingleLine` owns plus Enter, Up and"]
    #[doc = " Down."]
    MultiLine,
    #[doc = " Issue #466: code editor: everything `MultiLine` owns plus Tab,"]
    #[doc = " Shift+Tab (indent / dedent), PageUp and PageDown."]
    Code,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct FocusSlotMeta {
    #[doc = " Issue #454: stable identity of the widget that owns the slot (a"]
    #[doc = " widget-state id, a hashed `register_focusable_keyed` key, or a hashed"]
    #[doc = " `register_focusable_named` name). `None` for positional slots."]
    pub key: Option<u64>,
    #[doc = " Issue #453: `Some` when the slot is a text-entry widget."]
    pub text_entry: Option<TextEntryKind>,
    #[doc = " Issue #465: `CHORD_*` bits for the Ctrl/Super chords the text widget"]
    #[doc = " handles itself (select all, copy/cut while a selection exists, undo /"]
    #[doc = " redo, kill line). Shortcut queries do not see those chords while the"]
    #[doc = " widget owns focus."]
    pub chords: u8,
    #[doc = " Issue #458: registered inside `Context::disabled(true, ..)`. The slot"]
    #[doc = " keeps its index but Tab and click-to-focus skip it."]
    pub disabled: bool,
}

pub(crate) const CHORD_SELECT_ALL: u8 = 1;
pub(crate) const CHORD_COPY_CUT: u8 = 2;
pub(crate) const CHORD_HISTORY: u8 = 4;
pub(crate) const CHORD_KILL_LINE: u8 = 8;

pub(crate) const STATE_FOCUS_KEY_BIT: u64 = 1 << 63;

pub(crate) fn next_state_focus_key() -> u64 {
    static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed) | STATE_FOCUS_KEY_BIT
}

pub(crate) fn hashed_focus_key(key: impl std::hash::Hash) -> u64 {
    use std::hash::Hasher as _;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut hasher);
    hasher.finish() & !STATE_FOCUS_KEY_BIT
}

#[derive(Debug, Default)]
pub(crate) struct FocusIdentity {
    #[doc = " Metadata recorded this frame, indexed by slot id."]
    pub slots: Vec<FocusSlotMeta>,
    #[doc = " Metadata recorded by the previous frame, indexed by slot id."]
    pub prev_slots: Vec<FocusSlotMeta>,
    #[doc = " Issue #453: text-entry ownership (kind and handled chords) at the"]
    #[doc = " start of this frame."]
    pub prev_text_entry: Option<(TextEntryKind, u8)>,
    #[doc = " Issue #454: key of the slot focus starts on. While set (and focus has"]
    #[doc = " not been moved explicitly this frame), focus follows this key instead"]
    #[doc = " of the slot number."]
    pub expected_key: Option<u64>,
    #[doc = " Issue #454: `focus_index` value the key rule is anchored to. Any other"]
    #[doc = " value means focus was moved explicitly and the positional rule applies."]
    pub origin_index: usize,
    #[doc = " Issue #454: key of the slot that was focused when the previous frame"]
    #[doc = " ended, for `gained_focus` / `lost_focus`."]
    pub prev_focused_key: Option<u64>,
}

impl FocusIdentity {
    pub(crate) fn seen_last_frame(&self, key: u64) -> bool {
        self.prev_slots.iter().any(|slot| slot.key == Some(key))
    }
}

impl FocusIdentityCarry {
    pub(crate) fn begin_frame(
        &mut self,
        target: usize,
        origin_index: usize,
        prev_focused: Option<usize>,
    ) -> FocusIdentity {
        let mut slots = std::mem::take(&mut self.slots_buf);
        slots.clear();
        let prev_slots = std::mem::take(&mut self.slots);
        let start = prev_slots.get(target).copied().unwrap_or_default();
        let prev_text_entry = self.text_claim.map(|kind| (kind, 0)).or(start
            .text_entry
            .filter(|_| !start.disabled)
            .map(|kind| (kind, start.chords)));
        let prev_focused_key = prev_focused
            .and_then(|id| prev_slots.get(id))
            .and_then(|slot| slot.key);
        FocusIdentity {
            slots,
            prev_slots,
            prev_text_entry,
            expected_key: start.key,
            origin_index,
            prev_focused_key,
        }
    }

    pub(crate) fn end_frame(
        &mut self,
        identity: &mut FocusIdentity,
        count: usize,
        text_claim: Option<TextEntryKind>,
    ) {
        let mut recycled = std::mem::take(&mut identity.prev_slots);
        recycled.clear();
        identity.slots.truncate(count);
        self.slots = std::mem::take(&mut identity.slots);
        self.slots_buf = recycled;
        self.text_claim = text_claim;
    }
}

#[derive(Debug, Default)]
pub(crate) struct FocusIdentityCarry {
    #[doc = " Slot metadata recorded by the most recent completed frame."]
    pub slots: Vec<FocusSlotMeta>,
    #[doc = " Recycled buffer the next frame records its slot metadata into."]
    pub slots_buf: Vec<FocusSlotMeta>,
    #[doc = " Issue #453: text-entry ownership claimed by a widget without a focus"]
    #[doc = " slot (an open command palette) on the most recent completed frame."]
    pub text_claim: Option<TextEntryKind>,
}

pub(crate) const DOUBLE_CLICK_WINDOW: std::time::Duration = std::time::Duration::from_millis(400);

#[derive(Default)]
pub(crate) struct LayoutFeedbackState {
    pub geometry: layout::GeometryFeedback,
    pub size: Option<(u32, u32)>,
    #[cfg(feature = "crossterm")]
    pub origin_row: Option<u32>,
    #[doc = " `(content_extent, viewport_extent, is_horizontal)` per scrollable last"]
    #[doc = " frame (#247). `is_horizontal` selects which `ScrollState` axis the"]
    #[doc = " `scrollable` binding updates."]
    pub prev_scroll_infos: Vec<(u32, u32, bool)>,
    pub prev_scroll_rects: Vec<rect::Rect>,
    pub prev_hit_map: Vec<rect::Rect>,
    #[doc = " Z-order metadata parallel to `prev_hit_map` (#439)."]
    pub prev_hit_meta: Vec<layout::HitMeta>,
    pub prev_allocated_areas: Vec<rect::Rect>,
    pub prev_group_rects: Vec<(std::sync::Arc<str>, rect::Rect)>,
    pub prev_content_map: Vec<(rect::Rect, rect::Rect)>,
    pub prev_focus_rects: Vec<(usize, rect::Rect)>,
    pub prev_focus_groups: Vec<Option<std::sync::Arc<str>>>,
    pub last_mouse_pos: Option<(u32, u32)>,
    #[doc = " Wall-clock time of the previous left-click `Down`, used to"]
    #[doc = " detect a double-click (a second click on the same cell within"]
    #[doc = " `DOUBLE_CLICK_WINDOW`, ~400ms). `None` after a double-click fires (so a"]
    #[doc = " triple click is not double-counted) or when no click has occurred."]
    pub last_click_at: Option<Instant>,
    #[doc = " Cell position of the previous left-click `Down`, paired with"]
    #[doc = " `last_click_at` for same-cell double-click detection."]
    pub last_click_pos: Option<(u32, u32)>,
}

#[derive(Default)]
pub(crate) struct DiagnosticsState {
    pub tick: u64,
    pub notification_queue: Vec<(String, ToastLevel, u64)>,
    pub debug_mode: bool,
    pub debug_layer: DebugLayer,
    #[doc = " Issue #268: whether the devtools inspector panel (Ctrl+F12) is active."]
    #[doc = " Independent of `debug_mode`/`debug_layer`. Round-trips through"]
    #[doc = " `Context::inspector_mode` like `debug_layer` so `set_inspector` persists."]
    pub inspector_mode: bool,
    pub fps_ema: f32,
    pub frame_started: Option<Instant>,
    pub clock_override: Option<Instant>,
    pub frame_interval: Duration,
    pub render_duration: Duration,
    pub flush_duration: Duration,
}

#[doc = " Which layers the F12 debug overlay should outline (issue #201)."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DebugLayer {
    #[doc = " Outline both the base tree and every active overlay/modal."]
    #[default]
    All,
    #[doc = " Outline only the topmost overlay (or the base if no overlay is"]
    #[doc = " active)."]
    TopMost,
    #[doc = " Outline only the base layer."]
    BaseOnly,
}

pub(crate) type FrameDeferredDrawSlot =
    Option<Box<dyn FnOnce(&mut crate::buffer::Buffer, crate::rect::Rect)>>;

#[derive(Default)]
pub(crate) struct FrameState {
    #[doc = " Issue #469: frames run under the accessible linear runtime. Copied"]
    #[doc = " into `Context::accessible`; `false` for every other run mode."]
    pub accessible: bool,
    pub consumed_buf: Vec<bool>,
    pub events_buf: Vec<Event>,
    pub pending_input: std::collections::VecDeque<Event>,
    #[doc = " Opt-in activation policy: settle changed layout/focus before its queued tail."]
    pub activation_settle_pending: bool,
    pub geometry_stack_buf: Vec<(usize, Option<usize>)>,
    pub hook_states: Vec<Box<dyn std::any::Any>>,
    pub named_states: std::collections::HashMap<&'static str, Box<dyn std::any::Any>>,
    #[doc = " Issue #215: runtime-string-keyed parallel of `named_states`. Persisted"]
    #[doc = " across frames; survives panics inside `error_boundary` (matching the"]
    #[doc = " `named_states` policy)."]
    pub keyed_states: std::collections::HashMap<String, Box<dyn std::any::Any>>,
    #[doc = " Issue #262: cross-frame partial-chord buffer for [`Context::key_chord`]."]
    #[doc = " Round-trips across frames using the same `std::mem::take` out/in policy"]
    #[doc = " as `keyed_states` (moved out in `Context::new`, restored at frame end in"]
    #[doc = " `run_frame_kernel`)."]
    pub chord_states: widgets::ChordState,
    #[doc = " Issue #248: persistent frame-clock timer table. Round-tripped through"]
    #[doc = " `Context` exactly like `named_states` — moved out at frame start, moved"]
    #[doc = " back at frame end where untouched slots are garbage-collected."]
    pub scheduler: widgets::SchedulerState,
    #[doc = " Issue #234: persistent async task registry backing `Context::spawn` /"]
    #[doc = " `Context::poll`. Round-tripped through `Context` exactly like"]
    #[doc = " `scheduler` — moved out at frame start, moved back at frame end. Gated"]
    #[doc = " behind `async`; absent (zero overhead) when the feature is off."]
    #[cfg(feature = "async")]
    pub async_tasks: context::AsyncTasks,
    pub screen_hook_map:
        std::collections::HashMap<u64, std::collections::HashMap<String, (usize, usize)>>,
    pub focus: FocusState,
    pub layout_feedback: LayoutFeedbackState,
    pub diagnostics: DiagnosticsState,
    #[doc = " Recycled command Vec (issue #150). `Context::new` swaps this into the"]
    #[doc = " new context (capacity preserved, len reset to 0). After `build_tree`"]
    #[doc = " drains the commands, the now-empty Vec is reclaimed back here."]
    pub commands_buf: Vec<crate::layout::Command>,
    #[doc = " Layout-tree storage reused across frames (issue #488): `build_tree_in`"]
    #[doc = " borrows from it and the kernel recycles the tree into it after render."]
    pub layout_arena: crate::layout::LayoutArena,
    #[doc = " Recycled per-frame layout collection scratch (issue #155). Same"]
    #[doc = " pattern as `commands_buf`: clear before use, restore after."]
    pub frame_data: crate::layout::FrameData,
    #[doc = " Recycled `Context::context_stack` Vec (issue #204). Empty/cleared at"]
    #[doc = " frame end (same pattern as `commands_buf`)."]
    pub context_stack_buf: Vec<Box<dyn std::any::Any>>,
    #[doc = " Recycled `Context::deferred_draws` Vec (issue #204). Slots are emptied"]
    #[doc = " (set to `None`) when callbacks fire; we clear before reuse."]
    pub deferred_draws_buf: Vec<FrameDeferredDrawSlot>,
    #[doc = " Recycled `rollback.group_stack` Vec (issue #204). Asserted empty at"]
    #[doc = " frame end before reclamation."]
    pub group_stack_buf: Vec<std::sync::Arc<str>>,
    #[doc = " Recycled `rollback.text_color_stack` Vec (issue #204). Asserted empty"]
    #[doc = " at frame end before reclamation."]
    pub text_color_stack_buf: Vec<Option<crate::style::Color>>,
    #[doc = " Recycled `Context::pending_tooltips` Vec (issue #204). Asserted empty"]
    #[doc = " at frame end before reclamation."]
    pub pending_tooltips_buf: Vec<context::PendingTooltip>,
    #[doc = " Recycled `Context::hovered_groups` set (issue #204). Cleared at the"]
    #[doc = " start of each frame by `build_hovered_groups`."]
    pub hovered_groups_buf: std::collections::HashSet<std::sync::Arc<str>>,
    #[doc = " Issue #273: per-call-site version keys recorded by"]
    #[doc = " [`ContainerBuilder::cached`](crate::ContainerBuilder::cached) on the"]
    #[doc = " previous frame, indexed by the order `cached` regions were declared."]
    #[doc = " Compared against this frame's keys to classify each cached region as a"]
    #[doc = " hit (key unchanged) or miss (key changed / new slot / first frame)."]
    #[doc = " Cleared on resize by [`clear_frame_layout_cache`] so every cached"]
    #[doc = " region misses after a geometry change. Round-trips through `Context`"]
    #[doc = " exactly like `commands_buf` (moved out at frame start, moved back at"]
    #[doc = " frame end). Empty (zero overhead) for apps that never call `cached`."]
    pub region_versions: Vec<u64>,
    #[doc = " Issue #273: recycled scratch Vec for the CURRENT frame's `cached`"]
    #[doc = " region keys (same alloc-reuse discipline as `commands_buf`). Cleared"]
    #[doc = " before reuse; swapped into `region_versions` at frame end so the keys"]
    #[doc = " recorded this frame become next frame's comparison baseline."]
    pub region_versions_buf: Vec<u64>,
    #[doc = " Persistent pointer bookkeeping (#439/#442): previous-frame slot flags,"]
    #[doc = " the active pointer capture and hover timing."]
    pub pointer: context::PointerState,
    #[cfg(feature = "crossterm")]
    pub selection: terminal::SelectionState,
    #[doc = " Issue #490: idle frame-skip bookkeeping (`RunConfig::idle_redraw`)."]
    pub idle: super::IdleState,
}
