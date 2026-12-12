//! Day One JSON export (04 §15.17): a ZIP (or folder) with `<Journal>.json` and `photos/<md5>.<ext>`.
//! An entry is the person's (`human`, a diary); the conversation is the entry's local calendar day
//! in its own `timeZone` (not UTC). `dayone-moment://<id>` becomes `[photo]` with the photo named
//! in `meta.attachments`; Day One's escapes (`\.`, `\-`) go. Place and weather stay in `meta`
//! only: `meta.location` is sensitive and never goes to an AI (the record text holds none of it).

use super::export_common::Input;
use super::text::{self, FileOptions};
use super::tools_common as tc;
use super::{NormConversation, NormMessage, Parsed, Sniff};
use crate::error::Result;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;

/// `sources.kind`.
pub const KIND: &str = "day_one";
/// Dedupe family of the kind.
pub const FAMILY: &str = "notes";
/// Goes to `records.meta.pv`.
pub const PARSER_VERSION: u32 = 1;

/// Recognise an export: a JSON with `entries` that carry `creationDate` (alone, or inside a ZIP or
/// folder next to `photos/`).
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    if let Some(t) = tc::head_text(&s.head) {
        return (t.contains("\"entries\"") && t.contains("\"creationDate\"")).then_some(0.95);
    }
    let names: Vec<&str> = if s.zip_entries.is_empty() {
        s.dir_entries.iter().map(String::as_str).collect()
    } else {
        s.zip_entries.iter().map(|(n, _)| n.as_str()).collect()
    };
    let json_top = names
        .iter()
        .any(|n| !n.contains('/') && tc::has_ext(n, &["json"]));
    let media = names
        .iter()
        .any(|n| n.starts_with("photos/") || n.starts_with("audios/"));
    (json_top && media).then_some(0.93)
}

/// Parse with the defaults.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    parse_with(path, &FileOptions::default())
}

fn clean(text: &str) -> String {
    static MOMENT: std::sync::LazyLock<Option<regex::Regex>> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"!\[\]\(dayone-moment:/?/?[^)]*\)").ok());
    static ESC: std::sync::LazyLock<Option<regex::Regex>> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\\([.\-!#*_()\[\]>+])").ok());
    let t = MOMENT.as_ref().map_or_else(
        || text.to_string(),
        |re| re.replace_all(text, "[photo]").into_owned(),
    );
    ESC.as_ref()
        .map_or(t.clone(), |re| re.replace_all(&t, "$1").into_owned())
}

/// Parse an export.
pub fn parse_with(path: &Path, opts: &FileOptions<'_>) -> Result<Vec<Parsed>> {
    let mut input = Input::open(path)?;
    let files: Vec<String> = input.entries.iter().map(|e| e.name.clone()).collect();
    let journals =
        input.find(|e| !e.name.contains('/') && e.name.to_lowercase().ends_with(".json"));
    let mut days: BTreeMap<String, Parsed> = BTreeMap::new();
    for i in journals {
        let Some(raw) = input.read_all(i, tc::MAX_ENTRY)? else {
            continue;
        };
        let journal = text::stem(Path::new(&input.entries[i].name));
        let Ok(v) = serde_json::from_slice::<Value>(&raw) else {
            continue;
        };
        for e in v
            .get("entries")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let s = |k: &str| e.get(k).and_then(Value::as_str);
            let (Some(uuid), Some(created)) = (s("uuid"), s("creationDate")) else {
                continue;
            };
            let Some(at) = tc::rfc(created, "creationDate") else {
                continue;
            };
            let zone = s("timeZone")
                .and_then(|z| jiff::tz::TimeZone::get(z).ok())
                .unwrap_or_else(|| opts.zone().0);
            let day = jiff::Timestamp::from_millisecond(at.ms)
                .map(|t| zone.to_datetime(t).date().to_string())
                .unwrap_or_default();
            let key = format!("day:{journal}:{day}");
            let p = days.entry(key.clone()).or_insert_with(|| Parsed {
                conv: NormConversation {
                    external_id: key,
                    title: Some(format!("{journal} · {day}")),
                    meta: json!({"journal": journal, "day": day, "time_zone": s("timeZone")}),
                    ..NormConversation::default()
                },
                messages: Vec::new(),
            });
            let attachments: Vec<Value> = e
                .get("photos")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|ph| {
                    let md5 = ph.get("md5")?.as_str()?;
                    let ty = ph.get("type").and_then(Value::as_str).unwrap_or("jpeg");
                    let name = format!("photos/{md5}.{ty}");
                    Some(json!({"kind": "photo", "path": name, "md5": md5, "present": files.contains(&name),
                                "identifier": ph.get("identifier")}))
                })
                .collect();
            let mut meta = json!({"tags": e.get("tags"), "starred": e.get("starred"), "time_zone": s("timeZone")});
            if !attachments.is_empty() {
                meta["attachments"] = json!(attachments);
            }
            if let Some(l) = e.get("location") {
                meta["location"] = l.clone();
                meta["sensitive"] = json!(["location"]);
            }
            if let Some(w) = e.get("weather") {
                meta["weather"] = w.clone();
            }
            let m: NormMessage = tc::item(
                format!("entry:{uuid}"),
                tc::MINE,
                clean(s("text").unwrap_or("")),
                Some(&at),
                meta,
            );
            p.messages.push(m);
        }
    }
    if days.is_empty() {
        return Err(text::not_a("a Day One export"));
    }
    Ok(tc::versioned(days.into_values().collect(), PARSER_VERSION))
}
