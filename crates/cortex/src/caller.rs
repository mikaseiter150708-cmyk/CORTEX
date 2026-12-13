//! Who is calling (spec 23 §2, refined by D-069). The socket and files of mode 600 prove only "the
//! same macOS user", never "the person": AI agents with a shell run as that user too. So the
//! **service** decides who a caller is, never the client — and a terminal alone is no proof of the
//! person either.
//!
//! When a connection on the Unix socket is accepted, the service takes the peer's pid
//! (`LOCAL_PEERPID`) and audit token (`LOCAL_PEERTOKEN`, which names the running image: it goes
//! stale when the process `exec`s) and decides the class from the process tree **at accept**
//! ([`decide`], kept in a small cache keyed by the full audit token):
//!
//! 1. **Agents** — a program of `known_clients.toml` among the caller and its ancestors (by program
//!    name or a path marker), or an agent environment variable of one of them (`KERN_PROCARGS2`,
//!    the list of 07 §4.1) → `cli:<agent>`.
//! 2. **The app** — the image the audit token names is CORTEX.app ([`AppImage`]): a build with a
//!    team id checks "Apple anchor, identifier `app.cortex.desktop`, team `CORTEX_TEAM_ID`"
//!    (`SecCodeCheckValidity`), an unsigned (ad-hoc) build the identifier and that it sits next to
//!    this service in the same bundle; both need the hardened runtime, no `get-task-allow`, not
//!    debugged. That image is **not yet the app**: it becomes [`Class::App`] only per request, when
//!    the request carries a proof made with the app's own key (D-109, [`crate::app_trust`]) — the
//!    audit token follows an `exec`, so the image alone is no proof. Debug builds with the feature
//!    `dev-identity` (and test builds) also accept a program called `cortex-app` under this
//!    workspace's `target/` — on an invented record only ([`Callers::for_record`]).
//! 3. **A terminal** — the caller has a controlling terminal, descends from its session's leader
//!    (it did not leave the tab's process tree), the session is hosted by an app bundle or `sshd`
//!    (not a `tmux` server, not a `script` or pty made by an orphan), and **no process attached to
//!    that terminal or in that session** is a known agent → [`Class::Terminal`]. It is the person
//!    ([`Class::Human`]) only after the person allowed that terminal in the app with Touch ID: a
//!    grant bound to the terminal device, the session and its leader's start time, which ends with
//!    the session or after 12 hours ([`Callers::resolve`]).
//! 4. Everything else → `cli:unknown`: its own client per program ("Script backup.sh"), approved
//!    like an agent.
//!
//! Doubt always gives the stricter class: an agent beats the app, an unreadable environment of an
//! ancestor of the same user is no proof of a person, a token whose image is gone is nobody.

#[path = "ffi/caller_sys.rs"]
pub mod sys;

use cortex_tools::clients;
use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// How long a decision is kept.
pub const KEEP: Duration = Duration::from_secs(60);
/// Decisions kept across connections.
const CACHE: usize = 64;
/// Ancestors looked at, at most.
const DEPTH: usize = 32;
/// A terminal grant lasts at most this long (D-069).
pub const GRANT_MS: i64 = 12 * 3_600_000;
/// An open terminal request is shown this long.
const REQUEST_MS: i64 = 10 * 60_000;
/// Terminal grants and requests kept, at most (spec 20: bounded).
const TERMS: usize = 16;

/// Bundle identifier of CORTEX.app (`app/src-tauri/tauri.conf.json`).
pub const APP_ID: &str = "app.cortex.desktop";

/// Agent environment variables (07 §4.1) and the agent they stand for.
pub const AGENT_ENV: [(&str, &str); 6] = [
    ("CLAUDECODE", "claude-code"),
    ("CLAUDE_CODE_ENTRYPOINT", "claude-code"),
    ("CODEX_SANDBOX", "codex"),
    ("CODEX_SANDBOX_NETWORK_DISABLED", "codex"),
    ("GEMINI_CLI", "gemini-cli"),
    ("CURSOR_AGENT", "cursor"),
];

/// The class of a caller (23 §2, D-069).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Class {
    /// CORTEX.app on the socket, its signature and hardened runtime checked.
    App,
    /// The app's window: the token of its web view over TCP. Reads and acts like the person, but
    /// is not the signed app: no Touch-ID proofs, no key, nothing that needs Touch ID (D-069).
    Window,
    /// A terminal the person allowed in the app with Touch ID (and no agent attached to it).
    Human,
    /// A terminal not (yet) allowed: no reads, no writes until the person confirms it in the app.
    Terminal,
    /// A known agent (its slug) among the caller, its ancestors and its terminal.
    Agent(String),
    /// Neither: scripts, launchd jobs, Shortcuts, unknown programs.
    Unknown,
}

/// A terminal session: device, session and its leader's start time (a grant is bound to it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TermKey {
    /// The terminal device (`e_tdev`).
    pub tdev: u32,
    /// The session (pid of its leader).
    pub sid: i32,
    /// Start time of the session leader: with the pid it names one session, not a reused pid.
    pub leader_start: (u64, u64),
}

/// A terminal as the person is shown it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Terminal {
    /// What the grant is bound to.
    pub key: TermKey,
    /// Its name (`ttys003`).
    pub tty: String,
    /// The programs from the session leader up (`zsh ← login ← Terminal`).
    pub chain: String,
}

/// A caller as the service sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    /// The class.
    pub class: Class,
    /// Pid of the peer.
    pub pid: Option<i32>,
    /// stdin and stdout of the peer are its controlling terminal (07 §4.1).
    pub tty_io: bool,
    /// The agent program found (for the profile's fingerprint).
    pub program: Option<clients::Program>,
    /// What names an unknown caller: its program, or the script its shell runs (finding 9).
    pub script: Option<String>,
    /// The terminal of a terminal caller.
    pub term: Option<Terminal>,
    /// The peer is the development stand-in of the app (`cortex-app` under `target/`); it counts
    /// only on an invented record ([`Callers::resolve`]).
    pub dev_app: bool,
    /// Code was slipped into the caller or its ancestors (`BASH_ENV`, `ENV`, `DYLD_*` …): an
    /// agent is then never the verified agent (D-071).
    pub tainted: bool,
    /// When the agent was matched by an argument of an interpreter (`node …/@google/gemini-cli/…`):
    /// the real path of that script, part of the agent's identity (D-072).
    pub agent_script: Option<String>,
    /// The running image is CORTEX.app (signature, hardened runtime). Not the app yet: the class
    /// stays `Unknown` until a request carries the app key's proof (D-109).
    pub app_image: Option<AppImage>,
}

/// How an image was recognised as CORTEX.app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppKind {
    /// Signed with the team id built into this service (`CORTEX_TEAM_ID`).
    Team,
    /// An unsigned (ad-hoc) build: identifier and place only, pinned by its code hash (D-109).
    AdHoc,
}

/// A running image that is CORTEX.app by its code signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppImage {
    /// Team-signed or ad-hoc.
    pub kind: AppKind,
    /// The code directory hash of the running image (hex).
    pub cdhash: String,
}

