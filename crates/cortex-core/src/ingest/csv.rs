//! CSV tables (04 §15.28): one record per row. Encoding and delimiter are detected, the first row
//! is a header when it looks like one, and a column choice ([`Mapping`]) says which columns are
//! the text, the time, the speaker and the grouping. [`preview`] is what the assistant in the UI
//! shows before the import; without a choice the suggestion is used.

use super::text::{self, Claimed, FileOptions, Whose};
use super::{NormConversation, NormMessage, Parsed, Sniff};
use crate::error::Result;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::Path;

/// `sources.kind` (04 §15.0).
pub const KIND: &str = "csv";
/// Dedupe family of the kind (`source_kinds.family`).
pub const FAMILY: &str = "files";
/// Goes to `records.meta.pv`.
pub const PARSER_VERSION: u32 = 1;

/// A table is held in memory while it is read: larger files are cut with `W_FILE_TOO_LARGE`.
const MAX_FILE: u64 = 256 * 1024 * 1024;
const DELIMITERS: [char; 4] = [',', ';', '\t', '|'];
const TIME_WORDS: [&str; 6] = ["date", "time", "created", "timestamp", "datum", "zeit"];

/// Which columns mean what (04 §15.28). Indexes are zero-based.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Mapping {
    /// The text columns (at least one). Several are joined as `Column: value` lines.
    pub text: Vec<usize>,
    /// The time column.
    pub time: Option<usize>,
    /// The speaker column.
    pub speaker: Option<usize>,
    /// Values of the speaker column mapped to `user`, `assistant` or `other`; a value that is
    /// not listed is another person (`other`).
    pub speaker_values: BTreeMap<String, String>,
    /// The grouping column: one conversation per value. Without it the file is one conversation.
    pub group: Option<usize>,
    /// For dates like `03/04/2026`: is the day first? `None` = decide from the values, and when
    /// they do not decide, leave such dates unread.
    pub day_first: Option<bool>,
}

/// What the assistant shows before the import.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    /// `utf-8`, `utf-16le`, `utf-16be` or `windows-1252`.
    pub encoding: &'static str,
    /// The detected delimiter.
    pub delimiter: char,
    /// Whether the first row is a header.
    pub has_header: bool,
    /// Column names (from the header, else `Column 1` …).
    pub headers: Vec<String>,
    /// The first 20 data rows.
    pub rows: Vec<Vec<String>>,
    /// Number of data rows in the file (empty rows not counted).
    pub total_rows: usize,
    /// The suggested column choice.
    pub suggestion: Mapping,
}

/// One row with the line it starts on (1-based).
type Row = (usize, Vec<String>);

/// Split text into rows of fields: quotes, doubled quotes and line breaks inside quotes are
/// honoured. `limit` stops after that many rows.
fn rows(text: &str, delimiter: char, limit: usize) -> Vec<Row> {
    let mut out: Vec<Row> = Vec::new();
    let mut fields: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut line = 1;
    let mut start = 1;
    let mut chars = text.chars().peekable();
    let mut any = false;
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    field.push('"');
                    chars.next();
                }
                '"' => quoted = false,
                '\n' => {
                    line += 1;
                    field.push(c);
                }
                '\r' => {}
                _ => field.push(c),
            }
            continue;
        }
        match c {
            '"' if field.is_empty() => {
                quoted = true;
                any = true;
            }
            c if c == delimiter => {
                fields.push(std::mem::take(&mut field));
                any = true;
            }
            '\r' => {}
            '\n' => {
                if any || !field.is_empty() {
                    fields.push(std::mem::take(&mut field));
                    out.push((start, std::mem::take(&mut fields)));
                    if out.len() >= limit {
                        return out;
                    }
                }
                any = false;
                line += 1;
                start = line;
            }
            _ => field.push(c),
        }
    }
    if any || !field.is_empty() {
        fields.push(field);
        out.push((start, fields));
    }
    out
}

