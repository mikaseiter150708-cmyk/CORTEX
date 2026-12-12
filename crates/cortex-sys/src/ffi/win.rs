//! The Windows calls behind [`crate`] (D-104): the user a process runs as (its token's SID), a
//! protected access list that names only that user (the counterpart of modes 700 and 600), the
//! generic credentials of Windows Credential Manager (the counterpart of the keychain), the named
//! pipe of the local link (open with a time limit, the process at the other end), and the facts
//! about a process the caller check reads (parent, program, start time). Each function is a safe
//! wrapper around a few calls; like everything unsafe it lives under `src/ffi/` (spec 01 §4.3).
#![allow(
    unsafe_code,
    reason = "Windows system calls that have no safe wrapper in the dependencies"
)]

use std::ffi::{c_void, OsStr};
use std::io;
use std::os::windows::ffi::OsStrExt as _;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::time::Duration;
use windows_sys::core::{BOOL, PWSTR};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, LocalFree, ERROR_BROKEN_PIPE, ERROR_FILE_NOT_FOUND,
    ERROR_HANDLE_EOF, ERROR_IO_PENDING, ERROR_MORE_DATA, ERROR_NOT_FOUND, ERROR_NO_DATA,
    ERROR_PIPE_BUSY, ERROR_PIPE_NOT_CONNECTED, FILETIME, GENERIC_READ, GENERIC_WRITE, HANDLE,
    INVALID_HANDLE_VALUE, WAIT_TIMEOUT,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
    GetNamedSecurityInfoW, SetNamedSecurityInfoW, SDDL_REVISION_1, SE_FILE_OBJECT,
};
use windows_sys::Win32::Security::Credentials::{
    CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
    CRED_TYPE_GENERIC,
};
use windows_sys::Win32::Security::{
    GetSecurityDescriptorDacl, GetTokenInformation, TokenOwner, TokenUser, ACL,
    DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, TOKEN_INFORMATION_CLASS, TOKEN_OWNER,
    TOKEN_QUERY, TOKEN_USER,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_FLAG_OVERLAPPED, OPEN_EXISTING, SECURITY_IDENTIFICATION,
    SECURITY_SQOS_PRESENT,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Pipes::{
    GetNamedPipeClientProcessId, GetNamedPipeServerProcessId, WaitNamedPipeW,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, GetProcessTimes, OpenProcess, OpenProcessToken,
    QueryFullProcessImageNameW, WaitForSingleObject, INFINITE, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

/// A NUL-terminated UTF-16 copy of `s`.
fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

/// The text of a NUL-terminated UTF-16 string the system returned.
fn from_wide(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut n = 0usize;
    // SAFETY: `p` is a NUL-terminated string from the system; we stop at the NUL.
    while unsafe { *p.add(n) } != 0 {
        n += 1;
    }
    // SAFETY: `n` UTF-16 units before the NUL are readable.
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, n) })
}

/// A handle closed when dropped.
struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            // SAFETY: we own the handle and close it once.
            unsafe { CloseHandle(self.0) };
        }
    }
}

/// Memory the system allocated with `LocalAlloc`, freed when dropped.
struct Local(*mut c_void);

impl Drop for Local {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the system allocated it for us with LocalAlloc.
            unsafe { LocalFree(self.0) };
        }
    }
}

fn last() -> io::Error {
    // SAFETY: no arguments.
    io::Error::from_raw_os_error(i32::try_from(unsafe { GetLastError() }).unwrap_or(i32::MAX))
}

fn ok(b: BOOL) -> io::Result<()> {
    if b == 0 {
        Err(last())
    } else {
        Ok(())
    }
}

fn sid_string(sid: PSID) -> Option<String> {
    if sid.is_null() {
        return None;
    }
    let mut s: PWSTR = null_mut();
    // SAFETY: `sid` is a valid SID; the system allocates `s`, freed below.
    if unsafe { ConvertSidToStringSidW(sid, &raw mut s) } == 0 {
        return None;
    }
    let _free = Local(s.cast());
    Some(from_wide(s))
}

