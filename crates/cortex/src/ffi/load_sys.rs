//! The load average for the built-in AI's "the Mac is busy" check ([`super`]). Like everything
//! unsafe of the service it lives under `src/ffi/` (spec 01 §4.3).
#![allow(
    unsafe_code,
    reason = "getloadavg(3) has no safe wrapper in the dependencies"
)]

/// How many of the three averages were filled, and the averages.
#[cfg(unix)]
pub fn loadavg() -> (i32, [f64; 3]) {
    let mut avg = [0f64; 3];
    // SAFETY: a buffer of three doubles and its length.
    let n = unsafe { libc::getloadavg(avg.as_mut_ptr(), 3) };
    (n, avg)
}

/// Windows has no load average (D-104): none filled.
#[cfg(windows)]
pub fn loadavg() -> (i32, [f64; 3]) {
    (0, [0.0; 3])
}
