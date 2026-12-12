//! Plain files (04 §15.0 row 29): `.txt`, `.rtf` and local `.html` documents, one conversation per
//! file. This module also holds what all file importers share: decoding, document identity, dates
//! without a zone, whose words a source holds, and the sectioning of 04 §2.1.

use super::{NormConversation, NormMessage, Parsed, Sniff};
use crate::error::Result;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// `sources.kind` (04 §15.0).
pub const KIND: &str = "text";
/// Dedupe family of the kind (`source_kinds.family`).
pub const FAMILY: &str = "files";
/// Goes to `records.meta.pv`.
pub const PARSER_VERSION: u32 = 1;

/// A file is read up to this size; the rest is cut with `W_FILE_TOO_LARGE` (04 §15.10).
pub(crate) const MAX_FILE: u64 = 5 * 1024 * 1024;
/// Sections under this length merge with the next one (04 §2.1).
const MIN_SECTION: usize = 200;
/// Sections over this length are split at paragraph boundaries (04 §2.1).
const MAX_SECTION: usize = 12_000;

/// Whose words a note source holds — the hub's question of 04 §13.3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Whose {
    /// "Mine – I wrote these myself": `user` / `human`.
    Mine,
    /// "Mixed": `user` / `human`, sections that name a source become `other` / `quoted`.
    Mixed,
    /// "Someone else's": `other` / `quoted`.
    Others,
}

impl Whose {
    /// The value of `sources.whose_words`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Whose::Mine => "mine",
            Whose::Mixed => "mixed",
            Whose::Others => "others",
        }
    }
}

/// What is decided outside a file parser before it runs: the hub's answers, the person's names,
/// the zone for dates without one, and the bindings to the helpers of 04 §1.1. Every field has a
/// neutral default, so `parse(path)` works without any of them.
#[derive(Clone, Default)]
pub struct FileOptions<'a> {
    /// Answer to "Whose words are these?"; `None` = the default of the kind.
    pub whose: Option<Whose>,
    /// Zone for dates that carry none (04 §8.4); `None` = the zone of this Mac.
    pub tz: Option<jiff::tz::TimeZone>,
    /// "Names you write under" (04 §15.15), compared with document authors.
    pub identity_names: Vec<String>,
    /// Text recognition for images and scanned PDF pages; `None` = not available.
    pub ocr: Option<&'a dyn super::image::Ocr>,
    /// Page text from a helper (`PDFKit`); `None` = the built-in reader.
    pub pdf_text: Option<&'a dyn super::pdf::PageText>,
    /// When a web page was fetched (ms); `None` = the saved file's modification time.
    pub fetched_at_ms: Option<i64>,
    /// Column choice of the CSV assistant; `None` = the suggestion.
    pub csv: Option<super::csv::Mapping>,
    /// Files that moved since their first import: `(path now, path at first import)`. A document
    /// keeps the id of its first path (04 §6.2), so a rename or move brings no new records.
    pub moved_from: Vec<(PathBuf, PathBuf)>,
}

impl std::fmt::Debug for FileOptions<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileOptions")
            .field("whose", &self.whose)
            .field("identity_names", &self.identity_names.len())
            .field("ocr", &self.ocr.is_some())
            .field("pdf_text", &self.pdf_text.is_some())
            .finish_non_exhaustive()
    }
}

impl FileOptions<'_> {
    /// The zone for dates without one, and its name for `meta.tz_assumed`.
    pub(crate) fn zone(&self) -> (jiff::tz::TimeZone, String) {
        let tz = self.tz.clone().unwrap_or_else(jiff::tz::TimeZone::system);
        let name = tz.iana_name().unwrap_or("local").to_string();
        (tz, name)
    }

    /// The path a file's identity comes from: where it was first imported.
    pub(crate) fn identity_path(&self, path: &Path) -> PathBuf {
        let now = absolute(path);
        self.moved_from
            .iter()
            .find(|(current, _)| absolute(current) == now)
            .map_or(now, |(_, first)| absolute(first))
    }
}

// ---------------------------------------------------------------------------------------------
// Decoding and identity
// ---------------------------------------------------------------------------------------------

const CP1252_HIGH: [char; 32] = [
    '\u{20AC}', '\u{81}', '\u{201A}', '\u{192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{2C6}', '\u{2030}', '\u{160}', '\u{2039}', '\u{152}', '\u{8D}', '\u{17D}', '\u{8F}',
    '\u{90}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{2DC}', '\u{2122}', '\u{161}', '\u{203A}', '\u{153}', '\u{9D}', '\u{17E}', '\u{178}',
];

/// One Windows-1252 byte as a character.
pub(crate) fn cp1252(b: u8) -> char {
    if (0x80..0xA0).contains(&b) {
        CP1252_HIGH[usize::from(b - 0x80)]
    } else {
        char::from(b)
    }
}

