//! Joins the timers, the safety rules and the lid backup. Knows nothing about
//! Tauri; `tick` returns the lid action the caller must run, if any.

use serde::Serialize;

use crate::lid::{DO_NOTHING, HIBERNATE, LidManager, PowerConfig, SHUT_DOWN, SLEEP};
use crate::session::{Guard, KeepFor, Readings, StopReason, Timer};

/// Cycles are at most 10 seconds apart; a longer gap means the laptop slept.
const SLEPT_SECONDS: u64 = 30;
/// Time for Windows or Linux to tell that the lid was opened after waking up.
const SETTLE_SECONDS: u64 = 10;

/// Holds the screen or the system awake while the returned lock is alive.
pub trait Platform {
    type Lock;
    fn screen_lock(&self) -> Result<Self::Lock, String>;
    fn system_lock(&self) -> Result<Self::Lock, String>;
}

#[derive(Serialize, Clone, Copy, PartialEq, Debug)]
pub struct Keep {
    pub on: bool,
    pub remaining: Option<u64>,
}

#[derive(Serialize, Clone, Copy, PartialEq, Debug)]
pub enum Notice {
    StoppedLowBattery,
    StoppedOverheat,
    TimeUp,
    RestoredAfterCrash,
    BackupCorrupt,
    RestoreFailed,
    SuspendFailed,
}

/// A lid action that still has to work. The laptop is closed and maybe hot, so
/// it keeps trying, one step per cycle, starting over after the last one.
struct Pending {
    steps: Vec<u32>,
    next: usize,
}

impl Pending {
    fn new(action: u32, urgent: bool) -> Self {
        let mut steps = match action {
            SLEEP => vec![SLEEP, HIBERNATE],
            HIBERNATE => vec![HIBERNATE, SLEEP],
            other => vec![other],
        };
        if urgent && !steps.contains(&SHUT_DOWN) {
            steps.push(SHUT_DOWN);
        }
        Self { steps, next: 0 }
    }

    fn step(&mut self) -> u32 {
        let action = self.steps[self.next % self.steps.len()];
        self.next += 1;
        action
    }
}

pub struct Controller<P: PowerConfig, F: Platform> {
    lid: LidManager<P>,
    platform: F,
    screen: Option<(Timer, F::Lock)>,
    lid_mode: Option<(Timer, F::Lock)>,
    guard: Guard,
    /// Unknown until the system tells.
    lid_closed: Option<bool>,
    last_tick: Option<u64>,
    settle_until: u64,
    pending: Option<Pending>,
    pub notice: Option<Notice>,
}

impl<P: PowerConfig, F: Platform> Controller<P, F> {
    /// Undoes whatever a crashed run left behind before doing anything else.
    pub fn new(mut lid: LidManager<P>, platform: F) -> Self {
        let notice = match lid.restore() {
            Ok(_) if lid.has_corrupt() => Some(Notice::BackupCorrupt),
            Ok(None) => None,
            Ok(Some(_)) => Some(Notice::RestoredAfterCrash),
            Err(_) if lid.original().is_some() => Some(Notice::RestoreFailed),
            Err(_) => Some(Notice::BackupCorrupt),
        };
        Self {
            lid,
            platform,
            screen: None,
            lid_mode: None,
            guard: Guard::new(),
            lid_closed: None,
            last_tick: None,
            settle_until: 0,
            pending: None,
            notice,
        }
    }

    pub fn set_screen(&mut self, now: u64, keep: Option<KeepFor>) -> Result<(), String> {
        self.screen = match keep {
            Some(keep) => Some((Timer::start(now, keep), self.platform.screen_lock()?)),
            None => None,
        };
        Ok(())
    }

    pub fn set_lid(&mut self, now: u64, keep: Option<KeepFor>, r: &Readings) -> Result<(), String> {
        let Some(keep) = keep else {
            return self.stop_lid(None);
        };
        if let Some(reason) = Guard::new().check(now, r) {
            let notice = notice_for(reason);
            let _ = self.stop_lid(Some(notice));
            return Err(format!("{notice:?}"));
        }
        let lock = self.platform.system_lock()?;
        if let Err(e) = self.lid.enable() {
            let _ = self.stop_lid(None);
            return Err(e);
        }
        self.guard = Guard::new();
        self.notice = None;
        self.lid_mode = Some((Timer::start(now, keep), lock));
        Ok(())
    }

    /// False when the system never told where the lid is.
    pub fn lid_known(&self) -> bool {
        self.lid_closed.is_some()
    }

    pub fn lid_closed(&self) -> Option<bool> {
        self.lid_closed
    }

