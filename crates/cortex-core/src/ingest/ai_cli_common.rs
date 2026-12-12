//! Helpers shared by the importers of the AI coding tools that keep their sessions on disk
//! (04 §15.2–15.6): the scan result with its warning counters and sub-source states, time parsing,
//! document sections (04 §2.1), the schema-less protobuf walk (04 §15.4) and safe file listing.
//!
//! Nothing here touches the database or the network.

use crate::ingest::Parsed;
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};

/// A line (or a small file) above this size is skipped with `W_LINE_TOO_LONG` (04 §15.1).
pub(crate) const MAX_LINE: usize = 32 * 1024 * 1024;
/// A whole-file JSON, markdown or protobuf source above this size is skipped with `W_FILE_TOO_LARGE`.
pub(crate) const MAX_FILE: u64 = 256 * 1024 * 1024;
/// Sections above this many characters are split at paragraph boundaries (04 §2.1).
const SECTION_MAX_CHARS: usize = 12_000;
/// Sections below this many characters merge with the next one (04 §2.1).
const SECTION_MIN_CHARS: usize = 200;
/// At most this many folder entries are visited by one listing.
const MAX_ENTRIES: usize = 200_000;

/// One sub-source of a source ("conversations" of Antigravity, "cascade" of Windsurf): a part that
/// can be unreadable while the rest of the source is brought in (04 §15.4, §13.2 `partial`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// Name of the sub-source (`conversations`, `brain`, `cascade`, `memories`, …).
    pub name: String,
    /// `ok` | `not_readable` | `readable_unmapped`.
    pub status: String,
    /// Error code of 04 §18 (`E_NOT_READABLE`), if any.
    pub code: Option<String>,
    /// Files that belong to this part.
    pub files: u64,
    /// Files of this part that could be read.
    pub readable: u64,
    /// Text for the hub (English UI text of the spec), if any.
    pub message: Option<String>,
}

/// What one scan of a file or folder produced: the conversations plus everything a parser has to
/// report honestly (04 §0 rule 4) — skipped units per warning code, unknown types, sub-source states.
#[derive(Debug, Clone, Default)]
pub struct Scan {
    /// Conversations and documents, oldest first where the source allows it.
    pub parsed: Vec<Parsed>,
    /// Warning and error codes of 04 §18 with their counts (`W_PARSE_UNIT`, `W_FORMAT_VARIANT`, …).
    pub warnings: BTreeMap<String, u64>,
    /// Units of a type the parser does not know (`source.stats.unknown_types`).
    pub unknown_types: u64,
    /// Sub-sources and whether they could be read.
    pub parts: Vec<Part>,
}

impl Scan {
    /// Count one warning.
    pub(crate) fn warn(&mut self, code: &str) {
        self.warn_n(code, 1);
    }

    /// Count a warning `n` times.
    pub(crate) fn warn_n(&mut self, code: &str, n: u64) {
        if n > 0 {
            *self.warnings.entry(code.to_string()).or_insert(0) += n;
        }
    }

    /// Add the counters of one file.
    pub(crate) fn absorb(&mut self, t: &Tally) {
        for (code, n) in &t.warnings {
            self.warn_n(code, *n);
        }
        self.unknown_types += t.unknown_types;
    }

    /// Number of messages over all conversations.
    #[must_use]
    pub fn message_count(&self) -> usize {
        self.parsed.iter().map(|p| p.messages.len()).sum()
    }

