//! Word documents (04 §15.18): a `.docx` is a ZIP with XML. Paragraphs become Markdown, heading
//! styles open sections (04 §2.1), tables become Markdown tables. Tracked deletions are left out,
//! tracked insertions by another person are marked as `quoted` spans, comments are records of
//! their own. Entries are read in memory with size limits; nothing is unpacked to disk.

use super::text::{self, Block, Claimed, FileOptions, Span, Whose};
use super::web::{markdown_table, tokens, Tok};
use super::{NormMessage, Parsed, Sniff};
use crate::error::{Error, Result};
use serde_json::json;
use std::collections::HashMap;
use std::path::Path;

/// `sources.kind` (04 §15.0).
pub const KIND: &str = "docx";
/// Dedupe family of the kind (`source_kinds.family`).
pub const FAMILY: &str = "files";
/// Goes to `records.meta.pv`.
pub const PARSER_VERSION: u32 = 1;

/// One XML part is read up to this size (the part is held in memory while it is walked).
const MAX_PART: u64 = 64 * 1024 * 1024;
/// From this size on a part may expand by at most 200:1 (04 §S1).
const RATIO_FROM: u64 = 10 * 1024 * 1024;

/// Recognise a Word document by its parts: `word/document.xml` inside a ZIP.
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    let has = |name: &str| s.zip_entries.iter().any(|(n, _)| n == name);
    if !has("word/document.xml") {
        return None;
    }
    Some(if has("[Content_Types].xml") {
        0.95
    } else {
        0.8
    })
}

/// Parse a document, or every `.docx` in a folder, with the defaults.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    parse_with(path, &FileOptions::default())
}

/// Parse with the hub's choices and the person's names (04 §15.15): a document created under
/// another name is suggested as someone else's.
pub fn parse_with(path: &Path, opts: &FileOptions<'_>) -> Result<Vec<Parsed>> {
    let mut out = text::each_file(path, &["docx"], opts, &|file| parse_file(file, opts))?;
    // Word's lock files (`~$name.docx`) sit next to open documents
    out.retain(|p| {
        !p.conv.meta["path"]
            .as_str()
            .is_some_and(|f| text::stem(Path::new(f)).starts_with("~$"))
    });
    Ok(text::versioned(out, PARSER_VERSION))
}

type Zip = zip::ZipArchive<std::fs::File>;

/// One part of the package as text; `None` when it is not there.
fn part(zip: &mut Zip, name: &str) -> Result<Option<String>> {
    use std::io::Read as _;
    let Ok(entry) = zip.by_name(name) else {
        return Ok(None);
    };
    let (size, packed) = (entry.size(), entry.compressed_size().max(1));
    if size > MAX_PART || (size >= RATIO_FROM && size / packed > 200) {
        return Err(Error::Invalid(format!(
            "E_ARCHIVE_LIMIT: {name} is too large to be a document part"
        )));
    }
    let mut raw = Vec::new();
    entry.take(MAX_PART + 1).read_to_end(&mut raw)?;
    if raw.len() as u64 > MAX_PART {
        return Err(Error::Invalid(format!("E_ARCHIVE_LIMIT: {name}")));
    }
    Ok(Some(text::decode(&raw).0))
}

fn attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, v)| v.as_str())
}

/// Heading level of every paragraph style: by the style's built-in name (`heading 1`, the same
/// in every language of Word), inherited through `basedOn`.
fn heading_styles(styles_xml: &str) -> HashMap<String, u8> {
    let mut names: HashMap<String, (String, Option<String>)> = HashMap::new();
    let mut cur: Option<String> = None;
    for tok in tokens(styles_xml, false) {
        match tok {
            Tok::Open { name, attrs, .. } => match name.as_str() {
                "w:style" => {
                    cur = attr(&attrs, "w:styleId").map(str::to_string);
                    if let Some(id) = &cur {
                        names.insert(id.clone(), (String::new(), None));
                    }
                }
                "w:name" | "w:basedOn" => {
                    if let (Some(id), Some(val)) = (&cur, attr(&attrs, "w:val")) {
                        if let Some(entry) = names.get_mut(id) {
                            if name == "w:name" {
                                entry.0 = val.to_lowercase();
                            } else {
                                entry.1 = Some(val.to_string());
                            }
                        }
                    }
                }
                _ => {}
            },
            Tok::Close(name) if name == "w:style" => cur = None,
            _ => {}
        }
    }
    let mut out = HashMap::new();
    for id in names.keys() {
        let mut at = Some(id.clone());
        for _ in 0..8 {
            let Some((name, parent)) = at.as_ref().and_then(|a| names.get(a)) else {
                break;
            };
            if let Some(level) = named_level(name) {
                out.insert(id.clone(), level);
                break;
            }
            at.clone_from(parent);
        }
    }
    out
}

