//! Who answers on the service's socket (D-113, critic 7A round 2 finding 1).
//!
//! The socket lives in `<record>/run/`, a folder every process of the same user can write to. A
//! program could move the service's socket aside, listen on its path, relay a real nonce of the
//! service to this app and have it signed. So before the app says anything on a connection — a
//! request, a password, a proof — it asks the kernel who is at the other end and accepts only the
//! CORTEX service:
//!
//! * the same user (the peer's effective uid);
//! * **team build:** code that meets the team's requirement for the service
//!   (`anchor apple generic and identifier "app.cortex.service" and certificate leaf[subject.OU] =
//!   "<TEAMID>"`), checked by audit token;
//! * **unsigned build:** the exact `cortex` the bundle was made with — its code hash is built into
//!   this app by `scripts/bundle.sh` (`CORTEX_SERVICE_CDHASH`), and the person's password pinned this
//!   app's own code hash with the service (D-109), so the chain holds without any third party;
//! * both: the hardened runtime, no `get-task-allow`, not debugged, its program is the `cortex`
//!   **beside this app's own program** (the same bundle), and the image is still the one running
//!   when the checks end (no `exec` in between);
//! * **debug builds:** a `cortex` beside this program or under this workspace's `target/`.
//!
//! A release build that knows no service (built outside `bundle.sh`/`release.sh`) talks to none.
//! The answer is the service's identity (process id and start time): the app signs it, and its own,
//! into every proof ([`cortex_sys::app_proof::message`]); the service refuses a proof that names
//! another service or another app process. That matters: the kernel names the *last process that
//! used a listening socket* as the server, so a program can pass these checks by timing (shown by
//! `scripts/socket_relay.py`) — its relayed proofs are still refused. And nothing else reaches such
//! a program either: the service must prove its own key, the one this app pinned, before the app
//! sends anything, and every request is sealed to it (D-117, [`crate::app_key::exchange`]).
//!
//! Windows (D-104): the pipe's server is not checked in this version; the app holds no key there,
//! so it never signs a proof (docs/SECURITY.md).
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::path::{Path, PathBuf};

/// The service's code identifier (scripts/bundle.sh and release.sh sign `cortex` with it).
pub const SERVICE_IDENTIFIER: &str = "app.cortex.service";

/// What this app accepts at the other end of its socket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expect {
    /// A team build: this code requirement.
    Team(String),
    /// The unsigned build: this code hash (`CDHash`, lowercase hex).
    Code(String),
    /// A debug build: a `cortex` beside this program or under this workspace's `target/`.
    Dev,
    /// A release build that was given no service: nothing is accepted.
    Nothing,
}

/// The requirement of the service of team `team`.
#[must_use]
pub fn team_requirement(team: &str) -> String {
    format!(
        "anchor apple generic and identifier \"{SERVICE_IDENTIFIER}\" and certificate leaf[subject.OU] = \"{team}\""
    )
}

/// A code hash as `bundle.sh` writes it: 40 hex digits (SHA-1 or truncated SHA-256 `CDHash`).
fn code_hash(h: &str) -> Option<String> {
    (h.len() == 40 && h.bytes().all(|b| b.is_ascii_hexdigit())).then(|| h.to_ascii_lowercase())
}

/// What this build accepts (the one rule of [`cortex_sys::team`] for "team build").
#[must_use]
pub fn expected() -> Expect {
    if let Some(team) = cortex_sys::team::ID {
        return Expect::Team(team_requirement(team));
    }
    if cfg!(debug_assertions) {
        return Expect::Dev;
    }
    option_env!("CORTEX_SERVICE_CDHASH")
        .and_then(code_hash)
        .map_or(Expect::Nothing, Expect::Code)
}

/// What the kernel says about the other end of a connection.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facts {
    /// Its effective uid.
    pub uid: Option<u32>,
    /// Its process id.
    pub pid: Option<u32>,
    /// Its start time (seconds, microseconds).
    pub start: Option<(u64, u64)>,
    /// The code hash of its running image.
    pub cdhash: Option<String>,
    /// The kernel's code-signing flags of its running image.
    pub flags: Option<u32>,
    /// Its program file (resolved).
    pub path: Option<PathBuf>,
    /// It meets the team's requirement (asked only in a team build).
    pub team_ok: bool,
    /// The image is still the one that was checked (asked last).
    pub current: bool,
}

