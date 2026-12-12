//! Gemini in Google Takeout (04 §15.9): `Takeout/My Activity/Gemini Apps/MyActivity.json` (or the
//! HTML variant), as a ZIP, an unpacked folder or the bare file. Takeout knows no conversations:
//! every entry is one prompt with its answer, and entries less than 30 minutes apart are grouped
//! into one conversation. Answers are HTML and are stored as Markdown.

use super::chatgpt_export::common::{
    self, key_pos, mime_of, rfc3339, sha8, short, str_field, Input, Span, Warnings,
};
use super::{NormConversation, NormMessage, Parsed, Sniff};
use crate::error::{Error, Result};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;

/// `sources.kind`
pub const KIND: &str = "gemini_takeout";
/// Source family for the cross-check of 04 §6.3 (`gemini_takeout`, `browser_ext:gemini`, `gemini_cli`).
pub const FAMILY: &str = "google";
/// Goes to `records.meta.pv`.
pub const PARSER_VERSION: u32 = 1;

/// A new conversation starts when the previous entry is more than 30 minutes back.
const GROUP_GAP_MS: i64 = 30 * 60 * 1000;
/// Title prefixes Takeout puts before the prompt, by language. Further ones are learned from the
/// file itself (see [`learn_prefix`]).
const KNOWN_PREFIXES: &[&str] = &["Eingegebener Prompt: ", "Prompted "];
/// A learned prefix is at most this long.
const PREFIX_MAX_CHARS: usize = 40;
/// A prefix is only learned from at least this many entries.
const PREFIX_MIN_ENTRIES: usize = 5;

fn about_gemini(s: &str) -> bool {
    let l = s.to_lowercase();
    l.contains("gemini") || l.contains("bard")
}

fn has_ext(base: &str, exts: &[&str]) -> bool {
    Path::new(base)
        .extension()
        .and_then(|x| x.to_str())
        .is_some_and(|x| exts.iter().any(|e| x.eq_ignore_ascii_case(e)))
}

/// An activity file by its place: a `.json`/`.html` file in a folder named after Gemini (folder
/// and file names are localized, e.g. `Meine Aktivitäten/Gemini-Apps/MeineAktivitäten.html`).
fn in_gemini_folder(name: &str) -> bool {
    let name = name.replace('\\', "/");
    let Some((folder, base)) = name.rsplit_once('/') else {
        return false;
    };
    has_ext(base, &["json", "html", "htm"]) && about_gemini(common::base_name(folder))
}

/// The first bytes of an activity file: JSON entries with `header`, `title` and `time`, or the
/// HTML cells, and Gemini named in them.
fn head_is_activity(head: &[u8]) -> bool {
    let text = String::from_utf8_lossy(head);
    if !about_gemini(&text) {
        return false;
    }
    let first = head.iter().find(|b| !b.is_ascii_whitespace());
    if first == Some(&b'[') {
        return key_pos(head, "header").is_some()
            && key_pos(head, "title").is_some()
            && key_pos(head, "time").is_some();
    }
    first == Some(&b'<') && text.contains("outer-cell") && text.contains("content-cell")
}

/// Recognise a candidate by content (04 §14.2): the Takeout file structure plus the `header` field
/// of the first entry. Confidence 0..1.
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    if s.zip_entries.is_empty() && s.dir_entries.is_empty() {
        return head_is_activity(&s.head).then_some(0.85);
    }
    let names: Vec<&str> = if s.zip_entries.is_empty() {
        s.dir_entries.iter().map(String::as_str).collect()
    } else {
        s.zip_entries.iter().map(|(n, _)| n.as_str()).collect()
    };
    // A folder listing stops at depth 3; the activity file of a whole Takeout lies deeper.
    let hinted = names.iter().any(|n| {
        in_gemini_folder(n)
            || n.replace('\\', "/")
                .split('/')
                .any(|c| c == "Takeout" || about_gemini(c))
            || common::base_name(n)
                .to_lowercase()
                .starts_with("myactivity")
    });
    if !hinted {
        return None;
    }
    let mut input = Input::open(&s.path).ok()?;
    let (json_files, html_files) = activity_files(&input);
    let first = json_files.first().or_else(|| html_files.first()).copied()?;
    let head = input.peek(first).ok()?;
    head_is_activity(&head).then_some(0.95)
}

/// The JSON and HTML activity files of an input.
fn activity_files(input: &Input) -> (Vec<usize>, Vec<usize>) {
    let mut found = if input.is_single_file() {
        vec![0]
    } else {
        input.find(|e| in_gemini_folder(&e.name))
    };
    if found.is_empty() {
        found = input.find(|e| {
            e.base().to_lowercase().starts_with("myactivity")
                && has_ext(e.base(), &["json", "html", "htm"])
        });
    }
    let is_html = |i: &usize| has_ext(input.entries[*i].base(), &["html", "htm"]);
    let html: Vec<usize> = found.iter().copied().filter(is_html).collect();
    let json: Vec<usize> = found.into_iter().filter(|i| !is_html(i)).collect();
    (json, html)
}

/// One Takeout entry.
#[derive(Debug)]
struct Activity {
    title: String,
    time: Option<i64>,
    tz: Option<String>,
    /// The date as written, when it could not be read.
    raw_date: Option<String>,
    html: Vec<String>,
    files: Vec<String>,
    folder: String,
    seq: usize,
    sort: i64,
}

