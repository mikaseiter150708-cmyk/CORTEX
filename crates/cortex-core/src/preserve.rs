//! Exports of the whole record (07 §4.3 `cortex export`, 17 C1/C4, phase 7 "Preservation Package").
//!
//! The Preservation Package is a `BagIt` 1.0 bag (RFC 8493): `bagit.txt`, `bag-info.txt`,
//! `manifest-sha256.txt`, `tagmanifest-sha256.txt`, `README.txt` (English and German) and the
//! payload under `data/`: `records/` (JSON Lines plus a field description), `notes/` (Markdown),
//! `media/` (a list of attachments; originals stay sealed in the record, see the README there),
//! `ledger/` (every entry with its sealed envelope, every day block, every public time stamp),
//! `witnesses/`, `verify/` (a checker in plain Python 3 and the Rust source of `cortex-verify`) and,
//! on request, `sqlite/cortex.sqlite` (an unencrypted copy written by `sqlcipher_export`).
//! Nothing in it needs CORTEX to be read or checked (17 C4 "Überleben ohne CORTEX").
//!
//! The other formats of 07 §4.3 are simpler views of the same rows: `json` (records as JSON Lines),
//! `csv` (records as one CSV table), `markdown` (one file per day plus the notes) and `zip` (the
//! Preservation Package in one ZIP file).

#![allow(
    clippy::format_push_string,
    clippy::type_complexity,
    clippy::format_collect,
    clippy::too_many_lines,
    clippy::map_unwrap_or,
    clippy::similar_names,
    clippy::many_single_char_names,
    clippy::assigning_clones,
    reason = "style lints in a file writer that follows the spec's layout; logic lints stay on"
)]

use crate::error::{Error, Result};
use base64::Engine;
use rusqlite::types::ValueRef;
use rusqlite::Connection;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// Export format of 07 §4.3 (plus `preservation`, the unzipped package).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// The Preservation Package as a folder.
    Preservation,
    /// The Preservation Package as one ZIP file.
    Zip,
    /// Records as JSON Lines, notes as JSON Lines.
    Json,
    /// Records as one CSV table.
    Csv,
    /// One Markdown file per day plus the notes.
    Markdown,
}

impl Format {
    /// From the CLI word.
    pub fn parse(s: &str) -> Result<Self> {
        Ok(match s {
            "preservation" | "folder" | "bag" => Self::Preservation,
            "zip" => Self::Zip,
            "json" | "jsonl" => Self::Json,
            "csv" => Self::Csv,
            "markdown" | "md" => Self::Markdown,
            other => {
                return Err(Error::Invalid(format!(
                    "unknown export format {other}; use zip, preservation, json, csv or markdown"
                )))
            }
        })
    }
}

/// What to export.
#[derive(Debug, Clone)]
pub struct Options {
    /// Format.
    pub format: Format,
    /// Folder the export is written into (created if missing).
    pub to: PathBuf,
    /// Only records of this local day and later (`YYYY-MM-DD`). The ledger is always whole: a
    /// chain cut in the middle could not be checked.
    pub from_day: Option<String>,
    /// Only records up to this local day.
    pub to_day: Option<String>,
    /// Only records of this space (name or slug).
    pub space: Option<String>,
    /// Add an unencrypted SQLite copy of the database (Preservation Package only).
    pub include_sqlite: bool,
    /// Now, ms (names the export and goes into `bag-info.txt`).
    pub now_ms: i64,
}

/// What was written.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Summary {
    /// The file or folder.
    pub path: PathBuf,
    /// Bytes on disk.
    pub bytes: u64,
    /// Records exported.
    pub records: u64,
    /// Notes exported.
    pub notes: u64,
    /// Ledger entries exported.
    pub entries: u64,
    /// Day blocks exported.
    pub blocks: u64,
    /// Format word.
    pub format: &'static str,
}

