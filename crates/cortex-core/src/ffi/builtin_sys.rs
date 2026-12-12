//! The two system calls of the built-in AI's helper control ([`super`]): the memory-pressure level
//! (`sysctl`) and ending our own helper child (`kill`). Like everything unsafe it lives under
//! `src/ffi/` (spec 01 §4.3); each function is a safe wrapper around one call.
#![allow(
    unsafe_code,
    reason = "system calls of macOS that have no safe wrapper in the dependencies"
)]

/// `kern.memorystatus_vm_pressure_level` (1 normal, 2 warn, 4 critical); 1 when it cannot be read.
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

/// `SIGKILL` to `pid` (the helper is our own child).
pub fn kill(pid: libc::pid_t) {
    // SAFETY: a plain system call with two integers.
    unsafe {
        libc::kill(pid, libc::SIGKILL);
    }
}
