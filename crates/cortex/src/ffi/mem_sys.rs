//! The macOS system calls behind [`super`]: `libproc` (process list, paths, `proc_pid_rusage`),
//! `sysctl` (arguments and environment of our own processes), the responsible-process lookup,
//! malloc zones and the memory-pressure source of libdispatch. Like everything unsafe of the
//! service it lives under `src/ffi/` (spec 01 §4.3); each function is a safe wrapper around one call.
#![allow(
    unsafe_code,
    reason = "system calls of macOS that have no safe wrapper in the dependencies"
)]

#[cfg(target_os = "macos")]
use std::ffi::c_void;

/// Memory pressure as macOS reports it (20 §3.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// No pressure.
    Normal,
    /// "warn": caches go, `SQLite` shrinks.
    Warn,
    /// "critical": also background jobs wait.
    Critical,
}

impl Level {
    /// `normal` | `warn` | `critical`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Warn => "warn",
            Self::Critical => "critical",
        }
    }
    /// From its name.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "normal" => Some(Self::Normal),
            "warn" => Some(Self::Warn),
            "critical" => Some(Self::Critical),
            _ => None,
        }
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::{c_void, Level};
    use std::sync::OnceLock;

    /// `phys_footprint` of a process in bytes: the number Activity Monitor shows as "Memory".
    pub fn footprint(pid: i32) -> Option<u64> {
        let mut info = std::mem::MaybeUninit::<libc::rusage_info_v2>::zeroed();
        // SAFETY: the buffer is a `rusage_info_v2` and flavor 2 asks for exactly that layout.
        let rc = unsafe {
            libc::proc_pid_rusage(
                pid,
                libc::RUSAGE_INFO_V2,
                info.as_mut_ptr().cast::<libc::rusage_info_t>(),
            )
        };
        if rc != 0 {
            return None;
        }
        // SAFETY: the call succeeded and filled the structure (it was zeroed before).
        Some(unsafe { info.assume_init() }.ri_phys_footprint)
    }

    /// Every process id of this Mac.
    pub fn pids() -> Vec<i32> {
        // SAFETY: a null buffer of size 0 only asks for the count.
        let n = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
        let Ok(n) = usize::try_from(n) else {
            return Vec::new();
        };
        let mut buf = vec![0i32; n + 64];
        let bytes = i32::try_from(buf.len() * std::mem::size_of::<i32>()).unwrap_or(i32::MAX);
        // SAFETY: the buffer is `bytes` bytes long and holds `pid_t` values.
        let got = unsafe { libc::proc_listallpids(buf.as_mut_ptr().cast::<c_void>(), bytes) };
        buf.truncate(usize::try_from(got).unwrap_or(0));
        buf.retain(|p| *p > 0);
        buf
    }

    /// Path of the program a process runs. `None` for processes of other users.
    pub fn path(pid: i32) -> Option<String> {
        const MAX: usize = 4096; // PROC_PIDPATHINFO_MAXSIZE
        let mut buf = vec![0u8; MAX];
        // SAFETY: the buffer is `MAX` bytes long, as the size argument says.
        let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast::<c_void>(), 4096) };
        let n = usize::try_from(n).ok().filter(|n| *n > 0)?;
        buf.truncate(n);
        String::from_utf8(buf).ok()
    }

    /// Arguments and environment of a process of this user (`KERN_PROCARGS2`).
    pub fn command(pid: i32) -> Option<(Vec<String>, Vec<String>)> {
        let mut size: usize = 0;
        let mut mib = [libc::CTL_KERN, libc::KERN_ARGMAX];
        let mut argmax: libc::c_int = 0;
        let mut len = std::mem::size_of::<libc::c_int>();
        // SAFETY: `argmax` is a c_int and `len` is its size.
        let rc = unsafe {
            libc::sysctl(
                mib.as_mut_ptr(),
                2,
                std::ptr::from_mut(&mut argmax).cast::<c_void>(),
                &raw mut len,
                std::ptr::null_mut(),
                0,
            )
        };
        if rc == 0 {
            size = usize::try_from(argmax).unwrap_or(0);
        }
        if size == 0 {
            size = 1024 * 1024;
        }
        let mut buf = vec![0u8; size];
        let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
        // SAFETY: the buffer is `size` bytes long; the kernel writes at most that and sets `size`.
        let rc = unsafe {
            libc::sysctl(
                mib.as_mut_ptr(),
                3,
                buf.as_mut_ptr().cast::<c_void>(),
                &raw mut size,
                std::ptr::null_mut(),
                0,
            )
        };
        if rc != 0 || size < 4 || size > buf.len() {
            return None;
        }
        buf.truncate(size);
        super::parse_procargs(&buf)
    }

    /// The process macOS holds responsible for `pid` (the app a WebKit helper belongs to).
    pub fn responsible(pid: i32) -> Option<i32> {
        type Lookup = unsafe extern "C" fn(libc::pid_t) -> libc::pid_t;
        static SYMBOL: OnceLock<usize> = OnceLock::new();
        let addr = *SYMBOL.get_or_init(|| {
            // SAFETY: looks a symbol up by a NUL-terminated name; the result is only compared and
            // called below when it is not null.
            unsafe {
                libc::dlsym(
                    libc::RTLD_DEFAULT,
                    c"responsibility_get_pid_responsible_for_pid".as_ptr(),
                ) as usize
            }
        });
        if addr == 0 {
            return None;
        }
        // SAFETY: the symbol exists in libSystem with this signature (pid in, pid out); it is the
        // call Activity Monitor's grouping and `scripts/ram_family.py` use.
        let found = unsafe {
            let f = std::mem::transmute::<usize, Lookup>(addr);
            f(pid)
        };
        (found > 0).then_some(found)
    }

    unsafe extern "C" {
        fn malloc_zone_pressure_relief(zone: *mut libc::malloc_zone_t, goal: usize) -> usize;
    }

    /// Ask the allocator to hand its free pages back to the system. Returns the bytes it names.
    pub fn release_free_memory() -> u64 {
        // SAFETY: a null zone means every zone, goal 0 means as much as possible; the call only
        // touches memory the allocator holds as free.
        let n = unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
        u64::try_from(n).unwrap_or(0)
    }

    /// Heap of this process: bytes in use and bytes the allocator holds for them.
    pub fn heap() -> (u64, u64) {
        let mut st = std::mem::MaybeUninit::<libc::malloc_statistics_t>::zeroed();
        // SAFETY: a null zone sums all zones into the structure given.
        unsafe { libc::malloc_zone_statistics(std::ptr::null_mut(), st.as_mut_ptr()) };
        // SAFETY: zeroed before the call, so every field holds a number.
        let st = unsafe { st.assume_init() };
        (
            u64::try_from(st.size_in_use).unwrap_or(0),
            u64::try_from(st.size_allocated).unwrap_or(0),
        )
    }

    #[repr(C)]
    struct SourceType {
        _opaque: [u8; 0],
    }

    unsafe extern "C" {
        static _dispatch_source_type_memorypressure: SourceType;
        fn dispatch_get_global_queue(identifier: isize, flags: usize) -> *mut c_void;
        fn dispatch_source_create(
            kind: *const SourceType,
            handle: usize,
            mask: usize,
            queue: *mut c_void,
        ) -> *mut c_void;
        fn dispatch_set_context(object: *mut c_void, context: *mut c_void);
        fn dispatch_source_set_event_handler_f(
            source: *mut c_void,
            handler: extern "C" fn(*mut c_void),
        );
        fn dispatch_source_get_data(source: *mut c_void) -> usize;
        fn dispatch_resume(object: *mut c_void);
    }

    const NORMAL: usize = 0x01;
    const WARN: usize = 0x02;
    const CRITICAL: usize = 0x04;

    struct Watch {
        source: *mut c_void,
        tell: Box<dyn Fn(Level) + Send + Sync>,
    }

    extern "C" fn fired(context: *mut c_void) {
        // SAFETY: the context is the `Watch` leaked in `watch_pressure`; it lives as long as the
        // process and is only read here.
        let watch = unsafe { &*context.cast::<Watch>() };
        // SAFETY: the source is the one this handler belongs to.
        let data = unsafe { dispatch_source_get_data(watch.source) };
        let level = if data & CRITICAL != 0 {
            Level::Critical
        } else if data & WARN != 0 {
            Level::Warn
        } else {
            Level::Normal
        };
        (watch.tell)(level);
    }

    /// Listen to `DISPATCH_SOURCE_TYPE_MEMORYPRESSURE` for the rest of the process's life. `tell`
    /// is called on a system thread with every change of the level and must return quickly.
    pub fn watch_pressure(tell: impl Fn(Level) + Send + Sync + 'static) -> bool {
        // SAFETY: the calls follow the documented order (create, context, handler, resume) with a
        // source created here; the context is a leaked box that is never freed, so the handler can
        // always read it.
        unsafe {
            let queue = dispatch_get_global_queue(0, 0);
            let source = dispatch_source_create(
                &raw const _dispatch_source_type_memorypressure,
                0,
                NORMAL | WARN | CRITICAL,
                queue,
            );
            if source.is_null() {
                return false;
            }
            let watch = Box::into_raw(Box::new(Watch {
                source,
                tell: Box::new(tell),
            }));
            dispatch_set_context(source, watch.cast::<c_void>());
            dispatch_source_set_event_handler_f(source, fired);
            dispatch_resume(source);
        }
        true
    }
}

