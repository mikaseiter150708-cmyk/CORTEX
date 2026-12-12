//! The macOS calls behind [`super`] (spec 23 §2, D-069): who is at the other end of a socket
//! connection (`LOCAL_PEERPID`, `LOCAL_PEERTOKEN`; for TCP the process holding the other end, found
//! through `proc_pidfdinfo(PROC_PIDFDSOCKETINFO)`), a process's parent, flags, terminal and session
//! (`proc_pidinfo(PROC_PIDTBSDINFO)`, `getsid`), the processes of a user (`proc_listpids`), what its
//! stdin and stdout are (`proc_pidfdinfo`), its environment (`KERN_PROCARGS2`), whether its code
//! signature meets a requirement (`SecCodeCopyGuestWithAttributes` + `SecCodeCheckValidity`, by
//! audit token only) and the kernel's code-signing flags of the image an audit token names
//! (`csops_audittoken`: hardened runtime, no `get-task-allow`, not being debugged). Like everything
//! unsafe of the service it lives under `src/ffi/` (spec 01 §4.3); each function is a safe wrapper
//! around one call.
#![allow(
    unsafe_code,
    reason = "system calls of macOS that have no safe wrapper in the dependencies"
)]

/// What the kernel says about a process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bsd {
    /// Parent pid.
    pub ppid: i32,
    /// Real uid.
    pub uid: u32,
    /// The process has a controlling terminal (`PROC_FLAG_CONTROLT`).
    pub ctty: bool,
    /// Device of the controlling terminal (`e_tdev`).
    pub tdev: u32,
    /// Start time (seconds, microseconds): with the pid it names one process, not a reused pid.
    pub start: (u64, u64),
}

/// `PROC_FLAG_CONTROLT` of `<sys/proc_info.h>` (the process has a controlling terminal).
#[cfg(target_os = "macos")]
const PROC_FLAG_CONTROLT: u32 = 0x80;
/// `PROC_PIDFDVNODEPATHINFO` of `<sys/proc_info.h>`.
#[cfg(target_os = "macos")]
const PROC_PIDFDVNODEPATHINFO: i32 = 2;

#[cfg(target_os = "macos")]
mod mac {
    use super::{Bsd, PROC_FLAG_CONTROLT, PROC_PIDFDVNODEPATHINFO};
    use std::ffi::c_void;
    use std::os::fd::RawFd;

    fn sockopt<T: Copy + Default>(fd: RawFd, opt: libc::c_int) -> Option<T> {
        let mut v = T::default();
        let mut len = libc::socklen_t::try_from(std::mem::size_of::<T>()).ok()?;
        // SAFETY: `v` is a plain value of `len` bytes; the kernel writes at most `len` bytes.
        let rc = unsafe {
            libc::getsockopt(
                fd,
                libc::SOL_LOCAL,
                opt,
                std::ptr::from_mut(&mut v).cast::<c_void>(),
                &raw mut len,
            )
        };
        (rc == 0 && usize::try_from(len).ok() == Some(std::mem::size_of::<T>())).then_some(v)
    }

    /// Pid of the process at the other end of a Unix socket (`LOCAL_PEERPID`: the process that
    /// connected, not a delegate it names).
    pub fn peer_pid(fd: RawFd) -> Option<i32> {
        sockopt::<libc::pid_t>(fd, libc::LOCAL_PEERPID).filter(|p| *p > 0)
    }

    /// Audit token of the peer (`LOCAL_PEERTOKEN`): names the process even if its pid is reused.
    pub fn peer_token(fd: RawFd) -> Option<[u32; 8]> {
        sockopt::<[u32; 8]>(fd, libc::LOCAL_PEERTOKEN)
    }

    /// Parent, uid, terminal and start time of a process.
    pub fn bsd(pid: i32) -> Option<Bsd> {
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
        Some(Bsd {
            ppid: i32::try_from(i.pbi_ppid).ok()?,
            uid: i.pbi_uid,
            ctty: i.pbi_flags & PROC_FLAG_CONTROLT != 0,
            tdev: i.e_tdev,
            start: (i.pbi_start_tvsec, i.pbi_start_tvusec),
        })
    }

    /// `struct proc_fileinfo` of `<sys/proc_info.h>`.
    #[repr(C)]
    #[derive(Clone, Copy)]
    #[allow(clippy::struct_field_names, reason = "the names of <sys/proc_info.h>")]
    struct ProcFileInfo {
        fi_openflags: u32,
        fi_status: u32,
        fi_offset: libc::off_t,
        fi_type: i32,
        fi_guardflags: u32,
    }