/// `CS_VALID`.
const CS_VALID: u32 = 0x1;
/// `CS_GET_TASK_ALLOW`.
const CS_GET_TASK_ALLOW: u32 = 0x4;
/// `CS_RUNTIME`.
const CS_RUNTIME: u32 = 0x1_0000;
/// `CS_DEBUGGED`.
const CS_DEBUGGED: u32 = 0x1000_0000;

fn hardened(flags: Option<u32>) -> bool {
    flags.is_some_and(|f| {
        f & CS_VALID != 0 && f & CS_RUNTIME != 0 && f & (CS_GET_TASK_ALLOW | CS_DEBUGGED) == 0
    })
}

/// Where this build looks for its service.
#[derive(Debug, Clone, Default)]
pub struct Place {
    /// This user's uid.
    pub uid: u32,
    /// `cortex` beside this app's own program (resolved).
    pub beside: Option<PathBuf>,
    /// This workspace's `target/` (debug builds only).
    pub target: Option<PathBuf>,
}

impl Place {
    /// The place of this process.
    #[must_use]
    pub fn here() -> Self {
        let beside = std::env::current_exe()
            .ok()
            .and_then(|e| std::fs::canonicalize(e).ok())
            .and_then(|e| e.parent().map(|d| d.join(service_file())))
            .and_then(|p| std::fs::canonicalize(p).ok());
        let target = if cfg!(debug_assertions) {
            std::fs::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target")).ok()
        } else {
            None
        };
        Self {
            uid: my_uid(),
            beside,
            target,
        }
    }
}

fn service_file() -> &'static str {
    if cfg!(windows) {
        "cortex.exe"
    } else {
        "cortex"
    }
}

#[cfg(unix)]
fn my_uid() -> u32 {
    cortex_sys::uid()
}

#[cfg(not(unix))]
const fn my_uid() -> u32 {
    0
}

/// Is the peer `f` the service this build expects? `Ok(service identity)` or why not.
pub fn judge(f: &Facts, e: &Expect, at: &Place) -> Result<String, &'static str> {
    if f.uid != Some(at.uid) {
        return Err("the peer runs as another user");
    }
    let (Some(pid), Some(start)) = (f.pid, f.start) else {
        return Err("the peer's process is not known");
    };
    let beside = f.path.is_some() && f.path == at.beside;
    let ok = match e {
        Expect::Nothing => return Err("this build was given no service (not made by bundle.sh)"),
        Expect::Team(_) => f.team_ok && hardened(f.flags) && beside,
        Expect::Code(h) => f.cdhash.as_deref() == Some(h.as_str()) && hardened(f.flags) && beside,
        Expect::Dev => {
            beside
                || f.path
                    .as_deref()
                    .zip(at.target.as_deref())
                    .is_some_and(|(p, t)| p.starts_with(t))
        }
    };
    if !ok {
        return Err("the peer is not the CORTEX service of this app");
    }
    if !f.current {
        return Err("the peer's image changed while it was checked");
    }
    Ok(cortex_sys::app_proof::service_id(pid, start))
}

/// This app's own identity (process id and start time), named in every proof: the service checks
/// it is the process at its end of the request's connection (D-113). `None` where the system does
/// not say (then no proof is made).
#[must_use]
pub fn me() -> Option<String> {
    static ME: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    ME.get_or_init(|| {
        #[cfg(target_os = "macos")]
        {
            let pid = std::process::id();
            let start = mac::start(i32::try_from(pid).ok()?)?;
            Some(cortex_sys::app_proof::service_id(pid, start))
        }
        #[cfg(not(target_os = "macos"))]
        {
            None
        }
    })
    .clone()
}

/// The last refusal written to the log (one line per new reason, not one per poll).
#[allow(
    clippy::print_stderr,
    reason = "the app's own log: a refused peer is worth one line where the person can look"
)]
pub(crate) fn tell(reason: &str) {
    static LAST: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    let mut last = LAST
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if *last != reason {
        reason.clone_into(&mut last);
        eprintln!("cortex-app: not talking to the socket: {reason}");
    }
}