#[cfg(target_os = "macos")]
pub use mac::{
    command, footprint, heap, path, pids, release_free_memory, responsible, watch_pressure,
};

/// Other systems: nothing is measured (CORTEX is a Mac app; this keeps the crate building).
#[cfg(not(target_os = "macos"))]
mod other {
    use super::Level;
    /// Not measured here.
    pub fn footprint(_pid: i32) -> Option<u64> {
        None
    }
    /// Not listed here.
    pub fn pids() -> Vec<i32> {
        Vec::new()
    }
    /// The program of a process (Windows: `QueryFullProcessImageNameW`).
    pub fn path(pid: i32) -> Option<String> {
        #[cfg(windows)]
        {
            cortex_sys::win::exe_path(u32::try_from(pid).ok()?)
        }
        #[cfg(not(windows))]
        {
            let _ = pid;
            None
        }
    }
    /// Not known here.
    pub fn command(_pid: i32) -> Option<(Vec<String>, Vec<String>)> {
        None
    }
    /// Not known here.
    pub fn responsible(_pid: i32) -> Option<i32> {
        None
    }
    /// Nothing to release here.
    pub fn release_free_memory() -> u64 {
        0
    }
    /// Not measured here.
    pub fn heap() -> (u64, u64) {
        (0, 0)
    }
    /// No signal here.
    pub fn watch_pressure(_tell: impl Fn(Level) + Send + Sync + 'static) -> bool {
        false
    }
}

