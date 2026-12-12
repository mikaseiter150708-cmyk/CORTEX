//! Quick capture `⌥⌘K` (08 §5.13, 04 §15.31): one line, sealed at once.
//!
//! * plain text → a record (`user` / `human`, live, `claimed_at = sealed_at = now`), "Saved as an
//!   entry and sorted";
//! * `note …` → the same record, and the text is added to today's daily note (the note row with
//!   `origin = daily`, and its file in the vault when one is chosen, at the place the vault's daily
//!   note settings name: `.obsidian/daily-notes.json` or the Periodic Notes plugin);
//! * `new note Title` → a new note of the person ("Starts a new note").
//!
//! Voice: the recording is sealed at once as a file entry (its SHA-256), then transcribed by a local
//! [`Transcriber`] (whisper.cpp); the words become a record that points to the recording. No audio
//! leaves the Mac; without a transcriber the recording stays sealed and the words can come later.

use super::write;
use crate::error::{Error, Result};
use crate::ingest::{self, Capture, NormConversation, NormMessage};
use crate::ledger::Ledger;
use crate::notes::text::{body_hash, norm_body};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::Digest;
use std::path::{Path, PathBuf};

/// What a line asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Intent {
    /// Save as an entry.
    Entry(String),
    /// Add to today's daily note.
    Daily(String),
    /// Start a new note with this title.
    NewNote(String),
}

/// Read the prefixes of 08 §5.13 (`note `, `new note `), case-insensitively.
#[must_use]
pub fn parse(line: &str) -> Intent {
    let t = line.trim();
    let lower = t.to_lowercase();
    if lower == "new note" {
        return Intent::NewNote(String::new());
    }
    if lower == "note" {
        return Intent::Daily(String::new());
    }
    if let Some(rest) = lower.strip_prefix("new note ") {
        let n = t.len() - rest.len();
        return Intent::NewNote(t[n..].trim().to_string());
    }
    if let Some(rest) = lower.strip_prefix("note ") {
        let n = t.len() - rest.len();
        return Intent::Daily(t[n..].trim().to_string());
    }
    Intent::Entry(t.to_string())
}

/// The hint under the field while typing (08 §5.13).
#[must_use]
pub fn hint(line: &str) -> &'static str {
    match parse(line) {
        Intent::Daily(_) => "Adds to today's daily note",
        Intent::NewNote(_) => "Starts a new note",
        Intent::Entry(_) => "Saved as an entry and sorted",
    }
}

/// Translate a Moment.js date format (Obsidian) to strftime (04 §15.23).
#[must_use]
pub fn moment_to_strftime(fmt: &str) -> String {
    let mut out = String::new();
    let mut rest = fmt;
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix('[') {
            let end = r.find(']').unwrap_or(r.len());
            out.push_str(&r[..end].replace('%', "%%"));
            rest = r.get(end + 1..).unwrap_or("");
            continue;
        }
        let tokens = [
            ("YYYY", "%Y"),
            ("MMMM", "%B"),
            ("dddd", "%A"),
            ("ddd", "%a"),
            ("MM", "%m"),
            ("DD", "%d"),
            ("YY", "%y"),
        ];
        if let Some((tok, rep)) = tokens.iter().find(|(tok, _)| rest.starts_with(tok)) {
            out.push_str(rep);
            rest = &rest[tok.len()..];
            continue;
        }
        let c = rest.chars().next().unwrap_or(' ');
        if c == '%' {
            out.push_str("%%");
        } else {
            out.push(c);
        }
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// Where today's daily note lives in a vault: folder and file name from the vault's settings
/// (default: the vault root, `YYYY-MM-DD.md`).
#[must_use]
pub fn daily_path(vault_dir: &Path, day: jiff::civil::Date) -> PathBuf {
    let read =
        |p: PathBuf| -> Option<Value> { serde_json::from_slice(&std::fs::read(p).ok()?).ok() };
    let periodic = read(vault_dir.join(".obsidian/plugins/periodic-notes/data.json"))
        .and_then(|v| v.get("daily").cloned());
    let core = read(vault_dir.join(".obsidian/daily-notes.json"));
    let cfg = periodic.or(core).unwrap_or(Value::Null);
    let folder = cfg["folder"].as_str().unwrap_or("").trim_matches('/');
    let format = cfg["format"]
        .as_str()
        .filter(|f| !f.is_empty())
        .unwrap_or("YYYY-MM-DD");
    let name = day.strftime(&moment_to_strftime(format)).to_string();
    let safe = |s: &str| -> bool { !s.split('/').any(|p| p.is_empty() || p == "." || p == "..") };
    let mut p = vault_dir.to_path_buf();
    if !folder.is_empty() && safe(folder) {
        p.push(folder);
    }
    if safe(&name) {
        p.push(format!("{name}.md"));
    } else {
        p.push(format!("{day}.md"));
    }
    p
}

/// What a capture stored.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Captured {
    /// `entry`, `daily`, `new_note`, `voice`.
    pub kind: String,
    /// The record (entry, daily, voice transcript).
    pub record_id: Option<String>,
    /// Its seal.
    pub ledger_seq: Option<u64>,
    /// The note written to (daily note or new note).
    pub note_id: Option<String>,
    /// The file appended to.
    pub file: Option<String>,
    /// "Sealed · 19:02".
    pub confirmation: String,
}

