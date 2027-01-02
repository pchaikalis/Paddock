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

/// What to do about Windows' mode now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    Enter,
    Leave,
    /// For the end of high contrast, where nothing is switched.
    Wait,
    Nothing,
}

/// 1, and no value at all, are light.
const DARK: u32 = 0;

impl DarkMode {
    /// `wanted`: a theme needs it. `entered`: this run has switched it, or found it dark. Only when that
    /// changes is there something to do: what the user chooses in Windows meanwhile stays.
    pub fn step(&self, wanted: bool, entered: bool, high_contrast: bool) -> Step {
        let step = match (wanted, entered) {
            (true, false) => Step::Enter,
            (false, true) => Step::Leave,
            // Of a run that was killed.
            (false, false) if self.before.is_some() => Step::Leave,
            _ => Step::Nothing,
        };
        if high_contrast && step != Step::Nothing { Step::Wait } else { step }
    }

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

    /// Paddock closes in high contrast while Dark is used. True: Windows is light, so the next start
    /// must not switch it. The earlier value stays: the light may be the contrast theme's, and the
    /// next start then has a dark of ours to undo.
    pub fn closes_in_contrast(&mut self, current: Option<u32>) -> bool {
        if current == Some(DARK) {
            return false;
        }
        self.declined = true;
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
    fn what_is_to_be_done() {
        use Step::*;
        let none = DarkMode::default();
        let saved = DarkMode { before: Some(Before::Value(1)), declined: false };
        for (wanted, entered, m, right) in [
            (true, false, none, Enter),
            // After a crash.
            (true, false, saved, Enter),
            (true, true, none, Nothing),
            (true, true, saved, Nothing),
            (false, true, none, Leave),
            (false, true, saved, Leave),
            (false, false, saved, Leave),
            (false, false, none, Nothing),
        ] {
            assert_eq!(m.step(wanted, entered, false), right, "{wanted} {entered} {m:?}");
            // In high contrast all of it waits, and only if there is something.
            let waits = if right == Nothing { Nothing } else { Wait };
            assert_eq!(m.step(wanted, entered, true), waits, "{wanted} {entered} {m:?}");
        }
    }

    #[test]
    fn light_chosen_in_high_contrast_is_known_after_closing() {
        let mut m = DarkMode { before: Some(Before::Value(1)), declined: false };
        assert!(!m.closes_in_contrast(Some(0)) && !m.declined);
        assert!(m.closes_in_contrast(Some(1)));
        // The next start leaves it light. Was it only the contrast theme's, and Windows is dark
        // again, it gives the earlier value back.
        assert_eq!(m, DarkMode { before: Some(Before::Value(1)), declined: true });
        let mut again = m;
        assert_eq!((m.step(false, false, false), m.leave(Some(1))), (Step::Leave, None));
        assert_eq!((again.leave(Some(0)), again), (Some(Some(1)), DarkMode { before: None, declined: true }));
    }

    #[test]
    fn a_crash_is_undone_from_what_was_saved() {
        // What the next start finds: it does not take its own dark for the user's.
        let mut m = DarkMode { before: Some(Before::Value(1)), declined: false };
        assert_eq!((m.enter(Some(0)), m.before), (None, Some(Before::Value(1))));
        assert_eq!(m.leave(Some(0)), Some(Some(1)));
    }
}