impl Caller {
    /// A caller of `class` without process facts.
    #[must_use]
    pub fn of(class: Class) -> Self {
        Self {
            class,
            pid: None,
            tty_io: false,
            program: None,
            script: None,
            term: None,
            dev_app: false,
            tainted: false,
            agent_script: None,
            app_image: None,
        }
    }

    /// The person at an interactive terminal.
    #[cfg(all(debug_assertions, feature = "dev-identity"))]
    #[must_use]
    pub fn human_tty() -> Self {
        Self {
            tty_io: true,
            ..Self::of(Class::Human)
        }
    }

    /// `app` | `window` | `cli:human` | `cli:terminal` | `cli:<agent>` | `cli:unknown`.
    #[must_use]
    pub fn label(&self) -> String {
        match &self.class {
            Class::App => "app".into(),
            Class::Window => "window".into(),
            Class::Human => "cli:human".into(),
            Class::Terminal => "cli:terminal".into(),
            Class::Agent(s) => format!("cli:{s}"),
            Class::Unknown => "cli:unknown".into(),
        }
    }

    /// The signed app on the socket — the only class that can give Touch-ID proofs.
    #[must_use]
    pub fn is_app(&self) -> bool {
        self.class == Class::App
    }

    /// The person: the app, its window or an allowed terminal. Reads the whole record.
    #[must_use]
    pub fn is_person(&self) -> bool {
        matches!(self.class, Class::App | Class::Window | Class::Human)
    }

    /// The value of the service's own header `x-cortex-caller` (set by the door guards, never
    /// taken from a client).
    #[must_use]
    pub fn header(&self) -> &'static str {
        match (&self.class, self.tty_io) {
            (Class::App, _) => "app",
            (Class::Window, _) => "window",
            (Class::Human, true) => "human-tty",
            (Class::Human, false) => "human",
            (Class::Terminal, _) => "terminal",
            (Class::Agent(_), _) => "agent",
            (Class::Unknown, _) => "unknown",
        }
    }
}

/// The service's own header that says whether a request comes from the person (app, window or an
/// allowed terminal with TTY). Both door guards remove it from every request and set it.
pub const PERSON_HEADER: &str = "x-cortex-caller";

/// The person (app, window or an allowed interactive terminal), from the header the guard set.
#[must_use]
pub fn person(headers: &axum::http::HeaderMap) -> bool {
    headers
        .get(PERSON_HEADER)
        .is_some_and(|v| v == "app" || v == "window" || v == "human-tty")
}

/// What the service needs to know about processes (tests give fakes).
pub trait Procs: Send + Sync {
    /// Parent, uid, terminal, start time.
    fn bsd(&self, pid: i32) -> Option<sys::Bsd>;
    /// Program path.
    fn exe(&self, pid: i32) -> Option<String>;
    /// Arguments and environment (same user only).
    fn command(&self, pid: i32) -> Option<(Vec<String>, Vec<String>)>;
    /// Device of a file descriptor if it is a character device.
    fn fd_rdev(&self, pid: i32, fd: i32) -> Option<u32>;
    /// The session (pid of its leader).
    fn sid(&self, pid: i32) -> Option<i32>;
    /// The processes of a user.
    fn pids_of(&self, uid: u32) -> Vec<i32>;
    /// The name of a terminal device.
    fn tty_name(&self, dev: u32) -> Option<String>;
    /// The working folder of a process.
    fn cwd(&self, pid: i32) -> Option<String>;
    /// Is the image `token` names (its program `exe`) CORTEX.app by its signature and hardened
    /// runtime? Not yet the app: see [`AppImage`].
    fn app_image(&self, token: [u32; 8], exe: &str) -> Option<AppImage>;
    /// Does `token` still name the running image of its pid (no `exec` since)?
    fn current(&self, token: [u32; 8]) -> bool;
}

/// The processes of this Mac.
#[derive(Debug, Default)]
pub struct SystemProcs;

// D-072 (critic L3) held a build guard here: the audit token follows an `exec` (test `sec23_r27`),
// so a process that connects and execs the signed app was the app for that connection. D-109 lifts
// it: an image that meets the requirement is only an [`AppImage`]; each request becomes the app's
// only with a proof made by the app's own key ([`crate::app_trust`], docs/SECURITY.md item 10).

/// The code requirement of CORTEX.app: Apple's anchor (Developer ID), our bundle identifier and our
/// team. A team build is what [`cortex_sys::team`] says — the one rule the app uses too (D-113): a
/// `CORTEX_TEAM_ID` that is not ten uppercase letters or digits does not build. Without a team id
/// the unsigned build's path applies (D-109).
#[must_use]
pub fn app_requirement() -> Option<String> {
    let team = cortex_sys::team::ID?;
    Some(format!(
        "anchor apple generic and identifier \"{APP_ID}\" and certificate leaf[subject.OU] = \"{team}\""
    ))
}

/// The development identity (23 §2 point 1): debug builds with the feature `dev-identity`, and test
/// builds. A program called `cortex-app` under this workspace's `target/` stands for the app.
#[cfg(any(test, all(debug_assertions, feature = "dev-identity")))]
pub fn dev_identity(exe: &str) -> bool {
    // keeps the marker in the binary, so the release check has something to look for
    if std::hint::black_box(DEV_IDENTITY_MARKER).is_empty() {
        return false;
    }
    let target = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    let Ok(target) = std::fs::canonicalize(target) else {
        return false;
    };
    let Ok(p) = std::fs::canonicalize(exe) else {
        return false;
    };
    p.starts_with(&target)
        && p.file_name()
            .is_some_and(|n| n == "cortex-app" || n == "cortex-app.exe")
}

#[cfg(not(any(test, all(debug_assertions, feature = "dev-identity"))))]
fn dev_identity(_exe: &str) -> bool {
    false
}

#[cfg(all(feature = "dev-identity", not(debug_assertions)))]
compile_error!("the dev-identity feature exists only in debug builds (spec 23 §2)");

/// Marker of the development identity; `scripts/check_no_dev_identity.sh` (test `sec23_t09`)
/// proves a release binary does not contain it.
#[cfg(any(test, all(debug_assertions, feature = "dev-identity")))]
pub const DEV_IDENTITY_MARKER: &str = "CORTEX_DEV_IDENTITY_V1";

impl Procs for SystemProcs {
    fn bsd(&self, pid: i32) -> Option<sys::Bsd> {
        sys::bsd(pid)
    }
    fn exe(&self, pid: i32) -> Option<String> {
        crate::mem::sys::path(pid)
    }
    fn command(&self, pid: i32) -> Option<(Vec<String>, Vec<String>)> {
        sys::command(pid)
    }
    fn fd_rdev(&self, pid: i32, fd: i32) -> Option<u32> {
        sys::fd_rdev(pid, fd)
    }
    fn sid(&self, pid: i32) -> Option<i32> {
        sys::sid(pid)
    }
    fn pids_of(&self, uid: u32) -> Vec<i32> {
        sys::pids_of(uid)
    }
    fn tty_name(&self, dev: u32) -> Option<String> {
        sys::tty_name(dev)
    }
    fn cwd(&self, pid: i32) -> Option<String> {
        sys::cwd(pid)
    }
    fn app_image(&self, token: [u32; 8], exe: &str) -> Option<AppImage> {
        if !sys::hardened(Some(token)) {
            return None;
        }
        let kind = match app_requirement() {
            // a team build knows only the team's app: the ad-hoc path does not exist in it
            Some(r) => sys::meets(Some(token), 0, &r).then_some(AppKind::Team)?,
            None => (sys::meets(Some(token), 0, &format!("identifier \"{APP_ID}\""))
                && beside_me(exe))
            .then_some(AppKind::AdHoc)?,
        };
        Some(AppImage {
            kind,
            cdhash: sys::cdhash(token)?,
        })
    }
    fn current(&self, token: [u32; 8]) -> bool {
        sys::current(token)
    }
}