    /// State of the source after this scan (04 §13.2): `ok`, `partial` (something was read, a part
    /// was not) or `error` (nothing could be read).
    #[must_use]
    pub fn status(&self) -> &'static str {
        let unreadable = self.parts.iter().any(|p| p.status != "ok");
        match (self.message_count() > 0, unreadable) {
            (true, false) => "ok",
            (true, true) => "partial",
            (false, _) => "error",
        }
    }

    /// The error code of the source, if it has one: `E_NOT_READABLE` when a part is unreadable and
    /// nothing else was read, `E_FORMAT_EMPTY` when the source was recognised but empty (04 §0 rule 4).
    #[must_use]
    pub fn error_code(&self) -> Option<&'static str> {
        if self.message_count() > 0 {
            return None;
        }
        if self.parts.iter().any(|p| p.status == "not_readable") {
            Some("E_NOT_READABLE")
        } else {
            Some("E_FORMAT_EMPTY")
        }
    }

    /// Write the sub-source states into every conversation (`conv.meta.source`), so the plain
    /// `parse` result still carries them.
    pub(crate) fn stamp_parts(&mut self) {
        if self.parts.is_empty() {
            return;
        }
        let status = self.status();
        let parts: serde_json::Map<String, Value> = self
            .parts
            .iter()
            .map(|p| {
                (
                    p.name.clone(),
                    serde_json::json!({"status": p.status, "code": p.code, "files": p.files, "readable": p.readable}),
                )
            })
            .collect();
        for p in &mut self.parsed {
            ensure_object(&mut p.conv.meta);
            p.conv.meta["source"] = serde_json::json!({"status": status, "parts": parts});
        }
    }
}

/// Counters of one file; they end up in `conv.meta.warnings` / `conv.meta.unknown_types`.
#[derive(Debug, Clone, Default)]
pub(crate) struct Tally {
    pub(crate) warnings: BTreeMap<String, u64>,
    pub(crate) unknown_types: u64,
}

impl Tally {
    pub(crate) fn warn(&mut self, code: &str) {
        *self.warnings.entry(code.to_string()).or_insert(0) += 1;
    }

    /// Mark the file as drifted when more than 20 % of its units (and at least 50) are broken (04 §S2).
    pub(crate) fn check_drift(&mut self, units: u64, broken: u64) {
        if broken >= 50 && broken * 5 > units {
            self.warn("E_FORMAT_DRIFT");
        }
    }

    /// Write the counters into a conversation's meta.
    pub(crate) fn stamp(&self, meta: &mut Value) {
        ensure_object(meta);
        if !self.warnings.is_empty() {
            meta["warnings"] = serde_json::json!(self.warnings);
        }
        if self.unknown_types > 0 {
            meta["unknown_types"] = serde_json::json!(self.unknown_types);
        }
    }
}

/// Make sure a meta value is a JSON object (the default of the structs is `null`).
pub(crate) fn ensure_object(meta: &mut Value) {
    if !meta.is_object() {
        *meta = serde_json::json!({});
    }
}

/// Parse an RFC 3339 time. Returns ms since epoch (UTC) and the original numeric offset, if the
/// source wrote one (`meta.tz`, 04 §8.4). A trailing `Z` gives no offset.
pub(crate) fn rfc3339(s: &str) -> Option<(i64, Option<String>)> {
    let s = s.trim();
    let t: jiff::Timestamp = s.parse().ok()?;
    let b = s.as_bytes();
    let tz = (b.len() > 6
        && matches!(b[b.len() - 6], b'+' | b'-')
        && b[b.len() - 3] == b':'
        && s.is_char_boundary(b.len() - 6))
    .then(|| s[b.len() - 6..].to_string());
    Some((t.as_millisecond(), tz))
}

/// A time that the source wrote as a number (seconds or milliseconds since epoch) or as RFC 3339 text.
pub(crate) fn epoch_ms(v: &Value) -> Option<(i64, Option<String>)> {
    match v {
        Value::Number(n) => {
            let x = n.as_i64().or_else(|| {
                n.as_f64().and_then(|f| {
                    #[allow(
                        clippy::cast_possible_truncation,
                        reason = "a time in ms fits i64; non-finite values are filtered"
                    )]
                    (f.is_finite() && f.abs() < 9.0e15).then(|| f.round() as i64)
                })
            })?;
            if x <= 0 {
                return None;
            }
            // Below 10^11 the number is seconds (10^11 ms is 1973, 10^11 s is the year 5138).
            Some((if x < 100_000_000_000 { x * 1000 } else { x }, None))
        }
        Value::String(s) => rfc3339(s).or_else(|| {
            s.trim()
                .parse::<i64>()
                .ok()
                .and_then(|x| epoch_ms(&Value::from(x)))
        }),
        _ => None,
    }
}