fn utf16(raw: &[u8], little: bool) -> String {
    let units = raw.as_chunks::<2>().0.iter().map(|pair| {
        if little {
            u16::from_le_bytes(*pair)
        } else {
            u16::from_be_bytes(*pair)
        }
    });
    char::decode_utf16(units)
        .map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

/// Bytes to text (04 §15.28): a byte order mark decides; otherwise UTF-8, and when that fails
/// Windows-1252. Returns the text and the name of the encoding that was used.
pub(crate) fn decode(raw: &[u8]) -> (String, &'static str) {
    if let Some(rest) = raw.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return (String::from_utf8_lossy(rest).into_owned(), "utf-8");
    }
    if let Some(rest) = raw.strip_prefix(&[0xFF, 0xFE]) {
        return (utf16(rest, true), "utf-16le");
    }
    if let Some(rest) = raw.strip_prefix(&[0xFE, 0xFF]) {
        return (utf16(rest, false), "utf-16be");
    }
    match std::str::from_utf8(raw) {
        Ok(s) => (s.to_string(), "utf-8"),
        // a file cut at the size limit may end inside a character: that is still UTF-8
        Err(e) if e.error_len().is_none() && raw.len() - e.valid_up_to() < 4 => (
            String::from_utf8_lossy(&raw[..e.valid_up_to()]).into_owned(),
            "utf-8",
        ),
        Err(_) => (raw.iter().map(|b| cp1252(*b)).collect(), "windows-1252"),
    }
}

/// SHA-256 as lowercase hex.
pub(crate) fn sha_hex(raw: &[u8]) -> String {
    hex::encode(cortex_verify::hash::sha256(raw))
}

/// SHA-256 (lowercase hex) and size of a file, read in pieces so that a large file is never held
/// in memory.
pub(crate) fn sha_file(path: &Path) -> std::io::Result<(String, u64)> {
    use sha2::Digest as _;
    use std::io::Read as _;
    let mut file = std::fs::File::open(path)?;
    let mut hash = sha2::Sha256::new();
    let mut buf = vec![0_u8; 64 * 1024];
    let mut size = 0_u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        size += n as u64;
    }
    Ok((hex::encode(hash.finalize()), size))
}

/// The first eight hex characters of the SHA-256 of a text (`sha8` of 04 §6.1).
pub(crate) fn sha8(text: &str) -> String {
    hex::encode(&cortex_verify::hash::sha256(text.as_bytes())[..4])
}

/// The path made absolute without touching the file system.
pub(crate) fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Stable document id of a file without one of its own: `sha256(absolute path)` (04 §6.2).
pub(crate) fn doc_id(path: &Path) -> String {
    sha_hex(absolute(path).to_string_lossy().as_bytes())
}

/// Creation and modification time of a file in ms, where the file system knows them.
pub(crate) fn file_times(path: &Path) -> (Option<i64>, Option<i64>) {
    let ms = |t: std::io::Result<std::time::SystemTime>| {
        t.ok()
            .and_then(|t| jiff::Timestamp::try_from(t).ok())
            .map(jiff::Timestamp::as_millisecond)
    };
    match std::fs::metadata(path) {
        Ok(m) => (ms(m.created()), ms(m.modified())),
        Err(_) => (None, None),
    }
}

/// Read a file up to `max` bytes; the flag says whether it was cut.
pub(crate) fn read_capped(path: &Path, max: u64) -> std::io::Result<(Vec<u8>, bool)> {
    use std::io::Read as _;
    let f = std::fs::File::open(path)?;
    let mut buf = Vec::new();
    f.take(max.saturating_add(1)).read_to_end(&mut buf)?;
    let cut = buf.len() as u64 > max;
    if cut {
        buf.truncate(usize::try_from(max).unwrap_or(usize::MAX));
    }
    Ok((buf, cut))
}

/// Count a warning code in `meta.warnings` (04 §18: collected per code).
pub(crate) fn warn(meta: &mut Value, code: &str) {
    let n = meta
        .pointer(&format!("/warnings/{code}"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    meta["warnings"][code] = json!(n + 1);
}

/// Lowercased extension of a path.
pub(crate) fn ext(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// File name without its extension.
pub(crate) fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The files a parser takes from `root`: the file itself, or every file below the folder with one
/// of `exts`, oldest first (04 §0 rule 7). Symlinks, hidden folders and `node_modules` are not
/// entered.
pub(crate) fn collect_files(root: &Path, exts: &[&str]) -> Vec<PathBuf> {
    if !root.is_dir() {
        return vec![root.to_path_buf()];
    }
    let mut out = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0_u8)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            let name = e.file_name().to_string_lossy().into_owned();
            if ft.is_symlink() || name.starts_with('.') {
                continue;
            }
            if ft.is_dir() {
                if name != "node_modules" && depth < 32 {
                    stack.push((e.path(), depth + 1));
                }
            } else if exts.contains(&ext(&e.path()).as_str()) {
                out.push(e.path());
            }
        }
    }
    out.sort_by_key(|p| (file_times(p).1, p.clone()));
    out
}