    /// `struct vnode_fdinfowithpath` of `<sys/proc_info.h>`.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct VnodeFdInfoWithPath {
        pfi: ProcFileInfo,
        pvip: libc::vnode_info_path,
    }

    /// The device a file descriptor of `pid` is open on, when it is a character device (a
    /// terminal is one).
    pub fn fd_rdev(pid: i32, fd: i32) -> Option<u32> {
        let mut info = std::mem::MaybeUninit::<VnodeFdInfoWithPath>::zeroed();
        let size = i32::try_from(std::mem::size_of::<VnodeFdInfoWithPath>()).ok()?;
        // SAFETY: the buffer has the layout and size of the flavor's struct.
        let n = unsafe {
            libc::proc_pidfdinfo(
                pid,
                fd,
                PROC_PIDFDVNODEPATHINFO,
                info.as_mut_ptr().cast::<c_void>(),
                size,
            )
        };
        if n != size {
            return None;
        }
        // SAFETY: the kernel filled all `size` bytes.
        let i = unsafe { info.assume_init() };
        let st = i.pvip.vip_vi.vi_stat;
        // S_IFCHR
        (u32::from(st.vst_mode) & 0o170_000 == 0o020_000).then_some(st.vst_rdev)
    }

    /// Arguments and environment of a process of this user (`KERN_PROCARGS2`), read into a buffer
    /// of at most 256 KiB. `None` if the kernel refuses or the buffer was too small (then the
    /// environment cannot be known in full).
    pub fn command(pid: i32) -> Option<(Vec<String>, Vec<String>)> {
        const MAX: usize = 256 * 1024;
        let mut buf = vec![0u8; MAX];
        let mut size = MAX;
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
        if rc != 0 || !(4..MAX).contains(&size) {
            return None;
        }
        buf.truncate(size);
        crate::mem::sys::split_procargs(&buf)
    }

    /// Does the running code named by an audit token meet the code requirement `req` (07 §2.2.1,
    /// 23 §2 point 1)? Dynamic validation: the code on disk and in memory must be intact and signed
    /// as `req` says. Only an audit token names an image: without one there is no answer (a bare
    /// pid may have been reused or `exec`ed since the connection was made, D-069); `_pid` is kept
    /// for the callers' logs.
    pub fn meets(token: Option<[u32; 8]>, _pid: i32, req: &str) -> bool {
        use core_foundation::base::TCFType as _;
        use security_framework::os::macos::code_signing::{
            Flags, GuestAttributes, SecCode, SecRequirement,
        };
        use std::str::FromStr as _;
        let Some(t) = token else {
            return false;
        };
        let Ok(requirement) = SecRequirement::from_str(req) else {
            return false;
        };
        let mut attrs = GuestAttributes::new();
        let bytes: Vec<u8> = t.iter().flat_map(|w| w.to_ne_bytes()).collect();
        let data = core_foundation::data::CFData::from_buffer(&bytes);
        attrs.set_audit_token(data.as_concrete_TypeRef());
        let Ok(code) = SecCode::copy_guest_with_attribues(None, &attrs, Flags::NONE) else {
            return false;
        };
        code.check_validity(Flags::NONE, &requirement).is_ok()
    }

    /// Does the program file at `path` meet the code requirement `req` (static validation of the
    /// file on disk: the signature and every page of the code)?
    pub fn file_meets(path: &str, req: &str) -> bool {
        use security_framework::os::macos::code_signing::{Flags, SecRequirement, SecStaticCode};
        use std::str::FromStr as _;
        let Ok(requirement) = SecRequirement::from_str(req) else {
            return false;
        };
        let Some(url) = core_foundation::url::CFURL::from_path(path, false) else {
            return false;
        };
        let Ok(code) = SecStaticCode::from_path(&url, Flags::NONE) else {
            return false;
        };
        code.check_validity(Flags::NONE, &requirement).is_ok()
    }

    extern "C" {
        /// `<sys/codesign.h>`: the code-signing state of a process, checked against the audit
        /// token (fails when the token's image is gone, e.g. after an `exec`).
        fn csops_audittoken(
            pid: libc::pid_t,
            ops: libc::c_uint,
            useraddr: *mut c_void,
            usersize: libc::size_t,
            token: *const [u32; 8],
        ) -> libc::c_int;
    }

    /// The kernel's code-signing flags (`CS_OPS_STATUS`) of the image `token` names, `None` when
    /// that image is not running any more (the token is stale: the process `exec`ed or ended).
    pub fn cs_flags(token: [u32; 8]) -> Option<u32> {
        // the pid is the sixth word of an audit token (`audit_token_to_pid`)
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

    /// The code directory hash (`CS_OPS_CDHASH`, 20 bytes, hex) of the image `token` names, `None`
    /// when that image is not running any more or has no signature. It names one build of one
    /// program: an ad-hoc signed app has no team, so this is what pins it (D-109).
    pub fn cdhash(token: [u32; 8]) -> Option<String> {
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
        (rc == 0 && hash != [0u8; 20]).then(|| hex::encode(hash))
    }

    /// The working folder of a process (`PROC_PIDVNODEPATHINFO`).
    pub fn cwd(pid: i32) -> Option<String> {
        let mut info = std::mem::MaybeUninit::<libc::proc_vnodepathinfo>::zeroed();
        let size = i32::try_from(std::mem::size_of::<libc::proc_vnodepathinfo>()).ok()?;
        // SAFETY: the buffer is a `proc_vnodepathinfo` of `size` bytes, the layout this flavor writes.
        let n = unsafe {
            libc::proc_pidinfo(
                pid,
                libc::PROC_PIDVNODEPATHINFO,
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
        let raw: Vec<u8> = i
            .pvi_cdir
            .vip_path
            .iter()
            .flatten()
            .take_while(|c| **c != 0)
            .map(|c| c.to_ne_bytes()[0])
            .collect();
        String::from_utf8(raw).ok().filter(|s| !s.is_empty())
    }

    /// The session of a process (`getsid`): the pid of its session leader.
    pub fn sid(pid: i32) -> Option<i32> {
        // SAFETY: getsid takes a pid and returns a pid or -1; no memory is passed.
        let s = unsafe { libc::getsid(pid) };
        (s > 0).then_some(s)
    }

    /// `PROC_UID_ONLY` of `<sys/proc_info.h>`.
    const PROC_UID_ONLY: u32 = 4;

    /// The pids of the processes of user `uid`.
    pub fn pids_of(uid: u32) -> Vec<i32> {
        let mut buf = vec![0i32; 8192];
        let size = i32::try_from(buf.len() * std::mem::size_of::<i32>()).unwrap_or(0);
        // SAFETY: the buffer holds `size` bytes of pids; the kernel writes at most that and
        // returns the bytes it wrote.
        let n = unsafe {
            libc::proc_listpids(PROC_UID_ONLY, uid, buf.as_mut_ptr().cast::<c_void>(), size)
        };
        let count = usize::try_from(n).unwrap_or(0) / std::mem::size_of::<i32>();
        buf.truncate(count.min(buf.len()));
        buf.retain(|p| *p > 0);
        buf
    }

    /// The name of a terminal device (`ttys003`), from `devname`.
    pub fn tty_name(dev: u32) -> Option<String> {
        let d = libc::dev_t::try_from(dev).ok()?;
        // SAFETY: devname returns a pointer to a static buffer or null; it is copied at once.
        let p = unsafe { libc::devname(d, libc::S_IFCHR) };
        if p.is_null() {
            return None;
        }
        // SAFETY: a non-null result of devname is a NUL-terminated string.
        let s = unsafe { std::ffi::CStr::from_ptr(p) };
        Some(s.to_string_lossy().into_owned())
    }

    /// `PROC_PIDFDSOCKETINFO` of `<sys/proc_info.h>`.
    const PROC_PIDFDSOCKETINFO: i32 = 3;
    /// `sizeof(struct socket_fdinfo)`.
    const SOCKET_FDINFO: usize = 792;
    /// Offsets into `struct socket_fdinfo`: `psi.soi_kind`, then `psi.soi_proto.pri_in`'s
    /// `insi_fport` and `insi_lport` (`struct proc_fileinfo` is 24 bytes, `vinfo_stat` 136,
    /// `sockbuf_info` 24).
    const SOI_KIND: usize = 24 + 232;
    const INSI_FPORT: usize = 24 + 240;
    const INSI_LPORT: usize = 24 + 244;
    /// `SOCKINFO_TCP`.
    const SOCKINFO_TCP: i32 = 2;

    fn i32_at(b: &[u8], at: usize) -> Option<i32> {
        Some(i32::from_ne_bytes(b.get(at..at + 4)?.try_into().ok()?))
    }

    /// The (local port, remote port) of a TCP socket descriptor of `pid`, host order.
    pub fn tcp_ports(pid: i32, fd: i32) -> Option<(u16, u16)> {
        let mut buf = vec![0u8; SOCKET_FDINFO];
        let size = i32::try_from(SOCKET_FDINFO).ok()?;
        // SAFETY: the buffer is `size` bytes, the size of the flavor's struct.
        let n = unsafe {
            libc::proc_pidfdinfo(
                pid,
                fd,
                PROC_PIDFDSOCKETINFO,
                buf.as_mut_ptr().cast::<c_void>(),
                size,
            )
        };
        if n != size || i32_at(&buf, SOI_KIND)? != SOCKINFO_TCP {
            return None;
        }
        // the ports are kept in network order in the low 16 bits
        let port = |v: i32| u16::from_be(u16::try_from(v & 0xffff).unwrap_or(0));
        Some((
            port(i32_at(&buf, INSI_LPORT)?),
            port(i32_at(&buf, INSI_FPORT)?),
        ))
    }

    /// The process of user `uid` (not this one) holding the client end of a TCP connection to
    /// `127.0.0.1:server_port` from `peer_port`.
    pub fn tcp_peer_pid(uid: u32, peer_port: u16, server_port: u16) -> Option<i32> {
        let me = i32::try_from(std::process::id()).ok()?;
        for pid in pids_of(uid) {
            if pid == me {
                continue;
            }
            let mut fds = vec![
                libc::proc_fdinfo {
                    proc_fd: 0,
                    proc_fdtype: 0
                };
                1024
            ];
            let size = i32::try_from(fds.len() * std::mem::size_of::<libc::proc_fdinfo>()).ok()?;
            // SAFETY: the buffer holds `size` bytes of `proc_fdinfo`; the kernel returns the
            // bytes it wrote.
            let n = unsafe {
                libc::proc_pidinfo(
                    pid,
                    libc::PROC_PIDLISTFDS,
                    0,
                    fds.as_mut_ptr().cast::<c_void>(),
                    size,
                )
            };
            let count = usize::try_from(n).unwrap_or(0) / std::mem::size_of::<libc::proc_fdinfo>();
            for f in fds.iter().take(count) {
                if u32::try_from(libc::PROX_FDTYPE_SOCKET).ok() != Some(f.proc_fdtype) {
                    continue;
                }
                if tcp_ports(pid, f.proc_fd) == Some((peer_port, server_port)) {
                    return Some(pid);
                }
            }
        }
        None
    }
}

#[cfg(target_os = "macos")]
pub use mac::{
    bsd, cdhash, command, cs_flags, cwd, fd_rdev, file_meets, meets, peer_pid, peer_token, pids_of,
    sid, tcp_peer_pid, tty_name,
};

/// `CS_VALID`: the image's signature is valid.
pub const CS_VALID: u32 = 0x1;
/// `CS_GET_TASK_ALLOW`: other processes may take its task port (debugging, injection).
pub const CS_GET_TASK_ALLOW: u32 = 0x4;
/// `CS_RUNTIME`: the hardened runtime.
pub const CS_RUNTIME: u32 = 0x1_0000;
/// `CS_DEBUGGED`: a debugger is (or was) attached.
pub const CS_DEBUGGED: u32 = 0x1000_0000;
/// `CS_PLATFORM_BINARY`: part of macOS.
#[cfg(test)]
#[cfg_attr(
    not(target_os = "macos"),
    allow(dead_code, reason = "read by the macOS tests")
)]
pub const CS_PLATFORM_BINARY: u32 = 0x400_0000;

