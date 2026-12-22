mod controller;
mod lid;
mod metrics;
mod ports;
mod probe;
mod processes;
mod remote;
mod session;
mod tray;

#[cfg(windows)]
#[path = "win/mod.rs"]
mod sys;
#[cfg(target_os = "linux")]
#[path = "linux/mod.rs"]
mod sys;

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::Serialize;
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Manager, RunEvent, State, WindowEvent};

use controller::{Controller, Keep, Notice, Platform};
use lid::LidManager;
use metrics::{Collector, Metrics};
use ports::PortEntry;
use session::{KeepFor, Readings};
use sys::events::{self, SysEvent};
use sys::power::{AwakeLock, SystemPower, run_lid_action};

struct SystemPlatform;

impl Platform for SystemPlatform {
    type Lock = AwakeLock;
    fn screen_lock(&self) -> Result<AwakeLock, String> {
        AwakeLock::screen()
    }
    fn system_lock(&self) -> Result<AwakeLock, String> {
        AwakeLock::system()
    }
}

struct App {
    controller: Mutex<Controller<SystemPower, SystemPlatform>>,
    metrics: Mutex<Metrics>,
    wake: Mutex<Sender<()>>,
}

impl App {
    /// A panic elsewhere must not stop us from restoring the lid setting.
    fn controller(&self) -> MutexGuard<'_, Controller<SystemPower, SystemPlatform>> {
        self.controller.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn metrics(&self) -> MutexGuard<'_, Metrics> {
        self.metrics.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs the next cycle now instead of waiting for the interval.
    fn wake(&self) {
        let _ = self.wake.lock().unwrap_or_else(PoisonError::into_inner).send(());
    }
}

#[derive(Serialize)]
struct AppState {
    metrics: Metrics,
    screen: Keep,
    lid: Keep,
    heat_guard: bool,
    lid_known: bool,
    notice: Option<Notice>,
}

/// Seconds since boot, counting time asleep.
fn now() -> u64 {
    sys::info::uptime_ms() * clock_speed() / 1000
}

/// Development builds can run the clock faster to try the time limits out.
#[cfg(debug_assertions)]
fn clock_speed() -> u64 {
    std::env::var("NOTIVAGO_CLOCK_SPEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1)
}

#[cfg(not(debug_assertions))]
fn clock_speed() -> u64 {
    1
}

fn readings(m: &Metrics) -> Readings {
    Readings { battery_percent: m.battery_percent, on_ac: m.on_ac, gpu_c: m.gpu_c, zone_c: m.zone_c }
}

#[tauri::command]
fn get_state(app: State<App>) -> AppState {
    let metrics = app.metrics().clone();
    let controller = app.controller();
    AppState {
        heat_guard: metrics.gpu_c.is_some() || metrics.zone_c.is_some(),
        metrics,
        screen: controller.screen_state(now()),
        lid: controller.lid_state(now()),
        lid_known: controller.lid_known(),
        notice: controller.notice,
    }
}

#[tauri::command]
fn set_screen(app: State<App>, keep: Option<KeepFor>) -> Result<(), String> {
    let result = app.controller().set_screen(now(), keep);
    app.wake();
    result
}

#[tauri::command]
fn set_lid(app: State<App>, keep: Option<KeepFor>) -> Result<(), String> {
    let readings = readings(&app.metrics());
    let result = app.controller().set_lid(now(), keep, &readings);
    app.wake();
    result
}

#[tauri::command]
fn dismiss_notice(app: State<App>) {
    app.controller().dismiss_notice();
}

#[tauri::command]
fn hide_panel(app: AppHandle) {
    tray::hide_panel(&app);
}

#[tauri::command]
fn list_ports() -> Result<Vec<PortEntry>, String> {
    ports::list_ports()
}

#[tauri::command]
fn kill_process(pid: u32, start_time: u64) -> Result<(), String> {
    ports::kill(pid, start_time)
}

/// Applies the rules even while the panel is closed.
fn run_cycles(handle: AppHandle, wake: Receiver<()>) {
    let mut collector = Collector::new();
    loop {
        let app = handle.state::<App>();
        let visible = tray::panel_visible();
        let lid_on = app.controller().lid_state(now()).on;
        let metrics = collector.read(visible || lid_on);
        let readings = readings(&metrics);
        *app.metrics() = metrics;

        let (action, active, lid_on) = {
            let mut controller = app.controller();
            let action = controller.tick(now(), &readings);
            let lid_on = controller.lid_state(now()).on;
            (action, lid_on || controller.screen_state(now()).on, lid_on)
        };
        tray::set_active(&handle, active);
        if let Some(action) = action {
            let result = run_lid_action(action); // returns after waking up
            if let Err(e) = &result {
                eprintln!("lid action {action} failed: {e}");
            }
            app.controller().action_result(result.is_ok());
        }
        let seconds = if visible || lid_on { 2 } else { 10 };
        let _ = wake.recv_timeout(Duration::from_secs(seconds));
    }
}

pub fn run() {
    tauri::Builder::default()
        // First on purpose: a second copy must leave before touching anything.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| tray::show_panel(app)))
        .invoke_handler(tauri::generate_handler![
            get_state,
            set_screen,
            set_lid,
            dismiss_notice,
            hide_panel,
            list_ports,
            kill_process
        ])
        .setup(|app| {
            let backup = app.path().app_data_dir()?.join("lid-backup.json");
            let (wake, wakes) = channel();
            app.manage(App {
                controller: Mutex::new(Controller::new(LidManager::new(SystemPower::new(), backup), SystemPlatform)),
                metrics: Mutex::default(),
                wake: Mutex::new(wake),
            });
            tray::create(app.handle())?;
            if app.state::<App>().controller().notice.is_some() {
                tray::show_panel(app.handle()); // the user must see it
            }

            let handle = app.handle().clone();
            events::spawn(move |event| {
                let app = handle.state::<App>();
                match event {
                    SysEvent::LidClosed => app.controller().set_lid_closed(true),
                    SysEvent::LidOpened => app.controller().set_lid_closed(false),
                    SysEvent::SessionEnding => app.controller().shutdown(),
                }
            });
            let handle = app.handle().clone();
            std::thread::spawn(move || run_cycles(handle, wakes));
            Ok(())
        })
        .on_page_load(|webview, payload| {
            if payload.event() == PageLoadEvent::Finished && !tray::panel_visible() {
                tray::rest(webview.app_handle(), true);
            }
        })
        .on_window_event(|window, event| match event {
            WindowEvent::Focused(false) => tray::hide_panel(window.app_handle()),
            WindowEvent::Focused(true) => window.state::<App>().wake(),
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                tray::hide_panel(window.app_handle());
            }
            _ => {}
        })
        .build(tauri::generate_context!())
        .expect("error while starting Notivago")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                app.state::<App>().controller().shutdown();
            }
        });
}