const FIELDS_TXT: &str = include_str!("../assets/preservation/FIELDS.txt");
const README_TXT: &str = include_str!("../assets/preservation/README.txt");
const VERIFY_PY: &str = include_str!("../assets/preservation/verify_archive.py");
const MEDIA_TXT: &str = include_str!("../assets/preservation/MEDIA.txt");

/// The Rust checker's source, so the package explains its own hashes in two languages (17 C1).
const RUST_SOURCES: &[(&str, &str)] = &[
    ("Cargo.toml", include_str!("../../cortex-verify/Cargo.toml")),
    ("LICENSE", include_str!("../../cortex-verify/LICENSE")),
    ("src/lib.rs", include_str!("../../cortex-verify/src/lib.rs")),
    (
        "src/main.rs",
        include_str!("../../cortex-verify/src/main.rs"),
    ),
    (
        "src/hash.rs",
        include_str!("../../cortex-verify/src/hash.rs"),
    ),
    (
        "src/merkle.rs",
        include_str!("../../cortex-verify/src/merkle.rs"),
    ),
    (
        "src/envelope.rs",
        include_str!("../../cortex-verify/src/envelope.rs"),
    ),
    (
        "src/proof.rs",
        include_str!("../../cortex-verify/src/proof.rs"),
    ),
    ("src/ots.rs", include_str!("../../cortex-verify/src/ots.rs")),
    ("src/tsa.rs", include_str!("../../cortex-verify/src/tsa.rs")),
    ("src/v1.rs", include_str!("../../cortex-verify/src/v1.rs")),
    (
        "reference/ref.py",
        include_str!("../../cortex-verify/reference/ref.py"),
    ),
];

fn stamp(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms)
        .map(|t| t.strftime("%Y%m%d-%H%M%S").to_string())
        .unwrap_or_else(|_| ms.to_string())
}

fn iso(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms)
        .map(|t| t.to_string())
        .unwrap_or_else(|_| ms.to_string())
}

/// One SQL value as JSON: integers and reals as numbers, text as strings, blobs as lowercase hex.
fn cell(v: ValueRef<'_>) -> Value {
    match v {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => json!(i),
        ValueRef::Real(f) => json!(f),
        ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
        ValueRef::Blob(b) => json!(hex::encode(b)),
    }
}

/// Every row of `sql` as one JSON object, column names as keys, handed to `f`.
fn each_row(
    conn: &Connection,
    sql: &str,
    params: &[&dyn rusqlite::ToSql],
    mut f: impl FnMut(Map<String, Value>) -> Result<()>,
) -> Result<u64> {
    let mut st = conn.prepare(sql)?;
    let names: Vec<String> = st.column_names().map(str::to_string).collect();
    let mut rows = st.query(params)?;
    let mut n = 0;
    while let Some(r) = rows.next()? {
        let mut m = Map::new();
        for (i, name) in names.iter().enumerate() {
            m.insert(name.clone(), cell(r.get_ref(i)?));
        }
        f(m)?;
        n += 1;
    }
    Ok(n)
}

/// A file being written into the package; hashes what it writes.
struct Out {
    root: PathBuf,
    files: BTreeMap<String, (String, u64)>,
}

impl Out {
    fn new(root: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&root)?;
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700))?;
        Ok(Self {
            root,
            files: BTreeMap::new(),
        })
    }

    fn path(&self, rel: &str) -> Result<PathBuf> {
        let p = self.root.join(rel);
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        Ok(p)
    }

    fn put(&mut self, rel: &str, bytes: &[u8]) -> Result<()> {
        std::fs::write(self.path(rel)?, bytes)?;
        self.files.insert(
            rel.to_string(),
            (hex::encode(Sha256::digest(bytes)), bytes.len() as u64),
        );
        Ok(())
    }

    /// Stream lines into a file (records can be many: never all in memory, spec 20).
    fn lines(&mut self, rel: &str) -> Result<LineFile> {
        let f = std::fs::File::create(self.path(rel)?)?;
        Ok(LineFile {
            rel: rel.to_string(),
            w: std::io::BufWriter::new(f),
            hash: Sha256::new(),
            bytes: 0,
        })
    }

    fn close(&mut self, lf: LineFile) -> Result<()> {
        let LineFile {
            rel,
            mut w,
            hash,
            bytes,
        } = lf;
        w.flush()?;
        self.files
            .insert(rel, (hex::encode(hash.finalize()), bytes));
        Ok(())
    }

    /// Hash a file written by someone else (the SQLite copy).
    fn adopt(&mut self, rel: &str) -> Result<()> {
        let p = self.root.join(rel);
        let mut f = std::fs::File::open(&p)?;
        let mut h = Sha256::new();
        let n = std::io::copy(&mut f, &mut h)?;
        self.files
            .insert(rel.to_string(), (hex::encode(h.finalize()), n));
        Ok(())
    }
}