/// What a JSON entry is.
enum Item {
    Activity(Activity),
    /// Belongs to another Google product.
    Foreign,
    Broken,
}

fn json_activity(v: &Value, folder: &str, seq: usize, warn: &mut Warnings) -> Item {
    let Some(title) = str_field(v, "title") else {
        return Item::Broken;
    };
    let header = str_field(v, "header");
    let products: Vec<&str> = v
        .get("products")
        .and_then(Value::as_array)
        .map(|p| p.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if (header.is_some() || !products.is_empty())
        && !header.is_some_and(about_gemini)
        && !products.iter().any(|p| about_gemini(p))
    {
        return Item::Foreign;
    }
    let stamp = str_field(v, "time").and_then(rfc3339);
    if stamp.is_none() {
        warn.add("W_DATE_UNPARSED");
    }
    let strings = |key: &str, field: Option<&str>| -> Vec<String> {
        v.get(key)
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| match field {
                        Some(f) => x.get(f).and_then(Value::as_str),
                        None => x.as_str(),
                    })
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };
    Item::Activity(Activity {
        title: title.to_string(),
        time: stamp.as_ref().map(|s| s.0),
        tz: stamp.and_then(|s| s.1),
        raw_date: None,
        html: strings("safeHtmlItem", Some("html")),
        files: strings("attachedFiles", None),
        folder: folder.to_string(),
        seq,
        sort: 0,
    })
}

/// The most frequent common title prefix (04 §15.9): shared by at least 60 % of the entries, at
/// most 40 characters, ending in a space or a colon. Known prefixes are left to the known list,
/// and a "prefix" after which every title reads the same is no prompt marker.
fn learn_prefix(titles: &[&str]) -> Option<String> {
    if titles.len() < PREFIX_MIN_ENTRIES {
        return None;
    }
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for t in titles {
        for (n, (i, c)) in t.char_indices().enumerate() {
            if n >= PREFIX_MAX_CHARS {
                break;
            }
            if c == ' ' || c == ':' {
                *counts.entry(&t[..i + c.len_utf8()]).or_insert(0) += 1;
            }
        }
    }
    let need = (titles.len() * 3).div_ceil(5);
    counts
        .into_iter()
        .filter(|(p, n)| {
            *n >= need
                && !KNOWN_PREFIXES
                    .iter()
                    .any(|k| p.starts_with(k) || k.starts_with(p))
        })
        .filter(|(p, n)| {
            let rest: std::collections::HashSet<&str> = titles
                .iter()
                .filter_map(|t| t.strip_prefix(p))
                .map(str::trim)
                .collect();
            !rest.contains("") && rest.len() * 2 >= *n
        })
        .max_by_key(|(p, n)| (*n, p.len()))
        .map(|(p, _)| p.to_string())
}

/// The prompt inside a title, when the title carries one.
fn strip_prefix<'a>(title: &'a str, learned: Option<&str>) -> Option<&'a str> {
    KNOWN_PREFIXES
        .iter()
        .copied()
        .chain(learned)
        .find_map(|p| title.strip_prefix(p))
}

// ---------------------------------------------------------------------------------------------
// HTML → Markdown

/// One piece of an HTML text.
enum Tok<'a> {
    Text(&'a str),
    Open(String, &'a str),
    Close(String),
}

/// Split HTML into text and tags. Comments, scripts and styles are dropped; broken markup is
/// kept as text.
fn tokens(html: &str) -> Vec<Tok<'_>> {
    let mut out = Vec::new();
    let mut rest = html;
    while !rest.is_empty() {
        let Some(lt) = rest.find('<') else {
            out.push(Tok::Text(rest));
            break;
        };
        if lt > 0 {
            out.push(Tok::Text(&rest[..lt]));
        }
        let tag = &rest[lt..];
        if let Some(c) = tag.strip_prefix("<!--") {
            rest = c.find("-->").map_or("", |e| &c[e + 3..]);
            continue;
        }
        let inner = &tag[1..];
        let closing = inner.starts_with('/');
        let body = if closing { &inner[1..] } else { inner };
        let name_len = body
            .find(|c: char| !c.is_ascii_alphanumeric())
            .unwrap_or(body.len());
        if name_len == 0 {
            out.push(Tok::Text("<"));
            rest = inner;
            continue;
        }
        let name = body[..name_len].to_ascii_lowercase();
        // The tag ends at the first `>` outside quotes.
        let mut quote: Option<char> = None;
        let mut end = None;
        for (i, c) in body[name_len..].char_indices() {
            match (quote, c) {
                (None, '"' | '\'') => quote = Some(c),
                (Some(q), c) if c == q => quote = None,
                (None, '>') => {
                    end = Some(name_len + i);
                    break;
                }
                _ => {}
            }
        }
        let Some(end) = end else {
            break; // an unfinished tag at the end of the text
        };
        let attrs = &body[name_len..end];
        rest = &body[end + 1..];
        if closing {
            out.push(Tok::Close(name));
        } else if name == "script" || name == "style" {
            let close = format!("</{name}");
            rest = rest
                .to_ascii_lowercase()
                .find(&close)
                .map_or("", |i| &rest[i..]);
        } else {
            out.push(Tok::Open(name, attrs));
        }
    }
    out
}