/// Run a one-file parser over a file or a folder. A file given directly must parse; inside a
/// folder a file that cannot be read becomes a document without records that names the reason
/// (`meta.error`), and the walk goes on.
pub(crate) fn each_file(
    root: &Path,
    exts: &[&str],
    opts: &FileOptions<'_>,
    parse_one: &dyn Fn(&Path) -> Result<Parsed>,
) -> Result<Vec<Parsed>> {
    let folder = std::fs::metadata(root)?.is_dir();
    let mut out = Vec::new();
    for file in collect_files(root, exts) {
        match parse_one(&file) {
            Ok(parsed) => out.push(parsed),
            Err(e) if folder => {
                let mut conv = file_conversation(&file, opts, None, "", None);
                let kind = if matches!(e, crate::Error::Io(_)) {
                    "transient"
                } else {
                    "permanent"
                };
                conv.meta["error"] =
                    json!({"code": "E_NOT_READABLE", "kind": kind, "detail": e.to_string()});
                out.push(Parsed {
                    conv,
                    messages: Vec::new(),
                });
            }
            Err(e) => return Err(e),
        }
    }
    Ok(out)
}

/// Note the parser version on every document (`conversations.meta.pv`); the pipeline copies it to
/// `records.meta.pv`.
pub(crate) fn versioned(mut parsed: Vec<Parsed>, version: u32) -> Vec<Parsed> {
    for p in &mut parsed {
        p.conv.meta["pv"] = json!(version);
    }
    parsed
}

/// The error for a file that is not what its parser reads.
pub(crate) fn not_a(what: &str) -> crate::Error {
    crate::Error::Invalid(format!("E_NOT_READABLE: not {what}"))
}

/// True when the bytes look like text a person can read: no NUL, few control characters.
pub(crate) fn looks_textual(head: &[u8]) -> bool {
    if head.is_empty() {
        return false;
    }
    if head.starts_with(&[0xFF, 0xFE]) || head.starts_with(&[0xFE, 0xFF]) {
        return true;
    }
    let control = head
        .iter()
        .filter(|b| **b < 0x20 && !matches!(**b, b'\n' | b'\r' | b'\t' | 0x0C))
        .count();
    !head.contains(&0) && control * 100 <= head.len()
}

// ---------------------------------------------------------------------------------------------
// Dates
// ---------------------------------------------------------------------------------------------

/// A time a source claims, with what is known about its zone (04 §8.4).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Claimed {
    /// UTC, ms since the epoch.
    pub ms: i64,
    /// The original offset (`+01:00`), when the source gave one.
    pub tz: Option<String>,
    /// The zone that was assumed because the source gave none.
    pub tz_assumed: Option<String>,
    /// The local time fell into a daylight-saving gap or fold.
    pub ambiguous: bool,
    /// The source gave a day only; the time is 12:00 local.
    pub day_only: bool,
    /// Where the time comes from (`frontmatter`, `daily_note`, `birthtime`, `mtime`, …).
    pub from: &'static str,
}

impl Claimed {
    /// A time from file metadata.
    pub(crate) fn file(ms: i64, from: &'static str) -> Self {
        Claimed {
            ms,
            from,
            ..Claimed::default()
        }
    }

    /// Write the zone facts into a `meta` object.
    pub(crate) fn stamp(&self, meta: &mut Value) {
        if let Some(tz) = &self.tz {
            meta["tz"] = json!(tz);
        }
        if let Some(tz) = &self.tz_assumed {
            meta["tz_assumed"] = json!(tz);
        }
        if self.ambiguous {
            meta["tz_ambiguous"] = json!(true);
        }
    }
}

/// A local date and time in `zone` as a claimed time. A time in a gap moves forward by the gap,
/// a doubled hour takes the earlier reading (04 §8.4).
pub(crate) fn local_time(
    date: (i16, i8, i8),
    time: Option<(i8, i8, i8)>,
    zone: &(jiff::tz::TimeZone, String),
    from: &'static str,
) -> Option<Claimed> {
    let (h, mi, s) = time.unwrap_or((12, 0, 0));
    let dt = jiff::civil::DateTime::new(date.0, date.1, date.2, h, mi, s, 0).ok()?;
    let amb = zone.0.to_ambiguous_timestamp(dt);
    let ambiguous = amb.is_ambiguous();
    Some(Claimed {
        ms: amb.compatible().ok()?.as_millisecond(),
        tz: None,
        tz_assumed: Some(zone.1.clone()),
        ambiguous,
        day_only: time.is_none(),
        from,
    })
}

fn offset_seconds(z: &str) -> Option<i32> {
    if z.eq_ignore_ascii_case("z") {
        return Some(0);
    }
    let sign = if z.starts_with('-') { -1 } else { 1 };
    let digits: String = z.chars().filter(char::is_ascii_digit).collect();
    if digits.len() != 4 && digits.len() != 2 {
        return None;
    }
    let h: i32 = digits[..2].parse().ok()?;
    let m: i32 = digits.get(2..4).map_or(Some(0), |m| m.parse().ok())?;
    Some(sign * (h * 3600 + m * 60))
}

fn offset_label(seconds: i32) -> String {
    let a = seconds.abs();
    format!(
        "{}{:02}:{:02}",
        if seconds < 0 { '-' } else { '+' },
        a / 3600,
        a % 3600 / 60
    )
}