/// The running image `token` names is valid, hardened, not open to other processes' task ports
/// and not being debugged (D-069, finding 6: code injected into a build without the hardened runtime
/// would otherwise count as the app).
#[must_use]
pub fn hardened(token: Option<[u32; 8]>) -> bool {
    token.and_then(cs_flags).is_some_and(hardened_flags)
}

/// [`hardened`] on the flags alone.
#[must_use]
pub fn hardened_flags(f: u32) -> bool {
    f & CS_VALID != 0 && f & CS_RUNTIME != 0 && f & (CS_GET_TASK_ALLOW | CS_DEBUGGED) == 0
}

/// The image `token` names is still the one running under its pid (no `exec`, not ended).
#[must_use]
pub fn current(token: [u32; 8]) -> bool {
    cs_flags(token).is_some()
}

/// Windows (D-104): what the caller check can learn there. A process is named by its pid and start
/// time (the "token": `[1, pid, start low, start high, 0, 0, 0, 0]`); its parent and program come
/// from the process list; it has no terminal device, no session leader, no code-signing flags and
/// no readable arguments or environment (reading another process's memory is not done). So the
/// check finds known agents by their program and calls everything else a script; a person works
/// through the app (or a terminal the app allowed — not on Windows, which has no TTY to tie a grant
/// to).
#[cfg(windows)]
mod win {
    use super::Bsd;
    use cortex_sys::win;

