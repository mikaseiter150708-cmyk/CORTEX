//! Discovery, stage S0 (04 §2 "S0 – Discover", §13.1, §15.0, §17.3): find the sources that live in
//! a known place on this Mac and put them into `sources` as found — without reading any of them.
//!
//! Every place this module, the live watcher and the Downloads watcher may look at comes from one
//! description, [`Roots`]. Production derives it from the home folder; tests and the development
//! service pass an invented home (`CORTEX_DISCOVERY_HOME`), and then nothing outside it is named,
//! listed or opened.
//!
//! S0 looks at existence, file counts and sizes only (`read_dir` and `stat`); no file is opened.

use crate::error::Result;
use crate::ids::new_id;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Environment override: when set, every root is derived from this folder instead of the real home.
pub const HOME_ENV: &str = "CORTEX_DISCOVERY_HOME";

/// The local AI agents phase 3 can read (04 §15.0 rows 1–6): kind and place below the home folder.
pub const AGENT_PLACES: [(&str, &str); 6] = [
    ("claude_code", ".claude/projects"),
    ("codex_cli", ".codex"),
    ("gemini_cli", ".gemini/tmp"),
    ("antigravity", ".gemini/antigravity"),
    ("cursor", "Library/Application Support/Cursor/User"),
    ("windsurf", ".codeium/windsurf"),
];

/// At most this many folder entries are looked at per source in one scan (S0 has a time budget).
pub const MAX_ENTRIES: usize = 50_000;

/// Default speed for the time estimate until an import has been measured: entries per minute.
/// (04 gives no formula, only the example "~48k entries · 6 min".)
pub const DEFAULT_PER_MINUTE: f64 = 8_000.0;

/// One place of a source.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AgentRoot {
    /// `sources.kind`.
    pub kind: &'static str,
    /// The folder.
    pub path: PathBuf,
}

/// Every place on this Mac that discovery and the watchers may look at.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize)]
pub struct Roots {
    /// The home folder all places hang under, if there is one.
    pub base: Option<PathBuf>,
    /// The base is an invented home (`CORTEX_DISCOVERY_HOME`), not the person's.
    pub invented: bool,
    /// The agent folders (04 §15.0).
    pub agents: Vec<AgentRoot>,
    /// The Downloads folder (04 §14.3).
    pub downloads: Option<PathBuf>,
}

impl Roots {
    /// Nothing: discovery finds nothing and no watcher has a place to watch.
    #[must_use]
    pub fn none() -> Self {
        Self::default()
    }

    /// Every place derived from `home` and from nothing else.
    #[must_use]
    pub fn under(home: &Path) -> Self {
        Self {
            base: Some(home.to_path_buf()),
            invented: false,
            agents: AGENT_PLACES
                .iter()
                .map(|(kind, rel)| AgentRoot {
                    kind,
                    // Windows keeps Cursor's settings in the roaming profile (D-104)
                    path: if cfg!(windows) && *kind == "cursor" {
                        home.join("AppData/Roaming/Cursor/User")
                    } else {
                        home.join(rel)
                    },
                })
                .collect(),
            downloads: Some(home.join("Downloads")),
        }
    }

    /// The places of this process (see [`Roots::from_lookup`]).
    #[must_use]
    pub fn from_env() -> Self {
        Self::from_lookup(&|k| std::env::var_os(k))
    }