/// A civil date and time with a known UTC offset as a claimed time.
pub(crate) fn offset_time(
    date: (i16, i8, i8),
    time: (i8, i8, i8),
    offset: i32,
    from: &'static str,
) -> Option<Claimed> {
    let dt = jiff::civil::DateTime::new(date.0, date.1, date.2, time.0, time.1, time.2, 0).ok()?;
    let ts = jiff::tz::Offset::from_seconds(offset)
        .ok()?
        .to_timestamp(dt)
        .ok()?;
    Some(Claimed {
        ms: ts.as_millisecond(),
        tz: Some(offset_label(offset)),
        from,
        ..Claimed::default()
    })
}

/// Parse the date forms that notes, documents and tables use: ISO 8601 with or without time and
/// offset (`2026-01-15T09:12:00+01:00`, `2026-01-15 09:12`, `2026-01-15`) and the dotted European
/// form (`03.03.2026`, `03.03.2026 21:14`). Anything else is not guessed: `None`.
pub(crate) fn parse_date(
    raw: &str,
    zone: &(jiff::tz::TimeZone, String),
    from: &'static str,
) -> Option<Claimed> {
    static ISO: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"^(\d{4})-(\d{2})-(\d{2})(?:[T ](\d{2}):(\d{2})(?::(\d{2})(?:[.,]\d+)?)?)?\s*(Z|z|[+-]\d{2}(?::?\d{2})?)?$",
        )
        .ok()
    });
    static DOTTED: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"^(\d{1,2})\.(\d{1,2})\.(\d{4})(?:,?\s+(\d{1,2}):(\d{2})(?::(\d{2}))?)?$",
        )
        .ok()
    });
    let s = raw.trim().trim_matches(['"', '\'']);
    let num = |c: &regex::Captures<'_>, i: usize| -> Option<i8> {
        c.get(i).and_then(|m| m.as_str().parse::<i8>().ok())
    };
    if let Some(c) = ISO.as_ref()?.captures(s) {
        let date = (c.get(1)?.as_str().parse().ok()?, num(&c, 2)?, num(&c, 3)?);
        let time = match (num(&c, 4), num(&c, 5)) {
            (Some(h), Some(m)) => Some((h, m, num(&c, 6).unwrap_or(0))),
            _ => None,
        };
        return match (time, c.get(7)) {
            (Some(t), Some(z)) => offset_time(date, t, offset_seconds(z.as_str())?, from),
            _ => local_time(date, time, zone, from),
        };
    }
    if let Some(c) = DOTTED.as_ref()?.captures(s) {
        let date = (c.get(3)?.as_str().parse().ok()?, num(&c, 2)?, num(&c, 1)?);
        let time = match (num(&c, 4), num(&c, 5)) {
            (Some(h), Some(m)) => Some((h, m, num(&c, 6).unwrap_or(0))),
            _ => None,
        };
        return local_time(date, time, zone, from);
    }
    None
}

// ---------------------------------------------------------------------------------------------
// Whose words
// ---------------------------------------------------------------------------------------------

fn names_a_source(text: &str) -> bool {
    let mut body = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'));
    let first_is_url = body.next().is_some_and(|l| {
        (l.starts_with("http://") || l.starts_with("https://")) && !l.contains(char::is_whitespace)
    });
    first_is_url
        || text.lines().any(|l| {
            let l = l.trim_start().to_lowercase();
            l.starts_with("source:") || l.starts_with("quelle:") || l.starts_with("via ")
        })
}

/// `speaker` and `author` of one section (04 §7.1, §13.3).
pub(crate) fn voice(whose: Whose, text: &str) -> (&'static str, &'static str) {
    let theirs = match whose {
        Whose::Mine => false,
        Whose::Mixed => names_a_source(text),
        Whose::Others => true,
    };
    if theirs {
        ("other", "quoted")
    } else {
        ("user", "human")
    }
}

/// Note the authorship choice in `conversations.meta`, and whether a person made it.
pub(crate) fn note_whose(meta: &mut Value, whose: Whose, by: &str) {
    meta["authorship"] = json!(whose.as_str());
    meta["authorship_by"] = json!(by);
}

// ---------------------------------------------------------------------------------------------
// Sections (04 §2.1)
// ---------------------------------------------------------------------------------------------

/// A passage whose author differs from the record's (04 §7.2); offsets count characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Span {
    pub start: usize,
    pub end: usize,
    pub author: &'static str,
    pub reason: &'static str,
    pub name: Option<String>,
    pub at: Option<String>,
}

impl Span {
    fn json(&self) -> Value {
        json!({"start": self.start, "end": self.end, "author": self.author, "reason": self.reason,
               "name": self.name, "at": self.at})
    }
}

/// A piece of a document in reading order: a heading that opens a section (`level` 1–3) with what
/// follows it, or body text (`level` 0).
#[derive(Debug, Clone, Default)]
pub(crate) struct Block {
    pub level: u8,
    pub title: String,
    pub text: String,
    pub spans: Vec<Span>,
}

