#[doc = " Default tick budget (~1s at 60Hz) after which a partially-typed chord"]
#[doc = " is abandoned. Matches the tick clock used by notifications/animation."]
pub const DEFAULT_CHORD_TIMEOUT_TICKS: u64 = 60;

#[doc = " Cross-frame partial-sequence buffer for"]
#[doc = " [`Context::key_chord`](crate::Context::key_chord)."]
#[derive(Debug, Default, Clone)]
pub struct ChordState {
    pub(crate) pending: String,
    pub(crate) last_tick: u64,
}

#[doc = " State for a command palette overlay."]
#[derive(Debug, Clone)]
pub struct CommandPaletteState {
    commands: Vec<PaletteCommand>,
    #[doc = " Current search query."]
    pub input: String,
    #[doc = " Cursor index within `input`."]
    pub cursor: usize,
    #[doc = " Whether the palette modal is open."]
    pub open: bool,
    #[doc = " The last selected command index, set when the user confirms a selection."]
    #[doc = " Check this after `response.changed` is true."]
    pub last_selected: Option<usize>,
    selected: usize,
    filter_cache: Option<(String, Vec<usize>)>,
}

impl CommandPaletteState {
    #[doc = " Create command palette state from a command list."]
    pub fn new(commands: Vec<PaletteCommand>) -> Self {
        Self {
            commands,
            input: String::new(),
            cursor: 0,
            open: false,
            last_selected: None,
            selected: 0,
            filter_cache: None,
        }
    }

    #[doc = " Return all available commands."]
    pub fn commands(&self) -> &[PaletteCommand] {
        &self.commands
    }

    #[doc = " Replace all commands and synchronize filter and selection state."]
    pub fn set_commands(&mut self, commands: Vec<PaletteCommand>) {
        self.commands = commands;
        self.synchronize_commands();
    }

    #[doc = " Append a command and invalidate the filter cache."]
    pub fn push_command(&mut self, command: PaletteCommand) {
        self.commands.push(command);
        self.synchronize_commands();
    }

    #[doc = " Remove and return a command by data index."]
    pub fn remove_command(&mut self, index: usize) -> Option<PaletteCommand> {
        if index >= self.commands.len() {
            return None;
        }
        let command = self.commands.remove(index);
        self.synchronize_commands();
        Some(command)
    }

    #[doc = " Remove all commands and reset cache-coupled selection state."]
    pub fn clear_commands(&mut self) {
        self.commands.clear();
        self.synchronize_commands();
    }

    fn synchronize_commands(&mut self) {
        self.filter_cache = None;
        self.selected = 0;
        self.last_selected = self
            .last_selected
            .filter(|&index| index < self.commands.len());
    }

    #[doc = " Toggle open/closed state and reset input when opening."]
    pub fn toggle(&mut self) {
        self.open = !self.open;
        if self.open {
            self.input.clear();
            self.cursor = 0;
            self.selected = 0;
            self.filter_cache = None;
        }
    }

    pub(crate) fn fuzzy_score(pattern: &str, text: &str) -> Option<i32> {
        let pattern = pattern.trim();
        if pattern.is_empty() {
            return Some(0);
        }

        let text_chars: Vec<char> = text.chars().collect();
        let mut score = 0;
        let mut search_start = 0usize;
        let mut prev_match: Option<usize> = None;

        for p in pattern.chars() {
            let mut found = None;
            for (idx, ch) in text_chars.iter().enumerate().skip(search_start) {
                if ch.eq_ignore_ascii_case(&p) {
                    found = Some(idx);
                    break;
                }
            }

            let idx = found?;
            if prev_match.is_some_and(|prev| idx == prev + 1) {
                score += 3;
            } else {
                score += 1;
            }

            if idx == 0 {
                score += 2;
            } else {
                let prev = text_chars[idx - 1];
                let curr = text_chars[idx];
                if matches!(prev, ' ' | '_' | '-') || prev.is_uppercase() || curr.is_uppercase() {
                    score += 2;
                }
            }

            prev_match = Some(idx);
            search_start = idx + 1;
        }

        Some(score)
    }

    pub(crate) fn filtered_indices_cached(&mut self) -> &[usize] {
        let needs_recompute = match &self.filter_cache {
            Some((cached_input, _)) => *cached_input != self.input,
            None => true,
        };
        if needs_recompute {
            let indices = self.filtered_indices();
            self.filter_cache = Some((self.input.clone(), indices));
        }
        &self
            .filter_cache
            .as_ref()
            .expect("filter_cache populated above")
            .1
    }

