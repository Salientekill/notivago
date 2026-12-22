//! Lists listening TCP ports and ends the process that owns one.

use std::collections::{BTreeMap, HashMap};
use std::ffi::c_void;

use serde::Serialize;
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
};
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_ACCESS_RIGHTS, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess,
};
use windows::core::PWSTR;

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
    // Row layouts differ between IPv4 and IPv6; the port is big-endian.
    let mut owners: Vec<(u16, u32)> = Vec::new();
    owners.extend(
        tcp_rows::<MIB_TCPROW_OWNER_PID>(AF_INET.0)?
            .iter()
            .map(|r| (u16::from_be(r.dwLocalPort as u16), r.dwOwningPid)),
    );
    owners.extend(
        tcp_rows::<MIB_TCP6ROW_OWNER_PID>(AF_INET6.0)?
            .iter()
            .map(|r| (u16::from_be(r.dwLocalPort as u16), r.dwOwningPid)),
    );
    let names = process_names();
    let mut entries = BTreeMap::new();
    for (port, pid) in owners {
        entries.entry((port, pid)).or_insert_with(|| {
            let process = Process::open(pid, PROCESS_QUERY_LIMITED_INFORMATION);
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
/// stays open from check to end, so Windows cannot reuse the PID in between.
pub fn kill(pid: u32, start_time: u64) -> Result<(), String> {
    let process = Process::open(pid, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE)
        .ok_or("cannot open process")?;
    if is_protected(pid, Some(&process)) {
        return Err("protected process".into());
    }
    if process.start_time() != Some(start_time) {
        return Err("process changed".into());
    }
    unsafe { TerminateProcess(process.0, 1) }.map_err(|e| e.message())
}

/// System processes, this app and anything we cannot identify.
fn is_protected(pid: u32, process: Option<&Process>) -> bool {
    if pid <= 4 || pid == std::process::id() {
        return true;
    }
    let Some(path) = process.and_then(Process::path) else {
        return true;
    };
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    path.to_lowercase().starts_with(&format!("{}\\", windows.to_lowercase()))
}

struct Process(HANDLE);

impl Process {
    fn open(pid: u32, access: PROCESS_ACCESS_RIGHTS) -> Option<Self> {
        unsafe { OpenProcess(access, false, pid) }.ok().map(Self)
    }

    /// Milliseconds, so the value survives a trip through JavaScript.
    fn start_time(&self) -> Option<u64> {
        let mut created = FILETIME::default();
        let (mut a, mut b, mut c) = Default::default();
        unsafe { GetProcessTimes(self.0, &mut created, &mut a, &mut b, &mut c) }.ok()?;
        let ticks = (created.dwHighDateTime as u64) << 32 | created.dwLowDateTime as u64;
        Some(ticks / 10_000)
    }

    fn path(&self) -> Option<String> {
        let mut buffer = [0u16; 1024];
        let mut len = buffer.len() as u32;
        unsafe { QueryFullProcessImageNameW(self.0, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut len) }.ok()?;
        Some(String::from_utf16_lossy(&buffer[..len as usize]))
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn tcp_rows<Row: Copy>(family: u16) -> Result<Vec<Row>, String> {
    let mut size = 0u32;
    // The table can grow between asking its size and reading it: try again.
    for _ in 0..5 {
        let mut buffer = vec![0u64; (size as usize).div_ceil(8) + 1];
        let table = buffer.as_mut_ptr().cast::<c_void>();
        let known = size > 0;
        let code = unsafe {
            GetExtendedTcpTable(known.then_some(table), &mut size, false, family as u32, TCP_TABLE_OWNER_PID_LISTENER, 0)
        };
        match code {
            0 if known => {
                // Layout: a u32 count followed by the rows, all 4-byte aligned.
                let count = unsafe { *table.cast::<u32>() } as usize;
                let rows = unsafe { table.cast::<u8>().add(4).cast::<Row>() };
                return Ok((0..count).map(|i| unsafe { rows.add(i).read_unaligned() }).collect());
            }
            0 | 122 => {} // ERROR_INSUFFICIENT_BUFFER
            code => return Err(format!("GetExtendedTcpTable failed: {code}")),
        }
    }
    Err("the port table keeps changing".into())
}

fn process_names() -> HashMap<u32, String> {
    let mut names = HashMap::new();
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return names;
    };
    let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) }.is_ok();
    while more {
        let len = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
        names.insert(entry.th32ProcessID, String::from_utf16_lossy(&entry.szExeFile[..len]));
        more = unsafe { Process32NextW(snapshot, &mut entry) }.is_ok();
    }
    let _ = unsafe { CloseHandle(snapshot) };
    names
}

#[cfg(test)]
fn start_time_of(pid: u32) -> Option<u64> {
    Process::open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?.start_time()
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