#[cfg(not(target_os = "macos"))]
pub use other::{
    command, footprint, heap, path, pids, release_free_memory, responsible, watch_pressure,
};

/// [`parse_procargs`] for the caller detection (spec 23 §2).
#[cfg_attr(windows, allow(dead_code, reason = "macOS's KERN_PROCARGS2 layout"))]
pub fn split_procargs(buf: &[u8]) -> Option<(Vec<String>, Vec<String>)> {
    parse_procargs(buf)
}

/// Split a `KERN_PROCARGS2` buffer: `argc`, the program path, padding, `argc` arguments, then the
/// environment up to the first empty string.
#[cfg_attr(windows, allow(dead_code, reason = "macOS's KERN_PROCARGS2 layout"))]
fn parse_procargs(buf: &[u8]) -> Option<(Vec<String>, Vec<String>)> {
    let count = usize::try_from(i32::from_ne_bytes(buf.get(..4)?.try_into().ok()?)).ok()?;
    let mut parts = buf.get(4..)?.split(|b| *b == 0);
    parts.next()?; // the program path
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let mut rest = parts.skip_while(|s| s.is_empty());
    let mut args = Vec::with_capacity(count);
    for _ in 0..count {
        args.push(text(rest.next()?));
    }
    let env = rest.take_while(|s| !s.is_empty()).map(text).collect();
    Some((args, env))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn procargs_are_split_into_arguments_and_environment() {
        let mut b = 3i32.to_ne_bytes().to_vec();
        b.extend_from_slice(b"/Applications/x/cortex\0\0\0\0");
        b.extend_from_slice(b"cortex\0daemon\0\0"); // the third argument is an empty string
        b.extend_from_slice(b"CORTEX_HOME=/tmp/r h\0HOME=/Users/x\0\0\0junk");
        let (args, env) = parse_procargs(&b).unwrap();
        assert_eq!(args, vec!["cortex", "daemon", ""]);
        assert_eq!(env, vec!["CORTEX_HOME=/tmp/r h", "HOME=/Users/x"]);
        assert!(parse_procargs(&[1, 0]).is_none());
        assert!(parse_procargs(&9i32.to_ne_bytes()).is_none());
    }

    #[test]
    fn level_names_round_trip() {
        for l in [Level::Normal, Level::Warn, Level::Critical] {
            assert_eq!(Level::parse(l.name()), Some(l));
        }
        assert_eq!(Level::parse("panic"), None);
        assert!(Level::Critical > Level::Warn && Level::Warn > Level::Normal);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn this_process_is_found_and_measured() {
        let me = i32::try_from(std::process::id()).unwrap();
        assert!(pids().contains(&me));
        let fp = footprint(me).unwrap();
        assert!(fp > 100_000, "phys_footprint of a test process: {fp}");
        assert!(path(me).unwrap().contains("cortex"));
        let (args, env) = command(me).unwrap();
        assert!(args.first().is_some_and(|a| a.contains("cortex")));
        assert!(env.iter().any(|e| e.starts_with("PATH=")));
        // a process is responsible for itself or has a responsible ancestor
        assert!(responsible(me).is_some());
        let (in_use, allocated) = heap();
        assert!(in_use > 0 && allocated >= in_use);
        assert!(footprint(-1).is_none());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn freed_memory_goes_back_to_the_system() {
        let me = i32::try_from(std::process::id()).unwrap();
        // many small blocks, touched, then freed: the allocator keeps their pages
        let blocks: Vec<Vec<u8>> = (0..40_000u32)
            .map(|i| vec![u8::try_from(i % 251).unwrap(); 2_000])
            .collect();
        let with = footprint(me).unwrap();
        drop(blocks);
        release_free_memory();
        let after = footprint(me).unwrap();
        assert!(
            after + 40 * 1024 * 1024 < with,
            "80 MB were freed; footprint {with} -> {after}"
        );
    }
}
