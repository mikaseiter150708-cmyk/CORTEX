//! System calls of [`super`] (`models.rs`, spec 22 §3, §5): free disk space, free memory, the Time
//! Machine exclusion of a model file, and Apple silicon. Each is a safe wrapper around one call.
#![allow(
    unsafe_code,
    reason = "statvfs, host_statistics64, setxattr and sysctl have no safe wrapper in the dependencies"
)]

#[cfg(target_os = "macos")]
use std::ffi::CString;
#[cfg(target_os = "macos")]
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;

/// Bytes free for this user on the volume of `path`.
#[cfg(windows)]
#[must_use]
pub fn free_disk(path: &Path) -> Option<u64> {
    cortex_sys::win::disk_free(path)
}

/// Bytes free for this user on the volume of `path`.
#[cfg(unix)]
#[must_use]
pub fn free_disk(path: &Path) -> Option<u64> {
    #[cfg(not(target_os = "macos"))]
    use std::os::unix::ffi::OsStrExt as _;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: a valid C path and a zeroed out struct the call fills.
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &raw mut st) } != 0 {
        return None;
    }
    Some(u64::from(st.f_bavail).saturating_mul(st.f_frsize))
}

/// Memory macOS can give right now without swapping (spec 22 §5, `host_statistics64`: "frei +
/// entfernbar"): free pages, purgeable pages, and the inactive and speculative pages the kernel takes
/// back first. macOS keeps almost no page free by design, so free pages alone would always say no
/// (D-075).
#[cfg(target_os = "macos")]
#[must_use]
pub fn free_memory() -> Option<u64> {
    #[allow(
        deprecated,
        reason = "libc marks the mach calls deprecated in favour of another crate"
    )]
    // SAFETY: the host port of this task; a struct of the size the count names.
    unsafe {
        let mut info: libc::vm_statistics64 = std::mem::zeroed();
        let mut count = libc::HOST_VM_INFO64_COUNT;
        let rc = libc::host_statistics64(
            libc::mach_host_self(),
            libc::HOST_VM_INFO64,
            (&raw mut info).cast(),
            &raw mut count,
        );
        if rc != 0 {
            return None;
        }
        let page = u64::try_from(libc::sysconf(libc::_SC_PAGESIZE)).ok()?;
        let pages = u64::from(info.free_count)
            + u64::from(info.purgeable_count)
            + u64::from(info.inactive_count)
            + u64::from(info.speculative_count);
        Some(pages.saturating_mul(page))
    }
}

/// Windows: the available physical memory (`GlobalMemoryStatusEx`).
#[cfg(windows)]
#[must_use]
pub fn free_memory() -> Option<u64> {
    cortex_sys::win::memory().map(|(_, avail)| avail)
}

/// Neither macOS nor Windows: unknown.
#[cfg(not(any(target_os = "macos", windows)))]
#[must_use]
pub fn free_memory() -> Option<u64> {
    None
}

#[cfg(target_os = "macos")]
/// The binary property list of the string `com.apple.backupd`, the value `NSURLIsExcludedFromBackupKey`
/// writes into the extended attribute below.
const BACKUPD_PLIST: [u8; 61] = [
    b'b', b'p', b'l', b'i', b's', b't', b'0', b'0', // header
    0x5F, 0x10, 0x11, // ASCII string, length as an int object: 17
    b'c', b'o', b'm', b'.', b'a', b'p', b'p', b'l', b'e', b'.', b'b', b'a', b'c', b'k', b'u', b'p',
    b'd', // the string
    0x08, // offset table: object 0 at byte 8
    0, 0, 0, 0, 0, 0, // trailer: unused
    1, 1, // offset size, reference size
    0, 0, 0, 0, 0, 0, 0, 1, // objects
    0, 0, 0, 0, 0, 0, 0, 0, // top object
    0, 0, 0, 0, 0, 0, 0, 28, // offset table at byte 28
];

/// The extended attribute Time Machine reads for a sticky exclusion.
#[cfg(target_os = "macos")]
pub const BACKUP_XATTR: &str = "com.apple.metadata:com_apple_backup_excludeItem";

/// Exclude `path` from Time Machine (what `NSURLIsExcludedFromBackupKey` does). `false`: it failed.
#[cfg(target_os = "macos")]
#[must_use]
pub fn exclude_from_backup(path: &Path) -> bool {
    let (Ok(p), Ok(name)) = (
        CString::new(path.as_os_str().as_bytes()),
        CString::new(BACKUP_XATTR),
    ) else {
        return false;
    };
    // SAFETY: valid C strings and a buffer with its length.
    let rc = unsafe {
        libc::setxattr(
            p.as_ptr(),
            name.as_ptr(),
            BACKUPD_PLIST.as_ptr().cast(),
            BACKUPD_PLIST.len(),
            0,
            0,
        )
    };
    rc == 0
}

/// Not macOS: nothing to do.
#[cfg(not(target_os = "macos"))]
#[must_use]
pub fn exclude_from_backup(_path: &Path) -> bool {
    true
}

/// Is the exclusion attribute on `path`?
#[cfg(target_os = "macos")]
#[must_use]
pub fn is_excluded_from_backup(path: &Path) -> bool {
    let (Ok(p), Ok(name)) = (
        CString::new(path.as_os_str().as_bytes()),
        CString::new(BACKUP_XATTR),
    ) else {
        return false;
    };
    let mut buf = [0u8; 128];
    // SAFETY: valid C strings and a buffer with its length.
    let n = unsafe {
        libc::getxattr(
            p.as_ptr(),
            name.as_ptr(),
            buf.as_mut_ptr().cast(),
            buf.len(),
            0,
            0,
        )
    };
    usize::try_from(n).is_ok_and(|n| buf[..n] == BACKUPD_PLIST)
}

/// Not macOS.
#[cfg(not(target_os = "macos"))]
#[must_use]
pub fn is_excluded_from_backup(_path: &Path) -> bool {
    false
}

/// Does this Mac have Apple silicon? `hw.optional.arm64` is 1 there — also for a process that runs
/// translated (an Intel build under Rosetta).
#[must_use]
pub fn apple_silicon() -> bool {
    #[cfg(target_os = "macos")]
    {
        let mut v: libc::c_int = 0;
        let mut len = std::mem::size_of::<libc::c_int>();
        // SAFETY: a valid name, an int-sized buffer and its length.
        let rc = unsafe {
            libc::sysctlbyname(
                c"hw.optional.arm64".as_ptr(),
                (&raw mut v).cast(),
                &raw mut len,
                std::ptr::null_mut(),
                0,
            )
        };
        rc == 0 && v == 1
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// Installed memory (`hw.memsize`).
#[must_use]
pub fn mem_bytes() -> Option<u64> {
    #[cfg(target_os = "macos")]
    {
        let mut v: u64 = 0;
        let mut len = std::mem::size_of::<u64>();
        // SAFETY: a valid name, a u64-sized buffer and its length.
        let rc = unsafe {
            libc::sysctlbyname(
                c"hw.memsize".as_ptr(),
                (&raw mut v).cast(),
                &raw mut len,
                std::ptr::null_mut(),
                0,
            )
        };
        (rc == 0).then_some(v)
    }
    #[cfg(windows)]
    {
        cortex_sys::win::memory().map(|(total, _)| total)
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        None
    }
}
