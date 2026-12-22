use std::collections::HashMap;
use std::fs;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::MetadataExt;

/// Every listening TCP port with the PID that owns it, or 0 when it belongs
/// to another user and Linux does not say.
pub fn listeners() -> Result<Vec<(u16, u32)>, String> {
    let v4 = fs::read_to_string("/proc/net/tcp").map_err(|e| e.to_string())?;
    let v6 = fs::read_to_string("/proc/net/tcp6").unwrap_or_default();
    let owners = socket_owners();
    Ok(v4
        .lines()
        .chain(v6.lines())
        .filter_map(parse_listener)
        .map(|(port, inode)| (port, owners.get(&inode).copied().unwrap_or(0)))
        .collect())
}

/// Port and socket inode of a /proc/net/tcp line in the LISTEN state.
fn parse_listener(line: &str) -> Option<(u16, u64)> {
    let fields: Vec<&str> = line.split_whitespace().collect();
    if *fields.get(3)? != "0A" {
        return None;
    }
    let port = u16::from_str_radix(fields[1].rsplit(':').next()?, 16).ok()?;
    Some((port, fields.get(9)?.parse().ok()?))
}

fn pids() -> impl Iterator<Item = u32> {
    fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str()?.parse().ok())
}

fn socket_owners() -> HashMap<u64, u32> {
    let mut owners = HashMap::new();
    for pid in pids() {
        for fd in fs::read_dir(format!("/proc/{pid}/fd")).into_iter().flatten().flatten() {
            if let Ok(target) = fs::read_link(fd.path())
                && let Some(inode) = target.to_str().and_then(|t| t.strip_prefix("socket:[")?.strip_suffix(']')?.parse().ok())
            {
                owners.entry(inode).or_insert(pid);
            }
        }
    }
    owners
}

pub fn process_names() -> HashMap<u32, String> {
    let mut names: HashMap<u32, String> = pids()
        .filter_map(|pid| Some((pid, fs::read_to_string(format!("/proc/{pid}/comm")).ok()?.trim().to_string())))
        .collect();
    names.insert(0, "?".into());
    names
}

/// A pidfd always means the same process, even if its PID is reused.
pub struct Process {
    fd: OwnedFd,
    pid: u32,
}

impl Process {
    pub fn open(pid: u32) -> Option<Self> {
        let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid as libc::pid_t, 0) };
        (fd >= 0).then(|| Self { fd: unsafe { OwnedFd::from_raw_fd(fd as i32) }, pid })
    }

    /// Milliseconds after boot.
    pub fn start_time(&self) -> Option<u64> {
        let stat = fs::read_to_string(format!("/proc/{}/stat", self.pid)).ok()?;
        let ticks_per_second = unsafe { libc::sysconf(libc::_SC_CLK_TCK) } as u64;
        Some(parse_start(&stat)? * 1000 / ticks_per_second)
    }

    /// Processes of other users, root included.
    pub fn is_system(&self) -> bool {
        fs::metadata(format!("/proc/{}", self.pid)).map_or(true, |m| m.uid() != unsafe { libc::getuid() })
    }

    /// Asks the process to end, letting it clean up.
    pub fn end(&self) -> Result<(), String> {
        let none = std::ptr::null::<libc::siginfo_t>();
        match unsafe { libc::syscall(libc::SYS_pidfd_send_signal, self.fd.as_raw_fd(), libc::SIGTERM, none, 0) } {
            0 => Ok(()),
            _ => Err(std::io::Error::last_os_error().to_string()),
        }
    }
}

/// Field 22. The name in parentheses may itself hold spaces and parentheses.
fn parse_start(stat: &str) -> Option<u64> {
    stat.rsplit_once(')')?.1.split_whitespace().nth(19)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_only_listening_sockets() {
        let listening = "   0: 0100007F:0BB8 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 12345 1 0 100 0 0 10 0";
        assert_eq!(parse_listener(listening), Some((3000, 12345)));
        assert_eq!(parse_listener(&listening.replace(" 0A ", " 01 ")), None);
        assert_eq!(parse_listener("  sl  local_address rem_address   st"), None);
    }

    #[test]
    fn start_time_survives_odd_names() {
        let stat = "42 (a) b (c) S 1 42 42 0 -1 4194304 1 0 0 0 0 0 0 0 20 0 1 0 98765 1000 200";
        assert_eq!(parse_start(stat), Some(98765));
    }
}
