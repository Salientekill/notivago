//! Changes what closing the lid does, always saving the original first.

use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const DO_NOTHING: u32 = 0;
pub const SLEEP: u32 = 1;
pub const HIBERNATE: u32 = 2;
pub const SHUT_DOWN: u32 = 3;

/// Original lid action of one power plan. 0 nothing, 1 sleep, 2 hibernate,
/// 3 shut down; `ac` is plugged in, `dc` is on battery.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct LidBackup {
    pub scheme: String,
    pub ac: u32,
    pub dc: u32,
}

pub trait PowerConfig {
    fn active_scheme(&self) -> Result<String, String>;
    fn scheme_exists(&self, scheme: &str) -> Result<bool, String>;
    fn read_lid(&self, scheme: &str) -> Result<(u32, u32), String>;
    fn write_lid(&self, scheme: &str, ac: u32, dc: u32) -> Result<(), String>;
}

/// The file is either the old one or the complete new one, never half.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("tmp");
    let mut file = File::create(&temp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(&temp, path)
}

pub struct LidManager<P: PowerConfig> {
    cfg: P,
    path: PathBuf,
    /// The original while the lid is changed. The file only exists so that a
    /// crashed run can be undone, so losing it must not lose the original.
    saved: Option<LidBackup>,
}

impl<P: PowerConfig> LidManager<P> {
    pub fn new(cfg: P, path: PathBuf) -> Self {
        Self { cfg, path, saved: None }
    }

    pub fn enable(&mut self) -> Result<(), String> {
        let active = self.cfg.active_scheme()?;
        if self.known()?.is_some_and(|b| b.scheme != active) {
            self.restore()?;
        }
        let backup = match self.known()? {
            Some(backup) => backup,
            None => {
                let (ac, dc) = self.cfg.read_lid(&active)?;
                LidBackup { scheme: active.clone(), ac, dc }
            }
        };
        self.save(&backup)?;
        self.saved = Some(backup);
        self.cfg.write_lid(&active, DO_NOTHING, DO_NOTHING)
    }

    /// Keeps protecting when the active power plan changes. Call every cycle.
    pub fn follow_scheme(&mut self) -> Result<(), String> {
        let active = self.cfg.active_scheme()?;
        match &self.saved {
            Some(b) if b.scheme == active && self.path.exists() => Ok(()),
            Some(b) if b.scheme == active => self.save(b),
            _ => self.enable(),
        }
    }

    /// The saved original, while there is something to restore.
    pub fn original(&self) -> Option<LidBackup> {
        self.known().ok().flatten()
    }

    fn known(&self) -> Result<Option<LidBackup>, String> {
        match &self.saved {
            Some(backup) => Ok(Some(backup.clone())),
            None => self.load(),
        }
    }

    /// Puts the original back, except where the user changed it meanwhile.
    pub fn restore(&mut self) -> Result<Option<LidBackup>, String> {
        let Some(backup) = self.known()? else {
            return Ok(None);
        };
        if !self.cfg.scheme_exists(&backup.scheme)? {
            self.discard()?; // the plan was deleted: nothing left to restore
            return Ok(None);
        }
        let current = self.cfg.read_lid(&backup.scheme)?;
        let keep_change = |now, original| if now == DO_NOTHING { original } else { now };
        let wanted = (keep_change(current.0, backup.ac), keep_change(current.1, backup.dc));
        if wanted != current {
            self.cfg.write_lid(&backup.scheme, wanted.0, wanted.1)?;
        }
        self.discard()?;
        Ok(Some(backup))
    }

