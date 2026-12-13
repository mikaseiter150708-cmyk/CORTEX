//! The macOS calls behind [`super`] (`peer.rs`, D-113): who is at the other end of the app's
//! connection to the service. The audit token of the peer (`LOCAL_PEERTOKEN`) names one running
//! image; its code-signing state and code hash are read against that token (`csops_audittoken`,
//! which fails once the image is gone), its code requirement through
//! `SecCodeCopyGuestWithAttributes` with the token, its start time with `proc_pidinfo` and its
//! program with `proc_pidpath`. Every unsafe call of the shell lives under `src/ffi/` (spec 01 §4.3).
#![allow(
    unsafe_code,
    reason = "system calls of macOS that have no safe wrapper in the dependencies"
)]

use super::Facts;
use std::ffi::c_void;
use std::os::fd::RawFd;

fn peer_token(fd: RawFd) -> Option<[u32; 8]> {
    let mut v = [0u32; 8];
    let mut len = libc::socklen_t::try_from(std::mem::size_of::<[u32; 8]>()).ok()?;
    // SAFETY: `v` is 32 writable bytes, `len` says so; the kernel writes at most `len` bytes.
    let rc = unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_LOCAL,
            libc::LOCAL_PEERTOKEN,
            v.as_mut_ptr().cast::<c_void>(),
            &raw mut len,
        )
    };
    (rc == 0 && usize::try_from(len).ok() == Some(std::mem::size_of::<[u32; 8]>())).then_some(v)
}

extern "C" {
    /// `<sys/codesign.h>`: the code-signing state of a process, checked against the audit token.
    fn csops_audittoken(
        pid: libc::pid_t,
        ops: libc::c_uint,
        useraddr: *mut c_void,
        usersize: libc::size_t,
        token: *const [u32; 8],
    ) -> libc::c_int;
}

fn cs_flags(token: [u32; 8]) -> Option<u32> {
    let pid = libc::pid_t::try_from(token[5]).ok()?;
    let mut flags: u32 = 0;
    // SAFETY: `flags` is 4 writable bytes, the size passed; the token is 32 readable bytes.
    let rc = unsafe {
        csops_audittoken(
            pid,
            0, // CS_OPS_STATUS
            std::ptr::from_mut(&mut flags).cast::<c_void>(),
            std::mem::size_of::<u32>(),
            &raw const token,
        )
    };
    (rc == 0).then_some(flags)
}

fn cdhash(token: [u32; 8]) -> Option<String> {
    use std::fmt::Write as _;
    let pid = libc::pid_t::try_from(token[5]).ok()?;
    let mut hash = [0u8; 20];
    // SAFETY: `hash` is 20 writable bytes, the size passed; the token is 32 readable bytes.
    let rc = unsafe {
        csops_audittoken(
            pid,
            5, // CS_OPS_CDHASH
            hash.as_mut_ptr().cast::<c_void>(),
            hash.len(),
            &raw const token,
        )
    };
    (rc == 0 && hash != [0u8; 20]).then(|| {
        hash.iter().fold(String::with_capacity(40), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
    })
}

pub fn start(pid: i32) -> Option<(u64, u64)> {
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::zeroed();
    let size = i32::try_from(std::mem::size_of::<libc::proc_bsdinfo>()).ok()?;
    // SAFETY: the buffer is a `proc_bsdinfo` of `size` bytes, the layout this flavor writes.
    let n = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast::<c_void>(),
            size,
        )
    };
    if n != size {
        return None;
    }
    // SAFETY: the kernel filled all `size` bytes.
    let i = unsafe { info.assume_init() };
    Some((i.pbi_start_tvsec, i.pbi_start_tvusec))
}

fn path(pid: i32) -> Option<std::path::PathBuf> {
    let mut buf = vec![0u8; 4 * 1024]; // PROC_PIDPATHINFO_MAXSIZE
    let cap = u32::try_from(buf.len()).ok()?;
    // SAFETY: `buf` is `cap` writable bytes.
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast::<c_void>(), cap) };
    let n = usize::try_from(n).ok().filter(|n| *n > 0)?;
    buf.truncate(n);
    let p: std::ffi::OsString = std::os::unix::ffi::OsStringExt::from_vec(buf);
    std::fs::canonicalize(std::path::PathBuf::from(p)).ok()
}

fn meets(token: [u32; 8], req: &str) -> bool {
    use core_foundation::base::TCFType as _;
    use security_framework::os::macos::code_signing::{
        Flags, GuestAttributes, SecCode, SecRequirement,
    };
    use std::str::FromStr as _;
    let Ok(requirement) = SecRequirement::from_str(req) else {
        return false;
    };
    let mut attrs = GuestAttributes::new();
    let bytes: Vec<u8> = token.iter().flat_map(|w| w.to_ne_bytes()).collect();
    let data = core_foundation::data::CFData::from_buffer(&bytes);
    attrs.set_audit_token(data.as_concrete_TypeRef());
    let Ok(code) = SecCode::copy_guest_with_attribues(None, &attrs, Flags::NONE) else {
        return false;
    };
    code.check_validity(Flags::NONE, &requirement).is_ok()
}

/// The facts of the peer of the connection `fd`; `team` is the requirement to check (team build).
/// "Current" is asked last: every fact above belongs to the image the token named.
pub fn facts(fd: RawFd, team: Option<&str>) -> Facts {
    let Some(t) = peer_token(fd) else {
        return Facts::default();
    };
    // audit_token_to_euid: word 1; audit_token_to_pid: word 5
    let pid = i32::try_from(t[5]).ok();
    let mut f = Facts {
        uid: Some(t[1]),
        pid: pid.and_then(|p| u32::try_from(p).ok()),
        start: pid.and_then(start),
        cdhash: cdhash(t),
        flags: cs_flags(t),
        path: pid.and_then(path),
        team_ok: team.is_some_and(|r| meets(t, r)),
        current: false,
    };
    f.current = cs_flags(t).is_some();
    f
}
