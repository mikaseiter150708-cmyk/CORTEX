//! The few places where CORTEX differs between macOS and Windows (D-104), behind one safe surface:
//!
//! - [`rights`]: "only this user" on files and folders — mode 700/600 on Unix, a protected access
//!   list that names only the current user on Windows;
//! - [`link`]: the local link between the app, the CLI, the hooks and the service — a Unix socket
//!   on the Mac, a named pipe on Windows that only the current user can open, whose server end must
//!   belong to that user;
//! - [`win`] (Windows only): the user a process runs as, process facts for the caller check, and
//!   generic credentials of Windows Credential Manager (where the master key lives on Windows).
//!
//! Everything unsafe is under `src/ffi/` (spec 01 §4.3).

#[cfg(windows)]
#[path = "ffi/win.rs"]
mod ffi_win;

/// Crate version, as built.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod rights {
    //! "Only this user" on files and folders.
    use std::io;
    use std::path::Path;

    /// Make `p` (a folder) reachable only by the current user: mode 700, or on Windows a protected
    /// access list with the user alone (inherited by everything created inside).
    pub fn private_dir(p: &Path) -> io::Result<()> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700))
        }
        #[cfg(windows)]
        {
            super::ffi_win::protect(p, true)
        }
    }

    /// Make `p` (a file) readable and writable only by the current user: mode 600, or on Windows
    /// a protected access list with the user alone.
    pub fn private_file(p: &Path) -> io::Result<()> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o600))
        }
        #[cfg(windows)]
        {
            super::ffi_win::protect(p, false)
        }
    }

    /// Set a Unix mode. On Windows a mode without rights for group and others (`mode & 0o077 ==
    /// 0`) makes the file or folder private; a wider mode keeps the inherited access list.
    pub fn set_mode(p: &Path, mode: u32) -> io::Result<()> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode))
        }
        #[cfg(windows)]
        {
            if mode & 0o077 != 0 {
                return Ok(());
            }
            super::ffi_win::protect(p, std::fs::metadata(p)?.is_dir())
        }
    }

    /// Whether only the current user can reach `p` (mode without group and other bits; on Windows
    /// a protected access list whose entries all name the current user).
    #[allow(
        clippy::verbose_bit_mask,
        reason = "the group and other bits of a mode read as a mask"
    )]
    pub fn is_private(p: &Path) -> io::Result<bool> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            Ok(std::fs::metadata(p)?.permissions().mode() & 0o077 == 0)
        }
        #[cfg(windows)]
        {
            let (_, dacl) = super::ffi_win::rights(p)?;
            let me = super::ffi_win::current_user()
                .ok_or_else(|| io::Error::other("the current user is not known"))?;
            Ok(dacl_is_private(&dacl, &me))
        }
    }

    /// The Unix mode bits of `p` (`0o777` mask). On Windows: `0o700` for a private file or folder,
    /// else `0o755` — enough for the checks that ask "can others read it?".
    pub fn mode(p: &Path) -> io::Result<u32> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            Ok(std::fs::metadata(p)?.permissions().mode() & 0o777)
        }
        #[cfg(windows)]
        {
            Ok(if is_private(p)? { 0o700 } else { 0o755 })
        }
    }

    /// Whether `p` belongs to the current user (its owner is the user, or the owner this process
    /// gives new files, e.g. Administrators for an elevated administrator on Windows).
    pub fn mine(p: &Path) -> io::Result<bool> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt as _;
            Ok(std::fs::metadata(p)?.uid() == super::uid())
        }
        #[cfg(windows)]
        {
            let (owner, _) = super::ffi_win::rights(p)?;
            let owner = owner.unwrap_or_default();
            Ok(
                Some(owner.as_str()) == super::ffi_win::current_user().as_deref()
                    || Some(owner.as_str()) == super::ffi_win::current_owner().as_deref(),
            )
        }
    }

    /// An access list (SDDL `D:…`) is private when it is protected (`D:P`) and every entry is an
    /// allow entry for `sid`.
    #[must_use]
    pub fn dacl_is_private(dacl: &str, sid: &str) -> bool {
        let Some(rest) = dacl.strip_prefix("D:") else {
            return false;
        };
        let (flags, aces) = rest.split_at(rest.find('(').unwrap_or(rest.len()));
        if !flags.contains('P') || aces.is_empty() {
            return false;
        }
        aces.split(')').filter(|a| !a.is_empty()).all(|a| {
            let f: Vec<&str> = a.trim_start_matches('(').split(';').collect();
            f.len() >= 6 && f[0] == "A" && f[5] == sid
        })
    }
}

/// The uid of this process (Unix). Read from a file this process creates: no unsafe call.
#[cfg(unix)]
#[must_use]
pub fn uid() -> u32 {
    use std::os::unix::fs::MetadataExt as _;
    static UID: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *UID.get_or_init(|| {
        let probe = std::env::temp_dir().join(format!("cortex-uid-{}", std::process::id()));
        let uid = std::fs::write(&probe, b"")
            .and_then(|()| std::fs::metadata(&probe))
            .map_or(u32::MAX, |m| m.uid());
        let _ = std::fs::remove_file(&probe);
        uid
    })
}