/// An unsigned release: the app's program sits next to this service's own program, in the same
/// bundle (`CORTEX.app/Contents/MacOS/`). A program made elsewhere with the app's identifier is not
/// the app. Debug and test builds run from anywhere.
fn beside_me(exe: &str) -> bool {
    if cfg!(debug_assertions) {
        return true;
    }
    let dir = |p: &std::path::Path| {
        std::fs::canonicalize(p)
            .ok()
            .and_then(|c| c.parent().map(std::path::Path::to_path_buf))
    };
    match (
        std::env::current_exe().ok().as_deref().and_then(dir),
        dir(std::path::Path::new(exe)),
    ) {
        (Some(a), Some(b)) => a == b && a.ends_with("Contents/MacOS"),
        _ => false,
    }
}

fn base_name(p: &str) -> &str {
    // Windows paths use `\` and programs end in `.exe` (D-104)
    let name = p.rsplit(['/', '\\']).next().unwrap_or(p);
    let name = name.strip_suffix(".app").unwrap_or(name);
    name.strip_suffix(".exe")
        .or_else(|| name.strip_suffix(".EXE"))
        .unwrap_or(name)
}

/// The catalogued agent a program path (or its first arguments, for `node` clients) stands for,
/// and — when an argument matched — that argument (the agent's script, D-072).
fn agent_match(
    known: &[clients::Known],
    exe: &str,
    args: &[String],
) -> Option<(String, Option<String>)> {
    let name = base_name(exe);
    if let Some(k) = known.iter().find(|k| k.exe.iter().any(|e| e == name)) {
        return Some((k.slug.clone(), None));
    }
    let marked = |h: &str| {
        known.iter().find(|k| {
            k.paths
                .iter()
                .any(|m| !m.is_empty() && h.contains(m.as_str()))
        })
    };
    if let Some(k) = marked(exe) {
        return Some((k.slug.clone(), None));
    }
    for a in args.iter().take(3) {
        if let Some(k) = marked(a) {
            return Some((k.slug.clone(), Some(a.clone())));
        }
    }
    None
}

/// [`agent_match`] without the argument.
fn agent_of(known: &[clients::Known], exe: &str, args: &[String]) -> Option<String> {
    agent_match(known, exe, args).map(|(slug, _)| slug)
}

/// The agent an environment names.
fn agent_env(env: &[String]) -> Option<&'static str> {
    env.iter().find_map(|kv| {
        let k = kv.split('=').next().unwrap_or("");
        AGENT_ENV.iter().find(|(n, _)| *n == k).map(|(_, s)| *s)
    })
}

/// A terminal session may be the person's only when a terminal app hosts it: the topmost program
/// below launchd is inside an app bundle (Terminal, iTerm, Ghostty …) or is `sshd`. A `tmux`
/// server, `script` or a pty made by an orphan have no such host (D-069). This is a hurdle, not the
/// proof: the proof is the person's Touch-ID grant.
fn hosted(top: Option<&str>) -> bool {
    top.is_some_and(|t| {
        t.contains(".app/Contents/MacOS/")
            // iTerm2 keeps its sessions in a server it copies out of its bundle
            || (t.contains("/Library/Application Support/iTerm2/")
                && base_name(t).starts_with("iTermServer-"))
            || t == "/usr/sbin/sshd"
            || t == "/usr/libexec/sshd-session"
    })
}

/// A catalogued agent attached to the terminal `tdev` or living in the session `sid` — not only
/// among the caller's ancestors (an agent in the same tab whose child shed its ancestry).
fn attached_agent(
    p: &dyn Procs,
    known: &[clients::Known],
    tdev: u32,
    sid: i32,
    uid: u32,
) -> Option<String> {
    for q in p.pids_of(uid) {
        let Some(b) = p.bsd(q) else { continue };
        let same = (b.ctty && b.tdev == tdev) || p.sid(q) == Some(sid);
        if !same {
            continue;
        }
        let (args, env) = p.command(q).unwrap_or_default();
        if let Some(e) = p.exe(q) {
            if let Some(slug) = agent_of(known, &e, &args) {
                return Some(slug);
            }
        }
        if let Some(slug) = agent_env(&env) {
            return Some(slug.to_string());
        }
    }
    None
}

/// The kind of interpreter a program is (its file name), if it runs scripts.
fn interpreter(path: &str) -> Option<&'static str> {
    let n = base_name(path).to_ascii_lowercase();
    match n.as_str() {
        "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish" => Some("shell"),
        "node" => Some("node"),
        "ruby" => Some("ruby"),
        "perl" => Some("perl"),
        "osascript" => Some("osascript"),
        // `env` starts another program; whatever it runs is not told by a script argument
        "env" => Some("env"),
        _ if n.starts_with("python") => Some("python"),
        _ => None,
    }
}

/// The flags each interpreter may carry in front of an approved script: they change neither
/// what code runs nor where it comes from (D-072). Everything else (`-s`, `-`, `-c`, `-e`, `-m`,
/// `-i`, `-r`, `--rcfile`, `--init-file`, `--require` …) runs other code than the script.
fn harmless(kind: &str, flag: &str) -> bool {
    let list: &[&str] = match kind {
        "shell" => &[
            "-e",
            "-u",
            "-x",
            "-v",
            "-eu",
            "-ue",
            "-ex",
            "-xe",
            "-eux",
            "-eo",
            "--norc",
            "--noprofile",
            "--posix",
        ],
        "python" => &[
            "-u", "-B", "-E", "-I", "-s", "-S", "-O", "-OO", "-q", "-b", "-bb", "-R",
        ],
        "node" => &[
            "--no-warnings",
            "--enable-source-maps",
            "--no-deprecation",
            "--trace-warnings",
        ],
        "ruby" => &["-w", "-W", "-W0", "-W1", "-W2"],
        "perl" => &["-w", "-W", "-X", "-T", "-t"],
        _ => &[],
    };
    list.contains(&flag)
}

/// The script an interpreter runs, when its argument list is exactly
/// `interpreter [harmless flags] script [arguments]`; `None` otherwise (code from stdin, `-c`,
/// `--rcfile` …): such a caller is never an approved script (D-072).
fn script_arg<'a>(kind: &str, args: &'a [String]) -> Option<&'a String> {
    if kind == "env" || (kind == "osascript" && args.iter().skip(1).any(|a| a.starts_with('-'))) {
        return None;
    }
    let mut it = args.iter().skip(1);
    while let Some(a) = it.next() {
        if a == "--" {
            return it.next();
        }
        if a == "-" {
            return None;
        }
        if a.starts_with('-') {
            if harmless(kind, a) {
                continue;
            }
            return None;
        }
        return Some(a);
    }
    None
}

