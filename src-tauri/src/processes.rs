//! Finds which programs are using the processor right now.

use serde::Serialize;
use sysinfo::{MINIMUM_CPU_UPDATE_INTERVAL, ProcessRefreshKind, ProcessesToUpdate, System};

use crate::ports::is_protected;
use crate::sys::ports::Process;

#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct Busy {
    pub pid: u32,
    pub start_time: u64,
    pub name: String,
    /// Share of the whole processor, 0 to 100.
    pub cpu: f32,
    pub protected: bool,
}

/// Measures for a moment, so never call it from the safety loop.
pub fn busiest(count: usize) -> Vec<Busy> {
    let Ok(mut system) = System::new() else {
        return vec![];
    };
    let kind = ProcessRefreshKind::nothing().with_cpu();
    for wait in [true, false] {
        let _ = system.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
        if wait {
            std::thread::sleep(MINIMUM_CPU_UPDATE_INTERVAL * 2);
        }
    }
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f32;
    let mut all: Vec<_> = system.processes().values().filter(|p| p.pid().as_u32() != 0).collect();
    all.sort_by(|a, b| b.cpu_usage().total_cmp(&a.cpu_usage()));
    all.iter()
        .take(count)
        .map(|p| {
            let pid = p.pid().as_u32();
            let process = Process::open(pid);
            Busy {
                pid,
                start_time: process.as_ref().and_then(Process::start_time).unwrap_or(0),
                name: p.name().to_string_lossy().into_owned(),
                cpu: p.cpu_usage() / cores,
                protected: is_protected(pid, process.as_ref()),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(me.protected && me.cpu > 0.0 && me.cpu <= 100.0, "{me:?}");
    }
}
