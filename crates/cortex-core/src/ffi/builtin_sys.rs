//! The two system calls of the built-in AI's helper control ([`super`]): the memory-pressure level
//! (`sysctl`) and ending our own helper child (`kill`). Like everything unsafe it lives under
//! `src/ffi/` (spec 01 §4.3); each function is a safe wrapper around one call.
#![allow(
    unsafe_code,
    reason = "system calls of macOS that have no safe wrapper in the dependencies"
)]

/// `kern.memorystatus_vm_pressure_level` (1 normal, 2 warn, 4 critical); 1 when it cannot be read.
#[cfg(target_os = "macos")]
pub fn pressure_level() -> i32 {
    // SAFETY: a valid name, an int-sized buffer and its length.
    unsafe {
        let mut v: libc::c_int = 0;
        let mut len = std::mem::size_of::<libc::c_int>();
        let rc = libc::sysctlbyname(
            c"kern.memorystatus_vm_pressure_level".as_ptr(),
            (&raw mut v).cast(),
            &raw mut len,
            std::ptr::null_mut(),
            0,
        );
        if rc == 0 {
            v
        } else {
            1
        }
    }
}

/// Windows: the share of physical memory in use mapped onto the same levels (≥ 90 % critical,
/// ≥ 80 % warn); macOS's pressure level has no Windows counterpart (D-104).
#[cfg(windows)]
pub fn pressure_level() -> i32 {
    match cortex_sys::win::memory() {
        Some((total, avail)) if total > 0 => {
            let used = 100u64.saturating_sub(avail.saturating_mul(100) / total);
            if used >= 90 {
                4
            } else if used >= 80 {
                2
            } else {
                1
            }
        }
        _ => 1,
    }
}

/// Other systems: normal.
#[cfg(not(any(target_os = "macos", windows)))]
pub fn pressure_level() -> i32 {
    1
}

/// `SIGKILL` to `pid` (the helper is our own child).
#[cfg(unix)]
pub fn kill(pid: i32) {
    // SAFETY: a plain system call with two integers.
    unsafe {
        libc::kill(pid, libc::SIGKILL);
    }
}

/// End `pid` at once (the helper is our own child).
#[cfg(windows)]
pub fn kill(pid: i32) {
    if let Ok(pid) = u32::try_from(pid) {
        let _ = cortex_sys::win::kill(pid);
    }
}