/// The SID (as text) of the user or of the default owner in a token.
fn token_sid(token: HANDLE, class: TOKEN_INFORMATION_CLASS) -> Option<String> {
    let mut len = 0u32;
    // SAFETY: a size query (no buffer).
    unsafe { GetTokenInformation(token, class, null_mut(), 0, &raw mut len) };
    if len == 0 {
        return None;
    }
    // u64 elements: the structure starts with a pointer and needs its alignment
    let mut buf = vec![0u64; (len as usize).div_ceil(8)];
    // SAFETY: the buffer holds `len` bytes.
    let rc =
        unsafe { GetTokenInformation(token, class, buf.as_mut_ptr().cast(), len, &raw mut len) };
    if rc == 0 {
        return None;
    }
    let sid = if class == TokenUser {
        // SAFETY: the system wrote a TOKEN_USER at the start of the buffer.
        unsafe { (*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid }
    } else if class == TokenOwner {
        // SAFETY: the system wrote a TOKEN_OWNER at the start of the buffer.
        unsafe { (*buf.as_ptr().cast::<TOKEN_OWNER>()).Owner }
    } else {
        return None;
    };
    sid_string(sid)
}

fn process_token_sid(process: HANDLE, class: TOKEN_INFORMATION_CLASS) -> Option<String> {
    let mut token: HANDLE = null_mut();
    // SAFETY: `process` is a process handle with query rights.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &raw mut token) } == 0 {
        return None;
    }
    let token = Owned(token);
    token_sid(token.0, class)
}

fn open_process(pid: u32) -> Option<Owned> {
    // SAFETY: only query rights are asked for.
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    (!h.is_null()).then_some(Owned(h))
}

/// The SID of the user this process runs as (`S-1-5-21-…`).
#[must_use]
pub fn current_user() -> Option<String> {
    // SAFETY: the pseudo handle of this process needs no closing.
    process_token_sid(unsafe { GetCurrentProcess() }, TokenUser)
}

/// The SID new files of this process get as their owner (the user, or Administrators for an
/// elevated administrator).
#[must_use]
pub fn current_owner() -> Option<String> {
    // SAFETY: the pseudo handle of this process needs no closing.
    process_token_sid(unsafe { GetCurrentProcess() }, TokenOwner)
}

/// The SID of the user process `pid` runs as (`None` if it is gone or not readable).
#[must_use]
pub fn process_user(pid: u32) -> Option<String> {
    let p = open_process(pid)?;
    process_token_sid(p.0, TokenUser)
}

/// The full path of the program of process `pid`.
#[must_use]
pub fn exe_path(pid: u32) -> Option<String> {
    let p = open_process(pid)?;
    let mut buf = vec![0u16; 32_768];
    let mut len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
    // SAFETY: the buffer holds `len` UTF-16 units.
    let rc = unsafe {
        QueryFullProcessImageNameW(p.0, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &raw mut len)
    };
    (rc != 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
}

/// When process `pid` started (100 ns since 1601): with the pid it names one process.
#[must_use]
pub fn start_time(pid: u32) -> Option<u64> {
    let p = open_process(pid)?;
    let z = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let (mut created, mut exited, mut kernel, mut user) = (z, z, z, z);
    // SAFETY: four FILETIME outputs.
    let rc = unsafe {
        GetProcessTimes(
            p.0,
            &raw mut created,
            &raw mut exited,
            &raw mut kernel,
            &raw mut user,
        )
    };
    (rc != 0).then(|| (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
}

/// Every process: (pid, parent pid, program file name).
#[must_use]
pub fn processes() -> Vec<(u32, u32, String)> {
    // SAFETY: a snapshot of the process list, closed by `Owned`.
    let snap = Owned(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) });
    if snap.0 == INVALID_HANDLE_VALUE {
        return Vec::new();
    }
    let mut out = Vec::new();
    // SAFETY: a plain structure; dwSize set as the API asks.
    let mut e: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    e.dwSize = u32::try_from(std::mem::size_of::<PROCESSENTRY32W>()).unwrap_or(0);
    // SAFETY: `e` is a PROCESSENTRY32W with its size set.
    let mut more = unsafe { Process32FirstW(snap.0, &raw mut e) } != 0;
    while more {
        let n = e
            .szExeFile
            .iter()
            .position(|c| *c == 0)
            .unwrap_or(e.szExeFile.len());
        out.push((
            e.th32ProcessID,
            e.th32ParentProcessID,
            String::from_utf16_lossy(&e.szExeFile[..n]),
        ));
        // SAFETY: as above.
        more = unsafe { Process32NextW(snap.0, &raw mut e) } != 0;
    }
    out
}

/// A security descriptor from its text form (SDDL).
struct Descriptor(Local);

impl Descriptor {
    fn new(sddl: &str) -> io::Result<Self> {
        let mut sd: PSECURITY_DESCRIPTOR = null_mut();
        let text = wide(OsStr::new(sddl));
        // SAFETY: `text` is NUL-terminated; the system allocates `sd`.
        ok(unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                text.as_ptr(),
                SDDL_REVISION_1,
                &raw mut sd,
                null_mut(),
            )
        })?;
        Ok(Self(Local(sd)))
    }
    fn dacl(&self) -> io::Result<*mut ACL> {
        let (mut present, mut defaulted): (BOOL, BOOL) = (0, 0);
        let mut dacl: *mut ACL = null_mut();
        // SAFETY: `self.0` is a valid descriptor; the list points into it.
        ok(unsafe {
            GetSecurityDescriptorDacl(
                self.0 .0,
                &raw mut present,
                &raw mut dacl,
                &raw mut defaulted,
            )
        })?;
        Ok(dacl)
    }
}

