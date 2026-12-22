#![cfg_attr(test, allow(dead_code))]
mod controller;
mod lid;
mod metrics;
mod ports;
mod session;
mod tray;
mod win;

use tauri::WindowEvent;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            tray::show_panel(app);
        }))
        .setup(|app| {
            tray::create(app.handle())?;
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::Focused(false) => tray::hide_panel(window),
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                tray::hide_panel(window);
            }
            _ => {}
        })
        .run(tauri::generate_context!())
        .expect("error while running Notivago");
}
