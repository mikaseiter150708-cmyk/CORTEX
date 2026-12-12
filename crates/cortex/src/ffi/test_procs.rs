//! Test fixtures of spec 23 §5: invented processes whose place in the process tree is what a real
//! agent, script or terminal would have. Test builds only.
//!
//! * [`orphan`]: the child starts in its own session (no controlling terminal) and its parent leaves
//!   at once, so launchd (pid 1) adopts it — like a launchd job or a Shortcuts "Run Shell Script".
//! * [`orphan_on_pty`]: the same, but the child gets a new pseudo terminal as its controlling
//!   terminal and on stdin, stdout and stderr — like a person in Terminal.app.
#![allow(
    unsafe_code,
    reason = "fork, setsid and the terminal ioctl of a test fixture have no safe wrapper"
)]

use std::os::unix::process::CommandExt as _;
use std::process::Command;

/// Make the spawned process an orphan in its own session without a terminal.
pub fn orphan(cmd: &mut Command) {
    // SAFETY: only async-signal-safe calls (fork, setsid, _exit) run between fork and exec.
    unsafe {
        cmd.pre_exec(|| {
            match libc::fork() {
                -1 => return Err(std::io::Error::last_os_error()),
                0 => {}
                _ => libc::_exit(0),
            }
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

/// A pseudo terminal: (master, slave). The master stays with the test; dropping it hangs up.
pub struct Pty {
    /// Master side (kept open while the child runs).
    master: std::os::fd::OwnedFd,
    slave: i32,
}

impl Drop for Pty {
    fn drop(&mut self) {
        // SAFETY: the slave descriptor was opened by `openpty` and is closed once.
        unsafe {
            libc::close(self.slave);
        }
    }
}

impl Pty {
    /// Read and drop what the processes on the terminal write, so that none of them hangs while it
    /// exits (a terminal's last close waits until its output was read).
    pub fn drain(&self) {
        let Ok(m) = self.master.try_clone() else {
            return;
        };
        std::thread::spawn(move || {
            use std::io::Read as _;
            let mut f = std::fs::File::from(m);
            let mut buf = [0u8; 4096];
            while matches!(f.read(&mut buf), Ok(n) if n > 0) {}
        });
    }
}

/// Open a pseudo terminal.
pub fn pty() -> std::io::Result<Pty> {
    let mut master = -1;
    let mut slave = -1;
    // SAFETY: openpty writes two descriptors; name, termios and winsize may be null.
    let rc = unsafe {
        libc::openpty(
            &raw mut master,
            &raw mut slave,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if rc != 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: `master` is a fresh descriptor owned by nobody else.
    let master = unsafe { <std::os::fd::OwnedFd as std::os::fd::FromRawFd>::from_raw_fd(master) };
    Ok(Pty { master, slave })
}

/// Like [`orphan`], with `pty` as controlling terminal and on fds 0, 1 and 2.
pub fn orphan_on_pty(cmd: &mut Command, pty: &Pty) {
    let slave = pty.slave;
    // SAFETY: only async-signal-safe calls run between fork and exec.
    unsafe {
        cmd.pre_exec(move || {
            match libc::fork() {
                -1 => return Err(std::io::Error::last_os_error()),
                0 => {}
                _ => libc::_exit(0),
            }
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            if libc::ioctl(slave, libc::TIOCSCTTY.into(), 0) == -1 {
                return Err(std::io::Error::last_os_error());
            }
            for fd in 0..3 {
                if libc::dup2(slave, fd) == -1 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
}

/// The spawned process forks once more and the first child leaves, so launchd adopts the second —
/// **without** a new session: it keeps the controlling terminal and the session of its parent
/// (`(cmd &)` in a shell). What an agent does to shed its ancestors.
pub fn double_fork(cmd: &mut Command) {
    // SAFETY: only async-signal-safe calls (fork, _exit) run between fork and exec.
    unsafe {
        cmd.pre_exec(|| {
            match libc::fork() {
                -1 => return Err(std::io::Error::last_os_error()),
                0 => {}
                _ => libc::_exit(0),
            }
            Ok(())
        });
    }
}

/// The spawned process leads a new session with `pty` as its controlling terminal and on fds 0,
/// 1 and 2, but stays the child of the spawner (a terminal emulator starting a tab's shell).
pub fn leader_on_pty(cmd: &mut Command, pty: &Pty) {
    let slave = pty.slave;
    // SAFETY: only async-signal-safe calls run between fork and exec.
    unsafe {
        cmd.pre_exec(move || {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            if libc::ioctl(slave, libc::TIOCSCTTY.into(), 0) == -1 {
                return Err(std::io::Error::last_os_error());
            }
            for fd in 0..3 {
                if libc::dup2(slave, fd) == -1 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
}

/// Let `fd` survive an `exec` (clear `FD_CLOEXEC`).
pub fn keep_across_exec(fd: i32) -> std::io::Result<()> {
    // SAFETY: fcntl on a descriptor this process owns; no memory is passed.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
    if flags == -1 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: as above.
    if unsafe { libc::fcntl(fd, libc::F_SETFD, flags & !libc::FD_CLOEXEC) } == -1 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// The socket behind a descriptor this process kept across an `exec`.
pub fn stream_from_fd(fd: i32) -> std::os::unix::net::UnixStream {
    // SAFETY: the descriptor was opened by this process before its exec and is owned by nobody else.
    unsafe { <std::os::unix::net::UnixStream as std::os::fd::FromRawFd>::from_raw_fd(fd) }
}