struct LineFile {
    rel: String,
    w: std::io::BufWriter<std::fs::File>,
    hash: Sha256,
    bytes: u64,
}

impl LineFile {
    fn line(&mut self, s: &str) -> Result<()> {
        self.raw(s.as_bytes())?;
        self.raw(b"\n")
    }

    fn raw(&mut self, b: &[u8]) -> Result<()> {
        self.w.write_all(b)?;
        self.hash.update(b);
        self.bytes += b.len() as u64;
        Ok(())
    }
}

/// The record filter as SQL (`r` is `records`).
fn record_where(o: &Options) -> (String, Vec<String>) {
    let mut w = String::from("1=1");
    let mut p = Vec::new();
    if let Some(d) = &o.from_day {
        p.push(d.clone());
        w.push_str(&format!(" AND r.local_day >= ?{}", p.len()));
    }
    if let Some(d) = &o.to_day {
        p.push(d.clone());
        w.push_str(&format!(" AND r.local_day <= ?{}", p.len()));
    }
    if let Some(s) = &o.space {
        p.push(s.clone());
        w.push_str(&format!(
            " AND r.space_id IN (SELECT id FROM spaces WHERE name = ?{n} COLLATE NOCASE OR slug = ?{n})",
            n = p.len()
        ));
    }
    (w, p)
}

const RECORD_SQL: &str = "SELECT r.id, r.num, r.conversation_id, c.title AS conversation_title, s.kind AS source_kind,
        r.speaker, r.speaker_name, r.author, r.kind, r.text, r.text_format, r.lang,
        r.claimed_at, r.sealed_at, r.created_at, r.created_tz_min, r.local_day,
        sp.name AS space, pr.name AS project, r.hidden, r.hidden_reason, r.sealed_category, r.redacted,
        r.is_current, r.version_of, r.version_no, r.reaction, r.ledger_seq
   FROM records r
   JOIN sources s ON s.id = r.source_id
   LEFT JOIN conversations c ON c.id = r.conversation_id
   LEFT JOIN spaces sp ON sp.id = r.space_id
   LEFT JOIN projects pr ON pr.id = r.project_id";

fn params_of(p: &[String]) -> Vec<&dyn rusqlite::ToSql> {
    p.iter().map(|s| s as &dyn rusqlite::ToSql).collect()
}

