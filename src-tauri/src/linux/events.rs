use std::time::Duration;

use zbus::blocking::Proxy;
use zbus::blocking::proxy::Builder;
use zbus::proxy::CacheProperties;

use super::power::logind;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SysEvent {
    LidClosed,
    LidOpened,
    /// Never sent: the kernel drops the inhibitors when the session ends.
    #[allow(dead_code)]
    SessionEnding,
}

/// logind does not announce lid changes, so ask it every two seconds.
pub fn spawn(handler: impl Fn(SysEvent) + Send + 'static) {
    std::thread::spawn(move || {
        let proxy = match uncached() {
            Ok(proxy) => proxy,
            Err(e) => return eprintln!("cannot watch the lid: {e}"),
        };
        let mut last = None;
        loop {
            if let Ok(closed) = proxy.get_property::<bool>("LidClosed")
                && last != Some(closed)
            {
                last = Some(closed);
                handler(if closed { SysEvent::LidClosed } else { SysEvent::LidOpened });
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

fn uncached() -> zbus::Result<Proxy<'static>> {
    let logind = logind()?;
    Builder::new(logind.connection())
        .destination("org.freedesktop.login1")?
        .path("/org/freedesktop/login1")?
        .interface("org.freedesktop.login1.Manager")?
        .cache_properties(CacheProperties::No)
        .build()
}
