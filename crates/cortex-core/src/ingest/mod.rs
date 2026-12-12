//! The shared ingestion pipeline S3–S9 (04 §2): normalize, dedupe and re-export detection,
//! authorship, rule-based kind, redaction, record write and ledger entry — one transaction per
//! batch. Parsers only produce [`NormConversation`] / [`NormMessage`]; they never write.

pub(crate) mod ai_cli_common;
pub mod chunk;
pub mod claude_code;
pub mod csv;
pub mod demo;
pub mod docx;
pub(crate) mod export_common;
pub mod image;
pub mod markdown;
pub mod obsidian;
pub mod pdf;
pub mod preclass;
pub mod registry;
pub mod run;
pub mod text;
pub mod versions;
pub mod web;

// The comparison tools of 02 §1 (phase 8, D-079).
pub mod capacities;
pub mod day_one;
pub mod heptabase;
pub mod kindle;
pub mod logseq;
pub mod mem;
pub mod mymind;
pub mod notion;
pub mod pocket;
pub mod readwise;
pub mod reflect;
pub mod roam;
pub mod tana;
pub mod things;
pub mod todoist;
pub mod tools_common;

// Phase 3 importers of the AI coding tools that keep their sessions on disk (04 §15.2–15.6).
pub mod antigravity;
pub mod codex_cli;
pub mod cursor;
pub mod gemini_cli;
pub mod windsurf;

// Export archives of the chat products (04 §15.7–§15.9).
pub mod chatgpt_export;
pub mod claude_export;
pub mod gemini_takeout;

use crate::db::Cached;
use crate::error::Result;
use crate::ids::new_id;
use crate::ledger::Ledger;
use crate::record::{self, NewRecord};
use crate::redact;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashSet;

/// Machine output is capped at 2,000 characters, everything else at 60,000 (04 §S3).
pub const MACHINE_MAX_CHARS: usize = 2_000;
/// See [`MACHINE_MAX_CHARS`].
pub const MAX_CHARS: usize = 60_000;
const DAY_1990_MS: i64 = 631_152_000_000;

/// A conversation as a parser sees it.
#[derive(Debug, Clone, Default)]
pub struct NormConversation {
    /// Stable id of the source (`sessionId`).
    pub external_id: String,
    /// Explicit title from the source (overrides an empty or derived title).
    pub title: Option<String>,
    /// Fallback title (first user message), used only when none exists yet.
    pub derived_title: Option<String>,
    /// Working directory / project path.
    pub project_path: Option<String>,
    /// Model name.
    pub model: Option<String>,
    /// `conversations.meta`
    pub meta: serde_json::Value,
}

/// A message as a parser sees it.
#[derive(Debug, Clone, Default)]
pub struct NormMessage {
    /// Message id of the source.
    pub external_id: String,
    /// Part index when one source message yields several records.
    pub part: u16,
    /// `user` | `assistant` | `machine` | `other`.
    pub speaker: String,
    /// `human` | `machine` | `quoted`.
    pub author: String,
    /// Model, tool or person.
    pub display_name: Option<String>,
    /// Time according to the source, ms.
    pub claimed_at_ms: Option<i64>,
    /// Raw text.
    pub text: String,
    /// Kind from the parser (`error`, `log`, `fact`).
    pub kind_hint: Option<String>,
    /// Reaction known from the source: (value, confidence, by).
    pub reaction_hint: Option<(String, f64, String)>,
    /// A reaction to the latest earlier assistant record of the conversation (live: arrives later).
    pub reacts_to_previous: Option<(String, f64)>,
    /// `records.meta`
    pub meta: serde_json::Value,
    /// Source file is a document/note (pre-class `file`).
    pub is_file: bool,
    /// Appended to the dedupe key (Markdown: hash of the section text, 04 §6.1).
    pub dedupe_extra: Option<String>,
}