/// A short hash of a file's content (cached by path, size and change time; bounded).
pub fn file_hash(path: &str) -> Option<String> {
    use sha2::{Digest, Sha256};
    type Hashes = VecDeque<((String, u64, i64), String)>;
    static H: OnceLock<Mutex<Hashes>> = OnceLock::new();
    let meta = std::fs::metadata(path).ok()?;
    let key = (
        path.to_string(),
        meta.len(),
        meta.modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| i64::try_from(d.as_nanos()).unwrap_or(i64::MAX)),
    );
    let cache = H.get_or_init(|| Mutex::new(VecDeque::new()));
    if let Some((_, h)) = cache
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .find(|(k, _)| *k == key)
    {
        return Some(h.clone());
    }
    let mut f = std::fs::File::open(path).ok()?;
    let mut d = Sha256::new();
    std::io::copy(&mut f, &mut d).ok()?;
    let h = hex::encode(&d.finalize()[..8]);
    let mut c = cache.lock().unwrap_or_else(PoisonError::into_inner);
    if c.len() >= CACHE {
        c.pop_front();
    }
    c.push_back((key, h.clone()));
    Some(h)
}

/// Variables that slip code into a shell or a program: their holder is never the program it looks
/// like (D-071).
fn taint_of(env: &[String]) -> Vec<String> {
    const SLIPS: [&str; 12] = [
        "BASH_ENV",
        "ENV",
        "ZDOTDIR",
        "PYTHONPATH",
        "PYTHONSTARTUP",
        "PYTHONHOME",
        "NODE_OPTIONS",
        "NODE_PATH",
        "PERL5OPT",
        "PERL5LIB",
        "RUBYOPT",
        "RUBYLIB",
    ];
    env.iter()
        .filter_map(|kv| {
            let (k, v) = kv.split_once('=')?;
            (SLIPS.contains(&k) || k.starts_with("DYLD_")).then(|| {
                use sha2::{Digest, Sha256};
                format!("{k}={}", hex::encode(&Sha256::digest(v.as_bytes())[..4]))
            })
        })
        .collect()
}

/// What names an unknown caller: its program, or — when it is this CLI started by an interpreter,
/// or an interpreter itself — the interpreter and the script it runs, with a hash of the script's
/// content (D-071: an approval belongs to that file). An interpreter that runs anything but exactly
/// a script (code from stdin, `-c`, `--rcfile` …) is "unverified", named by a hash of its whole
/// argument list (D-072).
fn script_of(p: &dyn Procs, pid: i32, me: &sys::Bsd, exe: &str) -> String {
    use sha2::{Digest, Sha256};
    let hashed = |path: &str| file_hash(path).unwrap_or_else(|| "unreadable".into());
    // the program that decides what runs: the CLI's parent, or the caller itself
    let (who, prog) = if base_name(exe) == "cortex" && me.ppid > 1 {
        match p.exe(me.ppid) {
            Some(pe) => (me.ppid, pe),
            None => return "an unknown program".into(),
        }
    } else if exe.is_empty() {
        return "an unknown program".into();
    } else {
        (pid, exe.to_string())
    };
    let Some(kind) = interpreter(&prog) else {
        return format!("#{} {prog}", hashed(&prog));
    };
    let args = p.command(who).map(|c| c.0).unwrap_or_default();
    let script = script_arg(kind, &args).and_then(|a| {
        let full = if a.starts_with('/') {
            Some(a.clone())
        } else {
            p.cwd(who).map(|d| format!("{d}/{a}"))
        };
        full.filter(|f| std::path::Path::new(f).is_file())
            .map(|f| (a.clone(), f))
    });
    match script {
        Some((shown, full)) => format!("#{} {prog} {shown}", hashed(&full)),
        None => {
            let all = args.join("\u{0}");
            let h = hex::encode(&Sha256::digest(all.as_bytes())[..6]);
            let shown: String = args.join(" ").chars().take(120).collect();
            format!("unverified #{h} {prog} {shown}")
        }
    }
}

/// Decide the class of the process `pid` (peer of a socket of the user `uid`) from the process
/// tree. `token` names the image that connected: the app check uses it, and when it is stale the
/// facts read by pid belong to another image, so the caller is nobody (`Unknown`). Without a token
/// (a TCP peer found by its port) the app cannot be recognised.
#[allow(
    clippy::too_many_lines,
    reason = "one walk, then the classes in the order of D-069"
)]
pub fn classify(p: &dyn Procs, pid: Option<i32>, token: Option<[u32; 8]>, uid: u32) -> Caller {
    let Some(pid) = pid else {
        return Caller::of(Class::Unknown);
    };
    let unknown = |script: Option<String>| Caller {
        pid: Some(pid),
        script,
        ..Caller::of(Class::Unknown)
    };
    let Some(me) = p.bsd(pid) else {
        return unknown(None);
    };
    let known = clients::known();
    let sid = p.sid(pid);
    let mut doubt = false;
    let mut agent: Option<(String, Option<clients::Program>)> = None;
    let mut agent_script: Option<String> = None;
    let mut env_agent: Option<&'static str> = None;
    let mut taint: Vec<String> = Vec::new();
    let mut saw_leader = false;
    let mut top: Option<String> = None;
    let mut chain: Vec<String> = Vec::new();
    let mut cur = pid;
    let mut info = me;
    for depth in 0..DEPTH {
        if Some(cur) == sid {
            saw_leader = true;
        }
        let exe = p.exe(cur);
        let own = info.uid == uid;
        let cmd = if own { p.command(cur) } else { None };
        if own && cmd.is_none() && cur > 1 {
            // a process of this user whose environment cannot be read is no proof of a person
            doubt = true;
        }
        let (args, env) = cmd.unwrap_or_default();
        taint.extend(taint_of(&env));
        if let Some(e) = exe.as_deref() {
            if let Some((slug, arg)) = agent_match(&known, e, &args) {
                let prog = clients::Program {
                    path: e.to_string(),
                    team_id: String::new(),
                    signing_id: String::new(),
                };
                // an interpreter matched by its script's path: the script is part of the identity
                agent_script = arg.map(|a| {
                    let full = if a.starts_with('/') {
                        Some(a.clone())
                    } else {
                        p.cwd(cur).map(|d| format!("{d}/{a}"))
                    };
                    full.and_then(|f| std::fs::canonicalize(&f).ok())
                        .map_or_else(
                            || format!("unreadable {a}"),
                            |f| f.to_string_lossy().into_owned(),
                        )
                });
                agent = Some((slug, Some(prog)));
                break;
            }
            if saw_leader {
                chain.push(base_name(e).to_string());
            }
        } else if own && cur > 1 {
            doubt = true;
        }
        // a variable names an agent, but proves nothing: keep looking for its program (D-071)
        if env_agent.is_none() {
            env_agent = agent_env(&env);
        }
        if info.ppid <= 1 || info.ppid == cur || depth + 1 == DEPTH {
            if depth + 1 == DEPTH {
                doubt = true;
            }
            top = exe;
            break;
        }
        cur = info.ppid;
        match p.bsd(cur) {
            Some(b) => info = b,
            None => {
                doubt = true;
                break;
            }
        }
    }
    let agent = agent.or_else(|| env_agent.map(|slug| (slug.to_string(), None)));
    if let Some((slug, program)) = agent {
        return Caller {
            pid: Some(pid),
            program,
            tainted: !taint.is_empty(),
            agent_script,
            ..Caller::of(Class::Agent(slug))
        };
    }
    let exe = p.exe(pid).unwrap_or_default();
    if let Some(t) = token {
        if !exe.is_empty() {
            if let Some(img) = p.app_image(t, &exe) {
                // the image is CORTEX.app; the app it is only with its key's proof (D-109)
                return Caller {
                    pid: Some(pid),
                    app_image: Some(img),
                    ..Caller::of(Class::Unknown)
                };
            }
        }
        if !p.current(t) {
            // the image that connected is gone: what was read by pid belongs to another one
            return unknown(None);
        }
    }
    let dev_app = !exe.is_empty() && dev_identity(&exe);
    if me.ctty
        && !doubt
        && me.uid == uid
        && me.tdev != u32::MAX
        && saw_leader
        && hosted(top.as_deref())
    {
        if let Some(sid) = sid {
            if let Some(slug) = attached_agent(p, &known, me.tdev, sid, uid) {
                return Caller {
                    pid: Some(pid),
                    ..Caller::of(Class::Agent(slug))
                };
            }
            if let Some(leader) = p.bsd(sid) {
                let tty = |fd| p.fd_rdev(pid, fd).is_some_and(|d| d == me.tdev);
                let key = TermKey {
                    tdev: me.tdev,
                    sid,
                    leader_start: leader.start,
                };
                return Caller {
                    class: Class::Terminal,
                    pid: Some(pid),
                    tty_io: tty(0) && tty(1),
                    program: None,
                    script: None,
                    tainted: false,
                    agent_script: None,
                    app_image: None,
                    term: Some(Terminal {
                        key,
                        tty: p
                            .tty_name(me.tdev)
                            .unwrap_or_else(|| format!("tty {}", me.tdev)),
                        chain: chain.join(" ← "),
                    }),
                    dev_app,
                };
            }
        }
    }
    let mut label = script_of(p, pid, &me, &exe);
    if !taint.is_empty() {
        // code slipped in through the environment: never the script that was allowed
        label = format!("with {} {label}", taint.join(","));
    }
    Caller {
        dev_app,
        tainted: !taint.is_empty(),
        ..unknown(Some(label))
    }
}

