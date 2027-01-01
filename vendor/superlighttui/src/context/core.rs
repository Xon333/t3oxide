use super::*;

#[doc = " The main rendering context passed to your closure each frame."]
pub struct Context {
    pub(crate) commands: Vec<Command>,
    pub(crate) string_pool: crate::layout::StringPool,
    pub(crate) geometry_cursor: usize,
    pub(crate) geometry_stack: Vec<(usize, Option<usize>)>,
    pub(crate) geometry_pending_interaction: Option<usize>,
    pub(crate) events: Vec<Event>,
    pub(crate) consumed: Vec<bool>,
    pub(crate) should_quit: bool,
    pub(crate) area_width: u32,
    pub(crate) area_height: u32,
    pub(crate) tick: u64,
    pub(crate) focus_index: usize,
    pub(crate) hook_states: Vec<Box<dyn std::any::Any>>,
    pub(crate) named_states: std::collections::HashMap<&'static str, Box<dyn std::any::Any>>,
    pub(crate) keyed_states: std::collections::HashMap<String, Box<dyn std::any::Any>>,
    pub(crate) chord: crate::widgets::ChordState,
    pub(crate) context_stack: Vec<Box<dyn std::any::Any>>,
    pub(crate) prev_focus_count: usize,
    pub(crate) prev_modal_focus_start: usize,
    pub(crate) prev_modal_focus_count: usize,
    pub(crate) prev_modal_id: Option<usize>,
    pub(crate) prev_scroll_infos: Vec<(u32, u32, bool)>,
    pub(crate) prev_scroll_rects: Vec<Rect>,
    pub(crate) scroll_wheel_targets: Option<Vec<Option<usize>>>,
    pub(crate) prev_hit_map: Vec<Rect>,
    pub(crate) prev_allocated_areas: Vec<Rect>,
    pub(crate) prev_geometry: crate::layout::GeometryFeedback,
    pub(crate) pending_scroll: std::collections::HashMap<u64, crate::layout::ScrollAdjustment>,
    pub(crate) prev_group_rects: Vec<(std::sync::Arc<str>, Rect)>,
    pub(crate) prev_focus_groups: Vec<Option<std::sync::Arc<str>>>,
    pub(crate) mouse_pos: Option<(u32, u32)>,
    pub(crate) pointer: PointerFrame,
    pub(crate) scroll_pos: Option<(u32, u32)>,
    pub(crate) scroll_delta_frame: i32,
    pub(crate) prev_modal_active: bool,
    pub(crate) capture_all_links: bool,
    pub(crate) app_link_scheme: Option<&'static str>,
    pub(crate) activated_links: Vec<String>,
    pub(crate) clipboard_text: Option<String>,
    pub(crate) debug: bool,
    pub(crate) debug_layer: crate::DebugLayer,
    pub(crate) inspector_mode: bool,
    pub(crate) theme: Theme,
    pub(crate) is_real_terminal: bool,
    #[cfg(feature = "crossterm")]
    pub(crate) capabilities: crate::terminal::Capabilities,
    pub(crate) deferred_draws: Vec<Option<RawDrawCallback>>,
    pub(crate) rollback: ContextRollbackState,
    pub(crate) pending_tooltips: Vec<PendingTooltip>,
    pub(crate) pending_screen_nav: Vec<ScreenNav>,
    pub(crate) screen_nav_depth: usize,
    pub(crate) screen_focus_ranges: std::collections::HashMap<u64, ScreenFocusRange>,
    pub(crate) screen_focus_scopes: Vec<ScreenFocusScope>,
    pub(crate) screen_nav_render_origins: std::collections::HashMap<usize, String>,
    pub(crate) hovered_groups: std::collections::HashSet<std::sync::Arc<str>>,
    pub(crate) region_versions_prev: Vec<u64>,
    pub(crate) region_versions_cur: Vec<u64>,
    pub(crate) region_cache_hits: u32,
    pub(crate) region_cache_misses: u32,
    pub(crate) scroll_lines_per_event: u32,
    pub(crate) screen_hook_map:
        std::collections::HashMap<u64, std::collections::HashMap<String, (usize, usize)>>,
    pub(crate) widget_theme: WidgetTheme,
    pub(crate) prev_focus_index: Option<usize>,
    pub(crate) focus_name_map_prev: std::collections::HashMap<String, usize>,
    pub(crate) focus_name_map: std::collections::HashMap<String, usize>,
    pub(crate) pending_focus_name: Option<String>,
    pub(crate) focus_identity: crate::runtime::FocusIdentity,
    pub(crate) text_pointer_capture: bool,
    pub(crate) accessible: bool,
    pub(crate) frame_instant: crate::clock::Instant,
    pub(crate) scheduler: SchedulerState,
    pub(crate) frame_request: std::cell::Cell<Option<crate::clock::Instant>>,
    #[cfg(feature = "async")]
    pub(crate) async_tasks: AsyncTasks,
}

