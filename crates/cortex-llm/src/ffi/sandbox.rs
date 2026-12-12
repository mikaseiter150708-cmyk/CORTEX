//! The helper's fences (spec 22 §4, §5, §7): no network, out at memory pressure, the socket it was
//! handed. Each system call is wrapped once here.
#![allow(
    unsafe_code,
    reason = "sandbox_init, sysctl and the inherited descriptor have no safe wrapper"
)]

/// The sandbox profile: everything a model runtime needs (reading the model file, Metal), and no
/// network at all — no TCP, no UDP, no new Unix-socket connection (DNS goes through one). I/O on
/// the socket pair the service handed over is not a network operation and keeps working.
#[cfg(target_os = "macos")]
const PROFILE: &str = "(version 1)\n(allow default)\n(deny network*)\n";

#[cfg(target_os = "macos")]
extern "C" {
    fn sandbox_init(
        profile: *const libc::c_char,
        flags: u64,
        errorbuf: *mut *mut libc::c_char,
    ) -> i32;
    fn sandbox_free_error(errorbuf: *mut libc::c_char);
}

/// Enter the sandbox. `false`: it could not be entered (the helper then does not run).
#[cfg(target_os = "macos")]
pub fn deny_network() -> bool {
    let Ok(p) = std::ffi::CString::new(PROFILE) else {
        return false;
    };
    let mut err: *mut libc::c_char = std::ptr::null_mut();
    // SAFETY: a valid C string; `err` receives a buffer we free.
    let rc = unsafe { sandbox_init(p.as_ptr(), 0, &raw mut err) };
    if !err.is_null() {
        // SAFETY: allocated by sandbox_init.
        unsafe { sandbox_free_error(err) };
    }
    rc == 0
}

/// Elsewhere there is no sandbox to enter; the helper is not offered there (spec 22 §1: Apple
/// silicon only). On Windows the helper is built and shipped (CPU, AVX2), but without a network
/// fence like `sandbox_init` it refuses to run (D-104: an `AppContainer` is the way, not built).
#[cfg(not(target_os = "macos"))]
pub fn deny_network() -> bool {
    // not a constant for the optimiser: the Windows build still links the whole engine (llama.cpp,
    // MSVC, AVX2), ready for the day the fence exists, and refuses at run time
    std::hint::black_box(false)
}

/// The memory pressure level macOS reports: 1 normal, 2 warn, 4 critical.
fn pressure_level() -> i32 {
    #[cfg(target_os = "macos")]
    {
        let mut v: libc::c_int = 0;
        let mut len = std::mem::size_of::<libc::c_int>();
        let name = c"kern.memorystatus_vm_pressure_level";
        // SAFETY: a valid name, an int-sized out buffer and its length.
        let rc = unsafe {
            libc::sysctlbyname(
                name.as_ptr(),
                (&raw mut v).cast(),
                &raw mut len,
                std::ptr::null_mut(),
                0,
            )
        };
        if rc == 0 {
            return v;
        }
    }
    1
}

/// A simulated level for tests (debug builds only): the file named by `CORTEX_LLM_PRESSURE_FILE`
/// holding `warn` or `critical`.
fn simulated() -> bool {
    if !cfg!(debug_assertions) {
        return false;
    }
    std::env::var_os("CORTEX_LLM_PRESSURE_FILE")
        .and_then(|p| std::fs::read_to_string(p).ok())
        .is_some_and(|s| matches!(s.trim(), "warn" | "critical"))
}

/// End the process at memory pressure `warn` or higher, checked every 250 ms (spec 22 §4: "Ende
/// sofort bei Speicherdruck warn oder höher"; test 9: within 2 s). `_exit`: no exit handlers run —
/// the C++ destructors of the Metal device must not run under a generation in progress.
pub fn watch_pressure() {
    let _ = std::thread::Builder::new()
        .name("pressure".into())
        .spawn(|| loop {
            if pressure_level() >= 2 || simulated() {
                // SAFETY: ends the process at once; nothing of this process is used afterwards.
                unsafe { libc::_exit(0) };
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        });
}

/// The socket the service handed over as standard input (descriptor 0), if it is one.
#[cfg(unix)]
pub fn socket() -> Option<std::os::unix::net::UnixStream> {
    use cortex_llm::proto::SOCKET_FD;
    use std::os::fd::FromRawFd as _;
    use std::os::unix::net::UnixStream;
    // SAFETY: fstat on a descriptor number only reads its type.
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe { libc::fstat(SOCKET_FD, &raw mut st) } != 0
        || (st.st_mode & libc::S_IFMT) != libc::S_IFSOCK
    {
        return None;
    }
    // SAFETY: descriptor 0 is a socket this process owns from now on (the service passed it).
    Some(unsafe { UnixStream::from_raw_fd(SOCKET_FD) })
}

/// Try a TCP connection to 127.0.0.1:`port`: (refused by the sandbox, errno).
pub fn probe_tcp(port: u16) -> (bool, i32) {
    match std::net::TcpStream::connect(("127.0.0.1", port)) {
        Ok(_) => (false, 0),
        Err(e) => {
            let errno = e.raw_os_error().unwrap_or(-1);
            (errno == libc::EPERM, errno)
        }
    }
}
