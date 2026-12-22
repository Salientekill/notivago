use windows::Win32::Foundation::{
    CloseHandle, ERROR_NO_MORE_ITEMS, ERROR_NOT_ALL_ASSIGNED, GetLastError, HANDLE, HLOCAL, LocalFree, WIN32_ERROR,
};
use windows::Win32::Security::{
    AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED,
    SE_SHUTDOWN_NAME, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::Power::{
    ACCESS_SCHEME, POWER_REQUEST_TYPE, PowerClearRequest, PowerCreateRequest, PowerEnumerate, PowerGetActiveScheme,
    PowerReadACValueIndex, PowerReadDCValueIndex, PowerRequestDisplayRequired,
    PowerRequestSystemRequired, PowerSetActiveScheme, PowerSetRequest, PowerWriteACValueIndex,
    PowerWriteDCValueIndex, SetSuspendState,
};
use windows::Win32::System::Shutdown::{
    EWX_POWEROFF, ExitWindowsEx, SHTDN_REASON_FLAG_PLANNED, SHTDN_REASON_MAJOR_POWER,
};
use windows::Win32::System::SystemServices::POWER_REQUEST_CONTEXT_VERSION;
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcessToken, POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT,
    REASON_CONTEXT_0,
};
use windows::core::{GUID, PWSTR};

use crate::lid::PowerConfig;

const SUB_BUTTONS: GUID = GUID::from_u128(0x4f971e89_eebd_4455_a8de_9e59040e7347);
const LID_ACTION: GUID = GUID::from_u128(0x5ca83367_6e45_459f_a27b_476b1d01c936);

fn check(code: WIN32_ERROR) -> Result<(), String> {
    code.ok().map_err(|e| e.message())
}

fn parse(scheme: &str) -> Result<GUID, String> {
    u128::from_str_radix(&scheme.replace('-', ""), 16)
        .map(GUID::from_u128)
        .map_err(|e| format!("bad power plan id: {e}"))
}

/// The lid setting of the Windows power plans.
pub struct SystemPower;

impl SystemPower {
    pub fn new() -> Self {
        Self
    }
}

impl PowerConfig for SystemPower {
    fn active_scheme(&self) -> Result<String, String> {
        let mut guid = std::ptr::null_mut();
        check(unsafe { PowerGetActiveScheme(None, &mut guid) })?;
        let id = format!("{:?}", unsafe { *guid });
        unsafe { LocalFree(Some(HLOCAL(guid.cast()))) };
        Ok(id)
    }