/// Connect to the service at `sock` and check who answers. The connection and the service's
/// identity, or `None` (nothing was sent).
#[must_use]
pub fn connect(sock: &Path, e: &Expect) -> Option<(cortex_sys::link::LocalStream, String)> {
    match connect_checked(sock, e) {
        Ok(c) => Some(c),
        Err(reason) => {
            tell(&reason);
            None
        }
    }
}

#[cfg(target_os = "macos")]
fn connect_checked(
    sock: &Path,
    e: &Expect,
) -> Result<(cortex_sys::link::LocalStream, String), String> {
    use std::os::fd::AsRawFd as _;
    let dir = sock.parent().ok_or("the socket has no folder")?;
    cortex_sys::link::private_run_dir(dir).map_err(|e| format!("run folder: {e}"))?;
    if !cortex_sys::link::socket_is_mine(sock) {
        return Err("no socket of this user at the service's path".into());
    }
    let s = cortex_sys::link::connect(sock).map_err(|e| e.to_string())?;
    let team = match e {
        Expect::Team(r) => Some(r.as_str()),
        _ => None,
    };
    let f = mac::facts(s.as_raw_fd(), team);
    let id = judge(&f, e, &Place::here()).map_err(str::to_string)?;
    Ok((s, id))
}

#[cfg(not(target_os = "macos"))]
fn connect_checked(
    sock: &Path,
    _e: &Expect,
) -> Result<(cortex_sys::link::LocalStream, String), String> {
    // Windows: not checked in this version; the empty identity makes every proof impossible
    cortex_sys::link::connect(sock)
        .map(|s| (s, String::new()))
        .map_err(|e| e.to_string())
}

