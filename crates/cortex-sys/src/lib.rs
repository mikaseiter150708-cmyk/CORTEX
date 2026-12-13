//! The few places where CORTEX differs between macOS and Windows (D-104), behind one safe surface:
//!
//! - [`rights`]: "only this user" on files and folders — mode 700/600 on Unix, a protected access
//!   list that names only the current user on Windows;
//! - [`link`]: the local link between the app, the CLI, the hooks and the service — a Unix socket
//!   on the Mac, a named pipe on Windows that only the current user can open, whose server end must
//!   belong to that user;
//! - [`win`] (Windows only): the user a process runs as, process facts for the caller check, and
//!   generic credentials of Windows Credential Manager (where the master key lives on Windows);
//! - [`team`] and [`app_proof`]: what the service and the app must agree on word for word — what a
//!   team build is, and the message the app signs for one request (D-113);
//! - [`seal`]: the service's own key and the sealed requests and answers of the app (D-117).
//!
//! Everything unsafe is under `src/ffi/` (spec 01 §4.3).

#[cfg(windows)]
#[path = "ffi/win.rs"]
mod ffi_win;

/// Crate version, as built.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod team {
    //! One definition of "a team build" for the service and the app (D-113). A build is a team
    //! build when `CORTEX_TEAM_ID` was set at build time; it must then be Apple's form of a team id,
    //! ten uppercase letters or digits. Anything else that is set there does not build at all, so a
    //! stray space or newline in a secret can never give a signed app whose service takes the
    //! unsigned path (or the other way round).

    /// The team id this build was made for (`None`: the unsigned build).
    pub const ID: Option<&str> = checked(option_env!("CORTEX_TEAM_ID"));

    // evaluated by every build of this crate, used or not
    const _: Option<&str> = checked(option_env!("CORTEX_TEAM_ID"));

    /// Apple's form of a team id: exactly ten uppercase ASCII letters or digits.
    #[must_use]
    pub const fn well_formed(t: &str) -> bool {
        let b = t.as_bytes();
        if b.len() != 10 {
            return false;
        }
        let mut i = 0;
        while i < b.len() {
            if !(b[i].is_ascii_uppercase() || b[i].is_ascii_digit()) {
                return false;
            }
            i += 1;
        }
        true
    }

    const fn checked(v: Option<&'static str>) -> Option<&'static str> {
        if let Some(t) = v {
            assert!(
                well_formed(t),
                "CORTEX_TEAM_ID must be ten uppercase letters or digits (Apple's team id), or unset"
            );
        }
        v
    }
}

pub mod app_proof {
    //! The app's proof for one request on the socket (D-109, made exact by D-113). The service
    //! hands out a one-time value; the app signs it **together with the request it is for and the
    //! service it is talking to**, so a value relayed by a program that sits on the socket's path
    //! proves nothing to the real service — the program is another process than the one the app
    //! saw — and nothing for any other request.
    use sha2::{Digest as _, Sha256};

    /// The first line of what is signed (the version of this message).
    pub const DOMAIN: &str = "cortex-app-proof-v2";
    /// The request header with the proof: `<nonce>.<signature hex>`.
    pub const HEADER: &str = "x-cortex-app-proof";

    /// A process's identity as both ends of the socket see it: its process id and its start time
    /// (seconds, microseconds). Used for both ends: the app names the service the kernel showed it
    /// and itself; the service compares with itself and with the process the kernel showed it.
    #[must_use]
    pub fn service_id(pid: u32, start: (u64, u64)) -> String {
        format!("{pid}.{}.{}", start.0, start.1)
    }

    /// Both ends of the connection a proof is for.
    #[derive(Debug, Clone, Copy)]
    pub struct Ends<'a> {
        /// The service, as the app's end of the socket named it.
        pub service: &'a str,
        /// The app itself (the service compares it with its end's peer).
        pub app: &'a str,
    }

    /// What the app signs: the nonce, both ends, the method, the request target exactly as sent
    /// (path and query) and the SHA-256 of the body bytes exactly as sent.
    #[must_use]
    pub fn message(nonce: &str, ends: Ends<'_>, method: &str, target: &str, body: &[u8]) -> String {
        format!(
            "{DOMAIN}\n{nonce}\n{}\n{}\n{method}\n{target}\n{}",
            ends.service,
            ends.app,
            hex::encode(Sha256::digest(body))
        )
    }
}

