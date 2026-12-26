//! The keys that open the panel from anywhere. Off until the user picks some.

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_global_shortcut::{Builder, GlobalShortcutExt, ShortcutState};

use crate::tray;

/// Where keys are taken from the system and given back.
trait Board {
    fn take(&self, keys: &str) -> Result<(), String>;
    fn free(&self, keys: &str);
}

impl Board for AppHandle {
    fn take(&self, keys: &str) -> Result<(), String> {
        self.global_shortcut().register(keys).map_err(|e| e.to_string())
    }
    fn free(&self, keys: &str) {
        if let Err(e) = self.global_shortcut().unregister(keys) {
            eprintln!("shortcut not freed: {e}");
        }
    }
}

#[derive(Default)]
struct Chosen {
    file: PathBuf,
    keys: Option<String>,
    /// Ours right now. False when another program has them, or while choosing.
    working: bool,
    choosing: bool,
}

impl Chosen {
    fn open(file: PathBuf, board: &impl Board) -> Self {
        let keys = std::fs::read_to_string(&file).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let mut chosen = Self { file, keys, ..Self::default() };
        chosen.take(board);
        chosen
    }

    fn take(&mut self, board: &impl Board) {
        if !self.working && let Some(keys) = &self.keys {
            self.working = board.take(keys).inspect_err(|e| eprintln!("shortcut unavailable: {e}")).is_ok();
        }
    }

    fn free(&mut self, board: &impl Board) {
        if std::mem::take(&mut self.working) && let Some(keys) = &self.keys {
            board.free(keys);
        }
    }

    /// While choosing, the current keys must reach the panel like any other.
    fn choosing(&mut self, board: &impl Board, on: bool) {
        self.choosing = on;
        if on { self.free(board) } else { self.take(board) }
    }

    /// The old keys stay when the new ones cannot be used.
    fn set(&mut self, board: &impl Board, keys: Option<String>) -> Result<(), String> {
        self.choosing = false;
        self.free(board);
        let result = keys.as_deref().map_or(Ok(()), |keys| board.take(keys).map_err(|_| "shortcutTaken".to_string())).and_then(|()| {
            let folder = self.file.parent().map_or(Ok(()), std::fs::create_dir_all);
            folder.and_then(|()| std::fs::write(&self.file, keys.as_deref().unwrap_or_default())).map_err(|e| {
                if let Some(keys) = &keys {
                    board.free(keys);
                }
                e.to_string()
            })
        });
        match result {
            Ok(()) => {
                self.working = keys.is_some();
                self.keys = keys;
            }
            Err(_) => self.take(board),
        }
        result
    }
}

pub struct Shortcut(Mutex<Chosen>);

