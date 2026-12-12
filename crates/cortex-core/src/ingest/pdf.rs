//! PDF files (04 §15.26): text per page, records per page group (04 §2.1) with
//! `location.page_from/page_to`, repeated headers and footers removed, the claimed time from
//! `/CreationDate`.
//!
//! The spec reads page text through the `cortex-vision` helper (`PDFKit`); that binding is the
//! [`PageText`] trait. Without it a built-in reader handles the common case — text shown with the
//! standard encodings or a `ToUnicode` map, streams stored plain or deflated — and says so when a
//! page is beyond it instead of guessing: a page that is an image needs OCR ([`super::image::Ocr`]),
//! an encrypted file needs the person.

use super::image::{reading_order, Ocr};
use super::text::{self, Claimed, FileOptions, Section, Whose};
use super::{NormMessage, Parsed, Sniff};
use crate::error::Result;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// `sources.kind` (04 §15.0).
pub const KIND: &str = "pdf";
/// Dedupe family of the kind (`source_kinds.family`).
pub const FAMILY: &str = "files";
/// Goes to `records.meta.pv`.
pub const PARSER_VERSION: u32 = 1;

/// A file is read up to this size by the built-in reader.
const MAX_FILE: u64 = 512 * 1024 * 1024;
/// One decoded stream may be this large.
const MAX_STREAM: u64 = 64 * 1024 * 1024;
/// The text of one page is collected up to this many bytes.
const MAX_PAGE_TEXT: usize = 8 * 1024 * 1024;
/// Pages are merged up to about this many characters (04 §2.1).
const GROUP_CHARS: usize = 2_000;
/// … and never more than this many pages.
const GROUP_PAGES: usize = 4;
/// A page with fewer visible characters and an image is a scan (04 §15.26).
const SCAN_BELOW: usize = 20;

/// Page text from outside: the `cortex-vision` helper (`PDFKit`, 04 §1.1) in the app.
pub trait PageText {
    /// The text of every page, in order. An empty string is a page without a text layer.
    fn pages(&self, path: &Path) -> Result<Vec<String>>;
}

/// Recognise a PDF by its signature.
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    let head = &s.head[..s.head.len().min(1024)];
    head.windows(5).any(|w| w == b"%PDF-").then_some(0.95)
}

/// Parse a PDF, or every PDF in a folder, with the defaults (built-in reader, no OCR).
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    parse_with(path, &FileOptions::default())
}

/// Parse with the hub's choices and the helper bindings. The default answer to "Whose words are
/// these?" is `Someone else's` (04 §15.26), unless `/Author` is one of the person's names.
pub fn parse_with(path: &Path, opts: &FileOptions<'_>) -> Result<Vec<Parsed>> {
    text::each_file(path, &["pdf"], opts, &|file| parse_file(file, opts))
        .map(|p| text::versioned(p, PARSER_VERSION))
}

// ---------------------------------------------------------------------------------------------
// Objects
// ---------------------------------------------------------------------------------------------

type Dict = HashMap<String, Obj>;

#[derive(Debug, Clone, PartialEq)]
enum Obj {
    Null,
    Bool(bool),
    Num(f64),
    Name(String),
    Str(Vec<u8>),
    Arr(Vec<Obj>),
    Dict(Dict),
    Ref(u32),
    /// A keyword: an operator in a content stream, `obj`, `stream`, …
    Op(String),
}

impl Obj {
    fn num(&self) -> Option<f64> {
        match self {
            Obj::Num(n) => Some(*n),
            _ => None,
        }
    }
    fn name(&self) -> Option<&str> {
        match self {
            Obj::Name(n) => Some(n),
            _ => None,
        }
    }
}

fn is_ws(b: u8) -> bool {
    matches!(b, 0 | 9 | 10 | 12 | 13 | 32)
}

fn is_delim(b: u8) -> bool {
    matches!(
        b,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

struct Lex<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Lex<'a> {
    fn new(b: &'a [u8]) -> Self {
        Lex { b, i: 0 }
    }

    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    fn ws(&mut self) {
        while let Some(c) = self.peek() {
            if is_ws(c) {
                self.i += 1;
            } else if c == b'%' {
                while self.peek().is_some_and(|c| c != b'\n' && c != b'\r') {
                    self.i += 1;
                }
            } else {
                break;
            }
        }
    }

    fn word(&mut self) -> &'a [u8] {
        let a = self.i;
        while self.peek().is_some_and(|c| !is_ws(c) && !is_delim(c)) {
            self.i += 1;
        }
        &self.b[a..self.i]
    }

    fn literal(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut depth = 1;
        self.i += 1;
        while let Some(c) = self.peek() {
            self.i += 1;
            match c {
                b'(' => {
                    depth += 1;
                    out.push(c);
                }
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    out.push(c);
                }
                b'\\' => {
                    let Some(e) = self.peek() else { break };
                    self.i += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'\r' => {
                            if self.peek() == Some(b'\n') {
                                self.i += 1;
                            }
                        }
                        b'\n' => {}
                        b'0'..=b'7' => {
                            let mut v = u32::from(e - b'0');
                            for _ in 0..2 {
                                match self.peek() {
                                    Some(d @ b'0'..=b'7') => {
                                        v = v * 8 + u32::from(d - b'0');
                                        self.i += 1;
                                    }
                                    _ => break,
                                }
                            }
                            out.push(u8::try_from(v & 0xFF).unwrap_or(0));
                        }
                        other => out.push(other),
                    }
                }
                _ => out.push(c),
            }
        }
        out
    }

    fn hex(&mut self) -> Vec<u8> {
        self.i += 1;
        let mut digits = Vec::new();
        while let Some(c) = self.peek() {
            self.i += 1;
            if c == b'>' {
                break;
            }
            if let Some(d) = char::from(c).to_digit(16) {
                digits.push(u8::try_from(d).unwrap_or(0));
            }
        }
        if digits.len() % 2 == 1 {
            digits.push(0);
        }
        digits.chunks(2).map(|p| p[0] * 16 + p[1]).collect()
    }

    fn name(&mut self) -> String {
        self.i += 1;
        let raw = self.word();
        let mut out = Vec::with_capacity(raw.len());
        let mut k = 0;
        while k < raw.len() {
            let code = (raw[k] == b'#')
                .then(|| raw.get(k + 1..k + 3))
                .flatten()
                .and_then(|h| std::str::from_utf8(h).ok())
                .and_then(|h| u8::from_str_radix(h, 16).ok());
            if let Some(c) = code {
                out.push(c);
                k += 3;
            } else {
                out.push(raw[k]);
                k += 1;
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    fn obj(&mut self, depth: u8) -> Option<Obj> {
        self.ws();
        let c = self.peek()?;
        if depth > 64 {
            return None;
        }
        Some(match c {
            b'/' => Obj::Name(self.name()),
            b'(' => Obj::Str(self.literal()),
            b'<' if self.b.get(self.i + 1) == Some(&b'<') => {
                self.i += 2;
                let mut d = Dict::new();
                loop {
                    self.ws();
                    if self.b[self.i..].starts_with(b">>") {
                        self.i += 2;
                        break;
                    }
                    match self.obj(depth + 1) {
                        Some(Obj::Name(k)) => {
                            let v = self.obj(depth + 1)?;
                            d.insert(k, v);
                        }
                        Some(_) => {}
                        None => break,
                    }
                }
                Obj::Dict(d)
            }
            b'<' => Obj::Str(self.hex()),
            b'[' => {
                self.i += 1;
                let mut a = Vec::new();
                loop {
                    self.ws();
                    match self.peek() {
                        Some(b']') => {
                            self.i += 1;
                            break;
                        }
                        None => break,
                        Some(_) => a.push(self.obj(depth + 1)?),
                    }
                }
                Obj::Arr(a)
            }
            b'+' | b'-' | b'.' | b'0'..=b'9' => {
                let w = self.word();
                let s = std::str::from_utf8(w).unwrap_or("");
                let Ok(n) = s.parse::<f64>() else {
                    return Some(Obj::Op(s.to_string()));
                };
                if let (true, Ok(id)) = (w.iter().all(u8::is_ascii_digit), s.parse::<u32>()) {
                    let back = self.i;
                    self.ws();
                    let gen = self.word();
                    self.ws();
                    let is_ref = !gen.is_empty()
                        && gen.iter().all(u8::is_ascii_digit)
                        && self.peek() == Some(b'R')
                        && self
                            .b
                            .get(self.i + 1)
                            .is_none_or(|n| is_ws(*n) || is_delim(*n));
                    if is_ref {
                        self.i += 1;
                        return Some(Obj::Ref(id));
                    }
                    self.i = back;
                }
                Obj::Num(n)
            }
            _ => {
                let w = self.word();
                if w.is_empty() {
                    self.i += 1; // a stray delimiter
                    return Some(Obj::Op(char::from(c).to_string()));
                }
                match w {
                    b"true" => Obj::Bool(true),
                    b"false" => Obj::Bool(false),
                    b"null" => Obj::Null,
                    _ => Obj::Op(String::from_utf8_lossy(w).into_owned()),
                }
            }
        })
    }
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    hay.get(from..)?
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| p + from)
}

/// The objects of a file, found by scanning for `N G obj` (no cross-reference table needed).
struct Doc<'a> {
    raw: &'a [u8],
    objs: HashMap<u32, Obj>,
    /// Stream data of an object: byte range in `raw`.
    streams: HashMap<u32, (usize, usize)>,
    trailer: Dict,
}

