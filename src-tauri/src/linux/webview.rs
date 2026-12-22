use tauri::WebviewWindow;

/// WebKitGTK already throttles a hidden page.
pub fn rest(_panel: &WebviewWindow, _asleep: bool) {}
