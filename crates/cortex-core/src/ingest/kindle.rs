//! Kindle `My Clippings.txt` (04 §15.19): entries split by `==========`; line 1 is the title with
//! the author in the last parentheses, line 2 the localised meta line (type, page, location, date).
//! Highlights are other people's words (`quoted`), notes the person's (`human`, linked
//! `relates_to` to the highlight whose location range holds them), bookmarks are skipped. Of an
//! extended highlight (same book, overlapping range, one text the start of the other) only the
//! longer one is kept. A book is one conversation, shared with Readwise (`book:<title>`, family
//! `reading`) so the same highlight from both is stored once (04 §15.20).

use super::text::{self, Claimed, FileOptions};
use super::tools_common::{self as tc};
use super::{NormConversation, NormMessage, Parsed, Sniff};
use crate::error::Result;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::Path;

/// `sources.kind`.
pub const KIND: &str = "kindle";
/// Dedupe family of the kind (cross-dedupe with Readwise).
pub const FAMILY: &str = "reading";
/// Goes to `records.meta.pv`.
pub const PARSER_VERSION: u32 = 1;

const SEP: &str = "==========";

/// The type words of the meta line in the languages Kindle writes (en, de, fr, es, it, nl, pt, ja).
const HIGHLIGHT: &[&str] = &[
    "highlight",
    "markierung",
    "surlignement",
    "subrayado",
    "evidenziazione",
    "markering",
    "destaque",
    "ハイライト",
];
const NOTE: &[&str] = &["note", "notiz", "nota", "notitie", "メモ"];
const BOOKMARK: &[&str] = &[
    "bookmark",
    "lesezeichen",
    "signet",
    "marcador",
    "segnalibro",
    "bladwijzer",
    "ブックマーク",
];
const MONTHS: &[(&str, i8)] = &[
    ("jan", 1),
    ("feb", 2),
    ("fév", 2),
    ("mar", 3),
    ("mär", 3),
    ("apr", 4),
    ("avr", 4),
    ("abr", 4),
    ("may", 5),
    ("mai", 5),
    ("mag", 5),
    ("mei", 5),
    ("jun", 6),
    ("jui", 6),
    ("giu", 6),
    ("jul", 7),
    ("lug", 7),
    ("aug", 8),
    ("aoû", 8),
    ("ago", 8),
    ("sep", 9),
    ("set", 9),
    ("oct", 10),
    ("okt", 10),
    ("ott", 10),
    ("out", 10),
    ("nov", 11),
    ("dec", 12),
    ("dez", 12),
    ("déc", 12),
    ("dic", 12),
    ("ene", 1),
    ("gen", 1),
    ("janv", 1),
    ("fev", 2),
    ("mrt", 3),
];

/// Recognise the file by content: the separator line and a meta line starting with `- `.
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    let t = tc::head_text(&s.head)?;
    let has_sep = t.lines().any(|l| l.trim() == SEP);
    let meta = t
        .lines()
        .nth(1)
        .is_some_and(|l| l.starts_with("- ") && l.contains(" | "));
    (has_sep && meta).then_some(0.97)
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Kind {
    Highlight,
    Note,
    Bookmark,
}

struct Clip {
    book: String,
    author: Option<String>,
    kind: Kind,
    page: Option<u32>,
    loc: Option<(u32, u32)>,
    at: Option<Claimed>,
    text: String,
}

fn number_after(meta: &str, words: &[&str]) -> Option<(u32, u32)> {
    let lower = meta.to_lowercase();
    for w in words {
        if let Some(i) = lower.find(w) {
            let rest = &lower[i + w.len()..];
            let digits: String = rest
                .trim_start()
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '-')
                .collect();
            let mut p = digits.split('-').filter_map(|x| x.parse::<u32>().ok());
            if let Some(a) = p.next() {
                return Some((a, p.next().unwrap_or(a)));
            }
        }
    }
    None
}

/// The date of the meta line in any of the forms Kindle writes, local in `zone`.
#[allow(clippy::many_single_char_names, reason = "year, month, day of a date")]
fn added(meta: &str, zone: &(jiff::tz::TimeZone, String)) -> Option<Claimed> {
    let part = meta.rsplit('|').next()?;
    let (mut y, mut m, mut d, mut time, mut pm) = (None, None, None, None, None);
    for tok in part.split([' ', ',']).filter(|t| !t.is_empty()) {
        let t = tok.trim_end_matches('.').to_lowercase();
        if t.contains(':') {
            let n: Vec<i8> = t.split(':').filter_map(|x| x.parse().ok()).collect();
            if n.len() >= 2 {
                time = Some((n[0], n[1], n.get(2).copied().unwrap_or(0)));
            }
        } else if t == "pm" {
            pm = Some(true);
        } else if t == "am" {
            pm = Some(false);
        } else if t.len() == 4 && t.chars().all(|c| c.is_ascii_digit()) {
            y = t.parse::<i16>().ok();
        } else if t.len() <= 2 && t.chars().all(|c| c.is_ascii_digit()) {
            d = t.parse::<i8>().ok();
        } else if m.is_none() {
            m = MONTHS
                .iter()
                .filter(|(p, _)| t.starts_with(p))
                .max_by_key(|(p, _)| p.len())
                .map(|(_, n)| *n);
        }
    }
    if let (Some((h, mi, s)), Some(p)) = (time, pm) {
        let h = match (h, p) {
            (12, false) => 0,
            (h, true) if h < 12 => h + 12,
            (h, _) => h,
        };
        time = Some((h, mi, s));
    }
    text::local_time((y?, m?, d?), time, zone, "added_on")
}

