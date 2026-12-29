//! Reads CPU, GPU, memory, disk, battery and temperatures.

use std::ops::RangeInclusive;
use std::time::Duration;

use nvml_wrapper::enum_wrappers::device::TemperatureSensor;
use serde::Serialize;
use sysinfo::System;

use crate::probe::Probe;
use crate::sys::info::{battery, load_nvml, system_disk};
use crate::sys::sensors;
use crate::sys::thermal::ThermalZone;

const GPU_TIMEOUT: Duration = Duration::from_millis(500);
const SENSORS_TIMEOUT: Duration = Duration::from_millis(200);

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
    pub disk_c: Option<f32>,
    pub battery_percent: Option<u8>,
    pub battery_c: Option<f32>,
    pub on_ac: bool,
}

pub struct Collector {
    system: Option<System>,
    /// Usage and temperature. The driver may hang, so it is asked elsewhere.
    gpu: Probe<(Option<u32>, Option<f32>)>,
    /// Disk and battery temperatures, asked elsewhere for the same reason.
    sensors: Probe<(Option<f32>, Option<f32>)>,
    battery_filter: ZoneFilter,
    zone: Option<ThermalZone>,
    zone_filter: ZoneFilter,
    cpu_ready: bool,
}

impl Collector {
    pub fn new() -> Self {
        Self {
            system: System::new().ok(),
            gpu: Probe::new(|| {
                let nvml = load_nvml();
                move || {
                    let gpu = nvml.as_ref().and_then(|n| n.device_by_index(0).ok());
                    (
                        gpu.as_ref().and_then(|g| g.utilization_rates().ok()).map(|u| u.gpu),
                        gpu.and_then(|g| g.temperature(TemperatureSensor::Gpu).ok()).map(|c| c as f32),
                    )
                }
            }),
            sensors: Probe::new(|| || (sensors::disk_c(), sensors::battery_c())),
            battery_filter: ZoneFilter::new(),
            zone: ThermalZone::open(),
            zone_filter: ZoneFilter::new(),
            cpu_ready: false,
        }
    }

    /// `watched` is false when nobody needs the GPU, disk and battery sensors:
    /// asking wakes the GPU up.
    pub fn read(&mut self, watched: bool) -> Metrics {
        if let Some(system) = &mut self.system {
            system.refresh_cpu_usage();
            system.refresh_memory();
        }
        let system = self.system.as_ref();
        // CPU use is a difference between two reads, so the first one is void.
        let cpu_percent = system.filter(|_| self.cpu_ready).map(System::global_cpu_usage);
        self.cpu_ready = true;

        let gpu = if watched { self.gpu.read(GPU_TIMEOUT) } else { None };
        let (gpu_percent, gpu_c) = gpu.unwrap_or_default();
        let sensors = if watched { self.sensors.read(SENSORS_TIMEOUT) } else { None };
        let (disk_c, battery_c) = sensors.unwrap_or_default();
        let zone = self.zone.as_ref().and_then(ThermalZone::hottest_c);
        let disk = system_disk();
        let (battery_percent, on_ac) = battery();
        Metrics {
            cpu_percent,
            zone_c: self.zone_filter.accept(zone),
            gpu_percent,
            gpu_c,
            ram_used: system.map(System::used_memory),
            ram_total: system.map(System::total_memory),
            disk_used: disk.map(|(used, _)| used),
            disk_total: disk.map(|(_, total)| total),
            disk_c: disk_c.filter(|c| POSSIBLE_C.contains(c)),
            battery_percent,
            battery_c: self.battery_filter.accept(battery_c),
            on_ac,
        }
    }
}

const POSSIBLE_C: RangeInclusive<f32> = 1.0..=125.0;

/// Many laptops expose a thermal zone that never changes, and some batteries
/// always say the same. A sensor is trusted only after it has moved.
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
        let value = raw.filter(|c| POSSIBLE_C.contains(c))?;
        let first = *self.first.get_or_insert(value);
        self.varied |= (value - first).abs() >= 0.5;
        self.varied.then_some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_this_machine_without_blocking() {
        let start = std::time::Instant::now();
        let mut collector = Collector::new();
        let mut last = Metrics::default();
        for _ in 0..4 {
            last = collector.read(true);
            std::thread::sleep(Duration::from_millis(300));
        }
        println!("{last:?}");
        assert!(last.cpu_percent.is_some() && last.ram_total.is_some() && last.disk_total.is_some());
        assert!(start.elapsed() < Duration::from_secs(10));
    }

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