/// Windows has no uid: the local link checks the user's SID instead, and 0 stands for "this user"
/// wherever the service compares uids (D-104).
#[cfg(windows)]
#[must_use]
pub const fn uid() -> u32 {
    0
}

/// The person's home folder: `HOME` on Unix; on Windows `USERPROFILE` (where Claude Code keeps
/// `.claude`), else `HOME`.
#[must_use]
pub fn user_home() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE")
            .filter(|h| !h.is_empty())
            .or_else(|| std::env::var_os("HOME").filter(|h| !h.is_empty()))
            .map(std::path::PathBuf::from)
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME").map(std::path::PathBuf::from)
    }
}

/// The process id of this process's parent.
#[must_use]
pub fn parent_pid() -> Option<u32> {
    #[cfg(unix)]
    {
        Some(std::os::unix::process::parent_id())
    }
    #[cfg(windows)]
    {
        let me = std::process::id();
        ffi_win::processes()
            .into_iter()
            .find(|(p, _, _)| *p == me)
            .map(|(_, parent, _)| parent)
    }
}

/// What names a file across renames, to tell a rotated log from the one read before: the inode on
/// Unix, the creation time (100 ns units) on Windows, where a rotated file is a new file.
#[must_use]
pub fn file_id(m: &std::fs::Metadata) -> u64 {
    #[cfg(unix)]
    {
        std::os::unix::fs::MetadataExt::ino(m)
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::MetadataExt::creation_time(m)
    }
}

/// Make `link` point at `target`: a symbolic link on Unix; on Windows (where links need a
/// developer setting) a copy of the file.
pub fn link_or_copy(target: &std::path::Path, link: &std::path::Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link)
    }
    #[cfg(windows)]
    {
        std::fs::copy(target, link).map(|_| ())
    }
}

pub mod link {
    //! The local link (07 §1.4, spec 23): a Unix socket on the Mac, a named pipe on Windows.
    use std::io;
    use std::path::Path;
    use std::time::Duration;

    /// The pipe name for a socket path (Windows): `\\.\pipe\cortex-<16 hex>`, the hex from the
    /// lower-cased path, so each record folder has its own link.
    #[must_use]
    pub fn pipe_name(sock: &Path) -> String {
        use sha2::{Digest as _, Sha256};
        let key = sock.to_string_lossy().to_lowercase().replace('/', "\\");
        let h = Sha256::digest(key.as_bytes());
        format!(r"\\.\pipe\cortex-{}", hex::encode(&h[..8]))
    }

    /// One connection to the service.
    pub struct LocalStream {
        #[cfg(unix)]
        s: std::os::unix::net::UnixStream,
        #[cfg(windows)]
        s: std::sync::Arc<super::ffi_win::Pipe>,
        #[cfg(windows)]
        read_to: std::cell::Cell<Option<Duration>>,
        #[cfg(windows)]
        write_to: std::cell::Cell<Option<Duration>>,
    }

    impl std::fmt::Debug for LocalStream {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("LocalStream")
        }
    }

    /// Connect to the service listening at `sock` (on Windows: the pipe [`pipe_name`] names).
    /// `NotFound` / `ConnectionRefused` when nothing listens.
    pub fn connect(sock: &Path) -> io::Result<LocalStream> {
        #[cfg(unix)]
        {
            Ok(LocalStream {
                s: std::os::unix::net::UnixStream::connect(sock)?,
            })
        }
        #[cfg(windows)]
        {
            Ok(LocalStream {
                s: super::ffi_win::Pipe::open(&pipe_name(sock), Duration::from_secs(5))?,
                read_to: std::cell::Cell::new(None),
                write_to: std::cell::Cell::new(None),
            })
        }
    }

    impl LocalStream {
        /// Time limit of each read (`None`: none).
        pub fn set_read_timeout(&self, d: Option<Duration>) -> io::Result<()> {
            #[cfg(unix)]
            {
                self.s.set_read_timeout(d)
            }
            #[cfg(windows)]
            {
                self.read_to.set(d);
                Ok(())
            }
        }
        /// Time limit of each write (`None`: none).
        pub fn set_write_timeout(&self, d: Option<Duration>) -> io::Result<()> {
            #[cfg(unix)]
            {
                self.s.set_write_timeout(d)
            }
            #[cfg(windows)]
            {
                self.write_to.set(d);
                Ok(())
            }
        }
        /// A second handle on the same connection (one thread reads, another writes).
        pub fn try_clone(&self) -> io::Result<Self> {
            #[cfg(unix)]
            {
                Ok(Self {
                    s: self.s.try_clone()?,
                })
            }
            #[cfg(windows)]
            {
                Ok(Self {
                    s: self.s.clone(),
                    read_to: self.read_to.clone(),
                    write_to: self.write_to.clone(),
                })
            }
        }
        /// End the connection for both directions; a blocked read on a clone returns.
        pub fn shutdown(&self) {
            #[cfg(unix)]
            {
                let _ = self.s.shutdown(std::net::Shutdown::Both);
            }
            #[cfg(windows)]
            {
                self.s.cancel();
            }
        }
    }

    impl io::Read for LocalStream {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            #[cfg(unix)]
            {
                self.s.read(buf)
            }
            #[cfg(windows)]
            {
                self.s
                    .io(buf.as_mut_ptr(), buf.len(), false, self.read_to.get())
            }
        }
    }

    impl io::Write for LocalStream {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            #[cfg(unix)]
            {
                self.s.write(buf)
            }
            #[cfg(windows)]
            {
                // the write only reads `buf`; the pointer is mutable for the shared I/O path
                self.s.io(
                    buf.as_ptr().cast_mut(),
                    buf.len(),
                    true,
                    self.write_to.get(),
                )
            }
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// Whether the service's end of the link is there (the socket file; on Windows the pipe).
    #[must_use]
    pub fn present(sock: &Path) -> bool {
        #[cfg(unix)]
        {
            sock.exists()
        }
        #[cfg(windows)]
        {
            Path::new(&pipe_name(sock)).exists()
        }
    }

    /// Whether a service listens at `sock` (a connection succeeds).
    #[must_use]
    pub fn listening(sock: &Path) -> bool {
        connect(sock).is_ok()
    }
}