fn store_line(
    tx: &Connection,
    ledger: &Ledger<'_>,
    text: &str,
    kind_hint: Option<&str>,
    meta: Value,
    is_file: bool,
) -> Result<(String, u64)> {
    let src = crate::record::ensure_source(
        tx,
        "quick_capture",
        "Quick capture",
        None,
        ledger.clock.now_ms(),
    )?;
    let msg = NormMessage {
        external_id: crate::ids::new_id("cap"),
        speaker: "user".into(),
        author: "human".into(),
        text: text.to_string(),
        kind_hint: kind_hint.map(str::to_string),
        meta,
        is_file,
        ..Default::default()
    };
    let conv = NormConversation {
        external_id: "quick-capture".into(),
        title: Some("Quick capture".into()),
        ..Default::default()
    };
    let st = ingest::store_batch(
        tx,
        ledger,
        &src,
        "quick_capture",
        "capture",
        &conv,
        &[msg],
        Capture::Live,
    )?;
    let id = st
        .ids
        .first()
        .cloned()
        .ok_or_else(|| Error::Invalid("this text is already in the record".into()))?;
    let seq: i64 = tx.query_row("SELECT ledger_seq FROM records WHERE id = ?1", [&id], |r| {
        r.get(0)
    })?;
    Ok((id, u64::try_from(seq).unwrap_or(0)))
}

fn hhmm(ms: i64, tz: &jiff::tz::TimeZone) -> String {
    jiff::Timestamp::from_millisecond(ms).map_or_else(
        |_| "00:00".into(),
        |t| {
            t.to_zoned_datetime(tz.clone())
                .strftime("%H:%M")
                .to_string()
        },
    )
}

/// Add a line to the daily note of `day`: the note row (created on first use) gets a new version
/// that points to the entry that sealed the words; the file in the vault is appended to and its
/// hash remembered, so the vault watcher knows the change as CORTEX's own.
fn append_daily(
    tx: &Connection,
    vault_dir: Option<&Path>,
    day: &str,
    line: &str,
    seq: u64,
    now: i64,
) -> Result<(String, Option<String>)> {
    let row: Option<(String, i64, String)> = tx
        .query_row(
            "SELECT id, current_version, body_md FROM notes WHERE daily_date = ?1",
            [day],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let seq_i = i64::try_from(seq).unwrap_or(0);
    let (id, version, body) = if let Some((id, v, b)) = row {
        let body = norm_body(&format!("{}\n{line}", b.trim_end()));
        (id, v + 1, body)
    } else {
        {
            let id = crate::ids::new_id("note");
            let body = norm_body(&format!("# {day}\n\n{line}"));
            tx.execute(
                "INSERT INTO notes(id, title, slug, body_md, origin, daily_date, created_at, updated_at, created_by, current_version) \
                 VALUES (?1, ?2, ?3, ?4, 'daily', ?2, ?5, ?5, 'user', 1)",
                params![id, day, format!("daily-{day}"), body, now],
            )?;
            (id, 1, body)
        }
    };
    tx.execute(
        "INSERT INTO note_versions(note_id, version, title, body_md, body_hash, author, actor, via, diff_added, ledger_seq, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, 'human', 'quick_capture', 'editor', 1, ?6, ?7)",
        params![id, version, day, body, body_hash(&body).as_slice(), seq_i, now],
    )?;
    tx.execute(
        "UPDATE notes SET body_md = ?2, current_version = ?3, updated_at = ?4 WHERE id = ?1",
        params![id, body, version, now],
    )?;
    let mut file = None;
    if let Some(v) = vault_dir {
        let date: jiff::civil::Date = day
            .parse()
            .map_err(|_| Error::Invalid(format!("bad day {day}")))?;
        let path = daily_path(v, date);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
            if !dir.canonicalize()?.starts_with(v.canonicalize()?) {
                return Err(Error::Invalid(
                    "the daily note folder leaves the vault".into(),
                ));
            }
        }
        let old = std::fs::read(&path).unwrap_or_default();
        let mut text = cortex_verify::hash::normalize_bytes(&old);
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(line);
        text.push('\n');
        let tmp = path.with_extension("md.cortex-tmp");
        std::fs::write(&tmp, text.as_bytes())?;
        std::fs::rename(&tmp, &path)?;
        let rel = path
            .strip_prefix(v)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let file_body = norm_body(&crate::notes::vault::parse(&text).1);
        tx.execute(
            "UPDATE notes SET file_path = COALESCE(file_path, ?2), file_hash = ?3 WHERE id = ?1",
            params![id, rel, body_hash(&file_body).as_slice()],
        )?;
        file = Some(rel);
    }
    Ok((id, file))
}