/// [`rows`] for the importers of the comparison tools (`tools_common`).
pub(crate) fn csv_rows(text: &str, delimiter: char, limit: usize) -> Vec<(usize, Vec<String>)> {
    rows(text, delimiter, limit)
}

/// The delimiter with the most constant field count above one over the first 50 rows.
fn detect_delimiter(text: &str) -> char {
    let mut best = (',', 0_usize, 0_usize);
    for d in DELIMITERS {
        let sample = rows(text, d, 50);
        let mut counts: BTreeMap<usize, usize> = BTreeMap::new();
        for (_, r) in &sample {
            *counts.entry(r.len()).or_insert(0) += 1;
        }
        let Some((&width, &hits)) = counts
            .iter()
            .filter(|(w, _)| **w > 1)
            .max_by_key(|(w, n)| (**n, **w))
        else {
            continue;
        };
        // all rows agreeing beats most rows agreeing; then the wider table
        let score = hits * 1000 / sample.len().max(1);
        if (score, width) > (best.1, best.2) {
            best = (d, score, width);
        }
    }
    best.0
}

fn is_number(s: &str) -> bool {
    let t = s.trim().replace([',', '\'', ' '], "");
    !t.is_empty() && t.parse::<f64>().is_ok()
}

fn looks_like_header(first: &[String]) -> bool {
    let mut seen = std::collections::HashSet::new();
    first.iter().all(|f| {
        let t = f.trim();
        !t.is_empty() && !is_number(t) && seen.insert(t.to_lowercase())
    })
}

/// A date with slashes: `(first, second, year, time)`.
type Slashed = (i8, i8, i16, Option<(i8, i8, i8)>);

fn slashed(raw: &str) -> Option<Slashed> {
    static SLASH: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^(\d{1,2})/(\d{1,2})/(\d{4})(?:,?\s+(\d{1,2}):(\d{2})(?::(\d{2}))?)?$")
            .ok()
    });
    let caps = SLASH.as_ref()?.captures(raw.trim())?;
    let num = |group: usize| caps.get(group).and_then(|m| m.as_str().parse::<i8>().ok());
    let time = match (num(4), num(5)) {
        (Some(hour), Some(minute)) => Some((hour, minute, num(6).unwrap_or(0))),
        _ => None,
    };
    Some((num(1)?, num(2)?, caps.get(3)?.as_str().parse().ok()?, time))
}

fn cell_time(
    raw: &str,
    zone: &(jiff::tz::TimeZone, String),
    day_first: Option<bool>,
) -> Option<Claimed> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(c) = text::parse_date(s, zone, "column") {
        return Some(c);
    }
    if let Some((a, b, year, time)) = slashed(s) {
        let (day, month) = if day_first? { (a, b) } else { (b, a) };
        return text::local_time((year, month, day), time, zone, "column");
    }
    // seconds or milliseconds since the epoch
    if s.chars().all(|c| c.is_ascii_digit()) && (s.len() == 10 || s.len() == 13) {
        let n: i64 = s.parse().ok()?;
        let ms = if s.len() == 10 { n * 1000 } else { n };
        return Some(Claimed {
            ms,
            tz: Some("+00:00".into()),
            from: "column",
            ..Claimed::default()
        });
    }
    None
}

/// Decide the order of slashed dates from the values: a first number above 12 means day first, a
/// second number above 12 month first. No such value: undecided.
fn slash_order(values: &[&str]) -> Option<bool> {
    let parts: Vec<(i8, i8)> = values
        .iter()
        .filter_map(|v| slashed(v).map(|(a, b, _, _)| (a, b)))
        .collect();
    if parts.iter().any(|(a, _)| *a > 12) {
        Some(true)
    } else if parts.iter().any(|(_, b)| *b > 12) {
        Some(false)
    } else {
        None
    }
}

/// A table read from a file.
struct Table {
    encoding: &'static str,
    delimiter: char,
    has_header: bool,
    headers: Vec<String>,
    data: Vec<Row>,
    sha: String,
    cut: bool,
}