/// One record-to-be of a document.
#[derive(Debug, Clone, Default)]
pub(crate) struct Section {
    /// Heading path + occurrence index (`Atlas/Open#1`); `_` before the first heading.
    pub key: String,
    /// `meta.section_path`.
    pub path: Vec<String>,
    /// Part index when a long section was split.
    pub part: u16,
    pub text: String,
    pub spans: Vec<Span>,
}

impl Section {
    /// The fields every section record carries in `meta`.
    pub(crate) fn meta(&self) -> Value {
        let mut m = json!({"section_key": self.key, "section_path": self.path});
        if !self.spans.is_empty() {
            m["authorship_spans"] = Value::Array(self.spans.iter().map(Span::json).collect());
        }
        m
    }
}

fn chars(s: &str) -> usize {
    s.chars().count()
}

fn append(to: &mut Section, text: &str, spans: &[Span], joiner: &str) {
    if !to.text.is_empty() {
        to.text.push_str(joiner);
    }
    let shift = chars(&to.text);
    to.text.push_str(text);
    to.spans.extend(spans.iter().map(|s| Span {
        start: s.start + shift,
        end: s.end + shift,
        ..s.clone()
    }));
}

fn trimmed(mut s: Section) -> Section {
    let lead = chars(&s.text) - chars(s.text.trim_start());
    let body = s.text.trim().to_string();
    let len = chars(&body);
    s.spans = s
        .spans
        .into_iter()
        .filter_map(|sp| {
            let start = sp.start.saturating_sub(lead).min(len);
            let end = sp.end.saturating_sub(lead).min(len);
            (start < end).then_some(Span { start, end, ..sp })
        })
        .collect();
    s.text = body;
    s
}

/// Cut a long text into pieces of at most `max` characters: at blank lines, else at line ends,
/// else at the limit. Returns character ranges.
fn cut_points(text: &str, max: usize) -> Vec<(usize, usize)> {
    let cs: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut start = 0;
    while cs.len() - start > max {
        let window = &cs[start..start + max];
        let para = window
            .windows(2)
            .rposition(|w| w[0] == '\n' && w[1] == '\n')
            .filter(|p| *p > 0);
        let line = window.iter().rposition(|c| *c == '\n').filter(|p| *p > 0);
        let end = start + para.or(line).unwrap_or(max);
        out.push((start, end));
        start = end;
        while start < cs.len() && cs[start] == '\n' {
            start += 1;
        }
    }
    if start < cs.len() {
        out.push((start, cs.len()));
    }
    out
}

/// Build the records of a document from its blocks (04 §2.1): one per heading of level 1–3 with
/// its content, sections under 200 characters merged into the following one, sections over 12,000
/// characters split at paragraph boundaries. `joiner` stands between two blocks of one section.
pub(crate) fn sections(blocks: &[Block], joiner: &str) -> Vec<Section> {
    let mut raw: Vec<Section> = Vec::new();
    let mut path: Vec<String> = Vec::new();
    let mut seen: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
    let mut cur = Section {
        key: "_".into(),
        ..Section::default()
    };
    for b in blocks {
        if (1..=3).contains(&b.level) {
            raw.push(std::mem::take(&mut cur));
            path.truncate(usize::from(b.level) - 1);
            path.push(b.title.trim().to_string());
            let base = path.join("/");
            let n = seen.entry(base.clone()).or_insert(0);
            *n += 1;
            cur.key = format!("{base}#{n}");
            cur.path.clone_from(&path);
        }
        append(&mut cur, &b.text, &b.spans, joiner);
    }
    raw.push(cur);
    let mut merged: Vec<Section> = Vec::new();
    let mut carry: Option<Section> = None;
    for s in raw.into_iter().map(trimmed).filter(|s| !s.text.is_empty()) {
        let s = match carry.take() {
            Some(mut c) => {
                append(&mut c, &s.text, &s.spans, "\n\n");
                c
            }
            None => s,
        };
        if chars(&s.text) < MIN_SECTION {
            carry = Some(s);
        } else {
            merged.push(s);
        }
    }
    merged.extend(carry);
    merged.into_iter().flat_map(split_long).collect()
}

/// Split a section of more than 12,000 characters at paragraph boundaries (04 §2.1); the pieces
/// share the key and count up in `part`.
pub(crate) fn split_long(s: Section) -> Vec<Section> {
    if chars(&s.text) <= MAX_SECTION {
        return vec![s];
    }
    let cs: Vec<char> = s.text.chars().collect();
    cut_points(&s.text, MAX_SECTION)
        .into_iter()
        .enumerate()
        .map(|(i, (a, b))| {
            trimmed(Section {
                key: s.key.clone(),
                path: s.path.clone(),
                part: u16::try_from(i).unwrap_or(u16::MAX),
                text: cs[a..b].iter().collect(),
                spans: s
                    .spans
                    .iter()
                    .filter(|sp| sp.start < b && sp.end > a)
                    .map(|sp| Span {
                        start: sp.start.max(a) - a,
                        end: sp.end.min(b) - a,
                        ..sp.clone()
                    })
                    .collect(),
            })
        })
        .collect()
}

