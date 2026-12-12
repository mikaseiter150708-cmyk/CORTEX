//! Notion "Markdown & CSV" export (04 §15.12, 02 §1.1): a ZIP or its unpacked folder. Pages are
//! `<Title> <32hex>.md`, sub-pages sit in a folder of the same name; databases are
//! `<Name> <32hex>.csv` and `…_all.csv` (all columns, preferred). The page id is the 32-hex suffix.
//!
//! A page is a document: its title line goes, the property lines under the title (`Key: Value`)
//! go to `meta.properties`, links between pages are rewritten to `notion://<id>` and listed in
//! `meta.links`. Notion exports no creation date in Markdown: only a `Created`/`Erstellt` property
//! gives `claimed_at`, otherwise the date stays unknown (honest, 04 §8). A database row is one
//! record of the database's document (`meta.properties` = its columns).

use super::export_common::Input;
use super::text::{self, Claimed, FileOptions};
use super::tools_common::{self as tc, Doc};
use super::{NormConversation, Parsed, Sniff};
use crate::error::Result;
use serde_json::{json, Map, Value};
use std::path::Path;

/// `sources.kind` (04 §15.0).
pub const KIND: &str = "notion";
/// Dedupe family of the kind.
pub const FAMILY: &str = "notes";
/// Goes to `records.meta.pv`.
pub const PARSER_VERSION: u32 = 1;

/// The 32-hex page id at the end of a file stem (`Atlas 0a1b…`).
fn page_id(name: &str) -> Option<&str> {
    let stem = Path::new(name).file_stem()?.to_str()?;
    let stem = stem.strip_suffix("_all").unwrap_or(stem);
    let id = stem.rsplit(' ').next()?;
    (id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())).then_some(id)
}

/// The title part of a file stem (`Atlas` of `Atlas 0a1b….md`).
fn title_of(name: &str) -> String {
    let base = super::export_common::base_name(name);
    let stem = Path::new(base)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(base);
    let stem = stem.strip_suffix("_all").unwrap_or(stem);
    stem.rsplit_once(' ')
        .filter(|(_, id)| id.len() == 32)
        .map_or(stem, |(t, _)| t)
        .to_string()
}

/// Recognise an export: at least one page or database whose name ends in a 32-hex id.
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    let names: Vec<&str> = if s.zip_entries.is_empty() {
        s.dir_entries.iter().map(String::as_str).collect()
    } else {
        s.zip_entries.iter().map(|(n, _)| n.as_str()).collect()
    };
    let hits = names
        .iter()
        .filter(|n| tc::has_ext(n, &["md", "csv"]) && page_id(n).is_some())
        .count();
    (hits >= 1
        && hits * 2
            >= names
                .iter()
                .filter(|n| tc::has_ext(n, &["md", "csv"]))
                .count())
    .then_some(0.95)
}

/// Parse with the defaults.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    parse_with(path, &FileOptions::default())
}

const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

#[allow(clippy::many_single_char_names, reason = "year, month, day of a date")]
/// Notion's date form `March 3, 2026 9:12 AM` (time optional), local in the hub's zone; ISO forms
/// as every importer reads them.
fn notion_date(raw: &str, opts: &FileOptions<'_>) -> Option<Claimed> {
    if let Some(c) = tc::date(raw, opts, "property") {
        return Some(c);
    }
    let s = raw.trim().replace(',', "");
    let mut it = s.split_whitespace();
    let month = it.next()?.to_lowercase();
    let m = MONTHS
        .iter()
        .position(|x| x.starts_with(&month) && month.len() >= 3)?
        + 1;
    let d: i8 = it.next()?.parse().ok()?;
    let y: i16 = it.next()?.parse().ok()?;
    let time = match (it.next(), it.next()) {
        (Some(hm), ampm) => {
            let (h, mi) = hm.split_once(':')?;
            let (mut h, mi): (i8, i8) = (h.parse().ok()?, mi.parse().ok()?);
            match ampm.map(str::to_uppercase).as_deref() {
                Some("PM") if h < 12 => h += 12,
                Some("AM") if h == 12 => h = 0,
                _ => {}
            }
            Some((h, mi, 0))
        }
        _ => None,
    };
    text::local_time(
        (y, i8::try_from(m).ok()?, d),
        time,
        &opts.zone(),
        "property",
    )
}

const CREATED: [&str; 4] = ["created", "erstellt", "created time", "date created"];

/// Rewrite links to other pages of the export (`[Plan](Atlas%20abc…/Plan%20def….md)`) to
/// `notion://<id>`; returns the ids linked.
fn rewrite_links(body: &str) -> (String, Vec<String>) {
    static LINK: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"\]\(([^)\s]+?([0-9a-fA-F]{32})\.(?:md|csv))\)").ok()
    });
    let Some(re) = LINK.as_ref() else {
        return (body.to_string(), Vec::new());
    };
    let mut ids = Vec::new();
    let out = re.replace_all(body, |c: &regex::Captures<'_>| {
        let id = c.get(2).map_or("", |m| m.as_str()).to_lowercase();
        ids.push(id.clone());
        format!("](notion://{id})")
    });
    (out.into_owned(), ids)
}

