//! Tray icon and the small panel that opens next to it.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tauri::image::Image;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Monitor, PhysicalPosition};

const PANEL: &str = "panel";
const TRAY: &str = "main";
/// Same as in tauri.conf.json. Linux reports 0x0 until the window is shown.
const PANEL_SIZE: (f64, f64) = (380.0, 620.0);
const MARGIN: i32 = 12;

/// Eyes closed while idle, open while something is being kept awake.
const IDLE: Image = tauri::include_image!("icons/tray-idle.png");
const ACTIVE: Image = tauri::include_image!("icons/tray-active.png");

static VISIBLE: AtomicBool = AtomicBool::new(false);
/// Stays open without focus: the user is comparing it with another window.
static PINNED: AtomicBool = AtomicBool::new(false);

/// Clicking the tray icon takes focus from the panel, which hides it just
/// before the click arrives. Remembering when lets that click mean "close".
static LAST_HIDDEN: Mutex<Option<Instant>> = Mutex::new(None);

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Abrir / Open", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Sair / Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    TrayIconBuilder::with_id(TRAY)
        .icon(IDLE)
        .tooltip("Notivago")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show_panel(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_panel(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

pub fn set_active(app: &AppHandle, active: bool) {
    static SHOWN: Mutex<bool> = Mutex::new(false);
    let mut shown = SHOWN.lock().unwrap();
    if *shown != active
        && let Some(tray) = app.tray_by_id(TRAY)
        && tray.set_icon(Some(if active { ACTIVE } else { IDLE })).is_ok()
    {
        *shown = active;
    }
}

pub fn panel_visible() -> bool {
    VISIBLE.load(Ordering::Relaxed)
}

fn just_hidden() -> bool {
    LAST_HIDDEN.lock().unwrap().is_some_and(|at| at.elapsed() < Duration::from_millis(300))
}

fn toggle_panel(app: &AppHandle) {
    if !just_hidden() {
        show_panel(app);
    }
}

#[derive(Debug, PartialEq)]
enum Turn {
    Show,
    Hide,
    Nothing,
}

/// The same keys close it, but only when the user is looking at it. On Linux
/// the keys take its focus, so it may have closed already.
fn turn(visible: bool, focused: bool, just_hidden: bool) -> Turn {
    match (visible, focused) {
        (true, true) => Turn::Hide,
        (false, _) if just_hidden => Turn::Nothing,
        _ => Turn::Show,
    }
}

pub fn shortcut_pressed(app: &AppHandle) {
    let focused = app.get_webview_window(PANEL).is_some_and(|p| p.is_focused().unwrap_or(false));
    match turn(panel_visible(), focused, just_hidden()) {
        Turn::Show => show_panel(app),
        Turn::Hide => hide_panel(app),
        Turn::Nothing => {}
    }
}

/// Bottom right of the area not covered by the taskbar.
fn corner(monitor: &Monitor) -> (i32, i32) {
    let area = monitor.work_area();
    let scale = monitor.scale_factor();
    let start = |origin: i32, length: u32, panel: f64| origin + length as i32 - (panel * scale).round() as i32 - MARGIN;
    (
        start(area.position.x, area.size.width, PANEL_SIZE.0),
        start(area.position.y, area.size.height, PANEL_SIZE.1),
    )
}

pub fn show_panel(app: &AppHandle) {
    let Some(panel) = app.get_webview_window(PANEL) else {
        return;
    };
    let monitor = panel.primary_monitor().ok().flatten().or_else(|| panel.available_monitors().ok()?.pop());
    if let Some(monitor) = monitor {
        let (x, y) = corner(&monitor);
        let _ = panel.set_position(PhysicalPosition::new(x, y));
    }
    VISIBLE.store(true, Ordering::Relaxed);
    rest(app, false);
    let _ = panel.show();
    let _ = panel.set_focus();
}

pub fn pin_panel(on: bool) {
    PINNED.store(on, Ordering::Relaxed);
}

pub fn focus_lost(app: &AppHandle) {
    if !PINNED.load(Ordering::Relaxed) {
        hide_panel(app);
    }
}

pub fn hide_panel(app: &AppHandle) {
    if VISIBLE.swap(false, Ordering::Relaxed)
        && let Some(panel) = app.get_webview_window(PANEL)
    {
        *LAST_HIDDEN.lock().unwrap() = Some(Instant::now());
        let _ = panel.hide();
        crate::shortcut::stop_choosing(app);
        rest(app, true);
    }
}

/// Suspends the page while nobody sees it: no timers, no CPU, less memory.
/// Hiding the window alone does not tell the page that it is hidden.
pub fn rest(app: &AppHandle, asleep: bool) {
    let Some(panel) = app.get_webview_window(PANEL) else {
        return;
    };
    crate::sys::webview::rest(&panel, asleep);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shortcut_opens_and_closes() {
        assert_eq!(turn(false, false, false), Turn::Show);
        assert_eq!(turn(true, true, false), Turn::Hide);
        // pinned, behind the window the user is in
        assert_eq!(turn(true, false, false), Turn::Show);
        // Linux takes the focus away when the keys go down, which hides the
        // panel before we hear of them
        assert_eq!(turn(false, false, true), Turn::Nothing);
    }
}