/// A section as a message of a file whose identity is its content: the key is
/// `<file_sha256>#<section_key>` (04 §6.1 "Dateien"), the section key alone identifies the record
/// inside its document so that a changed section becomes a new version (04 §2.1).
pub(crate) fn file_message(
    s: &Section,
    whose: Whose,
    claimed: Option<&Claimed>,
    file_sha: &str,
) -> NormMessage {
    let (speaker, author) = voice(whose, &s.text);
    let mut meta = s.meta();
    if let Some(c) = claimed {
        c.stamp(&mut meta);
    }
    NormMessage {
        external_id: s.key.clone(),
        part: s.part,
        speaker: speaker.into(),
        author: author.into(),
        claimed_at_ms: claimed.map(|c| c.ms),
        text: s.text.clone(),
        meta,
        is_file: true,
        dedupe_extra: Some(file_sha.to_string()),
        ..NormMessage::default()
    }
}

/// The conversation of one file: id from its path, the facts every file importer records.
pub(crate) fn file_conversation(
    path: &Path,
    opts: &FileOptions<'_>,
    title: Option<String>,
    raw_sha: &str,
    claimed: Option<&Claimed>,
) -> NormConversation {
    let mut meta = json!({
        "path": absolute(path).to_string_lossy(),
        "content_sha256": raw_sha,
    });
    if let Some(c) = claimed {
        meta["claimed_from"] = json!(c.from);
        c.stamp(&mut meta);
    }
    NormConversation {
        external_id: doc_id(&opts.identity_path(path)),
        title: title.or_else(|| Some(stem(path))),
        meta,
        ..NormConversation::default()
    }
}

/// The time of a file that says nothing about itself: creation time, else modification time.
pub(crate) fn file_claimed(path: &Path) -> Option<Claimed> {
    let (birth, modified) = file_times(path);
    birth
        .map(|b| Claimed::file(b, "birthtime"))
        .or_else(|| modified.map(|m| Claimed::file(m, "mtime")))
}

// ---------------------------------------------------------------------------------------------
// RTF
// ---------------------------------------------------------------------------------------------

const RTF_SKIP: &[&str] = &[
    "fonttbl",
    "colortbl",
    "expandedcolortbl",
    "stylesheet",
    "info",
    "pict",
    "object",
    "header",
    "headerl",
    "headerr",
    "footer",
    "footerl",
    "footerr",
    "generator",
    "themedata",
    "colorschememapping",
    "datastore",
    "latentstyles",
    "listtable",
    "listoverridetable",
    "rsidtbl",
    "xmlnstbl",
    "fldinst",
    "filetbl",
    "revtbl",
];

fn rtf_symbol(word: &str) -> Option<&'static str> {
    Some(match word {
        "par" | "line" | "sect" | "page" | "row" => "\n",
        "tab" | "cell" => "\t",
        "emdash" => "\u{2014}",
        "endash" => "\u{2013}",
        "bullet" => "\u{2022}",
        "lquote" => "\u{2018}",
        "rquote" => "\u{2019}",
        "ldblquote" => "\u{201C}",
        "rdblquote" => "\u{201D}",
        "emspace" | "enspace" => " ",
        _ => return None,
    })
}