    pub fn set_lid_closed(&mut self, closed: bool) {
        self.lid_closed = Some(closed);
        if !closed {
            self.pending = None;
        }
    }

    /// Returns the lid action to run now, if any. Report back how it went with
    /// `action_result`.
    #[must_use]
    pub fn tick(&mut self, now: u64, r: &Readings) -> Option<u32> {
        if self.last_tick.is_some_and(|last| now.saturating_sub(last) > SLEPT_SECONDS) {
            self.guard = Guard::new(); // heat from before says nothing now
            self.settle_until = now + SETTLE_SECONDS;
        }
        self.last_tick = Some(now);
        if now < self.settle_until && self.lid_closed != Some(false) {
            return None; // the lid may be opening right now
        }
        self.apply_rules(now, r);
        self.pending.as_mut().map(Pending::step)
    }

    fn apply_rules(&mut self, now: u64, r: &Readings) {
        if self.screen.as_ref().is_some_and(|(t, _)| t.expired(now)) {
            self.screen = None;
        }
        let Some((timer, _)) = &self.lid_mode else {
            if self.lid.original().is_some() {
                let _ = self.stop_lid(None); // an earlier restore failed: retry
            }
            return;
        };
        let expired = timer.expired(now).then_some(StopReason::Expired);
        let Some(reason) = self.guard.check(now, r).or(expired) else {
            let _ = self.lid.follow_scheme(); // retried on the next cycle
            return;
        };
        // Windows ignores a restored setting while the lid is already closed,
        // so the original action has to be run by hand.
        let original = self.lid.original();
        let _ = self.stop_lid(Some(notice_for(reason)));
        let urgent = reason != StopReason::Expired;
        // Without knowing, sleep only when staying awake could do harm.
        let may_be_closed = self.lid_closed.unwrap_or(urgent);
        if may_be_closed && urgent {
            self.screen = None; // it would also keep the laptop awake
        }
        self.pending = original
            .filter(|_| may_be_closed)
            .map(|b| if r.on_ac { b.ac } else { b.dc })
            .filter(|action| *action != DO_NOTHING)
            .map(|action| Pending::new(action, urgent && self.lid_closed == Some(true)));
    }

    /// Tells how the action returned by `tick` went.
    pub fn action_result(&mut self, ok: bool) {
        if ok {
            self.pending = None;
        } else {
            self.notice = Some(Notice::SuspendFailed);
        }
    }

    pub fn dismiss_notice(&mut self) {
        if self.notice.take() == Some(Notice::BackupCorrupt) {
            self.lid.forget_corrupt();
        }
    }

    fn stop_lid(&mut self, notice: Option<Notice>) -> Result<(), String> {
        self.lid_mode = None;
        let result = self.lid.restore().map(|_| ());
        if result.is_err() {
            self.notice = Some(Notice::RestoreFailed);
        } else if notice.is_some() || self.notice == Some(Notice::RestoreFailed) {
            self.notice = notice;
        }
        result
    }

    /// Restores everything without sleeping: used on quit and on logoff.
    pub fn shutdown(&mut self) {
        self.screen = None;
        let _ = self.stop_lid(None);
    }

    pub fn screen_state(&self, now: u64) -> Keep {
        keep_state(self.screen.as_ref().map(|(t, _)| t), now)
    }

    pub fn lid_state(&self, now: u64) -> Keep {
        keep_state(self.lid_mode.as_ref().map(|(t, _)| t), now)
    }
}

fn keep_state(timer: Option<&Timer>, now: u64) -> Keep {
    Keep { on: timer.is_some(), remaining: timer.and_then(|t| t.remaining(now)) }
}