    fn discard(&mut self) -> Result<(), String> {
        match fs::remove_file(&self.path) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(e.to_string()),
            _ => self.saved = None,
        }
        Ok(())
    }

    fn corrupt_path(&self) -> PathBuf {
        self.path.with_extension("json.corrupt")
    }

    /// True until the user has seen that a backup could not be read.
    pub fn has_corrupt(&self) -> bool {
        self.corrupt_path().exists()
    }

    pub fn forget_corrupt(&self) {
        let _ = fs::remove_file(self.corrupt_path());
    }

    /// An unreadable backup is set aside: guessing values would be worse.
    fn load(&self) -> Result<Option<LidBackup>, String> {
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.to_string()),
        };
        serde_json::from_slice(&bytes).map(Some).map_err(|e| {
            let _ = fs::rename(&self.path, self.corrupt_path());
            format!("corrupt lid backup: {e}")
        })
    }

    /// Writes to a temporary file first, so a crash never leaves half a backup.
    fn save(&self, backup: &LidBackup) -> Result<(), String> {
        let write = || write_atomic(&self.path, &serde_json::to_vec(backup)?);
        write().map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::rc::Rc;
    use tempfile::TempDir;

    #[derive(Default)]
    struct State {
        active: RefCell<String>,
        lids: RefCell<HashMap<String, (u32, u32)>>,
        fail_writes: Cell<bool>,
        writes: Cell<u32>,
    }

    #[derive(Clone)]
    struct FakePower(Rc<State>);

    impl PowerConfig for FakePower {
        fn active_scheme(&self) -> Result<String, String> {
            Ok(self.0.active.borrow().clone())
        }
        fn scheme_exists(&self, scheme: &str) -> Result<bool, String> {
            Ok(self.0.lids.borrow().contains_key(scheme))
        }
        fn read_lid(&self, scheme: &str) -> Result<(u32, u32), String> {
            self.0.lids.borrow().get(scheme).copied().ok_or_else(|| "no scheme".into())
        }
        fn write_lid(&self, scheme: &str, ac: u32, dc: u32) -> Result<(), String> {
            if self.0.fail_writes.get() {
                return Err("denied".into());
            }
            self.0.writes.set(self.0.writes.get() + 1);
            self.0.lids.borrow_mut().insert(scheme.into(), (ac, dc));
            Ok(())
        }
    }

    struct Setup {
        power: FakePower,
        dir: TempDir,
    }

    impl Setup {
        fn new() -> Self {
            let state = State::default();
            *state.active.borrow_mut() = "A".into();
            state.lids.borrow_mut().insert("A".into(), (1, 2));
            state.lids.borrow_mut().insert("B".into(), (3, 1));
            Self { power: FakePower(Rc::new(state)), dir: TempDir::new().unwrap() }
        }
        fn path(&self) -> PathBuf {
            self.dir.path().join("lid-backup.json")
        }
        fn manager(&self) -> LidManager<FakePower> {
            LidManager::new(self.power.clone(), self.path())
        }
        fn lid(&self, scheme: &str) -> (u32, u32) {
            self.power.read_lid(scheme).unwrap()
        }
        fn saved(&self) -> LidBackup {
            serde_json::from_slice(&std::fs::read(self.path()).unwrap()).unwrap()
        }
    }

    fn backup(scheme: &str, ac: u32, dc: u32) -> LidBackup {
        LidBackup { scheme: scheme.into(), ac, dc }
    }

    #[test]
    fn enable_sets_do_nothing() {
        let s = Setup::new();
        s.manager().enable().unwrap();
        assert_eq!(s.lid("A"), (0, 0));
        assert_eq!(s.saved(), backup("A", 1, 2));
    }

    #[test]
    fn enable_saves_before_writing() {
        let s = Setup::new();
        s.power.0.fail_writes.set(true);
        assert!(s.manager().enable().is_err());
        assert_eq!(s.saved(), backup("A", 1, 2));
    }

    #[test]
    fn enable_twice_keeps_original() {
        let s = Setup::new();
        let mut m = s.manager();
        m.enable().unwrap();
        m.enable().unwrap();
        assert_eq!(s.saved(), backup("A", 1, 2));
    }

    #[test]
    fn restore_puts_back_and_deletes_backup() {
        let s = Setup::new();
        let mut m = s.manager();
        m.enable().unwrap();
        assert_eq!(m.restore(), Ok(Some(backup("A", 1, 2))));
        assert_eq!(s.lid("A"), (1, 2));
        assert!(!s.path().exists());
        assert_eq!(m.restore(), Ok(None));
    }

    #[test]
    fn restore_respects_user_change() {
        let s = Setup::new();
        let mut m = s.manager();
        m.enable().unwrap();
        s.power.write_lid("A", 3, 0).unwrap();
        m.restore().unwrap();
        assert_eq!(s.lid("A"), (3, 2));
    }

    #[test]
    fn restore_after_crash() {
        let s = Setup::new();
        s.manager().enable().unwrap();
        assert_eq!(s.manager().restore(), Ok(Some(backup("A", 1, 2))));
        assert_eq!(s.lid("A"), (1, 2));
    }

    #[test]
    fn follow_scheme_moves_protection() {
        let s = Setup::new();
        let mut m = s.manager();
        m.enable().unwrap();
        *s.power.0.active.borrow_mut() = "B".into();
        m.follow_scheme().unwrap();
        assert_eq!(s.lid("A"), (1, 2));
        assert_eq!(s.lid("B"), (0, 0));
        assert_eq!(s.saved(), backup("B", 3, 1));
    }

    #[test]
    fn follow_same_scheme_writes_nothing() {
        let s = Setup::new();
        let mut m = s.manager();
        m.enable().unwrap();
        let writes = s.power.0.writes.get();
        m.follow_scheme().unwrap();
        assert_eq!(s.power.0.writes.get(), writes);
    }

    #[test]
    fn corrupt_backup_is_set_aside_without_writing() {
        let s = Setup::new();
        std::fs::write(s.path(), b"{ not json").unwrap();
        assert!(s.manager().restore().is_err());
        assert_eq!(s.power.0.writes.get(), 0);
        assert!(!s.path().exists());
        assert!(s.path().with_extension("json.corrupt").exists());
    }

    #[test]
    fn losing_the_file_while_on_keeps_the_original() {
        let s = Setup::new();
        let mut m = s.manager();
        m.enable().unwrap();
        std::fs::remove_file(s.path()).unwrap();
        m.follow_scheme().unwrap();
        assert_eq!(s.saved(), backup("A", 1, 2), "written again for crash recovery");
        std::fs::remove_file(s.path()).unwrap();
        assert_eq!(m.original(), Some(backup("A", 1, 2)));
        m.restore().unwrap();
        assert_eq!(s.lid("A"), (1, 2));
    }

    #[test]
    fn corrupting_the_file_while_on_keeps_the_original() {
        let s = Setup::new();
        let mut m = s.manager();
        m.enable().unwrap();
        std::fs::write(s.path(), b"garbage").unwrap();
        m.follow_scheme().unwrap();
        m.restore().unwrap();
        assert_eq!(s.lid("A"), (1, 2));
        assert!(!s.path().exists());
    }

    #[test]
    fn a_deleted_plan_does_not_block_the_mode() {
        let s = Setup::new();
        let mut m = s.manager();
        m.enable().unwrap();
        s.power.0.lids.borrow_mut().remove("A");
        *s.power.0.active.borrow_mut() = "B".into();
        m.follow_scheme().unwrap();
        assert_eq!(s.lid("B"), (0, 0));
        m.restore().unwrap();
        assert_eq!(s.lid("B"), (3, 1));
    }

    #[test]
    fn corrupt_backup_is_remembered_until_dismissed() {
        let s = Setup::new();
        std::fs::write(s.path(), b"garbage").unwrap();
        let _ = s.manager().restore();
        assert!(s.manager().has_corrupt());
        s.manager().forget_corrupt();
        assert!(!s.manager().has_corrupt());
    }

    #[test]
    fn failed_restore_keeps_backup() {
        let s = Setup::new();
        let mut m = s.manager();
        m.enable().unwrap();
        s.power.0.fail_writes.set(true);
        assert!(m.restore().is_err());
        assert_eq!(s.saved(), backup("A", 1, 2));
    }
}