/// Write an export. `db_copy` writes an unencrypted SQLite copy to the given path (only asked
/// for the Preservation Package with `include_sqlite`).
pub fn export(
    conn: &Connection,
    o: &Options,
    db_copy: Option<&dyn Fn(&Path) -> Result<()>>,
) -> Result<Summary> {
    std::fs::create_dir_all(&o.to)?;
    let name = format!("cortex-export-{}", stamp(o.now_ms));
    match o.format {
        Format::Preservation => {
            let dir = unique(&o.to.join(&name), "");
            let mut s = package(conn, o, &dir, db_copy)?;
            s.bytes = dir_bytes(&dir);
            Ok(s)
        }
        Format::Zip => {
            let staging = unique(&o.to.join(format!(".{name}.partial")), "");
            let mut s = package(conn, o, &staging.join(&name), db_copy)?;
            let zip_path = unique(&o.to.join(&name), ".zip");
            let r = zip_dir(&staging, &zip_path);
            let _ = std::fs::remove_dir_all(&staging);
            r?;
            s.path = zip_path.clone();
            s.bytes = std::fs::metadata(&zip_path)?.len();
            s.format = "zip";
            Ok(s)
        }
        Format::Json => {
            let dir = unique(&o.to.join(&name), "");
            let mut out = Out::new(dir.clone())?;
            let records = write_records_jsonl(conn, o, &mut out, "records.jsonl")?;
            let notes = write_notes_jsonl(conn, &mut out)?;
            out.put("FIELDS.txt", FIELDS_TXT.as_bytes())?;
            Ok(Summary {
                bytes: dir_bytes(&dir),
                path: dir,
                records,
                notes,
                entries: 0,
                blocks: 0,
                format: "json",
            })
        }
        Format::Csv => {
            let path = unique(&o.to.join(&name), ".csv");
            let records = write_csv(conn, o, &path)?;
            Ok(Summary {
                bytes: std::fs::metadata(&path)?.len(),
                path,
                records,
                notes: 0,
                entries: 0,
                blocks: 0,
                format: "csv",
            })
        }
        Format::Markdown => {
            let dir = unique(&o.to.join(&name), "");
            let mut out = Out::new(dir.clone())?;
            let records = write_days_md(conn, o, &mut out)?;
            let notes = write_notes_md(conn, &mut out, "notes")?;
            Ok(Summary {
                bytes: dir_bytes(&dir),
                path: dir,
                records,
                notes,
                entries: 0,
                blocks: 0,
                format: "markdown",
            })
        }
    }
}

/// `base` (+ `ext`), or `base-2` (+ `ext`) … when it exists: an export never overwrites.
fn unique(base: &Path, ext: &str) -> PathBuf {
    let first = PathBuf::from(format!("{}{ext}", base.display()));
    if !first.exists() {
        return first;
    }
    (2..100_000)
        .map(|i| PathBuf::from(format!("{}-{i}{ext}", base.display())))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

fn dir_bytes(dir: &Path) -> u64 {
    let mut n = 0;
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            match e.file_type() {
                Ok(t) if t.is_dir() => n += dir_bytes(&p),
                Ok(_) => n += e.metadata().map(|m| m.len()).unwrap_or(0),
                Err(_) => {}
            }
        }
    }
    n
}

fn write_records_jsonl(conn: &Connection, o: &Options, out: &mut Out, rel: &str) -> Result<u64> {
    let (w, p) = record_where(o);
    let mut lf = out.lines(rel)?;
    let n = each_row(
        conn,
        &format!("{RECORD_SQL} WHERE {w} ORDER BY r.created_at, r.num"),
        &params_of(&p),
        |m| lf.line(&Value::Object(m).to_string()),
    )?;
    out.close(lf)?;
    Ok(n)
}

fn write_notes_jsonl(conn: &Connection, out: &mut Out) -> Result<u64> {
    let mut lf = out.lines("notes.jsonl")?;
    let n = each_row(
        conn,
        "SELECT id, title, slug, origin, daily_date, created_at, updated_at, current_version, body_md FROM notes ORDER BY num",
        &[],
        |m| lf.line(&Value::Object(m).to_string()),
    )?;
    out.close(lf)?;
    Ok(n)
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn write_csv(conn: &Connection, o: &Options, path: &Path) -> Result<u64> {
    const COLS: [&str; 12] = [
        "id",
        "created_at",
        "local_day",
        "source_kind",
        "conversation_id",
        "speaker",
        "author",
        "kind",
        "space",
        "project",
        "ledger_seq",
        "text",
    ];
    let (w, p) = record_where(o);
    let f = std::fs::File::create(path)?;
    let mut f = std::io::BufWriter::new(f);
    f.write_all(COLS.join(",").as_bytes())?;
    f.write_all(b"\r\n")?;
    let n = each_row(
        conn,
        &format!("{RECORD_SQL} WHERE {w} ORDER BY r.created_at, r.num"),
        &params_of(&p),
        |m| {
            let row: Vec<String> = COLS
                .iter()
                .map(|c| match m.get(*c) {
                    Some(Value::String(s)) if *c == "created_at" => s.clone(),
                    Some(Value::Number(n)) if *c == "created_at" => {
                        n.as_i64().map(iso).unwrap_or_default()
                    }
                    Some(Value::String(s)) => csv_field(s),
                    Some(Value::Null) | None => String::new(),
                    Some(v) => v.to_string(),
                })
                .collect();
            f.write_all(row.join(",").as_bytes())?;
            f.write_all(b"\r\n")?;
            Ok(())
        },
    )?;
    f.flush()?;
    Ok(n)
}

fn who(m: &Map<String, Value>) -> &'static str {
    match m.get("author").and_then(Value::as_str) {
        Some("human") => "you",
        Some("machine") => "ai",
        Some("quoted") => "quoted",
        _ => "system",
    }
}