fn notice_for(reason: StopReason) -> Notice {
    match reason {
        StopReason::Expired => Notice::TimeUp,
        StopReason::LowBattery => Notice::StoppedLowBattery,
        StopReason::Overheat => Notice::StoppedOverheat,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::path::PathBuf;
    use std::rc::Rc;
    use tempfile::TempDir;

    #[derive(Default)]
    struct World {
        lid: Cell<(u32, u32)>,
        scheme: RefCell<String>,
        fail_writes: Cell<bool>,
        fail_locks: Cell<bool>,
        locks: Rc<Cell<i32>>,
    }

    #[derive(Clone)]
    struct Fake(Rc<World>);

    impl PowerConfig for Fake {
        fn active_scheme(&self) -> Result<String, String> {
            Ok(self.0.scheme.borrow().clone())
        }
        fn scheme_exists(&self, _: &str) -> Result<bool, String> {
            Ok(true)
        }
        fn read_lid(&self, _: &str) -> Result<(u32, u32), String> {
            Ok(self.0.lid.get())
        }
        fn write_lid(&self, _: &str, ac: u32, dc: u32) -> Result<(), String> {
            if self.0.fail_writes.get() {
                return Err("denied".into());
            }
            self.0.lid.set((ac, dc));
            Ok(())
        }
    }

    struct FakeLock(Rc<Cell<i32>>);
    impl Drop for FakeLock {
        fn drop(&mut self) {
            self.0.set(self.0.get() - 1);
        }
    }

    impl Fake {
        fn lock(&self) -> Result<FakeLock, String> {
            if self.0.fail_locks.get() {
                return Err("no lock".into());
            }
            self.0.locks.set(self.0.locks.get() + 1);
            Ok(FakeLock(self.0.locks.clone()))
        }
    }

    impl Platform for Fake {
        type Lock = FakeLock;
        fn screen_lock(&self) -> Result<FakeLock, String> {
            self.lock()
        }
        fn system_lock(&self) -> Result<FakeLock, String> {
            self.lock()
        }
    }

    struct Setup {
        world: Rc<World>,
        dir: TempDir,
    }

    impl Setup {
        /// Original lid action: 1 (sleep) plugged in, 2 (hibernate) on battery.
        fn new() -> Self {
            let world = World::default();
            world.lid.set((1, 2));
            *world.scheme.borrow_mut() = "A".into();
            Self { world: Rc::new(world), dir: TempDir::new().unwrap() }
        }
        fn path(&self) -> PathBuf {
            self.dir.path().join("lid.json")
        }
        fn controller(&self) -> Controller<Fake, Fake> {
            let fake = Fake(self.world.clone());
            Controller::new(LidManager::new(fake.clone(), self.path()), fake)
        }
    }

    fn plugged() -> Readings {
        Readings { battery_percent: Some(80), on_ac: true, ..Default::default() }
    }
    fn unplugged(percent: u8) -> Readings {
        Readings { battery_percent: Some(percent), on_ac: false, ..Default::default() }
    }

    /// Runs the regular cycles in `from..to`, expecting nothing to happen.
    fn pass(c: &mut Controller<Fake, Fake>, from: u64, to: u64) {
        for now in (from..to).step_by(10) {
            assert_eq!(c.tick(now, &plugged()), None);
        }
    }

    #[test]
    fn waking_up_with_the_time_over_waits_for_the_lid() {
        let s = Setup::new();
        let mut c = s.controller();
        c.set_lid(0, Some(KeepFor::OneHour), &plugged()).unwrap();
        c.set_lid_closed(true);
        pass(&mut c, 0, 100);
        // asleep for hours; the lid is being opened right now
        assert_eq!(c.tick(20_000, &plugged()), None);
        c.set_lid_closed(false);
        assert_eq!(c.tick(20_002, &plugged()), None);
        assert_eq!(c.tick(20_012, &plugged()), None);
        assert!(!c.lid_state(20_012).on);
        assert_eq!(s.world.lid.get(), (1, 2));
    }

    #[test]
    fn waking_up_with_the_lid_still_closed_sleeps_again() {
        let s = Setup::new();
        let mut c = s.controller();
        c.set_lid(0, Some(KeepFor::OneHour), &plugged()).unwrap();
        c.set_lid_closed(true);
        pass(&mut c, 0, 100);
        assert_eq!(c.tick(20_000, &plugged()), None);
        assert_eq!(c.tick(20_010, &plugged()), Some(1));
    }

    #[test]
    fn heat_from_before_sleeping_does_not_count() {
        let s = Setup::new();
        let mut c = s.controller();
        let hot = Readings { gpu_c: Some(90.0), ..plugged() };
        c.set_lid(0, Some(KeepFor::UntilOff), &plugged()).unwrap();
        assert_eq!(c.tick(5, &hot), None);
        assert_eq!(c.tick(20_000, &hot), None);
        assert!(c.lid_state(20_000).on);
    }

    #[test]
    fn with_an_unknown_lid_only_protection_sleeps() {
        let s = Setup::new();
        let mut c = s.controller();
        assert!(!c.lid_known());
        c.set_lid(0, Some(KeepFor::UntilOff), &unplugged(50)).unwrap();
        assert_eq!(c.tick(2, &unplugged(20)), Some(2));
        c.action_result(true);
        c.set_lid(10, Some(KeepFor::OneHour), &plugged()).unwrap();
        pass(&mut c, 10, 3610);
        assert_eq!(c.tick(3610, &plugged()), None);
        c.set_lid_closed(false);
        assert!(c.lid_known());
    }

    #[test]
    fn time_up_with_lid_closed_restores_and_sleeps_once() {
        let s = Setup::new();
        let mut c = s.controller();
        c.set_lid(0, Some(KeepFor::OneHour), &plugged()).unwrap();
        assert_eq!(s.world.lid.get(), (0, 0));
        c.set_lid_closed(true);
        pass(&mut c, 0, 3599);
        assert_eq!(c.tick(3599, &plugged()), None);
        assert_eq!(c.tick(3600, &plugged()), Some(1));
        c.action_result(true);
        assert_eq!(s.world.lid.get(), (1, 2));
        assert_eq!(s.world.locks.get(), 0);
        assert_eq!(c.notice, Some(Notice::TimeUp));
        assert_eq!(c.tick(3602, &plugged()), None);
    }

    #[test]
    fn time_up_with_lid_open_does_not_sleep() {
        let s = Setup::new();
        let mut c = s.controller();
        c.set_lid(0, Some(KeepFor::OneHour), &plugged()).unwrap();
        c.set_lid_closed(false);
        pass(&mut c, 0, 3600);
        assert_eq!(c.tick(3600, &plugged()), None);
        assert_eq!(s.world.lid.get(), (1, 2));
        assert!(!c.lid_state(3600).on);
    }

    #[test]
    fn low_battery_uses_the_battery_action() {
        let s = Setup::new();
        let mut c = s.controller();
        c.set_lid(0, Some(KeepFor::UntilOff), &unplugged(50)).unwrap();
        c.set_lid_closed(true);
        assert_eq!(c.tick(10, &unplugged(20)), Some(2));
        assert_eq!(c.notice, Some(Notice::StoppedLowBattery));
    }

    #[test]
    fn overheating_stops_the_lid_mode() {
        let s = Setup::new();
        let mut c = s.controller();
        let hot = Readings { gpu_c: Some(90.0), ..plugged() };
        c.set_lid(0, Some(KeepFor::UntilOff), &plugged()).unwrap();
        c.set_lid_closed(true);
        assert_eq!(c.tick(10, &hot), None);
        assert_eq!(c.tick(40, &hot), Some(1));
        assert_eq!(c.notice, Some(Notice::StoppedOverheat));
    }

    #[test]
    fn overheating_still_sleeps_when_restore_fails() {
        let s = Setup::new();
        let mut c = s.controller();
        let hot = Readings { gpu_c: Some(90.0), ..plugged() };
        c.set_lid(0, Some(KeepFor::UntilOff), &plugged()).unwrap();
        c.set_lid_closed(true);
        s.world.fail_writes.set(true);
        assert_eq!(c.tick(10, &hot), None);
        assert_eq!(c.tick(40, &hot), Some(1));
        assert_eq!(c.notice, Some(Notice::RestoreFailed));
        c.action_result(true);
        // and the restore is retried until it works
        s.world.fail_writes.set(false);
        assert_eq!(c.tick(50, &plugged()), None);
        assert_eq!(s.world.lid.get(), (1, 2));
    }

    /// Lid closed, mode on, and the given problem has just stopped it.
    fn stopped_by_heat(s: &Setup) -> Controller<Fake, Fake> {
        let mut c = s.controller();
        let hot = Readings { gpu_c: Some(90.0), ..plugged() };
        c.set_lid(0, Some(KeepFor::UntilOff), &plugged()).unwrap();
        c.set_screen(0, Some(KeepFor::UntilOff)).unwrap();
        c.set_lid_closed(true);
        assert_eq!(c.tick(10, &hot), None);
        assert_eq!(c.tick(40, &hot), Some(1));
        c
    }

    #[test]
    fn a_failed_protective_sleep_escalates_until_it_works() {
        let s = Setup::new();
        let mut c = stopped_by_heat(&s);
        c.action_result(false);
        assert_eq!(c.notice, Some(Notice::SuspendFailed));
        assert_eq!(c.tick(50, &plugged()), Some(2), "hibernate");
        c.action_result(false);
        assert_eq!(c.tick(60, &plugged()), Some(3), "shut down");
        c.action_result(false);
        assert_eq!(c.tick(70, &plugged()), Some(1), "start over");
        c.action_result(true);
        assert_eq!(c.tick(80, &plugged()), None);
    }

    #[test]
    fn opening_the_lid_cancels_a_pending_sleep() {
        let s = Setup::new();
        let mut c = stopped_by_heat(&s);
        c.action_result(false);
        c.set_lid_closed(false);
        assert_eq!(c.tick(50, &plugged()), None);
        c.set_lid_closed(true);
        assert_eq!(c.tick(60, &plugged()), None);
    }

    #[test]
    fn protection_also_releases_the_screen() {
        let s = Setup::new();
        let c = stopped_by_heat(&s);
        assert!(!c.screen_state(40).on);
        assert_eq!(s.world.locks.get(), 0);
    }

    #[test]
    fn time_up_never_escalates_to_shutting_down() {
        let s = Setup::new();
        let mut c = s.controller();
        c.set_lid(0, Some(KeepFor::OneHour), &plugged()).unwrap();
        c.set_lid_closed(true);
        pass(&mut c, 0, 3600);
        let mut actions = vec![];
        for i in 0..4 {
            actions.push(c.tick(3600 + i * 10, &plugged()));
            c.action_result(false);
        }
        assert_eq!(actions, [Some(1), Some(2), Some(1), Some(2)]);
    }

    #[test]
    fn a_corrupt_backup_warns_on_every_start_until_dismissed() {
        let s = Setup::new();
        std::fs::write(s.path(), b"garbage").unwrap();
        s.controller();
        let mut c = s.controller();
        assert_eq!(c.notice, Some(Notice::BackupCorrupt));
        c.dismiss_notice();
        assert_eq!(s.controller().notice, None);
    }

    #[test]
    fn turning_off_by_hand_never_sleeps() {
        let s = Setup::new();
        let mut c = s.controller();
        c.set_lid(0, Some(KeepFor::UntilOff), &plugged()).unwrap();
        c.set_lid_closed(true);
        c.set_lid(5, None, &plugged()).unwrap();
        assert_eq!(s.world.lid.get(), (1, 2));
        assert_eq!(c.tick(6, &plugged()), None);
    }

    #[test]
    fn shutdown_restores_everything() {
        let s = Setup::new();
        let mut c = s.controller();
        c.set_lid(0, Some(KeepFor::UntilOff), &plugged()).unwrap();
        c.set_screen(0, Some(KeepFor::UntilOff)).unwrap();
        c.shutdown();
        assert_eq!(s.world.lid.get(), (1, 2));
        assert_eq!(s.world.locks.get(), 0);
        assert!(!s.path().exists());
    }

    #[test]
    fn refuses_to_start_on_low_battery() {
        let s = Setup::new();
        let mut c = s.controller();
        assert!(c.set_lid(0, Some(KeepFor::UntilOff), &unplugged(20)).is_err());
        assert_eq!(c.notice, Some(Notice::StoppedLowBattery));
        assert_eq!(s.world.lid.get(), (1, 2));
    }

    #[test]
    fn failing_to_change_the_lid_leaves_nothing_on() {
        let s = Setup::new();
        let mut c = s.controller();
        s.world.fail_writes.set(true);
        assert!(c.set_lid(0, Some(KeepFor::UntilOff), &plugged()).is_err());
        assert!(!c.lid_state(0).on);
        assert_eq!(s.world.locks.get(), 0);
        assert!(!s.path().exists());
    }

    #[test]
    fn failing_to_lock_leaves_the_lid_untouched() {
        let s = Setup::new();
        let mut c = s.controller();
        s.world.fail_locks.set(true);
        assert!(c.set_lid(0, Some(KeepFor::UntilOff), &plugged()).is_err());
        assert_eq!(s.world.lid.get(), (1, 2));
    }

    #[test]
    fn restores_and_reports_after_a_crash() {
        let s = Setup::new();
        s.controller().set_lid(0, Some(KeepFor::UntilOff), &plugged()).unwrap();
        assert_eq!(s.world.lid.get(), (0, 0));
        let c = s.controller();
        assert_eq!(s.world.lid.get(), (1, 2));
        assert_eq!(c.notice, Some(Notice::RestoredAfterCrash));
    }

    #[test]
    fn reports_a_corrupt_backup() {
        let s = Setup::new();
        std::fs::write(s.path(), b"garbage").unwrap();
        assert_eq!(s.controller().notice, Some(Notice::BackupCorrupt));
        assert_eq!(s.world.lid.get(), (1, 2));
    }

    #[test]
    fn screen_mode_expires_on_its_own() {
        let s = Setup::new();
        let mut c = s.controller();
        c.set_screen(0, Some(KeepFor::OneHour)).unwrap();
        assert_eq!(c.screen_state(60), Keep { on: true, remaining: Some(3540) });
        assert_eq!(s.world.locks.get(), 1);
        assert_eq!(c.tick(3600, &plugged()), None);
        assert_eq!(c.screen_state(3600), Keep { on: false, remaining: None });
        assert_eq!(s.world.locks.get(), 0);
    }
}