    /// The places for a given environment:
    ///
    /// 1. `CORTEX_DISCOVERY_HOME` set: everything under it and **no other variable is read**.
    /// 2. A development service (`CORTEX_DEV=1`) without it: never the real home. Only an explicit
    ///    `CORTEX_CLAUDE_ROOT` is used; everything else is absent.
    /// 3. Otherwise the person's home, with the documented overrides of the tools themselves
    ///    (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`, 04 §15.1–15.2) and `CORTEX_CLAUDE_ROOT`.
    #[must_use]
    pub fn from_lookup(get: &dyn Fn(&str) -> Option<OsString>) -> Self {
        let set = |k: &str| get(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        if let Some(home) = set(HOME_ENV) {
            let mut r = Self::under(&home);
            r.invented = true;
            return r;
        }
        let claude = set("CORTEX_CLAUDE_ROOT");
        if get("CORTEX_DEV").is_some_and(|v| v == "1") {
            return Self {
                agents: claude
                    .map(|path| AgentRoot {
                        kind: "claude_code",
                        path,
                    })
                    .into_iter()
                    .collect(),
                ..Self::none()
            };
        }
        // Windows: the person's folder is USERPROFILE (HOME is seldom set there, D-104)
        let home = if cfg!(windows) {
            set("USERPROFILE").or_else(|| set("HOME"))
        } else {
            set("HOME")
        };
        let Some(home) = home else {
            return Self::none();
        };
        let mut r = Self::under(&home);
        let claude = claude.or_else(|| set("CLAUDE_CONFIG_DIR").map(|d| d.join("projects")));
        for (kind, path) in [("claude_code", claude), ("codex_cli", set("CODEX_HOME"))] {
            if let (Some(path), Some(a)) = (path, r.agents.iter_mut().find(|a| a.kind == kind)) {
                a.path = path;
            }
        }
        r
    }

    /// The folder of one agent kind.
    #[must_use]
    pub fn agent(&self, kind: &str) -> Option<&Path> {
        self.agents
            .iter()
            .find(|a| a.kind == kind)
            .map(|a| a.path.as_path())
    }

    /// Every path in this description.
    #[must_use]
    pub fn paths(&self) -> Vec<&Path> {
        self.agents
            .iter()
            .map(|a| a.path.as_path())
            .chain(self.downloads.as_deref())
            .collect()
    }

    /// Does `path` lie in one of the described places? Discovery and the Downloads watcher refuse
    /// to look at anything else.
    #[must_use]
    pub fn allows(&self, path: &Path) -> bool {
        self.paths().iter().any(|root| path.starts_with(root))
    }

    /// True when every path lies under `base` (the proof for an invented home).
    #[must_use]
    pub fn all_under(&self, base: &Path) -> bool {
        self.paths().iter().all(|p| p.starts_with(base))
    }
}

/// What S0 may say about a source before anything is read (04 §S0, §17.3).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, Default)]
pub struct Estimate {
    /// Files the importer would read.
    pub files: u64,
    /// Their size in bytes.
    pub bytes: u64,
    /// What a file is called in the hub line (`sessions`, `files`, `databases`).
    pub unit: String,
    /// Estimated entries; `None` when no factor is known for the kind yet.
    pub records: Option<u64>,
    /// Estimated import time in seconds; `None` without `records`.
    pub seconds: Option<u64>,
    /// The scan stopped at [`MAX_ENTRIES`]: the numbers are a lower bound.
    pub capped: bool,
    /// The hub line: "1,140 sessions · ~48k entries · 6 min".
    pub label: String,
}

/// A source S0 found.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Candidate {
    /// `sources.kind`.
    pub kind: &'static str,
    /// Where it lives.
    pub path: PathBuf,
    /// Counts and estimate.
    pub estimate: Estimate,
}

/// Unit word of a kind.
#[must_use]
pub fn unit_of(kind: &str) -> &'static str {
    match kind {
        "claude_code" | "codex_cli" | "gemini_cli" => "sessions",
        "cursor" => "databases",
        _ => "files",
    }
}

fn ext_is(name: &str, ext: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case(ext))
}