/// Cached decisions: (audit token, uid) → when decided, the caller.
type Cache = VecDeque<(([u32; 8], u32), Instant, Caller)>;

fn cache() -> &'static Mutex<Cache> {
    static C: OnceLock<Mutex<Cache>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(VecDeque::new()))
}

/// The class of the peer of a socket connection, decided when it is accepted (D-069, finding 3).
/// Kept at most 60 s in a cache of 64 keyed by the **full audit token**: the token changes with
/// every `exec`, so a process that connected and then became another program never meets the
/// decision of that other program. No token, no class: `Unknown`.
pub fn decide(p: &dyn Procs, pid: Option<i32>, token: Option<[u32; 8]>, uid: u32) -> Caller {
    let Some(t) = token else {
        return Caller {
            pid,
            ..Caller::of(Class::Unknown)
        };
    };
    {
        let mut c = cache().lock().unwrap_or_else(PoisonError::into_inner);
        c.retain(|(_, at, _)| at.elapsed() < KEEP);
        if let Some((_, _, hit)) = c.iter().find(|(k, _, _)| *k == (t, uid)) {
            return hit.clone();
        }
    }
    let caller = classify(p, pid, token, uid);
    let mut c = cache().lock().unwrap_or_else(PoisonError::into_inner);
    if c.len() >= CACHE {
        c.pop_front();
    }
    c.push_back(((t, uid), Instant::now(), caller.clone()));
    caller
}

/// Decisions in the shared cache (at most 64).
#[cfg(test)]
pub fn cached() -> usize {
    cache().lock().unwrap_or_else(PoisonError::into_inner).len()
}

/// How a service decides.
#[derive(Debug, Clone)]
enum Mode {
    /// Look at the processes (the service).
    System,
    /// One caller for every connection (unit tests of other features, and debug builds with
    /// `dev-identity` started with `CORTEX_DEV_CALLER` on an invented record).
    Fixed(Box<Caller>),
}

/// A terminal waiting for the person's Touch ID.
#[derive(Debug, Clone)]
pub struct TermRequest {
    /// `trm_…`: answered through the approval routes and panel.
    pub id: String,
    /// What the terminal prints and the panel shows, so the person can match them (D-071).
    pub code: String,
    /// The terminal.
    pub term: Terminal,
    /// When it asked.
    pub created: i64,
}

#[derive(Debug, Default)]
struct Terms {
    granted: VecDeque<(TermKey, i64)>,
    open: VecDeque<TermRequest>,
    /// "Not now" / "Never": no new panel for that session for a while
    quiet: VecDeque<(TermKey, i64)>,
}

/// The caller detection of one service: its mode, whether the development identity counts, and
/// the terminals the person allowed.
pub struct Callers {
    mode: Mutex<Mode>,
    procs: Box<dyn Procs>,
    dev_ok: bool,
    terms: Mutex<Terms>,
}

impl std::fmt::Debug for Callers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Callers").finish_non_exhaustive()
    }
}

impl Default for Callers {
    fn default() -> Self {
        Self::new()
    }
}

impl Callers {
    /// The detection of a service without a record folder (the development identity does not
    /// count). Test builds start with a fixed caller (an allowed terminal without TTY: reads like
    /// before, writes as machine) so that tests of other features do not depend on the process tree
    /// they run in; the spec-23 tests switch to [`Self::system`].
    #[must_use]
    pub fn new() -> Self {
        Self::with_dev(false)
    }

    /// The detection of the service of the record at `root`: the development identity counts only
    /// on an invented record (D-069; never the person's folder in `~/Library/Application Support`).
    #[must_use]
    pub fn for_record(root: &std::path::Path) -> Self {
        Self::with_dev(cfg!(any(test, feature = "dev-identity")) && invented_record(root))
    }

    fn with_dev(dev_ok: bool) -> Self {
        let mode = if cfg!(test) {
            Mode::Fixed(Box::new(Caller::of(Class::Human)))
        } else {
            dev_caller().map_or(Mode::System, |c| Mode::Fixed(Box::new(c)))
        };
        Self {
            mode: Mutex::new(mode),
            procs: Box::new(SystemProcs),
            dev_ok,
            terms: Mutex::new(Terms::default()),
        }
    }

    /// Look at the real processes (the spec-23 tests; a service starts that way).
    #[cfg(test)]
    pub fn system(&self) {
        *self.mode.lock().unwrap_or_else(PoisonError::into_inner) = Mode::System;
    }

    /// Every connection is `c` (the macOS tests of spec 23).
    #[cfg(all(test, target_os = "macos"))]
    pub fn fixed(&self, c: Caller) {
        *self.mode.lock().unwrap_or_else(PoisonError::into_inner) = Mode::Fixed(Box::new(c));
    }

    /// The service looks at the real processes.
    pub fn is_system(&self) -> bool {
        matches!(
            *self.mode.lock().unwrap_or_else(PoisonError::into_inner),
            Mode::System
        )
    }