/// The value of one attribute (`href="…"`).
fn attr(attrs: &str, name: &str) -> Option<String> {
    let lower = attrs.to_ascii_lowercase();
    let mut from = 0;
    while let Some(off) = lower[from..].find(name) {
        let at = from + off;
        let before_ok = at == 0 || lower.as_bytes()[at - 1].is_ascii_whitespace();
        let after = attrs[at + name.len()..].trim_start();
        if before_ok && after.starts_with('=') {
            let v = after[1..].trim_start();
            let value = match v.chars().next() {
                Some(q @ ('"' | '\'')) => v[1..].split(q).next().unwrap_or(""),
                _ => v.split_whitespace().next().unwrap_or(""),
            };
            return Some(entities(value));
        }
        from = at + name.len();
    }
    None
}

/// Decode the character references that occur in exported text.
fn entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let tail = &rest[amp..];
        let semi = tail.char_indices().take(12).find(|(_, c)| *c == ';');
        let decoded = semi.and_then(|(end, _)| {
            let name = &tail[1..end];
            let ch = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" | "emsp" | "ensp" | "thinsp" => Some(' '),
                "hellip" => Some('\u{2026}'),
                "mdash" => Some('\u{2014}'),
                "ndash" => Some('\u{2013}'),
                _ => {
                    let code = name.strip_prefix('#')?;
                    let n = match code.strip_prefix(['x', 'X']) {
                        Some(h) => u32::from_str_radix(h, 16).ok()?,
                        None => code.parse().ok()?,
                    };
                    char::from_u32(n)
                }
            }?;
            Some((ch, end))
        });
        if let Some((ch, end)) = decoded {
            out.push(ch);
            rest = &tail[end + 1..];
        } else {
            out.push('&');
            rest = &tail[1..];
        }
    }
    out.push_str(rest);
    out
}

/// Builds Markdown while the tokens go by.
#[derive(Default)]
struct Md {
    out: String,
    /// Open lists: `None` bulleted, `Some(n)` numbered with the last number used.
    lists: Vec<Option<u32>>,
    /// Open links with the target they close with.
    links: Vec<Option<String>>,
    pre: bool,
    /// Cells of the current table row and the number of finished rows.
    cells: usize,
    rows: usize,
}

impl Md {
    fn line(&mut self) {
        let kept = self.out.trim_end_matches(' ').len();
        self.out.truncate(kept);
        if !self.out.is_empty() && !self.out.ends_with('\n') {
            self.out.push('\n');
        }
    }
    fn block(&mut self) {
        self.line();
        if !self.out.is_empty() && !self.out.ends_with("\n\n") {
            self.out.push('\n');
        }
    }
    fn text(&mut self, raw: &str) {
        let t = entities(raw);
        if self.pre {
            self.out.push_str(&t);
            return;
        }
        for c in t.chars() {
            if c.is_whitespace() {
                if !self.out.is_empty() && !self.out.ends_with([' ', '\n']) {
                    self.out.push(' ');
                }
            } else {
                self.out.push(c);
            }
        }
    }
    fn open(&mut self, name: &str, attrs: &str) {
        match name {
            "p" | "div" | "section" | "article" | "header" | "footer" | "main" | "table" => {
                self.block();
                if name == "table" {
                    self.rows = 0;
                }
            }
            "br" => {
                let kept = self.out.trim_end_matches(' ').len();
                self.out.truncate(kept);
                self.out.push('\n');
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.block();
                let level = name[1..].parse::<usize>().unwrap_or(1);
                self.out.push_str(&"#".repeat(level));
                self.out.push(' ');
            }
            "b" | "strong" => self.out.push_str("**"),
            "i" | "em" => self.out.push('*'),
            "code" if !self.pre => self.out.push('`'),
            "pre" => {
                self.block();
                self.out.push_str("```\n");
                self.pre = true;
            }
            "a" => {
                let href = attr(attrs, "href").filter(|h| {
                    h.starts_with("http://")
                        || h.starts_with("https://")
                        || h.starts_with("mailto:")
                });
                if href.is_some() {
                    self.out.push('[');
                }
                self.links.push(href);
            }
            "ul" => self.lists.push(None),
            "ol" => self.lists.push(Some(0)),
            "li" => {
                self.line();
                self.out
                    .push_str(&"  ".repeat(self.lists.len().saturating_sub(1)));
                match self.lists.last_mut() {
                    Some(Some(n)) => {
                        *n += 1;
                        let _ = write!(self.out, "{n}. ");
                    }
                    _ => self.out.push_str("- "),
                }
            }
            "blockquote" => {
                self.block();
                self.out.push_str("> ");
            }
            "hr" => {
                self.block();
                self.out.push_str("---");
                self.block();
            }
            "tr" => {
                self.line();
                self.out.push('|');
                self.cells = 0;
            }
            "td" | "th" => self.out.push(' '),
            "img" => {
                let src = attr(attrs, "src")
                    .filter(|s| s.starts_with("http://") || s.starts_with("https://"));
                match src {
                    Some(s) => {
                        let alt = attr(attrs, "alt").unwrap_or_default();
                        let _ = write!(self.out, "![{alt}]({s})");
                    }
                    None => self.out.push_str("[image]"),
                }
            }
            _ => {}
        }
    }
    fn close(&mut self, name: &str) {
        match name {
            "p" | "div" | "section" | "article" | "header" | "footer" | "main" | "table" | "h1"
            | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote" => self.block(),
            "b" | "strong" => self.out.push_str("**"),
            "i" | "em" => self.out.push('*'),
            "code" if !self.pre => self.out.push('`'),
            "pre" => {
                self.pre = false;
                if !self.out.ends_with('\n') {
                    self.out.push('\n');
                }
                self.out.push_str("```");
                self.block();
            }
            "a" => {
                if let Some(Some(href)) = self.links.pop() {
                    let _ = write!(self.out, "]({href})");
                }
            }
            "ul" | "ol" => {
                self.lists.pop();
                if self.lists.is_empty() {
                    self.block();
                } else {
                    self.line();
                }
            }
            "td" | "th" => {
                self.out.push_str(" |");
                self.cells += 1;
            }
            "tr" => {
                if self.rows == 0 && self.cells > 0 {
                    self.out.push('\n');
                    self.out.push('|');
                    self.out.push_str(&"---|".repeat(self.cells));
                }
                self.rows += 1;
            }
            _ => {}
        }
    }
    fn finish(self) -> String {
        let mut out = String::with_capacity(self.out.len());
        let mut blank = 0;
        let mut code = false;
        for l in self.out.lines() {
            if l.trim_end() == "```" {
                code = !code;
            }
            // Inside a code block every line stays as it is.
            let l = if code { l } else { l.trim_end() };
            if l.is_empty() && !code {
                blank += 1;
                if blank > 1 {
                    continue;
                }
            } else {
                blank = 0;
            }
            out.push_str(l);
            out.push('\n');
        }
        out.trim().to_string()
    }
}

