use std::collections::HashMap;
use std::ffi::c_void;

use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
};
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess,
};
use windows::core::PWSTR;

/// Every listening TCP port with the PID that owns it.
pub fn listeners() -> Result<Vec<(u16, u32)>, String> {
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
    Ok(owners)
}

pub struct Process {
    handle: HANDLE,
    pid: u32,
}

impl Process {
    pub fn open(pid: u32) -> Option<Self> {
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
        Some(Self { handle, pid })
    }

    /// Holding `self` keeps the PID from being reused while this reopens it.
    pub fn end(&self) -> Result<(), String> {
        unsafe {
            let target = OpenProcess(PROCESS_TERMINATE, false, self.pid).map_err(|e| e.message())?;
            let result = TerminateProcess(target, 1).map_err(|e| e.message());
            let _ = CloseHandle(target);
            result
        }
    }

    pub fn is_system(&self) -> bool {
        let Some(path) = self.path() else {
            return true;
        };
        let windows = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
        path.to_lowercase().starts_with(&format!("{}\\", windows.to_lowercase()))
    }

    /// Milliseconds, so the value survives a trip through JavaScript.
    pub fn start_time(&self) -> Option<u64> {
        let mut created = FILETIME::default();
        let (mut a, mut b, mut c) = Default::default();
        unsafe { GetProcessTimes(self.handle, &mut created, &mut a, &mut b, &mut c) }.ok()?;
        let ticks = (created.dwHighDateTime as u64) << 32 | created.dwLowDateTime as u64;
        Some(ticks / 10_000)
    }

    fn path(&self) -> Option<String> {
        let mut buffer = [0u16; 1024];
        let mut len = buffer.len() as u32;
        unsafe { QueryFullProcessImageNameW(self.handle, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut len) }.ok()?;
        Some(String::from_utf16_lossy(&buffer[..len as usize]))
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.handle) };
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

pub fn process_names() -> HashMap<u32, String> {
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
