//! Commands of the settings window: start with the computer, the shortcut and the phone.

use std::collections::BTreeMap;

use qrcode::{Color, QrCode};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_autostart::ManagerExt;

use crate::remote::relay::PUBLIC_SERVER;
use crate::remote::setup::{self, Action, Login};
use crate::remote::{Remote, RemoteStatus};
use crate::shortcut;

#[derive(Serialize)]
pub struct Settings {
    autostart: bool,
    shortcut: Option<shortcut::Status>,
    phone: RemoteStatus,
}

#[derive(Serialize)]
pub struct Code {
    /// Modules on each side, and the dark ones as an SVG path.
    size: usize,
    path: String,
    /// For whoever cannot scan it.
    text: String,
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
    Settings { autostart: app.autolaunch().is_enabled().unwrap_or(false), shortcut: shortcut::status(&app), phone: remote.status() }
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
    remote.set_server(place.as_deref().unwrap_or(PUBLIC_SERVER), backup).map_err(name)
}

#[tauri::command(async)]
pub fn server_identity(host: String, port: u16) -> Result<String, String> {
    setup::identity(host.trim(), port).map_err(name)
}

#[derive(Deserialize)]
pub struct ServerLogin {
    host: String,
    port: u16,
    user: String,
    password: String,
    /// A private key file on this computer, instead of the password.
    key_file: String,
}

/// Looks at, installs on or cleans the user's own server. The access token
/// stays on this side: the panel never sees it.
#[tauri::command(async)]
pub fn server_run(app: AppHandle, remote: State<Remote>, login: ServerLogin, identity: String, action: Action) -> Result<BTreeMap<String, String>, String> {
    let file = login.key_file.trim().trim_matches('"');
    let key = match file {
        "" => None,
        file => Some(std::fs::read_to_string(file).map_err(|_| "bad_key")?),
    };
    let program = if action == Action::Install { relay_program(&app).ok_or("program_missing")? } else { vec![] };
    let login = Login { host: login.host.trim().into(), port: login.port, user: login.user.trim().into(), password: Some(login.password), key };
    let mut answers = setup::run(&login, &identity, action, &program).map_err(name)?;
    if let Some(error) = answers.remove("error") {
        return Err(error);
    }
    if let Some(place) = answers.remove("connect") {
        remote.set_server(&place, false).map_err(name)?;
    }
    Ok(answers)
}

/// The relay for servers travels inside the installer of the app.
fn relay_program(app: &AppHandle) -> Option<Vec<u8>> {
    let inside = app.path().resource_dir().ok()?.join("resources/notivago-relay");
    std::fs::read(std::env::var_os("NOTIVAGO_RELAY_BIN").map_or(inside, Into::into)).ok()
}

/// "LoginRefused" becomes "login_refused", as the installer writes its own.
fn name(error: impl std::fmt::Debug) -> String {
    let mut out = String::new();
    for c in format!("{error:?}").chars() {
        if c.is_uppercase() && !out.is_empty() {
            out.push('_');
        }
        out.extend(c.to_lowercase());
    }
    out
}

#[tauri::command]
pub fn unpair(remote: State<Remote>) {
    remote.unpair();
}

fn draw(text: &str) -> Result<Code, String> {
    let code = QrCode::new(text).map_err(|e| e.to_string())?;
    let size = code.width();
    let dark = code.to_colors().into_iter().enumerate().filter(|(_, c)| *c == Color::Dark);
    Ok(Code { text: text.into(), size, path: dark.map(|(i, _)| format!("M{} {}h1v1h-1z", i % size, i / size)).collect() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_have_the_names_the_panel_knows() {
        assert_eq!(name(setup::Failure::LoginRefused), "login_refused");
        assert_eq!(name(crate::remote::relay::Trouble::WrongToken), "wrong_token");
    }

    #[test]
    fn draws_the_code() {
        let code = draw("notivago://pair?v=1&s=abc").unwrap();
        assert!(code.size >= 21);
        assert!(code.path.starts_with("M0 0h1v1h-1z"), "corner pattern");
    }
}