/// The readable text of an RTF document, without structure (04 §15.18 treats `.rtf` as plain
/// text). Control words are dropped, `\par` ends a paragraph, `\'hh` is Windows-1252, `\uN` is
/// Unicode; font, colour, style, picture and field-instruction groups are skipped.
#[allow(
    clippy::too_many_lines,
    reason = "one pass over the control words of the format"
)]
pub(crate) fn rtf_to_text(src: &[u8]) -> String {
    #[derive(Clone, Copy)]
    struct Group {
        skip: bool,
        uc: usize,
    }
    let mut out = String::new();
    let mut stack: Vec<Group> = Vec::new();
    let mut group = Group { skip: false, uc: 1 };
    let mut pending_skip = 0_usize;
    let mut high: Option<u16> = None;
    let mut at = 0;
    while at < src.len() {
        let byte_in = src[at];
        at += 1;
        match byte_in {
            b'{' => stack.push(group),
            b'}' => group = stack.pop().unwrap_or(Group { skip: false, uc: 1 }),
            b'\\' => {
                let Some(&next) = src.get(at) else { break };
                if next == b'\'' {
                    let byte = src
                        .get(at + 1..at + 3)
                        .and_then(|hex| std::str::from_utf8(hex).ok())
                        .and_then(|hex| u8::from_str_radix(hex, 16).ok());
                    at = (at + 3).min(src.len());
                    if pending_skip > 0 {
                        pending_skip -= 1;
                    } else if let (Some(byte), false) = (byte, group.skip) {
                        out.push(cp1252(byte));
                    }
                } else if next.is_ascii_alphabetic() {
                    let word_at = at;
                    while at < src.len() && src[at].is_ascii_alphabetic() {
                        at += 1;
                    }
                    let word = std::str::from_utf8(&src[word_at..at]).unwrap_or("");
                    let param_at = at;
                    if src.get(at) == Some(&b'-') {
                        at += 1;
                    }
                    while at < src.len() && src[at].is_ascii_digit() {
                        at += 1;
                    }
                    let param: Option<i32> = std::str::from_utf8(&src[param_at..at])
                        .ok()
                        .and_then(|n| n.parse().ok());
                    if src.get(at) == Some(&b' ') {
                        at += 1;
                    }
                    if RTF_SKIP.contains(&word) {
                        group.skip = true;
                    } else if word == "uc" {
                        group.uc = param.and_then(|n| usize::try_from(n).ok()).unwrap_or(1);
                    } else if word == "u" {
                        let unit = param.map_or(0xFFFD, |n| {
                            u16::try_from(n.rem_euclid(65_536)).unwrap_or(0xFFFD)
                        });
                        pending_skip = group.uc;
                        if group.skip {
                            continue;
                        }
                        match (high.take(), unit) {
                            (Some(lead), 0xDC00..=0xDFFF) => out.extend(
                                char::decode_utf16([lead, unit])
                                    .map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER)),
                            ),
                            (_, 0xD800..=0xDBFF) => high = Some(unit),
                            _ => out.push(
                                char::from_u32(u32::from(unit))
                                    .unwrap_or(char::REPLACEMENT_CHARACTER),
                            ),
                        }
                    } else if let (Some(symbol), false) = (rtf_symbol(word), group.skip) {
                        out.push_str(symbol);
                    }
                } else {
                    at += 1;
                    match next {
                        b'*' => group.skip = true,
                        b'\\' | b'{' | b'}' if !group.skip => out.push(char::from(next)),
                        b'~' if !group.skip => out.push('\u{A0}'),
                        b'_' if !group.skip => out.push('-'),
                        b'\n' | b'\r' if !group.skip => out.push('\n'),
                        _ => {}
                    }
                }
            }
            b'\n' | b'\r' => {}
            _ if pending_skip > 0 => pending_skip -= 1,
            _ if group.skip => {}
            _ => out.push(cp1252(byte_in)),
        }
    }
    out.lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

// ---------------------------------------------------------------------------------------------
// The `text` kind
// ---------------------------------------------------------------------------------------------

const EXTS: &[&str] = &["txt", "text", "rtf", "html", "htm"];

/// Recognise a text file: one of the extensions of the kind **and** content that fits it — RTF
/// by its signature, HTML by its markup, plain text by being readable. Other importers that read
/// `.txt` exports (messengers, Kindle) answer with a higher confidence.
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    if s.head.is_empty() {
        return None;
    }
    let ext = ext(&s.path);
    if s.head.starts_with(b"{\\rtf") {
        return Some(0.9);
    }
    if !EXTS.contains(&ext.as_str()) || ext == "rtf" || !looks_textual(&s.head) {
        return None;
    }
    let (head, _) = decode(&s.head);
    let lower = head.to_lowercase();
    let is_html = lower.contains("<html") || lower.contains("<!doctype html");
    // HTML under an HTML name is a local document; under another name, or a name that promises
    // HTML without any, the file is not what it says
    match (matches!(ext.as_str(), "html" | "htm"), is_html) {
        (true, true) => Some(0.6),
        // readable text under a text name: offered as a question, never taken without one
        (false, false) => Some(0.5),
        _ => None,
    }
}

/// Parse a text file, or every text file in a folder, with the defaults.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    parse_with(path, &FileOptions::default())
}

/// Parse with the hub's choices. The default answer to "Whose words are these?" is `Mine`.
pub fn parse_with(path: &Path, opts: &FileOptions<'_>) -> Result<Vec<Parsed>> {
    each_file(path, EXTS, opts, &|file| parse_file(file, opts))
        .map(|p| versioned(p, PARSER_VERSION))
}