fn write_days_md(conn: &Connection, o: &Options, out: &mut Out) -> Result<u64> {
    let (w, p) = record_where(o);
    let mut cur: Option<(String, LineFile)> = None;
    let mut done: Vec<LineFile> = Vec::new();
    let n = each_row(
        conn,
        &format!(
            "{RECORD_SQL} WHERE {w} AND r.is_current = 1 ORDER BY r.local_day, r.created_at, r.num"
        ),
        &params_of(&p),
        |m| {
            let day = m
                .get("local_day")
                .and_then(Value::as_str)
                .unwrap_or("undated")
                .to_string();
            if cur.as_ref().map(|(d, _)| d != &day).unwrap_or(true) {
                let mut lf = out.lines(&format!("days/{day}.md"))?;
                lf.line(&format!("# {day}\n"))?;
                if let Some((_, old)) = cur.replace((day.clone(), lf)) {
                    done.push(old);
                }
            }
            if let Some((_, lf)) = cur.as_mut() {
                let at = m
                    .get("created_at")
                    .and_then(Value::as_i64)
                    .map(iso)
                    .unwrap_or_default();
                let conv = m
                    .get("conversation_title")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                lf.line(&format!(
                    "## {at} · [{}] · {}{}\n",
                    who(&m),
                    m.get("source_kind").and_then(Value::as_str).unwrap_or(""),
                    if conv.is_empty() {
                        String::new()
                    } else {
                        format!(" · {conv}")
                    }
                ))?;
                lf.line(m.get("text").and_then(Value::as_str).unwrap_or(""))?;
                lf.line(&format!(
                    "\n<sub>{} · sealed as #{}</sub>\n",
                    m.get("id").and_then(Value::as_str).unwrap_or(""),
                    m.get("ledger_seq")
                        .map(Value::to_string)
                        .unwrap_or_default()
                ))?;
            }
            Ok(())
        },
    )?;
    if let Some((_, lf)) = cur {
        done.push(lf);
    }
    for lf in done {
        out.close(lf)?;
    }
    Ok(n)
}

fn slug_safe(s: &str) -> String {
    let t: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let t = t.trim_matches('-').to_string();
    if t.is_empty() {
        "note".into()
    } else {
        t.chars().take(80).collect()
    }
}

fn write_notes_md(conn: &Connection, out: &mut Out, dir: &str) -> Result<u64> {
    let mut seen = std::collections::HashSet::new();
    let mut notes: Vec<(String, String)> = Vec::new();
    let n = each_row(
        conn,
        "SELECT id, title, slug, origin, created_at, updated_at, current_version, body_md FROM notes ORDER BY num",
        &[],
        |m| {
            let s = |k: &str| m.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            let mut slug = slug_safe(&s("slug"));
            if !seen.insert(slug.clone()) {
                slug = format!("{slug}-{}", s("id"));
                seen.insert(slug.clone());
            }
            let t = |k: &str| {
                m.get(k)
                    .and_then(Value::as_i64)
                    .map(iso)
                    .unwrap_or_default()
            };
            let text = format!(
                "---\nid: {}\ntitle: {}\norigin: {}\ncreated: {}\nupdated: {}\nversion: {}\n---\n\n{}\n",
                s("id"),
                serde_json::to_string(&s("title")).unwrap_or_default(),
                s("origin"),
                t("created_at"),
                t("updated_at"),
                m.get("current_version").map(Value::to_string).unwrap_or_default(),
                s("body_md")
            );
            notes.push((format!("{dir}/{slug}.md"), text));
            Ok(())
        },
    )?;
    for (rel, text) in notes {
        out.put(&rel, text.as_bytes())?;
    }
    Ok(n)
}