/// Would the importer of `kind` read the file `rel` (path below the source folder, `/`-separated)?
/// Mirrors the file choice of the parsers; by name only.
#[must_use]
pub fn is_source_file(kind: &str, rel: &str) -> bool {
    let parts: Vec<&str> = rel.split('/').collect();
    let name = parts.last().copied().unwrap_or_default();
    match kind {
        "claude_code" => ext_is(name, "jsonl") && !parts.contains(&"tool-results"),
        "codex_cli" => {
            name.starts_with("rollout-") && (ext_is(name, "jsonl") || ext_is(name, "json"))
        }
        "gemini_cli" => {
            ext_is(name, "json")
                && (name == "logs.json"
                    || name.starts_with("checkpoint")
                    || parts.len() >= 2 && parts[parts.len() - 2] == "chats")
        }
        "antigravity" => {
            (parts.first() == Some(&"brain") && ext_is(name, "md"))
                || (parts.first() == Some(&"conversations") && ext_is(name, "pb"))
        }
        "cursor" => name == "state.vscdb",
        "windsurf" => {
            rel == "global_rules.md"
                || (parts.first() == Some(&"memories") && ext_is(name, "md"))
                || (parts.first() == Some(&"cascade") && ext_is(name, "pb"))
        }
        _ => false,
    }
}

/// Count the files of a source and their bytes with `read_dir` and `stat` only. Symbolic links are
/// never followed; nothing is opened. Returns `(files, bytes, capped)`.
#[must_use]
pub fn count_files(kind: &str, root: &Path) -> (u64, u64, bool) {
    let (mut files, mut bytes, mut seen) = (0u64, 0u64, 0usize);
    let mut stack = vec![(root.to_path_buf(), 0u8)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            seen += 1;
            if seen > MAX_ENTRIES {
                return (files, bytes, true);
            }
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            let p = e.path();
            if ft.is_dir() {
                if depth < 8 && e.file_name() != "tool-results" {
                    stack.push((p, depth + 1));
                }
            } else if ft.is_file() {
                let rel = p
                    .strip_prefix(root)
                    .map(|r| r.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default();
                if is_source_file(kind, &rel) {
                    files += 1;
                    bytes += e.metadata().map_or(0, |m| m.len());
                }
            }
        }
    }
    (files, bytes, false)
}

/// Factors of 04 §17.3: entries per byte for the kinds the table names.
#[must_use]
pub fn default_factor(kind: &str) -> Option<f64> {
    match kind {
        "claude_code" => Some(42.0 / 100_000.0),
        "codex_cli" => Some(30.0 / 100_000.0),
        "chatgpt_export" | "claude_export" => Some(1.0 / 1_600.0),
        _ => None,
    }
}

/// What the estimates are computed with: `settings['estimate_factors']`, kept up to date after
/// every import (04 §17.3 last line).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Factors {
    per_byte: std::collections::BTreeMap<String, f64>,
    per_minute: Option<f64>,
}

impl Factors {
    /// Load the learned factors.
    pub fn load(conn: &Connection) -> Result<Self> {
        let v = crate::db::get_setting(conn, "estimate_factors")?.unwrap_or(Value::Null);
        let mut f = Self {
            per_minute: v
                .get("per_minute")
                .and_then(Value::as_f64)
                .filter(|r| *r > 0.0),
            ..Self::default()
        };
        if let Some(m) = v.get("per_byte").and_then(Value::as_object) {
            for (k, x) in m {
                if let Some(x) = x.as_f64().filter(|x| *x > 0.0) {
                    f.per_byte.insert(k.clone(), x);
                }
            }
        }
        Ok(f)
    }

    /// Entries per byte for a kind: learned, else the table of 04 §17.3, else unknown.
    #[must_use]
    pub fn per_byte(&self, kind: &str) -> Option<f64> {
        self.per_byte
            .get(kind)
            .copied()
            .or_else(|| default_factor(kind))
    }

    /// Entries per minute: measured, else [`DEFAULT_PER_MINUTE`].
    #[must_use]
    pub fn per_minute(&self) -> f64 {
        self.per_minute.unwrap_or(DEFAULT_PER_MINUTE)
    }