fn named_level(name: &str) -> Option<u8> {
    let n = name.trim().to_lowercase();
    if n == "title" {
        return Some(1);
    }
    let digits = n.trim_start_matches(|c: char| !c.is_ascii_digit());
    let word = n.trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ');
    let known = [
        "heading",
        "berschrift",
        "überschrift",
        "titre",
        "ttulo",
        "título",
        "titolo",
        "kop",
        "rubrik",
        "overskrift",
    ];
    if known.contains(&word) {
        return digits.parse::<u8>().ok().filter(|l| (1..=9).contains(l));
    }
    None
}

/// A comment from `word/comments.xml`.
#[derive(Debug, Default, Clone)]
struct Comment {
    id: String,
    author: String,
    date: Option<String>,
    text: String,
}

fn comments(xml: &str) -> Vec<Comment> {
    let mut out = Vec::new();
    let mut cur: Option<Comment> = None;
    let mut in_t = false;
    for tok in tokens(xml, false) {
        match tok {
            Tok::Open { name, attrs, .. } => match name.as_str() {
                "w:comment" => {
                    cur = Some(Comment {
                        id: attr(&attrs, "w:id").unwrap_or("").to_string(),
                        author: attr(&attrs, "w:author").unwrap_or("").to_string(),
                        date: attr(&attrs, "w:date").map(str::to_string),
                        text: String::new(),
                    });
                }
                "w:t" => in_t = true,
                "w:br" | "w:cr" => {
                    if let Some(c) = &mut cur {
                        c.text.push('\n');
                    }
                }
                _ => {}
            },
            Tok::Close(name) => match name.as_str() {
                "w:t" => in_t = false,
                "w:p" => {
                    if let Some(c) = &mut cur {
                        c.text.push('\n');
                    }
                }
                "w:comment" => out.extend(cur.take()),
                _ => {}
            },
            Tok::Text(t) => {
                if let (true, Some(c)) = (in_t, &mut cur) {
                    c.text.push_str(&t);
                }
            }
        }
    }
    for c in &mut out {
        c.text = c.text.trim().to_string();
    }
    out
}

/// `docProps/core.xml`: creator, last editor, created, title.
fn core_properties(xml: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut cur: Option<String> = None;
    for tok in tokens(xml, false) {
        match tok {
            Tok::Open { name, empty, .. } if !empty => cur = Some(name),
            Tok::Text(t) => {
                if let Some(name) = &cur {
                    if !t.trim().is_empty() {
                        out.insert(name.clone(), t.trim().to_string());
                    }
                }
            }
            _ => cur = None,
        }
    }
    out
}

/// The body of the document as blocks, plus the text each comment is anchored to.
struct Body {
    blocks: Vec<Block>,
    anchors: HashMap<String, String>,
}

/// State of the walk over `word/document.xml`.
#[derive(Default)]
struct Walk {
    blocks: Vec<Block>,
    anchors: HashMap<String, String>,
    open_anchors: HashMap<String, String>,
    /// The paragraph being built.
    para: String,
    spans: Vec<Span>,
    style: Option<String>,
    outline: Option<u8>,
    list_level: Option<usize>,
    /// Open tracked insertion: author, date, start offset in `para`.
    ins: Option<(String, Option<String>, usize)>,
    /// Depth inside elements whose content is not part of the text (deletions, fallbacks).
    skip: usize,
    in_t: bool,
    table_depth: usize,
    rows: Vec<Vec<String>>,
    cell: Vec<String>,
}