impl<'a> Doc<'a> {
    fn read(raw: &'a [u8]) -> Doc<'a> {
        static HEAD: std::sync::LazyLock<Option<regex::bytes::Regex>> =
            std::sync::LazyLock::new(|| {
                regex::bytes::Regex::new(
                    r"(?-u)(\d{1,10})[\x00\t\n\x0c\r ]+\d{1,5}[\x00\t\n\x0c\r ]+obj",
                )
                .ok()
            });
        let mut doc = Doc {
            raw,
            objs: HashMap::new(),
            streams: HashMap::new(),
            trailer: Dict::new(),
        };
        let Some(head) = HEAD.as_ref() else {
            return doc;
        };
        let mut pos = 0;
        while let Some(c) = head.captures_at(raw, pos) {
            let (Some(whole), Some(num)) = (c.get(0), c.get(1)) else {
                break;
            };
            pos = whole.end();
            let Some(id) = std::str::from_utf8(num.as_bytes())
                .ok()
                .and_then(|n| n.parse::<u32>().ok())
            else {
                continue;
            };
            let mut lex = Lex::new(raw);
            lex.i = whole.end();
            let Some(value) = lex.obj(0) else { continue };
            pos = lex.i;
            lex.ws();
            if raw[lex.i..].starts_with(b"stream") {
                let mut start = lex.i + 6;
                if raw.get(start) == Some(&b'\r') {
                    start += 1;
                }
                if raw.get(start) == Some(&b'\n') {
                    start += 1;
                }
                let declared = match &value {
                    Obj::Dict(d) => d.get("Length").and_then(Obj::num),
                    _ => None,
                }
                .filter(|l| *l >= 0.0)
                .map(|l| {
                    #[allow(
                        clippy::cast_possible_truncation,
                        clippy::cast_sign_loss,
                        reason = "a non-negative length from the file, bounds are checked below"
                    )]
                    let len = l as usize;
                    start.saturating_add(len)
                })
                .filter(|end| {
                    raw.get(*end..).is_some_and(|rest| {
                        let skip = rest.iter().take_while(|b| is_ws(**b)).count();
                        rest[skip..].starts_with(b"endstream")
                    })
                });
                let end = declared.or_else(|| {
                    find(raw, b"endstream", start).map(|e| {
                        let mut e = e;
                        if e > start && raw[e - 1] == b'\n' {
                            e -= 1;
                        }
                        if e > start && raw[e - 1] == b'\r' {
                            e -= 1;
                        }
                        e
                    })
                });
                if let Some(end) = end {
                    doc.streams.insert(id, (start, end));
                    pos = end;
                }
            }
            doc.objs.insert(id, value);
        }
        doc.unpack_object_streams();
        doc.read_trailer();
        doc
    }

    fn resolve<'b>(&'b self, o: &'b Obj) -> &'b Obj {
        let mut cur = o;
        for _ in 0..16 {
            match cur {
                Obj::Ref(id) => match self.objs.get(id) {
                    Some(next) => cur = next,
                    None => return &Obj::Null,
                },
                _ => return cur,
            }
        }
        &Obj::Null
    }

    fn dict<'b>(&'b self, o: &'b Obj) -> Option<&'b Dict> {
        match self.resolve(o) {
            Obj::Dict(d) => Some(d),
            _ => None,
        }
    }

    fn get<'b>(&'b self, d: &'b Dict, key: &str) -> &'b Obj {
        d.get(key).map_or(&Obj::Null, |o| self.resolve(o))
    }

    /// The decoded data of a stream object; `None` when a filter is not supported.
    fn stream(&self, id: u32) -> Option<Vec<u8>> {
        let (a, b) = *self.streams.get(&id)?;
        let Some(Obj::Dict(d)) = self.objs.get(&id) else {
            return None;
        };
        let filters: Vec<&str> = match self.get(d, "Filter") {
            Obj::Name(n) => vec![n.as_str()],
            Obj::Arr(a) => a.iter().filter_map(|x| self.resolve(x).name()).collect(),
            _ => Vec::new(),
        };
        let predictor = self
            .dict(d.get("DecodeParms").unwrap_or(&Obj::Null))
            .and_then(|p| self.get(p, "Predictor").num())
            .unwrap_or(1.0);
        if predictor > 1.0 {
            return None;
        }
        let mut data = self.raw.get(a..b)?.to_vec();
        for f in filters {
            data = match f {
                "FlateDecode" | "Fl" => inflate(&data)?,
                "ASCIIHexDecode" | "AHx" => {
                    let mut padded = vec![b'<'];
                    padded.extend_from_slice(&data);
                    Lex::new(&padded).hex()
                }
                "ASCII85Decode" | "A85" => ascii85(&data)?,
                _ => return None,
            };
        }
        Some(data)
    }

    /// Objects stored inside object streams (PDF 1.5).
    fn unpack_object_streams(&mut self) {
        let ids: Vec<u32> = self
            .objs
            .iter()
            .filter(|(_, o)| matches!(o, Obj::Dict(d) if d.get("Type").and_then(Obj::name) == Some("ObjStm")))
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            let (Some(Obj::Dict(d)), Some(data)) = (self.objs.get(&id), self.stream(id)) else {
                continue;
            };
            let count = d.get("N").and_then(Obj::num).unwrap_or(0.0);
            let first = d.get("First").and_then(Obj::num).unwrap_or(0.0);
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "small non-negative numbers from the stream dictionary, capped"
            )]
            let (count, first) = (
                count.clamp(0.0, 100_000.0) as usize,
                first.max(0.0) as usize,
            );
            let mut head = Lex::new(&data);
            let mut entries = Vec::new();
            for _ in 0..count {
                let (Some(Obj::Num(n)), Some(Obj::Num(off))) = (head.obj(0), head.obj(0)) else {
                    break;
                };
                #[allow(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "object number and offset, non-negative by the format"
                )]
                entries.push((n.max(0.0) as u32, off.max(0.0) as usize));
            }
            for (n, off) in entries {
                let mut lex = Lex::new(&data);
                lex.i = first.saturating_add(off).min(data.len());
                if let Some(o) = lex.obj(0) {
                    self.objs.entry(n).or_insert(o);
                }
            }
        }
    }

    fn read_trailer(&mut self) {
        let mut at = 0;
        while let Some(p) = find(self.raw, b"trailer", at) {
            at = p + 7;
            let mut lex = Lex::new(self.raw);
            lex.i = at;
            if let Some(Obj::Dict(d)) = lex.obj(0) {
                self.trailer.extend(d);
            }
        }
        let xref: Vec<Dict> = self
            .objs
            .values()
            .filter_map(|o| match o {
                Obj::Dict(d) if d.get("Type").and_then(Obj::name) == Some("XRef") => {
                    Some(d.clone())
                }
                _ => None,
            })
            .collect();
        for d in xref {
            for key in ["Root", "Info", "Encrypt"] {
                if let (false, Some(v)) = (self.trailer.contains_key(key), d.get(key)) {
                    self.trailer.insert(key.into(), v.clone());
                }
            }
        }
        if !self.trailer.contains_key("Root") {
            let catalog = self.objs.iter().find(|(_, o)| {
                matches!(o, Obj::Dict(d) if d.get("Type").and_then(Obj::name) == Some("Catalog"))
            });
            if let Some((id, _)) = catalog {
                self.trailer.insert("Root".into(), Obj::Ref(*id));
            }
        }
    }

    /// The pages in reading order, each with the resources it inherits.
    fn pages(&self) -> Vec<(&Dict, Option<&Dict>)> {
        fn walk<'b>(
            doc: &'b Doc<'_>,
            node: &'b Obj,
            inherited: Option<&'b Dict>,
            seen: &mut HashSet<u32>,
            out: &mut Vec<(&'b Dict, Option<&'b Dict>)>,
            depth: u8,
        ) {
            if let Obj::Ref(id) = node {
                if !seen.insert(*id) {
                    return;
                }
            }
            let Some(d) = doc.dict(node) else { return };
            if depth > 64 || out.len() >= 20_000 {
                return;
            }
            let resources = d.get("Resources").and_then(|r| doc.dict(r)).or(inherited);
            match doc.get(d, "Kids") {
                Obj::Arr(kids) => {
                    for k in kids {
                        walk(doc, k, resources, seen, out, depth + 1);
                    }
                }
                _ => out.push((d, resources)),
            }
        }
        let mut out = Vec::new();
        if let Some(root) = self.trailer.get("Root").and_then(|r| self.dict(r)) {
            if let Some(pages) = root.get("Pages") {
                walk(self, pages, None, &mut HashSet::new(), &mut out, 0);
            }
        }
        if out.is_empty() {
            let mut ids: Vec<&u32> = self
                .objs
                .iter()
                .filter(|(_, o)| matches!(o, Obj::Dict(d) if d.get("Type").and_then(Obj::name) == Some("Page")))
                .map(|(id, _)| id)
                .collect();
            ids.sort();
            for id in ids {
                if let Some(Obj::Dict(d)) = self.objs.get(id) {
                    out.push((d, d.get("Resources").and_then(|r| self.dict(r))));
                }
            }
        }
        out
    }
}