#[cfg(target_os = "macos")]
#[path = "ffi/peer_mac.rs"]
mod mac;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]
    use super::*;

    const HARD: u32 = CS_VALID | CS_RUNTIME;

    fn place() -> Place {
        Place {
            uid: 501,
            beside: Some(PathBuf::from(
                "/Applications/CORTEX.app/Contents/MacOS/cortex",
            )),
            target: Some(PathBuf::from("/work/target")),
        }
    }

    fn service() -> Facts {
        Facts {
            uid: Some(501),
            pid: Some(4242),
            start: Some((1_700_000_000, 5)),
            cdhash: Some("ab".repeat(20)),
            flags: Some(HARD),
            path: Some(PathBuf::from(
                "/Applications/CORTEX.app/Contents/MacOS/cortex",
            )),
            team_ok: true,
            current: true,
        }
    }

    /// Peers that are not the service, each for one reason.
    fn worse() -> Vec<(&'static str, Facts)> {
        vec![
            (
                "another user",
                Facts {
                    uid: Some(502),
                    ..service()
                },
            ),
            (
                "no uid",
                Facts {
                    uid: None,
                    ..service()
                },
            ),
            (
                "no pid",
                Facts {
                    pid: None,
                    ..service()
                },
            ),
            (
                "no start",
                Facts {
                    start: None,
                    ..service()
                },
            ),
            (
                "a copy elsewhere",
                Facts {
                    path: Some(PathBuf::from("/tmp/x/cortex")),
                    ..service()
                },
            ),
            (
                "no path",
                Facts {
                    path: None,
                    ..service()
                },
            ),
            (
                "not hardened",
                Facts {
                    flags: Some(CS_VALID),
                    ..service()
                },
            ),
            (
                "get-task-allow",
                Facts {
                    flags: Some(HARD | CS_GET_TASK_ALLOW),
                    ..service()
                },
            ),
            (
                "debugged",
                Facts {
                    flags: Some(HARD | CS_DEBUGGED),
                    ..service()
                },
            ),
            (
                "not valid",
                Facts {
                    flags: Some(CS_RUNTIME),
                    ..service()
                },
            ),
            (
                "exec'd meanwhile",
                Facts {
                    current: false,
                    ..service()
                },
            ),
        ]
    }

    #[test]
    fn only_the_bundles_own_service_is_accepted() {
        let code = Expect::Code("ab".repeat(20));
        let team = Expect::Team(team_requirement("ABCDE12345"));
        for e in [&code, &team] {
            assert_eq!(
                judge(&service(), e, &place()),
                Ok("4242.1700000000.5".into())
            );
        }
        let worse = worse();
        for (why, f) in &worse {
            assert!(judge(f, &code, &place()).is_err(), "code: {why}");
            assert!(judge(f, &team, &place()).is_err(), "team: {why}");
        }
        // unsigned: another build of `cortex` (a program the person never trusted)
        let other = Facts {
            cdhash: Some("cd".repeat(20)),
            ..service()
        };
        assert!(judge(&other, &code, &place()).is_err());
        assert!(judge(
            &Facts {
                cdhash: None,
                ..service()
            },
            &code,
            &place()
        )
        .is_err());
        // team: not the team's code
        assert!(judge(
            &Facts {
                team_ok: false,
                ..service()
            },
            &team,
            &place()
        )
        .is_err());
        // a release build without a service accepts nothing, not even the real one
        assert!(judge(&service(), &Expect::Nothing, &place()).is_err());
    }

    #[test]
    fn debug_builds_take_a_service_of_this_workspace_only() {
        let dev = Facts {
            flags: Some(0),
            cdhash: None,
            team_ok: false,
            path: Some(PathBuf::from("/work/target/debug/cortex")),
            ..service()
        };
        assert!(judge(&dev, &Expect::Dev, &place()).is_ok());
        let elsewhere = Facts {
            path: Some(PathBuf::from("/tmp/cortex")),
            ..dev.clone()
        };
        assert!(judge(&elsewhere, &Expect::Dev, &place()).is_err());
        assert!(judge(
            &Facts {
                uid: Some(0),
                ..dev
            },
            &Expect::Dev,
            &place()
        )
        .is_err());
    }

    #[test]
    fn this_build_expects_what_it_was_built_for() {
        match cortex_sys::team::ID {
            Some(t) => {
                assert_eq!(expected(), Expect::Team(team_requirement(t)));
                assert!(team_requirement(t).contains(&format!("= \"{t}\"")));
            }
            None => assert_eq!(expected(), Expect::Dev, "tests are debug builds"),
        }
        assert_eq!(code_hash(&"AB".repeat(20)), Some("ab".repeat(20)));
        assert_eq!(code_hash("ab"), None);
        assert_eq!(code_hash(&"zz".repeat(20)), None);
    }

    /// The real kernel facts of a real connection: a listener in this process is the peer.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_kernel_names_the_listening_process() {
        let t = std::env::temp_dir().join(format!("cxp{}", std::process::id()));
        let run = t.join("run");
        std::fs::create_dir_all(&run).unwrap();
        cortex_sys::rights::private_dir(&run).unwrap();
        let sock = run.join("cortexd.sock");
        let _ = std::fs::remove_file(&sock);
        let l = std::os::unix::net::UnixListener::bind(&sock).unwrap();
        // this test program is under the workspace's target/: a debug build takes it
        let (c, id) = connect_checked(&sock, &Expect::Dev).unwrap();
        let (_srv, _) = l.accept().unwrap();
        assert!(id.starts_with(&format!("{}.", std::process::id())), "{id}");
        {
            use std::os::fd::AsRawFd as _;
            let f = mac::facts(c.as_raw_fd(), None);
            assert_eq!(f.uid, Some(cortex_sys::uid()));
            assert!(f.current);
            assert_eq!(
                f.path,
                std::env::current_exe()
                    .ok()
                    .and_then(|p| std::fs::canonicalize(p).ok())
            );
        }
        // the unsigned build's rule: this process is not the bundle's `cortex`
        assert!(connect_checked(&sock, &Expect::Code("ab".repeat(20))).is_err());
        assert!(connect_checked(&sock, &Expect::Nothing).is_err());
        // a link at the socket's path is not even connected to
        let ln = run.join("link.sock");
        std::os::unix::fs::symlink(&sock, &ln).unwrap();
        assert!(connect_checked(&ln, &Expect::Dev).is_err());
        drop(l);
        let _ = std::fs::remove_dir_all(&t);
    }
}
