use std::fs;
use std::path::{Path, PathBuf};

/// CPU sensors from hwmon; generic thermal zones only when there are none.
pub struct ThermalZone {
    inputs: Vec<PathBuf>,
}

impl ThermalZone {
    pub fn open() -> Option<Self> {
        Self::open_in(Path::new("/sys/class"))
    }

    fn open_in(class: &Path) -> Option<Self> {
        let dirs = |name: &str| fs::read_dir(class.join(name)).into_iter().flatten().flatten().map(|e| e.path());
        let label = |dir: &Path, file: &str| fs::read_to_string(dir.join(file)).unwrap_or_default().trim().to_string();
        let mut inputs: Vec<PathBuf> = dirs("hwmon")
            .filter(|d| ["coretemp", "k10temp", "zenpower", "cpu_thermal"].contains(&label(d, "name").as_str()))
            .flat_map(|d| (1..=64).map(move |i| d.join(format!("temp{i}_input"))))
            .filter(|p| p.exists())
            .collect();
        if inputs.is_empty() {
            inputs = dirs("thermal").map(|d| d.join("temp")).filter(|p| p.exists()).collect();
        }
        (!inputs.is_empty()).then_some(Self { inputs })
    }

    pub fn hottest_c(&self) -> Option<f32> {
        self.inputs
            .iter()
            .filter_map(|p| fs::read_to_string(p).ok()?.trim().parse::<f32>().ok())
            .map(|millis| millis / 1000.0)
            .reduce(f32::max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: PathBuf, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn prefers_cpu_sensors_and_takes_the_hottest() {
        let dir = tempfile::tempdir().unwrap();
        assert!(ThermalZone::open_in(dir.path()).is_none());
        write(dir.path().join("thermal/thermal_zone0/temp"), "99000\n");
        assert_eq!(ThermalZone::open_in(dir.path()).unwrap().hottest_c(), Some(99.0));
        write(dir.path().join("hwmon/hwmon0/name"), "nvme\n");
        write(dir.path().join("hwmon/hwmon0/temp1_input"), "80000\n");
        write(dir.path().join("hwmon/hwmon1/name"), "coretemp\n");
        write(dir.path().join("hwmon/hwmon1/temp1_input"), "51000\n");
        write(dir.path().join("hwmon/hwmon1/temp2_input"), "53500\n");
        assert_eq!(ThermalZone::open_in(dir.path()).unwrap().hottest_c(), Some(53.5));
    }
}
