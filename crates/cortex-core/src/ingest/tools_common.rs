//! Shared pieces of the importers of the comparison tools (02 §1, 04 §15; D-079): a note of a
//! note app becomes a document whose sections are records (04 §2.1), an item of a reading or task
//! app becomes one record. Parsers only build the intermediate model; storing is the shared
//! pipeline (dedupe, echo rule, redaction, seal, ledger).

use super::export_common::{self, Input};
use super::text::{self, Claimed, FileOptions, Whose};
use super::{markdown, NormConversation, NormMessage, Parsed};
use crate::error::Result;
use serde_json::{json, Value};
use std::path::Path;

/// The largest single file of an export a tool importer reads whole (64 MiB).
pub(crate) const MAX_ENTRY: u64 = 64 * 1024 * 1024;

/// One note of a note app, before it is cut into sections.
pub(crate) struct Doc {
    /// Stable id of the note at the source.
    pub external_id: String,
    /// Title as the source names it.
    pub title: Option<String>,
    /// The note as Markdown.
    pub body: String,
    /// The time the source claims for the note; `None` is an honest "date unknown".
    pub claimed: Option<Claimed>,
    /// `conversations.meta`.
    pub meta: Value,
}

/// A note as a document: one record per section, all with the note's claimed time; whose words
/// they are follows the hub's answer (default `Mine`, 04 §13.3).
pub(crate) fn doc(d: Doc, opts: &FileOptions<'_>) -> Parsed {
    let whose = opts.whose.unwrap_or(Whose::Mine);
    let mut meta = if d.meta.is_object() {
        d.meta
    } else {
        json!({})
    };
    match &d.claimed {
        Some(c) => {
            meta["claimed_from"] = json!(c.from);
            c.stamp(&mut meta);
        }
        None => meta["date_unknown"] = json!(true),
    }
    text::note_whose(
        &mut meta,
        whose,
        if opts.whose.is_some() {
            "hub"
        } else {
            "default"
        },
    );
    let messages = text::sections(&markdown::blocks(&d.body), "\n")
        .iter()
        .map(|s| {
            let (speaker, author) = text::voice(whose, &s.text);
            let mut m = s.meta();
            if let Some(c) = &d.claimed {
                c.stamp(&mut m);
            }
            NormMessage {
                external_id: format!("{}#{}", d.external_id, s.key),
                part: s.part,
                speaker: speaker.into(),
                author: author.into(),
                claimed_at_ms: d.claimed.as_ref().map(|c| c.ms),
                text: s.text.clone(),
                meta: m,
                is_file: true,
                dedupe_extra: Some(text::sha8(&s.text)),
                ..NormMessage::default()
            }
        })
        .collect();
    Parsed {
        conv: NormConversation {
            external_id: d.external_id,
            title: d.title.filter(|t| !t.trim().is_empty()),
            meta,
            ..NormConversation::default()
        },
        messages,
    }
}

/// One item (a highlight, a saved link, a task) as one record.
pub(crate) fn item(
    external_id: String,
    voice: (&str, &str),
    text: String,
    claimed: Option<&Claimed>,
    mut meta: Value,
) -> NormMessage {
    if !meta.is_object() {
        meta = json!({});
    }
    if let Some(c) = claimed {
        c.stamp(&mut meta);
    } else {
        meta["date_unknown"] = json!(true);
    }
    NormMessage {
        external_id,
        speaker: voice.0.into(),
        author: voice.1.into(),
        claimed_at_ms: claimed.map(|c| c.ms),
        text,
        meta,
        ..NormMessage::default()
    }
}

/// A time given in UTC ms.
pub(crate) fn at_ms(ms: i64, from: &'static str) -> Claimed {
    Claimed::file(ms, from)
}

/// An RFC 3339 time, with its offset kept when it is not UTC.
pub(crate) fn rfc(s: &str, from: &'static str) -> Option<Claimed> {
    let (ms, tz) = export_common::rfc3339(s)?;
    Some(Claimed {
        ms,
        tz,
        from,
        ..Claimed::default()
    })
}

/// Any date form the file importers read (ISO with or without offset, dotted), local in the
/// hub's zone when it has none.
pub(crate) fn date(s: &str, opts: &FileOptions<'_>, from: &'static str) -> Option<Claimed> {
    rfc(s, from).or_else(|| text::parse_date(s, &opts.zone(), from))
}

