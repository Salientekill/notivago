//! Lists listening TCP ports and ends the process that owns one.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::sys::ports::{Process, listeners, process_names};

#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct PortEntry {
    pub port: u16,
    pub pid: u32,
    /// Milliseconds; identifies the process together with the PID.
    pub start_time: u64,
    pub name: String,
    pub protected: bool,
}

pub fn list_ports() -> Result<Vec<PortEntry>, String> {
    let names = process_names();
    let mut entries = BTreeMap::new();
    for (port, pid) in listeners()? {
        entries.entry((port, pid)).or_insert_with(|| {
            let process = Process::open(pid);
            PortEntry {
                port,
                pid,
                start_time: process.as_ref().and_then(Process::start_time).unwrap_or(0),
                name: names.get(&pid).cloned().unwrap_or_else(|| format!("PID {pid}")),
                protected: is_protected(pid, process.as_ref()),
            }
        });
    }
    Ok(entries.into_values().collect())
}

/// Ends a process only if it is still the one that was listed. The handle
/// stays open from check to end, so the PID cannot be reused in between.
pub fn kill(pid: u32, start_time: u64) -> Result<(), String> {
    let process = Process::open(pid).ok_or("cannot open process")?;
    if is_protected(pid, Some(&process)) {
        return Err("protected process".into());
    }
    if process.start_time() != Some(start_time) {
        return Err("process changed".into());
    }
    process.end()
}

/// System processes, this app and anything we cannot identify.
pub fn is_protected(pid: u32, process: Option<&Process>) -> bool {
    pid <= 4 || pid == std::process::id() || process.is_none_or(Process::is_system)
}

#[cfg(test)]
fn start_time_of(pid: u32) -> Option<u64> {
    Process::open(pid)?.start_time()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::process::{Child, Command, Stdio};

    /// Harmless child owned by the test: waits on stdin until ended.
    fn child() -> Child {
        let exe = std::env::current_exe().unwrap();
        Command::new(exe)
            .args(["ports::tests::wait_for_stdin", "--exact", "--ignored"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
    }

    #[test]
    #[ignore = "helper process for the kill tests"]
    fn wait_for_stdin() {
        let _ = std::io::stdin().read_line(&mut String::new());
    }

    #[test]
    fn lists_our_own_port_once_and_protects_us() {
        let v4 = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = v4.local_addr().unwrap().port();
        let _v6 = TcpListener::bind(("::1", port));
        let mine: Vec<_> = list_ports().unwrap().into_iter().filter(|p| p.port == port).collect();
        assert_eq!(mine.len(), 1);
        assert_eq!(mine[0].pid, std::process::id());
        assert!(mine[0].protected);
        assert!(!mine[0].name.is_empty());
    }

    #[test]
    fn kill_ends_the_right_process() {
        let mut c = child();
        kill(c.id(), start_time_of(c.id()).unwrap()).unwrap();
        assert!(!c.wait().unwrap().success());
    }

    #[test]
    fn kill_refuses_a_reused_pid() {
        let mut c = child();
        let result = kill(c.id(), start_time_of(c.id()).unwrap() + 1);
        let alive = c.try_wait().unwrap().is_none();
        let _ = c.kill();
        let _ = c.wait();
        assert!(result.is_err());
        assert!(alive);
    }

    #[test]
    fn kill_refuses_ourselves_and_the_system() {
        let me = std::process::id();
        assert!(kill(me, start_time_of(me).unwrap()).is_err());
        assert!(kill(4, 0).is_err());
    }
}