pub mod seal;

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
            let r = super::ffi_win::rights(p)?;
            let me = super::ffi_win::current_user()
                .ok_or_else(|| io::Error::other("the current user is not known"))?;
            Ok(entries_are_private(r.protected, &r.entries, &me))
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
            let owner = super::ffi_win::rights(p)?.owner.unwrap_or_default();
            Ok(
                Some(owner.as_str()) == super::ffi_win::current_user().as_deref()
                    || Some(owner.as_str()) == super::ffi_win::current_owner().as_deref(),
            )
        }
    }

    /// An access list is private when it is protected (nothing inherited) and every entry is an
    /// allow entry for `sid`.
    #[must_use]
    pub fn entries_are_private(protected: bool, entries: &[(bool, String)], sid: &str) -> bool {
        protected && !entries.is_empty() && entries.iter().all(|(allow, s)| *allow && s == sid)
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

/// The person's home folder: `HOME` on Unix; on Windows `HOME` when it is set (as Git Bash and
/// tests set it), else `USERPROFILE` (where Claude Code keeps `.claude`).
#[must_use]
pub fn user_home() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("HOME")
            .filter(|h| !h.is_empty())
            .or_else(|| std::env::var_os("USERPROFILE").filter(|h| !h.is_empty()))
            .map(std::path::PathBuf::from)
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME").map(std::path::PathBuf::from)
    }
}

