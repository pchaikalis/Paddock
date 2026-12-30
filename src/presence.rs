//! When a fence is dimmed or open, from how long the mouse has been there or away.

use crate::model::Settings;

/// Long enough that crossing the screen does not open every fence on the way.
pub const OPEN_MS: u64 = 150;
pub const CLOSE_MS: u64 = 400;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rules {
    pub dim_after_ms: Option<u64>,
    pub collapse: bool,
}

impl Rules {
    pub fn of(s: &Settings) -> Rules {
        Rules { dim_after_ms: s.auto_hide.then_some(s.auto_hide_secs as u64 * 1000), collapse: s.auto_collapse }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub dimmed: bool,
    /// Only means something while fences collapse by themselves.
    pub open: bool,
}

/// Whether someone is at one fence, and since when. Times are in milliseconds.
pub struct Presence {
    here: bool,
    since: u64,
    open: bool,
}

impl Presence {
    pub fn new(now: u64) -> Self {
        Presence { here: false, since: now, open: false }
    }

    pub fn set_here(&mut self, here: bool, now: u64) {
        if self.here != here {
            self.here = here;
            self.since = now;
        }
    }

    /// The look at `now`, and in how many ms it can next change by itself.
    pub fn update(&mut self, rules: &Rules, now: u64) -> (Look, Option<u64>) {
        let passed = now.saturating_sub(self.since);
        let left = |wait: u64| wait.checked_sub(passed).filter(|ms| *ms > 0);
        let mut turn = None;
        if !rules.collapse {
            self.open = false;
        } else if self.open != self.here {
            turn = left(if self.here { OPEN_MS } else { CLOSE_MS });
            if turn.is_none() {
                self.open = self.here;
            }
        }
        let dim_after = rules.dim_after_ms.filter(|_| !self.here);
        let dim = dim_after.and_then(left);
        let look = Look { dimmed: dim_after.is_some() && dim.is_none(), open: self.open };
        (look, turn.into_iter().chain(dim).min())
    }
}

/// Whether only the title bar shows. `by_hand` is the user's own choice for this fence.
pub fn rolled(rules: &Rules, look: Look, by_hand: bool) -> bool {
    if rules.collapse { !look.open } else { by_hand }
}

#[cfg(test)]
mod tests {
    use super::*;

    const D: Rules = Rules { dim_after_ms: Some(5000), collapse: false };
    const C: Rules = Rules { dim_after_ms: None, collapse: true };
    const REST: Look = Look { dimmed: false, open: false };
    const OPEN: Look = Look { dimmed: false, open: true };

    #[test]
    fn dims_after_the_wait_and_wakes_at_once() {
        let mut p = Presence::new(1000);
        assert_eq!(p.update(&D, 5999), (REST, Some(1)));
        assert_eq!(p.update(&D, 6000), (Look { dimmed: true, open: false }, None));
        p.set_here(true, 7000);
        assert_eq!(p.update(&D, 7000), (REST, None));
    }

    #[test]
    fn opens_and_closes_with_a_delay() {
        let mut p = Presence::new(0);
        p.set_here(true, 1000);
        assert_eq!(p.update(&C, 1149), (REST, Some(1)));
        assert_eq!(p.update(&C, 1150), (OPEN, None));
        p.set_here(false, 2000);
        assert_eq!(p.update(&C, 2399), (OPEN, Some(1)));
        assert_eq!(p.update(&C, 2400), (REST, None));
    }

    #[test]
    fn crossing_quickly_does_not_open() {
        let mut p = Presence::new(0);
        p.set_here(true, 1000);
        p.update(&C, 1000);
        p.set_here(false, 1100);
        assert_eq!(p.update(&C, 1200), (REST, None));
    }

    #[test]
    fn moving_inside_does_not_restart_the_wait() {
        let mut p = Presence::new(0);
        p.set_here(true, 1000);
        p.set_here(true, 1100);
        assert!(p.update(&C, 1150).0.open);
    }

    #[test]
    fn coming_back_before_it_closes_keeps_it_open() {
        let mut p = Presence::new(0);
        p.set_here(true, 0);
        p.update(&C, 150);
        p.set_here(false, 1000);
        p.set_here(true, 1200);
        assert_eq!(p.update(&C, 1200), (OPEN, None));
    }

    #[test]
    fn both_rules_report_the_nearest_change() {
        let both = Rules { dim_after_ms: Some(5000), collapse: true };
        let mut p = Presence::new(0);
        p.set_here(true, 0);
        assert!(p.update(&both, 200).0.open);
        p.set_here(false, 1000);
        assert_eq!(p.update(&both, 1000).1, Some(400));
        assert_eq!(p.update(&both, 1400), (REST, Some(4600)));
    }

    #[test]
    fn nothing_is_due_when_both_are_off() {
        let mut p = Presence::new(0);
        assert_eq!(p.update(&Rules { dim_after_ms: None, collapse: false }, 1), (REST, None));
    }

    #[test]
    fn rules_follow_the_settings() {
        let s = Settings { auto_hide: true, auto_hide_secs: 7, ..Default::default() };
        assert_eq!(Rules::of(&s), Rules { dim_after_ms: Some(7000), collapse: false });
        let s = Settings { auto_collapse: true, ..Default::default() };
        assert_eq!(Rules::of(&s), C);
    }

    #[test]
    fn collapse_overrides_the_users_choice_only_while_on() {
        for by_hand in [true, false] {
            assert!(rolled(&C, REST, by_hand));
            assert!(!rolled(&C, OPEN, by_hand));
            assert_eq!(rolled(&D, REST, by_hand), by_hand);
        }
    }
}