fn inflate(data: &[u8]) -> Option<Vec<u8>> {
    use std::io::Read as _;
    let mut out = Vec::new();
    let r = flate2::read::ZlibDecoder::new(data)
        .take(MAX_STREAM + 1)
        .read_to_end(&mut out);
    // a stream cut short still gives its beginning; an oversized one is refused
    if out.len() as u64 > MAX_STREAM || (r.is_err() && out.is_empty()) {
        return None;
    }
    Some(out)
}

fn ascii85(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut group: Vec<u32> = Vec::with_capacity(5);
    let flush = |group: &mut Vec<u32>, out: &mut Vec<u8>| -> Option<()> {
        let n = group.len();
        if n == 0 {
            return Some(());
        }
        if n == 1 {
            return None;
        }
        while group.len() < 5 {
            group.push(84);
        }
        let mut v: u64 = 0;
        for d in group.iter() {
            v = v * 85 + u64::from(*d);
        }
        let bytes = u32::try_from(v).ok()?.to_be_bytes();
        out.extend_from_slice(&bytes[..n - 1]);
        group.clear();
        Some(())
    };
    for &c in data {
        match c {
            b'~' => break,
            b'z' if group.is_empty() => out.extend_from_slice(&[0; 4]),
            b'!'..=b'u' => {
                group.push(u32::from(c - b'!'));
                if group.len() == 5 {
                    flush(&mut group, &mut out)?;
                }
            }
            c if is_ws(c) => {}
            _ => return None,
        }
    }
    flush(&mut group, &mut out)?;
    Some(out)
}

// ---------------------------------------------------------------------------------------------
// Fonts
// ---------------------------------------------------------------------------------------------