    /// Fold the real result of an import into the factors (moving average: the mean of the factor
    /// so far and the one just seen) and store them.
    pub fn learn(
        conn: &Connection,
        kind: &str,
        bytes: u64,
        records: u64,
        millis: i64,
        now: i64,
    ) -> Result<()> {
        let mut f = Self::load(conn)?;
        #[allow(clippy::cast_precision_loss, reason = "estimates, far below 2^52")]
        let (b, r, ms) = (bytes as f64, records as f64, millis as f64);
        if bytes > 0 && records > 0 {
            let seen = r / b;
            let next = f
                .per_byte(kind)
                .map_or(seen, |old| f64::midpoint(old, seen));
            f.per_byte.insert(kind.to_string(), next);
        }
        // a measurement under a second says nothing about speed
        if records > 0 && millis >= 1_000 {
            let seen = r / (ms / 60_000.0);
            f.per_minute = Some(f.per_minute.map_or(seen, |old| f64::midpoint(old, seen)));
        }
        crate::db::set_setting(
            conn,
            "estimate_factors",
            &json!({"per_byte": f.per_byte, "per_minute": f.per_minute}),
            now,
        )
    }
}

/// `1140` → `1,140`.
#[must_use]
pub fn grouped(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `48213` → `~48k entries`, `420` → `~420 entries`.
#[must_use]
pub fn about_entries(n: u64) -> String {
    if n >= 1_000_000 {
        format!("~{}.{}M entries", n / 1_000_000, (n % 1_000_000) / 100_000)
    } else if n >= 1_000 {
        format!("~{}k entries", (n + 500) / 1_000)
    } else if n == 1 {
        "~1 entry".into()
    } else {
        format!("~{n} entries")
    }
}

/// Seconds as the hub says it: `under a minute`, `6 min`, `2 h`.
#[must_use]
pub fn about_time(seconds: u64) -> String {
    if seconds < 60 {
        "under a minute".into()
    } else if seconds < 5_400 {
        format!("{} min", (seconds + 30) / 60)
    } else {
        format!("{} h", (seconds + 1_800) / 3_600)
    }
}

/// The estimate of a source from its counts (04 §S0: files and bytes by `stat`, entries by factor).
#[must_use]
pub fn estimate(kind: &str, files: u64, bytes: u64, capped: bool, f: &Factors) -> Estimate {
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "an estimate: non-negative and far below 2^52"
    )]
    let records = f
        .per_byte(kind)
        .map(|per| (bytes as f64 * per).round() as u64);
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "an estimate: non-negative and far below 2^52"
    )]
    let seconds = records.map(|r| (r as f64 / f.per_minute() * 60.0).ceil() as u64);
    let unit = unit_of(kind);
    let one = if files == 1 {
        unit.trim_end_matches('s')
    } else {
        unit
    };
    let mut label = format!("{} {one}", grouped(files));
    if let (Some(r), Some(s)) = (records, seconds) {
        label = format!("{label} · {} · {}", about_entries(r), about_time(s));
    }
    Estimate {
        files,
        bytes,
        unit: unit.to_string(),
        records,
        seconds,
        capped,
        label,
    }
}

/// What S0 finds in `roots` right now: one candidate per agent folder that exists. Nothing is
/// written and no file is opened.
#[must_use]
pub fn candidates(roots: &Roots, factors: &Factors) -> Vec<Candidate> {
    roots
        .agents
        .iter()
        .filter(|a| roots.allows(&a.path) && a.path.is_dir())
        .map(|a| {
            let (files, bytes, capped) = count_files(a.kind, &a.path);
            Candidate {
                kind: a.kind,
                path: a.path.clone(),
                estimate: estimate(a.kind, files, bytes, capped, factors),
            }
        })
        .collect()
}

/// What one scan changed.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct ScanReport {
    /// Sources seen for the first time (now `discovered`).
    pub found: Vec<String>,
    /// Known sources whose scan time and estimate were refreshed.
    pub updated: Vec<String>,
    /// Known sources whose folder is gone (now `missing`).
    pub missing: Vec<String>,
    /// Sources whose folder is back.
    pub back: Vec<String>,
}

