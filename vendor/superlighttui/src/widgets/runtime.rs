#[doc = " Accumulated static output lines for [`crate::run_static`]."]
#[derive(Debug, Clone, Default)]
pub struct StaticOutput {
    lines: Vec<String>,
    new_lines: Vec<String>,
}

impl StaticOutput {
    #[doc = " Create an empty static output buffer."]
    pub fn new() -> Self {
        Self::default()
    }

    #[doc = " Append one line of static output."]
    pub fn println(&mut self, line: impl Into<String>) {
        let line = line.into();
        self.lines.push(line.clone());
        self.new_lines.push(line);
    }

    #[doc = " Return all accumulated static lines."]
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    #[doc = " Drain and return only lines added since the previous drain."]
    pub fn drain_new(&mut self) -> Vec<String> {
        std::mem::take(&mut self.new_lines)
    }

    #[doc = " Clear all accumulated lines."]
    pub fn clear(&mut self) {
        self.lines.clear();
        self.new_lines.clear();
    }
}

pub(crate) enum SchedKind {
    #[doc = " One-shot timer that fires exactly once after `dur` has elapsed from the"]
    #[doc = " slot's `started` instant."]
    Once {
        dur: std::time::Duration,
        fired: bool,
    },
    #[doc = " Recurring timer that reports whole `interval`s elapsed since `last`."]
    Every {
        interval: std::time::Duration,
        last: crate::clock::Instant,
    },
    #[doc = " Debounce timer: rearmed to `quiet_started` on every dirty frame, fires"]
    #[doc = " once when the quiet window `dur` elapses."]
    Debounce {
        dur: std::time::Duration,
        quiet_started: crate::clock::Instant,
        fired: bool,
    },
}

pub(crate) struct SchedulerSlot {
    pub(crate) started: crate::clock::Instant,
    pub(crate) kind: SchedKind,
    pub(crate) touched_this_frame: bool,
}

#[doc = " Persistent timer table backing the frame-clock scheduler (issue #248)."]
#[derive(Default)]
pub struct SchedulerState {
    pub(crate) named: std::collections::HashMap<&'static str, SchedulerSlot>,
    pub(crate) keyed: std::collections::HashMap<String, SchedulerSlot>,
    pub(crate) exclusive: std::collections::HashMap<String, ExclusiveGroup>,
}

pub(crate) const EXCLUSIVE_RETIRED_LIMIT: usize = 256;

#[derive(Default)]
pub(crate) struct ExclusiveGroup {
    pub(crate) winner: String,
    pub(crate) retired: std::collections::HashSet<String>,
    retired_order: std::collections::VecDeque<String>,
    touched_this_frame: bool,
}

impl ExclusiveGroup {
    pub(crate) fn claim(&mut self, id: &str) -> bool {
        self.touched_this_frame = true;
        if self.winner == id {
            return true;
        }
        if self.retired.contains(id) {
            return false;
        }

        if !self.winner.is_empty() {
            let old = std::mem::take(&mut self.winner);
            if self.retired.insert(old.clone()) {
                self.retired_order.push_back(old);
            }
            while self.retired_order.len() > EXCLUSIVE_RETIRED_LIMIT {
                if let Some(expired) = self.retired_order.pop_front() {
                    self.retired.remove(&expired);
                }
            }
        }
        self.winner = id.to_owned();
        true
    }
}

pub(crate) fn intervals_elapsed(
    elapsed: std::time::Duration,
    interval: std::time::Duration,
) -> u32 {
    let nanos = interval.as_nanos().max(1);
    let count = elapsed.as_nanos() / nanos;
    count.min(u32::MAX as u128) as u32
}

impl SchedulerState {
    pub(crate) fn gc_untouched(&mut self) {
        self.named.retain(|_, slot| slot.touched_this_frame);
        self.keyed.retain(|_, slot| slot.touched_this_frame);
        self.exclusive.retain(|_, group| group.touched_this_frame);
        for slot in self.named.values_mut() {
            slot.touched_this_frame = false;
        }
        for slot in self.keyed.values_mut() {
            slot.touched_this_frame = false;
        }
        for group in self.exclusive.values_mut() {
            group.touched_this_frame = false;
        }
    }

    #[cfg(test)]
    pub(crate) fn slot_count(&self) -> usize {
        self.named.len() + self.keyed.len()
    }
}

#[cfg(test)]
mod exclusive_group_tests {
    use super::*;

    #[test]
    fn exclusive_history_stays_bounded_under_thousands_of_claims() {
        let mut group = ExclusiveGroup::default();
        for id in 0..10_000 {
            assert!(group.claim(&format!("claim-{id}")));
            assert!(group.retired.len() <= EXCLUSIVE_RETIRED_LIMIT);
            assert!(group.retired_order.len() <= EXCLUSIVE_RETIRED_LIMIT);
        }

        assert_eq!(group.winner, "claim-9999");
        assert!(group.claim("claim-9999"));
        assert!(!group.claim("claim-9998"));
    }

    #[test]
    fn untouched_exclusive_groups_are_garbage_collected() {
        let mut scheduler = SchedulerState::default();
        scheduler
            .exclusive
            .entry("search".to_owned())
            .or_default()
            .claim("first");

        scheduler.gc_untouched();
        assert_eq!(scheduler.exclusive.len(), 1);
        scheduler.gc_untouched();
        assert!(scheduler.exclusive.is_empty());
    }
}