const MAC_ROMAN_HIGH: &str = "ÄÅÇÉÑÖÜáàâäãåçéèêëíìîïñóòôöõúùûü†°¢£§•¶ß®©™´¨≠ÆØ∞±≤≥¥µ∂∑∏π∫ªºΩæø¿¡¬√ƒ≈∆«»…\u{A0}ÀÃÕŒœ–—“”‘’÷◊ÿŸ⁄€‹›ﬁﬂ‡·‚„‰ÂÊÁËÈÍÎÏÌÓÔ\u{F8FF}ÒÚÛÙıˆ˜¯˘˙˚¸˝˛ˇ";

const GLYPHS: &[(&str, &str)] = &[
    ("space", " "),
    ("nbspace", "\u{A0}"),
    ("nonbreakingspace", "\u{A0}"),
    ("exclam", "!"),
    ("quotedbl", "\""),
    ("numbersign", "#"),
    ("dollar", "$"),
    ("percent", "%"),
    ("ampersand", "&"),
    ("quotesingle", "'"),
    ("parenleft", "("),
    ("parenright", ")"),
    ("asterisk", "*"),
    ("plus", "+"),
    ("comma", ","),
    ("hyphen", "-"),
    ("minus", "\u{2212}"),
    ("period", "."),
    ("slash", "/"),
    ("zero", "0"),
    ("one", "1"),
    ("two", "2"),
    ("three", "3"),
    ("four", "4"),
    ("five", "5"),
    ("six", "6"),
    ("seven", "7"),
    ("eight", "8"),
    ("nine", "9"),
    ("colon", ":"),
    ("semicolon", ";"),
    ("less", "<"),
    ("equal", "="),
    ("greater", ">"),
    ("question", "?"),
    ("at", "@"),
    ("bracketleft", "["),
    ("backslash", "\\"),
    ("bracketright", "]"),
    ("asciicircum", "^"),
    ("underscore", "_"),
    ("grave", "`"),
    ("braceleft", "{"),
    ("bar", "|"),
    ("braceright", "}"),
    ("asciitilde", "~"),
    ("quoteleft", "\u{2018}"),
    ("quoteright", "\u{2019}"),
    ("quotedblleft", "\u{201C}"),
    ("quotedblright", "\u{201D}"),
    ("quotesinglbase", "\u{201A}"),
    ("quotedblbase", "\u{201E}"),
    ("endash", "\u{2013}"),
    ("emdash", "\u{2014}"),
    ("bullet", "\u{2022}"),
    ("ellipsis", "\u{2026}"),
    ("dagger", "\u{2020}"),
    ("daggerdbl", "\u{2021}"),
    ("perthousand", "\u{2030}"),
    ("guilsinglleft", "\u{2039}"),
    ("guilsinglright", "\u{203A}"),
    ("guillemotleft", "\u{AB}"),
    ("guillemotright", "\u{BB}"),
    ("fi", "fi"),
    ("fl", "fl"),
    ("ff", "ff"),
    ("ffi", "ffi"),
    ("ffl", "ffl"),
    ("Euro", "\u{20AC}"),
    ("sterling", "\u{A3}"),
    ("yen", "\u{A5}"),
    ("cent", "\u{A2}"),
    ("section", "\u{A7}"),
    ("paragraph", "\u{B6}"),
    ("copyright", "\u{A9}"),
    ("registered", "\u{AE}"),
    ("trademark", "\u{2122}"),
    ("degree", "\u{B0}"),
    ("plusminus", "\u{B1}"),
    ("multiply", "\u{D7}"),
    ("divide", "\u{F7}"),
    ("mu", "\u{B5}"),
    ("periodcentered", "\u{B7}"),
    ("germandbls", "ß"),
    ("ae", "æ"),
    ("AE", "Æ"),
    ("oe", "œ"),
    ("OE", "Œ"),
    ("oslash", "ø"),
    ("Oslash", "Ø"),
    ("dotlessi", "ı"),
    ("exclamdown", "¡"),
    ("questiondown", "¿"),
    ("onehalf", "½"),
    ("onequarter", "¼"),
    ("threequarters", "¾"),
    ("fraction", "\u{2044}"),
];

const ACCENTS: &[(&str, char)] = &[
    ("dieresis", '\u{308}'),
    ("acute", '\u{301}'),
    ("grave", '\u{300}'),
    ("circumflex", '\u{302}'),
    ("tilde", '\u{303}'),
    ("caron", '\u{30C}'),
    ("cedilla", '\u{327}'),
    ("ring", '\u{30A}'),
];

/// A glyph name as text: the common names, `uniXXXX`, single letters and letter + accent.
fn glyph(name: &str) -> Option<String> {
    use unicode_normalization::UnicodeNormalization as _;
    if let Some((_, s)) = GLYPHS.iter().find(|(n, _)| *n == name) {
        return Some((*s).to_string());
    }
    if let Some(h) = name.strip_prefix("uni").filter(|h| h.len() == 4) {
        return u32::from_str_radix(h, 16)
            .ok()
            .and_then(char::from_u32)
            .map(String::from);
    }
    let mut cs = name.chars();
    let first = cs.next().filter(char::is_ascii_alphabetic)?;
    let rest = cs.as_str();
    if rest.is_empty() {
        return Some(first.to_string());
    }
    let (_, mark) = ACCENTS.iter().find(|(n, _)| *n == rest)?;
    Some([first, *mark].iter().collect::<String>().nfc().collect())
}

/// How the bytes of one font become text.
#[derive(Debug, Default)]
struct Font {
    /// Codes are two bytes wide (composite font).
    wide: bool,
    /// `ToUnicode`.
    cmap: HashMap<u32, String>,
    /// Single-byte encoding; `None` at a position = not known.
    simple: Vec<Option<String>>,
}