/// Give `path` a protected access list that lets only the current user in (full control, also
/// inherited by what is created inside a folder). Nothing is inherited from the parent folder.
pub fn protect(path: &Path, folder: bool) -> io::Result<()> {
    let sid = current_user().ok_or_else(|| io::Error::other("the current user is not known"))?;
    let inherit = if folder { "OICI" } else { "" };
    let sd = Descriptor::new(&format!("D:P(A;{inherit};FA;;;{sid})"))?;
    let dacl = sd.dacl()?;
    let p = wide(path.as_os_str());
    // SAFETY: `p` is NUL-terminated, `dacl` lives in `sd` until after the call.
    let rc = unsafe {
        SetNamedSecurityInfoW(
            p.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            dacl,
            null(),
        )
    };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(
            i32::try_from(rc).unwrap_or(i32::MAX),
        ))
    }
}

/// What the access list of a file or folder says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rights {
    /// The owner (SID as text).
    pub owner: Option<String>,
    /// The list is protected: nothing is inherited from the parent folder.
    pub protected: bool,
    /// Every entry: (allow entry, SID as text, always in full — never an alias such as `LA`).
    pub entries: Vec<(bool, String)>,
}

/// `ACCESS_ALLOWED_ACE_TYPE` of `<winnt.h>`.
const ACCESS_ALLOWED: u8 = 0;

/// The owner and the entries of the access list of `path`.
pub fn rights(path: &Path) -> io::Result<Rights> {
    use windows_sys::Win32::Security::{
        AclSizeInformation, GetAce, GetAclInformation, GetSecurityDescriptorControl,
        ACCESS_ALLOWED_ACE, ACL_SIZE_INFORMATION, SE_DACL_PROTECTED,
    };
    let p = wide(path.as_os_str());
    let mut owner: PSID = null_mut();
    let mut dacl: *mut ACL = null_mut();
    let mut sd: PSECURITY_DESCRIPTOR = null_mut();
    // SAFETY: `p` is NUL-terminated; `owner` and `dacl` point into `sd`, which the system
    // allocates and `Local` frees after the last use below.
    let rc = unsafe {
        GetNamedSecurityInfoW(
            p.as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &raw mut owner,
            null_mut(),
            &raw mut dacl,
            null_mut(),
            &raw mut sd,
        )
    };
    if rc != 0 {
        return Err(io::Error::from_raw_os_error(
            i32::try_from(rc).unwrap_or(i32::MAX),
        ));
    }
    let sd = Local(sd);
    let (mut control, mut revision) = (0u16, 0u32);
    // SAFETY: `sd.0` is the descriptor read above.
    ok(unsafe { GetSecurityDescriptorControl(sd.0, &raw mut control, &raw mut revision) })?;
    let mut entries = Vec::new();
    if !dacl.is_null() {
        // SAFETY: a plain structure the call fills.
        let mut info: ACL_SIZE_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: `dacl` points into `sd`; the buffer is an ACL_SIZE_INFORMATION.
        ok(unsafe {
            GetAclInformation(
                dacl,
                (&raw mut info).cast(),
                u32::try_from(std::mem::size_of::<ACL_SIZE_INFORMATION>()).unwrap_or(0),
                AclSizeInformation,
            )
        })?;
        for k in 0..info.AceCount {
            let mut ace: *mut c_void = null_mut();
            // SAFETY: `k` is below the entry count of this list.
            ok(unsafe { GetAce(dacl, k, &raw mut ace) })?;
            // SAFETY: every entry starts with an ACE_HEADER; allow entries are ACCESS_ALLOWED_ACE
            // with the SID starting at `SidStart`.
            let (allow, sid) = unsafe {
                let a = ace.cast::<ACCESS_ALLOWED_ACE>();
                let allow = (*a).Header.AceType == ACCESS_ALLOWED;
                let sid = if allow {
                    sid_string((&raw mut (*a).SidStart).cast())
                } else {
                    None
                };
                (allow, sid)
            };
            entries.push((allow, sid.unwrap_or_default()));
        }
    }
    Ok(Rights {
        owner: sid_string(owner),
        protected: control & SE_DACL_PROTECTED != 0,
        entries,
    })
}