    pub(crate) fn filtered_indices(&self) -> Vec<usize> {
        let query = self.input.trim();
        if query.is_empty() {
            return (0..self.commands.len()).collect();
        }

        let mut scored: Vec<(usize, i32)> = self
            .commands
            .iter()
            .enumerate()
            .filter_map(|(i, cmd)| {
                let mut haystack =
                    String::with_capacity(cmd.label.len() + cmd.description.len() + 1);
                haystack.push_str(&cmd.label);
                haystack.push(' ');
                haystack.push_str(&cmd.description);
                Self::fuzzy_score(query, &haystack).map(|score| (i, score))
            })
            .collect();

        if scored.is_empty() {
            let tokens: Vec<String> = query.split_whitespace().map(|t| t.to_lowercase()).collect();
            return self
                .commands
                .iter()
                .enumerate()
                .filter(|(_, cmd)| {
                    let label = cmd.label.to_lowercase();
                    let desc = cmd.description.to_lowercase();
                    tokens.iter().all(|token| {
                        label.contains(token.as_str()) || desc.contains(token.as_str())
                    })
                })
                .map(|(i, _)| i)
                .collect();
        }

        scored.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        scored.into_iter().map(|(idx, _)| idx).collect()
    }

    pub(crate) fn selected(&self) -> usize {
        self.selected
    }

    pub(crate) fn set_selected(&mut self, s: usize) {
        self.selected = s;
    }
}

#[doc = " A single command entry in the palette."]
#[derive(Debug, Clone)]
pub struct PaletteCommand {
    #[doc = " Primary command label."]
    pub label: String,
    #[doc = " Supplemental command description."]
    pub description: String,
    #[doc = " Optional keyboard shortcut hint."]
    pub shortcut: Option<String>,
}

impl PaletteCommand {
    #[doc = " Create a new palette command."]
    pub fn new(label: impl Into<String>, description: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            description: description.into(),
            shortcut: None,
        }
    }

    #[doc = " Set a shortcut hint displayed alongside the command."]
    #[must_use]
    pub fn shortcut(mut self, s: impl Into<String>) -> Self {
        self.shortcut = Some(s.into());
        self
    }
}

#[doc = " Navigation stack state for multi-screen apps."]
#[derive(Debug)]
pub struct ScreenState {
    id: u64,
    stack: Vec<String>,
    focus_state: std::collections::HashMap<String, (usize, usize)>,
    pending_focus: PendingScreenFocus,
}

pub(crate) type PendingScreenFocus = std::sync::Arc<std::sync::Mutex<ScreenFocusMailbox>>;

#[derive(Debug, Default)]
pub(crate) struct ScreenFocusMailbox {
    pub generation: u64,
    pub leases: std::collections::HashMap<std::sync::Arc<str>, u64>,
    pub update: Option<ScreenFocusUpdate>,
}

#[derive(Debug, Clone)]
pub(crate) struct ScreenFocusUpdate {
    pub name: std::sync::Arc<str>,
    pub index: usize,
    pub count: usize,
}

impl Clone for ScreenState {
    fn clone(&self) -> Self {
        let mut focus_state = self.focus_state.clone();
        if let Some(update) = self
            .pending_focus
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .update
            .as_ref()
        {
            focus_state.insert(update.name.to_string(), (update.index, update.count));
        }
        Self {
            id: next_screen_state_id(),
            stack: self.stack.clone(),
            focus_state,
            pending_focus: Default::default(),
        }
    }
}

