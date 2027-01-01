use super::*;
use crate::layout::{HitMeta, NO_HIT_PARENT};
use smallvec::SmallVec;
use std::cell::OnceCell;

pub(crate) const HIT_PASSTHROUGH: u8 = 1 << 0;
pub(crate) const HIT_BUBBLE: u8 = 1 << 1;
pub(crate) const SCROLL_CONTAIN: u8 = 1 << 2;
pub(crate) const HIT_DRAGGABLE: u8 = 1 << 3;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Press {
    #[doc = " Index into `Context::events`."]
    pub event_index: usize,
    #[doc = " Cell position of the press."]
    pub pos: (u32, u32),
    #[doc = " Which button was pressed."]
    pub button: MouseButton,
    #[doc = " Modifier keys held at the press."]
    pub modifiers: KeyModifiers,
    #[doc = " Second left press on the same cell inside the double-click window."]
    pub double: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PointerCapture {
    #[doc = " Winner of the capturing press, if any slot was hit, as an id of the"]
    #[doc = " frame the press was resolved against. Keyed captures are re-resolved"]
    #[doc = " to the current id of `key` every frame."]
    pub target: Option<usize>,
    #[doc = " Stable identity of the captured widget (focus key, focus name or"]
    #[doc = " group name), so capture survives slots inserted before it. `None` for"]
    #[doc = " anonymous containers, which are captured by slot position."]
    pub key: Option<u64>,
    #[doc = " Button that started the gesture."]
    pub button: MouseButton,
    #[doc = " Last pointer position seen during the gesture."]
    pub last: (u32, u32),
    #[doc = " Whether the pointer moved with the button held since the press."]
    pub moved: bool,
}

#[derive(Default)]
pub(crate) struct PointerState {
    #[doc = " Slot flags recorded by the previous frame, indexed by interaction id."]
    pub hit_flags_prev: Vec<u8>,
    #[doc = " Recycled buffer for the current frame's slot flags."]
    pub hit_flags_buf: Vec<u8>,
    #[doc = " Active pointer capture carried across frames (#442)."]
    pub capture: Option<PointerCapture>,
    #[doc = " `ScrollState` ids marked `overscroll_contain` last frame (#440)."]
    pub contain_prev: Vec<u64>,
    #[doc = " Recycled buffer for this frame's contained scroll ids."]
    pub contain_buf: Vec<u64>,
    #[doc = " Recycled buffer for this frame's scroll anchoring policies (#443)."]
    pub scroll_policy_buf: Vec<crate::layout::ScrollPolicy>,
    #[doc = " `RunConfig::click_on_release`, refreshed by the frame kernel."]
    pub click_on_release: bool,
    #[doc = " Text-selection edge auto-scroll for the next frame: `ScrollState` id"]
    #[doc = " and direction (#445). Written by the frame kernel."]
    pub selection_autoscroll: Option<(u64, i8)>,
    #[doc = " `RunConfig::tooltip_delay` (#452)."]
    pub tooltip_delay: std::time::Duration,
    #[doc = " `RunConfig::hover_timeout` (#452)."]
    pub hover_timeout: Option<std::time::Duration>,
    #[doc = " Hover winner and the instant it became the winner (#452)."]
    pub hover_tracked: Option<(Option<usize>, crate::clock::Instant)>,
    #[doc = " Instant of the most recent frame that carried a mouse event."]
    pub last_motion: Option<crate::clock::Instant>,
    #[doc = " Pointer shapes recorded by the previous frame, by interaction id."]
    pub shapes_prev: Vec<(usize, crate::PointerShape)>,
    #[doc = " Recycled buffer for this frame's pointer shapes."]
    pub shapes_buf: Vec<(usize, crate::PointerShape)>,
    #[doc = " Pointer shape under the hover winner after the last frame."]
    pub pointer_wanted: Option<crate::PointerShape>,
    #[doc = " Stable widget keys of the previous frame's slots: `(slot id, key)`."]
    pub slot_keys_prev: Vec<(usize, u64)>,
    #[doc = " Recycled buffer for this frame's slot keys."]
    pub slot_keys_buf: Vec<(usize, u64)>,
}

impl PointerState {
    pub(crate) fn configure(&mut self, config: &crate::RunConfig) {
        self.click_on_release = config.click_on_release;
        self.tooltip_delay = config.tooltip_delay;
        self.hover_timeout = config.hover_timeout;
    }

    pub(crate) fn reset_capture(&mut self) {
        self.capture = None;
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct GestureRecord {
    pub target: usize,
    #[doc = " Widget key of the captured slot; records with a key are matched by"]
    #[doc = " key, anonymous ones by slot id."]
    pub key: Option<u64>,
    pub pressed: bool,
    pub released: bool,
    pub drag_started: bool,
    pub drag_delta: (i32, i32),
    pub modifiers: KeyModifiers,
}

#[derive(Default)]
pub(crate) struct Gestures {
    #[doc = " One record per slot that was pressed, dragged or released this frame."]
    pub records: SmallVec<[GestureRecord; 2]>,
    #[doc = " Slots activated by a press and release inside the same slot"]
    #[doc = " (`click_on_release` mode): previous-frame slot id and widget key."]
    pub release_activations: SmallVec<[(usize, Option<u64>); 2]>,
    #[doc = " Capture still active at the end of the frame."]
    pub capture_out: Option<PointerCapture>,
}

impl Gestures {
    fn record(&mut self, target: Option<usize>, key: Option<u64>) -> Option<&mut GestureRecord> {
        let target = target?;
        let index = match self.records.iter().position(|r| match key {
            Some(key) => r.key == Some(key),
            None => r.key.is_none() && r.target == target,
        }) {
            Some(index) => index,
            None => {
                self.records.push(GestureRecord {
                    target,
                    key,
                    ..GestureRecord::default()
                });
                self.records.len() - 1
            }
        };
        self.records.get_mut(index)
    }
}

#[derive(Default)]
pub(crate) struct PointerFrame {
    #[doc = " Every press this frame, in event order."]
    pub presses: SmallVec<[Press; 2]>,
    #[doc = " Previous-frame z-order metadata, parallel to `Context::prev_hit_map`."]
    pub hit_meta: Vec<HitMeta>,
    #[doc = " Previous-frame slot flags (passthrough), indexed by interaction id."]
    pub hit_flags_prev: Vec<u8>,
    #[doc = " This frame's slot flags, swapped into `PointerState` at frame end."]
    pub hit_flags: Vec<u8>,
    #[doc = " Nesting depth of scopes whose containers are hit-transparent."]
    pub passthrough_depth: u32,
    #[doc = " Capture carried in from the previous frame (#442)."]
    pub capture_in: Option<PointerCapture>,
    #[doc = " `ScrollState` ids marked `overscroll_contain` last frame (#440)."]
    pub contain_prev: Vec<u64>,
    #[doc = " `ScrollState` ids marked `overscroll_contain` this frame."]
    pub contain: Vec<u64>,
    #[doc = " Anchoring / stick-to-bottom policy of every `ScrollState` bound this"]
    #[doc = " frame, consumed by the layout pass (#443)."]
    pub scroll_policies: Vec<crate::layout::ScrollPolicy>,
    #[doc = " `RunConfig::click_on_release` for this frame."]
    pub click_on_release: bool,
    #[doc = " Selection edge auto-scroll requested by the previous frame (#445)."]
    pub selection_autoscroll: Option<(u64, i8)>,
    #[doc = " `RunConfig::tooltip_delay` for this frame (#452)."]
    pub tooltip_delay: std::time::Duration,
    #[doc = " `RunConfig::hover_timeout` for this frame (#452)."]
    pub hover_timeout: Option<std::time::Duration>,
    #[doc = " Hover winner tracked across frames and when it started (#452)."]
    pub hover_tracked: Option<(Option<usize>, crate::clock::Instant)>,
    #[doc = " Instant of the most recent earlier frame with a mouse event."]
    pub last_motion: Option<crate::clock::Instant>,
    #[doc = " Previous-frame pointer shapes by interaction id (#452)."]
    pub shapes_prev: Vec<(usize, crate::PointerShape)>,
    #[doc = " This frame's pointer shapes by interaction id."]
    pub shapes: Vec<(usize, crate::PointerShape)>,
    #[doc = " Previous-frame widget keys by slot id (capture identity)."]
    pub slot_keys_prev: Vec<(usize, u64)>,
    #[doc = " This frame's widget keys by slot id."]
    pub slot_keys: Vec<(usize, u64)>,
    #[doc = " Key of the widget that registered last; the next interaction slot"]
    #[doc = " belongs to it."]
    pub pending_key: Option<u64>,
    gestures: OnceCell<Gestures>,
    targets: OnceCell<SmallVec<[Option<usize>; 2]>>,
    hover_target: OnceCell<Option<usize>>,
}

impl PointerFrame {
    pub(crate) fn begin(state: &mut FrameState) -> Self {
        let mut hit_flags = std::mem::take(&mut state.pointer.hit_flags_buf);
        hit_flags.clear();
        let mut contain = std::mem::take(&mut state.pointer.contain_buf);
        contain.clear();
        let mut scroll_policies = std::mem::take(&mut state.pointer.scroll_policy_buf);
        scroll_policies.clear();
        let mut shapes = std::mem::take(&mut state.pointer.shapes_buf);
        shapes.clear();
        let mut slot_keys = std::mem::take(&mut state.pointer.slot_keys_buf);
        slot_keys.clear();
        Self {
            presses: SmallVec::new(),
            hit_meta: std::mem::take(&mut state.layout_feedback.prev_hit_meta),
            hit_flags_prev: std::mem::take(&mut state.pointer.hit_flags_prev),
            hit_flags,
            passthrough_depth: 0,
            capture_in: state.pointer.capture,
            contain_prev: std::mem::take(&mut state.pointer.contain_prev),
            contain,
            scroll_policies,
            click_on_release: state.pointer.click_on_release,
            selection_autoscroll: state.pointer.selection_autoscroll,
            tooltip_delay: state.pointer.tooltip_delay,
            hover_timeout: state.pointer.hover_timeout,
            hover_tracked: state.pointer.hover_tracked,
            last_motion: state.pointer.last_motion,
            shapes_prev: std::mem::take(&mut state.pointer.shapes_prev),
            shapes,
            slot_keys_prev: std::mem::take(&mut state.pointer.slot_keys_prev),
            slot_keys,
            pending_key: None,
            gestures: OnceCell::new(),
            targets: OnceCell::new(),
            hover_target: OnceCell::new(),
        }
    }

    pub(crate) fn hover_timed_out(&self, now: crate::clock::Instant, has_mouse: bool) -> bool {
        match (self.hover_timeout, self.last_motion) {
            (Some(timeout), Some(last)) if !has_mouse => {
                now.saturating_duration_since(last) >= timeout
            }
            _ => false,
        }
    }

    pub(crate) fn with_presses(mut self, presses: SmallVec<[Press; 2]>) -> Self {
        self.presses = presses;
        self
    }
}

type HitRank = (u16, u16, std::cmp::Reverse<u64>, u32);

fn rect_contains(rect: &Rect, (x, y): (u32, u32)) -> bool {
    x >= rect.x && x < rect.right() && y >= rect.y && y < rect.bottom()
}

pub(crate) fn overlay_panel_at(
    hit_map: &[Rect],
    hit_meta: &[HitMeta],
    hit_flags: &[u8],
    pos: (u32, u32),
    area: (u32, u32),
) -> Option<Rect> {
    let winner = hit_test_slots(hit_map, hit_meta, hit_flags, pos)?;
    if hit_meta.get(winner).is_none_or(|meta| meta.layer == 0) {
        return None;
    }
    let full = |rect: &Rect| rect.width >= area.0 && rect.height >= area.1;
    let mut cover = *hit_map.get(winner)?;
    if full(&cover) {
        return Some(Rect::default());
    }
    let mut current = winner;
    for _ in 0..=crate::layout::MAX_LAYOUT_DEPTH {
        let parent = hit_meta
            .get(current)
            .map_or(NO_HIT_PARENT, |meta| meta.parent);
        if parent == NO_HIT_PARENT {
            break;
        }
        current = parent as usize;
        match hit_map.get(current) {
            Some(rect) if !full(rect) && rect.width > 0 && rect.height > 0 => cover = *rect,
            Some(_) => {}
            None => break,
        }
    }
    Some(cover)
}

pub(crate) fn hit_test_slots(
    hit_map: &[Rect],
    hit_meta: &[HitMeta],
    hit_flags: &[u8],
    pos: (u32, u32),
) -> Option<usize> {
    let mut best: Option<(usize, HitRank)> = None;
    for (id, rect) in hit_map.iter().enumerate() {
        if rect.width == 0 || rect.height == 0 || !rect_contains(rect, pos) {
            continue;
        }
        if hit_flags
            .get(id)
            .is_some_and(|flags| flags & HIT_PASSTHROUGH != 0)
        {
            continue;
        }
        let meta = hit_meta.get(id).copied().unwrap_or_default();
        let order = if meta.live {
            meta.order
        } else {
            u32::try_from(id).unwrap_or(u32::MAX)
        };
        let key = (
            meta.layer,
            meta.depth,
            std::cmp::Reverse(rect.area_u64()),
            order,
        );
        if best.as_ref().is_none_or(|(_, best_key)| key > *best_key) {
            best = Some((id, key));
        }
    }
    best.map(|(id, _)| id)
}

impl Context {
    pub(crate) fn reclaim_pointer(&mut self, state: &mut FrameState) {
        state.pointer.capture = self.gestures().capture_out;
        let hover = self.hover_target();
        state.pointer.hover_tracked = match self.pointer.hover_tracked {
            Some((tracked, since)) if tracked == hover => Some((tracked, since)),
            _ => Some((hover, self.frame_instant)),
        };
        if self
            .events
            .iter()
            .any(|event| matches!(event, Event::Mouse(_)))
        {
            state.pointer.last_motion = Some(self.frame_instant);
        } else if self.mouse_pos.is_none() {
            state.pointer.last_motion = None;
        }
        state.pointer.pointer_wanted = hover.and_then(|id| self.inherited_pointer_shape(id));
        let pointer = &mut self.pointer;
        state.layout_feedback.prev_hit_meta = std::mem::take(&mut pointer.hit_meta);
        let mut previous = std::mem::take(&mut pointer.hit_flags_prev);
        previous.clear();
        state.pointer.hit_flags_buf = previous;
        state.pointer.hit_flags_prev = std::mem::take(&mut pointer.hit_flags);
        let mut previous = std::mem::take(&mut pointer.contain_prev);
        previous.clear();
        state.pointer.contain_buf = previous;
        state.pointer.contain_prev = std::mem::take(&mut pointer.contain);
        let mut previous = std::mem::take(&mut pointer.shapes_prev);
        previous.clear();
        state.pointer.shapes_buf = previous;
        state.pointer.shapes_prev = std::mem::take(&mut pointer.shapes);
        let mut previous = std::mem::take(&mut pointer.slot_keys_prev);
        previous.clear();
        state.pointer.slot_keys_buf = previous;
        state.pointer.slot_keys_prev = std::mem::take(&mut pointer.slot_keys);
        pointer.gestures = OnceCell::new();
        pointer.targets = OnceCell::new();
    }

    fn gestures(&self) -> &Gestures {
        self.pointer.gestures.get_or_init(|| {
            let targets = self.press_targets();
            let mut out = Gestures::default();
            let mut capture = self.pointer.capture_in;
            if let Some(active) = capture.as_mut()
                && let Some(key) = active.key
            {
                active.target = self.prev_slot_for_key(key);
            }
            let mut press_index = 0usize;
            for (event_index, event) in self.events.iter().enumerate() {
                let mouse = match event {
                    Event::FocusLost | Event::Resize(_, _) => {
                        capture = None;
                        continue;
                    }
                    Event::Mouse(mouse) => mouse,
                    _ => continue,
                };
                let pos = (mouse.x, mouse.y);
                match mouse.kind {
                    MouseKind::Down(button) => {
                        let Some(position) = self.pointer.presses[press_index..]
                            .iter()
                            .position(|press| press.event_index == event_index)
                        else {
                            continue;
                        };
                        press_index += position;
                        let target = targets[press_index];
                        let modifiers = self.pointer.presses[press_index].modifiers;
                        press_index += 1;
                        let key = target.and_then(|id| self.prev_slot_key(id));
                        capture = Some(PointerCapture {
                            target,
                            key,
                            button,
                            last: pos,
                            moved: false,
                        });
                        if let Some(record) = out.record(target, key) {
                            record.modifiers = modifiers;
                            record.pressed |= button == MouseButton::Left;
                        }
                    }
                    MouseKind::Drag(button) => {
                        let Some(active) = capture.as_mut().filter(|c| c.button == button) else {
                            continue;
                        };
                        let delta = (
                            i64::from(pos.0) - i64::from(active.last.0),
                            i64::from(pos.1) - i64::from(active.last.1),
                        );
                        active.last = pos;
                        let started = !active.moved;
                        active.moved = true;
                        let (target, key) = (active.target, active.key);
                        if let Some(record) = out.record(target, key) {
                            record.drag_started |= started;
                            record.drag_delta.0 = record.drag_delta.0.saturating_add(
                                i32::try_from(delta.0).unwrap_or(if delta.0 < 0 {
                                    i32::MIN
                                } else {
                                    i32::MAX
                                }),
                            );
                            record.drag_delta.1 = record.drag_delta.1.saturating_add(
                                i32::try_from(delta.1).unwrap_or(if delta.1 < 0 {
                                    i32::MIN
                                } else {
                                    i32::MAX
                                }),
                            );
                        }
                    }
                    MouseKind::Moved => {
                        capture = None;
                    }
                    MouseKind::Up(button) => {
                        let Some(active) = capture.filter(|c| c.button == button) else {
                            continue;
                        };
                        capture = None;
                        if let Some(record) = out.record(active.target, active.key) {
                            record.released = true;
                        }
                        if button == MouseButton::Left
                            && let Some(target) = active.target
                            && self
                                .prev_hit_map
                                .get(target)
                                .is_some_and(|rect| rect_contains(rect, pos))
                        {
                            out.release_activations.push((target, active.key));
                        }
                    }
                    _ => {}
                }
            }
            out.capture_out = capture;
            out
        })
    }

    pub(crate) fn hit_test(&self, pos: (u32, u32)) -> Option<usize> {
        hit_test_slots(
            &self.prev_hit_map,
            &self.pointer.hit_meta,
            &self.pointer.hit_flags_prev,
            pos,
        )
    }

    fn press_targets(&self) -> &SmallVec<[Option<usize>; 2]> {
        self.pointer.targets.get_or_init(|| {
            self.pointer
                .presses
                .iter()
                .map(|press| self.hit_test(press.pos))
                .collect()
        })
    }

    pub(crate) fn hover_target(&self) -> Option<usize> {
        *self
            .pointer
            .hover_target
            .get_or_init(|| self.mouse_pos.and_then(|pos| self.hit_test(pos)))
    }

    pub(crate) fn is_hit_ancestor(&self, ancestor: usize, id: usize) -> bool {
        let mut current = id;
        for _ in 0..=crate::layout::MAX_LAYOUT_DEPTH {
            let parent = self
                .pointer
                .hit_meta
                .get(current)
                .map_or(NO_HIT_PARENT, |meta| meta.parent);
            if parent == NO_HIT_PARENT {
                return false;
            }
            let parent = parent as usize;
            if parent == ancestor {
                return true;
            }
            current = parent;
        }
        false
    }

    fn hit_flags_now(&self, id: usize) -> u8 {
        self.pointer.hit_flags.get(id).copied().unwrap_or(0)
    }

    fn slot_receives(&self, id: usize, target: Option<usize>) -> bool {
        match target {
            Some(target) if target == id => true,
            Some(target) => {
                self.hit_flags_now(id) & HIT_BUBBLE != 0 && self.is_hit_ancestor(id, target)
            }
            None => false,
        }
    }

    pub(crate) fn slot_pressed(&self, id: usize, button: MouseButton, double_only: bool) -> bool {
        let targets = self.press_targets();
        self.pointer
            .presses
            .iter()
            .zip(targets.iter())
            .any(|(press, target)| {
                press.button == button
                    && (!double_only || press.double)
                    && self.slot_receives(id, *target)
            })
    }

    pub(crate) fn slot_clicked(&self, id: usize) -> bool {
        if !self.pointer.click_on_release {
            return self.slot_pressed(id, MouseButton::Left, false);
        }
        let key_now = self.slot_key(id);
        self.gestures()
            .release_activations
            .iter()
            .any(|&(target, key)| match key {
                Some(key) => {
                    key_now == Some(key) || (id != target && self.slot_receives(id, Some(target)))
                }
                None => self.slot_receives(id, Some(target)),
            })
    }

    pub(crate) fn slot_held(&self, id: usize) -> bool {
        let key = self.slot_key(id);
        self.gestures().capture_out.is_some_and(|capture| {
            capture.button == MouseButton::Left
                && match (key, capture.key) {
                    (Some(key), Some(owner)) => key == owner,
                    (_, Some(_)) => false,
                    (_, None) => capture.target == Some(id),
                }
        })
    }

    pub(crate) fn any_left_press_in(&self, rect: &Rect) -> bool {
        self.pointer
            .presses
            .iter()
            .any(|press| press.button == MouseButton::Left && rect_contains(rect, press.pos))
    }

    pub(crate) fn last_left_press_pos(&self) -> Option<(u32, u32)> {
        self.pointer
            .presses
            .iter()
            .rev()
            .find(|press| press.button == MouseButton::Left)
            .map(|press| press.pos)
    }

    fn press_target_for_event(&self, event_index: usize) -> Option<Option<usize>> {
        let position = self
            .pointer
            .presses
            .iter()
            .position(|press| press.event_index == event_index)?;
        Some(self.press_targets()[position])
    }

    pub(crate) fn press_reaches_slot(&self, event_index: usize, slot: usize) -> bool {
        match self.press_target_for_event(event_index) {
            None | Some(None) => true,
            Some(Some(target)) => target == slot || self.is_hit_ancestor(slot, target),
        }
    }

    pub(crate) fn press_blocked_by_overlay(&self, event_index: usize) -> bool {
        if self.rollback.overlay_depth > 0 {
            return false;
        }
        match self.press_target_for_event(event_index) {
            Some(Some(target)) => self
                .pointer
                .hit_meta
                .get(target)
                .is_some_and(|meta| meta.layer > 0),
            _ => false,
        }
    }

    pub(crate) fn mark_pointer_flags(
        &mut self,
        id: usize,
        flags: u8,
        scroll_state_id: u64,
        shape: Option<crate::PointerShape>,
    ) {
        if flags & SCROLL_CONTAIN != 0 && scroll_state_id != 0 {
            self.pointer.contain.push(scroll_state_id);
        }
        if let Some(shape) = shape {
            self.pointer.shapes.push((id, shape));
        }
        self.mark_hit_flags(id, flags & (HIT_PASSTHROUGH | HIT_BUBBLE | HIT_DRAGGABLE));
    }

    pub(crate) fn bind_slot_key(&mut self, id: usize) {
        if let Some(key) = self.pointer.pending_key.take() {
            self.pointer.slot_keys.push((id, key));
        }
    }

    fn slot_key(&self, id: usize) -> Option<u64> {
        self.pointer
            .slot_keys
            .iter()
            .rev()
            .find(|(slot, _)| *slot == id)
            .map(|(_, key)| *key)
    }

    fn prev_slot_key(&self, id: usize) -> Option<u64> {
        self.pointer
            .slot_keys_prev
            .iter()
            .rev()
            .find(|(slot, _)| *slot == id)
            .map(|(_, key)| *key)
    }

    fn prev_slot_for_key(&self, key: u64) -> Option<usize> {
        self.pointer
            .slot_keys_prev
            .iter()
            .find(|(_, owner)| *owner == key)
            .map(|(slot, _)| *slot)
    }

    pub(crate) fn claim_draggable_presses(&mut self) {
        if self.pointer.presses.is_empty()
            || !self
                .pointer
                .hit_flags_prev
                .iter()
                .any(|flags| flags & HIT_DRAGGABLE != 0)
        {
            return;
        }
        let targets = self.press_targets().clone();
        for (press, target) in self.pointer.presses.iter().zip(targets) {
            let Some(target) = target else {
                continue;
            };
            if self.chain_has_prev_flag(target, HIT_DRAGGABLE)
                && let Some(consumed) = self.consumed.get_mut(press.event_index)
            {
                *consumed = true;
            }
        }
    }

    fn chain_has_prev_flag(&self, id: usize, flag: u8) -> bool {
        let mut current = id;
        for _ in 0..=crate::layout::MAX_LAYOUT_DEPTH {
            if self
                .pointer
                .hit_flags_prev
                .get(current)
                .is_some_and(|flags| flags & flag != 0)
            {
                return true;
            }
            let parent = self
                .pointer
                .hit_meta
                .get(current)
                .map_or(NO_HIT_PARENT, |meta| meta.parent);
            if parent == NO_HIT_PARENT {
                return false;
            }
            current = parent as usize;
        }
        false
    }

    fn inherited_pointer_shape(&self, id: usize) -> Option<crate::PointerShape> {
        let shape_of = |slot: usize| {
            self.pointer
                .shapes_prev
                .iter()
                .find(|(owner, _)| *owner == slot)
                .map(|(_, shape)| *shape)
        };
        let mut current = id;
        for _ in 0..=crate::layout::MAX_LAYOUT_DEPTH {
            if let Some(shape) = shape_of(current) {
                return Some(shape);
            }
            let parent = self
                .pointer
                .hit_meta
                .get(current)
                .map_or(NO_HIT_PARENT, |meta| meta.parent);
            if parent == NO_HIT_PARENT {
                return None;
            }
            current = parent as usize;
        }
        None
    }

    pub(crate) fn tooltip_ready(&self) -> bool {
        let delay = self.pointer.tooltip_delay;
        if delay.is_zero() {
            return true;
        }
        match self.pointer.hover_tracked {
            Some((tracked, since)) if tracked == self.hover_target() => {
                self.frame_instant.saturating_duration_since(since) >= delay
            }
            _ => false,
        }
    }

    pub(crate) fn overscroll_contained(&self, state_id: u64) -> bool {
        state_id != 0 && self.pointer.contain_prev.contains(&state_id)
    }

    pub(crate) fn mark_hit_flags(&mut self, id: usize, mut flags: u8) {
        if self.pointer.passthrough_depth > 0 {
            flags |= HIT_PASSTHROUGH;
        }
        if flags == 0 {
            return;
        }
        if self.pointer.hit_flags.len() <= id {
            self.pointer.hit_flags.resize(id + 1, 0);
        }
        self.pointer.hit_flags[id] |= flags;
    }

    pub(crate) fn pointer_response(&self, id: usize, rect: Rect) -> Response {
        let hovered = self.mouse_pos.is_some_and(|pos| rect_contains(&rect, pos));
        let scroll_delta = self
            .scroll_pos
            .filter(|&pos| rect_contains(&rect, pos))
            .map_or(0, |_| self.scroll_delta_frame);
        let gestures = self.gestures();
        let key = self.slot_key(id);
        let owns = |target: Option<usize>, owner: Option<u64>| match (key, owner) {
            (Some(key), Some(owner)) => key == owner,
            (_, Some(_)) => false,
            (_, None) => target == Some(id),
        };
        let record = gestures
            .records
            .iter()
            .find(|record| owns(Some(record.target), record.key));
        let dragging = gestures
            .capture_out
            .is_some_and(|capture| capture.moved && owns(capture.target, capture.key));
        Response {
            clicked: self.slot_clicked(id),
            clicked_any: self.any_left_press_in(&rect),
            right_clicked: self.slot_pressed(id, MouseButton::Right, false),
            middle_clicked: self.slot_pressed(id, MouseButton::Middle, false),
            double_clicked: self.slot_pressed(id, MouseButton::Left, true),
            hovered,
            hovered_top: hovered && self.hover_target() == Some(id),
            pressed: record.is_some_and(|record| record.pressed),
            released: record.is_some_and(|record| record.released),
            drag_started: record.is_some_and(|record| record.drag_started),
            dragging,
            drag_delta: record.map_or((0, 0), |record| record.drag_delta),
            modifiers: record.map_or(KeyModifiers::NONE, |record| record.modifiers),
            scroll_delta,
            rect,
            ..Response::default()
        }
    }
}

impl ContainerBuilder<'_> {
    #[doc = " Also report clicks that land on a nested interactive descendant."]
    pub fn bubble_clicks(mut self) -> Self {
        self.pointer_flags |= HIT_BUBBLE;
        self
    }

    #[doc = " Mark this container as the handle of a custom drag, so pressing it (or"]
    #[doc = " anything inside it) never starts SLT's built-in text selection, like"]
    #[doc = " HTML `draggable` / CSS `user-select: none`."]
    pub fn draggable(mut self) -> Self {
        self.pointer_flags |= HIT_DRAGGABLE;
        self
    }

    #[doc = " Keep wheel events inside this scroll region at its scroll limit."]
    pub fn overscroll_contain(mut self) -> Self {
        self.pointer_flags |= SCROLL_CONTAIN;
        self
    }

    pub(crate) fn hit_passthrough(mut self) -> Self {
        self.pointer_flags |= HIT_PASSTHROUGH;
        self
    }
}