/// Modification time of a file in ms.
pub(crate) fn mtime_ms(path: &Path) -> Option<i64> {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| jiff::Timestamp::try_from(t).ok())
        .map(jiff::Timestamp::as_millisecond)
}

/// Read a file whole unless it is larger than `max` (`Ok(None)`).
pub(crate) fn read_capped(path: &Path, max: u64) -> std::io::Result<Option<Vec<u8>>> {
    let f = std::fs::File::open(path)?;
    if f.metadata()?.len() > max {
        return Ok(None);
    }
    let mut buf = Vec::new();
    f.take(max + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > max {
        return Ok(None);
    }
    Ok(Some(buf))
}

/// The first `n` bytes of a file (for content checks during sniffing).
pub(crate) fn head(path: &Path, n: u64) -> Vec<u8> {
    let mut buf = Vec::new();
    if let Ok(f) = std::fs::File::open(path) {
        // A short read only makes the sniff less sure.
        let _ = f.take(n).read_to_end(&mut buf);
    }
    buf
}

/// Every file under `root` down to `max_depth` folders for which `keep` says yes, sorted by path.
/// Symlinks are never followed (a link must not lead the import out of the chosen folder).
pub(crate) fn files_under(
    root: &Path,
    max_depth: u8,
    keep: &dyn Fn(&Path) -> bool,
) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut seen = 0usize;
    let mut stack = vec![(root.to_path_buf(), 0u8)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            seen += 1;
            if seen > MAX_ENTRIES {
                out.sort();
                return out;
            }
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            let p = e.path();
            if ft.is_dir() {
                if depth < max_depth {
                    stack.push((p, depth + 1));
                }
            } else if ft.is_file() && keep(&p) {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// Up to `limit` files under `root` (down to `max_depth` folders) for which `keep` says yes; gives
/// up after 20,000 entries. For sniffing a folder whose files lie deeper than the sniff listing.
pub(crate) fn some_files(
    root: &Path,
    max_depth: u8,
    limit: usize,
    keep: &dyn Fn(&Path) -> bool,
) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut seen = 0usize;
    let mut stack = vec![(root.to_path_buf(), 0u8)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for e in entries {
            seen += 1;
            if seen > 20_000 || out.len() >= limit {
                return out;
            }
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            let p = e.path();
            if ft.is_dir() {
                if depth < max_depth {
                    stack.push((p, depth + 1));
                }
            } else if ft.is_file() && keep(&p) {
                out.push(p);
            }
        }
    }
    out
}

/// The best confidence a content check gives over a few files of a folder.
pub(crate) fn best_of(files: &[PathBuf], check: &dyn Fn(&[u8]) -> Option<f32>) -> Option<f32> {
    files
        .iter()
        .filter_map(|f| check(&head(f, 64 * 1024)))
        .fold(None, |best: Option<f32>, c| {
            Some(best.map_or(c, |b| b.max(c)))
        })
}

/// Callback of [`for_each_line`]: line number, the line (or `None` when over-long), terminated?
pub(crate) type LineFn<'a> = dyn FnMut(u64, Option<&[u8]>, bool) + 'a;

/// Call `f` for every line of a file with its 1-based number: `Some(bytes)` (without the line end)
/// and whether the line was terminated, or `None` for a line above [`MAX_LINE`] (never buffered whole).
pub(crate) fn for_each_line(path: &Path, f: &mut LineFn<'_>) -> std::io::Result<()> {
    use std::io::BufRead as _;
    let mut r = std::io::BufReader::new(std::fs::File::open(path)?);
    let mut no = 0u64;
    let mut buf = Vec::new();
    loop {
        buf.clear();
        let n = (&mut r)
            .take(MAX_LINE as u64 + 1)
            .read_until(b'\n', &mut buf)?;
        if n == 0 {
            return Ok(());
        }
        no += 1;
        let complete = buf.ends_with(b"\n");
        if !complete && buf.len() > MAX_LINE {
            loop {
                let avail = r.fill_buf()?;
                if avail.is_empty() {
                    break;
                }
                if let Some(p) = avail.iter().position(|b| *b == b'\n') {
                    r.consume(p + 1);
                    break;
                }
                let l = avail.len();
                r.consume(l);
            }
            f(no, None, true);
            continue;
        }
        if complete {
            buf.pop();
            if buf.ends_with(b"\r") {
                buf.pop();
            }
        }
        f(no, Some(&buf), complete);
    }
}

/// File name as text.
pub(crate) fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Whether the extension of a path equals `ext` (ASCII case-insensitive).
pub(crate) fn has_ext(path: &Path, ext: &str) -> bool {
    path.extension()
        .is_some_and(|x| x.to_string_lossy().eq_ignore_ascii_case(ext))
}

/// Path relative to `root` with `/` separators (the path itself when it is not below `root`).
pub(crate) fn rel(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// One line for a tool call: `<name>: <command or short form>` (04 §15.2, as for Claude Code).
pub(crate) fn tool_line(name: &str, args: &Value) -> String {
    const KEYS: &[&str] = &[
        "command",
        "cmd",
        "file_path",
        "absolute_path",
        "path",
        "pattern",
        "url",
        "query",
        "prompt",
        "description",
        "input",
    ];
    let main = KEYS.iter().find_map(|k| match args.get(*k) {
        Some(Value::String(s)) if !s.trim().is_empty() => Some(s.clone()),
        Some(Value::Array(a)) if !a.is_empty() => Some(
            a.iter()
                .map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_string))
                .collect::<Vec<_>>()
                .join(" "),
        ),
        _ => None,
    });
    match (main, args) {
        (Some(m), _) => format!("{name}: {m}"),
        (None, Value::Null) => name.to_string(),
        (None, Value::String(s)) if s.trim().is_empty() => name.to_string(),
        (None, Value::String(s)) => format!("{name}: {s}"),
        (None, other) => format!("{name}: {other}"),
    }
}

/// Arguments of a tool call that the source may store as a JSON string or as a JSON value.
pub(crate) fn json_or_text(v: Option<&Value>) -> Value {
    match v {
        Some(Value::String(s)) => {
            serde_json::from_str::<Value>(s).unwrap_or_else(|_| Value::String(s.clone()))
        }
        Some(other) => other.clone(),
        None => Value::Null,
    }
}

/// Oldest conversation first (04 §0 rule 7); conversations without any claimed time keep their place
/// at the end.
pub(crate) fn sort_oldest_first(parsed: &mut [Parsed]) {
    parsed.sort_by_key(|p| {
        p.messages
            .iter()
            .filter_map(|m| m.claimed_at_ms)
            .min()
            .unwrap_or(i64::MAX)
    });
}

/// Keys found in the head of a JSON text: those of the root object, or — for a root array — those
/// of its first element. Returns the root bracket with the keys. Works on a cut-off head, so a
/// sniffer can tell shapes apart without parsing the file.
pub(crate) fn json_head_keys(text: &str) -> Option<(char, Vec<String>)> {
    let t = text.trim_start();
    let root = t.chars().next().filter(|c| matches!(c, '{' | '['))?;
    let key_depth = if root == '{' { 1 } else { 2 };
    let mut depth = 0i32;
    let mut keys = Vec::new();
    let mut in_str = false;
    let mut esc = false;
    let mut cur = String::new();
    let mut last: Option<String> = None;
    for c in t.chars() {
        if in_str {
            if esc {
                esc = false;
                cur.push(c);
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
                last = Some(std::mem::take(&mut cur));
            } else {
                cur.push(c);
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            ':' => {
                if let Some(k) = last.take().filter(|_| depth == key_depth) {
                    keys.push(k);
                }
            }
            '{' | '[' => {
                depth += 1;
                last = None;
            }
            '}' | ']' => {
                depth -= 1;
                last = None;
                if depth == 0 || (root == '[' && depth == 1) {
                    break;
                }
            }
            c if c.is_whitespace() => {}
            _ => last = None,
        }
    }
    Some((root, keys))
}

/// Eight hex characters of the SHA-256 of a text. Appended to the dedupe key of sources that
/// rewrite a message in place (same id, new text): only then is the record hash new, and the
/// pipeline finds the earlier record by its id and stores a new version (04 §6.1, §6.3).
pub(crate) fn sha8(text: &str) -> String {
    hex::encode(&cortex_verify::hash::sha256(text.as_bytes())[..4])
}

/// First characters of a text as a fallback title. Titles do not pass through the pipeline's
/// redaction (04 §S7 works on record text), so secrets are replaced here, before the cut.
pub(crate) fn title_from(text: &str) -> String {
    clean_title(text).chars().take(80).collect()
}

/// A title of the source with secrets replaced by their placeholders.
pub(crate) fn clean_title(title: &str) -> String {
    crate::redact::redact(title.trim(), &std::collections::HashSet::<[u8; 32]>::new()).text
}

/// One section of a document (04 §2.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Section {
    /// Section key: heading path + occurrence index (`Plan/Steps#1`), `_` before the first heading;
    /// pieces of a split section get `~2`, `~3` ….
    pub(crate) key: String,
    /// Heading path (`meta.section_path`).
    pub(crate) path: Vec<String>,
    /// Text of the section, heading line included.
    pub(crate) text: String,
}

/// Split markdown into sections (04 §2.1): one per heading of level 1–3 with its content up to the
/// next heading of level 1–3; sections under 200 characters merge with the following one; sections
/// over 12,000 characters are split at paragraph boundaries. Headings inside fenced code do not count.
pub(crate) fn md_sections(body: &str) -> Vec<Section> {
    let mut raw: Vec<Section> = Vec::new();
    let mut path: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut cur_key = "_".to_string();
    let mut cur_path: Vec<String> = Vec::new();
    let mut seen: BTreeMap<String, u32> = BTreeMap::new();
    let mut fence: Option<char> = None;
    for line in body.lines() {
        let trimmed = line.trim_start();
        if let Some(c) = ['`', '~']
            .into_iter()
            .find(|c| trimmed.starts_with(&c.to_string().repeat(3)))
        {
            match fence {
                None => fence = Some(c),
                Some(open) if open == c => fence = None,
                Some(_) => {}
            }
        }
        let level = line.chars().take_while(|c| *c == '#').count();
        if fence.is_none() && (1..=3).contains(&level) && line[level..].starts_with(' ') {
            if !cur.trim().is_empty() {
                raw.push(Section {
                    key: cur_key.clone(),
                    path: cur_path.clone(),
                    text: cur.trim().to_string(),
                });
            }
            cur.clear();
            path.truncate(level - 1);
            path.push(
                line[level..]
                    .trim()
                    .trim_end_matches('#')
                    .trim()
                    .to_string(),
            );
            let base = path.join("/");
            let n = seen.entry(base.clone()).or_insert(0);
            *n += 1;
            cur_key = format!("{base}#{n}");
            cur_path.clone_from(&path);
        }
        cur.push_str(line);
        cur.push('\n');
    }
    if !cur.trim().is_empty() {
        raw.push(Section {
            key: cur_key,
            path: cur_path,
            text: cur.trim().to_string(),
        });
    }
    let mut merged: Vec<Section> = Vec::new();
    let mut carry: Option<Section> = None;
    for s in raw {
        let s = match carry.take() {
            Some(mut c) => {
                c.text.push_str("\n\n");
                c.text.push_str(&s.text);
                c
            }
            None => s,
        };
        if s.text.chars().count() < SECTION_MIN_CHARS {
            carry = Some(s);
        } else {
            merged.push(s);
        }
    }
    merged.extend(carry);
    let mut out = Vec::new();
    for s in merged {
        if s.text.chars().count() <= SECTION_MAX_CHARS {
            out.push(s);
            continue;
        }
        for (i, piece) in split_long(&s.text).into_iter().enumerate() {
            out.push(Section {
                key: if i == 0 {
                    s.key.clone()
                } else {
                    format!("{}~{}", s.key, i + 1)
                },
                path: s.path.clone(),
                text: piece,
            });
        }
    }
    out
}

/// Split an over-long section at paragraph boundaries, then at lines, then hard (04 §2.1).
fn split_long(text: &str) -> Vec<String> {
    let mut units: Vec<String> = Vec::new();
    for para in text.split("\n\n") {
        if para.chars().count() <= SECTION_MAX_CHARS {
            units.push(para.to_string());
            continue;
        }
        for line in para.split('\n') {
            let chars: Vec<char> = line.chars().collect();
            if chars.len() <= SECTION_MAX_CHARS {
                units.push(line.to_string());
            } else {
                units.extend(
                    chars
                        .chunks(SECTION_MAX_CHARS)
                        .map(|c| c.iter().collect::<String>()),
                );
            }
        }
    }
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut cur_len = 0usize;
    for u in units {
        let n = u.chars().count();
        if cur_len > 0 && cur_len + n + 2 > SECTION_MAX_CHARS {
            out.push(std::mem::take(&mut cur));
            cur_len = 0;
        }
        if cur_len > 0 {
            cur.push_str("\n\n");
            cur_len += 2;
        }
        cur.push_str(&u);
        cur_len += n;
    }
    if !cur.trim().is_empty() {
        out.push(cur);
    }
    out
}

/// First level-1 heading of a markdown text.
pub(crate) fn first_heading(body: &str) -> Option<String> {
    body.lines()
        .find_map(|l| l.strip_prefix("# "))
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
}

/// Schema-less protobuf walk (04 §15.4): if `bytes` is one well-formed protobuf message, return the
/// UTF-8 strings longer than 20 characters found in it (nested messages included). `None` when the
/// bytes are not a protobuf message — encrypted or compressed data practically never is.
#[must_use]
pub fn pb_strings(bytes: &[u8]) -> Option<Vec<String>> {
    let mut out = Vec::new();
    if bytes.is_empty() || !pb_walk(bytes, 0, &mut out) {
        return None;
    }
    Some(out)
}

fn pb_varint(b: &[u8], i: &mut usize) -> Option<u64> {
    let mut v = 0u64;
    for shift in 0..10u32 {
        let byte = *b.get(*i)?;
        *i += 1;
        v |= u64::from(byte & 0x7f) << (shift * 7);
        if byte & 0x80 == 0 {
            return Some(v);
        }
    }
    None
}

fn pb_text(p: &[u8]) -> Option<String> {
    let s = std::str::from_utf8(p).ok()?;
    (!s.is_empty()
        && s.chars()
            .all(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t')))
    .then(|| s.to_string())
}

fn pb_walk(b: &[u8], depth: u8, out: &mut Vec<String>) -> bool {
    let mut i = 0usize;
    while i < b.len() {
        let Some(tag) = pb_varint(b, &mut i) else {
            return false;
        };
        let field = tag >> 3;
        if field == 0 || field > 536_870_911 {
            return false;
        }
        match tag & 7 {
            0 => {
                if pb_varint(b, &mut i).is_none() {
                    return false;
                }
            }
            1 => i += 8,
            5 => i += 4,
            2 => {
                let Some(len) = pb_varint(b, &mut i).and_then(|l| usize::try_from(l).ok()) else {
                    return false;
                };
                let Some(end) = i.checked_add(len).filter(|e| *e <= b.len()) else {
                    return false;
                };
                let payload = &b[i..end];
                i = end;
                let mut inner = Vec::new();
                if depth < 8
                    && !payload.is_empty()
                    && pb_walk(payload, depth + 1, &mut inner)
                    && !inner.is_empty()
                {
                    out.append(&mut inner);
                } else if let Some(s) = pb_text(payload) {
                    if s.chars().count() > 20 {
                        out.push(s);
                    }
                }
            }
            _ => return false, // groups (3, 4) and unknown wire types
        }
        if i > b.len() {
            return false;
        }
    }
    true
}

/// Readability of a set of protobuf files (04 §15.4): how many of them yield at least one string.
pub(crate) fn pb_readable(files: &[PathBuf]) -> u64 {
    files
        .iter()
        .filter(|f| {
            read_capped(f, MAX_FILE)
                .ok()
                .flatten()
                .and_then(|b| pb_strings(&b))
                .is_some_and(|s| !s.is_empty())
        })
        .count() as u64
}

/// The part describing a folder of protobuf chats: `not_readable` (`E_NOT_READABLE`) when under half
/// of the files yield text, else `readable_unmapped` — text is there, but without the schema nobody
/// can say who spoke, so nothing is imported from it and the case is shown (`W_FORMAT_VARIANT`).
pub(crate) fn pb_part(name: &str, files: &[PathBuf], not_readable_text: &str) -> Part {
    let readable = pb_readable(files);
    let total = files.len() as u64;
    if readable * 2 < total || readable == 0 {
        Part {
            name: name.to_string(),
            status: "not_readable".into(),
            code: Some("E_NOT_READABLE".into()),
            files: total,
            readable,
            message: Some(not_readable_text.to_string()),
        }
    } else {
        Part {
            name: name.to_string(),
            status: "readable_unmapped".into(),
            code: Some("W_FORMAT_VARIANT".into()),
            files: total,
            readable,
            message: None,
        }
    }
}

/// A document (markdown file) as one conversation with one message per section (04 §2.1).
/// `speaker`/`author`/`kind` are the same for all sections; the claimed time is the file's `mtime`.
pub(crate) struct Doc<'a> {
    /// Stable id of the document.
    pub(crate) external_id: String,
    /// The file.
    pub(crate) path: &'a Path,
    /// Value for `meta.path` (relative, readable).
    pub(crate) rel: String,
    /// `user` | `assistant`.
    pub(crate) speaker: &'a str,
    /// `human` | `machine`.
    pub(crate) author: &'a str,
    /// `plan` | `fact`.
    pub(crate) kind: &'a str,
}

/// Read a markdown document into sections. `Ok(None)`: the file is too large (`W_FILE_TOO_LARGE`).
pub(crate) fn read_doc(d: &Doc<'_>) -> std::io::Result<Option<Parsed>> {
    let Some(raw) = read_capped(d.path, MAX_LINE as u64)? else {
        return Ok(None);
    };
    let text = cortex_verify::hash::normalize_bytes(&raw);
    let at = mtime_ms(d.path);
    let title = first_heading(&text).map_or_else(
        || {
            d.path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        },
        |t| clean_title(&t),
    );
    let conv = crate::ingest::NormConversation {
        external_id: d.external_id.clone(),
        title: Some(title),
        meta: serde_json::json!({"path": d.rel}),
        ..crate::ingest::NormConversation::default()
    };
    let mut messages = Vec::new();
    for s in md_sections(&text) {
        let extra = sha8(&s.text);
        messages.push(crate::ingest::NormMessage {
            external_id: format!("{}#{}", d.external_id, s.key),
            part: 0,
            speaker: d.speaker.to_string(),
            author: d.author.to_string(),
            claimed_at_ms: at,
            text: s.text,
            kind_hint: Some(d.kind.to_string()),
            meta: serde_json::json!({
                "section_key": s.key,
                "section_path": s.path,
                "claimed_at_from": "mtime",
            }),
            is_file: true,
            dedupe_extra: Some(extra),
            ..crate::ingest::NormMessage::default()
        });
    }
    Ok(Some(Parsed { conv, messages }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pb_field(field: u32, payload: &[u8]) -> Vec<u8> {
        let mut v = vec![u8::try_from((field << 3) | 2).unwrap_or(0)];
        v.push(u8::try_from(payload.len()).unwrap_or(0));
        v.extend_from_slice(payload);
        v
    }

    #[test]
    fn protobuf_strings_are_found_in_nested_messages() {
        let inner = pb_field(1, b"Why does the merge loop skip the last row?");
        let mut msg = pb_field(2, &inner);
        msg.extend_from_slice(&[0x08, 0x96, 0x01]); // field 1, varint 150
        msg.extend(pb_field(3, b"short"));
        let found = pb_strings(&msg).unwrap_or_default();
        assert_eq!(
            found,
            vec!["Why does the merge loop skip the last row?".to_string()]
        );
    }

    #[test]
    fn noise_is_not_protobuf() {
        assert_eq!(pb_strings(&[0xff; 64]), None);
        assert_eq!(pb_strings(&[]), None);
        assert_eq!(pb_strings(&[0x0b, 0x01]), None, "group wire type");
        assert_eq!(pb_strings(&[0x0a, 0x7f, 0x41]), None, "length past the end");
    }

    #[test]
    fn times_keep_their_offset() {
        assert_eq!(
            rfc3339("2026-03-03T21:14:05+01:00"),
            Some((1_772_568_845_000, Some("+01:00".into())))
        );
        assert_eq!(
            rfc3339("2026-03-03T20:14:05.000Z"),
            Some((1_772_568_845_000, None))
        );
        assert_eq!(rfc3339("yesterday"), None);
        assert_eq!(
            epoch_ms(&serde_json::json!(1_772_568_845)),
            Some((1_772_568_845_000, None))
        );
        assert_eq!(
            epoch_ms(&serde_json::json!(1_772_568_845_000_i64)),
            Some((1_772_568_845_000, None))
        );
        assert_eq!(epoch_ms(&serde_json::json!(0)), None);
    }

    #[test]
    fn sections_merge_small_and_split_large() {
        let small = "# A\n\none\n\n## B\n\ntwo\n";
        let s = md_sections(small);
        assert_eq!(s.len(), 1, "both under 200 characters");
        assert_eq!(s[0].key, "A#1");
        let para = "word ".repeat(1_000); // 5,000 characters
        let big = format!("# Big\n\n{para}\n\n{para}\n\n{para}\n\n## Next\n\n{para}\n");
        let s = md_sections(&big);
        assert_eq!(
            s.iter().map(|x| x.key.as_str()).collect::<Vec<_>>(),
            vec!["Big#1", "Big#1~2", "Big/Next#1"]
        );
        assert!(s.iter().all(|x| x.text.chars().count() <= 12_000));
        let fenced = format!("# Top\n\n{para}\n\n```\n# not a heading\n```\n");
        assert_eq!(md_sections(&fenced).len(), 1);
    }

    #[test]
    fn head_keys_of_objects_and_first_array_elements() {
        let (root, keys) = json_head_keys(r#" {"a": {"x": 1}, "b": "v:w", "c": [{"y": 2}], "d"#)
            .unwrap_or_default();
        assert_eq!(
            (root, keys),
            ('{', vec!["a".into(), "b".into(), "c".into()])
        );
        let (root, keys) =
            json_head_keys(r#"[{"role": "user", "parts": [{"text": "t"}]}, {"other": 1}]"#)
                .unwrap_or_default();
        assert_eq!((root, keys), ('[', vec!["role".into(), "parts".into()]));
        assert_eq!(json_head_keys("plain text"), None);
    }

    #[test]
    fn tool_lines_read_like_commands() {
        assert_eq!(
            tool_line(
                "shell",
                &serde_json::json!({"command": ["cargo", "test", "merge"]})
            ),
            "shell: cargo test merge"
        );
        assert_eq!(
            tool_line("read", &serde_json::json!({"path": "src/lib.rs"})),
            "read: src/lib.rs"
        );
        assert_eq!(tool_line("noop", &Value::Null), "noop");
    }
}