/// Store one quick capture. Must run inside `BEGIN IMMEDIATE`. Redaction runs in the store path;
/// exclusion rules do not (an explicit single act, 04 §15.31).
pub fn capture(
    tx: &Connection,
    ledger: &Ledger<'_>,
    vault_dir: Option<&Path>,
    line: &str,
) -> Result<Captured> {
    let now = ledger.clock.now_ms();
    let at = format!("Sealed · {}", hhmm(now, &ledger.tz));
    match parse(line) {
        Intent::Entry(t) | Intent::Daily(t) if t.is_empty() => {
            Err(Error::Invalid("nothing to capture".into()))
        }
        Intent::NewNote(t) if t.is_empty() => {
            Err(Error::Invalid("a new note needs a title".into()))
        }
        Intent::Entry(t) => {
            let (id, seq) = store_line(
                tx,
                ledger,
                &t,
                None,
                json!({"client": "quick_capture"}),
                false,
            )?;
            Ok(Captured {
                kind: "entry".into(),
                record_id: Some(id),
                ledger_seq: Some(seq),
                note_id: None,
                file: None,
                confirmation: at,
            })
        }
        Intent::Daily(t) => {
            let day = ledger.day(now);
            let (id, seq) = store_line(
                tx,
                ledger,
                &t,
                None,
                json!({"client": "quick_capture", "daily_note": day}),
                false,
            )?;
            let line = format!("- {} {t}", hhmm(now, &ledger.tz));
            let (note, file) = append_daily(tx, vault_dir, &day, &line, seq, now)?;
            Ok(Captured {
                kind: "daily".into(),
                record_id: Some(id),
                ledger_seq: Some(seq),
                note_id: Some(note),
                file,
                confirmation: at,
            })
        }
        Intent::NewNote(title) => {
            let v = write::create(tx, ledger, &title, "", now)?;
            let note = v["id"].as_str().map(str::to_string);
            if let (Some(dir), Some(n)) = (vault_dir, &note) {
                write::write_file(tx, dir, n)?;
            }
            Ok(Captured {
                kind: "new_note".into(),
                record_id: None,
                ledger_seq: v["ledger_seq"].as_u64(),
                note_id: note,
                file: None,
                confirmation: at,
            })
        }
    }
}

/// A local speech-to-text engine (whisper.cpp). Tests use a scripted one.
pub trait Transcriber {
    /// The model's name for the record's meta (`ggml-base`).
    fn model(&self) -> &str;
    /// The words in a 16 kHz mono WAV file.
    fn transcribe(&self, wav: &Path) -> Result<String>;
}

/// whisper.cpp's command-line program (`whisper-cli`), started as a child process with a model
/// file; nothing goes over the network. Path and model come from the settings
/// (`capture.whisper_bin`, `capture.whisper_model`).
#[derive(Debug, Clone)]
pub struct WhisperCli {
    /// The program.
    pub bin: PathBuf,
    /// The model file (`ggml-base.bin`).
    pub model_file: PathBuf,
}