impl Shortcut {
    fn with<T>(&self, action: impl FnOnce(&mut Chosen) -> T) -> T {
        action(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

#[derive(Serialize)]
pub struct Status {
    keys: Option<String>,
    working: bool,
}

/// On Wayland only the system can give keys to a program.
fn supported() -> bool {
    !cfg!(target_os = "linux") || std::env::var_os("WAYLAND_DISPLAY").is_none()
}

/// Never stops the app from starting: it only stays without the shortcut.
pub fn start(app: &AppHandle, file: PathBuf) {
    if !supported() {
        return;
    }
    let pressed = Builder::new().with_handler(|app, _, event| {
        if event.state() == ShortcutState::Pressed {
            tray::shortcut_pressed(app);
        }
    });
    match app.plugin(pressed.build()) {
        Ok(()) => _ = app.manage(Shortcut(Mutex::new(Chosen::open(file, app)))),
        Err(e) => eprintln!("no shortcuts here: {e}"),
    }
}

/// None where shortcuts do not work: the settings do not offer it.
pub fn status(app: &AppHandle) -> Option<Status> {
    Some(app.try_state::<Shortcut>()?.with(|c| Status { keys: c.keys.clone(), working: c.working || c.choosing }))
}

/// The panel was hidden in the middle of choosing: the old keys come back.
pub fn stop_choosing(app: &AppHandle) {
    if let Some(shortcut) = app.try_state::<Shortcut>() {
        shortcut.with(|c| if c.choosing { c.choosing(app, false) });
    }
}

#[tauri::command]
pub fn choose_shortcut(app: AppHandle, shortcut: State<Shortcut>, on: bool) {
    shortcut.with(|c| c.choosing(&app, on));
}

#[tauri::command]
pub fn set_shortcut(app: AppHandle, shortcut: State<Shortcut>, keys: Option<String>) -> Result<(), String> {
    shortcut.with(|c| c.set(&app, keys))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// "Taken" belongs to another program.
    #[derive(Default)]
    struct Keyboard(RefCell<Vec<String>>);

    impl Board for Keyboard {
        fn take(&self, keys: &str) -> Result<(), String> {
            if keys == "Taken" || self.0.borrow().iter().any(|k| k == keys) {
                return Err("in use".into());
            }
            self.0.borrow_mut().push(keys.into());
            Ok(())
        }
        fn free(&self, keys: &str) {
            self.0.borrow_mut().retain(|k| k != keys);
        }
    }

    fn start(board: &Keyboard) -> (tempfile::TempDir, Chosen) {
        let folder = tempfile::tempdir().unwrap();
        let chosen = Chosen::open(folder.path().join("shortcut"), board);
        (folder, chosen)
    }

    #[test]
    fn takes_no_keys_until_asked_and_remembers_them() {
        let board = Keyboard::default();
        let (folder, mut chosen) = start(&board);
        assert!(board.0.borrow().is_empty());
        chosen.set(&board, Some("A".into())).unwrap();

        let board = Keyboard::default();
        let mut again = Chosen::open(folder.path().join("shortcut"), &board);
        assert_eq!(*board.0.borrow(), ["A"]);
        again.set(&board, None).unwrap();
        assert!(board.0.borrow().is_empty());
        assert!(Chosen::open(folder.path().join("shortcut"), &board).keys.is_none());
    }

    #[test]
    fn keys_of_another_program_leave_the_old_ones_working() {
        let board = Keyboard::default();
        let (_folder, mut chosen) = start(&board);
        chosen.set(&board, Some("A".into())).unwrap();
        chosen.choosing(&board, true);
        assert_eq!(chosen.set(&board, Some("Taken".into())), Err("shortcutTaken".into()));
        assert_eq!(*board.0.borrow(), ["A"]);
        assert!(chosen.working && chosen.keys.as_deref() == Some("A"));
    }

    #[test]
    fn choosing_frees_the_keys_and_giving_up_brings_them_back() {
        let board = Keyboard::default();
        let (_folder, mut chosen) = start(&board);
        chosen.set(&board, Some("A".into())).unwrap();
        chosen.choosing(&board, true);
        assert!(board.0.borrow().is_empty());
        chosen.choosing(&board, false);
        assert_eq!(*board.0.borrow(), ["A"]);
        // The same keys again are fine.
        chosen.choosing(&board, true);
        chosen.set(&board, Some("A".into())).unwrap();
        assert_eq!(*board.0.borrow(), ["A"]);
    }

    #[test]
    fn what_cannot_be_saved_is_not_kept() {
        let board = Keyboard::default();
        let (folder, mut chosen) = start(&board);
        std::fs::write(folder.path().join("file"), "").unwrap();
        chosen.file = folder.path().join("file").join("shortcut");
        assert!(chosen.set(&board, Some("A".into())).is_err());
        assert!(board.0.borrow().is_empty() && chosen.keys.is_none());
    }

    #[test]
    fn works_before_the_folder_of_the_app_exists() {
        let board = Keyboard::default();
        let (folder, mut chosen) = start(&board);
        chosen.file = folder.path().join("new").join("shortcut");
        chosen.set(&board, Some("A".into())).unwrap();
        assert_eq!(std::fs::read_to_string(&chosen.file).unwrap(), "A");
    }

    #[test]
    fn the_system_understands_the_names_the_panel_sends() {
        for keys in ["Control+Alt+KeyN", "Shift+Super+Digit1", "Control+Alt+ArrowUp", "Control+Shift+Space", "Alt+Shift+F9", "Control+Alt+PageDown", "Control+Shift+Insert"] {
            assert!(keys.parse::<tauri_plugin_global_shortcut::Shortcut>().is_ok(), "{keys}");
        }
    }
}