/// A relative path as CORTEX stores it: parts joined by `/` on every system (Windows writes `\`,
/// D-104), so a record, an archive or an import reads the same on a Mac and on Windows.
#[must_use]
pub fn slash(p: &std::path::Path) -> String {
    let s = p.to_string_lossy();
    if cfg!(windows) {
        s.replace('\\', "/")
    } else {
        s.into_owned()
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
/// Unix, the NTFS file index on Windows (the file's creation time when the index cannot be read).
#[must_use]
pub fn file_id(path: &std::path::Path, m: &std::fs::Metadata) -> u64 {
    #[cfg(unix)]
    {
        let _ = path;
        std::os::unix::fs::MetadataExt::ino(m)
    }
    #[cfg(windows)]
    {
        ffi_win::file_index(path)
            .unwrap_or_else(|| std::os::windows::fs::MetadataExt::creation_time(m))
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

    /// The folder of the socket (`<record>/run`): a real folder (not a link) of this user, reachable
    /// by nobody else (mode 700; a wider mode is narrowed). Anything else is refused — the service
    /// does not bind there and the app does not connect (D-113). Every process of the same user can
    /// still replace what is inside; that is why the app checks who answers ([`LocalStream`]'s peer)
    /// before it says anything.
    pub fn private_run_dir(dir: &Path) -> io::Result<()> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
            let m = std::fs::symlink_metadata(dir)?;
            if !m.file_type().is_dir() {
                return Err(io::Error::other("the run folder is not a folder"));
            }
            if m.uid() != super::uid() {
                return Err(io::Error::other("the run folder belongs to another user"));
            }
            if m.permissions().mode() & 0o077 != 0 {
                super::rights::private_dir(dir)?;
            }
            Ok(())
        }
        #[cfg(windows)]
        {
            let _ = dir;
            Ok(())
        }
    }

    /// The socket file at `sock` is a socket of this user, not a link (Unix; a pipe on Windows has
    /// no file).
    #[must_use]
    pub fn socket_is_mine(sock: &Path) -> bool {
        #[cfg(unix)]
        {
            use std::os::unix::fs::{FileTypeExt as _, MetadataExt as _};
            std::fs::symlink_metadata(sock)
                .is_ok_and(|m| m.file_type().is_socket() && m.uid() == super::uid())
        }
        #[cfg(windows)]
        {
            let _ = sock;
            true
        }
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

    /// The descriptor, for the app's check of who answers (Unix).
    #[cfg(unix)]
    impl std::os::fd::AsRawFd for LocalStream {
        fn as_raw_fd(&self) -> std::os::fd::RawFd {
            self.s.as_raw_fd()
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
                self.s.read(buf, self.read_to.get())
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
                self.s.write(buf, self.write_to.get())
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
        let me = "S-1-5-21-1-2-3-500";
        let e = |list: &[(bool, &str)]| -> Vec<(bool, String)> {
            list.iter().map(|(a, s)| (*a, (*s).to_string())).collect()
        };
        assert!(rights::entries_are_private(true, &e(&[(true, me)]), me));
        // not protected: the parent's entries come in
        assert!(!rights::entries_are_private(false, &e(&[(true, me)]), me));
        // another entry (Administrators, Everyone, another user)
        assert!(!rights::entries_are_private(
            true,
            &e(&[(true, me), (true, "S-1-5-32-544")]),
            me
        ));
        assert!(!rights::entries_are_private(
            true,
            &e(&[(true, me), (true, "S-1-1-0")]),
            me
        ));
        // a deny entry is not "only me" either
        assert!(!rights::entries_are_private(true, &e(&[(false, "")]), me));
        assert!(!rights::entries_are_private(true, &[], me));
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

    /// D-113: one rule for "team build", shared by the service and the app.
    #[test]
    fn a_team_id_is_ten_uppercase_letters_or_digits() {
        for good in ["ABCDE12345", "STANDIN001", "0123456789", "ZZZZZZZZZZ"] {
            assert!(team::well_formed(good), "{good}");
        }
        for bad in [
            "",
            "STANDIN01",
            "ABCDE123456",
            "abcde12345",
            "ABCDE 1234",
            "ABCDE12345\n",
            " ABCDE1234",
            "ABCDE1234\t",
            "ABCDE-1234",
            "ÄBCDE12345",
        ] {
            assert!(!team::well_formed(bad), "{bad:?}");
        }
        // this build: either no team or a well-formed one (anything else does not compile)
        assert!(team::ID.is_none_or(team::well_formed));
        assert_eq!(team::ID, option_env!("CORTEX_TEAM_ID"));
    }

    /// D-113: the signed message names every part of the request and the service.
    #[test]
    fn the_proof_message_binds_the_request_and_the_service() {
        let e = |service, app| app_proof::Ends { service, app };
        let m = app_proof::message;
        let base = m("n1", e("42.7.9", "77.7.1"), "GET", "/api/app/token", b"");
        assert_eq!(
            base,
            "cortex-app-proof-v2\nn1\n42.7.9\n77.7.1\nGET\n/api/app/token\n\
             e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        for other in [
            m("n2", e("42.7.9", "77.7.1"), "GET", "/api/app/token", b""),
            m("n1", e("43.7.9", "77.7.1"), "GET", "/api/app/token", b""),
            m("n1", e("42.7.8", "77.7.1"), "GET", "/api/app/token", b""),
            m("n1", e("42.7.9", "78.7.1"), "GET", "/api/app/token", b""),
            m("n1", e("42.7.9", "77.7.2"), "GET", "/api/app/token", b""),
            m("n1", e("42.7.9", "77.7.1"), "POST", "/api/app/token", b""),
            m(
                "n1",
                e("42.7.9", "77.7.1"),
                "GET",
                "/api/app/token?x=1",
                b"",
            ),
            m("n1", e("42.7.9", "77.7.1"), "GET", "/api/lock", b""),
            m("n1", e("42.7.9", "77.7.1"), "GET", "/api/app/token", b"{}"),
        ] {
            assert_ne!(base, other);
        }
        assert_eq!(app_proof::service_id(42, (7, 9)), "42.7.9");
    }

    #[cfg(unix)]
    #[test]
    fn the_run_folder_must_be_a_private_folder_of_this_user() {
        let t = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
        let run = t.path().join("run");
        std::fs::create_dir(&run).ok();
        rights::set_mode(&run, 0o755).ok();
        assert!(link::private_run_dir(&run).is_ok());
        assert_eq!(rights::mode(&run).ok(), Some(0o700), "narrowed");
        // a link in its place is refused
        let real = t.path().join("elsewhere");
        std::fs::create_dir(&real).ok();
        let linked = t.path().join("linked");
        std::os::unix::fs::symlink(&real, &linked).ok();
        assert!(link::private_run_dir(&linked).is_err());
        // a file in its place too
        let f = t.path().join("file");
        std::fs::write(&f, b"").ok();
        assert!(link::private_run_dir(&f).is_err());
        // the socket: a real socket of this user, not a link to one
        let sock = run.join("s.sock");
        let _l = std::os::unix::net::UnixListener::bind(&sock).ok();
        assert!(link::socket_is_mine(&sock));
        let ln = run.join("l.sock");
        std::os::unix::fs::symlink(&sock, &ln).ok();
        assert!(!link::socket_is_mine(&ln));
        assert!(!link::socket_is_mine(&f));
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