    /// Test builds of other features (fixed caller) do not ask for Touch-ID proofs; the spec-23
    /// tests run with the real detection, where they are always asked for. Never in a service.
    pub fn proofs_waived(&self) -> bool {
        cfg!(test) && !self.is_system()
    }

    /// The caller behind a connection, from the facts decided at accept: the service's own
    /// overlays — the development identity on an invented record, the person's terminal grants.
    /// In a test build with a fixed caller `tty_hint` (the old `x-cortex-tty` of the tests of other
    /// features) stands for a terminal on stdin and stdout. Never in a service build.
    pub fn resolve(&self, facts: &Caller, tty_hint: bool, now: i64) -> Caller {
        let mode = self
            .mode
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Mode::Fixed(c) = mode {
            let tty_io = c.tty_io || (cfg!(test) && tty_hint && c.class == Class::Human);
            return Caller {
                pid: facts.pid,
                tty_io,
                ..*c
            };
        }
        let mut c = facts.clone();
        if c.dev_app && self.dev_ok && matches!(c.class, Class::Unknown | Class::Terminal) {
            return Caller {
                class: Class::App,
                term: None,
                script: None,
                ..c
            };
        }
        if c.class == Class::Terminal {
            if let Some(t) = &c.term {
                if self.granted(&t.key, now) {
                    c.class = Class::Human;
                }
            }
        }
        c
    }

    fn alive(&self, k: &TermKey) -> bool {
        self.procs
            .bsd(k.sid)
            .is_some_and(|b| b.start == k.leader_start)
    }

    fn granted(&self, k: &TermKey, now: i64) -> bool {
        let mut t = self.terms.lock().unwrap_or_else(PoisonError::into_inner);
        t.granted.retain(|(_, until)| *until > now);
        let hit = t.granted.iter().any(|(g, _)| g == k);
        drop(t);
        if hit && !self.alive(k) {
            // the session ended: its grant ends with it
            let mut t = self.terms.lock().unwrap_or_else(PoisonError::into_inner);
            t.granted.retain(|(g, _)| g != k);
            return false;
        }
        hit
    }

    /// Ask the person about a terminal: the id and code of its open request, and whether it is
    /// new (the app is to be told). `None` while the person said "Not now" or "Never" for that
    /// session, or while 16 other terminals wait (older requests are never pushed out, D-071).
    pub fn ask_terminal(&self, term: &Terminal, now: i64) -> Option<(String, String, bool)> {
        // 4 letters and digits that cannot be mistaken for each other
        const ALPHA: &[u8] = b"ACDEFHJKMNPRTWXY3479";
        let mut t = self.terms.lock().unwrap_or_else(PoisonError::into_inner);
        t.open.retain(|r| now - r.created < REQUEST_MS);
        t.quiet.retain(|(_, until)| *until > now);
        if t.quiet.iter().any(|(k, _)| *k == term.key) {
            return None;
        }
        if let Some(r) = t.open.iter().find(|r| r.term.key == term.key) {
            return Some((r.id.clone(), r.code.clone(), false));
        }
        if t.open.len() >= TERMS {
            return None;
        }
        let id = format!("trm_{}", hex::encode(rand::random::<[u8; 10]>()));
        let code: String = rand::random::<[u8; 4]>()
            .iter()
            .map(|b| char::from(ALPHA[usize::from(*b) % ALPHA.len()]))
            .collect();
        t.open.push_back(TermRequest {
            id: id.clone(),
            code: code.clone(),
            term: term.clone(),
            created: now,
        });
        Some((id, code, true))
    }

    /// The open terminal requests.
    pub fn terminal_requests(&self, now: i64) -> Vec<TermRequest> {
        let mut t = self.terms.lock().unwrap_or_else(PoisonError::into_inner);
        t.open.retain(|r| now - r.created < REQUEST_MS);
        t.open.iter().cloned().collect()
    }

    /// One open terminal request.
    pub fn terminal_request(&self, id: &str, now: i64) -> Option<TermRequest> {
        self.terminal_requests(now).into_iter().find(|r| r.id == id)
    }

    /// The person's answer to a terminal request (after the proof was checked): `allow` grants the
    /// session for 12 hours at most; anything else keeps it quiet for ten minutes.
    pub fn answer_terminal(&self, id: &str, allow: bool, now: i64) -> bool {
        let mut t = self.terms.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(i) = t.open.iter().position(|r| r.id == id) else {
            return false;
        };
        let Some(r) = t.open.remove(i) else {
            return false;
        };
        if allow {
            if t.granted.len() >= TERMS {
                t.granted.pop_front();
            }
            t.granted.push_back((r.term.key, now + GRANT_MS));
        } else {
            if t.quiet.len() >= TERMS {
                t.quiet.pop_front();
            }
            t.quiet.push_back((r.term.key, now + REQUEST_MS));
        }
        true
    }
}

/// `CORTEX_DEV_CALLER` (`app` | `human-tty` | `human` | `unknown`): one class for every connection
/// of a service started for the integration tests. Only debug builds with `dev-identity`, and only
/// on an invented record ([`invented_record`]).
#[cfg(all(debug_assertions, feature = "dev-identity"))]
fn dev_caller() -> Option<Caller> {
    let v = std::env::var("CORTEX_DEV_CALLER").ok()?;
    let home = std::env::var_os("CORTEX_HOME")?;
    if !invented_record(std::path::Path::new(&home)) {
        return None;
    }
    Some(match v.as_str() {
        "app" => Caller::of(Class::App),
        "human-tty" => Caller::human_tty(),
        "human" => Caller::of(Class::Human),
        _ => Caller::of(Class::Unknown),
    })
}

/// An invented record of development and tests: under a `target/` folder, the repository's
/// `.dev-home` or the system's temporary folders — never the person's own folder in
/// `~/Library/Application Support`.
pub fn invented_record(p: &std::path::Path) -> bool {
    let names: Vec<_> = p
        .components()
        .map(|c| c.as_os_str().to_os_string())
        .collect();
    let temp = [
        "/tmp/",
        "/private/tmp/",
        "/var/folders/",
        "/private/var/folders/",
    ]
    .iter()
    .any(|t| p.starts_with(t));
    !names.iter().any(|n| n == "Application Support")
        && (temp || names.iter().any(|n| n == "target" || n == ".dev-home"))
}

