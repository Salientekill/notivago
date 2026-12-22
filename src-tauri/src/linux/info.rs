use std::fs;
use std::path::Path;

use nvml_wrapper::Nvml;

/// Milliseconds since boot, counting time asleep.
pub fn uptime_ms() -> u64 {
    let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut time) };
    time.tv_sec as u64 * 1000 + time.tv_nsec as u64 / 1_000_000
}

/// Only development packages install the name without the version.
pub fn load_nvml() -> Option<Nvml> {
    Nvml::init().or_else(|_| Nvml::builder().lib_path("libnvidia-ml.so.1".as_ref()).init()).ok()
}

/// Used and total bytes.
pub fn system_disk() -> Option<(u64, u64)> {
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c"/".as_ptr(), &mut stat) } != 0 {
        return None;
    }
    let unit = stat.f_frsize as u64;
    let total = stat.f_blocks as u64 * unit;
    Some((total - stat.f_bfree as u64 * unit, total))
}

/// Percentage, and whether it is plugged in.
pub fn battery() -> (Option<u8>, bool) {
    battery_in(Path::new("/sys/class/power_supply"))
}

fn battery_in(root: &Path) -> (Option<u8>, bool) {
    let (mut percent, mut discharging) = (None, false);
    for supply in fs::read_dir(root).into_iter().flatten().flatten() {
        let read = |name| fs::read_to_string(supply.path().join(name)).unwrap_or_default().trim().to_string();
        // Mice and phones report batteries too, with the scope "Device".
        if read("type") == "Battery" && read("scope") != "Device" {
            percent = percent.or(read("capacity").parse().ok());
            discharging |= read("status") == "Discharging";
        }
    }
    (percent, !discharging)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn supply(root: &Path, name: &str, files: &[(&str, &str)]) {
        let dir = root.join(name);
        fs::create_dir(&dir).unwrap();
        for (file, text) in files {
            fs::write(dir.join(file), format!("{text}\n")).unwrap();
        }
    }

    #[test]
    fn reads_the_laptop_battery_and_ignores_devices() {
        let dir = tempfile::tempdir().unwrap();
        supply(dir.path(), "AC", &[("type", "Mains"), ("online", "0")]);
        supply(dir.path(), "hidpp0", &[("type", "Battery"), ("scope", "Device"), ("capacity", "5"), ("status", "Discharging")]);
        assert_eq!(battery_in(dir.path()), (None, true));
        supply(dir.path(), "BAT0", &[("type", "Battery"), ("capacity", "47"), ("status", "Discharging")]);
        assert_eq!(battery_in(dir.path()), (Some(47), false));
    }

    #[test]
    fn reads_disk_and_clock() {
        let (used, total) = system_disk().unwrap();
        assert!(used <= total && total > 0);
        assert!(uptime_ms() > 0);
    }
}
