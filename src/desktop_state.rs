//! Double-click detection, and what should be visible on the desktop.

/// Turns left-button-down events into double-clicks on empty desktop.
#[derive(Debug)]
pub struct ClickDetector {
    max_ms: u32,
    max_dx: i32,
    max_dy: i32,
    last: Option<(u32, i32, i32)>,
}

impl ClickDetector {
    pub fn new(max_ms: u32, max_dx: i32, max_dy: i32) -> Self {
        ClickDetector { max_ms, max_dx, max_dy, last: None }
    }

    /// True when this press completes a double-click.
    pub fn on_down(&mut self, t_ms: u32, x: i32, y: i32, on_empty_desktop: bool) -> bool {
        if !on_empty_desktop {
            self.last = None;
            return false;
        }
        let pair = self.last.is_some_and(|(t, px, py)| {
            t_ms.wrapping_sub(t) <= self.max_ms
                && (x - px).abs() <= self.max_dx
                && (y - py).abs() <= self.max_dy
        });
        self.last = if pair { None } else { Some((t_ms, x, y)) };
        pair
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DesktopState {
    /// Whether the user had desktop icons on before this app touched them.
    pub icons_were_visible: bool,
    /// "Replace desktop icons" is on.
    pub replace: bool,
    /// Hidden by a double-click.
    pub hidden: bool,
}

impl DesktopState {
    /// `hidden_by_us` is the marker from the settings file: icons hidden now, but by this app
    /// in a run that did not get to put them back.
    pub fn startup(icons_visible_now: bool, hidden_by_us: bool, replace: bool) -> Self {
        DesktopState { icons_were_visible: icons_visible_now || hidden_by_us, replace, hidden: false }
    }

    /// Takes in what the desktop shows now: the user may have switched the icons in Explorer.
    /// Icons this app hid and has not yet managed to show again are not the user's choice.
    pub fn observe(&mut self, icons_visible_now: bool, hidden_by_us: bool) {
        if !self.hidden && !self.replace && !hidden_by_us {
            self.icons_were_visible = icons_visible_now;
        }
    }

    pub fn icons_visible(&self) -> bool {
        self.icons_were_visible && !self.replace && !self.hidden
    }

    pub fn fences_visible(&self) -> bool {
        !self.hidden
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detector() -> ClickDetector {
        ClickDetector::new(500, 4, 4)
    }

    #[test]
    fn detects_one_double_click() {
        let mut c = detector();
        assert!(!c.on_down(1000, 10, 10, true));
        assert!(c.on_down(1200, 11, 10, true));
        assert!(!c.on_down(1300, 11, 10, true)); // a third click starts again
    }

    #[test]
    fn slow_clicks_are_not_a_double_click() {
        let mut c = detector();
        assert!(!c.on_down(1000, 10, 10, true));
        assert!(!c.on_down(1600, 10, 10, true));
        assert!(c.on_down(1700, 10, 10, true)); // but the second one can start a new pair
    }

    #[test]
    fn distant_clicks_are_not_a_double_click() {
        let mut c = detector();
        assert!(!c.on_down(1000, 10, 10, true));
        assert!(!c.on_down(1100, 30, 10, true));
    }

    #[test]
    fn a_click_on_an_icon_breaks_the_pair() {
        let mut c = detector();
        assert!(!c.on_down(1000, 10, 10, false));
        assert!(!c.on_down(1100, 10, 10, true));
        assert!(!c.on_down(1200, 10, 10, false));
        assert!(!c.on_down(1300, 10, 10, true));
    }

    #[test]
    fn survives_clock_wraparound() {
        let mut c = detector();
        assert!(!c.on_down(u32::MAX - 50, 10, 10, true));
        assert!(c.on_down(100, 10, 10, true));
    }

    #[test]
    fn killed_while_hidden_restores_icons() {
        let s = DesktopState::startup(false, true, false);
        assert!(s.icons_visible() && s.fences_visible());
    }

    #[test]
    fn respects_icons_the_user_had_hidden() {
        let mut s = DesktopState::startup(false, false, false);
        assert!(!s.icons_visible());
        s.hidden = true;
        s.hidden = false;
        assert!(!s.icons_visible());
    }

    #[test]
    fn hiding_hides_both() {
        let mut s = DesktopState::startup(true, false, false);
        assert!(s.icons_visible() && s.fences_visible());
        s.hidden = true;
        assert!(!s.icons_visible() && !s.fences_visible());
    }

    #[test]
    fn replace_keeps_fences_and_hides_icons() {
        let mut s = DesktopState::startup(true, false, true);
        assert!(!s.icons_visible() && s.fences_visible());
        s.hidden = true;
        assert!(!s.icons_visible() && !s.fences_visible());
    }

    #[test]
    fn icons_still_hidden_by_us_are_not_the_users_choice() {
        let mut s = DesktopState::startup(true, false, false);
        s.observe(false, true); // showing them failed
        assert!(s.icons_visible());
        s.observe(false, false); // the user switched them off
        assert!(!s.icons_visible());
        s.observe(true, false);
        assert!(s.icons_visible());
    }

    #[test]
    fn hidden_icons_teach_nothing() {
        let mut s = DesktopState::startup(true, false, false);
        s.hidden = true;
        s.observe(false, false);
        s.hidden = false;
        assert!(s.icons_visible());
    }
}
