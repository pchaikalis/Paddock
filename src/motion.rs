//! A number on its way to another one: how tall a fence is, how solid, how far scrolled.

pub const OPEN_MS: u64 = 180;
pub const DIM_MS: u64 = 200;
pub const WAKE_MS: u64 = 150;
pub const HIDE_MS: u64 = 150;
pub const SCROLL_MS: u64 = 120;
pub const SHAPE_MS: u64 = 150;
/// Liquid: inward, and until the swing after the way outward is over.
pub const INWARD_MS: u64 = 320;
pub const FLOW_MS: u64 = 400;

/// Times are milliseconds from any fixed start.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    from: f64,
    to: i32,
    since: u64,
    ms: u64,
}

impl Motion {
    pub fn still(at: i32) -> Motion {
        Motion { from: at as f64, to: at, since: 0, ms: 0 }
    }

    /// To another goal, from where it is. Does nothing if that is the goal already.
    pub fn go(&mut self, to: i32, ms: u64, now: u64) {
        if to != self.to {
            *self = Motion { from: self.exact(now), to, since: now, ms };
        }
    }

    fn exact(&self, now: u64) -> f64 {
        self.from + (self.to as f64 - self.from) * ease(now.saturating_sub(self.since), self.ms)
    }

    pub fn at(&self, now: u64) -> i32 {
        self.exact(now).round() as i32
    }

    pub fn goal(&self) -> i32 {
        self.to
    }

    pub fn arrived(&self, now: u64) -> bool {
        now >= self.since + self.ms
    }
}

/// How far along, from 0 to 1, after `passed` of `ms`: fast at first, then slower.
pub fn ease(passed: u64, ms: u64) -> f64 {
    if passed >= ms {
        return 1.0;
    }
    1.0 - (1.0 - passed as f64 / ms as f64).powi(3)
}

/// How far past its goal something is that swings, as a part of its way: 0 for the first 150 ms
/// and from `FLOW_MS` on.
pub fn swing(passed: u64) -> f64 {
    if passed >= FLOW_MS {
        return 0.0;
    }
    let s = passed as f64 / 1000.0;
    let (sin, cos) = (14.4 * s).sin_cos();
    (-(-10.8 * s).exp() * (cos + 0.75 * sin)).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_fast_and_ends_exactly() {
        let mut m = Motion::still(0);
        m.go(100, 200, 1000);
        assert_eq!([1000, 1100, 1200, 9000].map(|t| m.at(t)), [0, 88, 100, 100]);
        assert!(!m.arrived(1199) && m.arrived(1200));
    }

    #[test]
    fn turns_round_from_where_it_is() {
        let mut m = Motion::still(0);
        m.go(100, 200, 0);
        m.go(0, 200, 100);
        assert_eq!((m.at(100), m.at(300), m.goal()), (88, 0, 0));
    }

    #[test]
    fn the_same_goal_again_does_not_start_over() {
        let mut m = Motion::still(0);
        m.go(100, 200, 0);
        m.go(100, 200, 150);
        assert!(m.arrived(200));
        assert_eq!(m.at(200), 100);
    }

    #[test]
    fn a_swing_comes_after_the_way_and_ends() {
        assert_eq!([0, 100, 150, 400, 9000].map(swing), [0.0; 5]);
        assert!((0.09..0.1).contains(&swing(218)));
        assert!((0..1000).all(|t| swing(t) >= 0.0));
    }

    #[test]
    fn a_time_before_the_start_or_no_time_at_all_is_harmless() {
        let mut m = Motion::still(5);
        m.go(9, 200, 1000);
        assert_eq!(m.at(900), 5);
        m.go(1, 0, 1000);
        assert_eq!((m.at(1000), m.arrived(1000)), (1, true));
    }
}
