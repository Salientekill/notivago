//! Reads CPU, GPU, memory, disk, battery and temperatures.

use nvml_wrapper::Nvml;
use nvml_wrapper::enum_wrappers::device::TemperatureSensor;
use serde::Serialize;
use sysinfo::System;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::core::HSTRING;

use crate::win::thermal::ThermalZone;

/// `None` means the reading is unavailable, never zero.
#[derive(Serialize, Clone, Default, Debug)]
pub struct Metrics {
    pub cpu_percent: Option<f32>,
    pub zone_c: Option<f32>,
    pub gpu_percent: Option<u32>,
    pub gpu_c: Option<f32>,
    pub ram_used: Option<u64>,
    pub ram_total: Option<u64>,
    pub disk_used: Option<u64>,
    pub disk_total: Option<u64>,
    pub battery_percent: Option<u8>,
    pub on_ac: bool,
}

pub struct Collector {
    system: Option<System>,
    nvml: Option<Nvml>,
    zone: Option<ThermalZone>,
    zone_filter: ZoneFilter,
    cpu_ready: bool,
}

impl Collector {
    pub fn new() -> Self {
        Self {
            system: System::new().ok(),
            nvml: Nvml::init().ok(),
            zone: ThermalZone::open(),
            zone_filter: ZoneFilter::new(),
            cpu_ready: false,
        }
    }

    /// `with_gpu` is false when nobody needs it: asking wakes the GPU up.
    pub fn read(&mut self, with_gpu: bool) -> Metrics {
        if let Some(system) = &mut self.system {
            system.refresh_cpu_usage();
            system.refresh_memory();
        }
        let system = self.system.as_ref();
        // CPU use is a difference between two reads, so the first one is void.
        let cpu_percent = system.filter(|_| self.cpu_ready).map(System::global_cpu_usage);
        self.cpu_ready = true;

        let gpu = self.nvml.as_ref().filter(|_| with_gpu).and_then(|n| n.device_by_index(0).ok());
        let zone = self.zone.as_ref().and_then(ThermalZone::hottest_c);
        let disk = system_disk();
        let (battery_percent, on_ac) = battery();
        Metrics {
            cpu_percent,
            zone_c: self.zone_filter.accept(zone),
            gpu_percent: gpu.as_ref().and_then(|g| g.utilization_rates().ok()).map(|u| u.gpu),
            gpu_c: gpu.and_then(|g| g.temperature(TemperatureSensor::Gpu).ok()).map(|c| c as f32),
            ram_used: system.map(System::used_memory),
            ram_total: system.map(System::total_memory),
            disk_used: disk.map(|(used, _)| used),
            disk_total: disk.map(|(_, total)| total),
            battery_percent,
            on_ac,
        }
    }
}

fn system_disk() -> Option<(u64, u64)> {
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let (mut total, mut free) = (0, 0);
    unsafe {
        GetDiskFreeSpaceExW(&HSTRING::from(format!("{drive}\\")), None, Some(&mut total), Some(&mut free))
    }
    .ok()?;
    Some((total - free, total))
}

fn battery() -> (Option<u8>, bool) {
    let mut status = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut status) }.is_err() {
        return (None, false);
    }
    let percent = Some(status.BatteryLifePercent).filter(|p| *p <= 100);
    (percent, status.ACLineStatus == 1)
}

/// Many laptops expose a thermal zone that never changes. A sensor is trusted
/// only after it has moved at least once.
#[derive(Default)]
pub struct ZoneFilter {
    first: Option<f32>,
    varied: bool,
}

impl ZoneFilter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn accept(&mut self, raw: Option<f32>) -> Option<f32> {
        let value = raw.filter(|c| (1.0..=125.0).contains(c))?;
        let first = *self.first.get_or_insert(value);
        self.varied |= (value - first).abs() >= 0.5;
        self.varied.then_some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fixed_sensor_is_never_trusted() {
        let mut f = ZoneFilter::new();
        for _ in 0..3 {
            assert_eq!(f.accept(Some(50.0)), None);
        }
    }

    #[test]
    fn a_sensor_is_trusted_after_it_moves() {
        let mut f = ZoneFilter::new();
        assert_eq!(f.accept(Some(50.0)), None);
        assert_eq!(f.accept(Some(51.0)), Some(51.0));
        assert_eq!(f.accept(Some(50.0)), Some(50.0));
    }

    #[test]
    fn impossible_values_are_ignored() {
        let mut f = ZoneFilter::new();
        assert_eq!(f.accept(Some(50.0)), None);
        for bad in [0.0, -273.0, 126.0, f32::NAN] {
            assert_eq!(f.accept(Some(bad)), None);
        }
        assert_eq!(f.accept(None), None);
        assert_eq!(f.accept(Some(50.0)), None);
    }
}