impl WhisperCli {
    /// From the settings; `None` when either path is missing or not a file.
    pub fn from_settings(conn: &Connection) -> Result<Option<Self>> {
        let get = |k: &str| -> Result<Option<PathBuf>> {
            Ok(crate::db::get_setting(conn, k)?
                .and_then(|v| v.as_str().map(PathBuf::from))
                .filter(|p| p.is_absolute() && p.is_file()))
        };
        Ok(get("capture.whisper_bin")?
            .zip(get("capture.whisper_model")?)
            .map(|(bin, model_file)| Self { bin, model_file }))
    }
}

impl Transcriber for WhisperCli {
    fn model(&self) -> &str {
        self.model_file
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("whisper")
    }
    fn transcribe(&self, wav: &Path) -> Result<String> {
        let out = std::process::Command::new(&self.bin)
            .arg("-m")
            .arg(&self.model_file)
            .arg("-f")
            .arg(wav)
            .args(["-nt", "-np", "-l", "auto"])
            .output()?;
        if !out.status.success() {
            return Err(Error::Invalid(
                "the transcription stopped with an error".into(),
            ));
        }
        Ok(String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" "))
    }
}

/// Whisper's known words on silence (04 §15.25) are not words of the person.
#[must_use]
pub fn is_hallucination(text: &str) -> bool {
    let t = text
        .trim()
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    t.is_empty()
        || [
            "thank you for watching",
            "thanks for watching",
            "you",
            "untertitel der amara.org-community",
        ]
        .contains(&t.as_str())
}

/// A spoken capture: the recording is sealed first (a file entry with its SHA-256), then the words
/// become a record that points to it. Without a transcriber only the recording is sealed.
pub fn capture_voice(
    tx: &Connection,
    ledger: &Ledger<'_>,
    wav: &Path,
    transcriber: Option<&dyn Transcriber>,
) -> Result<Captured> {
    let now = ledger.clock.now_ms();
    let bytes = std::fs::read(wav)?;
    let sha = hex::encode(sha2::Sha256::digest(&bytes));
    let (audio_id, audio_seq) = store_line(
        tx,
        ledger,
        &format!(
            "Voice capture · {} · sha256 {}",
            hhmm(now, &ledger.tz),
            &sha[..16]
        ),
        Some("file"),
        json!({"client": "quick_capture", "audio": {"sha256": sha, "bytes": bytes.len()}}),
        true,
    )?;
    let mut out = Captured {
        kind: "voice".into(),
        record_id: Some(audio_id.clone()),
        ledger_seq: Some(audio_seq),
        note_id: None,
        file: None,
        confirmation: format!("Sealed · {}", hhmm(now, &ledger.tz)),
    };
    let Some(t) = transcriber else {
        return Ok(out);
    };
    let words = t.transcribe(wav)?;
    let text = if is_hallucination(&words) {
        "[no speech]".to_string()
    } else {
        words
    };
    let (id, seq) = store_line(
        tx,
        ledger,
        &text,
        None,
        json!({"client": "quick_capture", "audio_of": audio_id, "transcribed_by": t.model()}),
        false,
    )?;
    out.record_id = Some(id);
    out.ledger_seq = Some(seq);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes_of_08_5_13() {
        assert_eq!(parse("note Buy milk"), Intent::Daily("Buy milk".into()));
        assert_eq!(parse("Note  Buy milk"), Intent::Daily("Buy milk".into()));
        assert_eq!(
            parse("new note Pricing ideas"),
            Intent::NewNote("Pricing ideas".into())
        );
        assert_eq!(
            parse("notebook idea"),
            Intent::Entry("notebook idea".into())
        );
        assert_eq!(hint("note x"), "Adds to today's daily note");
        assert_eq!(hint("new note x"), "Starts a new note");
        assert_eq!(hint("hello"), "Saved as an entry and sorted");
    }

    #[test]
    fn moment_formats() {
        assert_eq!(moment_to_strftime("YYYY-MM-DD"), "%Y-%m-%d");
        assert_eq!(
            moment_to_strftime("dddd, MMMM DD [Journal]"),
            "%A, %B %d Journal"
        );
    }

    #[test]
    fn silence_words_are_not_kept() {
        assert!(is_hallucination(" Thank you for watching! "));
        assert!(!is_hallucination("Call the printer about the poster"));
    }
}