/// Read a generic credential of Credential Manager (`None` if there is none).
pub fn cred_read(target: &str) -> io::Result<Option<Vec<u8>>> {
    let t = wide(OsStr::new(target));
    let mut c: *mut CREDENTIALW = null_mut();
    // SAFETY: `t` is NUL-terminated; the system allocates `c`, freed with CredFree.
    if unsafe { CredReadW(t.as_ptr(), CRED_TYPE_GENERIC, 0, &raw mut c) } == 0 {
        // SAFETY: no arguments.
        if unsafe { GetLastError() } == ERROR_NOT_FOUND {
            return Ok(None);
        }
        return Err(last());
    }
    // SAFETY: `c` is a credential the system returned; its blob has `CredentialBlobSize` bytes.
    let blob = unsafe {
        let cred = &*c;
        let v = if cred.CredentialBlob.is_null() {
            Vec::new()
        } else {
            std::slice::from_raw_parts(cred.CredentialBlob, cred.CredentialBlobSize as usize)
                .to_vec()
        };
        CredFree(c.cast_const().cast());
        v
    };
    Ok(Some(blob))
}

/// Write (or replace) a generic credential of Credential Manager for this user.
pub fn cred_write(target: &str, user: &str, blob: &[u8]) -> io::Result<()> {
    let mut t = wide(OsStr::new(target));
    let mut u = wide(OsStr::new(user));
    let mut data = blob.to_vec();
    // SAFETY: a plain structure; every pointer below lives until after the call.
    let mut c: CREDENTIALW = unsafe { std::mem::zeroed() };
    c.Type = CRED_TYPE_GENERIC;
    c.TargetName = t.as_mut_ptr();
    c.UserName = u.as_mut_ptr();
    c.CredentialBlobSize = u32::try_from(data.len()).map_err(|_| io::Error::other("too large"))?;
    c.CredentialBlob = data.as_mut_ptr();
    c.Persist = CRED_PERSIST_LOCAL_MACHINE;
    // SAFETY: `c` is filled in as the API asks.
    let r = ok(unsafe { CredWriteW(&raw const c, 0) });
    data.fill(0);
    r
}