/// S0: write what [`candidates`] finds into `sources`. A new place becomes a row with status
/// `found` (the hub's "discovered"); a known one (same kind and path) only gets `last_scan_at` and a
/// fresh estimate. Agent sources whose folder disappeared become `missing`, and come back when the
/// folder does. Never imports anything. Must run in a write transaction.
pub fn scan(conn: &Connection, roots: &Roots, now: i64) -> Result<ScanReport> {
    let factors = Factors::load(conn)?;
    let mut report = ScanReport::default();
    let found = candidates(roots, &factors);
    for c in &found {
        let place = c.path.to_string_lossy();
        let est = serde_json::to_value(&c.estimate)?;
        let known: Option<(String, String)> = conn
            .query_row(
                "SELECT id, status FROM sources WHERE kind = ?1 AND path_or_url = ?2",
                params![c.kind, place],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((id, status)) = known {
            conn.execute(
                "UPDATE sources SET last_scan_at = ?2, settings = json_set(settings, '$.estimate', json(?3)) WHERE id = ?1",
                params![id, now, est.to_string()],
            )?;
            if status == "missing" {
                crate::hub::path_is_back(conn, &id)?;
                report.back.push(id);
            } else {
                report.updated.push(id);
            }
            continue;
        }
        let label: String = conn
            .query_row(
                "SELECT label FROM source_kinds WHERE kind = ?1",
                [c.kind],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or_else(|| c.kind.to_string());
        let id = new_id("src");
        conn.execute(
            "INSERT INTO sources(id, kind, label, path_or_url, status, settings, discovered_at, last_scan_at, created_at)
             VALUES (?1, ?2, ?3, ?4, 'found', ?5, ?6, ?6, ?6)",
            params![id, c.kind, label, place, json!({"estimate": est}).to_string(), now],
        )?;
        report.found.push(id);
    }
    // agent sources whose folder is no longer there
    let known: Vec<(String, String, String)> = {
        let mut st = conn.prepare(
            "SELECT id, kind, path_or_url FROM sources
              WHERE path_or_url IS NOT NULL AND status NOT IN ('missing','removed')",
        )?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    for (id, kind, path) in known {
        let p = Path::new(&path);
        let ours = roots.agent(&kind).is_some_and(|root| root == p);
        if ours && !p.exists() {
            conn.execute(
                "UPDATE sources SET status = 'missing', last_scan_at = ?2 WHERE id = ?1",
                params![id, now],
            )?;
            report.missing.push(id);
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<OsString> {
        move |k| {
            pairs
                .iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| OsString::from(v))
        }
    }

    #[test]
    fn invented_home_wins_over_every_other_variable() {
        let r = Roots::from_lookup(&env(&[
            (HOME_ENV, "/invented/home"),
            ("HOME", "/Users/real"),
            ("CLAUDE_CONFIG_DIR", "/Users/real/.claude"),
            ("CODEX_HOME", "/Users/real/.codex"),
            ("CORTEX_CLAUDE_ROOT", "/Users/real/elsewhere"),
        ]));
        assert!(r.invented);
        assert_eq!(r.agents.len(), AGENT_PLACES.len());
        assert!(r.all_under(Path::new("/invented/home")));
        assert!(r.paths().iter().all(|p| !p.starts_with("/Users/real")));
        assert_eq!(
            r.downloads.as_deref(),
            Some(Path::new("/invented/home/Downloads"))
        );
        assert!(r.allows(Path::new("/invented/home/.codex/sessions/x")));
        assert!(!r.allows(Path::new("/Users/real/.codex")));
        assert!(!r.allows(Path::new("/invented/home/Documents")));
    }

    #[test]
    fn development_service_never_gets_the_real_home() {
        let r = Roots::from_lookup(&env(&[("CORTEX_DEV", "1"), ("HOME", "/Users/real")]));
        assert_eq!(r, Roots::none());
        assert_eq!(r.paths().len(), 0);
        let r = Roots::from_lookup(&env(&[
            ("CORTEX_DEV", "1"),
            ("HOME", "/Users/real"),
            ("CORTEX_CLAUDE_ROOT", "/repo/.dev-home/claude-projects"),
        ]));
        assert_eq!(
            r.paths(),
            vec![Path::new("/repo/.dev-home/claude-projects")]
        );
        assert!(r.downloads.is_none());
    }

    #[test]
    fn real_home_with_the_tools_own_overrides() {
        let r = Roots::from_lookup(&env(&[("HOME", "/Users/lena")]));
        assert!(!r.invented);
        assert_eq!(
            r.agent("claude_code"),
            Some(Path::new("/Users/lena/.claude/projects"))
        );
        let cursor = if cfg!(windows) {
            "/Users/lena/AppData/Roaming/Cursor/User"
        } else {
            "/Users/lena/Library/Application Support/Cursor/User"
        };
        assert_eq!(r.agent("cursor"), Some(Path::new(cursor)));
        let r = Roots::from_lookup(&env(&[
            ("HOME", "/Users/lena"),
            ("CLAUDE_CONFIG_DIR", "/Users/lena/cc"),
            ("CODEX_HOME", "/Users/lena/cx"),
        ]));
        assert_eq!(
            r.agent("claude_code"),
            Some(Path::new("/Users/lena/cc/projects"))
        );
        assert_eq!(r.agent("codex_cli"), Some(Path::new("/Users/lena/cx")));
        assert_eq!(Roots::from_lookup(&env(&[])), Roots::none());
    }

    #[test]
    fn the_hub_line_of_the_spec() {
        // 04 §13.1: "1,140 sessions · ~48k entries · 6 min" — 48,000 entries are 114.3 MB of JSONL
        // at 42 per 100 KB
        let e = estimate(
            "claude_code",
            1_140,
            114_285_714,
            false,
            &Factors::default(),
        );
        assert_eq!(e.records, Some(48_000));
        assert_eq!(e.seconds, Some(360));
        assert_eq!(e.label, "1,140 sessions · ~48k entries · 6 min");
        let e = estimate("cursor", 1, 4_096, false, &Factors::default());
        assert_eq!((e.records, e.label.as_str()), (None, "1 database"));
        assert_eq!(about_entries(420), "~420 entries");
        assert_eq!(about_entries(1), "~1 entry");
        assert_eq!(about_entries(2_340_000), "~2.3M entries");
        assert_eq!(about_time(12), "under a minute");
        assert_eq!(about_time(7_200), "2 h");
    }

    #[test]
    fn file_choice_follows_the_parsers() {
        assert!(is_source_file(
            "claude_code",
            "-Users-lena-code-atlas/s1.jsonl"
        ));
        assert!(is_source_file(
            "claude_code",
            "p/s3/subagents/agent-1.jsonl"
        ));
        assert!(!is_source_file(
            "claude_code",
            "p/s3/tool-results/big.jsonl"
        ));
        assert!(!is_source_file("claude_code", "p/memory/MEMORY.md"));
        assert!(is_source_file(
            "codex_cli",
            "sessions/2026/03/03/rollout-2026-03-03T10-00-00-x.jsonl"
        ));
        assert!(!is_source_file("codex_cli", "auth.json"));
        assert!(!is_source_file("codex_cli", "history.jsonl"));
        assert!(is_source_file("gemini_cli", "abc/chats/session-1.json"));
        assert!(is_source_file("gemini_cli", "abc/logs.json"));
        assert!(!is_source_file("gemini_cli", "abc/settings.json"));
        assert!(is_source_file("antigravity", "brain/u/plan.md"));
        assert!(is_source_file("antigravity", "conversations/u.pb"));
        assert!(is_source_file("cursor", "workspaceStorage/h/state.vscdb"));
        assert!(!is_source_file(
            "cursor",
            "workspaceStorage/h/state.vscdb-wal"
        ));
        assert!(is_source_file("windsurf", "memories/global_rules.md"));
        assert!(!is_source_file("windsurf", "installation_id"));
    }
}
