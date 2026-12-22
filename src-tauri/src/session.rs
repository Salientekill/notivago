//! Time limits and safety rules. Pure logic: the clock (in seconds) and the
//! sensor readings always come in as parameters.

use serde::{Deserialize, Serialize};

pub const LOW_BATTERY_PERCENT: u8 = 20;
pub const GPU_LIMIT_C: f32 = 85.0;
pub const ZONE_LIMIT_C: f32 = 95.0;
pub const HEAT_SECONDS: u64 = 30;
/// How long a sensor may fail before its heat count starts over.
const SENSOR_GAP_SECONDS: u64 = 10;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum KeepFor {
    OneHour,
    TwoHours,
    UntilOff,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Timer {
    pub deadline: Option<u64>,
}

impl Timer {
    pub fn start(now: u64, keep: KeepFor) -> Self {
        let seconds = match keep {
            KeepFor::OneHour => Some(3600),
            KeepFor::TwoHours => Some(7200),
            KeepFor::UntilOff => None,
        };
        Self { deadline: seconds.map(|s| now + s) }
    }

    pub fn expired(&self, now: u64) -> bool {
        self.deadline.is_some_and(|d| now >= d)
    }

    pub fn remaining(&self, now: u64) -> Option<u64> {
        self.deadline.map(|d| d.saturating_sub(now))
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Readings {
    pub battery_percent: Option<u8>,
    pub on_ac: bool,
    pub gpu_c: Option<f32>,
    pub zone_c: Option<f32>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum StopReason {
    Expired,
    LowBattery,
    Overheat,
}

/// Since when, and until when, one sensor has been over its limit.
#[derive(Default)]
pub struct Heat {
    span: Option<(u64, u64)>,
}

impl Heat {
    pub fn too_long(&mut self, now: u64, reading: Option<f32>, limit: f32, seconds: u64) -> bool {
        let hot = reading.is_some_and(|c| c >= limit);
        self.span = match self.span {
            _ if hot => Some((self.span.map_or(now, |(since, _)| since), now)),
            // Silence says nothing about the temperature: wait a little.
            Some((_, last)) if reading.is_none() && now.saturating_sub(last) <= SENSOR_GAP_SECONDS => self.span,
            _ => None,
        };
        hot && self.span.is_some_and(|(since, _)| now.saturating_sub(since) >= seconds)
    }
}

#[derive(Default)]
pub struct Guard {
    gpu: Heat,
    zone: Heat,
}

impl Guard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn check(&mut self, now: u64, r: &Readings) -> Option<StopReason> {
        let gpu = self.gpu.too_long(now, r.gpu_c, GPU_LIMIT_C, HEAT_SECONDS);
        let zone = self.zone.too_long(now, r.zone_c, ZONE_LIMIT_C, HEAT_SECONDS);
        if gpu || zone {
            return Some(StopReason::Overheat);
        }
        if !r.on_ac && r.battery_percent.is_some_and(|p| p <= LOW_BATTERY_PERCENT) {
            return Some(StopReason::LowBattery);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn battery(percent: Option<u8>, on_ac: bool) -> Readings {
        Readings { battery_percent: percent, on_ac, ..Default::default() }
    }

    fn heat(gpu_c: Option<f32>, zone_c: Option<f32>) -> Readings {
        Readings { on_ac: true, gpu_c, zone_c, ..Default::default() }
    }

    #[test]
    fn timer_expires_exactly_at_the_deadline() {
        let hour = Timer::start(100, KeepFor::OneHour);
        assert!(!hour.expired(3699));
        assert!(hour.expired(3700));
        let two = Timer::start(100, KeepFor::TwoHours);
        assert!(!two.expired(7299));
        assert!(two.expired(7300));
    }

    #[test]
    fn until_off_never_expires() {
        let timer = Timer::start(0, KeepFor::UntilOff);
        assert!(!timer.expired(u64::MAX));
        assert_eq!(timer.remaining(5), None);
    }

    #[test]
    fn remaining_counts_down_and_stops_at_zero() {
        let timer = Timer::start(100, KeepFor::OneHour);
        assert_eq!(timer.remaining(160), Some(3540));
        assert_eq!(timer.remaining(9999), Some(0));
    }

    #[test]
    fn low_battery_stops_only_when_unplugged() {
        let check = |r| Guard::new().check(0, &r);
        assert_eq!(check(battery(Some(20), false)), Some(StopReason::LowBattery));
        assert_eq!(check(battery(Some(21), false)), None);
        assert_eq!(check(battery(Some(5), true)), None);
        assert_eq!(check(battery(None, false)), None);
    }

    #[test]
    fn gpu_heat_must_last_thirty_seconds() {
        let mut guard = Guard::new();
        let hot = heat(Some(85.0), None);
        assert_eq!(guard.check(0, &hot), None);
        assert_eq!(guard.check(29, &hot), None);
        assert_eq!(guard.check(30, &hot), Some(StopReason::Overheat));
    }

    #[test]
    fn cooling_down_restarts_the_count() {
        let mut guard = Guard::new();
        let hot = heat(Some(85.0), None);
        assert_eq!(guard.check(0, &hot), None);
        assert_eq!(guard.check(15, &heat(Some(84.0), None)), None);
        assert_eq!(guard.check(20, &hot), None);
        assert_eq!(guard.check(49, &hot), None);
        assert_eq!(guard.check(50, &hot), Some(StopReason::Overheat));
    }

    #[test]
    fn thermal_zone_has_its_own_limit() {
        let mut guard = Guard::new();
        guard.check(0, &heat(None, Some(94.9)));
        assert_eq!(guard.check(60, &heat(None, Some(94.9))), None);
        guard.check(100, &heat(None, Some(95.0)));
        assert_eq!(guard.check(130, &heat(None, Some(95.0))), Some(StopReason::Overheat));
    }

    #[test]
    fn a_short_sensor_failure_keeps_the_count() {
        let mut guard = Guard::new();
        let hot = heat(Some(90.0), Some(60.0));
        assert_eq!(guard.check(0, &hot), None);
        assert_eq!(guard.check(18, &hot), None);
        assert_eq!(guard.check(26, &heat(None, Some(60.0))), None);
        assert_eq!(guard.check(30, &hot), Some(StopReason::Overheat));
    }

    #[test]
    fn a_long_sensor_failure_restarts_the_count() {
        let mut guard = Guard::new();
        let hot = heat(Some(90.0), None);
        assert_eq!(guard.check(0, &hot), None);
        assert_eq!(guard.check(11, &heat(None, None)), None);
        assert_eq!(guard.check(30, &hot), None);
        assert_eq!(guard.check(60, &hot), Some(StopReason::Overheat));
    }

    #[test]
    fn missing_sensors_never_trigger_heat() {
        let mut guard = Guard::new();
        guard.check(0, &heat(None, None));
        assert_eq!(guard.check(1000, &heat(None, None)), None);
    }
}