/// One conversation (or one document) with its messages, as a parser hands it to the pipeline
/// (04 §1.2: a parser never writes to the database, it only produces the intermediate model).
#[derive(Debug, Clone, Default)]
pub struct Parsed {
    /// The conversation, document or note.
    pub conv: NormConversation,
    /// Its messages or sections, in source order.
    pub messages: Vec<NormMessage>,
}

/// What a parser may look at to recognise a candidate without reading it whole (04 §1.2 `Sniff`).
/// Recognition is always by content, never by file name alone.
#[derive(Debug, Clone, Default)]
pub struct Sniff {
    /// Full path of the file or folder.
    pub path: std::path::PathBuf,
    /// File or folder name.
    pub name: String,
    /// Size in bytes (0 for folders).
    pub size: u64,
    /// The first 64 KiB of a file (empty for folders).
    pub head: Vec<u8>,
    /// For a ZIP: entry names with sizes, without unpacking.
    pub zip_entries: Vec<(String, u64)>,
    /// For a folder: the first 500 entries, relative paths, down to depth 3.
    pub dir_entries: Vec<String>,
}

impl Sniff {
    /// Look at a file or folder: name, size, the first 64 KiB, ZIP entries (names and sizes, nothing is
    /// unpacked), or the first 500 folder entries down to depth 3.
    pub fn of(path: &std::path::Path) -> std::io::Result<Sniff> {
        use std::io::Read as _;
        let md = std::fs::metadata(path)?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut s = Sniff {
            path: path.to_path_buf(),
            name,
            ..Sniff::default()
        };
        if md.is_dir() {
            let mut stack = vec![(path.to_path_buf(), 0_u8)];
            while let Some((dir, depth)) = stack.pop() {
                let mut entries: Vec<_> = std::fs::read_dir(&dir)?
                    .filter_map(std::result::Result::ok)
                    .collect();
                entries.sort_by_key(std::fs::DirEntry::file_name);
                for e in entries {
                    if s.dir_entries.len() >= 500 {
                        return Ok(s);
                    }
                    let p = e.path();
                    if let Ok(rel) = p.strip_prefix(path) {
                        // `/` between parts on every system (Windows paths use `\`, D-104)
                        s.dir_entries.push(cortex_sys::slash(rel));
                    }
                    if depth < 2 && p.is_dir() {
                        stack.push((p, depth + 1));
                    }
                }
            }
            return Ok(s);
        }
        s.size = md.len();
        let mut f = std::fs::File::open(path)?;
        let mut head = vec![0_u8; 64 * 1024];
        let mut got = 0;
        while got < head.len() {
            let n = f.read(&mut head[got..])?;
            if n == 0 {
                break;
            }
            got += n;
        }
        head.truncate(got);
        s.head = head;
        if s.head.starts_with(b"PK\x03\x04") {
            if let Ok(mut z) = zip::ZipArchive::new(std::fs::File::open(path)?) {
                for i in 0..z.len() {
                    if let Ok(e) = z.by_index_raw(i) {
                        if let Ok(name) = e.name() {
                            s.zip_entries.push((name.into_owned(), e.size()));
                        }
                    }
                }
            }
        }
        Ok(s)
    }
}

/// How the batch was captured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capture {
    /// Watched while it happened (Record Live).
    Live,
    /// Backlog or export.
    Import,
}

/// Counters of one batch (`sources.stats`).
#[derive(Debug, Clone, Default, serde::Serialize, PartialEq, Eq)]
pub struct Stats {
    /// New records.
    pub new: u64,
    /// Exact duplicates.
    pub duplicates: u64,
    /// New versions (amend).
    pub versions: u64,
    /// Same text from another export (alias only).
    pub aliases: u64,
    /// Records with replaced secrets.
    pub redacted: u64,
    /// Empty messages dropped.
    pub empty: u64,
    /// Messages kept out by an exclusion rule (04 §S4): never stored, never sealed.
    pub excluded: u64,
    /// New record ids.
    #[serde(skip)]
    pub ids: Vec<String>,
}

