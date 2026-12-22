#[cfg(target_os = "android")]
mod android;
mod core;
mod memory;

use std::sync::{Mutex, OnceLock, PoisonError};

use notivago_shared::message::Command;
use tauri::{AppHandle, Emitter};

use crate::core::{CORE, View};
use crate::memory::News;

static SCREEN: OnceLock<AppHandle> = OnceLock::new();
/// What a notification asked to open, until the screen takes it.
static OPENED: Mutex<Option<String>> = Mutex::new(None);

/// Tells the screen, when there is one.
fn show(news: &News) {
    if let Some(app) = SCREEN.get() {
        let _ = app.emit("news", news);
    }
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn open_with(what: String) {
    *OPENED.lock().unwrap_or_else(PoisonError::into_inner) = Some(what);
    if let Some(app) = SCREEN.get() {
        let _ = app.emit("opened", ());
    }
}

#[tauri::command]
fn view() -> Option<View> {
    CORE.get().map(|core| core.view())
}

#[tauri::command(async)]
fn pair(code: String) -> Result<String, String> {
    CORE.get().ok_or("not_ready")?.pair(&code)
}

#[tauri::command(async)]
fn ask(command: Command) -> Result<String, String> {
    CORE.get().ok_or("not_ready")?.ask(command)
}

#[tauri::command(async)]
fn forget() {
    if let Some(core) = CORE.get() {
        core.forget();
    }
}

#[tauri::command]
fn take_opened() -> Option<String> {
    OPENED.lock().unwrap_or_else(PoisonError::into_inner).take()
}

/// "battery" or "autostart": the system screens that keep us awake.
#[tauri::command]
fn open_settings(which: String) {
    #[cfg(target_os = "android")]
    android::call("settings", &which);
    #[cfg(not(target_os = "android"))]
    let _ = which;
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(target_os = "android")]
    let builder = builder.plugin(tauri_plugin_barcode_scanner::init());
    builder
        .invoke_handler(tauri::generate_handler![view, pair, ask, forget, take_opened, open_settings])
        .setup(|app| {
            let _ = SCREEN.set(app.handle().clone());
            #[cfg(not(target_os = "android"))]
            {
                use tauri::Manager;
                let folder = app.path().app_data_dir()?;
                std::fs::create_dir_all(&folder)?;
                CORE.get_or_init(|| core::Core::open(&folder, "Desktop", Box::new(show)));
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Notivago");
}