    /// The stand-in for an audit token: marker 1, pid, start time.
    #[allow(clippy::cast_possible_truncation, reason = "the two halves of a u64")]
    pub fn peer_token_of(pid: i32) -> Option<[u32; 8]> {
        let p = u32::try_from(pid).ok()?;
        let start = win::start_time(p)?;
        Some([1, p, start as u32, (start >> 32) as u32, 0, 0, 0, 0])
    }
    /// Parent, user, start time of a process (no terminal).
    pub fn bsd(pid: i32) -> Option<Bsd> {
        let p = u32::try_from(pid).ok()?;
        let parent = win::processes()
            .into_iter()
            .find(|(id, _, _)| *id == p)
            .map(|(_, up, _)| up)?;
        let me = win::current_user();
        let uid = if me.is_some() && win::process_user(p) == me {
            cortex_sys::uid()
        } else {
            u32::MAX
        };
        let start = win::start_time(p).unwrap_or(0);
        Some(Bsd {
            ppid: i32::try_from(parent).unwrap_or(0),
            uid,
            ctty: false,
            tdev: u32::MAX,
            start: (start / 10_000_000, (start % 10_000_000) / 10),
        })
    }
    /// Not readable on Windows (another process's memory).
    pub fn command(_pid: i32) -> Option<(Vec<String>, Vec<String>)> {
        None
    }
    /// The process `token` names is still running with the same start time; no signing flags on
    /// Windows, so `Some(0)` means "running", `None` "gone or another process".
    pub fn cs_flags(token: [u32; 8]) -> Option<u32> {
        if token[0] != 1 {
            return None;
        }
        let start = u64::from(token[2]) | (u64::from(token[3]) << 32);
        (win::start_time(token[1]) == Some(start)).then_some(0)
    }
    /// No code requirement on Windows (an unsigned build; signing is the owner's step).
    pub fn meets(_token: Option<[u32; 8]>, _pid: i32, _req: &str) -> bool {
        false
    }
    /// No code requirement on Windows.
    pub fn file_meets(_path: &str, _req: &str) -> bool {
        false
    }
    /// No terminal devices.
    pub fn fd_rdev(_pid: i32, _fd: i32) -> Option<u32> {
        None
    }
    /// Not readable on Windows.
    pub fn cwd(_pid: i32) -> Option<String> {
        None
    }
    /// No sessions in the Unix sense.
    pub fn sid(_pid: i32) -> Option<i32> {
        None
    }
    /// The processes of this user.
    pub fn pids_of(_uid: u32) -> Vec<i32> {
        let me = win::current_user();
        win::processes()
            .into_iter()
            .filter(|(p, _, _)| me.is_some() && win::process_user(*p) == me)
            .filter_map(|(p, _, _)| i32::try_from(p).ok())
            .collect()
    }
    /// No terminal devices.
    pub fn tty_name(_dev: u32) -> Option<String> {
        None
    }
    /// Not looked up on Windows: a TCP caller of `/mcp` stays unknown.
    pub fn tcp_peer_pid(_uid: u32, _peer: u16, _server: u16) -> Option<i32> {
        None
    }