impl Stats {
    /// Add another batch's counters.
    pub fn add(&mut self, o: &Stats) {
        self.new += o.new;
        self.duplicates += o.duplicates;
        self.versions += o.versions;
        self.aliases += o.aliases;
        self.redacted += o.redacted;
        self.empty += o.empty;
        self.excluded += o.excluded;
    }
}

/// S3: text normalization of 04 §S3 steps 1–4. Returns `None` for an empty message.
#[must_use]
pub fn normalize_text(raw: &str, speaker: &str) -> Option<(String, bool)> {
    let t = cortex_verify::hash::normalize(raw).replace('\0', "");
    let t = t.trim().to_string();
    let t = strip_binary(&t);
    if t.trim().is_empty() {
        return None;
    }
    let cap = if speaker == "machine" {
        MACHINE_MAX_CHARS
    } else {
        MAX_CHARS
    };
    let n = t.chars().count();
    if n > cap {
        let kept: String = t.chars().take(cap).collect();
        return Some((
            format!(
                "{kept}\n\u{2026} [cut, {} characters in the original]",
                n - cap
            ),
            true,
        ));
    }
    Some((t, false))
}

fn strip_binary(t: &str) -> String {
    static DATA: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"data:([a-zA-Z0-9.+/\-]+);base64,([A-Za-z0-9+/=]{256,})").ok()
    });
    let Some(re) = DATA.as_ref() else {
        return t.to_string();
    };
    re.replace_all(t, |c: &regex::Captures<'_>| {
        let kb = c.get(2).map_or(0, |m| m.as_str().len() * 3 / 4 / 1024);
        format!(
            "[binary data: {}, {kb} KB]",
            c.get(1).map_or("", |m| m.as_str())
        )
    })
    .into_owned()
}

/// Project name from a working directory (04 §15.1): the nearest folder with `.git`, else the
/// folder itself; home → `Home`, `/tmp` → `Scratch`.
#[must_use]
pub fn project_name(cwd: &str) -> String {
    let p = std::path::Path::new(cwd);
    if cwd.starts_with("/tmp") || cwd.starts_with("/private/tmp") {
        return "Scratch".into();
    }
    if let Some(home) = cortex_sys::user_home() {
        if p == home {
            return "Home".into();
        }
    }
    let mut cur = Some(p);
    while let Some(c) = cur {
        if c.join(".git").exists() {
            return c
                .file_name()
                .map_or_else(|| cwd.to_string(), |n| n.to_string_lossy().into_owned());
        }
        cur = c.parent();
    }
    p.file_name()
        .map_or_else(|| cwd.to_string(), |n| n.to_string_lossy().into_owned())
}

fn ensure_project(tx: &Connection, path: &str, now: i64) -> Result<String> {
    if let Some(id) = tx
        .query_row("SELECT id FROM projects WHERE path = ?1", [path], |r| {
            r.get(0)
        })
        .optional()?
    {
        return Ok(id);
    }
    let name = project_name(path);
    let mut slug: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    if tx
        .query_row(
            "SELECT 1 FROM projects WHERE slug = ?1",
            [&slug],
            |_| Ok(()),
        )
        .optional()?
        .is_some()
    {
        slug = format!("{slug}-{}", &new_id("x")[24..]).to_lowercase();
    }
    let id = new_id("prj");
    tx.execute(
        "INSERT INTO projects(id, name, slug, path, first_active, last_active, created_by, created_at) VALUES (?1,?2,?3,?4,?5,?5,'import',?5)",
        params![id, name, slug, path, now],
    )?;
    Ok(id)
}