#[cfg(windows)]
pub mod win {
    //! Windows only: process facts, the pipe's server side, Credential Manager.
    pub use super::ffi_win::{
        cred_delete, cred_read, cred_write, current_owner, current_user, disk_free, exe_path, kill,
        memory, pipe_client_pid, process_user, processes, start_time, PipeSecurity,
    };

    /// The account under which Credential Manager keeps CORTEX's secrets.
    pub const CRED_USER: &str = "CORTEX";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipe_names_differ_per_record_and_ignore_case() {
        let a = link::pipe_name(std::path::Path::new(
            r"C:\Users\a\AppData\Roaming\CORTEX\run\cortexd.sock",
        ));
        let b = link::pipe_name(std::path::Path::new(
            r"c:\users\A\appdata\roaming\cortex\run\cortexd.sock",
        ));
        let c = link::pipe_name(std::path::Path::new(r"C:\Users\a\other\run\cortexd.sock"));
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert!(a.starts_with(r"\\.\pipe\cortex-") && a.len() == r"\\.\pipe\cortex-".len() + 16);
    }

    #[test]
    fn private_access_lists() {
        let me = "S-1-5-21-1-2-3-1001";
        assert!(rights::dacl_is_private(
            &format!("D:P(A;OICI;FA;;;{me})"),
            me
        ));
        assert!(rights::dacl_is_private(&format!("D:PAI(A;;FA;;;{me})"), me));
        // not protected: the parent's entries come in
        assert!(!rights::dacl_is_private(&format!("D:(A;;FA;;;{me})"), me));
        // another entry (Administrators, Everyone, another user)
        assert!(!rights::dacl_is_private(
            &format!("D:P(A;;FA;;;{me})(A;;FA;;;BA)"),
            me
        ));
        assert!(!rights::dacl_is_private(
            &format!("D:P(A;;FA;;;{me})(A;;FR;;;WD)"),
            me
        ));
        // a deny entry is not "only me" either
        assert!(!rights::dacl_is_private(&format!("D:P(D;;FA;;;{me})"), me));
        assert!(!rights::dacl_is_private("D:P", me));
        assert!(!rights::dacl_is_private("", me));
    }

    #[test]
    fn private_file_and_folder() {
        let t = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
        let d = t.path().join("rec");
        std::fs::create_dir(&d).ok();
        let f = d.join("k");
        std::fs::write(&f, b"x").ok();
        assert!(rights::private_dir(&d).is_ok());
        assert!(rights::private_file(&f).is_ok());
        assert_eq!(rights::is_private(&d).ok(), Some(true));
        assert_eq!(rights::is_private(&f).ok(), Some(true));
        assert_eq!(rights::mode(&f).ok().map(|m| m & 0o077), Some(0));
        assert_eq!(rights::mine(&d).ok(), Some(true));
    }

    #[cfg(windows)]
    #[test]
    fn credentials_round_trip() {
        let target = format!("CORTEX test {}", std::process::id());
        match win::cred_write(&target, win::CRED_USER, &[7u8; 32]) {
            Ok(()) => {
                assert_eq!(win::cred_read(&target).ok().flatten(), Some(vec![7u8; 32]));
                assert!(win::cred_delete(&target).is_ok());
                assert_eq!(win::cred_read(&target).ok().flatten(), None);
            }
            // a runner without a logon session has no credential store; say so, do not fail
            Err(e) => assert_eq!(e.raw_os_error(), Some(1312), "{e}"),
        }
    }

    #[cfg(windows)]
    #[test]
    fn this_process_is_known() {
        let me = std::process::id();
        assert!(win::current_user().is_some_and(|s| s.starts_with("S-1-")));
        assert_eq!(win::process_user(me), win::current_user());
        assert!(win::exe_path(me).is_some_and(|p| p.to_lowercase().ends_with(".exe")));
        assert!(win::start_time(me).is_some());
        assert!(win::processes().iter().any(|(pid, _, _)| *pid == me));
    }
}