fn next_screen_state_id() -> u64 {
    static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl ScreenState {
    #[doc = " Create a screen stack with an initial root screen."]
    pub fn new(initial: impl Into<String>) -> Self {
        Self {
            id: next_screen_state_id(),
            stack: vec![initial.into()],
            focus_state: std::collections::HashMap::new(),
            pending_focus: Default::default(),
        }
    }

    pub(crate) fn id(&self) -> u64 {
        self.id
    }

    #[doc = " Return the current screen name (top of the stack)."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics only if an internal invariant is broken: a [`ScreenState`] always holds at least one screen."]
    pub fn current(&self) -> &str {
        self.stack
            .last()
            .expect("ScreenState always contains at least one screen")
            .as_str()
    }

    #[doc = " Push a new screen onto the stack."]
    pub fn push(&mut self, name: impl Into<String>) {
        self.stack.push(name.into());
    }

    #[doc = " Pop the current screen, preserving the root screen."]
    pub fn pop(&mut self) {
        if self.can_pop() {
            self.stack.pop();
        }
    }

    #[doc = " Return current stack depth."]
    pub fn depth(&self) -> usize {
        self.stack.len()
    }

    #[doc = " Return `true` if popping is allowed."]
    pub fn can_pop(&self) -> bool {
        self.stack.len() > 1
    }

    #[doc = " Return `true` if `name` is currently present in the navigation stack."]
    pub fn contains(&self, name: &str) -> bool {
        self.stack.iter().any(|screen| screen == name)
    }

    #[doc = " Reset to only the root screen."]
    pub fn reset(&mut self) {
        self.stack.truncate(1);
    }

    #[doc = " Remove retained focus state for a screen that is no longer on the stack."]
    pub fn remove_inactive(&mut self, name: &str) -> bool {
        self.sync_focus();
        if self.contains(name) {
            return false;
        }
        let removed = self.focus_state.remove(name).is_some();
        if removed {
            self.cancel_focus_update(name);
        }
        removed
    }

    #[doc = " Retain inactive focus-state entries accepted by `keep`."]
    pub fn retain_inactive(&mut self, mut keep: impl FnMut(&str) -> bool) -> usize {
        self.sync_focus();
        let before = self.focus_state.len();
        let stack = &self.stack;
        self.focus_state
            .retain(|name, _| stack.iter().any(|screen| screen == name) || keep(name));
        let mut mailbox = self
            .pending_focus
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        mailbox
            .leases
            .retain(|name, _| self.focus_state.contains_key(name.as_ref()));
        if mailbox
            .update
            .as_ref()
            .is_some_and(|update| !self.focus_state.contains_key(update.name.as_ref()))
        {
            mailbox.update = None;
        }
        before - self.focus_state.len()
    }

    #[doc = " Number of retained per-screen focus entries."]
    pub fn focus_state_count(&self) -> usize {
        self.focus_state.len()
    }

    pub(crate) fn apply_nav(&mut self, nav: ScreenNav) {
        match nav {
            ScreenNav::Push(name) => self.push(name),
            ScreenNav::Pop => self.pop(),
            ScreenNav::Reset => self.reset(),
        }
    }

    pub(crate) fn save_focus(&mut self, name: &str, focus_index: usize, focus_count: usize) {
        if let Some(slot) = self.focus_state.get_mut(name) {
            *slot = (focus_index, focus_count);
        } else {
            self.focus_state
                .insert(name.to_string(), (focus_index, focus_count));
        }
    }

    pub(crate) fn restore_focus(&self, name: &str) -> (usize, usize) {
        if let Some(update) = self
            .pending_focus
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .update
            .as_ref()
            && update.name.as_ref() == name
        {
            return (update.index, update.count);
        }
        self.focus_state.get(name).copied().unwrap_or((0, 0))
    }

    pub(crate) fn sync_focus(&mut self) {
        let pending = self
            .pending_focus
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .update
            .take();
        if let Some(update) = pending {
            self.save_focus(&update.name, update.index, update.count);
        }
    }

    fn cancel_focus_update(&mut self, name: &str) {
        let mut mailbox = self
            .pending_focus
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        mailbox.leases.remove(name);
        if mailbox
            .update
            .as_ref()
            .is_some_and(|update| update.name.as_ref() == name)
        {
            mailbox.update = None;
        }
    }

    pub(crate) fn focus_updates(&self, name: &std::sync::Arc<str>) -> (PendingScreenFocus, u64) {
        let mut mailbox = self
            .pending_focus
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        mailbox.generation = mailbox.generation.wrapping_add(1);
        let generation = mailbox.generation;
        mailbox
            .leases
            .insert(std::sync::Arc::clone(name), generation);
        (std::sync::Arc::clone(&self.pending_focus), generation)
    }
}

#[derive(Debug, Clone)]
pub(crate) enum ScreenNav {
    #[doc = " Push a new screen onto the stack."]
    Push(String),
    #[doc = " Pop the current screen, preserving the root."]
    Pop,
    #[doc = " Reset to only the root screen."]
    Reset,
}

#[doc = " Named mode system with independent screen stacks."]
#[derive(Debug, Clone)]
pub struct ModeState {
    modes: std::collections::HashMap<String, ScreenState>,
    active: String,
}

impl ModeState {
    #[doc = " Create a mode system with an initial mode and screen."]
    pub fn new(mode: impl Into<String>, screen: impl Into<String>) -> Self {
        let mode = mode.into();
        let mut modes = std::collections::HashMap::new();
        modes.insert(mode.clone(), ScreenState::new(screen));
        Self {
            modes,
            active: mode,
        }
    }

    #[doc = " Add a new mode with an initial screen."]
    pub fn add_mode(&mut self, mode: impl Into<String>, screen: impl Into<String>) {
        let mode = mode.into();
        self.modes
            .entry(mode)
            .or_insert_with(|| ScreenState::new(screen));
    }

    #[doc = " Switch to a different mode. The mode must have been added with [`Self::add_mode`]."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics if `mode` was never registered with [`ModeState::add_mode`]."]
    pub fn switch_mode(&mut self, mode: impl Into<String>) {
        let mode = mode.into();
        assert!(self.modes.contains_key(&mode), "mode '{mode}' not found");
        self.active = mode;
    }

    #[doc = " Switch modes, returning `true` when the mode exists and the switch"]
    #[doc = " happened, or `false` when the mode has not been registered via"]
    #[doc = " [`Self::add_mode`]."]
    pub fn try_switch_mode(&mut self, mode: impl Into<String>) -> bool {
        let mode = mode.into();
        if !self.modes.contains_key(&mode) {
            return false;
        }
        self.active = mode;
        true
    }

    #[doc = " Return the active mode name."]
    pub fn active_mode(&self) -> &str {
        &self.active
    }

    #[doc = " Get a reference to the active mode's screen state."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics only if an internal invariant is broken: the active mode is always registered."]
    pub fn screens(&self) -> &ScreenState {
        self.modes
            .get(&self.active)
            .expect("active mode must exist")
    }

    #[doc = " Get a mutable reference to the active mode's screen state."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics only if an internal invariant is broken: the active mode is always registered."]
    pub fn screens_mut(&mut self) -> &mut ScreenState {
        self.modes
            .get_mut(&self.active)
            .expect("active mode must exist")
    }

    #[doc = " Return `true` when a mode has been registered."]
    pub fn contains_mode(&self, mode: &str) -> bool {
        self.modes.contains_key(mode)
    }

    #[doc = " Number of registered modes."]
    pub fn mode_count(&self) -> usize {
        self.modes.len()
    }

    #[doc = " Remove an inactive mode and its retained screen state."]
    pub fn remove_mode(&mut self, mode: &str) -> bool {
        if self.active == mode {
            return false;
        }
        self.modes.remove(mode).is_some()
    }

    #[doc = " Retain inactive modes accepted by `keep`."]
    pub fn retain_modes(&mut self, mut keep: impl FnMut(&str) -> bool) -> usize {
        let before = self.modes.len();
        let active = self.active.as_str();
        self.modes
            .retain(|mode, _| mode.as_str() == active || keep(mode.as_str()));
        before - self.modes.len()
    }
}

#[cfg(test)]
mod mode_state_tests {
    use super::ModeState;

    #[test]
    fn try_switch_mode_returns_false_for_unknown_mode() {
        let mut modes = ModeState::new("app", "home");
        modes.add_mode("settings", "general");
        assert!(modes.try_switch_mode("settings"));
        assert_eq!(modes.active_mode(), "settings");
        assert!(!modes.try_switch_mode("nonexistent"));
        assert_eq!(modes.active_mode(), "settings");
    }

    #[test]
    fn remove_mode_preserves_active_mode() {
        let mut modes = ModeState::new("app", "home");
        modes.add_mode("settings", "general");
        modes.add_mode("admin", "dashboard");

        assert_eq!(modes.mode_count(), 3);
        assert!(!modes.remove_mode("app"));
        assert!(modes.remove_mode("admin"));
        assert!(!modes.contains_mode("admin"));
        assert_eq!(modes.mode_count(), 2);
    }

    #[test]
    fn retain_modes_keeps_active_mode() {
        let mut modes = ModeState::new("app", "home");
        modes.add_mode("settings", "general");
        modes.add_mode("admin", "dashboard");

        let removed = modes.retain_modes(|mode| mode == "admin");
        assert_eq!(removed, 1);
        assert!(modes.contains_mode("app"));
        assert!(modes.contains_mode("admin"));
        assert!(!modes.contains_mode("settings"));
    }
}
