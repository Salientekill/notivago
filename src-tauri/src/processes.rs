//! Finds which programs are using the processor right now.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde::Serialize;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

use crate::ports::is_protected;
use crate::sys::ports::{Process, listeners};

#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct Busy {
    pub pid: u32,
    pub start_time: u64,
    pub name: String,
    /// Where it listens: tells apart programs with the same name.
    pub ports: Vec<u16>,
    /// Share of the whole processor, 0 to 100.
    pub cpu: f32,
    pub protected: bool,
}

/// Long enough to tell programs apart, short enough to answer at once.
const WINDOW: Duration = Duration::from_millis(600);

/// Measures for a moment, so never call it from the safety loop.
pub fn busiest(count: usize) -> Vec<Busy> {
    let Ok(mut system) = System::new() else {
        return vec![];
    };
    // Processor time spent by each one, in milliseconds. The ready-made
    // percentage of the library is far too low on Windows.
    let mut spent = || -> HashMap<_, _> {
        let _ = system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_cpu());
        system.processes().iter().map(|(pid, p)| (*pid, p.accumulated_cpu_time())).collect()
    };
    let before = spent();
    let start = Instant::now();
    std::thread::sleep(WINDOW);
    let after = spent();
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f32;
    let available = start.elapsed().as_millis() as f32 * cores;
    // One that started meanwhile spent all of its time in the window.
    let share = |pid| after.get(pid).map_or(0, |t| t.saturating_sub(before.get(pid).copied().unwrap_or(0))) as f32 / available * 100.0;
    let listening = listeners().unwrap_or_default();
    let mut all: Vec<_> = system.processes().iter().filter(|(pid, _)| pid.as_u32() != 0).map(|(pid, p)| (share(pid), p)).collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    all.into_iter()
        .take(count)
        .map(|(cpu, p)| {
            let pid = p.pid().as_u32();
            let process = Process::open(pid);
            Busy {
                pid,
                start_time: process.as_ref().and_then(Process::start_time).unwrap_or(0),
                ports: ports_of(pid, &listening),
                name: p.name().to_string_lossy().into_owned(),
                cpu: cpu.min(100.0),
                protected: is_protected(pid, process.as_ref()),
            }
        })
        .collect()
}

/// At most three, in order, each one once (IPv4 and IPv6 repeat).
fn ports_of(pid: u32, listening: &[(u16, u32)]) -> Vec<u16> {
    let mut ports: Vec<_> = listening.iter().filter(|(_, owner)| *owner == pid).map(|(port, _)| *port).collect();
    ports.sort_unstable();
    ports.dedup();
    ports.truncate(3);
    ports
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_with_the_same_name_differ_by_port() {
        let listening = [(5173, 7), (3000, 7), (3000, 7), (8080, 9), (9001, 7), (9002, 7)];
        assert_eq!(ports_of(7, &listening), [3000, 5173, 9001]);
        assert!(ports_of(8, &listening).is_empty());
    }

    #[test]
    fn finds_a_busy_program() {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = stop.clone();
        let work = std::thread::spawn(move || while !flag.load(std::sync::atomic::Ordering::Relaxed) {});
        let top = busiest(400);
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        work.join().unwrap();
        assert!(top.windows(2).all(|w| w[0].cpu >= w[1].cpu));
        let me = top.iter().find(|b| b.pid == std::process::id()).unwrap();
        // One busy thread fills one core.
        let core = 100.0 / std::thread::available_parallelism().unwrap().get() as f32;
        assert!(me.protected && me.cpu > core * 0.5 && me.cpu < core * 2.0, "{me:?}, one core is {core}");
    }
}
