//! Decides when the phone is told something, before the protection acts.

use std::collections::HashMap;

use serde::Serialize;

use crate::session::{Heat, Readings};

pub const CPU_WARN_C: f32 = 88.0;
pub const GPU_WARN_C: f32 = 80.0;
const WARN_SECONDS: u64 = 60;
pub const BATTERY_WARN_PERCENT: u8 = 30;
const REPEAT_SECONDS: u64 = 15 * 60;

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Alert {
    Hot,
    OnBattery,
    LowBattery,
}

pub struct Situation {
    pub readings: Readings,
    /// Some mode is on: the laptop was left working on its own.
    pub active: bool,
    pub lid_closed: bool,
}

#[derive(Default)]
pub struct Watch {
    cpu: Heat,
    gpu: Heat,
    was_on_ac: Option<bool>,
    battery_told: bool,
    sent: HashMap<Alert, u64>,
}

impl Watch {
    pub fn check(&mut self, now: u64, s: &Situation) -> Vec<Alert> {
        let r = &s.readings;
        let unplugged = self.was_on_ac.replace(r.on_ac) == Some(true) && !r.on_ac;
        if !s.active {
            (self.cpu, self.gpu) = Default::default();
            return vec![];
        }
        let mut news = vec![];
        let cpu = self.cpu.too_long(now, r.zone_c, CPU_WARN_C, WARN_SECONDS);
        let gpu = self.gpu.too_long(now, r.gpu_c, GPU_WARN_C, WARN_SECONDS);
        if cpu || gpu {
            news.push(Alert::Hot);
        }
        if unplugged && s.lid_closed {
            news.push(Alert::OnBattery);
        }
        let low = !r.on_ac && r.battery_percent.is_some_and(|p| p <= BATTERY_WARN_PERCENT);
        if low && !self.battery_told {
            news.push(Alert::LowBattery);
        }
        self.battery_told = low;
        news.retain(|alert| self.may_send(now, *alert));
        news
    }

    fn may_send(&mut self, now: u64, alert: Alert) -> bool {
        let recent = self.sent.get(&alert).is_some_and(|at| now.saturating_sub(*at) < REPEAT_SECONDS);
        if !recent {
            self.sent.insert(alert, now);
        }
        !recent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(cpu: f32, gpu: f32, battery: u8, on_ac: bool) -> Situation {
        let readings = Readings { battery_percent: Some(battery), on_ac, gpu_c: Some(gpu), zone_c: Some(cpu) };
        Situation { readings, active: true, lid_closed: true }
    }

    #[test]
    fn warns_after_a_minute_of_heat() {
        for hot in [at(88.0, 50.0, 90, true), at(50.0, 80.0, 90, true)] {
            let mut w = Watch::default();
            assert_eq!(w.check(0, &hot), []);
            assert_eq!(w.check(59, &hot), []);
            assert_eq!(w.check(60, &hot), [Alert::Hot]);
        }
        let mut w = Watch::default();
        w.check(0, &at(87.9, 79.9, 90, true));
        assert_eq!(w.check(600, &at(87.9, 79.9, 90, true)), []);
    }

    #[test]
    fn repeats_the_same_warning_only_after_fifteen_minutes() {
        let mut w = Watch::default();
        let hot = at(90.0, 50.0, 90, true);
        w.check(0, &hot);
        assert_eq!(w.check(60, &hot), [Alert::Hot]);
        assert_eq!(w.check(60 + 899, &hot), []);
        assert_eq!(w.check(60 + 900, &hot), [Alert::Hot]);
    }

    #[test]
    fn tells_when_it_was_unplugged_with_the_lid_closed() {
        let mut w = Watch::default();
        assert_eq!(w.check(0, &at(50.0, 50.0, 90, true)), []);
        assert_eq!(w.check(2, &at(50.0, 50.0, 90, false)), [Alert::OnBattery]);
        assert_eq!(w.check(4, &at(50.0, 50.0, 90, false)), []);
        let mut open = Watch::default();
        open.check(0, &at(50.0, 50.0, 90, true));
        assert_eq!(open.check(2, &Situation { lid_closed: false, ..at(50.0, 50.0, 90, false) }), []);
    }

    #[test]
    fn already_on_battery_is_not_news() {
        assert_eq!(Watch::default().check(0, &at(50.0, 50.0, 90, false)), []);
    }

    #[test]
    fn low_battery_is_told_once_until_recharged() {
        let mut w = Watch::default();
        assert_eq!(w.check(0, &at(50.0, 50.0, 31, false)), []);
        assert_eq!(w.check(10, &at(50.0, 50.0, 30, false)), [Alert::LowBattery]);
        assert_eq!(w.check(5000, &at(50.0, 50.0, 25, false)), []);
        w.check(6000, &at(50.0, 50.0, 26, true));
        assert_eq!(w.check(9000, &at(50.0, 50.0, 29, false)), [Alert::OnBattery, Alert::LowBattery]);
    }

    #[test]
    fn says_nothing_while_no_mode_is_on() {
        let mut w = Watch::default();
        let off = |on_ac| Situation { active: false, ..at(99.0, 99.0, 10, on_ac) };
        w.check(0, &off(true));
        assert_eq!(w.check(100, &off(false)), []);
    }
}
