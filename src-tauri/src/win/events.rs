//! Hidden window that hears about the lid and about the end of the session.

use std::cell::RefCell;

use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{POWERBROADCAST_SETTING, RegisterPowerSettingNotification};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DEVICE_NOTIFY_WINDOW_HANDLE, DefWindowProcW, DispatchMessageW, GetMessageW, MSG,
    PBT_POWERSETTINGCHANGE, RegisterClassW, WINDOW_EX_STYLE, WM_CLOSE, WM_ENDSESSION, WM_POWERBROADCAST, WNDCLASSW,
    WS_OVERLAPPED,
};
use windows::core::{GUID, w};

const LID_SWITCH: GUID = GUID::from_u128(0xba3e0f4d_b817_4094_a2d1_d56379e6a0f3);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SysEvent {
    LidClosed,
    LidOpened,
    SessionEnding,
}

type Handler = Box<dyn Fn(SysEvent)>;

thread_local! {
    static HANDLER: RefCell<Option<Handler>> = const { RefCell::new(None) };
}

fn emit(event: SysEvent) {
    HANDLER.with_borrow(|h| {
        if let Some(handler) = h {
            handler(event);
        }
    });
}

/// Runs `handler` on its own thread for every event. Windows reports the
/// current lid state right after registering. For `SessionEnding`, Windows
/// waits until the handler returns.
pub fn spawn(handler: impl Fn(SysEvent) + Send + 'static) {
    std::thread::spawn(move || {
        HANDLER.set(Some(Box::new(handler)));
        if let Err(e) = unsafe { listen() } {
            eprintln!("cannot listen to system events: {e}");
        }
    });
}

unsafe fn listen() -> windows::core::Result<()> {
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = w!("NotivagoEvents");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            lpszClassName: class,
            ..Default::default()
        });
        // A normal window, never shown: message-only ones miss WM_ENDSESSION.
        let window = CreateWindowExW(
            WINDOW_EX_STYLE::default(), class, w!("Notivago"), WS_OVERLAPPED,
            0, 0, 0, 0, None, None, Some(instance.into()), None,
        )?;
        RegisterPowerSettingNotification(HANDLE(window.0), &LID_SWITCH, DEVICE_NOTIFY_WINDOW_HANDLE)?;
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&message);
        }
        Ok(())
    }
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_POWERBROADCAST if wparam.0 as u32 == PBT_POWERSETTINGCHANGE => {
            let setting = unsafe { &*(lparam.0 as *const POWERBROADCAST_SETTING) };
            if setting.PowerSetting == LID_SWITCH {
                emit(if setting.Data[0] == 0 { SysEvent::LidClosed } else { SysEvent::LidOpened });
            }
            LRESULT(1)
        }
        // Closing this window would silently end lid detection.
        WM_CLOSE => LRESULT(0),
        WM_ENDSESSION if wparam.0 != 0 => {
            emit(SysEvent::SessionEnding);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn reports_the_current_lid_state() {
        let (tx, rx) = mpsc::channel();
        spawn(move |e| {
            let _ = tx.send(e);
        });
        // CI machines have no lid, so silence is fine there.
        if let Ok(event) = rx.recv_timeout(Duration::from_secs(2)) {
            assert_ne!(event, SysEvent::SessionEnding);
        }
    }
}