impl Context {
    #[inline]
    pub(crate) fn pooled_string(&mut self, len: usize) -> String {
        self.string_pool.take(len)
    }
}

type RawDrawCallback = Box<dyn FnOnce(&mut crate::buffer::Buffer, Rect)>;

#[derive(Clone)]
pub(crate) struct ScreenFocusRange {
    pub name: std::sync::Arc<str>,
    pub start: usize,
    pub count: usize,
}

pub(crate) struct ScreenFocusScope {
    pub id: u64,
    pub range: ScreenFocusRange,
    pub updates: crate::widgets::PendingScreenFocus,
    pub generation: u64,
}

#[derive(Clone, Copy)]
pub(crate) struct ScreenFocusGuard {
    pub start: usize,
    pub previous_count: usize,
    pub blocked_generation: Option<u64>,
}

#[derive(Debug, Clone)]
pub(crate) struct PendingTooltip {
    pub anchor_rect: Rect,
    pub lines: Vec<String>,
}

#[derive(Clone)]
pub(crate) struct ContextRollbackState {
    pub(crate) focus_origin: Option<usize>,
    pub(crate) focus_history_origin: Option<usize>,
    pub(crate) focus_generation: u64,
    pub(crate) focus_count_origin: usize,
    pub(crate) screen_focus_guard: Option<ScreenFocusGuard>,
    pub(crate) new_focus_slot: bool,
    pub(crate) focus_interaction_origin: Option<(usize, usize)>,
    pub(crate) focused_widget_id: Option<usize>,
    pub(crate) current_modal_id: Option<usize>,
    pub(crate) modal_id: Option<usize>,
    pub(crate) modal_count: usize,
    pub(crate) modal_request_local: Option<usize>,
    pub(crate) modal_focus_rebase: Option<(usize, usize)>,
    pub(crate) modal_restore_index: Option<usize>,
    pub(crate) last_text_idx: Option<usize>,
    pub(crate) focus_count: usize,
    pub(crate) text_entry_claim: Option<crate::runtime::TextEntryKind>,
    pub(crate) focus_key_match: Option<usize>,
    pub(crate) last_focusable_id: Option<usize>,
    pub(crate) pending_focusable_id: Option<usize>,
    pub(crate) interaction_count: usize,
    pub(crate) scroll_count: usize,
    pub(crate) group_count: usize,
    pub(crate) group_stack: Vec<std::sync::Arc<str>>,
    pub(crate) group_hover_stack: smallvec::SmallVec<[bool; 8]>,
    pub(crate) disabled_depth: u32,
    pub(crate) overlay_depth: usize,
    pub(crate) modal_active: bool,
    pub(crate) modal_focus_start: usize,
    pub(crate) modal_focus_count: usize,
    pub(crate) hook_cursor: usize,
    pub(crate) dark_mode: bool,
    pub(crate) notification_queue: Vec<(String, ToastLevel, u64)>,
    pub(crate) text_color_stack: Vec<Option<Color>>,
}

