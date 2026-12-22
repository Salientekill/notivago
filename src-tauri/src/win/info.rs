use nvml_wrapper::Nvml;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::core::HSTRING;

/// Milliseconds since boot, counting time asleep.
pub fn uptime_ms() -> u64 {
    unsafe { GetTickCount64() }
}

pub fn load_nvml() -> Option<Nvml> {
    Nvml::init().ok()
}

/// Used and total bytes.
pub fn system_disk() -> Option<(u64, u64)> {
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let (mut total, mut free) = (0, 0);
    unsafe {
        GetDiskFreeSpaceExW(&HSTRING::from(format!("{drive}\\")), None, Some(&mut total), Some(&mut free))
    }
    .ok()?;
    Some((total - free, total))
}

/// Percentage, and whether it is plugged in.
pub fn battery() -> (Option<u8>, bool) {
    let mut status = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut status) }.is_err() {
        return (None, false);
    }
    let percent = Some(status.BatteryLifePercent).filter(|p| *p <= 100);
    (percent, status.ACLineStatus == 1)
}