impl Walk {
    fn push(&mut self, t: &str) {
        self.para.push_str(t);
        for a in self.open_anchors.values_mut() {
            a.push_str(t);
        }
    }

    fn close_ins(&mut self, foreign: &dyn Fn(&str) -> bool) {
        if let Some((author, at, start)) = self.ins.take() {
            let end = self.para.chars().count();
            if start < end && foreign(&author) {
                self.spans.push(Span {
                    start,
                    end,
                    author: "quoted",
                    reason: "tracked_insert",
                    name: Some(author),
                    at,
                });
            }
        }
    }

    fn end_paragraph(&mut self, levels: &HashMap<String, u8>, foreign: &dyn Fn(&str) -> bool) {
        let reopen = self.ins.as_ref().map(|(a, d, _)| (a.clone(), d.clone()));
        self.close_ins(foreign);
        if let Some((a, d)) = reopen {
            self.ins = Some((a, d, 0));
        }
        let raw = std::mem::take(&mut self.para);
        let mut spans = std::mem::take(&mut self.spans);
        let style = self.style.take();
        let outline = self.outline.take();
        let list = self.list_level.take();
        let body = raw.trim_end();
        if self.table_depth > 0 {
            if !body.trim().is_empty() {
                self.cell.push(body.trim().to_string());
            }
            return;
        }
        if body.trim().is_empty() {
            return;
        }
        let level = outline
            .or_else(|| style.as_ref().and_then(|s| levels.get(s).copied()))
            .or_else(|| style.as_deref().and_then(named_level))
            .unwrap_or(0);
        let prefix = match (level, list) {
            (1..=9, _) => format!("{} ", "#".repeat(usize::from(level))),
            (_, Some(depth)) => format!("{}- ", "  ".repeat(depth.min(8))),
            _ => String::new(),
        };
        let shift = prefix.chars().count();
        let len = body.chars().count();
        spans.retain_mut(|s| {
            s.end = s.end.min(len) + shift;
            s.start += shift;
            s.start < s.end
        });
        self.blocks.push(Block {
            level: if level <= 3 { level } else { 0 },
            title: if level > 0 {
                body.trim().to_string()
            } else {
                String::new()
            },
            text: format!("{prefix}{body}"),
            spans,
        });
    }
}