    /// No code-directory hash on Windows (Authenticode is not checked yet, D-104): nothing is the
    /// app, so the app's pin (D-109) fails closed.
    pub fn cdhash(_token: [u32; 8]) -> Option<String> {
        None
    }
}

#[cfg(windows)]
pub use win::{
    bsd, cdhash, command, cs_flags, cwd, fd_rdev, file_meets, meets, peer_token_of, pids_of, sid,
    tcp_peer_pid, tty_name,
};

#[cfg(all(unix, not(target_os = "macos")))]
mod other {
    use super::Bsd;
    use std::os::fd::RawFd;
    /// Not on this system.
    pub fn peer_pid(_fd: RawFd) -> Option<i32> {
        None
    }
    /// Not on this system.
    pub fn peer_token(_fd: RawFd) -> Option<[u32; 8]> {
        None
    }
    /// Not on this system.
    pub fn bsd(_pid: i32) -> Option<Bsd> {
        None
    }
    /// Not on this system.
    pub fn fd_rdev(_pid: i32, _fd: i32) -> Option<u32> {
        None
    }
    /// Not on this system.
    pub fn command(_pid: i32) -> Option<(Vec<String>, Vec<String>)> {
        None
    }
    /// Not on this system.
    pub fn meets(_token: Option<[u32; 8]>, _pid: i32, _req: &str) -> bool {
        false
    }
    /// Not on this system.
    pub fn cs_flags(_token: [u32; 8]) -> Option<u32> {
        None
    }
    /// Not on this system.
    pub fn cdhash(_token: [u32; 8]) -> Option<String> {
        None
    }
    /// Not on this system.
    pub fn file_meets(_path: &str, _req: &str) -> bool {
        false
    }
    /// Not on this system.
    pub fn cwd(_pid: i32) -> Option<String> {
        None
    }
    /// Not on this system.
    pub fn sid(_pid: i32) -> Option<i32> {
        None
    }
    /// Not on this system.
    pub fn pids_of(_uid: u32) -> Vec<i32> {
        Vec::new()
    }
    /// Not on this system.
    pub fn tty_name(_dev: u32) -> Option<String> {
        None
    }
    /// Not on this system.
    pub fn tcp_ports(_pid: i32, _fd: i32) -> Option<(u16, u16)> {
        None
    }
    /// Not on this system.
    pub fn tcp_peer_pid(_uid: u32, _peer: u16, _server: u16) -> Option<i32> {
        None
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
pub use other::{
    bsd, cdhash, command, cs_flags, cwd, fd_rdev, file_meets, meets, peer_pid, peer_token, pids_of,
    sid, tcp_peer_pid, tcp_ports, tty_name,
};

#[cfg(all(test, target_os = "macos"))]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]
    use super::*;
    use std::os::fd::AsRawFd as _;

    /// The offsets into `struct socket_fdinfo` are right on this macOS: the ports of a connection
    /// of this very process read back.
    #[test]
    fn tcp_ports_of_a_socket_of_this_process() {
        let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let server = l.local_addr().unwrap().port();
        let c = std::net::TcpStream::connect(("127.0.0.1", server)).unwrap();
        let local = c.local_addr().unwrap().port();
        let me = i32::try_from(std::process::id()).unwrap();
        assert_eq!(mac::tcp_ports(me, c.as_raw_fd()), Some((local, server)));
        let (a, _) = l.accept().unwrap();
        assert_eq!(mac::tcp_ports(me, a.as_raw_fd()), Some((server, local)));
    }

    /// The kernel's code-signing flags by audit token: Apple's `nc` is valid and part of macOS; this
    /// test binary (linker-signed) has no hardened runtime, so it is never "the app".
    #[test]
    fn code_signing_flags_by_audit_token() {
        let dir = tempfile::tempdir().unwrap();
        let sock = dir.path().join("f.sock");
        let l = std::os::unix::net::UnixListener::bind(&sock).unwrap();
        let mut nc = std::process::Command::new("/usr/bin/nc")
            .arg("-U")
            .arg(&sock)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let (c, _) = l.accept().unwrap();
        let tok = peer_token(c.as_raw_fd()).unwrap();
        let f = cs_flags(tok).unwrap();
        assert!(f & CS_VALID != 0 && f & CS_PLATFORM_BINARY != 0, "{f:#x}");
        assert!(current(tok));
        let _ = nc.kill();
        let _ = nc.wait();
        assert!(!current(tok), "a token of an ended process is stale");
        assert!(cs_flags(tok).is_none());
        // this process: valid, but without the hardened runtime
        let me = std::os::unix::net::UnixStream::connect(&sock).unwrap();
        let (c, _) = l.accept().unwrap();
        let mine = peer_token(c.as_raw_fd()).unwrap();
        drop(me);
        assert!(!hardened(Some(mine)));
        assert!(!hardened(None));
        assert!(hardened_flags(CS_VALID | CS_RUNTIME));
        assert!(!hardened_flags(CS_VALID | CS_RUNTIME | CS_GET_TASK_ALLOW));
        assert!(!hardened_flags(CS_VALID | CS_RUNTIME | CS_DEBUGGED));
        assert!(!hardened_flags(CS_RUNTIME));
    }
}