/// Find or create the conversation; returns its id.
/// Replace secrets in every string of a JSON value (conversation metadata is stored unsealed).
fn redact_json(v: &mut serde_json::Value, allow: &HashSet<[u8; 32]>) {
    match v {
        serde_json::Value::String(s) => {
            let r = redact::redact(s, allow);
            if !r.findings.is_empty() {
                *s = r.text;
            }
        }
        serde_json::Value::Array(a) => a.iter_mut().for_each(|x| redact_json(x, allow)),
        serde_json::Value::Object(o) => o.values_mut().for_each(|x| redact_json(x, allow)),
        _ => {}
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "one call per batch with its source context"
)]
fn ensure_conversation(
    tx: &Connection,
    source_id: &str,
    family: &str,
    c: &NormConversation,
    first_at: i64,
    last_at: i64,
    now: i64,
    allow: &HashSet<[u8; 32]>,
) -> Result<String> {
    // titles and metadata are not sealed text, but they are stored and shown: secrets are replaced here
    // for every source (04 §9: nothing derived is stored before redaction)
    let clean = |t: &Option<String>| t.as_ref().map(|t| redact::redact(t, allow).text);
    let (c_title, c_derived) = (clean(&c.title), clean(&c.derived_title));
    let mut c_meta = c.meta.clone();
    redact_json(&mut c_meta, allow);
    let key = format!("{family}:{}", c.external_id);
    let project = match &c.project_path {
        Some(p) => Some(ensure_project(tx, p, now)?),
        None => None,
    };
    let tz_min = {
        let tz = jiff::tz::TimeZone::system();
        jiff::Timestamp::from_millisecond(first_at)
            .map_or(0, |t| i64::from(tz.to_offset(t).seconds()) / 60)
    };
    let existing: Option<(String, Option<String>, i64)> = tx
        .query_row(
            "SELECT id, title, coalesce(ended_at, 0) FROM conversations WHERE conv_key = ?1",
            [&key],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    if let Some((id, title, ended)) = existing {
        tx.execute(
            "UPDATE conversations SET started_at = min(started_at, ?2), ended_at = max(ended_at, ?3),
               project_id = coalesce(project_id, ?4), model = coalesce(?5, model) WHERE id = ?1",
            params![id, first_at, last_at, project, c.model],
        )?;
        // the newest state names the conversation (04 §6.4): an older export imported later does not
        // put its old title back
        let newest = last_at >= ended;
        let new_title = c_title
            .clone()
            .filter(|_| newest || title.is_none())
            .or_else(|| {
                if title.is_none() {
                    c_derived.clone()
                } else {
                    None
                }
            });
        if let Some(t) = new_title {
            tx.execute(
                "UPDATE conversations SET title = ?2 WHERE id = ?1",
                params![id, t],
            )?;
        }
        return Ok(id);
    }
    let id = new_id("conv");
    tx.execute(
        "INSERT INTO conversations(id, source_id, external_id, conv_key, title, started_at, started_tz_min, ended_at, project_id, model, meta)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
        params![id, source_id, c.external_id, key, c_title.or(c_derived), first_at, tz_min, last_at, project, c.model, c_meta.to_string()],
    )?;
    Ok(id)
}

fn allowlist(tx: &Connection) -> Result<HashSet<[u8; 32]>> {
    let mut st = tx.prepare("SELECT value_sha256 FROM redaction_allowlist")?;
    let rows = st.query_map([], |r| r.get::<_, Vec<u8>>(0))?;
    Ok(rows
        .filter_map(|r| r.ok().and_then(|v| v.try_into().ok()))
        .collect())
}

/// Dedupe decision of 04 §6.3.
enum Decision {
    Duplicate,
    Alias(String),
    NewVersion(String, u64, i64),
    New,
}

#[allow(
    clippy::too_many_arguments,
    reason = "the decision tree of 04 §6.3 needs all of them"
)]
fn decide(
    tx: &Connection,
    conv: &str,
    this_batch: &HashSet<String>,
    hash: &[u8; 32],
    ext: &str,
    fp: &[u8; 16],
    speaker: &str,
    claimed: Option<i64>,
    reading_family: bool,
) -> Result<Decision> {
    if record::exists(tx, hash)?.is_some() {
        return Ok(Decision::Duplicate);
    }
    let same_id: Option<(String, Vec<u8>, i64, i64)> = tx
        .query_row(
            "SELECT id, text_fp, coalesce(ledger_seq, 0), version_no FROM records
              WHERE conversation_id = ?1 AND external_id = ?2 AND is_current = 1",
            params![conv, ext],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    if let Some((id, old_fp, seq, no)) = same_id {
        if old_fp == fp {
            return Ok(Decision::Alias(id));
        }
        return Ok(Decision::NewVersion(
            id,
            u64::try_from(seq).unwrap_or(0),
            no,
        ));
    }
    if reading_family {
        // a highlight that came from another reading source (Kindle and Readwise, 04 §15.20):
        // same book, same words, same speaker is the same highlight, whenever it was taken
        let found: Option<String> = tx
            .query_row(
                "SELECT id FROM records WHERE conversation_id = ?1 AND text_fp = ?2 AND speaker = ?3
                   AND is_current = 1 ORDER BY num LIMIT 1",
                params![conv, fp.as_slice(), speaker],
                |r| r.get(0),
            )
            .optional()?
            .filter(|id| !this_batch.contains(id));
        if let Some(id) = found {
            return Ok(Decision::Alias(id));
        }
    }
    if let Some(c) = claimed {
        // same text, same speaker, within 120 s (04 §6.3): the same message arriving again without a
        // usable id — an export vs. the live capture, or a file that grew by a row. Never a record
        // written in this very batch: a person who writes "yes" twice in two minutes wrote it twice.
        let mut st = tx.prepare_cached(
            "SELECT id FROM records WHERE conversation_id = ?1 AND text_fp = ?2 AND speaker = ?3
               AND abs(coalesce(claimed_at, sealed_at) - ?4) <= 120000 ORDER BY num LIMIT 16",
        )?;
        let near = st
            .query_map(params![conv, fp.as_slice(), speaker, c], |r| {
                r.get::<_, String>(0)
            })?
            .filter_map(std::result::Result::ok)
            .find(|id| !this_batch.contains(id));
        if let Some(id) = near {
            return Ok(Decision::Alias(id));
        }
    }
    Ok(Decision::New)
}

/// Store one batch of one conversation (S3–S9). Must run inside `BEGIN IMMEDIATE`.
#[allow(
    clippy::too_many_lines,
    reason = "the pipeline stages run in order for each message"
)]
#[allow(
    clippy::too_many_arguments,
    reason = "one call per batch with its source context"
)]
pub fn store_batch(
    tx: &Connection,
    ledger: &Ledger<'_>,
    source_id: &str,
    source_kind: &str,
    family: &str,
    conv: &NormConversation,
    messages: &[NormMessage],
    capture: Capture,
) -> Result<Stats> {
    let now = ledger.clock.now_ms();
    let mut stats = Stats::default();
    // ── S4 Exclude (04 §10–§11, `crate::exclude::S4`): judged before anything of the batch is stored.
    // `keep-out` messages leave the batch here; `hide` / `seal-only` are set when the record is written.
    let s4 = crate::exclude::S4::run(tx, source_id, source_kind, family, conv, messages, now)?;
    stats.excluded = s4.excluded();
    if s4.nothing_left() {
        return Ok(stats);
    }
    let (conv, messages) = (s4.conversation(conv), s4.kept(messages));
    // ── end of S4 ──
    let plausible = |c: Option<i64>| c.filter(|t| *t <= now + 300_000 && *t >= DAY_1990_MS);
    let times: Vec<i64> = messages
        .iter()
        .filter_map(|m| plausible(m.claimed_at_ms))
        .collect();
    let first = times.iter().min().copied().unwrap_or(now);
    let last = times.iter().max().copied().unwrap_or(now);
    let allow = allowlist(tx)?;
    let conv_id = ensure_conversation(tx, source_id, family, conv, first, last, now, &allow)?;
    let project: Option<String> = tx.row_cached(
        "SELECT project_id FROM conversations WHERE id = ?1",
        [&conv_id],
        |r| r.get(0),
    )?;
    let not_mine: bool = tx.row_cached(
        "SELECT not_mine FROM conversations WHERE id = ?1",
        [&conv_id],
        |r| r.get::<_, i64>(0),
    )? == 1;
    let mut position: i64 = tx.row_cached(
        "SELECT coalesce(max(position), -1) + 1 FROM records WHERE conversation_id = ?1",
        [&conv_id],
        |r| r.get(0),
    )?;
    let mut prev_claimed: Option<i64> = None;
    let mut batch_ids: HashSet<String> = HashSet::new();
    for (k, m) in messages.iter().enumerate() {
        let Some((text, truncated)) = normalize_text(&m.text, &m.speaker) else {
            stats.empty += 1;
            continue;
        };
        let mut meta = m.meta.clone();
        let mut untrusted_date = false;
        let inherited = match (m.claimed_at_ms, prev_claimed) {
            (None, Some(p)) => Some(p + 1),
            (None, None) => conv
                .meta
                .get("started_at")
                .and_then(serde_json::Value::as_i64),
            _ => None,
        };
        if inherited.is_some() {
            meta["claimed_at_inherited"] = serde_json::json!(true);
        }
        let claimed = match m.claimed_at_ms.or(inherited) {
            Some(c) if c > now + 300_000 => {
                meta["claimed_at_raw"] = serde_json::json!(c);
                meta["warning"] = serde_json::json!("W_DATE_FUTURE");
                untrusted_date = true;
                None
            }
            Some(c) if c < DAY_1990_MS => {
                meta["claimed_at_raw"] = serde_json::json!(c);
                meta["warning"] = serde_json::json!("W_DATE_IMPLAUSIBLE");
                untrusted_date = true;
                None
            }
            c => c,
        };
        if claimed.is_some() {
            prev_claimed = claimed;
        }
        let ext = format!("{}#{}", m.external_id, m.part);
        let dedupe_key = match &m.dedupe_extra {
            Some(x) => format!("{ext}#{x}"),
            None => ext.clone(),
        };
        let hash = record::record_hash(source_kind, &dedupe_key);
        let fp = record::text_fp(&text);
        if let Some((value, conf)) = &m.reacts_to_previous {
            let target: Option<String> = tx
                .row_cached(
                    "SELECT id FROM records WHERE conversation_id = ?1 AND speaker = 'assistant' AND author = 'machine'
                      AND position < ?2 ORDER BY position DESC LIMIT 1",
                    params![conv_id, position],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(t) = target {
                tx.exec_cached(
                    "UPDATE records SET reaction = ?2, reaction_conf = ?3, reaction_by = 'rules'
                      WHERE id = ?1 AND (reaction IS NULL OR reaction_conf < ?3) AND coalesce(reaction_by,'rules') = 'rules'",
                    params![t, value, conf],
                )?;
            }
        }
        let decision = decide(
            tx,
            &conv_id,
            &batch_ids,
            &hash,
            &ext,
            &fp,
            &m.speaker,
            claimed,
            family == "reading",
        )?;
        match &decision {
            Decision::Duplicate => {
                stats.duplicates += 1;
                continue;
            }
            Decision::Alias(id) => {
                tx.exec_cached(
                    "INSERT OR IGNORE INTO record_aliases(record_id, source_id, external_id, claimed_at, seen_at) VALUES (?1,?2,?3,?4,?5)",
                    params![id, source_id, ext, claimed, now],
                )?;
                stats.aliases += 1;
                continue;
            }
            Decision::NewVersion(..) | Decision::New => {}
        }
        let red = redact::redact(&text, &allow);
        if truncated {
            meta["truncated"] = serde_json::json!(true);
        }
        let kind = preclass::kind(
            &m.speaker,
            &m.author,
            &red.text,
            m.kind_hint.as_deref(),
            m.is_file,
        );
        meta["kind_by"] = serde_json::json!("rules");
        // parser version (records.meta.pv): from the message, else the conversation, else 1
        if meta.get("pv").and_then(serde_json::Value::as_u64).is_none() {
            meta["pv"] = conv
                .meta
                .get("pv")
                .filter(|v| v.is_u64())
                .cloned()
                .unwrap_or(serde_json::json!(1));
        }
        let actor = (m.author == "machine").then(|| source_kind.replace('_', "-"));
        // a new version stands where the record it replaces stood, not at the end of the conversation
        let at = match &decision {
            Decision::NewVersion(old, ..) => tx
                .row_cached("SELECT position FROM records WHERE id = ?1", [old], |r| {
                    r.get::<_, i64>(0)
                })
                .optional()?
                .unwrap_or(position),
            _ => position,
        };
        let is_version = matches!(decision, Decision::NewVersion(..));
        let alternate = meta.get("branch").and_then(serde_json::Value::as_str) == Some("inactive");
        let nr = NewRecord {
            source_id: source_id.to_string(),
            source_kind: source_kind.to_string(),
            dedupe_key,
            conversation_id: Some(conv_id.clone()),
            external_id: Some(ext.clone()),
            position: at,
            speaker: m.speaker.clone(),
            speaker_name: m.display_name.clone(),
            author: m.author.clone(),
            actor,
            kind: Some(kind),
            text: red.text.clone(),
            text_for_fp: text.clone(),
            claimed_at_ms: claimed,
            live: capture == Capture::Live && !untrusted_date,
            redacted: !red.findings.is_empty(),
            reaction: m
                .reaction_hint
                .clone()
                .filter(|_| m.speaker == "assistant" && m.author == "machine"),
            version_of: match decision {
                Decision::NewVersion(id, seq, no) => Some((id, seq, no)),
                _ => None,
            },
            meta,
            hidden_reason: s4.hidden_reason(k, not_mine), // S4
        };
        let (rid, _) = record::write_record(tx, ledger, &nr)?;
        batch_ids.insert(rid.clone());
        s4.stored(tx, k, &rid, now)?; // S4
        if alternate {
            // an inactive branch of the source (a regenerated answer, an edited prompt): 03 `records.branch`
            tx.exec_cached(
                "UPDATE records SET branch = 'alternate' WHERE id = ?1",
                [&rid],
            )?;
        }
        if nr.version_of.is_some() {
            stats.versions += 1;
        } else {
            stats.new += 1;
        }
        if let Some(p) = &project {
            tx.exec_cached(
                "UPDATE records SET project_id = ?2 WHERE id = ?1",
                params![rid, p],
            )?;
        }
        for f in &red.findings {
            tx.exec_cached(
                "INSERT INTO redactions(id, record_id, start_char, end_char, secret_type, placeholder, secret_value, detector, created_at)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                params![
                    new_id("red"),
                    rid,
                    i64::try_from(f.start_char).unwrap_or(0),
                    i64::try_from(f.end_char).unwrap_or(0),
                    f.db_type(),
                    format!("\u{2039}secret:{}\u{203a}", f.kind),
                    f.value,
                    f.detector(),
                    now
                ],
            )?;
        }
        if !red.findings.is_empty() {
            stats.redacted += 1;
        }
        stats.ids.push(rid);
        if !is_version {
            position += 1;
        }
    }
    // a message that names another of its conversation (a Kindle note and its highlight, a task
    // comment and its task): a derived `relates_to` link between the two records
    for m in messages
        .iter()
        .filter(|m| m.meta.get("relates_to_ext").is_some())
    {
        tx.exec_cached(
            "INSERT OR IGNORE INTO links(id, from_type, from_id, to_type, to_id, rel, origin, created_at, created_by)
             SELECT ?1, 'record', r.id, 'record', t.id, 'relates_to', 'derived', ?3, 'import'
               FROM records r JOIN records t ON t.conversation_id = r.conversation_id AND t.is_current = 1
                AND t.external_id = json_extract(r.meta, '$.relates_to_ext') || '#0'
              WHERE r.conversation_id = ?2 AND r.is_current = 1 AND r.external_id = ?4 AND r.id <> t.id",
            params![new_id("link"), conv_id, now, format!("{}#{}", m.external_id, m.part)],
        )?;
    }
    tx.exec_cached(
        "UPDATE conversations SET message_count = (SELECT count(*) FROM records WHERE conversation_id = ?1 AND is_current = 1) WHERE id = ?1",
        [&conv_id],
    )?;
    Ok(stats)
}