/// One page: title line, property block (only on a page of a database, only its columns), body.
fn page(
    name: &str,
    content: &str,
    columns: Option<&Vec<String>>,
    opts: &FileOptions<'_>,
) -> Option<Parsed> {
    let id = page_id(name)?.to_lowercase();
    let mut lines = content.lines().peekable();
    let mut title = title_of(name);
    while lines.peek().is_some_and(|l| l.trim().is_empty()) {
        lines.next();
    }
    if let Some(t) = lines.peek().and_then(|l| l.strip_prefix("# ")) {
        title = t.trim().to_string();
        lines.next();
    }
    while lines.peek().is_some_and(|l| l.trim().is_empty()) {
        lines.next();
    }
    let mut props = Map::new();
    let mut claimed = None;
    while let Some(l) = lines.peek() {
        let Some((k, v)) = l.split_once(": ") else {
            break;
        };
        let key = k.trim();
        if !columns.is_some_and(|c| c.iter().any(|c| c == key)) {
            break;
        }
        if CREATED.contains(&key.to_lowercase().as_str()) && claimed.is_none() {
            claimed = notion_date(v, opts);
        }
        props.insert(key.to_string(), json!(v.trim()));
        lines.next();
    }
    let rest: Vec<&str> = lines.collect();
    let (body, linked) = rewrite_links(&rest.join("\n"));
    let mut meta = json!({"path": name, "page_id": id});
    if !props.is_empty() {
        meta["properties"] = Value::Object(props);
    }
    if !linked.is_empty() {
        meta["links"] = json!(linked);
    }
    let parent = name.rsplit_once('/').and_then(|(dir, _)| {
        page_id(&format!("{}.md", dir.rsplit('/').next().unwrap_or(dir))).map(str::to_lowercase)
    });
    if let Some(p) = parent {
        meta["parent"] = json!(p);
    }
    Some(tc::doc(
        Doc {
            external_id: format!("page:{id}"),
            title: Some(title),
            body,
            claimed,
            meta,
        },
        opts,
    ))
}

/// One database: a record per row.
fn database(name: &str, content: &str, opts: &FileOptions<'_>) -> Option<Parsed> {
    let id = page_id(name)?.to_lowercase();
    let (header, rows) = tc::table(content);
    let whose = opts.whose.unwrap_or(text::Whose::Mine);
    let messages = rows
        .iter()
        .enumerate()
        .filter_map(|(i, row)| {
            let body: Vec<String> = header
                .iter()
                .filter_map(|h| {
                    let v = row.get(h)?.trim();
                    (!v.is_empty()).then(|| format!("{h}: {v}"))
                })
                .collect();
            if body.is_empty() {
                return None;
            }
            let claimed = header
                .iter()
                .find(|h| CREATED.contains(&h.to_lowercase().as_str()))
                .and_then(|h| notion_date(row.get(h)?, opts));
            let key = header
                .first()
                .and_then(|h| row.get(h))
                .map_or_else(|| format!("row{i}"), |v| text::sha8(v));
            let text = body.join("\n");
            let mut m = tc::item(
                format!("db:{id}#{key}"),
                text::voice(whose, &text),
                text,
                claimed.as_ref(),
                json!({"properties": row, "database": id}),
            );
            m.dedupe_extra = Some(text::sha8(&m.text));
            Some(m)
        })
        .collect();
    Some(Parsed {
        conv: NormConversation {
            external_id: format!("db:{id}"),
            title: Some(title_of(name)),
            meta: json!({"path": name, "database_id": id, "columns": header}),
            ..NormConversation::default()
        },
        messages,
    })
}

/// Parse with the hub's choices (zone for dates without one, "Whose words are these?").
pub fn parse_with(path: &Path, opts: &FileOptions<'_>) -> Result<Vec<Parsed>> {
    let mut input = Input::open(path)?;
    let names: Vec<String> = input.entries.iter().map(|e| e.name.clone()).collect();
    // the columns of every database, by the folder its pages sit in (`Projects <id>`)
    let mut columns: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    for (i, name) in names.iter().enumerate() {
        if tc::has_ext(name, &["csv"]) && page_id(name).is_some() {
            if let Some(raw) = input.read_all(i, text::MAX_FILE)? {
                let (head, _) = tc::table(&text::decode(&raw).0);
                let folder = name
                    .trim_end_matches(".csv")
                    .trim_end_matches("_all")
                    .to_string();
                let slot = columns.entry(folder).or_default();
                if head.len() > slot.len() {
                    *slot = head;
                }
            }
        }
    }
    let mut out = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let is_md = tc::has_ext(name, &["md"]);
        let is_csv = tc::has_ext(name, &["csv"]);
        if (!is_md && !is_csv) || page_id(name).is_none() {
            continue;
        }
        // a database comes as `<Name> <id>.csv` and `… _all.csv`: the full one wins
        if is_csv
            && !name.ends_with("_all.csv")
            && names.contains(&name.replace(".csv", "_all.csv"))
        {
            continue;
        }
        let Some(raw) = input.read_all(i, text::MAX_FILE)? else {
            continue;
        };
        let (content, _) = text::decode(&raw);
        let content = content.replace("\r\n", "\n");
        let folder = name.rsplit_once('/').map(|(d, _)| d.to_string());
        out.extend(if is_md {
            page(
                name,
                &content,
                folder.as_ref().and_then(|f| columns.get(f)),
                opts,
            )
        } else {
            database(name, &content, opts)
        });
    }
    if out.is_empty() {
        return Err(text::not_a("a Notion export"));
    }
    Ok(tc::versioned(out, PARSER_VERSION))
}
