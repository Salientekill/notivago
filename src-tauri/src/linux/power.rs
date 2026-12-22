use std::sync::Mutex;

use zbus::blocking::Connection;
use zbus::blocking::Proxy;
use zbus::zvariant::OwnedFd;

use crate::lid::{DO_NOTHING, HIBERNATE, PowerConfig, SHUT_DOWN, SLEEP};

pub fn logind() -> zbus::Result<Proxy<'static>> {
    Proxy::new(
        &Connection::system()?,
        "org.freedesktop.login1",
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
    )
}

/// Blocks `what` until the returned descriptor is closed, even by a crash.
fn inhibit(what: &str) -> Result<OwnedFd, String> {
    let ask = || logind()?.call("Inhibit", &(what, "Notivago", "Kept awake by the user", "block"));
    ask().map_err(|e: zbus::Error| e.to_string())
}

/// Linux needs no setting changed: while this holds an inhibitor the lid does
/// nothing. It is presented as a setting so the same rules apply everywhere.
#[derive(Default)]
pub struct SystemPower {
    held: Mutex<Option<OwnedFd>>,
}

impl SystemPower {
    pub fn new() -> Self {
        Self::default()
    }
}

fn action(name: &str) -> u32 {
    match name {
        "suspend" | "suspend-then-hibernate" | "hybrid-sleep" | "sleep" => SLEEP,
        "hibernate" => HIBERNATE,
        "poweroff" | "halt" => SHUT_DOWN,
        _ => DO_NOTHING, // ignore, lock...
    }
}

impl PowerConfig for SystemPower {
    fn active_scheme(&self) -> Result<String, String> {
        Ok("logind".into())
    }

    fn scheme_exists(&self, _: &str) -> Result<bool, String> {
        Ok(true)
    }

    fn read_lid(&self, _: &str) -> Result<(u32, u32), String> {
        if self.held.lock().unwrap().is_some() {
            return Ok((DO_NOTHING, DO_NOTHING));
        }
        let logind = logind().map_err(|e| e.to_string())?;
        let battery: String = logind.get_property("HandleLidSwitch").map_err(|e| e.to_string())?;
        // Empty means "same as on battery".
        let plugged: String = logind.get_property("HandleLidSwitchExternalPower").unwrap_or_default();
        let dc = action(&battery);
        Ok((if plugged.is_empty() { dc } else { action(&plugged) }, dc))
    }

    fn write_lid(&self, _: &str, ac: u32, dc: u32) -> Result<(), String> {
        let mut held = self.held.lock().unwrap();
        if (ac, dc) != (DO_NOTHING, DO_NOTHING) {
            *held = None;
        } else if held.is_none() {
            // "sleep" also stops desktops that handle the lid on their own.
            *held = Some(inhibit("handle-lid-switch:sleep")?);
        }
        Ok(())
    }
}

/// Keeps the system (and the screen) from idling until dropped.
pub struct AwakeLock {
    _idle: OwnedFd,
    screen: Option<(Proxy<'static>, u32)>,
}

impl AwakeLock {
    pub fn system() -> Result<Self, String> {
        Ok(Self { _idle: inhibit("idle")?, screen: None })
    }

    pub fn screen() -> Result<Self, String> {
        let ask = || -> zbus::Result<(Proxy<'static>, u32)> {
            let saver = Proxy::new(
                &Connection::session()?,
                "org.freedesktop.ScreenSaver",
                "/org/freedesktop/ScreenSaver",
                "org.freedesktop.ScreenSaver",
            )?;
            let cookie = saver.call("Inhibit", &("Notivago", "Kept awake by the user"))?;
            Ok((saver, cookie))
        };
        let screen = ask().map_err(|e| e.to_string())?;
        Ok(Self { _idle: inhibit("idle")?, screen: Some(screen) })
    }
}

impl Drop for AwakeLock {
    fn drop(&mut self) {
        if let Some((saver, cookie)) = &self.screen {
            let _: zbus::Result<()> = saver.call("UnInhibit", cookie);
        }
    }
}

/// Does what closing the lid would have done.
pub fn run_lid_action(action: u32) -> Result<(), String> {
    let method = match action {
        SLEEP => "Suspend",
        HIBERNATE => "Hibernate",
        SHUT_DOWN => "PowerOff",
        _ => return Ok(()),
    };
    let run = || -> zbus::Result<()> { logind()?.call(method, &false) };
    run().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_logind_names_to_actions() {
        assert_eq!(action("suspend"), SLEEP);
        assert_eq!(action("suspend-then-hibernate"), SLEEP);
        assert_eq!(action("hibernate"), HIBERNATE);
        assert_eq!(action("poweroff"), SHUT_DOWN);
        assert_eq!(action("ignore"), DO_NOTHING);
        assert_eq!(action("lock"), DO_NOTHING);
    }

    #[test]
    fn reads_the_lid_setting_without_changing_it() {
        match SystemPower::default().read_lid("logind") {
            Ok((ac, dc)) => assert!(ac <= SHUT_DOWN && dc <= SHUT_DOWN),
            Err(e) => eprintln!("no logind here: {e}"), // containers
        }
    }
}