fn read(path: &Path) -> Result<Table> {
    let (raw, cut) = text::read_capped(path, MAX_FILE)?;
    if !raw.is_empty() && !text::looks_textual(&raw[..raw.len().min(64 * 1024)]) {
        return Err(text::not_a("a table in text form"));
    }
    let (decoded, encoding) = text::decode(&raw);
    let delimiter = detect_delimiter(&decoded);
    let mut data = rows(&decoded, delimiter, usize::MAX);
    data.retain(|(_, r)| r.iter().any(|f| !f.trim().is_empty()));
    let width = data.iter().map(|(_, r)| r.len()).max().unwrap_or(0);
    let has_header = data.first().is_some_and(|(_, r)| looks_like_header(r)) && data.len() > 1;
    let mut headers: Vec<String> = if has_header {
        data.remove(0)
            .1
            .iter()
            .map(|h| h.trim().to_string())
            .collect()
    } else {
        Vec::new()
    };
    for i in headers.len()..width {
        headers.push(format!("Column {}", i + 1));
    }
    Ok(Table {
        encoding,
        delimiter,
        has_header,
        headers,
        data,
        sha: text::sha_hex(&raw),
        cut,
    })
}

fn suggest(t: &Table, zone: &(jiff::tz::TimeZone, String)) -> Mapping {
    let column = |i: usize| -> Vec<&str> {
        t.data
            .iter()
            .filter_map(|(_, r)| r.get(i).map(String::as_str))
            .filter(|v| !v.trim().is_empty())
            .collect()
    };
    let mut time = None;
    let mut day_first = None;
    for (i, h) in t.headers.iter().enumerate() {
        let name = h.to_lowercase();
        if !t.has_header || !TIME_WORDS.iter().any(|w| name.contains(w)) {
            continue;
        }
        let values = column(i);
        let order = slash_order(&values);
        // undecided slashed dates still count as dates here: the assistant asks for their order
        let ok = values
            .iter()
            .filter(|v| cell_time(v, zone, order.or(Some(true))).is_some())
            .count();
        if !values.is_empty() && ok * 10 >= values.len() * 9 {
            time = Some(i);
            day_first = order;
            break;
        }
    }
    Mapping {
        text: (0..t.headers.len()).filter(|i| Some(*i) != time).collect(),
        time,
        day_first,
        ..Mapping::default()
    }
}

/// Look at a CSV file the way the import assistant does: encoding, delimiter, header, the first
/// 20 rows and the suggested columns.
pub fn preview(path: &Path) -> Result<Preview> {
    preview_in(path, &FileOptions::default())
}

/// [`preview`] with a fixed zone for dates without one.
pub fn preview_in(path: &Path, opts: &FileOptions<'_>) -> Result<Preview> {
    let t = read(path)?;
    let suggestion = suggest(&t, &opts.zone());
    Ok(Preview {
        encoding: t.encoding,
        delimiter: t.delimiter,
        has_header: t.has_header,
        rows: t.data.iter().take(20).map(|(_, r)| r.clone()).collect(),
        total_rows: t.data.len(),
        headers: t.headers,
        suggestion,
    })
}

/// Recognise a table: readable text in which one delimiter gives the same field count, above one,
/// on every one of the first rows. Exports that happen to be CSV (Readwise, Discord) are claimed
/// by their own importers with a higher confidence.
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    if !text::looks_textual(&s.head) {
        return None;
    }
    let (head, _) = text::decode(&s.head);
    let lower = head.trim_start().to_lowercase();
    if lower.starts_with('<') || lower.starts_with('{') || lower.starts_with('[') {
        return None;
    }
    // the last line of the head may be cut: leave it out unless the file is whole
    let whole = usize::try_from(s.size).unwrap_or(usize::MAX) <= s.head.len();
    let body = if whole {
        head.as_str()
    } else {
        head.rsplit_once('\n').map_or("", |(a, _)| a)
    };
    let delimiter = detect_delimiter(body);
    let sample = rows(body, delimiter, 50);
    let width = sample.first().map_or(0, |(_, r)| r.len());
    let named = matches!(text::ext(&s.path).as_str(), "csv" | "tsv");
    if width < 2 || sample.len() < 2 || sample.iter().any(|(_, r)| r.len() != width) {
        return None;
    }
    Some(if named { 0.6 } else { 0.3 })
}

