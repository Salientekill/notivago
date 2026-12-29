//! Disk and battery temperatures.

use std::fs;
use std::path::Path;

fn number(file: &Path) -> Option<f32> {
    fs::read_to_string(file).ok()?.trim().parse().ok()
}

/// The hottest disk.
pub fn disk_c() -> Option<f32> {
    disk_in(Path::new("/sys/class/hwmon"))
}

fn disk_in(root: &Path) -> Option<f32> {
    let sensors = fs::read_dir(root).into_iter().flatten().flatten().map(|e| e.path());
    sensors
        .filter(|d| fs::read_to_string(d.join("name")).is_ok_and(|n| ["nvme", "drivetemp"].contains(&n.trim())))
        .filter_map(|d| number(&d.join("temp1_input")))
        .map(|thousandths| thousandths / 1000.0)
        .reduce(f32::max)
}

/// Many batteries do not tell.
pub fn battery_c() -> Option<f32> {
    battery_in(Path::new("/sys/class/power_supply"))
}

fn battery_in(root: &Path) -> Option<f32> {
    let supplies = fs::read_dir(root).into_iter().flatten().flatten().map(|e| e.path());
    let says = |dir: &Path, file: &str, text: &str| fs::read_to_string(dir.join(file)).is_ok_and(|t| t.trim() == text);
    supplies
        // Mice and phones report batteries too, with the scope "Device".
        .filter(|d| says(d, "type", "Battery") && !says(d, "scope", "Device"))
        .filter_map(|d| number(&d.join("temp")))
        .map(|tenths| tenths / 10.0)
        .reduce(f32::max)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(root: &Path, name: &str, files: &[(&str, &str)]) {
        fs::create_dir(root.join(name)).unwrap();
        for (file, text) in files {
            fs::write(root.join(name).join(file), format!("{text}\n")).unwrap();
        }
    }

    #[test]
    fn takes_the_hottest_disk_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        device(dir.path(), "hwmon0", &[("name", "coretemp"), ("temp1_input", "91000")]);
        assert_eq!(disk_in(dir.path()), None);
        device(dir.path(), "hwmon1", &[("name", "nvme"), ("temp1_input", "38850"), ("temp2_input", "61000")]);
        device(dir.path(), "hwmon2", &[("name", "drivetemp"), ("temp1_input", "35000")]);
        assert_eq!(disk_in(dir.path()), Some(38.85));
    }

    #[test]
    fn takes_the_laptop_battery_and_not_the_mouse() {
        let dir = tempfile::tempdir().unwrap();
        device(dir.path(), "hidpp0", &[("type", "Battery"), ("scope", "Device"), ("temp", "450")]);
        device(dir.path(), "BAT0", &[("type", "Battery"), ("capacity", "84")]);
        assert_eq!(battery_in(dir.path()), None);
        device(dir.path(), "BAT1", &[("type", "Battery"), ("temp", "312")]);
        assert_eq!(battery_in(dir.path()), Some(31.2));
    }
}