/// HTML → Markdown, links kept (04 §15.9). The words are not changed, only the markup.
#[must_use]
pub fn html_to_markdown(html: &str) -> String {
    let mut md = Md::default();
    for t in tokens(html) {
        match t {
            Tok::Text(s) => md.text(s),
            Tok::Open(name, attrs) => md.open(&name, attrs),
            Tok::Close(name) => md.close(&name),
        }
    }
    md.finish()
}

/// The text of an HTML fragment without any markup, white space collapsed.
fn plain(html: &str) -> String {
    let mut out = String::new();
    for t in tokens(html) {
        if let Tok::Text(s) = t {
            out.push_str(&entities(s));
        } else {
            out.push(' ');
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---------------------------------------------------------------------------------------------
// HTML variant (`MyActivity.html`)

/// Offset in seconds of a zone as Takeout writes it. Abbreviations that mean different zones in
/// different countries are not guessed.
fn zone_offset(zone: &str) -> Option<i32> {
    let z = zone.trim().to_ascii_uppercase();
    let fixed = match z.as_str() {
        "Z" | "UTC" | "GMT" | "WET" => Some(0),
        "CET" | "MEZ" | "WEST" => Some(1),
        "CEST" | "MESZ" | "EET" => Some(2),
        "EEST" => Some(3),
        "EST" => Some(-5),
        "EDT" => Some(-4),
        "MST" | "PDT" => Some(-7),
        "MDT" => Some(-6),
        "PST" => Some(-8),
        _ => None,
    };
    if let Some(h) = fixed {
        return Some(h * 3600);
    }
    let rest = z
        .strip_prefix("UTC")
        .or_else(|| z.strip_prefix("GMT"))
        .unwrap_or(&z);
    let (sign, digits) = match rest.chars().next()? {
        '+' => (1, &rest[1..]),
        '-' | '\u{2212}' => (-1, rest.trim_start_matches(['-', '\u{2212}'])),
        _ => return None,
    };
    let (h, m) = match digits.split_once(':') {
        Some((h, m)) => (h.parse::<i32>().ok()?, m.parse::<i32>().ok()?),
        None if digits.len() == 4 => (digits[..2].parse().ok()?, digits[2..].parse().ok()?),
        None => (digits.parse().ok()?, 0),
    };
    (h <= 14 && m < 60).then_some(sign * (h * 3600 + m * 60))
}

fn month(name: &str) -> Option<i8> {
    let l = name.to_lowercase();
    let key: String = l.chars().take(3).collect();
    Some(match key.as_str() {
        "jan" => 1,
        "feb" => 2,
        "mar" | "mär" | "mrz" => 3,
        "apr" => 4,
        "may" | "mai" => 5,
        "jun" => 6,
        "jul" => 7,
        "aug" => 8,
        "sep" => 9,
        "oct" | "okt" => 10,
        "nov" => 11,
        "dec" | "dez" => 12,
        _ => return None,
    })
}

/// A date as the HTML variant prints it, in the English and German forms
/// (`Apr 2, 2025, 9:41:12 AM CEST`, `2 Apr 2025, 09:41:12 CEST`, `02.04.2025, 09:41:12 MESZ`).
/// Returns ms since epoch and the zone as written; `None` when the form or the zone is unknown.
fn parse_date(s: &str) -> Option<(i64, String)> {
    static FORMS: std::sync::LazyLock<Vec<regex::Regex>> = std::sync::LazyLock::new(|| {
        [
            r"^(?P<mon>\p{L}{3,9})\.? (?P<d>\d{1,2}), (?P<y>\d{4}),? (?P<h>\d{1,2}):(?P<mi>\d{2}):(?P<s>\d{2}) ?(?P<ap>[AaPp][Mm])? ?(?P<z>\S+)?$",
            r"^(?P<d>\d{1,2})\.? (?P<mon>\p{L}{3,9})\.? (?P<y>\d{4}),? (?P<h>\d{1,2}):(?P<mi>\d{2}):(?P<s>\d{2}) ?(?P<ap>[AaPp][Mm])? ?(?P<z>\S+)?$",
            r"^(?P<d>\d{1,2})\.(?P<m>\d{1,2})\.(?P<y>\d{4}),? (?P<h>\d{1,2}):(?P<mi>\d{2}):(?P<s>\d{2}) ?(?P<z>\S+)?$",
        ]
        .iter()
        .filter_map(|p| regex::Regex::new(p).ok())
        .collect()
    });
    let clean = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let c = FORMS.iter().find_map(|re| re.captures(&clean))?;
    let num = |k: &str| c.name(k).and_then(|m| m.as_str().parse::<i16>().ok());
    let mon = match c.name("mon") {
        Some(m) => month(m.as_str())?,
        None => i8::try_from(num("m")?).ok()?,
    };
    let mut hour = num("h")?;
    match c.name("ap").map(|m| m.as_str().to_ascii_lowercase()) {
        Some(ap) if ap == "pm" && hour < 12 => hour += 12,
        Some(ap) if ap == "am" && hour == 12 => hour = 0,
        _ => {}
    }
    let zone = c.name("z")?.as_str();
    let offset = jiff::tz::Offset::from_seconds(zone_offset(zone)?).ok()?;
    let dt = jiff::civil::DateTime::new(
        num("y")?,
        mon,
        i8::try_from(num("d")?).ok()?,
        i8::try_from(hour).ok()?,
        i8::try_from(num("mi")?).ok()?,
        i8::try_from(num("s")?).ok()?,
        0,
    )
    .ok()?;
    Some((
        offset.to_timestamp(dt).ok()?.as_millisecond(),
        zone.to_string(),
    ))
}

/// Split an HTML fragment at its `<br>` tags.
fn split_br(html: &str) -> Vec<&str> {
    let lower = html.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut from = 0;
    let mut at = 0;
    while let Some(off) = lower[at..].find("<br") {
        let start = at + off;
        let Some(end) = lower[start..].find('>') else {
            break;
        };
        out.push(&html[from..start]);
        from = start + end + 1;
        at = from;
    }
    out.push(&html[from..]);
    out
}

/// The entries of `MyActivity.html`: one `outer-cell` per entry, the prompt, the date and the
/// answer in its first `content-cell`. Returns the entries and the number of cells of other
/// products.
fn html_activities(
    text: &str,
    folder: &str,
    seq0: usize,
    warn: &mut Warnings,
) -> (Vec<Activity>, u64) {
    let mut out = Vec::new();
    let mut foreign = 0_u64;
    for cell in text.split("class=\"outer-cell").skip(1) {
        let header = cell
            .find("class=\"header-cell")
            .map(|i| &cell[i..])
            .and_then(|h| {
                h.find("</div>")
                    .map(|e| plain(&format!("<div {}", &h[..e])))
            });
        if header.as_deref().is_some_and(|h| !about_gemini(h)) {
            foreign += 1;
            continue;
        }
        let body = cell.find("class=\"content-cell").and_then(|i| {
            let b = &cell[i..];
            let b = &b[b.find('>')? + 1..];
            let b = b.find("class=\"content-cell").map_or(b, |e| &b[..e]);
            b.rfind("</div>").map(|e| &b[..e])
        });
        let Some(body) = body else {
            warn.add("W_PARSE_UNIT");
            continue;
        };
        let segs = split_br(body);
        let dated = segs
            .iter()
            .enumerate()
            .skip(1)
            .find_map(|(i, s)| parse_date(&plain(s)).map(|d| (i, d)));
        let looks_like_date = |s: &str| {
            let p = plain(s);
            p.len() < 60 && p.contains(':') && p.chars().filter(char::is_ascii_digit).count() >= 8
        };
        let (title_end, rest_from, time, tz, raw_date) = if let Some((i, (ms, zone))) = dated {
            (i, i + 1, Some(ms), Some(zone), None)
        } else {
            warn.add("W_DATE_UNPARSED");
            match segs.get(1) {
                Some(s) if looks_like_date(s) => (1, 2, None, None, Some(plain(s))),
                _ => (1, 1, None, None, None),
            }
        };
        let title = segs[..title_end.min(segs.len())]
            .iter()
            .map(|s| plain(s))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        if title.is_empty() {
            warn.add("W_PARSE_UNIT");
            continue;
        }
        let answer = segs
            .get(rest_from..)
            .map(|r| r.join("<br>"))
            .unwrap_or_default();
        out.push(Activity {
            title,
            time,
            tz,
            raw_date,
            html: if plain(&answer).is_empty() {
                Vec::new()
            } else {
                vec![answer]
            },
            files: Vec::new(),
            folder: folder.to_string(),
            seq: seq0 + out.len(),
            sort: 0,
        });
    }
    (out, foreign)
}

// ---------------------------------------------------------------------------------------------

/// The id of an entry: its time and the hash of its title (04 §6.1).
fn entry_id(a: &Activity, seen: &mut HashMap<String, u32>) -> String {
    let stamp = a
        .time
        .and_then(|t| jiff::Timestamp::from_millisecond(t).ok())
        .map_or_else(|| "nodate".to_string(), |t| t.to_string());
    let id = format!("{stamp}#{}", sha8(&a.title));
    if a.time.is_some() {
        return id;
    }
    // Without a date only the title tells entries apart: number the repeats.
    let n = seen.entry(id.clone()).or_insert(0);
    *n += 1;
    if *n == 1 {
        id
    } else {
        format!("{id}#{n}")
    }
}

fn attachments(a: &Activity, input: &mut Input) -> Result<Vec<Value>> {
    let mut out = Vec::new();
    for f in &a.files {
        let name = if a.folder.is_empty() {
            f.clone()
        } else {
            format!("{}/{f}", a.folder)
        };
        match input.find(|e| e.name == name).first().copied() {
            Some(i) => {
                let (sha, bytes) = input.sha256(i)?;
                out.push(json!({
                    "name": f, "entry": name, "sha256": sha, "bytes": bytes,
                    "mime": mime_of(f), "role": "original",
                }));
            }
            None => out.push(json!({"name": f, "role": "original", "missing": true})),
        }
    }
    Ok(out)
}

/// Turn one group of entries into a conversation.
fn conversation(
    group: &[Activity],
    learned: Option<&str>,
    input: &mut Input,
    seen: &mut HashMap<String, u32>,
) -> Result<Option<Parsed>> {
    let mut messages = Vec::new();
    let mut title: Option<String> = None;
    let mut first_id: Option<String> = None;
    for a in group {
        let id = entry_id(a, seen);
        let answer = a
            .html
            .iter()
            .map(|h| html_to_markdown(h))
            .filter(|m| !m.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        let mut meta = json!({});
        if let Some(tz) = &a.tz {
            meta["tz"] = json!(tz);
        }
        if let Some(raw) = &a.raw_date {
            meta["claimed_at_raw"] = json!(raw);
            meta["warning"] = json!("W_DATE_UNPARSED");
        }
        let Some(prompt) = strip_prefix(&a.title, learned) else {
            // No prompt (feedback, "Used Gemini Apps" …): a log line when there is content.
            if !answer.is_empty() {
                first_id.get_or_insert_with(|| id.clone());
                messages.push(NormMessage {
                    external_id: id,
                    speaker: "machine".into(),
                    author: "machine".into(),
                    display_name: Some("Gemini".into()),
                    claimed_at_ms: a.time,
                    text: format!("{}\n\n{answer}", a.title),
                    kind_hint: Some("log".into()),
                    meta,
                    ..NormMessage::default()
                });
            }
            continue;
        };
        first_id.get_or_insert_with(|| id.clone());
        let files = attachments(a, input)?;
        let mut text = prompt.trim().to_string();
        if text.is_empty() && !a.files.is_empty() {
            text = format!("[attachment: {}]", a.files.join(", "));
        }
        title.get_or_insert_with(|| short(&text, 90));
        let mut user_meta = meta.clone();
        if !files.is_empty() {
            user_meta["attachments"] = Value::Array(files);
        }
        messages.push(NormMessage {
            external_id: id.clone(),
            part: 0,
            speaker: "user".into(),
            author: "human".into(),
            claimed_at_ms: a.time,
            text,
            meta: user_meta,
            ..NormMessage::default()
        });
        if !answer.is_empty() {
            meta["format"] = json!("markdown");
            messages.push(NormMessage {
                external_id: id,
                part: 1,
                speaker: "assistant".into(),
                author: "machine".into(),
                display_name: Some("Gemini".into()),
                claimed_at_ms: a.time,
                text: answer,
                meta,
                ..NormMessage::default()
            });
        }
    }
    let Some(first_id) = first_id else {
        return Ok(None);
    };
    // The conversation is named after the time of its first entry (04 §15.9).
    let first = first_id.split('#').next().unwrap_or(&first_id);
    let external_id = if first == "nodate" {
        format!("gemini_takeout:{first_id}")
    } else {
        format!("gemini_takeout:{first}")
    };
    let times = || group.iter().filter_map(|a| a.time);
    Ok(Some(Parsed {
        conv: NormConversation {
            external_id,
            title: title.filter(|t| !t.is_empty()),
            meta: json!({"started_at": times().min(), "ended_at": times().max()}),
            ..NormConversation::default()
        },
        messages,
    }))
}

/// Counters of one read of the activity files.
#[derive(Default)]
struct Counts {
    /// Entries seen.
    units: u64,
    /// Entries that could not be read.
    skipped: u64,
    /// Entries of other products or without content.
    unknown: u64,
}

/// Read every entry of the activity files. The HTML variant has worse dates and is only read
/// when there is no JSON.
fn read_activities(
    input: &mut Input,
    warn: &mut Warnings,
    n: &mut Counts,
) -> Result<Vec<Activity>> {
    let (json_files, html_files) = activity_files(input);
    if json_files.is_empty() && html_files.is_empty() {
        return Err(Error::Invalid(
            "E_FORMAT_UNKNOWN: no Gemini activity file in this Takeout".into(),
        ));
    }
    let mut acts: Vec<Activity> = Vec::new();
    if json_files.is_empty() {
        warn.add("W_FORMAT_VARIANT");
        for i in html_files {
            let folder = input.entries[i].folder().to_string();
            let Some(bytes) = input.read_all(i, common::SIDE_FILE_MAX)? else {
                warn.add("W_FILE_TOO_LARGE");
                continue;
            };
            let text = String::from_utf8_lossy(&bytes);
            let (found, foreign) = html_activities(&text, &folder, acts.len(), warn);
            n.units += found.len() as u64 + foreign;
            n.unknown += foreign;
            if found.is_empty() && foreign == 0 {
                // Not one entry cell in the whole file.
                n.units += 1;
                n.skipped += 1;
                warn.add("W_PARSE_UNIT");
            }
            acts.extend(found);
        }
        return Ok(acts);
    }
    for i in json_files {
        let folder = input.entries[i].folder().to_string();
        let before = n.units;
        let res = common::for_each_item(input.reader(i)?, |v| {
            n.units += 1;
            match json_activity(&v, &folder, acts.len(), warn) {
                Item::Activity(a) => acts.push(a),
                Item::Foreign => n.unknown += 1,
                Item::Broken => {
                    n.skipped += 1;
                    warn.add("W_PARSE_UNIT");
                }
            }
        });
        if let Err(e) = res {
            common::stream_error(e)?;
            if n.units == before {
                return Err(Error::Invalid(
                    "E_FORMAT_UNKNOWN: the activity file is not a list of entries".into(),
                ));
            }
            // The file is cut off or damaged after the entries read so far.
            n.skipped += 1;
            warn.add("W_PARSE_UNIT");
        }
    }
    Ok(acts)
}

/// Parse the Gemini part of a Google Takeout into the intermediate model: the ZIP, the unpacked
/// folder or the bare `MyActivity.json` / `.html`. Never writes to the database and never unpacks
/// to disk.
///
/// Conversations come back oldest first. Counters that concern the whole input (`W_PARSE_UNIT`,
/// `W_DATE_UNPARSED`, `W_FORMAT_VARIANT`, `unknown_types`) are in `conv.meta.file_warnings` of
/// the first one.
///
/// Everything is in memory at once: for a look at a Takeout and for tests. An import goes through
/// [`parse_each`], which yields the same conversations in the same order.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    let mut input = Input::open(path)?;
    let mut warn = Warnings::default();
    warn.add_n("W_ARCHIVE_UNSAFE_PATH", input.unsafe_paths);
    let mut n = Counts::default();
    let mut acts = read_activities(&mut input, &mut warn, &mut n)?;
    // Entries without a readable date stay beside their neighbour in the file.
    let mut last = acts.iter().find_map(|a| a.time).unwrap_or(0);
    for a in &mut acts {
        last = a.time.unwrap_or(last);
        a.sort = last;
    }
    // Takeout lists the newest entry first; entries with the same time keep their order in time.
    let newest_first = acts.iter().find_map(|a| a.time) > acts.iter().rev().find_map(|a| a.time);
    acts.sort_by_key(|a| {
        (
            a.sort,
            if newest_first {
                usize::MAX - a.seq
            } else {
                a.seq
            },
        )
    });
    let titles: Vec<&str> = acts.iter().map(|a| a.title.as_str()).collect();
    let learned = learn_prefix(&titles);
    let mut out = Vec::new();
    let mut seen = HashMap::new();
    let mut start = 0;
    for i in 1..=acts.len() {
        if i < acts.len() && acts[i].sort - acts[i - 1].sort <= GROUP_GAP_MS {
            continue;
        }
        let group = &acts[start..i];
        start = i;
        // Entries that are neither a prompt nor carry content are counted, not stored.
        n.unknown += group
            .iter()
            .filter(|a| strip_prefix(&a.title, learned.as_deref()).is_none() && a.html.is_empty())
            .count() as u64;
        out.extend(conversation(
            group,
            learned.as_deref(),
            &mut input,
            &mut seen,
        )?);
    }
    warn.add_n("unknown_types", n.unknown);
    common::drift(n.units, n.skipped, &mut warn);
    if out.is_empty() {
        return Err(Error::Invalid(format!(
            "E_FORMAT_EMPTY: {} entries seen, {} skipped, nothing could be read",
            n.units, n.skipped
        )));
    }
    common::attach_file_warnings(&mut out, &warn);
    Ok(out)
}

/// What the first pass of [`parse_each`] keeps of an entry: enough to order and group the
/// entries and to count what is skipped, but not its answer.
struct Slot {
    title: String,
    time: Option<i64>,
    seq: usize,
    sort: i64,
    /// The entry has no answer.
    bare: bool,
    /// Where the entry lies in its activity file.
    span: Span,
}

/// The first pass of [`parse_each`]: where every entry of the JSON activity files lies, in the
/// order of [`parse`] (oldest first), and the folder of each file.
fn locate(
    input: &mut Input,
    json_files: Vec<usize>,
    warn: &mut Warnings,
    n: &mut Counts,
) -> Result<(Vec<Slot>, HashMap<usize, String>)> {
    let mut slots: Vec<Slot> = Vec::new();
    let mut folders: HashMap<usize, String> = HashMap::new();
    for entry in json_files {
        let folder = input.entries[entry].folder().to_string();
        let before = n.units;
        let res = common::for_each_located(input.reader(entry)?, |offset, len, v| {
            n.units += 1;
            match json_activity(&v, &folder, slots.len(), warn) {
                Item::Activity(a) => slots.push(Slot {
                    bare: a.html.is_empty(),
                    title: a.title,
                    time: a.time,
                    seq: a.seq,
                    sort: 0,
                    span: Span { entry, offset, len },
                }),
                Item::Foreign => n.unknown += 1,
                Item::Broken => {
                    n.skipped += 1;
                    warn.add("W_PARSE_UNIT");
                }
            }
        });
        if let Err(e) = res {
            common::scan_error(e)?;
            if n.units == before {
                return Err(Error::Invalid(
                    "E_FORMAT_UNKNOWN: the activity file is not a list of entries".into(),
                ));
            }
            // The file is cut off or damaged after the entries read so far.
            n.skipped += 1;
            warn.add("W_PARSE_UNIT");
        }
        folders.insert(entry, folder);
    }
    // The order and the groups of `parse`: entries without a readable date stay beside their
    // neighbour in the file; Takeout lists the newest entry first.
    let mut last = slots.iter().find_map(|a| a.time).unwrap_or(0);
    for a in &mut slots {
        last = a.time.unwrap_or(last);
        a.sort = last;
    }
    let newest_first = slots.iter().find_map(|a| a.time) > slots.iter().rev().find_map(|a| a.time);
    slots.sort_by_key(|a| {
        (
            a.sort,
            if newest_first {
                usize::MAX - a.seq
            } else {
                a.seq
            },
        )
    });
    Ok((slots, folders))
}

/// [`parse`] for a Takeout of any size: the same conversations in the same order, handed to
/// `sink` one at a time and released before the next one is read.
///
/// The JSON activity files are read twice: once to note where every entry lies, its time and its
/// title (the titles are what the prompt prefix is learned from), then again oldest first, one
/// group of entries at a time ([`Input::replay`]). The answers, by far the largest part, are only
/// in memory for the conversation that is being built. The HTML variant is one document and is
/// read whole, as [`parse`] does.
pub fn parse_each(path: &Path, sink: &mut dyn FnMut(Parsed) -> Result<()>) -> Result<()> {
    let mut input = Input::open(path)?;
    let (json_files, _) = activity_files(&input);
    if json_files.is_empty() {
        for p in parse(path)? {
            sink(p)?;
        }
        return Ok(());
    }
    let mut warn = Warnings::default();
    warn.add_n("W_ARCHIVE_UNSAFE_PATH", input.unsafe_paths);
    let mut n = Counts::default();
    let (slots, folders) = locate(&mut input, json_files, &mut warn, &mut n)?;
    let titles: Vec<&str> = slots.iter().map(|a| a.title.as_str()).collect();
    let learned = learn_prefix(&titles);
    drop(titles);
    // Each group ends before the entry at this position.
    let mut ends: Vec<usize> = Vec::new();
    let mut start = 0;
    for i in 1..=slots.len() {
        if i < slots.len() && slots[i].sort - slots[i - 1].sort <= GROUP_GAP_MS {
            continue;
        }
        // Entries that are neither a prompt nor carry content are counted, not stored.
        n.unknown += slots[start..i]
            .iter()
            .filter(|a| strip_prefix(&a.title, learned.as_deref()).is_none() && a.bare)
            .count() as u64;
        start = i;
        ends.push(i);
    }
    warn.add_n("unknown_types", n.unknown);
    common::drift(n.units, n.skipped, &mut warn);
    let spans: Vec<Span> = slots.iter().map(|a| a.span).collect();
    let mut assets = input.reopen()?;
    let mut seen = HashMap::new();
    let mut group: Vec<Activity> = Vec::new();
    let mut groups_done = 0;
    let mut first = true;
    // what the entries have to say about themselves was counted in the first pass
    let mut counted = Warnings::default();
    input.replay(&spans, |k, raw| {
        let v: Value = serde_json::from_slice(raw).map_err(|_| common::changed())?;
        let folder = folders.get(&spans[k].entry).map_or("", String::as_str);
        let Item::Activity(a) = json_activity(&v, folder, slots[k].seq, &mut counted) else {
            return Err(common::changed());
        };
        drop(v);
        group.push(a);
        if ends.get(groups_done).is_some_and(|end| k + 1 < *end) {
            return Ok(());
        }
        groups_done += 1;
        let conv = conversation(&group, learned.as_deref(), &mut assets, &mut seen)?;
        group.clear();
        let Some(mut p) = conv else {
            return Ok(());
        };
        if std::mem::take(&mut first) {
            common::attach_file_warnings(std::slice::from_mut(&mut p), &warn);
        }
        sink(p)
    })?;
    if first {
        return Err(Error::Invalid(format!(
            "E_FORMAT_EMPTY: {} entries seen, {} skipped, nothing could be read",
            n.units, n.skipped
        )));
    }
    Ok(())
}
