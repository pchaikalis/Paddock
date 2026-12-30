//! "New fence" and "New portal" in the desktop's own right-click menu.

/// What a menu entry asks for. A second copy of the program carries it to the running one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    NewFence = 1,
    NewPortal,
}

impl Action {
    const ALL: [Action; 2] = [Action::NewFence, Action::NewPortal];

    fn arg(self) -> &'static str {
        match self {
            Action::NewFence => "--new-fence",
            Action::NewPortal => "--new-portal",
        }
    }

    pub fn from_arg(arg: &str) -> Option<Action> {
        Self::ALL.into_iter().find(|a| a.arg() == arg)
    }

    pub fn from_code(code: usize) -> Option<Action> {
        Self::ALL.into_iter().find(|a| *a as usize == code)
    }
}

/// One entry in the registry.
pub struct Entry {
    pub key: &'static str,
    pub text: &'static str,
    pub command: String,
}

pub fn entries(exe: &str) -> [Entry; 2] {
    let entry = |key, text, a: Action| Entry { key, text, command: format!("\"{exe}\" {}", a.arg()) };
    [
        entry("Paddock.NewFence", "New fence", Action::NewFence),
        entry("Paddock.NewPortal", "New portal...", Action::NewPortal),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_its_own_arguments_are_actions() {
        assert_eq!(Action::from_arg("--new-fence"), Some(Action::NewFence));
        assert_eq!(Action::from_arg("--new-portal"), Some(Action::NewPortal));
        assert_eq!(Action::from_arg("--icons"), None);
        assert_eq!(Action::from_arg(""), None);
    }

    #[test]
    fn codes_survive_the_trip_between_processes() {
        for a in [Action::NewFence, Action::NewPortal] {
            assert_eq!(Action::from_code(a as usize), Some(a));
        }
        assert_eq!(Action::from_code(0), None);
        assert_eq!(Action::from_code(3), None);
    }

    #[test]
    fn entries_quote_the_program_path() {
        let [fence, portal] = entries(r"C:\My Apps\paddock.exe");
        assert_eq!((fence.key, fence.text), ("Paddock.NewFence", "New fence"));
        assert_eq!(fence.command, r#""C:\My Apps\paddock.exe" --new-fence"#);
        assert_eq!((portal.key, portal.text), ("Paddock.NewPortal", "New portal..."));
        assert_eq!(portal.command, r#""C:\My Apps\paddock.exe" --new-portal"#);
    }
}