fn parse_file(path: &Path, opts: &FileOptions<'_>) -> Result<Parsed> {
    let (raw, cut) = read_capped(path, MAX_FILE)?;
    let readable = raw.is_empty()
        || raw.starts_with(b"{\\rtf")
        || looks_textual(&raw[..raw.len().min(64 * 1024)]);
    if !readable {
        return Err(not_a("a text file"));
    }
    let sha = sha_hex(&raw);
    let claimed = file_claimed(path);
    let mut title = None;
    let mut encoding = "utf-8";
    let mut format = "txt";
    let blocks = if raw.starts_with(b"{\\rtf") {
        format = "rtf";
        vec![Block {
            text: rtf_to_text(&raw),
            ..Block::default()
        }]
    } else {
        let (text, enc) = decode(&raw);
        encoding = enc;
        let lower_head: String = text.chars().take(2048).collect::<String>().to_lowercase();
        if matches!(ext(path).as_str(), "html" | "htm")
            || lower_head.contains("<html")
            || lower_head.contains("<!doctype html")
        {
            format = "html";
            let page = super::web::extract(&text);
            title = page.title;
            super::markdown::blocks(&page.markdown)
        } else {
            vec![Block {
                text: text.replace("\r\n", "\n").replace('\r', "\n"),
                ..Block::default()
            }]
        }
    };
    let mut conv = file_conversation(path, opts, title, &sha, claimed.as_ref());
    conv.meta["format"] = json!(format);
    if encoding != "utf-8" {
        conv.meta["encoding"] = json!(encoding);
    }
    if cut {
        warn(&mut conv.meta, "W_FILE_TOO_LARGE");
    }
    let whose = opts.whose.unwrap_or(Whose::Mine);
    note_whose(
        &mut conv.meta,
        whose,
        if opts.whose.is_some() {
            "hub"
        } else {
            "default"
        },
    );
    let messages: Vec<NormMessage> = sections(&blocks, "\n")
        .iter()
        .map(|s| file_message(s, whose, claimed.as_ref(), &sha))
        .collect();
    if messages.is_empty() {
        conv.meta["error"] = json!({"code": "E_FORMAT_EMPTY", "kind": "permanent"});
    }
    Ok(Parsed { conv, messages })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zone() -> (jiff::tz::TimeZone, String) {
        (
            jiff::tz::TimeZone::get("Europe/Zurich").unwrap_or(jiff::tz::TimeZone::UTC),
            "Europe/Zurich".into(),
        )
    }

    #[test]
    fn decode_by_bom_then_utf8_then_cp1252() {
        assert_eq!(decode(b"\xEF\xBB\xBFa").0, "a");
        assert_eq!(
            decode(&[0xFF, 0xFE, b'h', 0, b'i', 0]),
            ("hi".into(), "utf-16le")
        );
        assert_eq!(decode("Zürich".as_bytes()).1, "utf-8");
        assert_eq!(
            decode(&[b'Z', 0xFC, b'r', b'i', b'c', b'h', b' ', 0x96, b' ', 0x80]),
            ("Zürich \u{2013} \u{20AC}".into(), "windows-1252")
        );
    }

    #[test]
    fn dates_with_and_without_zone() {
        let z = zone();
        let a = parse_date("2026-01-15T09:12:00+01:00", &z, "t").map(|c| (c.ms, c.tz));
        assert_eq!(a, Some((1_768_464_720_000, Some("+01:00".into()))));
        let b = parse_date("03.03.2026", &z, "t");
        assert_eq!(b.as_ref().map(|c| c.ms), Some(1_772_535_600_000));
        assert_eq!(
            b.and_then(|c| c.tz_assumed),
            Some("Europe/Zurich".to_string())
        );
        // 02:30 on the night the clocks go forward does not exist: one hour later, marked
        let gap = parse_date("2026-03-29 02:30", &z, "t");
        assert_eq!(
            gap.map(|c| (c.ms, c.ambiguous)),
            Some((1_774_747_800_000, true))
        );
        assert_eq!(parse_date("yesterday-ish", &z, "t"), None);
        assert_eq!(parse_date("03/04/2026", &z, "t"), None);
    }

    #[test]
    fn small_sections_merge_and_long_ones_split() {
        let b = |level, title: &str, text: &str| Block {
            level,
            title: title.into(),
            text: text.into(),
            spans: vec![],
        };
        let long = "word ".repeat(60);
        let s = sections(
            &[
                b(0, "", "intro"),
                b(1, "A", "# A\nshort"),
                b(2, "B", &format!("## B\n{long}")),
                b(2, "B", &format!("## B\n{long}")),
            ],
            "\n",
        );
        assert_eq!(
            s.iter().map(|x| x.key.as_str()).collect::<Vec<_>>(),
            ["_", "A/B#2"]
        );
        assert!(s[0].text.starts_with("intro\n\n# A\nshort\n\n## B"));
        let para = format!("{}\n\n", "x".repeat(5_000));
        let big = sections(&[b(0, "", &para.repeat(5))], "\n");
        assert_eq!(big.iter().map(|x| x.part).collect::<Vec<_>>(), [0, 1, 2]);
        assert!(big.iter().all(|x| x.text.chars().count() <= 12_000));
    }

    #[test]
    fn spans_follow_their_text_through_merges() {
        let s = sections(
            &[
                Block {
                    level: 1,
                    title: "T".into(),
                    text: "# T".into(),
                    spans: vec![],
                },
                Block {
                    level: 0,
                    title: String::new(),
                    text: "own quoted own".into(),
                    spans: vec![Span {
                        start: 4,
                        end: 10,
                        author: "quoted",
                        reason: "tracked_insert",
                        name: None,
                        at: None,
                    }],
                },
            ],
            "\n\n",
        );
        let sp = &s[0].spans[0];
        let got: String = s[0]
            .text
            .chars()
            .skip(sp.start)
            .take(sp.end - sp.start)
            .collect();
        assert_eq!(got, "quoted");
    }

    #[test]
    fn rtf_keeps_the_words_and_drops_the_markup() {
        let rtf = br"{\rtf1\ansi{\fonttbl{\f0 Helvetica;}}{\*\generator X;}\f0\fs24 Gr\'fcsse aus Z\u252?rich\par Zeile \b zwei\b0  \{ok\}}";
        assert_eq!(rtf_to_text(rtf), "Grüsse aus Zürich\nZeile zwei {ok}");
    }
}
