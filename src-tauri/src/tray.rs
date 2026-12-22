//! Tray icon and the small panel that opens next to it.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tauri::image::Image;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, PhysicalPosition};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_3;
use windows::core::Interface;

const PANEL: &str = "panel";
const TRAY: &str = "main";
const MARGIN: i32 = 12;

/// Eyes closed while idle, open while something is being kept awake.
const IDLE: Image = tauri::include_image!("icons/tray-idle.png");
const ACTIVE: Image = tauri::include_image!("icons/tray-active.png");

static VISIBLE: AtomicBool = AtomicBool::new(false);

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

fn toggle_panel(app: &AppHandle) {
    let just_hidden = LAST_HIDDEN
        .lock()
        .unwrap()
        .is_some_and(|at| at.elapsed() < Duration::from_millis(300));
    if !just_hidden {
        show_panel(app);
    }
}

pub fn show_panel(app: &AppHandle) {
    let Some(panel) = app.get_webview_window(PANEL) else {
        return;
    };
    if let (Ok(Some(monitor)), Ok(size)) = (panel.primary_monitor(), panel.outer_size()) {
        let area = monitor.work_area();
        let x = area.position.x + area.size.width as i32 - size.width as i32 - MARGIN;
        let y = area.position.y + area.size.height as i32 - size.height as i32 - MARGIN;
        let _ = panel.set_position(PhysicalPosition::new(x, y));
    }
    VISIBLE.store(true, Ordering::Relaxed);
    rest(app, false);
    let _ = panel.show();
    let _ = panel.set_focus();
}

pub fn hide_panel(app: &AppHandle) {
    if VISIBLE.swap(false, Ordering::Relaxed)
        && let Some(panel) = app.get_webview_window(PANEL)
    {
        *LAST_HIDDEN.lock().unwrap() = Some(Instant::now());
        let _ = panel.hide();
        rest(app, true);
    }
}

/// Suspends the page while nobody sees it: no timers, no CPU, less memory.
/// Hiding the window alone does not tell the page that it is hidden.
pub fn rest(app: &AppHandle, asleep: bool) {
    let Some(panel) = app.get_webview_window(PANEL) else {
        return;
    };
    let _ = panel.with_webview(move |webview| unsafe {
        let controller = webview.controller();
        let core = controller.CoreWebView2().and_then(|c| c.cast::<ICoreWebView2_3>());
        if asleep {
            let _ = controller.SetIsVisible(false);
            if let Ok(core) = core {
                let _ = core.TrySuspend(None);
            }
        } else {
            if let Ok(core) = core {
                let _ = core.Resume();
            }
            let _ = controller.SetIsVisible(true);
        }
    });
}