/// Remove a generic credential (no error if there is none).
pub fn cred_delete(target: &str) -> io::Result<()> {
    let t = wide(OsStr::new(target));
    // SAFETY: `t` is NUL-terminated.
    if unsafe { CredDeleteW(t.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
        // SAFETY: no arguments.
        if unsafe { GetLastError() } == ERROR_NOT_FOUND {
            return Ok(());
        }
        return Err(last());
    }
    Ok(())
}

/// The pid of the client at the other end of the server end of a pipe.
#[must_use]
pub fn pipe_client_pid(pipe: &impl std::os::windows::io::AsRawHandle) -> Option<u32> {
    let mut pid = 0u32;
    // SAFETY: the handle is a live pipe handle owned by `pipe`.
    (unsafe { GetNamedPipeClientProcessId(pipe.as_raw_handle(), &raw mut pid) } != 0 && pid != 0)
        .then_some(pid)
}

/// A security descriptor for the server end of the local link: only the current user may open it.
/// Kept alive as long as the pipe is being created.
pub struct PipeSecurity {
    _sd: Descriptor,
    attrs: SECURITY_ATTRIBUTES,
}

// SAFETY: the descriptor is read-only after creation and owned by this value.
unsafe impl Send for PipeSecurity {}
// SAFETY: as above; nothing mutates it through a shared reference.
unsafe impl Sync for PipeSecurity {}

impl PipeSecurity {
    /// `D:P(A;;GA;;;<user>)`: generic all for this user, nobody else, nothing inherited.
    pub fn new() -> io::Result<Self> {
        let sid =
            current_user().ok_or_else(|| io::Error::other("the current user is not known"))?;
        let sd = Descriptor::new(&format!("D:P(A;;GA;;;{sid})"))?;
        let attrs = SECURITY_ATTRIBUTES {
            nLength: u32::try_from(std::mem::size_of::<SECURITY_ATTRIBUTES>()).unwrap_or(0),
            lpSecurityDescriptor: sd.0 .0,
            bInheritHandle: 0,
        };
        Ok(Self { _sd: sd, attrs })
    }

    /// The `SECURITY_ATTRIBUTES` for `CreateNamedPipeW` (valid while `self` lives).
    pub fn as_ptr(&mut self) -> *mut c_void {
        std::ptr::from_mut(&mut self.attrs).cast()
    }
}

/// The client end of the local link: a named pipe opened for overlapped I/O, so that a read or a
/// write can end after a time limit.
pub struct Pipe(HANDLE);

// SAFETY: a pipe handle may be used from any thread; each I/O has its own OVERLAPPED and event.
unsafe impl Send for Pipe {}
// SAFETY: as above.
unsafe impl Sync for Pipe {}

impl Drop for Pipe {
    fn drop(&mut self) {
        // SAFETY: we own the handle and close it once.
        unsafe { CloseHandle(self.0) };
    }
}

impl Pipe {
    /// Open `name` (`\\.\pipe\…`). Waits up to `wait` while every instance is busy. The server end
    /// must belong to the current user (no other user can have put a pipe of that name first).
    pub fn open(name: &str, wait: Duration) -> io::Result<Arc<Self>> {
        let n = wide(OsStr::new(name));
        let deadline = std::time::Instant::now() + wait;
        loop {
            // SAFETY: `n` is NUL-terminated; the server learns only our identity, it cannot act
            // as us (SECURITY_IDENTIFICATION).
            let h = unsafe {
                CreateFileW(
                    n.as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    0,
                    null(),
                    OPEN_EXISTING,
                    FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                    null_mut(),
                )
            };
            if h != INVALID_HANDLE_VALUE {
                let pipe = Arc::new(Self(h));
                let mut pid = 0u32;
                // SAFETY: `h` is the pipe just opened.
                let got = unsafe { GetNamedPipeServerProcessId(h, &raw mut pid) } != 0;
                let me = current_user();
                if !got || me.is_none() || process_user(pid) != me {
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "the local link belongs to another user",
                    ));
                }
                return Ok(pipe);
            }
            // SAFETY: no arguments.
            let e = unsafe { GetLastError() };
            if e == ERROR_FILE_NOT_FOUND {
                return Err(io::Error::from(io::ErrorKind::NotFound));
            }
            if e != ERROR_PIPE_BUSY {
                return Err(io::Error::from_raw_os_error(
                    i32::try_from(e).unwrap_or(i32::MAX),
                ));
            }
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return Err(io::Error::from(io::ErrorKind::TimedOut));
            }
            let ms = u32::try_from(left.as_millis()).unwrap_or(u32::MAX).max(1);
            // SAFETY: `n` is NUL-terminated.
            unsafe { WaitNamedPipeW(n.as_ptr(), ms) };
        }
    }

    /// One read, ended after `timeout` (`None`: no limit). A closed other end reads as 0 bytes.
    pub fn read(&self, buf: &mut [u8], timeout: Option<Duration>) -> io::Result<usize> {
        self.io(buf.as_mut_ptr(), buf.len(), false, timeout)
    }

    /// One write, ended after `timeout` (`None`: no limit).
    pub fn write(&self, buf: &[u8], timeout: Option<Duration>) -> io::Result<usize> {
        // the write only reads from the buffer; the pointer is mutable for the shared path
        self.io(buf.as_ptr().cast_mut(), buf.len(), true, timeout)
    }

    /// One read (`write == false`) or write of `len` bytes at `buf`, which the caller's slice
    /// owns for the whole call.
    fn io(
        &self,
        buf: *mut u8,
        len: usize,
        write: bool,
        timeout: Option<Duration>,
    ) -> io::Result<usize> {
        let len = u32::try_from(len).unwrap_or(u32::MAX);
        // SAFETY: a manual-reset event, unnamed, closed by `Owned`.
        let ev = Owned(unsafe { CreateEventW(null(), 1, 0, null()) });
        if ev.0.is_null() {
            return Err(last());
        }
        // SAFETY: a plain structure.
        let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
        ov.hEvent = ev.0;
        // SAFETY: `buf` holds `len` bytes and outlives the operation (we wait for its end below,
        // also after a cancel).
        let started = unsafe {
            if write {
                WriteFile(self.0, buf.cast_const(), len, null_mut(), &raw mut ov)
            } else {
                ReadFile(self.0, buf, len, null_mut(), &raw mut ov)
            }
        };
        if started == 0 {
            // SAFETY: no arguments.
            let e = unsafe { GetLastError() };
            if !write
                && matches!(
                    e,
                    ERROR_BROKEN_PIPE | ERROR_HANDLE_EOF | ERROR_PIPE_NOT_CONNECTED | ERROR_NO_DATA
                )
            {
                return Ok(0);
            }
            if e != ERROR_IO_PENDING {
                return Err(io::Error::from_raw_os_error(
                    i32::try_from(e).unwrap_or(i32::MAX),
                ));
            }
            let ms = timeout.map_or(INFINITE, |d| {
                u32::try_from(d.as_millis())
                    .unwrap_or(INFINITE - 1)
                    .min(INFINITE - 1)
            });
            // SAFETY: the event of this operation.
            if unsafe { WaitForSingleObject(ev.0, ms) } == WAIT_TIMEOUT {
                let mut n = 0u32;
                // SAFETY: cancel this operation and wait until the system no longer uses `buf`.
                unsafe {
                    CancelIoEx(self.0, &raw const ov);
                    GetOverlappedResult(self.0, &raw const ov, &raw mut n, 1);
                }
                return Err(io::Error::from(io::ErrorKind::TimedOut));
            }
        }
        let mut n = 0u32;
        // SAFETY: the operation has ended (or ends now: bWait = TRUE).
        if unsafe { GetOverlappedResult(self.0, &raw const ov, &raw mut n, 1) } == 0 {
            // SAFETY: no arguments.
            let e = unsafe { GetLastError() };
            if e == ERROR_MORE_DATA {
                return Ok(n as usize);
            }
            if !write
                && matches!(
                    e,
                    ERROR_BROKEN_PIPE | ERROR_HANDLE_EOF | ERROR_PIPE_NOT_CONNECTED | ERROR_NO_DATA
                )
            {
                return Ok(0);
            }
            return Err(io::Error::from_raw_os_error(
                i32::try_from(e).unwrap_or(i32::MAX),
            ));
        }
        Ok(n as usize)
    }

    /// End every pending read and write on this pipe (`shutdown`).
    pub fn cancel(&self) {
        // SAFETY: cancels the I/O of this handle; the waiting calls then return.
        unsafe { CancelIoEx(self.0, null()) };
    }
}