#[cfg(not(all(debug_assertions, feature = "dev-identity")))]
fn dev_caller() -> Option<Caller> {
    None
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::unnecessary_wraps,
        clippy::type_complexity,
        reason = "test code"
    )]
    use super::*;
    use std::collections::HashMap;

    #[derive(Default)]
    struct Fake {
        procs: HashMap<i32, (sys::Bsd, String, Option<Vec<String>>, i32)>,
        rdev: HashMap<(i32, i32), u32>,
        app: Option<i32>,
        stale: bool,
    }
    impl Fake {
        /// pid, parent, program, environment (None = unreadable), terminal, session
        fn add(
            &mut self,
            id: i32,
            parent: i32,
            exe: &str,
            env: Option<&[&str]>,
            ctty: bool,
            sid: i32,
        ) {
            let b = sys::Bsd {
                ppid: parent,
                uid: 501,
                ctty,
                tdev: 7,
                start: (1, 0),
            };
            self.procs.insert(
                id,
                (
                    b,
                    exe.into(),
                    env.map(|e| e.iter().map(|s| (*s).to_string()).collect()),
                    sid,
                ),
            );
        }
    }
    impl Procs for Fake {
        fn bsd(&self, pid: i32) -> Option<sys::Bsd> {
            self.procs.get(&pid).map(|p| p.0)
        }
        fn exe(&self, pid: i32) -> Option<String> {
            self.procs.get(&pid).map(|p| p.1.clone())
        }
        fn command(&self, pid: i32) -> Option<(Vec<String>, Vec<String>)> {
            self.procs
                .get(&pid)
                .and_then(|p| p.2.clone().map(|e| (Vec::new(), e)))
        }
        fn fd_rdev(&self, pid: i32, fd: i32) -> Option<u32> {
            self.rdev.get(&(pid, fd)).copied()
        }
        fn sid(&self, pid: i32) -> Option<i32> {
            self.procs.get(&pid).map(|p| p.3)
        }
        fn pids_of(&self, _uid: u32) -> Vec<i32> {
            let mut v: Vec<i32> = self.procs.keys().copied().collect();
            v.sort_unstable();
            v
        }
        fn tty_name(&self, _dev: u32) -> Option<String> {
            Some("ttys007".into())
        }
        fn cwd(&self, _pid: i32) -> Option<String> {
            None
        }
        fn app_image(&self, token: [u32; 8], _exe: &str) -> Option<AppImage> {
            (self.app == i32::try_from(token[5]).ok()).then(|| AppImage {
                kind: AppKind::AdHoc,
                cdhash: "ab".repeat(20),
            })
        }
        fn current(&self, _token: [u32; 8]) -> bool {
            !self.stale
        }
    }

    fn tok(pid: i32) -> Option<[u32; 8]> {
        let mut t = [0u32; 8];
        t[5] = u32::try_from(pid).unwrap();
        Some(t)
    }

    const TERM: &str = "/System/Applications/Utilities/Terminal.app/Contents/MacOS/Terminal";

    #[test]
    fn classes_follow_the_process_tree_and_doubt_is_strict() {
        let mut f = Fake::default();
        // Terminal → login (leader of session 11) → zsh → cortex, both fds on the terminal
        f.add(10, 1, TERM, Some(&[]), false, 10);
        f.add(11, 10, "/usr/bin/login", Some(&[]), true, 11);
        f.add(12, 11, "/bin/zsh", Some(&["HOME=/Users/x"]), true, 11);
        f.add(13, 12, "/usr/local/bin/cortex", Some(&[]), true, 11);
        f.rdev.insert((13, 0), 7);
        f.rdev.insert((13, 1), 7);
        let c = classify(&f, Some(13), tok(13), 501);
        assert_eq!((c.class.clone(), c.tty_io), (Class::Terminal, true));
        let t = c.term.unwrap();
        assert_eq!(t.tty, "ttys007");
        assert_eq!(t.chain, "login ← Terminal");
        assert_eq!(t.key.sid, 11);
        // stdout piped: still the terminal, but no human writing
        f.rdev.remove(&(13, 1));
        assert!(!classify(&f, Some(13), tok(13), 501).tty_io);
        // a claude program among the ancestors wins
        f.add(20, 12, "/Users/x/.local/bin/claude", Some(&[]), true, 11);
        f.add(21, 20, "/bin/bash", Some(&[]), true, 11);
        f.add(22, 21, "/usr/local/bin/cortex", Some(&[]), true, 11);
        assert_eq!(
            classify(&f, Some(22), tok(22), 501).class,
            Class::Agent("claude-code".into())
        );
        // … and, attached to the same terminal, it also wins for its neighbours (finding 1)
        assert_eq!(
            classify(&f, Some(13), tok(13), 501).class,
            Class::Agent("claude-code".into())
        );
        f.procs.remove(&20);
        f.procs.remove(&21);
        f.procs.remove(&22);
        // the agent variable of an ancestor
        f.add(
            30,
            12,
            "/opt/homebrew/bin/node",
            Some(&["CODEX_SANDBOX=seatbelt"]),
            true,
            11,
        );
        f.add(31, 30, "/usr/local/bin/cortex", Some(&[]), true, 11);
        assert_eq!(
            classify(&f, Some(31), tok(31), 501).class,
            Class::Agent("codex".into())
        );
        f.procs.remove(&30);
        f.procs.remove(&31);
        // an unreadable environment of the user's own ancestor: no person
        f.add(40, 12, "/bin/sh", None, true, 11);
        f.add(41, 40, "/usr/local/bin/cortex", Some(&[]), true, 11);
        assert_eq!(classify(&f, Some(41), tok(41), 501).class, Class::Unknown);
        f.procs.remove(&40);
        f.procs.remove(&41);
        // left the tab's process tree (double fork): no terminal
        f.add(42, 1, "/usr/local/bin/cortex", Some(&[]), true, 11);
        assert_eq!(classify(&f, Some(42), tok(42), 501).class, Class::Unknown);
        f.procs.remove(&42);
        // a session nobody hosts (tmux server, script): no terminal
        f.add(50, 1, "/opt/homebrew/bin/tmux", Some(&[]), false, 50);
        f.add(51, 50, "/bin/zsh", Some(&[]), true, 51);
        f.add(52, 51, "/usr/local/bin/cortex", Some(&[]), true, 51);
        let c = classify(&f, Some(52), tok(52), 501);
        assert_eq!(c.class, Class::Unknown);
        // a shell without a script (it reads stdin): unverified, named by its arguments
        f.add(60, 1, "/bin/bash", Some(&[]), false, 60);
        f.procs.get_mut(&60).unwrap().2 = Some(vec![]);
        f.add(61, 60, "/usr/local/bin/cortex", Some(&[]), false, 60);
        let c = classify(&f, Some(61), tok(61), 501);
        assert_eq!(c.class, Class::Unknown);
        assert!(
            c.script
                .as_deref()
                .is_some_and(|l| l.starts_with("unverified #") && l.contains("/bin/bash")),
            "{:?}",
            c.script
        );
        // the app is only the app when nothing agent-like is above it
        f.add(
            70,
            1,
            "/Applications/CORTEX.app/Contents/MacOS/cortex-app",
            Some(&[]),
            false,
            70,
        );
        f.app = Some(70);
        // the image is the app's, but without its key's proof it is not the app (D-109)
        let c = classify(&f, Some(70), tok(70), 501);
        assert_eq!(c.class, Class::Unknown);
        assert_eq!(c.app_image.map(|i| i.kind), Some(AppKind::AdHoc));
        assert_eq!(
            classify(&f, Some(70), None, 501).class,
            Class::Unknown,
            "no audit token, no app"
        );
        f.add(71, 10, "/Users/x/.local/bin/claude", Some(&[]), false, 71);
        f.add(
            72,
            71,
            "/Applications/CORTEX.app/Contents/MacOS/cortex-app",
            Some(&[]),
            false,
            71,
        );
        f.app = Some(72);
        assert_eq!(
            classify(&f, Some(72), tok(72), 501).class,
            Class::Agent("claude-code".into())
        );
        // a stale token (the process exec'd after it connected): nobody
        f.stale = true;
        assert_eq!(classify(&f, Some(13), tok(13), 501).class, Class::Unknown);
        f.stale = false;
        // a vanished peer: unknown
        assert_eq!(classify(&f, Some(999), tok(999), 501).class, Class::Unknown);
        assert_eq!(classify(&f, None, None, 501).class, Class::Unknown);
    }

    /// D-109: a build with a team id (release.sh, or `--standin-build` with STANDIN001) checks that
    /// team's requirement and has no ad-hoc path; a build without one is the unsigned build. D-113:
    /// the service reads the same rule as the app (`cortex_sys::team`).
    #[test]
    fn a_team_build_names_its_team() {
        assert_eq!(cortex_sys::team::ID, option_env!("CORTEX_TEAM_ID"));
        match cortex_sys::team::ID {
            Some(team) => {
                let r = app_requirement().unwrap();
                assert!(
                    r.contains(&format!("certificate leaf[subject.OU] = \"{team}\"")),
                    "{r}"
                );
                assert!(r.starts_with("anchor apple generic and identifier \"app.cortex.desktop\""));
                assert_eq!(crate::app_trust::build(), "team");
                println!("team build: {r}");
            }
            None => {
                assert!(app_requirement().is_none());
                assert_eq!(crate::app_trust::build(), "unsigned");
            }
        }
    }

    #[test]
    fn a_script_is_exactly_interpreter_flags_script() {
        let v = |a: &[&str]| a.iter().map(|x| (*x).to_string()).collect::<Vec<_>>();
        assert_eq!(
            script_arg("shell", &v(&["sh", "job.sh", "x"])).map(String::as_str),
            Some("job.sh")
        );
        assert_eq!(
            script_arg("shell", &v(&["bash", "-e", "job.sh"])).map(String::as_str),
            Some("job.sh")
        );
        assert_eq!(script_arg("shell", &v(&["sh", "-s", "job.sh"])), None);
        assert_eq!(
            script_arg("shell", &v(&["bash", "--rcfile", "job.sh", "-c", "x"])),
            None
        );
        assert_eq!(script_arg("shell", &v(&["sh", "-c", "job.sh"])), None);
        assert_eq!(script_arg("shell", &v(&["sh"])), None);
        assert_eq!(script_arg("python", &v(&["python3", "-", "job.py"])), None);
        assert_eq!(script_arg("python", &v(&["python3", "-m", "job"])), None);
        assert_eq!(
            script_arg("python", &v(&["python3", "-u", "job.py"])).map(String::as_str),
            Some("job.py")
        );
        // python's -s is harmless, a shell's is not
        assert_eq!(
            script_arg("python", &v(&["python3", "-s", "job.py"])).map(String::as_str),
            Some("job.py")
        );
        assert_eq!(
            script_arg("node", &v(&["node", "-r", "x.js", "job.js"])),
            None
        );
        assert_eq!(script_arg("node", &v(&["node", "-e", "x"])), None);
        assert_eq!(script_arg("perl", &v(&["perl", "-e", "x"])), None);
        assert_eq!(script_arg("env", &v(&["env", "bash", "job.sh"])), None);
        assert_eq!(
            interpreter("/Library/x/Python.app/Contents/MacOS/Python"),
            Some("python")
        );
        assert_eq!(
            taint_of(&v(&["ZDOTDIR=/tmp", "NODE_OPTIONS=-r x", "HOME=/u"])).len(),
            2
        );
        assert_eq!(
            taint_of(&v(&["HOME=/u", "PATH=/bin"])),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_terminal_is_the_person_only_with_a_live_grant() {
        let c = Callers::for_record(std::path::Path::new("/tmp/x/target/rec"));
        c.system();
        let me = i32::try_from(std::process::id()).unwrap();
        let start = sys::bsd(me).unwrap().start;
        let term = Terminal {
            key: TermKey {
                tdev: 7,
                sid: me,
                leader_start: start,
            },
            tty: "ttys007".into(),
            chain: "zsh".into(),
        };
        let facts = Caller {
            term: Some(term.clone()),
            ..Caller::of(Class::Terminal)
        };
        let now = 1_000_000;
        assert_eq!(c.resolve(&facts, false, now).class, Class::Terminal);
        let (id, code, new) = c.ask_terminal(&term, now).unwrap();
        assert!(new && id.starts_with("trm_") && code.len() == 4);
        assert_eq!(
            c.ask_terminal(&term, now).unwrap(),
            (id.clone(), code.clone(), false)
        );
        assert!(c.answer_terminal(&id, true, now));
        assert_eq!(c.resolve(&facts, false, now).class, Class::Human);
        // 12 hours later it is over
        assert_eq!(
            c.resolve(&facts, false, now + GRANT_MS + 1).class,
            Class::Terminal
        );
        // a session whose leader is gone (another start time) has no grant
        let other = Terminal {
            key: TermKey {
                leader_start: (start.0 + 1, 0),
                ..term.key
            },
            ..term.clone()
        };
        let (id2, _, _) = c.ask_terminal(&other, now).unwrap();
        assert!(c.answer_terminal(&id2, true, now));
        let f2 = Caller {
            term: Some(other),
            ..Caller::of(Class::Terminal)
        };
        assert_eq!(c.resolve(&f2, false, now).class, Class::Terminal);
        // "Not now": no new panel for that session for a while
        let quiet = Terminal {
            key: TermKey {
                tdev: 8,
                ..term.key
            },
            ..term
        };
        let (id3, _, _) = c.ask_terminal(&quiet, now).unwrap();
        assert!(c.answer_terminal(&id3, false, now));
        assert!(c.ask_terminal(&quiet, now + 1).is_none());
    }

    #[test]
    fn the_development_identity_counts_only_on_an_invented_record() {
        let facts = Caller {
            dev_app: true,
            ..Caller::of(Class::Unknown)
        };
        let invented = Callers::for_record(std::path::Path::new("/private/tmp/x/rec"));
        invented.system();
        assert_eq!(invented.resolve(&facts, false, 0).class, Class::App);
        let own = Callers::for_record(std::path::Path::new(
            "/Users/x/Library/Application Support/CORTEX",
        ));
        own.system();
        assert_eq!(own.resolve(&facts, false, 0).class, Class::Unknown);
    }

    #[test]
    fn decisions_are_cached_by_the_audit_token() {
        let me = i32::try_from(std::process::id()).unwrap();
        let mut t = [0u32; 8];
        t[5] = u32::try_from(me).unwrap();
        t[7] = 0xdead_beef;
        let first = Instant::now();
        let a = decide(&SystemProcs, Some(me), Some(t), 0);
        let took = first.elapsed();
        let again = Instant::now();
        for _ in 0..100 {
            assert_eq!(decide(&SystemProcs, Some(me), Some(t), 0), a);
        }
        assert!(again.elapsed() < took * 100 + Duration::from_millis(50));
        // another image of the same pid (another pid version) is decided anew
        let mut t2 = t;
        t2[7] = 0xbeef_dead;
        let _ = decide(&SystemProcs, Some(me), Some(t2), 0);
        assert!(cached() <= CACHE);
        assert_eq!(
            decide(&SystemProcs, Some(me), None, 0).class,
            Class::Unknown
        );
    }
}