pub(super) struct ContextCheckpoint {
    focus_index: usize,
    prev_focus_count: usize,
    prev_focus_index: Option<usize>,
    prev_modal_focus_start: usize,
    pending_focus_name: Option<String>,
    commands_len: usize,
    hook_states_len: usize,
    deferred_draws_len: usize,
    context_stack_len: usize,
    pending_tooltips_len: usize,
    pending_screen_nav_len: usize,
    screen_nav_depth: usize,
    screen_focus_scopes_len: usize,
    region_versions_cur_len: usize,
    pointer_contain_len: usize,
    pointer_policies_len: usize,
    pointer_shapes_len: usize,
    pointer_passthrough_depth: u32,
    pointer_slot_keys_len: usize,
    pointer_pending_key: Option<u64>,
    rollback: ContextRollbackState,
}

impl ContextCheckpoint {
    pub(super) fn capture(ctx: &Context) -> Self {
        Self {
            focus_index: ctx.focus_index,
            prev_focus_count: ctx.prev_focus_count,
            prev_focus_index: ctx.prev_focus_index,
            prev_modal_focus_start: ctx.prev_modal_focus_start,
            pending_focus_name: ctx.pending_focus_name.clone(),
            commands_len: ctx.commands.len(),
            hook_states_len: ctx.hook_states.len(),
            deferred_draws_len: ctx.deferred_draws.len(),
            context_stack_len: ctx.context_stack.len(),
            pending_tooltips_len: ctx.pending_tooltips.len(),
            pending_screen_nav_len: ctx.pending_screen_nav.len(),
            screen_nav_depth: ctx.screen_nav_depth,
            pointer_contain_len: ctx.pointer.contain.len(),
            pointer_policies_len: ctx.pointer.scroll_policies.len(),
            pointer_shapes_len: ctx.pointer.shapes.len(),
            pointer_passthrough_depth: ctx.pointer.passthrough_depth,
            pointer_slot_keys_len: ctx.pointer.slot_keys.len(),
            pointer_pending_key: ctx.pointer.pending_key,
            screen_focus_scopes_len: ctx.screen_focus_scopes.len(),
            region_versions_cur_len: ctx.region_versions_cur.len(),
            rollback: ctx.rollback.clone(),
        }
    }

    pub(super) fn restore(&self, ctx: &mut Context) {
        ctx.focus_index = self.focus_index;
        ctx.prev_focus_count = self.prev_focus_count;
        ctx.prev_focus_index = self.prev_focus_index;
        ctx.prev_modal_focus_start = self.prev_modal_focus_start;
        ctx.pending_focus_name.clone_from(&self.pending_focus_name);
        ctx.focus_name_map
            .retain(|_, id| *id < self.rollback.focus_count);
        ctx.commands.truncate(self.commands_len);
        ctx.invalidate_geometry_cache();
        ctx.hook_states.truncate(self.hook_states_len);
        ctx.deferred_draws.truncate(self.deferred_draws_len);
        ctx.context_stack.truncate(self.context_stack_len);
        ctx.rollback = self.rollback.clone();
        ctx.pending_tooltips.truncate(self.pending_tooltips_len);
        ctx.pending_screen_nav.truncate(self.pending_screen_nav_len);
        ctx.screen_nav_depth = self.screen_nav_depth;
        ctx.screen_focus_scopes
            .truncate(self.screen_focus_scopes_len);
        ctx.region_versions_cur
            .truncate(self.region_versions_cur_len);
        let first_rolled_back = self.rollback.interaction_count;
        if ctx.pointer.hit_flags.len() > first_rolled_back {
            ctx.pointer.hit_flags.truncate(first_rolled_back);
        }
        ctx.pointer.contain.truncate(self.pointer_contain_len);
        ctx.pointer
            .scroll_policies
            .truncate(self.pointer_policies_len);
        ctx.pointer.shapes.truncate(self.pointer_shapes_len);
        ctx.pointer.passthrough_depth = self.pointer_passthrough_depth;
        ctx.pointer.slot_keys.truncate(self.pointer_slot_keys_len);
        ctx.pointer.pending_key = self.pointer_pending_key;
    }
}