/// Free bytes for this user on the volume of `path`.
#[must_use]
pub fn disk_free(path: &Path) -> Option<u64> {
    let p = wide(path.as_os_str());
    let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
    // SAFETY: `p` is NUL-terminated; three u64 outputs.
    let rc = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            p.as_ptr(),
            &raw mut avail,
            &raw mut total,
            &raw mut free,
        )
    };
    (rc != 0).then_some(avail)
}

/// (physical memory, available physical memory) in bytes.
#[must_use]
pub fn memory() -> Option<(u64, u64)> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: a plain structure; dwLength set as the API asks.
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = u32::try_from(std::mem::size_of::<MEMORYSTATUSEX>()).unwrap_or(0);
    // SAFETY: `m` is a MEMORYSTATUSEX with its length set.
    (unsafe { GlobalMemoryStatusEx(&raw mut m) } != 0).then_some((m.ullTotalPhys, m.ullAvailPhys))
}

/// End process `pid` at once (the counterpart of `SIGKILL`).
#[must_use]
pub fn kill(pid: u32) -> bool {
    use windows_sys::Win32::System::Threading::{TerminateProcess, PROCESS_TERMINATE};
    // SAFETY: only the terminate right is asked for; the handle is closed by `Owned`.
    let h = Owned(unsafe { OpenProcess(PROCESS_TERMINATE, 0, pid) });
    // SAFETY: a process handle with the terminate right.
    !h.0.is_null() && unsafe { TerminateProcess(h.0, 1) } != 0
}

/// The NTFS file index of `path` (the counterpart of an inode: it stays with the file across
/// renames and changes for a new file of the same name).
#[must_use]
pub fn file_index(path: &Path) -> Option<u64> {
    use std::os::windows::io::AsRawHandle as _;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    let f = std::fs::File::open(path).ok()?;
    // SAFETY: a plain structure the call fills.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: `f` is an open file handle for the whole call.
    let rc = unsafe { GetFileInformationByHandle(f.as_raw_handle(), &raw mut info) };
    (rc != 0).then(|| (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow))
}
