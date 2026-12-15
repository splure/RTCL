//! "Start with Windows" through the per-user Run key. No admin rights needed.

use std::ptr::{null, null_mut};

use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW,
    RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};

use crate::wide;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "RTCL";

fn open(access: u32) -> Option<HKEY> {
    let mut key: HKEY = null_mut();
    // SAFETY: valid NUL-terminated key path and a valid out pointer.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            wide(RUN_KEY).as_ptr(),
            0,
            access,
            &mut key,
        )
    };
    (status == 0).then_some(key)
}

pub fn is_enabled() -> bool {
    let Some(key) = open(KEY_QUERY_VALUE) else {
        return false;
    };
    // SAFETY: querying only the existence of the value; `key` is open.
    let found = unsafe {
        RegQueryValueExW(
            key,
            wide(VALUE).as_ptr(),
            null(),
            null_mut(),
            null_mut(),
            null_mut(),
        ) == 0
    };
    // SAFETY: closing the key opened above.
    unsafe { RegCloseKey(key) };
    found
}

/// Adds or removes the sign-in entry. Returns false if Windows refused.
pub fn set(enabled: bool, hidden: bool) -> bool {
    let Some(key) = open(KEY_SET_VALUE) else {
        return false;
    };
    let name = wide(VALUE);
    // SAFETY: `key` is open with write access and all buffers outlive the calls.
    let ok = unsafe {
        if enabled {
            let Ok(exe) = std::env::current_exe() else {
                RegCloseKey(key);
                return false;
            };
            let suffix = if hidden { " --hidden" } else { "" };
            let command = wide(&format!("\"{}\"{suffix}", exe.display()));
            let bytes = (command.len() * 2) as u32;
            RegSetValueExW(
                key,
                name.as_ptr(),
                0,
                REG_SZ,
                command.as_ptr().cast(),
                bytes,
            ) == 0
        } else {
            // Deleting a value that is already gone still counts as success.
            let status = RegDeleteValueW(key, name.as_ptr());
            status == 0 || status == 2
        }
    };
    // SAFETY: closing the key opened above.
    unsafe { RegCloseKey(key) };
    ok
}