/// Parse a CSV file with the suggested columns.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    parse_with(path, &FileOptions::default())
}

/// Parse a CSV file with the column choice in `opts.csv` (else the suggestion). The default
/// answer to "Whose words are these?" is `Mine`; a speaker column overrides it row by row.
#[allow(
    clippy::too_many_lines,
    reason = "columns, rows and conversations of one table in order"
)]
pub fn parse_with(path: &Path, opts: &FileOptions<'_>) -> Result<Vec<Parsed>> {
    let t = read(path)?;
    let zone = opts.zone();
    let mut map = opts.csv.clone().unwrap_or_else(|| suggest(&t, &zone));
    if map.text.is_empty() {
        map.text = (0..t.headers.len())
            .filter(|i| Some(*i) != map.time && Some(*i) != map.group && Some(*i) != map.speaker)
            .collect();
    }
    if map.day_first.is_none() {
        if let Some(i) = map.time {
            let values: Vec<&str> = t
                .data
                .iter()
                .filter_map(|(_, r)| r.get(i).map(String::as_str))
                .collect();
            map.day_first = slash_order(&values);
        }
    }
    let whose = opts.whose.unwrap_or(Whose::Mine);
    let doc = text::doc_id(&opts.identity_path(path));
    let title = text::stem(path);
    let header = |i: usize| t.headers.get(i).map_or("", String::as_str);
    let mut base_meta = json!({
        "path": text::absolute(path).to_string_lossy(),
        "content_sha256": t.sha,
        "encoding": t.encoding,
        "delimiter": t.delimiter.to_string(),
        "has_header": t.has_header,
        "columns": t.headers,
        "mapping": {
            "text": map.text.iter().map(|i| header(*i)).collect::<Vec<_>>(),
            "time": map.time.map(header),
            "speaker": map.speaker.map(header),
            "group": map.group.map(header),
            "day_first": map.day_first,
        },
        "rows": t.data.len(),
    });
    text::note_whose(
        &mut base_meta,
        whose,
        if opts.whose.is_some() {
            "hub"
        } else {
            "default"
        },
    );
    if t.cut {
        text::warn(&mut base_meta, "W_FILE_TOO_LARGE");
    }

    let mut groups: Vec<(String, Vec<NormMessage>)> = Vec::new();
    let mut unparsed = 0_u64;
    for (line, row) in &t.data {
        let cell = |i: usize| row.get(i).map_or("", |v| v.trim());
        let body = if let [only] = map.text.as_slice() {
            cell(*only).to_string()
        } else {
            map.text
                .iter()
                .filter(|i| !cell(**i).is_empty())
                .map(|i| format!("{}: {}", header(*i), cell(*i)))
                .collect::<Vec<_>>()
                .join("\n")
        };
        if body.trim().is_empty() {
            continue;
        }
        let claimed = map.time.and_then(|i| {
            let c = cell_time(cell(i), &zone, map.day_first);
            if c.is_none() && !cell(i).is_empty() {
                unparsed += 1;
            }
            c
        });
        let said = map.speaker.map(cell).filter(|v| !v.is_empty());
        let (speaker, author, name) = if let Some(v) = said {
            match map.speaker_values.get(v).map(String::as_str) {
                Some("user") => ("user", "human", None),
                Some("assistant") => ("assistant", "machine", Some(v.to_string())),
                _ => ("other", "quoted", Some(v.to_string())),
            }
        } else {
            let (speaker, author) = text::voice(whose, &body);
            (speaker, author, None)
        };
        let mut meta = json!({"row": line});
        if let Some(c) = &claimed {
            c.stamp(&mut meta);
            if c.day_only {
                meta["claimed_precision"] = json!("day");
            }
        }
        let group = map.group.map(cell).unwrap_or_default().to_string();
        let message = NormMessage {
            // 04 §6.1: `<file_sha>#<row number>`; rows of a longer re-export are found by text
            external_id: format!("{}#{line}", t.sha),
            speaker: speaker.into(),
            author: author.into(),
            display_name: name,
            claimed_at_ms: claimed.map(|c| c.ms),
            text: body,
            meta,
            is_file: true,
            ..NormMessage::default()
        };
        match groups.iter_mut().find(|(g, _)| *g == group) {
            Some((_, list)) => list.push(message),
            None => groups.push((group, vec![message])),
        }
    }
    if unparsed > 0 {
        base_meta["warnings"]["W_DATE_UNPARSED"] = json!(unparsed);
        if map.day_first.is_none() && map.time.is_some() {
            base_meta["needs_user"] = json!("date_order");
        }
    }
    if groups.is_empty() {
        base_meta["error"] = json!({"code": "E_FORMAT_EMPTY", "kind": "permanent"});
        groups.push((String::new(), Vec::new()));
    }
    let parsed = groups
        .into_iter()
        .map(|(group, messages)| {
            let mut meta = base_meta.clone();
            let grouped = map.group.is_some();
            if grouped {
                meta["group"] = json!(group);
            }
            Parsed {
                conv: NormConversation {
                    external_id: if grouped {
                        format!("{doc}#{group}")
                    } else {
                        doc.clone()
                    },
                    title: Some(if grouped && !group.is_empty() {
                        format!("{title} \u{B7} {group}")
                    } else {
                        title.clone()
                    }),
                    meta,
                    ..NormConversation::default()
                },
                messages,
            }
        })
        .collect();
    Ok(text::versioned(parsed, PARSER_VERSION))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zone() -> (jiff::tz::TimeZone, String) {
        (jiff::tz::TimeZone::UTC, "UTC".into())
    }

    #[test]
    fn quotes_and_line_breaks() {
        let r = rows("a;\"b; \"\"c\"\"\nd\";e\r\n\r\nf;g;h\n", ';', usize::MAX);
        assert_eq!(
            r,
            [
                (1, vec!["a".to_string(), "b; \"c\"\nd".into(), "e".into()]),
                (4, vec!["f".into(), "g".into(), "h".into()])
            ]
        );
    }

    #[test]
    fn delimiters() {
        assert_eq!(detect_delimiter("a;b;c\n1,5;2;3\n4;5;6\n"), ';');
        assert_eq!(detect_delimiter("a,b\n\"x; y\",2\n"), ',');
        assert_eq!(detect_delimiter("a\tb\tc\n1\t2\t3\n"), '\t');
        assert_eq!(detect_delimiter("a|b\n1|2\n"), '|');
        assert_eq!(detect_delimiter("just one column\nof words\n"), ',');
    }

    #[test]
    fn headers_and_dates() {
        assert!(looks_like_header(&["Datum".into(), "Betrag".into()]));
        assert!(!looks_like_header(&["Datum".into(), "4.80".into()]));
        assert!(!looks_like_header(&["a".into(), "A".into()]));
        let z = zone();
        assert_eq!(
            cell_time("1772535600", &z, None).map(|c| c.ms),
            Some(1_772_535_600_000)
        );
        assert_eq!(cell_time("03/04/2026", &z, None), None);
        assert_eq!(
            cell_time("03/04/2026", &z, Some(true)).map(|c| c.ms),
            Some(1_775_217_600_000)
        );
        assert_eq!(slash_order(&["03/04/2026", "25/04/2026"]), Some(true));
        assert_eq!(slash_order(&["03/04/2026", "04/25/2026"]), Some(false));
        assert_eq!(slash_order(&["03/04/2026"]), None);
    }
}