    fn scheme_exists(&self, scheme: &str) -> Result<bool, String> {
        let wanted = parse(scheme)?;
        for index in 0.. {
            let mut id = GUID::zeroed();
            let mut size = size_of::<GUID>() as u32;
            let buffer = (&raw mut id).cast::<u8>();
            match unsafe { PowerEnumerate(None, None, None, ACCESS_SCHEME, index, Some(buffer), &mut size) } {
                ERROR_NO_MORE_ITEMS => break,
                code => check(code)?,
            }
            if id == wanted {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn read_lid(&self, scheme: &str) -> Result<(u32, u32), String> {
        let scheme = parse(scheme)?;
        let (mut ac, mut dc) = (0, 0);
        unsafe {
            check(PowerReadACValueIndex(None, Some(&scheme), Some(&SUB_BUTTONS), Some(&LID_ACTION), &mut ac))?;
            check(WIN32_ERROR(PowerReadDCValueIndex(None, Some(&scheme), Some(&SUB_BUTTONS), Some(&LID_ACTION), &mut dc)))?;
        }
        Ok((ac, dc))
    }

    fn write_lid(&self, scheme: &str, ac: u32, dc: u32) -> Result<(), String> {
        let id = parse(scheme)?;
        unsafe {
            check(PowerWriteACValueIndex(None, &id, Some(&SUB_BUTTONS), Some(&LID_ACTION), ac))?;
            check(WIN32_ERROR(PowerWriteDCValueIndex(None, &id, Some(&SUB_BUTTONS), Some(&LID_ACTION), dc)))?;
        }
        // Windows only applies new values when the plan is activated again.
        if self.active_scheme()? == scheme {
            check(unsafe { PowerSetActiveScheme(None, Some(&id)) })?;
        }
        Ok(())
    }
}

/// Asks Windows not to sleep (and not to turn the screen off) until dropped.
pub struct AwakeLock {
    handle: HANDLE,
    kinds: &'static [POWER_REQUEST_TYPE],
}

// The handle is owned by this value alone and is valid on any thread.
unsafe impl Send for AwakeLock {}

impl AwakeLock {
    pub fn screen() -> Result<Self, String> {
        Self::new(&[PowerRequestDisplayRequired, PowerRequestSystemRequired])
    }

    pub fn system() -> Result<Self, String> {
        Self::new(&[PowerRequestSystemRequired])
    }

    fn new(kinds: &'static [POWER_REQUEST_TYPE]) -> Result<Self, String> {
        let mut reason: Vec<u16> = "Notivago\0".encode_utf16().collect();
        let context = REASON_CONTEXT {
            Version: POWER_REQUEST_CONTEXT_VERSION,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 { SimpleReasonString: PWSTR(reason.as_mut_ptr()) },
        };
        let handle = unsafe { PowerCreateRequest(&context) }.map_err(|e| e.message())?;
        let lock = Self { handle, kinds };
        for kind in kinds {
            unsafe { PowerSetRequest(handle, *kind) }.map_err(|e| e.message())?;
        }
        Ok(lock)
    }
}

impl Drop for AwakeLock {
    fn drop(&mut self) {
        unsafe {
            for kind in self.kinds {
                let _ = PowerClearRequest(self.handle, *kind);
            }
            let _ = CloseHandle(self.handle);
        }
    }
}

/// Does what closing the lid would have done: 1 sleep, 2 hibernate, 3 shut down.
pub fn run_lid_action(action: u32) -> Result<(), String> {
    match action {
        1 | 2 => {
            enable_shutdown_privilege()?;
            if unsafe { SetSuspendState(action == 2, false, false) } {
                Ok(())
            } else {
                Err(windows::core::Error::from_thread().message())
            }
        }
        3 => {
            enable_shutdown_privilege()?;
            unsafe { ExitWindowsEx(EWX_POWEROFF, SHTDN_REASON_MAJOR_POWER | SHTDN_REASON_FLAG_PLANNED) }
                .map_err(|e| e.message())
        }
        _ => Ok(()),
    }
}

/// Every user holds this privilege, but it starts disabled.
fn enable_shutdown_privilege() -> Result<(), String> {
    let adjust = || -> windows::core::Result<()> {
        unsafe {
            let mut token = HANDLE::default();
            OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token)?;
            let mut privileges = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                Privileges: [LUID_AND_ATTRIBUTES { Attributes: SE_PRIVILEGE_ENABLED, ..Default::default() }],
            };
            let result = LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &mut privileges.Privileges[0].Luid)
                .and_then(|_| AdjustTokenPrivileges(token, false, Some(&privileges), 0, None, None))
                .and_then(|_| match GetLastError() {
                    ERROR_NOT_ALL_ASSIGNED => Err(ERROR_NOT_ALL_ASSIGNED.into()),
                    _ => Ok(()),
                });
            let _ = CloseHandle(token);
            result
        }
    };
    adjust().map_err(|e| e.message())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Read-only on purpose: tests never change the real power settings.
    #[test]
    fn reads_the_lid_setting_of_the_active_plan() {
        let scheme = SystemPower.active_scheme().unwrap();
        let (ac, dc) = SystemPower.read_lid(&scheme).unwrap();
        assert!(ac <= 3 && dc <= 3, "{ac} {dc}");
    }

    #[test]
    fn knows_which_plans_exist() {
        let active = SystemPower.active_scheme().unwrap();
        assert_eq!(SystemPower.scheme_exists(&active), Ok(true));
        assert_eq!(SystemPower.scheme_exists("00000000-0000-0000-0000-000000000001"), Ok(false));
    }

    #[test]
    fn a_bad_plan_id_is_an_error() {
        assert!(SystemPower.read_lid("nonsense").is_err());
    }

    #[test]
    fn locks_can_be_taken_and_released() {
        drop(AwakeLock::screen().unwrap());
        drop(AwakeLock::system().unwrap());
    }

    #[test]
    fn the_shutdown_privilege_is_available() {
        enable_shutdown_privilege().unwrap();
    }
}