fn utf16be(b: &[u8]) -> String {
    let units = b.chunks(2).map(|c| {
        if c.len() == 2 {
            u16::from_be_bytes([c[0], c[1]])
        } else {
            u16::from(c[0])
        }
    });
    char::decode_utf16(units)
        .map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

fn code(b: &[u8]) -> u32 {
    b.iter().take(4).fold(0, |v, x| v << 8 | u32::from(*x))
}

/// Read the `bfchar` and `bfrange` sections of a `ToUnicode` map.
fn to_unicode(data: &[u8]) -> HashMap<u32, String> {
    let mut map = HashMap::new();
    let mut lex = Lex::new(data);
    let mut mode = 0_u8;
    let mut args: Vec<Obj> = Vec::new();
    while let Some(o) = lex.obj(0) {
        match o {
            Obj::Op(op) => {
                mode = match op.as_str() {
                    "beginbfchar" => 1,
                    "beginbfrange" => 2,
                    _ => 0,
                };
                args.clear();
            }
            other if mode > 0 => {
                args.push(other);
                match (mode, args.as_slice()) {
                    (1, [Obj::Str(src), Obj::Str(dst)]) => {
                        map.insert(code(src), utf16be(dst));
                        args.clear();
                    }
                    (2, [Obj::Str(lo), Obj::Str(hi), Obj::Str(dst)]) => {
                        let (lo, hi) = (code(lo), code(hi));
                        let base: Vec<u16> = utf16be(dst).encode_utf16().collect();
                        for (k, c) in (lo..=hi.min(lo.saturating_add(65_535))).enumerate() {
                            let mut units = base.clone();
                            if let Some(last) = units.last_mut() {
                                *last = last.wrapping_add(u16::try_from(k).unwrap_or(0));
                            }
                            map.insert(c, String::from_utf16_lossy(&units));
                        }
                        args.clear();
                    }
                    (2, [Obj::Str(lo), Obj::Str(_), Obj::Arr(list)]) => {
                        for (k, d) in list.iter().enumerate() {
                            if let Obj::Str(dst) = d {
                                map.insert(
                                    code(lo).saturating_add(u32::try_from(k).unwrap_or(0)),
                                    utf16be(dst),
                                );
                            }
                        }
                        args.clear();
                    }
                    (_, a) if a.len() >= 3 => args.clear(),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    map
}

fn simple_encoding(base: Option<&str>, symbolic: bool) -> Vec<Option<String>> {
    let mut table: Vec<Option<String>> = vec![None; 256];
    if symbolic {
        return table;
    }
    for b in 0x20..0x7F_u8 {
        table[usize::from(b)] = Some(char::from(b).to_string());
    }
    for b in *b"\n\r\t" {
        table[usize::from(b)] = Some(" ".into());
    }
    match base {
        Some("MacRomanEncoding") => {
            for (i, c) in MAC_ROMAN_HIGH.chars().enumerate() {
                table[0x80 + i] = Some(c.to_string());
            }
        }
        Some("WinAnsiEncoding") => {
            for b in 0x80..=0xFF_u8 {
                table[usize::from(b)] = Some(text::cp1252(b).to_string());
            }
        }
        // the standard encoding of a font without one: ASCII with typographic quotes; the upper
        // half is not guessed
        _ => {
            table[0x27] = Some("\u{2019}".into());
            table[0x60] = Some("\u{2018}".into());
        }
    }
    table
}

impl Font {
    fn read(doc: &Doc<'_>, d: &Dict) -> Font {
        let subtype = doc.get(d, "Subtype").name().unwrap_or("");
        let base_font = doc.get(d, "BaseFont").name().unwrap_or("");
        let symbolic = base_font.contains("Symbol") || base_font.contains("Dingbats");
        let cmap = match d.get("ToUnicode") {
            Some(Obj::Ref(id)) => doc.stream(*id).map(|s| to_unicode(&s)).unwrap_or_default(),
            _ => HashMap::new(),
        };
        let mut font = Font {
            wide: subtype == "Type0",
            cmap,
            simple: Vec::new(),
        };
        if font.wide {
            return font;
        }
        match doc.get(d, "Encoding") {
            Obj::Name(n) => font.simple = simple_encoding(Some(n), symbolic),
            Obj::Dict(e) => {
                font.simple = simple_encoding(doc.get(e, "BaseEncoding").name(), symbolic);
                if let Obj::Arr(diffs) = doc.get(e, "Differences") {
                    let mut at = 0_usize;
                    for x in diffs {
                        match doc.resolve(x) {
                            Obj::Num(n) if *n >= 0.0 && *n < 256.0 => {
                                #[allow(
                                    clippy::cast_possible_truncation,
                                    clippy::cast_sign_loss,
                                    reason = "checked to be 0..256"
                                )]
                                {
                                    at = *n as usize;
                                }
                            }
                            Obj::Name(g) => {
                                if at < 256 {
                                    font.simple[at] = glyph(g);
                                }
                                at += 1;
                            }
                            _ => {}
                        }
                    }
                }
            }
            _ => font.simple = simple_encoding(None, symbolic),
        }
        font
    }

    /// Text of a shown string; the second number counts codes that could not be read.
    fn decode(&self, bytes: &[u8]) -> (String, usize) {
        let mut out = String::new();
        let mut unknown = 0;
        if self.wide {
            for pair in bytes.chunks(2) {
                match self.cmap.get(&code(pair)) {
                    Some(s) => out.push_str(s),
                    None => unknown += 1,
                }
            }
            return (out, unknown);
        }
        for b in bytes {
            let hit = self
                .cmap
                .get(&u32::from(*b))
                .or_else(|| self.simple.get(usize::from(*b)).and_then(Option::as_ref));
            match hit {
                Some(s) => out.push_str(s),
                None => unknown += 1,
            }
        }
        (out, unknown)
    }
}

// ---------------------------------------------------------------------------------------------
// Page content
// ---------------------------------------------------------------------------------------------

/// What the built-in reader found on one page.
#[derive(Debug, Default, Clone)]
struct PageOut {
    text: String,
    /// Codes shown with a font whose encoding is not known.
    unknown: usize,
    has_image: bool,
    /// A content stream used a filter the reader does not have.
    unreadable: bool,
}

type Matrix = [f64; 6];
const IDENTITY: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

fn mul(a: &Matrix, b: &Matrix) -> Matrix {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

struct Painter<'d, 'a> {
    doc: &'d Doc<'a>,
    fonts: HashMap<*const Dict, Font>,
    out: PageOut,
    /// Vertical position of the last text shown, and whether the pen moved since.
    last_y: Option<f64>,
    moved: bool,
    /// How many more form objects this page may draw (forms can nest and repeat).
    forms_left: u32,
}

impl<'d> Painter<'d, '_> {
    fn show(&mut self, font: Option<*const Dict>, bytes: &[u8], y: f64, size: f64) {
        let (text, unknown) = match font.and_then(|f| self.fonts.get(&f)) {
            Some(f) => f.decode(bytes),
            None => (String::new(), bytes.len()),
        };
        self.out.unknown += unknown;
        if text.is_empty() || self.out.text.len() > MAX_PAGE_TEXT {
            return;
        }
        let t = &mut self.out.text;
        if let Some(last) = self.last_y {
            let line = (size.abs() * 0.4).max(1.0);
            if (y - last).abs() > line {
                if !t.ends_with('\n') {
                    t.push('\n');
                }
            } else if self.moved && !t.ends_with(char::is_whitespace) && !text.starts_with(' ') {
                t.push(' ');
            }
        }
        t.push_str(&text);
        self.last_y = Some(y);
        self.moved = false;
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one arm per text operator of the content stream"
    )]
    fn run(&mut self, data: &[u8], resources: Option<&'d Dict>, depth: u8) {
        let doc = self.doc;
        let font_dict = resources.and_then(|r| doc.dict(r.get("Font")?));
        let xobjects = resources.and_then(|r| doc.dict(r.get("XObject")?));
        let mut lex = Lex::new(data);
        let mut args: Vec<Obj> = Vec::new();
        let mut ctm = IDENTITY;
        let mut saved: Vec<Matrix> = Vec::new();
        let mut line = IDENTITY;
        let mut leading = 0.0;
        let mut size = 12.0;
        let mut font: Option<*const Dict> = None;
        let n = |args: &[Obj], i: usize| args.get(i).and_then(Obj::num).unwrap_or(0.0);
        while let Some(o) = lex.obj(0) {
            let Obj::Op(op) = o else {
                if args.len() < 64 {
                    args.push(o);
                }
                continue;
            };
            let y = |line: &Matrix, ctm: &Matrix| mul(line, ctm)[5];
            match op.as_str() {
                "q" => saved.push(ctm),
                "Q" => ctm = saved.pop().unwrap_or(ctm),
                "cm" if args.len() >= 6 => {
                    let m = [
                        n(&args, 0),
                        n(&args, 1),
                        n(&args, 2),
                        n(&args, 3),
                        n(&args, 4),
                        n(&args, 5),
                    ];
                    ctm = mul(&m, &ctm);
                }
                "BT" => {
                    line = IDENTITY;
                    self.moved = true;
                }
                "Tf" => {
                    size = n(&args, 1);
                    font = args
                        .first()
                        .and_then(Obj::name)
                        .and_then(|name| font_dict?.get(name))
                        .and_then(|f| doc.dict(f))
                        .map(|d| {
                            let key = std::ptr::from_ref(d);
                            self.fonts.entry(key).or_insert_with(|| Font::read(doc, d));
                            key
                        });
                }
                "TL" => leading = n(&args, 0),
                "Td" | "TD" => {
                    let (tx, ty) = (n(&args, 0), n(&args, 1));
                    if op == "TD" {
                        leading = -ty;
                    }
                    line = mul(&[1.0, 0.0, 0.0, 1.0, tx, ty], &line);
                    self.moved = true;
                }
                "Tm" if args.len() >= 6 => {
                    line = [
                        n(&args, 0),
                        n(&args, 1),
                        n(&args, 2),
                        n(&args, 3),
                        n(&args, 4),
                        n(&args, 5),
                    ];
                    self.moved = true;
                }
                "T*" => {
                    line = mul(&[1.0, 0.0, 0.0, 1.0, 0.0, -leading], &line);
                    self.moved = true;
                }
                "Tj" | "'" | "\"" => {
                    if op != "Tj" {
                        line = mul(&[1.0, 0.0, 0.0, 1.0, 0.0, -leading], &line);
                        self.moved = true;
                    }
                    if let Some(Obj::Str(s)) = args.last() {
                        self.show(font, s, y(&line, &ctm), size);
                    }
                }
                "TJ" => {
                    if let Some(Obj::Arr(parts)) = args.last() {
                        for p in parts {
                            match p {
                                Obj::Str(s) => self.show(font, s, y(&line, &ctm), size),
                                Obj::Num(k) if *k < -200.0 => self.moved = true,
                                _ => {}
                            }
                        }
                    }
                }
                "Do" => {
                    let target = args
                        .first()
                        .and_then(Obj::name)
                        .and_then(|name| xobjects?.get(name));
                    if let Some(Obj::Ref(id)) = target {
                        if let Some(Obj::Dict(x)) = doc.objs.get(id) {
                            match doc.get(x, "Subtype").name() {
                                Some("Image") => self.out.has_image = true,
                                Some("Form") if depth < 8 && self.forms_left > 0 => {
                                    match doc.stream(*id) {
                                        Some(inner) => {
                                            let res = x
                                                .get("Resources")
                                                .and_then(|r| doc.dict(r))
                                                .or(resources);
                                            self.forms_left -= 1;
                                            self.run(&inner, res, depth + 1);
                                        }
                                        None => self.out.unreadable = true,
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
                "BI" => {
                    self.out.has_image = true;
                    // inline image data is binary: continue after its end marker
                    let mut at = lex.i;
                    while let Some(p) = find(data, b"EI", at) {
                        at = p + 2;
                        let before = p > 0 && is_ws(data[p - 1]);
                        let after = data.get(p + 2).is_none_or(|b| is_ws(*b));
                        if before && after {
                            break;
                        }
                    }
                    lex.i = at.max(lex.i);
                }
                _ => {}
            }
            args.clear();
        }
    }
}

fn visible(s: &str) -> usize {
    s.chars()
        .filter(|c| !c.is_whitespace() && !c.is_control())
        .count()
}

fn tidy(page: &str) -> String {
    let lines: Vec<&str> = page.lines().map(str::trim).collect();
    let mut out: Vec<&str> = Vec::new();
    for l in lines {
        if l.is_empty() && out.last().is_none_or(|p| p.is_empty()) {
            continue;
        }
        out.push(l);
    }
    out.join("\n").trim().to_string()
}

fn builtin_pages(doc: &Doc<'_>) -> Vec<PageOut> {
    doc.pages()
        .into_iter()
        .map(|(page, resources)| {
            let mut painter = Painter {
                doc,
                fonts: HashMap::new(),
                out: PageOut::default(),
                last_y: None,
                moved: false,
                forms_left: 2_000,
            };
            let contents: Vec<u32> = match page.get("Contents") {
                Some(Obj::Ref(id)) => match doc.objs.get(id) {
                    Some(Obj::Arr(a)) => a
                        .iter()
                        .filter_map(|x| match x {
                            Obj::Ref(i) => Some(*i),
                            _ => None,
                        })
                        .collect(),
                    _ => vec![*id],
                },
                Some(Obj::Arr(a)) => a
                    .iter()
                    .filter_map(|x| match x {
                        Obj::Ref(i) => Some(*i),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            let mut data = Vec::new();
            for id in contents {
                match doc.stream(id) {
                    Some(s) => {
                        data.extend_from_slice(&s);
                        data.push(b'\n');
                    }
                    None => painter.out.unreadable = true,
                }
            }
            painter.run(&data, resources, 0);
            painter.out.text = tidy(&painter.out.text);
            painter.out
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Document level
// ---------------------------------------------------------------------------------------------

/// A text string of the document information: UTF-16 with a byte order mark, else `PDFDocEncoding`
/// (read as Windows-1252).
fn info_string(doc: &Doc<'_>, info: &Dict, key: &str) -> Option<String> {
    let Obj::Str(b) = doc.get(info, key) else {
        return None;
    };
    let s = match b.strip_prefix(&[0xFE, 0xFF]) {
        Some(rest) => utf16be(rest),
        None => b.iter().map(|x| text::cp1252(*x)).collect(),
    };
    Some(s.trim().to_string()).filter(|s| !s.is_empty())
}

/// `D:20240115091200+01'00'` (04 §15.26).
fn pdf_date(raw: &str, zone: &(jiff::tz::TimeZone, String)) -> Option<Claimed> {
    static DATE: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"^(?:D:)?(\d{4})(\d{2})?(\d{2})?(\d{2})?(\d{2})?(\d{2})?(?:([Zz])|([+-])(\d{2})'?(\d{2})?'?)?",
        )
        .ok()
    });
    let c = DATE.as_ref()?.captures(raw.trim())?;
    let part = |i: usize, default: i8| {
        c.get(i)
            .and_then(|m| m.as_str().parse::<i8>().ok())
            .unwrap_or(default)
    };
    let date = (c.get(1)?.as_str().parse().ok()?, part(2, 1), part(3, 1));
    let time = (part(4, 0), part(5, 0), part(6, 0));
    if c.get(7).is_some() {
        return text::offset_time(date, time, 0, "pdf_creation_date");
    }
    if let Some(sign) = c.get(8) {
        let secs = i32::from(part(9, 0)) * 3600 + i32::from(part(10, 0)) * 60;
        let secs = if sign.as_str() == "-" { -secs } else { secs };
        return text::offset_time(date, time, secs, "pdf_creation_date");
    }
    text::local_time(date, c.get(4).map(|_| time), zone, "pdf_creation_date")
}

fn key_line(line: &str) -> String {
    line.trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_digit() { '#' } else { c })
        .collect()
}

/// Remove a first or last line that is the same on at least 60 % of the pages (page numbers
/// count as the same). Returns what was removed: (header, footer).
fn strip_repeats(pages: &mut [String]) -> (Option<String>, Option<String>) {
    let with_text = pages.iter().filter(|p| !p.trim().is_empty()).count();
    if with_text < 2 {
        return (None, None);
    }
    let mut removed = (None, None);
    for first in [true, false] {
        let pick = |p: &String| -> Option<String> {
            let mut lines = p.lines().filter(|l| !l.trim().is_empty());
            if first {
                lines.next().map(str::to_string)
            } else {
                lines.next_back().map(str::to_string)
            }
        };
        let mut counts: HashMap<String, (usize, String)> = HashMap::new();
        for p in pages.iter() {
            if let Some(l) = pick(p) {
                counts.entry(key_line(&l)).or_insert((0, l)).0 += 1;
            }
        }
        let Some((key, (n, sample))) = counts.into_iter().max_by_key(|(_, (n, _))| *n) else {
            continue;
        };
        if n < 2 || n * 10 < with_text * 6 {
            continue;
        }
        for p in pages.iter_mut() {
            if pick(p).is_some_and(|l| key_line(&l) == key) {
                let lines: Vec<&str> = p.lines().collect();
                let at = if first {
                    lines.iter().position(|l| !l.trim().is_empty())
                } else {
                    lines.iter().rposition(|l| !l.trim().is_empty())
                };
                if let Some(at) = at {
                    let mut kept = lines.clone();
                    kept.remove(at);
                    *p = kept.join("\n").trim().to_string();
                }
            }
        }
        if first {
            removed.0 = Some(sample);
        } else {
            removed.1 = Some(sample);
        }
    }
    removed
}

/// One page after text layer, OCR and clean-up.
#[derive(Debug, Default, Clone)]
struct Page {
    text: String,
    ocr_conf: Option<f32>,
}

#[allow(
    clippy::too_many_lines,
    reason = "metadata, page text, OCR, clean-up and records of one document in order"
)]
fn parse_file(path: &Path, opts: &FileOptions<'_>) -> Result<Parsed> {
    let (raw, cut) = text::read_capped(path, MAX_FILE)?;
    if !raw[..raw.len().min(1024)].windows(5).any(|w| w == b"%PDF-") {
        return Err(text::not_a("a PDF"));
    }
    let sha = text::sha_hex(&raw);
    let doc = Doc::read(&raw);
    let zone = opts.zone();
    let info = doc.trailer.get("Info").and_then(|i| doc.dict(i));
    let title = info.and_then(|i| info_string(&doc, i, "Title"));
    let author = info.and_then(|i| info_string(&doc, i, "Author"));
    let created = info
        .and_then(|i| info_string(&doc, i, "CreationDate"))
        .and_then(|d| pdf_date(&d, &zone));
    let claimed = created.or_else(|| text::file_claimed(path));
    let mut conv = text::file_conversation(path, opts, title, &sha, claimed.as_ref());
    conv.meta["author"] = json!(author);
    if cut {
        text::warn(&mut conv.meta, "W_FILE_TOO_LARGE");
    }
    let own = author.as_ref().is_some_and(|a| {
        opts.identity_names
            .iter()
            .any(|n| n.trim().eq_ignore_ascii_case(a.trim()))
    });
    let (whose, by) = match opts.whose {
        Some(w) => (w, "hub"),
        None if own => (Whose::Mine, "identity"),
        None => (Whose::Others, "default"),
    };
    text::note_whose(&mut conv.meta, whose, by);

    let encrypted = doc.trailer.contains_key("Encrypt");
    let builtin = if encrypted {
        Vec::new()
    } else {
        builtin_pages(&doc)
    };
    let from_helper = match opts.pdf_text {
        Some(helper) => Some(helper.pages(path)?),
        None => None,
    };
    if encrypted && from_helper.is_none() {
        // the built-in reader cannot tell an open password from mere restrictions: the person decides
        conv.meta["error"] =
            json!({"code": "E_NOT_READABLE", "kind": "needs_user", "detail": "encrypted"});
        return Ok(Parsed {
            conv,
            messages: Vec::new(),
        });
    }
    if encrypted {
        conv.meta["restricted"] = json!(true);
    }
    conv.meta["reader"] = json!(if from_helper.is_some() {
        "helper"
    } else {
        "builtin"
    });
    let count = from_helper.as_ref().map_or(builtin.len(), Vec::len);
    conv.meta["pages"] = json!(count);

    let mut pages: Vec<Page> = Vec::with_capacity(count);
    let mut needs_ocr: Vec<usize> = Vec::new();
    let mut undecoded: Vec<usize> = Vec::new();
    for i in 0..count {
        let built = builtin.get(i);
        let mut page = Page {
            text: match &from_helper {
                Some(h) => tidy(&h[i]),
                None => built.map(|b| b.text.clone()).unwrap_or_default(),
            },
            ocr_conf: None,
        };
        let scan = visible(&page.text) < SCAN_BELOW
            && built.map_or(from_helper.is_some(), |b| b.has_image);
        if scan {
            let read = opts
                .ocr
                .map(|ocr: &dyn Ocr| ocr.pdf_page(path, u32::try_from(i + 1).unwrap_or(u32::MAX)))
                .transpose()?
                .map(|blocks| reading_order(&blocks));
            match read {
                Some((t, confidence)) if visible(&t) >= 3 => {
                    page.text = t;
                    page.ocr_conf = Some(confidence);
                }
                Some(_) => {}
                None => needs_ocr.push(i + 1),
            }
        } else if from_helper.is_none()
            && built.is_some_and(|b| b.unreadable || b.unknown > visible(&b.text))
        {
            // more glyphs unread than read: the text layer is beyond the built-in reader
            undecoded.push(i + 1);
            page.text.clear();
        }
        pages.push(page);
    }
    if !needs_ocr.is_empty() {
        conv.meta["needs_ocr"] = json!(needs_ocr);
    }
    if !undecoded.is_empty() {
        conv.meta["needs_helper"] = json!(undecoded);
        text::warn(&mut conv.meta, "W_FORMAT_VARIANT");
    }

    let mut texts: Vec<String> = pages.iter().map(|p| p.text.clone()).collect();
    let (header, footer) = strip_repeats(&mut texts);
    if let Some(h) = header {
        conv.meta["removed_header"] = json!(h);
    }
    if let Some(f) = footer {
        conv.meta["removed_footer"] = json!(f);
    }

    // records: pages merged up to ~2,000 characters, never more than 4 pages (04 §2.1)
    let mut messages: Vec<NormMessage> = Vec::new();
    let mut i = 0;
    while i < texts.len() {
        if texts[i].trim().is_empty() {
            i += 1;
            continue;
        }
        let from = i;
        let mut body = texts[i].clone();
        let mut to = i;
        while to + 1 < texts.len()
            && to + 1 - from < GROUP_PAGES
            && body.chars().count() + texts[to + 1].chars().count() <= GROUP_CHARS
        {
            to += 1;
            if !texts[to].trim().is_empty() {
                body.push_str("\n\n");
                body.push_str(&texts[to]);
            }
        }
        let key = if from == to {
            format!("p{}", from + 1)
        } else {
            format!("p{}-{}", from + 1, to + 1)
        };
        let confs: Vec<f32> = pages[from..=to].iter().filter_map(|p| p.ocr_conf).collect();
        for s in text::split_long(Section {
            key,
            text: body,
            ..Section::default()
        }) {
            let mut m = text::file_message(&s, whose, claimed.as_ref(), &sha);
            let mut meta: Value = json!({
                "section_key": s.key,
                "location": {"page_from": from + 1, "page_to": to + 1},
            });
            if !confs.is_empty() {
                meta["ocr"] = json!(true);
                #[allow(clippy::cast_precision_loss, reason = "a handful of pages")]
                let mean = confs.iter().sum::<f32>() / confs.len() as f32;
                meta["ocr_conf"] = json!((f64::from(mean) * 100.0).round() / 100.0);
            }
            if let Some(c) = &claimed {
                c.stamp(&mut meta);
            }
            m.meta = meta;
            if whose == Whose::Others {
                m.display_name.clone_from(&author);
            }
            messages.push(m);
        }
        i = to + 1;
    }
    if messages.is_empty() && needs_ocr.is_empty() && undecoded.is_empty() {
        conv.meta["error"] = json!({"code": "E_FORMAT_EMPTY", "kind": "permanent"});
    }
    Ok(Parsed { conv, messages })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zone() -> (jiff::tz::TimeZone, String) {
        (jiff::tz::TimeZone::UTC, "UTC".into())
    }

    #[test]
    fn objects() {
        let mut l =
            Lex::new(b"<< /A 12 0 R /B [1 -2.5 (a\\(b\\)\\101) <4142>] /C#20x true >> 1 0 1 RG");
        let Some(Obj::Dict(d)) = l.obj(0) else {
            unreachable!("a dictionary")
        };
        assert_eq!(d.get("A"), Some(&Obj::Ref(12)));
        assert_eq!(
            d.get("B"),
            Some(&Obj::Arr(vec![
                Obj::Num(1.0),
                Obj::Num(-2.5),
                Obj::Str(b"a(b)A".to_vec()),
                Obj::Str(b"AB".to_vec())
            ]))
        );
        assert_eq!(d.get("C x"), Some(&Obj::Bool(true)));
        let rest: Vec<Obj> = std::iter::from_fn(|| l.obj(0)).collect();
        assert_eq!(
            rest,
            [
                Obj::Num(1.0),
                Obj::Num(0.0),
                Obj::Num(1.0),
                Obj::Op("RG".into())
            ]
        );
    }

    #[test]
    fn creation_dates() {
        let z = zone();
        assert_eq!(
            pdf_date("D:20260302090000+01'00'", &z).map(|c| (c.ms, c.tz)),
            Some((1_772_438_400_000, Some("+01:00".into())))
        );
        assert_eq!(
            pdf_date("D:20261202162353Z00'00'", &z).and_then(|c| c.tz),
            Some("+00:00".into())
        );
        assert_eq!(
            pdf_date("D:2026", &z).map(|c| (c.ms, c.day_only)),
            Some((1_767_268_800_000, true))
        );
        assert_eq!(pdf_date("yesterday", &z), None);
    }

    #[test]
    fn to_unicode_maps_and_glyph_names() {
        let m = to_unicode(
            b"1 beginbfchar <01> <0041> endbfchar 2 beginbfrange <02> <04> <0042> <10> <11> [<00DC> <D83DDE00>] endbfrange",
        );
        assert_eq!(m.get(&1).map(String::as_str), Some("A"));
        assert_eq!(m.get(&4).map(String::as_str), Some("D"));
        assert_eq!(m.get(&0x10).map(String::as_str), Some("Ü"));
        assert_eq!(m.get(&0x11).map(String::as_str), Some("\u{1F600}"));
        assert_eq!(glyph("udieresis").as_deref(), Some("ü"));
        assert_eq!(glyph("uni20AC").as_deref(), Some("\u{20AC}"));
        assert_eq!(glyph("g123"), None);
    }

    #[test]
    fn ascii85_round() {
        assert_eq!(
            ascii85(b"87cURD]i,\"Ebo80~>").as_deref(),
            Some(&b"Hello World!"[..])
        );
    }

    #[test]
    fn repeated_lines_go() {
        let mut p = vec![
            "Report\nalpha\nPage 1 of 3".to_string(),
            "Report\nbeta\nPage 2 of 3".to_string(),
            "Report\ngamma\nPage 3 of 3".to_string(),
        ];
        let removed = strip_repeats(&mut p);
        assert_eq!(p, ["alpha", "beta", "gamma"]);
        assert_eq!(removed, (Some("Report".into()), Some("Page 1 of 3".into())));
        let mut single = vec!["Only page\nwith text".to_string()];
        assert_eq!(strip_repeats(&mut single), (None, None));
        assert_eq!(single, ["Only page\nwith text"]);
    }
}