/// The Preservation Package into `dir` (which must not exist yet).
fn package(
    conn: &Connection,
    o: &Options,
    dir: &Path,
    db_copy: Option<&dyn Fn(&Path) -> Result<()>>,
) -> Result<Summary> {
    let mut out = Out::new(dir.to_path_buf())?;
    // records
    let records = write_records_jsonl(conn, o, &mut out, "data/records/records.jsonl")?;
    let mut lf = out.lines("data/records/conversations.jsonl")?;
    each_row(
        conn,
        "SELECT c.id, c.title, s.kind AS source_kind, c.started_at, c.ended_at, c.model, c.message_count, c.not_mine
           FROM conversations c JOIN sources s ON s.id = c.source_id ORDER BY c.started_at, c.id",
        &[],
        |m| lf.line(&Value::Object(m).to_string()),
    )?;
    out.close(lf)?;
    let mut lf = out.lines("data/records/sources.jsonl")?;
    each_row(
        conn,
        "SELECT id, kind, label, imported_at, last_import_at, whose_words, created_at FROM sources ORDER BY created_at, id",
        &[],
        |m| lf.line(&Value::Object(m).to_string()),
    )?;
    out.close(lf)?;
    out.put("data/records/FIELDS.txt", FIELDS_TXT.as_bytes())?;
    // notes
    let notes = write_notes_md(conn, &mut out, "data/notes")?;
    // media: the list; the originals stay encrypted in the record (MEDIA.txt says how to get them)
    let mut lf = out.lines("data/media/attachments.jsonl")?;
    each_row(
        conn,
        "SELECT a.id, a.sha256, a.mime, a.bytes, a.original_name, a.page_count, a.duration_ms, a.created_at,
                (SELECT group_concat(ra.record_id) FROM record_attachments ra WHERE ra.attachment_id = a.id) AS records
           FROM attachments a ORDER BY a.created_at, a.id",
        &[],
        |m| lf.line(&Value::Object(m).to_string()),
    )?;
    out.close(lf)?;
    out.put("data/media/README.txt", MEDIA_TXT.as_bytes())?;
    // ledger: the whole chain with every sealed envelope (17 C4: hash_alg per entry)
    let mut lf = out.lines("data/ledger/entries.jsonl")?;
    let entries = {
        let mut st = conn.prepare(
            "SELECT e.seq, e.entry_id, e.op, e.object_type, e.object_id, e.record_id, e.author, e.actor,
                    e.reaction, e.refers_to_seq, e.sealed_at, e.claimed_at, e.content_hash, e.salt,
                    e.prev_hash, e.entry_hash, e.hash_alg, e.forgotten_at, p.envelope
               FROM ledger_entries e LEFT JOIN ledger_payloads p ON p.seq = e.seq ORDER BY e.seq",
        )?;
        let mut rows = st.query([])?;
        let mut n = 0u64;
        while let Some(r) = rows.next()? {
            let hx = |i: usize| -> rusqlite::Result<Value> {
                Ok(r.get::<_, Option<Vec<u8>>>(i)?
                    .map_or(Value::Null, |b| json!(hex::encode(b))))
            };
            let us = |i: usize| -> rusqlite::Result<Value> {
                Ok(r.get::<_, Option<i64>>(i)?
                    .map_or(Value::Null, |v| json!(v * 1000)))
            };
            let v = json!({
                "seq": r.get::<_, i64>(0)?,
                "entry_id": r.get::<_, String>(1)?,
                "op": r.get::<_, String>(2)?,
                "object_type": r.get::<_, String>(3)?,
                "object_id": r.get::<_, Option<String>>(4)?,
                "record_id": r.get::<_, Option<String>>(5)?,
                "author": r.get::<_, String>(6)?,
                "actor": r.get::<_, Option<String>>(7)?,
                "reaction": r.get::<_, Option<String>>(8)?,
                "refers_to_seq": r.get::<_, Option<i64>>(9)?,
                "sealed_at_us": us(10)?,
                "claimed_at_us": us(11)?,
                "content_hash": hx(12)?,
                "salt": hx(13)?,
                "prev_hash": hx(14)?,
                "entry_hash": hx(15)?,
                "hash_alg": r.get::<_, String>(16)?,
                "forgotten_at": r.get::<_, Option<i64>>(17)?,
                "envelope_b64": r.get::<_, Option<Vec<u8>>>(18)?
                    .map(|b| base64::engine::general_purpose::STANDARD.encode(b)),
            });
            lf.line(&v.to_string())?;
            n += 1;
        }
        n
    };
    out.close(lf)?;
    let mut lf = out.lines("data/ledger/blocks.jsonl")?;
    let blocks = each_row(
        conn,
        "SELECT day, first_seq, last_seq, entry_count, merkle_root, block_salt, fingerprint, tz_name,
                opened_at, sealed_at, status, timestamp_service, timestamped_at, hash_alg
           FROM blocks ORDER BY day",
        &[],
        |m| lf.line(&Value::Object(m).to_string()),
    )?;
    out.close(lf)?;
    // public time stamps: the token files themselves plus a list
    let mut stamps: Vec<(String, Vec<u8>, Map<String, Value>)> = Vec::new();
    each_row(
        conn,
        "SELECT id, day, service, provider, status, requested_at, confirmed_at, attested_time, bitcoin_height, token
           FROM block_timestamps ORDER BY day, service, id",
        &[],
        |mut m| {
            let token = m
                .remove("token")
                .and_then(|v| v.as_str().and_then(|h| hex::decode(h).ok()));
            if let Some(t) = token {
                let day = m.get("day").and_then(Value::as_str).unwrap_or("");
                let id = m.get("id").and_then(Value::as_str).unwrap_or("");
                let ext = if m.get("service").and_then(Value::as_str) == Some("rfc3161") {
                    "tsr"
                } else {
                    "ots"
                };
                let rel = format!("data/ledger/timestamps/{day}-{id}.{ext}");
                m.insert("file".into(), json!(rel.trim_start_matches("data/")));
                stamps.push((rel, t, m));
            } else {
                stamps.push((String::new(), Vec::new(), m));
            }
            Ok(())
        },
    )?;
    let mut lf = out.lines("data/ledger/timestamps.jsonl")?;
    for (_, _, m) in &stamps {
        lf.line(&Value::Object(m.clone()).to_string())?;
    }
    out.close(lf)?;
    for (rel, t, _) in &stamps {
        if !rel.is_empty() {
            out.put(rel, t)?;
        }
    }
    // witnesses (17 B1)
    let mut lf = out.lines("data/witnesses/witnesses.jsonl")?;
    each_row(
        conn,
        "SELECT id, ledger_seq, kind, evidence_ref, verified_at, valid, details_json FROM witnesses ORDER BY ledger_seq, id",
        &[],
        |m| lf.line(&Value::Object(m).to_string()),
    )?;
    out.close(lf)?;
    // the checkers
    out.put("data/verify/verify_archive.py", VERIFY_PY.as_bytes())?;
    for (rel, text) in RUST_SOURCES {
        out.put(&format!("data/verify/cortex-verify/{rel}"), text.as_bytes())?;
    }
    // the database itself, unencrypted, only when asked (17 C1: "liegt zusätzlich bei")
    if o.include_sqlite {
        if let Some(copy) = db_copy {
            let rel = "data/sqlite/cortex.sqlite";
            copy(&out.path(rel)?)?;
            out.adopt(rel)?;
        }
    }
    // the bag's tag files (RFC 8493)
    let payload: Vec<(String, (String, u64))> = out
        .files
        .iter()
        .filter(|(k, _)| k.starts_with("data/"))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let oxum_bytes: u64 = payload.iter().map(|(_, (_, n))| n).sum();
    let manifest: String = payload
        .iter()
        .map(|(k, (h, _))| format!("{h}  {k}\n"))
        .collect();
    out.put("manifest-sha256.txt", manifest.as_bytes())?;
    out.put(
        "bagit.txt",
        b"BagIt-Version: 1.0\nTag-File-Character-Encoding: UTF-8\n",
    )?;
    let head: Option<(i64, Vec<u8>)> = conn
        .query_row(
            "SELECT seq, entry_hash FROM ledger_entries ORDER BY seq DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok();
    let info = format!(
        "Source-Organization: (private person)\nBagging-Date: {}\nBag-Software-Agent: CORTEX {}\n\
         External-Description: A personal record exported by CORTEX: records, notes, the sealed ledger and its public time stamps.\n\
         Payload-Oxum: {oxum_bytes}.{}\nCortex-Ledger-Head-Seq: {}\nCortex-Ledger-Head-Hash: {}\n\
         Cortex-Records: {records}\nCortex-Notes: {notes}\nCortex-Ledger-Entries: {entries}\nCortex-Blocks: {blocks}\n{}",
        iso(o.now_ms).get(..10).unwrap_or(""),
        crate::VERSION,
        payload.len(),
        head.as_ref().map_or(0, |h| h.0),
        head.as_ref().map(|h| hex::encode(&h.1)).unwrap_or_default(),
        match (&o.from_day, &o.to_day, &o.space) {
            (None, None, None) => String::new(),
            _ => format!(
                "Cortex-Record-Filter: from={} to={} space={} (the ledger is always whole)\n",
                o.from_day.as_deref().unwrap_or("-"),
                o.to_day.as_deref().unwrap_or("-"),
                o.space.as_deref().unwrap_or("-")
            ),
        }
    );
    out.put("bag-info.txt", info.as_bytes())?;
    out.put("README.txt", README_TXT.as_bytes())?;
    let tags: String = [
        "README.txt",
        "bag-info.txt",
        "bagit.txt",
        "manifest-sha256.txt",
    ]
    .iter()
    .filter_map(|k| out.files.get(*k).map(|(h, _)| format!("{h}  {k}\n")))
    .collect();
    out.put("tagmanifest-sha256.txt", tags.as_bytes())?;
    Ok(Summary {
        path: dir.to_path_buf(),
        bytes: 0,
        records,
        notes,
        entries,
        blocks,
        format: "preservation",
    })
}

/// Zip a folder (deterministic order, Deflate).
fn zip_dir(root: &Path, zip_path: &Path) -> Result<()> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
        let mut entries: Vec<_> = std::fs::read_dir(dir)?.flatten().collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for e in entries {
            let p = e.path();
            if e.file_type()?.is_dir() {
                walk(&p, out)?;
            } else {
                out.push(p);
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    walk(root, &mut files)?;
    let f = std::fs::File::create(zip_path)?;
    let mut z = zip::ZipWriter::new(std::io::BufWriter::new(f));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .large_file(true);
    for p in files {
        let rel = p
            .strip_prefix(root)
            .map_err(|e| Error::Invalid(e.to_string()))?
            .to_string_lossy()
            .replace('\\', "/");
        z.start_file(rel, opts)
            .map_err(|e| Error::Invalid(format!("zip: {e}")))?;
        let mut src = std::fs::File::open(&p)?;
        std::io::copy(&mut src, &mut z)?;
    }
    z.finish()
        .map_err(|e| Error::Invalid(format!("zip: {e}")))?;
    std::fs::set_permissions(zip_path, std::fs::Permissions::from_mode(0o600))?;
    Ok(())
}
