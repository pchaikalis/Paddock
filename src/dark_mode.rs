//! Windows' dark mode while the Dark theme is used: when to switch it, and what to give back.
//! See docs/superpowers/specs/2027-01-02-dark-and-liquid-themes-design.md.

use crate::taskbar::Before;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DarkMode {
    /// Saved before Windows is switched to dark, so a crash can be undone.
    pub before: Option<Before>,
    /// The user went back to light while Dark was on. Until they choose Dark again.
    pub declined: bool,
}

/// Some: write this, or remove the value.
pub type Change = Option<Option<u32>>;

/// 1, and no value at all, are light.
const DARK: u32 = 0;

impl DarkMode {
    /// Dark begins to be used. If Windows is dark already, an earlier value stays: it is from a run
    /// that was killed.
    pub fn enter(&mut self, current: Option<u32>) -> Change {
        if current == Some(DARK) {
            return None;
        }
        self.before = Some(current.map_or(Before::Missing, Before::Value));
        Some(Some(DARK))
    }

    /// It is used nowhere any more. Leaves alone what the user has chosen meanwhile.
    pub fn leave(&mut self, current: Option<u32>) -> Change {
        let before = self.before.take()?;
        (current == Some(DARK)).then_some(match before {
            Before::Missing => None,
            Before::Value(v) => Some(v),
        })
    }

    /// Windows tells of a change while Dark is used. True: the user has chosen light.
    pub fn noticed(&mut self, current: Option<u32>) -> bool {
        if current == Some(DARK) {
            return false;
        }
        *self = DarkMode { before: None, declined: true };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_is_switched_and_given_back() {
        let mut m = DarkMode::default();
        assert_eq!(m.enter(Some(1)), Some(Some(0)));
        assert_eq!((m.before, m.leave(Some(0)), m), (Some(Before::Value(1)), Some(Some(1)), DarkMode::default()));
        assert_eq!((m.enter(None), m.leave(Some(0))), (Some(Some(0)), Some(None)));
    }

    #[test]
    fn dark_already_is_left_alone() {
        let mut m = DarkMode::default();
        assert_eq!((m.enter(Some(0)), m.leave(Some(0)), m), (None, None, DarkMode::default()));
    }

    #[test]
    fn the_user_has_the_last_word() {
        let mut m = DarkMode::default();
        m.enter(Some(1));
        assert!(!m.noticed(Some(0)));
        assert!(m.noticed(Some(1)));
        assert_eq!((m, m.leave(Some(1))), (DarkMode { before: None, declined: true }, None));
    }

    #[test]
    fn a_crash_is_undone_from_what_was_saved() {
        // What the next start finds: it does not take its own dark for the user's.
        let mut m = DarkMode { before: Some(Before::Value(1)), declined: false };
        assert_eq!((m.enter(Some(0)), m.before), (None, Some(Before::Value(1))));
        assert_eq!(m.leave(Some(0)), Some(Some(1)));
    }
}
