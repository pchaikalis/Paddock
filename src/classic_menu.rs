//! The classic right-click menu: two per-user registry keys that switch the Windows 11 menu off.

use std::io;

/// Both are needed since the November 2026 update (KB5132061).
pub const KEYS: [&str; 2] =
    ["{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}", "{51668040-5e31-4023-bbe3-149163bd80f1}"];

/// Class entries under `HKCU\Software\Classes\CLSID`.
pub trait ClsidStore {
    /// Whether the entry's `InprocServer32` subkey exists.
    fn exists(&self, clsid: &str) -> bool;
    /// Creates `InprocServer32` with an empty default value.
    fn add(&mut self, clsid: &str) -> io::Result<()>;
    /// Removes `InprocServer32`, and the entry itself only if nothing else is in it.
    fn remove(&mut self, clsid: &str) -> io::Result<()>;
}

pub fn is_on(s: &dyn ClsidStore) -> bool {
    KEYS.iter().all(|k| s.exists(k))
}

/// Adds the missing keys and records them in `added`. Undoes its own work on failure.
pub fn turn_on(s: &mut dyn ClsidStore, added: &mut Vec<String>) -> io::Result<()> {
    let mut new = Vec::new();
    for key in KEYS {
        if s.exists(key) {
            continue;
        }
        if let Err(e) = s.add(key) {
            for k in new {
                let _ = s.remove(k);
            }
            return Err(e);
        }
        new.push(key);
    }
    for key in new {
        if !added.iter().any(|a| a == key) {
            added.push(key.into());
        }
    }
    Ok(())
}

/// Removes only the keys in `added`, so a key the user made themselves stays.
pub fn turn_off(s: &mut dyn ClsidStore, added: &mut Vec<String>) -> io::Result<()> {
    let mut result = Ok(());
    added.retain(|key| match s.remove(key) {
        Ok(()) => false,
        Err(e) => {
            result = Err(e);
            true
        }
    });
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[derive(Default)]
    struct Memory {
        keys: BTreeSet<String>,
        fail_add: Option<&'static str>,
        fail_remove: Option<&'static str>,
    }

    impl ClsidStore for Memory {
        fn exists(&self, c: &str) -> bool {
            self.keys.contains(c)
        }
        fn add(&mut self, c: &str) -> io::Result<()> {
            if self.fail_add == Some(c) {
                return Err(io::Error::other("add"));
            }
            self.keys.insert(c.into());
            Ok(())
        }
        fn remove(&mut self, c: &str) -> io::Result<()> {
            if self.fail_remove == Some(c) {
                return Err(io::Error::other("remove"));
            }
            self.keys.remove(c);
            Ok(())
        }
    }

    #[test]
    fn on_then_off_leaves_nothing() {
        let (mut m, mut added) = (Memory::default(), vec![]);
        assert!(!is_on(&m));
        turn_on(&mut m, &mut added).unwrap();
        assert!(is_on(&m));
        assert_eq!(added, KEYS);
        turn_off(&mut m, &mut added).unwrap();
        assert!(m.keys.is_empty() && added.is_empty());
    }

    #[test]
    fn keeps_a_key_the_user_already_had() {
        let (mut m, mut added) = (Memory::default(), vec![]);
        m.keys.insert(KEYS[0].into());
        assert!(!is_on(&m));
        turn_on(&mut m, &mut added).unwrap();
        turn_off(&mut m, &mut added).unwrap();
        assert!(m.exists(KEYS[0]) && !m.exists(KEYS[1]));
    }

    #[test]
    fn turning_on_twice_records_once() {
        let (mut m, mut added) = (Memory::default(), vec![]);
        turn_on(&mut m, &mut added).unwrap();
        turn_on(&mut m, &mut added).unwrap();
        assert_eq!(added.len(), 2);
    }

    #[test]
    fn records_a_key_once_after_someone_else_removed_it() {
        let (mut m, mut added) = (Memory::default(), vec![]);
        turn_on(&mut m, &mut added).unwrap();
        m.keys.clear();
        turn_on(&mut m, &mut added).unwrap();
        assert_eq!(added.len(), 2);
    }

    #[test]
    fn failed_second_add_undoes_the_first() {
        let (mut m, mut added) = (Memory { fail_add: Some(KEYS[1]), ..Default::default() }, vec![]);
        assert!(turn_on(&mut m, &mut added).is_err());
        assert!(m.keys.is_empty() && added.is_empty());
    }

    #[test]
    fn a_key_that_could_not_be_removed_stays_recorded() {
        let (mut m, mut added) = (Memory::default(), vec![]);
        turn_on(&mut m, &mut added).unwrap();
        m.fail_remove = Some(KEYS[0]);
        assert!(turn_off(&mut m, &mut added).is_err());
        assert_eq!(added, [KEYS[0]]);
    }
}