/// Walk `word/document.xml` (04 §15.18): paragraphs, runs, tabs, breaks, lists, tables, tracked
/// changes and comment ranges.
#[allow(
    clippy::too_many_lines,
    reason = "one arm per element of the document body"
)]
fn body(xml: &str, levels: &HashMap<String, u8>, foreign: &dyn Fn(&str) -> bool) -> Body {
    let mut w = Walk::default();
    for tok in tokens(xml, false) {
        match tok {
            Tok::Open { name, attrs, empty } => {
                if w.skip > 0 {
                    if !empty {
                        w.skip += 1;
                    }
                    continue;
                }
                let val = attr(&attrs, "w:val");
                match name.as_str() {
                    "w:del" | "w:moveFrom" | "mc:Fallback" | "w:instrText" | "w:delText"
                        if !empty =>
                    {
                        w.skip = 1;
                    }
                    "w:pStyle" => w.style = val.map(str::to_string),
                    "w:outlineLvl" => {
                        w.outline = val
                            .and_then(|v| v.parse::<u8>().ok())
                            .filter(|l| *l < 9)
                            .map(|l| l + 1);
                    }
                    "w:ilvl" => w.list_level = val.and_then(|v| v.parse().ok()),
                    "w:numPr" => w.list_level = w.list_level.or(Some(0)),
                    "w:ins" if !empty => {
                        w.ins = Some((
                            attr(&attrs, "w:author").unwrap_or("").to_string(),
                            attr(&attrs, "w:date").map(str::to_string),
                            w.para.chars().count(),
                        ));
                    }
                    "w:t" if !empty => w.in_t = true,
                    "w:tab" => w.push("\t"),
                    "w:br" | "w:cr" => w.push("\n"),
                    "w:noBreakHyphen" => w.push("-"),
                    "w:commentRangeStart" => {
                        if let Some(id) = attr(&attrs, "w:id") {
                            w.open_anchors.insert(id.to_string(), String::new());
                        }
                    }
                    "w:commentRangeEnd" => {
                        if let Some((id, t)) =
                            attr(&attrs, "w:id").and_then(|id| w.open_anchors.remove_entry(id))
                        {
                            w.anchors.insert(id, t.trim().to_string());
                        }
                    }
                    "w:tbl" if !empty => {
                        w.table_depth += 1;
                        if w.table_depth == 1 {
                            w.rows.clear();
                        }
                    }
                    "w:tr" if !empty && w.table_depth == 1 => w.rows.push(Vec::new()),
                    "w:tc" if !empty && w.table_depth == 1 => w.cell.clear(),
                    _ => {}
                }
            }
            Tok::Close(name) => {
                if w.skip > 0 {
                    w.skip -= 1;
                    continue;
                }
                match name.as_str() {
                    "w:t" => w.in_t = false,
                    "w:ins" => w.close_ins(foreign),
                    "w:p" => w.end_paragraph(levels, foreign),
                    "w:tc" if w.table_depth == 1 => {
                        let cell = std::mem::take(&mut w.cell)
                            .join(" ")
                            .replace('\n', " ")
                            .replace('|', "\\|");
                        if let Some(row) = w.rows.last_mut() {
                            row.push(cell);
                        }
                    }
                    "w:tbl" => {
                        w.table_depth = w.table_depth.saturating_sub(1);
                        if w.table_depth == 0 {
                            let rows: Vec<Vec<String>> = std::mem::take(&mut w.rows)
                                .into_iter()
                                .filter(|r| !r.is_empty())
                                .collect();
                            if let Some(table) = markdown_table(&rows) {
                                w.blocks.push(Block {
                                    text: table,
                                    ..Block::default()
                                });
                            }
                        }
                    }
                    _ => {}
                }
            }
            Tok::Text(t) => {
                if w.skip == 0 && w.in_t {
                    w.push(&t);
                }
            }
        }
    }
    w.end_paragraph(levels, foreign);
    Body {
        blocks: w.blocks,
        anchors: w.anchors,
    }
}

fn same_person(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    !a.trim().is_empty() && norm(a) == norm(b)
}