fn clips(content: &str, zone: &(jiff::tz::TimeZone, String)) -> Vec<Clip> {
    let mut out = Vec::new();
    for raw in content.trim_start_matches('\u{feff}').split(SEP) {
        let mut lines = raw.trim_start_matches(['\r', '\n']).lines();
        let (Some(head), Some(meta)) = (lines.next(), lines.next()) else {
            continue;
        };
        let body: Vec<&str> = lines.collect();
        let text = body.join("\n").trim().to_string();
        let head = head.trim().trim_start_matches('\u{feff}');
        let (book, author) = match head.rfind(" (") {
            Some(i) if head.ends_with(')') => (
                head[..i].trim().to_string(),
                Some(head[i + 2..head.len() - 1].to_string()),
            ),
            _ => (head.to_string(), None),
        };
        let lower = meta.split('|').next().unwrap_or(meta).to_lowercase();
        let has = |ws: &[&str]| ws.iter().any(|w| lower.contains(w));
        let kind = if has(BOOKMARK) {
            Kind::Bookmark
        } else if has(HIGHLIGHT) {
            Kind::Highlight
        } else if has(NOTE) {
            Kind::Note
        } else if text.is_empty() {
            Kind::Bookmark
        } else {
            Kind::Highlight
        };
        out.push(Clip {
            book,
            author,
            kind,
            page: number_after(meta, &["page", "seite", "página", "pagina"]).map(|p| p.0),
            loc: number_after(
                meta,
                &[
                    "location",
                    "position",
                    "emplacement",
                    "posición",
                    "posizione",
                    "locatie",
                    "posição",
                ],
            ),
            at: added(meta, zone),
            text,
        });
    }
    out
}

/// The conversation key of a book, shared by every reading source (`book:<title>`).
pub(crate) fn book_key(title: &str) -> String {
    format!("book:{}", title.trim().to_lowercase())
}

/// Parse with the defaults.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    parse_with(path, &FileOptions::default())
}

/// Parse with the hub's zone for the dates (the file has none).
#[allow(clippy::many_single_char_names, reason = "two clips compared")]
pub fn parse_with(path: &Path, opts: &FileOptions<'_>) -> Result<Vec<Parsed>> {
    let raw = tc::read_entry(path, |n| tc::has_ext(n, &["txt"]))?;
    let (content, _) = text::decode(&raw);
    let all = clips(&content.replace("\r\n", "\n"), &opts.zone());
    if all.is_empty() {
        return Err(text::not_a("a Kindle clippings file"));
    }
    // extended highlights: the shorter of two overlapping ones that start alike goes
    let n = all.len();
    let mut drop = vec![false; n];
    for i in 0..n {
        for j in 0..n {
            let (a, b) = (&all[i], &all[j]);
            if i == j || a.kind != Kind::Highlight || b.kind != Kind::Highlight || a.book != b.book
            {
                continue;
            }
            let overlap = matches!((a.loc, b.loc), (Some(x), Some(y)) if x.0 <= y.1 && y.0 <= x.1);
            if overlap && b.text.starts_with(&a.text) && b.text.len() > a.text.len() {
                drop[i] = true;
            }
        }
    }
    let mut books: BTreeMap<String, Parsed> = BTreeMap::new();
    let ext = |c: &Clip, kind: &str| {
        let loc = c
            .loc
            .map_or_else(String::new, |l| format!("{}-{}", l.0, l.1));
        format!("{}#{loc}#{kind}#{}", c.book, text::sha8(&c.text))
    };
    for (i, c) in all.iter().enumerate() {
        if drop[i] || c.kind == Kind::Bookmark || c.text.is_empty() {
            continue;
        }
        let key = book_key(&c.book);
        let p = books.entry(key.clone()).or_insert_with(|| Parsed {
            conv: NormConversation {
                external_id: key,
                title: Some(c.book.clone()),
                meta: json!({"book": c.book, "author": c.author}),
                ..NormConversation::default()
            },
            messages: Vec::new(),
        });
        let mut meta = json!({"book": c.book, "page": c.page,
                              "location": c.loc.map(|l| format!("{}-{}", l.0, l.1))});
        let (kind, voice) = match c.kind {
            Kind::Note => {
                // the highlight whose range holds the note's position
                let target = all.iter().enumerate().find(|(j, h)| {
                    !drop[*j]
                        && h.kind == Kind::Highlight
                        && h.book == c.book
                        && matches!((h.loc, c.loc), (Some(r), Some(at)) if r.0 <= at.0 && at.0 <= r.1)
                });
                if let Some((_, h)) = target {
                    meta["relates_to_ext"] = json!(ext(h, "highlight"));
                }
                ("note", tc::MINE)
            }
            _ => ("highlight", tc::QUOTED),
        };
        if c.kind == Kind::Highlight {
            if let Some(a) = &c.author {
                meta["quoted_author"] = json!(a);
            }
        }
        let m: NormMessage = tc::item(ext(c, kind), voice, c.text.clone(), c.at.as_ref(), meta);
        p.messages.push(m);
    }
    Ok(tc::versioned(books.into_values().collect(), PARSER_VERSION))
}