/// Read one JSON document: a file, or the first entry of a ZIP or folder that `pick` accepts.
pub(crate) fn read_json(path: &Path, pick: impl Fn(&str) -> bool) -> Result<Value> {
    let bytes = read_entry(path, pick)?;
    let (s, _) = text::decode(&bytes);
    serde_json::from_str(s.trim_start_matches('\u{feff}'))
        .map_err(|e| crate::Error::Invalid(format!("E_PARSE: not valid JSON ({e})")))
}

/// Read one file of an export whole: the file itself, or the first entry `pick` accepts.
pub(crate) fn read_entry(path: &Path, pick: impl Fn(&str) -> bool) -> Result<Vec<u8>> {
    let mut input = Input::open(path)?;
    let i = if input.is_single_file() {
        0
    } else {
        *input
            .find(|e| pick(&e.name))
            .first()
            .ok_or_else(|| text::not_a("an export of this tool"))?
    };
    input
        .read_all(i, MAX_ENTRY)?
        .ok_or_else(|| crate::Error::Invalid("E_ARCHIVE_LIMIT: file too large".into()))
}

/// The text of the first 64 KiB of a sniffed file, when it is readable.
pub(crate) fn head_text(head: &[u8]) -> Option<String> {
    text::looks_textual(head).then(|| text::decode(head).0)
}

/// A file name ends with one of the extensions (case-insensitive).
pub(crate) fn has_ext(name: &str, exts: &[&str]) -> bool {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| exts.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// A note's frontmatter, split off: (fields, body). Unreadable frontmatter stays in the body.
pub(crate) fn split_front(content: &str) -> (serde_json::Map<String, Value>, &str) {
    markdown::front_split(content)
        .and_then(|(yaml, rest)| markdown::frontmatter(yaml).ok().map(|m| (m, rest)))
        .unwrap_or_else(|| (serde_json::Map::new(), content))
}

/// Tags from a frontmatter-like value (list or comma/space separated string).
pub(crate) fn tags(v: Option<&Value>) -> Vec<String> {
    markdown::tag_list(v)
}

/// Read a text file of a folder (capped at 5 MiB like every note).
pub(crate) fn read_text(path: &Path) -> Result<String> {
    let (raw, _) = text::read_capped(path, text::MAX_FILE)?;
    let (s, _) = text::decode(&raw);
    Ok(s.replace("\r\n", "\n")
        .trim_start_matches('\u{feff}')
        .to_string())
}

/// Note the parser version on every document.
pub(crate) fn versioned(p: Vec<Parsed>, v: u32) -> Vec<Parsed> {
    text::versioned(p, v)
}

/// The `(speaker, author)` of other people's words.
pub(crate) const QUOTED: (&str, &str) = ("other", "quoted");
/// The `(speaker, author)` of the person's own words.
pub(crate) const MINE: (&str, &str) = ("user", "human");

/// The parse of a tool kind with the hub's choices (zone, "Whose words are these?"), for the kinds
/// that have one; `None` for every other kind.
#[must_use]
pub fn parse_with_kind(
    kind: &str,
    path: &Path,
    opts: &FileOptions<'_>,
) -> Option<Result<Vec<Parsed>>> {
    use super::{capacities, heptabase, logseq, mem, notion, reflect, roam, tana};
    Some(match kind {
        "notion" => notion::parse_with(path, opts),
        "tana" => tana::parse_with(path, opts),
        "capacities" => capacities::parse_with(path, opts),
        "logseq" => logseq::parse_with(path, opts),
        "roam" => roam::parse_with(path, opts),
        "heptabase" => heptabase::parse_with(path, opts),
        "mem" => mem::parse_with(path, opts),
        "reflect" => reflect::parse_with(path, opts),
        _ => return None,
    })
}

/// A comma-separated table with a header row: the header names and the rows as name → value.
pub(crate) fn table(text: &str) -> (Vec<String>, Vec<std::collections::BTreeMap<String, String>>) {
    let mut all =
        super::csv::csv_rows(text.trim_start_matches('\u{feff}'), ',', usize::MAX).into_iter();
    let Some((_, header)) = all.next() else {
        return (Vec::new(), Vec::new());
    };
    let header: Vec<String> = header.into_iter().map(|h| h.trim().to_string()).collect();
    let rows = all
        .map(|(_, r)| {
            header
                .iter()
                .cloned()
                .zip(r.into_iter().chain(std::iter::repeat(String::new())))
                .collect()
        })
        .collect();
    (header, rows)
}

/// The first line of the head of a sniffed file, lower-cased, without a byte-order mark.
pub(crate) fn first_line(head: &[u8]) -> Option<String> {
    let t = head_text(head)?;
    t.trim_start_matches('\u{feff}')
        .lines()
        .next()
        .map(|l| l.trim().to_lowercase())
}