#[allow(
    clippy::too_many_lines,
    reason = "package parts, authorship and records of one document in order"
)]
fn parse_file(path: &Path, opts: &FileOptions<'_>) -> Result<Parsed> {
    let (sha, _) = text::sha_file(path)?;
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path)?)
        .map_err(|e| Error::Invalid(format!("not a Word document: {e}")))?;
    let document = part(&mut zip, "word/document.xml")?.ok_or_else(|| {
        Error::Invalid("not a Word document: word/document.xml is missing".into())
    })?;
    let levels = part(&mut zip, "word/styles.xml")?
        .map(|x| heading_styles(&x))
        .unwrap_or_default();
    let props = part(&mut zip, "docProps/core.xml")?
        .map(|x| core_properties(&x))
        .unwrap_or_default();
    let notes = part(&mut zip, "word/comments.xml")?
        .map(|x| comments(&x))
        .unwrap_or_default();

    let creator = props.get("dc:creator").cloned().unwrap_or_default();
    let zone = opts.zone();
    let created = props
        .get("dcterms:created")
        .and_then(|d| text::parse_date(d, &zone, "dcterms:created"));
    let claimed: Option<Claimed> = created.or_else(|| text::file_claimed(path));

    // Whose names count as the person's own: the identity list, else the document's creator.
    let own: Vec<String> = if opts.identity_names.is_empty() {
        vec![creator.clone()]
    } else {
        opts.identity_names.clone()
    };
    let foreign = |name: &str| !own.iter().any(|o| same_person(o, name));
    let (whose, by) = match opts.whose {
        Some(w) => (w, "hub"),
        None if !opts.identity_names.is_empty() && !creator.trim().is_empty() => (
            if foreign(&creator) {
                Whose::Others
            } else {
                Whose::Mine
            },
            "identity",
        ),
        None => (Whose::Mine, "default"),
    };

    let body = body(&document, &levels, &foreign);
    let title = props.get("dc:title").filter(|t| !t.is_empty()).cloned();
    let mut conv = text::file_conversation(path, opts, title, &sha, claimed.as_ref());
    conv.meta["creator"] = json!(props.get("dc:creator"));
    conv.meta["last_modified_by"] = json!(props.get("cp:lastModifiedBy"));
    conv.meta["modified"] = json!(props.get("dcterms:modified"));
    text::note_whose(&mut conv.meta, whose, by);

    let mut messages: Vec<NormMessage> = text::sections(&body.blocks, "\n\n")
        .iter()
        .map(|s| {
            let mut m = text::file_message(s, whose, claimed.as_ref(), &sha);
            if whose == Whose::Others && !creator.is_empty() {
                m.display_name = Some(creator.clone());
            }
            m
        })
        .collect();
    for c in notes.iter().filter(|c| !c.text.is_empty()) {
        let theirs = foreign(&c.author);
        let at = c
            .date
            .as_deref()
            .and_then(|d| text::parse_date(d, &zone, "comment"))
            .or_else(|| claimed.clone());
        let mut meta = json!({
            "comment": true,
            "comment_author": c.author,
            "anchor_text": body.anchors.get(&c.id),
        });
        if let Some(a) = &at {
            a.stamp(&mut meta);
        }
        messages.push(NormMessage {
            external_id: format!("comment:{}", c.id),
            speaker: if theirs { "other" } else { "user" }.into(),
            author: if theirs { "quoted" } else { "human" }.into(),
            display_name: Some(c.author.clone()).filter(|a| !a.is_empty()),
            claimed_at_ms: at.map(|a| a.ms),
            text: c.text.clone(),
            meta,
            is_file: true,
            dedupe_extra: Some(sha.clone()),
            ..NormMessage::default()
        });
    }
    if messages.is_empty() {
        conv.meta["error"] = json!({"code": "E_FORMAT_EMPTY", "kind": "permanent"});
    }
    Ok(Parsed { conv, messages })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heading_levels_by_name_and_inheritance() {
        let levels = heading_styles(
            "<w:styles><w:style w:styleId=\"berschrift2\"><w:name w:val=\"heading 2\"/></w:style>\
             <w:style w:styleId=\"Mine\"><w:name w:val=\"My style\"/><w:basedOn w:val=\"berschrift2\"/></w:style>\
             <w:style w:styleId=\"Body\"><w:name w:val=\"Normal\"/></w:style></w:styles>",
        );
        assert_eq!(levels.get("berschrift2"), Some(&2));
        assert_eq!(levels.get("Mine"), Some(&2));
        assert_eq!(levels.get("Body"), None);
        assert_eq!(named_level("Heading3"), Some(3));
        assert_eq!(named_level("Normal"), None);
    }

    #[test]
    fn lists_breaks_and_fallbacks() {
        let b = body(
            "<w:body><w:p><w:pPr><w:numPr><w:ilvl w:val=\"1\"/><w:numId w:val=\"2\"/></w:numPr></w:pPr>\
             <w:r><w:t>item</w:t><w:br/><w:t>next</w:t></w:r></w:p>\
             <w:p><mc:AlternateContent><mc:Choice><w:r><w:t>shown</w:t></w:r></mc:Choice>\
             <mc:Fallback><w:r><w:t>hidden</w:t></w:r></mc:Fallback></mc:AlternateContent></w:p>\
             <w:p><w:pPr><w:outlineLvl w:val=\"0\"/></w:pPr><w:r><w:t>Top</w:t></w:r></w:p></w:body>",
            &HashMap::new(),
            &|_| true,
        );
        let texts: Vec<&str> = b.blocks.iter().map(|x| x.text.as_str()).collect();
        assert_eq!(texts, ["  - item\nnext", "shown", "# Top"]);
        assert_eq!(b.blocks[2].level, 1);
    }
}
