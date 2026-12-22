//! Commands of the settings window: start with the computer, and the phone.

use qrcode::{Color, QrCode};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_autostart::ManagerExt;

use crate::remote::relay::PUBLIC_SERVER;
use crate::remote::{Remote, RemoteStatus};

#[derive(Serialize)]
pub struct Settings {
    autostart: bool,
    phone: RemoteStatus,
}

#[derive(Serialize)]
pub struct Code {
    /// Modules on each side, and the dark ones as an SVG path.
    size: usize,
    path: String,
}

/// For development: addresses separated by commas instead of the saved ones.
pub fn forced_servers() -> Option<Vec<String>> {
    let list = std::env::var("NOTIVAGO_RELAY").ok()?;
    Some(list.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect())
}

/// Starts with the computer unless the user turned it off. Asked only once.
pub fn first_run(app: &AppHandle) {
    let Ok(marker) = app.path().app_data_dir().map(|d| d.join("autostart-set")) else {
        return;
    };
    if !cfg!(debug_assertions) && !marker.exists() && app.autolaunch().enable().is_ok() {
        let _ = std::fs::write(marker, "");
    }
}

#[tauri::command]
pub fn get_settings(app: AppHandle, remote: State<Remote>) -> Settings {
    Settings { autostart: app.autolaunch().is_enabled().unwrap_or(false), phone: remote.status() }
}

#[tauri::command]
pub fn set_autostart(app: AppHandle, on: bool) -> Result<(), String> {
    let launch = app.autolaunch();
    if on { launch.enable() } else { launch.disable() }.map_err(|e| e.to_string())
}

#[tauri::command]
pub fn start_pairing(remote: State<Remote>) -> Result<Code, String> {
    draw(&remote.start_pairing()?)
}

/// Without an address, the public server. Async, as it waits for the network.
#[tauri::command(async)]
pub fn set_server(remote: State<Remote>, place: Option<String>, backup: bool) -> Result<(), String> {
    remote.set_server(place.as_deref().unwrap_or(PUBLIC_SERVER), backup).map_err(|e| format!("{e:?}"))
}

#[tauri::command]
pub fn unpair(remote: State<Remote>) {
    remote.unpair();
}

fn draw(text: &str) -> Result<Code, String> {
    let code = QrCode::new(text).map_err(|e| e.to_string())?;
    let size = code.width();
    let dark = code.to_colors().into_iter().enumerate().filter(|(_, c)| *c == Color::Dark);
    Ok(Code { size, path: dark.map(|(i, _)| format!("M{} {}h1v1h-1z", i % size, i / size)).collect() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_the_code() {
        let code = draw("notivago://pair?v=1&s=abc").unwrap();
        assert!(code.size >= 21);
        assert!(code.path.starts_with("M0 0h1v1h-1z"), "corner pattern");
    }
}
