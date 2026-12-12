//! Web pages (04 §15.29): a saved page becomes readable text. [`parse`] reads a saved `.html`
//! file and never touches the network; [`fetch`] is the separate "way out" that loads a URL the
//! person asked for. This module also holds the tolerant markup reader that the HTML and DOCX
//! parsers share.

use super::text::{self, Claimed, FileOptions, Whose};
use super::{NormConversation, NormMessage, Parsed, Sniff};
use crate::error::{Error, Result};
use serde_json::{json, Value};
use std::fmt::Write as _;
use std::path::Path;

/// `sources.kind` (04 §15.0).
pub const KIND: &str = "web";
/// Dedupe family of the kind (`source_kinds.family`).
pub const FAMILY: &str = "files";
/// Goes to `records.meta.pv`.
pub const PARSER_VERSION: u32 = 1;

/// A page is read up to this size (04 §15.29).
pub const MAX_PAGE: u64 = 10 * 1024 * 1024;

// ---------------------------------------------------------------------------------------------
// Markup reader (HTML and XML)
// ---------------------------------------------------------------------------------------------

/// One piece of markup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Tok {
    /// `<name attr="v">`; `empty` for `<name/>`.
    Open {
        name: String,
        attrs: Vec<(String, String)>,
        empty: bool,
    },
    /// `</name>`.
    Close(String),
    /// Text with entities resolved.
    Text(String),
}

const ENTITIES: &[(&str, &str)] = &[
    ("amp", "&"),
    ("lt", "<"),
    ("gt", ">"),
    ("quot", "\""),
    ("apos", "'"),
    ("nbsp", "\u{A0}"),
    ("copy", "\u{A9}"),
    ("reg", "\u{AE}"),
    ("trade", "\u{2122}"),
    ("hellip", "\u{2026}"),
    ("mdash", "\u{2014}"),
    ("ndash", "\u{2013}"),
    ("lsquo", "\u{2018}"),
    ("rsquo", "\u{2019}"),
    ("sbquo", "\u{201A}"),
    ("ldquo", "\u{201C}"),
    ("rdquo", "\u{201D}"),
    ("bdquo", "\u{201E}"),
    ("laquo", "\u{AB}"),
    ("raquo", "\u{BB}"),
    ("bull", "\u{2022}"),
    ("middot", "\u{B7}"),
    ("euro", "\u{20AC}"),
    ("pound", "\u{A3}"),
    ("yen", "\u{A5}"),
    ("cent", "\u{A2}"),
    ("sect", "\u{A7}"),
    ("para", "\u{B6}"),
    ("deg", "\u{B0}"),
    ("plusmn", "\u{B1}"),
    ("times", "\u{D7}"),
    ("divide", "\u{F7}"),
    ("frac12", "\u{BD}"),
    ("micro", "\u{B5}"),
    ("shy", ""),
    ("ensp", " "),
    ("emsp", " "),
    ("thinsp", " "),
    ("zwnj", ""),
    ("zwj", ""),
    ("larr", "\u{2190}"),
    ("rarr", "\u{2192}"),
    ("uarr", "\u{2191}"),
    ("darr", "\u{2193}"),
    ("auml", "ä"),
    ("ouml", "ö"),
    ("uuml", "ü"),
    ("Auml", "Ä"),
    ("Ouml", "Ö"),
    ("Uuml", "Ü"),
    ("szlig", "ß"),
    ("eacute", "é"),
    ("egrave", "è"),
    ("ecirc", "ê"),
    ("euml", "ë"),
    ("Eacute", "É"),
    ("agrave", "à"),
    ("aacute", "á"),
    ("acirc", "â"),
    ("aring", "å"),
    ("atilde", "ã"),
    ("aelig", "æ"),
    ("ccedil", "ç"),
    ("ntilde", "ñ"),
    ("iacute", "í"),
    ("igrave", "ì"),
    ("icirc", "î"),
    ("iuml", "ï"),
    ("oacute", "ó"),
    ("ograve", "ò"),
    ("ocirc", "ô"),
    ("otilde", "õ"),
    ("oslash", "ø"),
    ("uacute", "ú"),
    ("ugrave", "ù"),
    ("ucirc", "û"),
];

/// Resolve character references (`&amp;`, `&#8211;`, `&#x2014;`); unknown names stay as written.
pub(crate) fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(a) = rest.find('&') {
        out.push_str(&rest[..a]);
        rest = &rest[a..];
        let end = rest[1..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '#'))
            .map_or(rest.len(), |e| e + 1);
        let name = &rest[1..end];
        let resolved: Option<String> = if let Some(num) = name.strip_prefix('#') {
            let code = match num.strip_prefix(['x', 'X']) {
                Some(h) => u32::from_str_radix(h, 16).ok(),
                None => num.parse().ok(),
            };
            code.and_then(char::from_u32).map(String::from)
        } else {
            ENTITIES
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| (*v).to_string())
        };
        match resolved {
            Some(r) if rest[end..].starts_with(';') => {
                out.push_str(&r);
                rest = &rest[end + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn attributes(src: &str, html: bool) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = src.trim_start();
    while !rest.is_empty() {
        let name_end = rest
            .find(|c: char| c.is_whitespace() || c == '=')
            .unwrap_or(rest.len());
        let mut name = rest[..name_end].trim_matches('/').to_string();
        if html {
            name = name.to_lowercase();
        }
        rest = rest[name_end..].trim_start();
        let mut value = String::new();
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            if let Some(q) = after.chars().next().filter(|c| *c == '"' || *c == '\'') {
                let body = &after[1..];
                let close = body.find(q).unwrap_or(body.len());
                value = unescape(&body[..close]);
                rest = body.get(close + 1..).unwrap_or("");
            } else {
                let close = after.find(char::is_whitespace).unwrap_or(after.len());
                value = unescape(&after[..close]);
                rest = &after[close..];
            }
        }
        if !name.is_empty() {
            out.push((name, value));
        }
        rest = rest.trim_start();
    }
    out
}

/// Read markup into pieces. Tolerant: comments, processing instructions and doctype are dropped,
/// a `<` that opens nothing is text. In HTML mode names are lowercased and the content of
/// `script` and `style` is one raw text.
pub(crate) fn tokens(src: &str, html: bool) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut rest = src;
    let push_text = |out: &mut Vec<Tok>, t: &str, raw: bool| {
        if !t.is_empty() {
            out.push(Tok::Text(if raw { t.to_string() } else { unescape(t) }));
        }
    };
    while !rest.is_empty() {
        let Some(lt) = rest.find('<') else {
            push_text(&mut out, rest, false);
            break;
        };
        push_text(&mut out, &rest[..lt], false);
        rest = &rest[lt..];
        if let Some(body) = rest.strip_prefix("<!--") {
            rest = body.find("-->").map_or("", |e| &body[e + 3..]);
        } else if let Some(body) = rest.strip_prefix("<![CDATA[") {
            let end = body.find("]]>").unwrap_or(body.len());
            push_text(&mut out, &body[..end], true);
            rest = body.get(end + 3..).unwrap_or("");
        } else if rest.starts_with("<!") || rest.starts_with("<?") {
            rest = rest.find('>').map_or("", |e| &rest[e + 1..]);
        } else if let Some(body) = rest.strip_prefix("</") {
            let end = body.find('>').unwrap_or(body.len());
            let name = body[..end].trim();
            out.push(Tok::Close(if html {
                name.to_lowercase()
            } else {
                name.to_string()
            }));
            rest = body.get(end + 1..).unwrap_or("");
        } else if rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
            let body = &rest[1..];
            let mut end = body.len();
            let mut quote: Option<char> = None;
            for (i, c) in body.char_indices() {
                match (quote, c) {
                    (None, '>') => {
                        end = i;
                        break;
                    }
                    (None, '"' | '\'') => quote = Some(c),
                    (Some(q), c) if c == q => quote = None,
                    _ => {}
                }
            }
            let inner = &body[..end];
            rest = body.get(end + 1..).unwrap_or("");
            let name_end = inner
                .find(|c: char| c.is_whitespace() || c == '/')
                .unwrap_or(inner.len());
            let mut name = inner[..name_end].to_string();
            if html {
                name = name.to_lowercase();
            }
            let empty = inner.ends_with('/');
            let attrs = attributes(&inner[name_end..], html);
            let raw_text = html && !empty && matches!(name.as_str(), "script" | "style");
            out.push(Tok::Open {
                name: name.clone(),
                attrs,
                empty,
            });
            if raw_text {
                let lower = rest.to_ascii_lowercase();
                let close = lower.find(&format!("</{name}")).unwrap_or(rest.len());
                push_text(&mut out, &rest[..close], true);
                rest = &rest[close..];
            }
        } else {
            push_text(&mut out, "<", true);
            rest = &rest[1..];
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// A small tree for HTML
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum Node {
    El(El),
    Text(String),
}

#[derive(Debug, Clone, Default)]
struct El {
    name: String,
    attrs: Vec<(String, String)>,
    kids: Vec<Node>,
}

impl El {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    fn els(&self) -> impl Iterator<Item = &El> {
        self.kids.iter().filter_map(|k| match k {
            Node::El(e) => Some(e),
            Node::Text(_) => None,
        })
    }

    /// All text below, whitespace collapsed.
    fn text(&self) -> String {
        fn walk(e: &El, out: &mut String) {
            for k in &e.kids {
                match k {
                    Node::Text(t) => out.push_str(t),
                    Node::El(c) if matches!(c.name.as_str(), "script" | "style") => {}
                    Node::El(c) => {
                        walk(c, out);
                        if is_block(&c.name) {
                            out.push(' ');
                        }
                    }
                }
            }
        }
        let mut out = String::new();
        walk(self, &mut out);
        collapse(&out)
    }

    fn find_all<'a>(&'a self, pred: &dyn Fn(&El) -> bool, out: &mut Vec<&'a El>) {
        for e in self.els() {
            if pred(e) {
                out.push(e);
            }
            e.find_all(pred, out);
        }
    }

    fn first(&self, name: &str) -> Option<&El> {
        let mut v = Vec::new();
        self.find_all(&|e| e.name == name, &mut v);
        v.into_iter().next()
    }
}

fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

fn is_block(name: &str) -> bool {
    matches!(
        name,
        "p" | "div"
            | "section"
            | "article"
            | "main"
            | "header"
            | "footer"
            | "nav"
            | "aside"
            | "ul"
            | "ol"
            | "li"
            | "table"
            | "tr"
            | "td"
            | "th"
            | "blockquote"
            | "pre"
            | "figure"
            | "figcaption"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "br"
            | "hr"
            | "body"
            | "html"
            | "form"
            | "dl"
            | "dt"
            | "dd"
    )
}

/// Which open elements a new element closes implicitly (`<p>` before a block, `<li>` before `<li>`).
fn closes(open: &str, new: &str) -> bool {
    match open {
        "p" => is_block(new) && new != "br",
        "li" => new == "li",
        "td" | "th" => matches!(new, "td" | "th" | "tr"),
        "tr" => new == "tr",
        "dt" | "dd" => matches!(new, "dt" | "dd"),
        "option" => new == "option",
        _ => false,
    }
}

/// Close the innermost open element: it becomes a child of the one around it.
fn close_top(stack: &mut Vec<El>) {
    if stack.len() > 1 {
        if let (Some(done), Some(parent)) = (stack.pop(), stack.last_mut()) {
            parent.kids.push(Node::El(done));
        }
    }
}

fn tree(src: &str) -> El {
    let mut stack: Vec<El> = vec![El {
        name: "#root".into(),
        ..El::default()
    }];
    for tok in tokens(src, true) {
        match tok {
            Tok::Text(t) => {
                if let Some(top) = stack.last_mut() {
                    top.kids.push(Node::Text(t));
                }
            }
            Tok::Open { name, attrs, empty } => {
                while stack.len() > 1 && stack.last().is_some_and(|t| closes(&t.name, &name)) {
                    close_top(&mut stack);
                }
                let el = El {
                    name,
                    attrs,
                    kids: Vec::new(),
                };
                if empty || VOID.contains(&el.name.as_str()) || stack.len() > 512 {
                    if let Some(top) = stack.last_mut() {
                        top.kids.push(Node::El(el));
                    }
                } else {
                    stack.push(el);
                }
            }
            Tok::Close(name) => {
                if stack.iter().skip(1).any(|e| e.name == name) {
                    while stack.len() > 1 {
                        let done = stack.last().is_some_and(|t| t.name == name);
                        close_top(&mut stack);
                        if done {
                            break;
                        }
                    }
                }
            }
        }
    }
    while stack.len() > 1 {
        close_top(&mut stack);
    }
    stack.pop().unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------
// Readable text
// ---------------------------------------------------------------------------------------------

const NOISE_TAGS: &[&str] = &[
    "script", "style", "noscript", "nav", "aside", "form", "iframe", "svg", "button", "select",
    "template", "dialog", "head", "object", "canvas", "video", "audio",
];
const NOISE_WORDS: &[&str] = &[
    "ad",
    "ads",
    "advert",
    "advertisement",
    "sponsor",
    "sponsored",
    "promo",
    "banner",
    "cookie",
    "cookies",
    "consent",
    "newsletter",
    "subscribe",
    "share",
    "sharing",
    "social",
    "sidebar",
    "related",
    "comments",
    "popup",
    "modal",
    "breadcrumb",
    "breadcrumbs",
    "paywall",
];

fn is_noise(e: &El, in_article: bool) -> bool {
    if NOISE_TAGS.contains(&e.name.as_str()) {
        return true;
    }
    if !in_article && matches!(e.name.as_str(), "header" | "footer") {
        return true;
    }
    if e.attr("hidden").is_some() || e.attr("aria-hidden") == Some("true") {
        return true;
    }
    [e.attr("class"), e.attr("id")]
        .into_iter()
        .flatten()
        .flat_map(|v| v.split(|c: char| !c.is_ascii_alphanumeric()))
        .any(|w| NOISE_WORDS.contains(&w.to_ascii_lowercase().as_str()))
}

/// Drop boilerplate subtrees: navigation, advertising, forms, scripts (04 test 40).
fn pruned(e: &El, in_article: bool) -> El {
    let inside = in_article || e.name == "article";
    El {
        name: e.name.clone(),
        attrs: e.attrs.clone(),
        kids: e
            .kids
            .iter()
            .filter_map(|k| match k {
                Node::Text(t) => Some(Node::Text(t.clone())),
                Node::El(c) if is_noise(c, inside) => None,
                Node::El(c) => Some(Node::El(pruned(c, inside))),
            })
            .collect(),
    }
}

fn link_chars(e: &El) -> usize {
    let mut v = Vec::new();
    e.find_all(&|x| x.name == "a", &mut v);
    v.iter().map(|a| a.text().chars().count()).sum()
}

/// The element that holds the article: paragraphs vote for their parent (fully) and grandparent
/// (half), weighted down by link density — the core of the Readability scoring.
fn best_container(root: &El) -> Option<&El> {
    fn walk<'a>(
        e: &'a El,
        parent: Option<&'a El>,
        grand: Option<&'a El>,
        scores: &mut Vec<(&'a El, f64)>,
    ) {
        if matches!(e.name.as_str(), "p" | "pre" | "blockquote") {
            let t = e.text();
            let len = t.chars().count();
            if len >= 25 {
                #[allow(clippy::cast_precision_loss, reason = "a score, not a count")]
                let s = 1.0 + t.matches(',').count() as f64 + (len as f64 / 100.0).min(3.0);
                for (target, weight) in [(parent, 1.0), (grand, 0.5)] {
                    if let Some(t) = target {
                        match scores.iter_mut().find(|(x, _)| std::ptr::eq(*x, t)) {
                            Some(hit) => hit.1 += s * weight,
                            None => scores.push((t, s * weight)),
                        }
                    }
                }
            }
        }
        for c in e.els() {
            walk(c, Some(e), parent, scores);
        }
    }
    let mut scores = Vec::new();
    walk(root, None, None, &mut scores);
    scores
        .into_iter()
        .map(|(e, s)| {
            let total = e.text().chars().count().max(1);
            #[allow(clippy::cast_precision_loss, reason = "a ratio")]
            let density = link_chars(e) as f64 / total as f64;
            let bonus = match e.name.as_str() {
                "article" => 1.5,
                "main" => 1.2,
                _ => 1.0,
            };
            (e, s * (1.0 - density) * bonus)
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(e, _)| e)
}

fn inline(e: &El, out: &mut String) {
    for k in &e.kids {
        match k {
            Node::Text(t) => out.push_str(t),
            Node::El(c) => match c.name.as_str() {
                "br" => out.push('\n'),
                "a" => {
                    let mut label = String::new();
                    inline(c, &mut label);
                    let label = collapse(&label);
                    match c
                        .attr("href")
                        .filter(|h| !h.starts_with('#') && !h.starts_with("javascript:"))
                    {
                        Some(href) if !label.is_empty() && label != href => {
                            let _ = write!(out, "[{label}]({href})");
                        }
                        Some(href) if label.is_empty() => out.push_str(href),
                        _ => out.push_str(&label),
                    }
                }
                "strong" | "b" => wrap(c, "**", out),
                "em" | "i" => wrap(c, "*", out),
                "code" | "kbd" => wrap(c, "`", out),
                "img" => {
                    if let Some(alt) = c.attr("alt").filter(|a| !a.trim().is_empty()) {
                        let _ = write!(out, "[image: {}]", alt.trim());
                    }
                }
                "script" | "style" => {}
                _ => inline(c, out),
            },
        }
    }
}

fn wrap(e: &El, mark: &str, out: &mut String) {
    let mut inner = String::new();
    inline(e, &mut inner);
    let inner = collapse(&inner);
    if !inner.is_empty() {
        let _ = write!(out, "{mark}{inner}{mark}");
    }
}

fn inline_text(e: &El) -> String {
    let mut s = String::new();
    inline(e, &mut s);
    s.lines()
        .map(collapse)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

fn has_block_child(e: &El) -> bool {
    e.els().any(|c| is_block(&c.name) && c.name != "br")
}

/// The text of preformatted content, exactly as written.
fn raw_text(e: &El, out: &mut String) {
    for k in &e.kids {
        match k {
            Node::Text(t) => out.push_str(t),
            Node::El(c) => raw_text(c, out),
        }
    }
}

/// An HTML table as a Markdown table.
fn table(e: &El) -> Option<String> {
    let mut rows = Vec::new();
    e.find_all(&|x| x.name == "tr", &mut rows);
    let lines: Vec<Vec<String>> = rows
        .iter()
        .map(|r| {
            r.els()
                .filter(|x| matches!(x.name.as_str(), "td" | "th"))
                .map(|x| x.text().replace('|', "\\|"))
                .collect()
        })
        .filter(|r: &Vec<String>| !r.is_empty())
        .collect();
    markdown_table(&lines)
}

/// Render an element as Markdown paragraphs.
fn render(e: &El, out: &mut Vec<String>) {
    let mut loose = El::default();
    let flush = |loose: &mut El, out: &mut Vec<String>| {
        let t = inline_text(loose);
        if !t.is_empty() {
            out.push(t);
        }
        loose.kids.clear();
    };
    for k in &e.kids {
        let Node::El(c) = k else {
            loose.kids.push(k.clone());
            continue;
        };
        if !is_block(&c.name) || c.name == "br" {
            loose.kids.push(k.clone());
            continue;
        }
        flush(&mut loose, out);
        match c.name.as_str() {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let level = usize::from(c.name.as_bytes()[1] - b'0');
                let t = collapse(&inline_text(c));
                if !t.is_empty() {
                    out.push(format!("{} {t}", "#".repeat(level)));
                }
            }
            "ul" | "ol" => {
                let ordered = c.name == "ol";
                let items: Vec<String> = c
                    .els()
                    .filter(|li| li.name == "li")
                    .enumerate()
                    .map(|(i, li)| {
                        let mut parts = Vec::new();
                        render(li, &mut parts);
                        let body = parts.join("\n").replace('\n', "\n  ");
                        if ordered {
                            format!("{}. {body}", i + 1)
                        } else {
                            format!("- {body}")
                        }
                    })
                    .collect();
                if !items.is_empty() {
                    out.push(items.join("\n"));
                }
            }
            "blockquote" => {
                let mut parts = Vec::new();
                render(c, &mut parts);
                let quoted: Vec<String> = parts
                    .join("\n\n")
                    .lines()
                    .map(|l| format!("> {l}").trim_end().to_string())
                    .collect();
                if !quoted.is_empty() {
                    out.push(quoted.join("\n"));
                }
            }
            "pre" => {
                let mut raw = String::new();
                raw_text(c, &mut raw);
                if !raw.trim().is_empty() {
                    out.push(format!("```\n{}\n```", raw.trim_matches('\n')));
                }
            }
            "table" => out.extend(table(c)),
            "hr" => out.push("---".into()),
            _ if has_block_child(c) => render(c, out),
            _ => {
                let t = inline_text(c);
                if !t.is_empty() {
                    out.push(t);
                }
            }
        }
    }
    flush(&mut loose, out);
}

/// Rows as a Markdown table; the first row is the header.
pub(crate) fn markdown_table(rows: &[Vec<String>]) -> Option<String> {
    let width = rows.iter().map(Vec::len).max().filter(|w| *w > 0)?;
    let line = |r: &Vec<String>| {
        let mut cells: Vec<&str> = r.iter().map(String::as_str).collect();
        cells.resize(width, "");
        format!("| {} |", cells.join(" | "))
    };
    let mut out = vec![line(&rows[0]), format!("|{}", " --- |".repeat(width))];
    out.extend(rows[1..].iter().map(line));
    Some(out.join("\n"))
}

/// What a page says about itself and its readable text.
#[derive(Debug, Clone, Default)]
pub(crate) struct Page {
    pub title: Option<String>,
    pub byline: Option<String>,
    pub site_name: Option<String>,
    pub canonical: Option<String>,
    pub published_at: Option<String>,
    pub lang: Option<String>,
    /// The main text as Markdown.
    pub markdown: String,
    /// The text looks like a login or subscription wall (`W_PAYWALL`).
    pub paywall: bool,
    /// How the text was found: `readability`, `main`, `article` or `body`.
    pub method: &'static str,
}

fn meta_content<'a>(metas: &[&'a El], keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| {
        metas
            .iter()
            .find(|m| m.attr("property") == Some(k) || m.attr("name") == Some(k))
            .and_then(|m| m.attr("content"))
            .map(str::trim)
            .filter(|c| !c.is_empty())
    })
}

/// Find a key anywhere in a JSON-LD value: a string, the `name` of an object, or the first of a list.
fn dig(v: &Value, key: &str, depth: u8) -> Option<String> {
    if depth > 6 {
        return None;
    }
    match v {
        Value::Object(o) => o
            .get(key)
            .and_then(|x| match x {
                Value::String(s) => Some(s.clone()),
                Value::Object(inner) => inner
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                Value::Array(a) => a.first().and_then(|f| {
                    f.as_str()
                        .map(str::to_string)
                        .or_else(|| f.get("name").and_then(Value::as_str).map(str::to_string))
                }),
                _ => None,
            })
            .or_else(|| o.values().find_map(|x| dig(x, key, depth + 1))),
        Value::Array(a) => a.iter().find_map(|x| dig(x, key, depth + 1)),
        _ => None,
    }
}

fn json_ld(root: &El, key: &str) -> Option<String> {
    let mut scripts = Vec::new();
    root.find_all(
        &|e| e.name == "script" && e.attr("type") == Some("application/ld+json"),
        &mut scripts,
    );
    scripts.iter().find_map(|s| {
        let raw: String = s
            .kids
            .iter()
            .filter_map(|k| match k {
                Node::Text(t) => Some(t.as_str()),
                Node::El(_) => None,
            })
            .collect();
        serde_json::from_str::<Value>(&raw)
            .ok()
            .and_then(|v| dig(&v, key, 0))
    })
}

fn saved_from(html: &str) -> Option<String> {
    // browsers write `<!-- saved from url=(0042)https://… -->` into pages saved to disk
    let head: String = html.chars().take(4096).collect();
    let a = head.find("saved from url=")? + "saved from url=".len();
    let rest = &head[a..];
    let rest = rest.find(')').map_or(rest, |p| &rest[p + 1..]);
    let end = rest.find(|c: char| c.is_whitespace() || c == '-')?;
    let url = rest[..end].trim();
    (url.starts_with("http://") || url.starts_with("https://")).then(|| url.to_string())
}

/// A URL without what only tracks: `utm_*`, `fbclid`, `gclid`, the fragment; scheme and host
/// lowercased (04 §15.29 `external_id`).
#[must_use]
pub fn normalize_url(url: &str) -> String {
    let url = url.trim();
    let no_fragment = url.split('#').next().unwrap_or(url);
    let (base, query) = match no_fragment.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (no_fragment, None),
    };
    let base = match base.split_once("://") {
        Some((scheme, rest)) => {
            let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
            format!("{}://{}{path}", scheme.to_lowercase(), host.to_lowercase())
        }
        None => base.to_string(),
    };
    let kept: Vec<&str> = query
        .unwrap_or("")
        .split('&')
        .filter(|p| {
            let name = p.split('=').next().unwrap_or("").to_lowercase();
            !p.is_empty() && !name.starts_with("utm_") && name != "fbclid" && name != "gclid"
        })
        .collect();
    if kept.is_empty() {
        base
    } else {
        format!("{base}?{}", kept.join("&"))
    }
}

/// Read a page: its metadata and its main text as Markdown. The text comes from the element the
/// paragraph scoring picks; when that gives under 200 characters, from `<main>` / `<article>`,
/// else from the whole body (04 §15.29).
pub(crate) fn extract(html: &str) -> Page {
    let root = tree(html);
    let mut metas = Vec::new();
    root.find_all(&|e| e.name == "meta", &mut metas);
    let mut links = Vec::new();
    root.find_all(&|e| e.name == "link", &mut links);
    let site_name = meta_content(&metas, &["og:site_name"]).map(str::to_string);
    let mut title = meta_content(&metas, &["og:title"])
        .map(str::to_string)
        .or_else(|| root.first("title").map(El::text).filter(|t| !t.is_empty()));
    if let (Some(t), Some(site)) = (&title, &site_name) {
        for sep in [" - ", " | ", " \u{2013} ", " \u{2014} ", " \u{B7} "] {
            if let Some(short) = t.strip_suffix(&format!("{sep}{site}")) {
                title = Some(short.trim().to_string());
                break;
            }
        }
    }
    let canonical = links
        .iter()
        .find(|l| {
            l.attr("rel").is_some_and(|r| {
                r.split_whitespace()
                    .any(|x| x.eq_ignore_ascii_case("canonical"))
            })
        })
        .and_then(|l| l.attr("href"))
        .or_else(|| meta_content(&metas, &["og:url"]))
        .map(str::to_string)
        .or_else(|| saved_from(html))
        .filter(|u| u.starts_with("http://") || u.starts_with("https://"));
    let published_at = meta_content(&metas, &["article:published_time", "datePublished"])
        .map(str::to_string)
        .or_else(|| json_ld(&root, "datePublished"));
    let byline = meta_content(&metas, &["author", "article:author"])
        .filter(|a| !a.starts_with("http"))
        .map(str::to_string)
        .or_else(|| json_ld(&root, "author"));
    let lang = root
        .first("html")
        .and_then(|h| h.attr("lang"))
        .map(str::to_string);

    let body = root.first("body").unwrap_or(&root);
    let clean = pruned(body, false);
    let to_md = |e: &El| {
        let mut parts = Vec::new();
        render(e, &mut parts);
        parts.join("\n\n")
    };
    let visible = |md: &str| md.chars().filter(|c| !c.is_whitespace()).count();
    let mut method = "readability";
    let mut markdown = best_container(&clean).map(to_md).unwrap_or_default();
    if visible(&markdown) < 200 {
        for name in ["main", "article"] {
            if let Some(e) = clean.first(name) {
                let md = to_md(e);
                if visible(&md) > visible(&markdown) {
                    markdown = md;
                    method = if name == "main" { "main" } else { "article" };
                }
            }
        }
    }
    if visible(&markdown) < 200 {
        let md = to_md(&clean);
        if visible(&md) > visible(&markdown) {
            markdown = md;
            method = "body";
        }
    }
    if title.is_none() {
        title = clean.first("h1").map(El::text).filter(|t| !t.is_empty());
    }
    let lower = markdown.to_lowercase();
    let paywall = visible(&markdown) < 200
        && ["subscribe", "sign in", "log in", "anmelden"]
            .iter()
            .any(|w| lower.contains(w));
    Page {
        title,
        byline,
        site_name,
        canonical,
        published_at,
        lang,
        markdown,
        paywall,
        method,
    }
}

/// Write an element's children as HTML, leaving out what can run or load.
fn emit(e: &El, out: &mut String) {
    for k in &e.kids {
        match k {
            Node::Text(t) => out.push_str(&escape(t)),
            Node::El(c) => {
                if matches!(
                    c.name.as_str(),
                    "script" | "style" | "iframe" | "object" | "embed" | "noscript"
                ) {
                    continue;
                }
                out.push('<');
                out.push_str(&c.name);
                for (n, v) in &c.attrs {
                    if n.starts_with("on") || v.trim_start().starts_with("javascript:") {
                        continue;
                    }
                    let _ = write!(out, " {n}=\"{}\"", escape(v).replace('"', "&quot;"));
                }
                out.push('>');
                if !VOID.contains(&c.name.as_str()) {
                    emit(c, out);
                    let _ = write!(out, "</{}>", c.name);
                }
            }
        }
    }
}
fn escape(t: &str) -> String {
    t.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The page without scripts, styles, frames and event handlers: the snapshot that is kept as an
/// attachment for a later re-extraction (04 §15.29). No remote content can load from it by script.
#[must_use]
pub fn snapshot(html: &str) -> String {
    let mut out = String::from("<!doctype html>\n");
    emit(&tree(html), &mut out);
    out
}

// ---------------------------------------------------------------------------------------------
// The `web` kind
// ---------------------------------------------------------------------------------------------

/// Recognise a saved web page: HTML that names the address it came from (canonical link, `og:url`
/// or the browser's "saved from url" note). HTML without an address is a local document (`text`).
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    if !text::looks_textual(&s.head) {
        return None;
    }
    let (head, _) = text::decode(&s.head);
    let lower = head.to_lowercase();
    if !(lower.contains("<html") || lower.contains("<!doctype html")) {
        return None;
    }
    let page = extract(&head);
    if page.canonical.is_some() {
        Some(0.9)
    } else if lower.contains("property=\"og:") || lower.contains("article:published_time") {
        Some(0.7)
    } else {
        Some(0.4)
    }
}

/// Parse a saved page with the defaults; the claimed time is the file's modification time.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    parse_with(path, &FileOptions::default())
}

/// Parse a saved page. `opts.fetched_at_ms` is the moment the page was fetched; without it the
/// saved file's modification time stands in (the person saved the page then).
pub fn parse_with(path: &Path, opts: &FileOptions<'_>) -> Result<Vec<Parsed>> {
    let (raw, cut) = text::read_capped(path, MAX_PAGE)?;
    let (html, encoding) = text::decode(&raw);
    let start: String = html.chars().take(4096).collect::<String>().to_lowercase();
    let is_page = ["<html", "<!doctype html", "<head", "<body"]
        .iter()
        .any(|mark| start.contains(mark));
    if !text::looks_textual(&raw[..raw.len().min(64 * 1024)]) || !is_page {
        return Err(text::not_a("a web page"));
    }
    let claimed = match opts.fetched_at_ms {
        Some(ms) => Some(Claimed::file(ms, "fetched_at")),
        None => text::file_times(path).1.map(|m| Claimed::file(m, "mtime")),
    };
    let mut parsed = parse_html(&html, None, claimed.as_ref(), opts.whose);
    if parsed.conv.external_id.is_empty() {
        parsed.conv.external_id = text::doc_id(&opts.identity_path(path));
    }
    parsed.conv.meta["path"] = json!(text::absolute(path).to_string_lossy());
    if encoding != "utf-8" {
        parsed.conv.meta["encoding"] = json!(encoding);
    }
    if cut {
        text::warn(&mut parsed.conv.meta, "W_FILE_TOO_LARGE");
    }
    rekey(&mut parsed);
    Ok(text::versioned(vec![parsed], PARSER_VERSION))
}

/// Message ids carry the page identity: `<page id>#<section key>`, plus `sha8(text)` (04 §6.1).
fn rekey(p: &mut Parsed) {
    for m in &mut p.messages {
        let key = m.meta["section_key"].as_str().unwrap_or("_").to_string();
        m.external_id = format!("{}#{key}", p.conv.external_id);
    }
}

/// Turn the HTML of a page into a conversation. `url` is the address it was loaded from (used
/// when the page names no canonical one), `claimed` the fetch time. The words are someone
/// else's: `other` / `quoted`, unless the hub said otherwise.
pub(crate) fn parse_html(
    html: &str,
    url: Option<&str>,
    claimed: Option<&Claimed>,
    whose: Option<Whose>,
) -> Parsed {
    let page = extract(html);
    let address = page
        .canonical
        .as_deref()
        .or(url)
        .map(normalize_url)
        .unwrap_or_default();
    let snap = snapshot(html);
    let mut meta = json!({
        "url": url.map(normalize_url).or_else(|| page.canonical.as_deref().map(normalize_url)),
        "site_name": page.site_name,
        "author": page.byline,
        "published_at": page.published_at,
        "lang": page.lang,
        "extraction": page.method,
        "content_sha256": text::sha_hex(html.as_bytes()),
        "attachments": [{
            "name": "snapshot.html",
            "mime": "text/html",
            "role": "html_snapshot",
            "sha256": text::sha_hex(snap.as_bytes()),
            "bytes": snap.len(),
            "stored": false,
        }],
    });
    if let Some(c) = claimed {
        meta["claimed_from"] = json!(c.from);
        meta["fetched_at_ms"] = json!(c.ms);
    }
    if page.paywall {
        text::warn(&mut meta, "W_PAYWALL");
    }
    let whose_v = whose.unwrap_or(Whose::Others);
    text::note_whose(
        &mut meta,
        whose_v,
        if whose.is_some() { "hub" } else { "default" },
    );
    let blocks = super::markdown::blocks(&page.markdown);
    let messages: Vec<NormMessage> = text::sections(&blocks, "\n")
        .iter()
        .map(|s| {
            let (speaker, author) = text::voice(whose_v, &s.text);
            let mut m = s.meta();
            m["url"] = meta["url"].clone();
            NormMessage {
                external_id: format!("{address}#{}", s.key),
                part: s.part,
                speaker: speaker.into(),
                author: author.into(),
                display_name: page.byline.clone().or_else(|| page.site_name.clone()),
                claimed_at_ms: claimed.map(|c| c.ms),
                text: s.text.clone(),
                meta: m,
                is_file: true,
                dedupe_extra: Some(text::sha8(&s.text)),
                ..NormMessage::default()
            }
        })
        .collect();
    if messages.is_empty() {
        meta["error"] = json!({"code": "E_FORMAT_EMPTY", "kind": "permanent"});
    }
    Parsed {
        conv: NormConversation {
            external_id: address,
            title: page.title,
            meta,
            ..NormConversation::default()
        },
        messages,
    }
}

// ---------------------------------------------------------------------------------------------
// The way out: fetching a page (never called by tests)
// ---------------------------------------------------------------------------------------------

/// True for addresses that are not on the public internet (04 §15.29): loopback, private ranges,
/// link-local, unique-local, unspecified.
#[must_use]
pub fn is_private_address(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
        }
        std::net::IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_private_address(std::net::IpAddr::V4(v4));
            }
            let first = v6.segments()[0];
            v6.is_loopback()
                || v6.is_unspecified()
                || first & 0xFE00 == 0xFC00
                || first & 0xFFC0 == 0xFE80
        }
    }
}

/// A fetched page.
#[derive(Debug, Clone)]
pub struct Fetched {
    /// The address after redirects.
    pub url: String,
    /// The body, at most [`MAX_PAGE`] bytes.
    pub body: Vec<u8>,
    /// When it was fetched (ms).
    pub fetched_at_ms: i64,
}

/// Load a page the person asked for (04 §15.29): `http(s)` only, 20 s timeout, at most 10 MiB and
/// 5 redirects, no cookies, no JavaScript. Private and local targets are refused unless the
/// person typed the address themselves (`user_entered`); the check runs on every connection, so a
/// redirect cannot lead inside. This is a "way out": the address goes to the server. It must only
/// run for a source the person switched on.
pub fn fetch(url: &str, user_entered: bool, clock: &dyn crate::clock::Clock) -> Result<Fetched> {
    use std::io::Read as _;
    use std::net::ToSocketAddrs as _;
    let lower = url.trim().to_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(Error::Invalid(
            "only http and https pages can be fetched".into(),
        ));
    }
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(20))
        .redirects(5)
        .user_agent(&format!("CORTEX/{} (+local)", crate::VERSION))
        .resolver(
            move |netloc: &str| -> std::io::Result<Vec<std::net::SocketAddr>> {
                let addrs: Vec<std::net::SocketAddr> = netloc.to_socket_addrs()?.collect();
                if !user_entered && addrs.iter().any(|a| is_private_address(a.ip())) {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::PermissionDenied,
                        "private or local address",
                    ));
                }
                Ok(addrs)
            },
        )
        .build();
    let resp = agent
        .get(url.trim())
        .call()
        .map_err(|e| Error::Invalid(format!("fetch failed: {e}")))?;
    let content_type = resp.content_type().to_lowercase();
    if !(content_type.contains("html") || content_type.contains("text/plain")) {
        return Err(Error::Invalid(format!(
            "W_CONTENT_TYPE: not a page ({content_type})"
        )));
    }
    let final_url = resp.get_url().to_string();
    let mut body = Vec::new();
    resp.into_reader()
        .take(MAX_PAGE + 1)
        .read_to_end(&mut body)?;
    if body.len() as u64 > MAX_PAGE {
        return Err(Error::Invalid("the page is larger than 10 MiB".into()));
    }
    Ok(Fetched {
        url: final_url,
        body,
        fetched_at_ms: clock.now_ms(),
    })
}

/// A fetched page as a conversation; the claimed time is the fetch time (04 §15.29: the person
/// captured the page now).
#[must_use]
pub fn parse_fetched(page: &Fetched) -> Parsed {
    let (html, _) = text::decode(&page.body);
    let claimed = Claimed::file(page.fetched_at_ms, "fetched_at");
    let mut parsed = parse_html(&html, Some(&page.url), Some(&claimed), None);
    rekey(&mut parsed);
    parsed.conv.meta["pv"] = json!(PARSER_VERSION);
    parsed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_pieces() {
        let t = tokens(
            "<a href=\"x?a=1&amp;b=2\" data-x='1'>T &amp; U</a><!-- c --><br/><w:t xml:space=\"preserve\"> a </w:t>",
            false,
        );
        assert_eq!(
            t[0],
            Tok::Open {
                name: "a".into(),
                attrs: vec![
                    ("href".into(), "x?a=1&b=2".into()),
                    ("data-x".into(), "1".into())
                ],
                empty: false
            }
        );
        assert_eq!(t[1], Tok::Text("T & U".into()));
        assert_eq!(t[2], Tok::Close("a".into()));
        assert!(matches!(&t[3], Tok::Open { name, empty: true, .. } if name == "br"));
        assert_eq!(t[5], Tok::Text(" a ".into()));
    }

    #[test]
    fn script_content_is_not_markup() {
        let t = tokens("<SCRIPT>if (a<b) { x(\"</p>\") }</SCRIPT><p>ok", true);
        assert_eq!(t.len(), 5);
        assert!(matches!(&t[1], Tok::Text(s) if s.contains("a<b")));
        assert_eq!(t[4], Tok::Text("ok".into()));
    }

    #[test]
    fn entities() {
        assert_eq!(
            unescape("a &amp; b &#8211; c &#x41; &nope; &uuml;"),
            "a & b \u{2013} c A &nope; ü"
        );
        assert_eq!(unescape("AT&T"), "AT&T");
    }

    #[test]
    fn urls_lose_their_trackers() {
        assert_eq!(
            normalize_url("HTTPS://Example.invalid/a/B?utm_source=x&id=7&fbclid=1#top"),
            "https://example.invalid/a/B?id=7"
        );
        assert_eq!(
            normalize_url("https://example.invalid/a?utm_medium=e"),
            "https://example.invalid/a"
        );
    }

    #[test]
    fn lists_quotes_links_and_tables_become_markdown() {
        let p = extract(
            "<html><body><article><h2>Plan</h2><p>See <a href=\"https://example.invalid/x\">the <b>spec</b></a>, \
             which is long enough to count as a real paragraph of the page.</p>\
             <ul><li>one<li>two</ul><blockquote><p>quoted words that someone else wrote down, long enough.</p></blockquote>\
             <table><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td></tr></table>\
             <p>A second paragraph, also long enough to count, so that the article wins the vote clearly.</p>\
             <pre><code>let a = 1;\n  let b = 2;</code></pre></article></body></html>",
        );
        assert!(
            p.markdown
                .starts_with("## Plan\n\nSee [the **spec**](https://example.invalid/x), which"),
            "{}",
            p.markdown
        );
        assert!(p.markdown.contains("- one\n- two"));
        assert!(p.markdown.contains("> quoted words"));
        assert!(p.markdown.contains("| A | B |\n| --- | --- |\n| 1 | 2 |"));
        assert!(p.markdown.contains("```\nlet a = 1;\n  let b = 2;\n```"));
    }

    #[test]
    fn metadata_from_json_ld_og_and_the_saved_from_note() {
        let p = extract(
            "<!-- saved from url=(0042)https://example.invalid/notes/tide?gclid=9 -->\n<html><head>\
             <script type=\"application/ld+json\">{\"@graph\":[{\"@type\":\"Article\",\
             \"datePublished\":\"2026-02-20T08:00:00+01:00\",\"author\":{\"name\":\"Ines Varga\"}}]}</script>\
             <meta property=\"og:title\" content=\"Tide notes\"></head><body><div id=\"cookie-banner\"><p>We use \
             cookies, lots of them, to remember who you are and what you read here.</p></div>\
             <div class=\"post\"><p>The tide table is read from left to right, one row for every hour of the day.</p>\
             <p>High water is printed bold, and low water is printed grey, so that the crew sees it at once.</p>\
             <p>Nothing else on the page moves, which is the whole point of a table that people read in the rain.</p>\
             </div></body></html>",
        );
        assert_eq!(p.title.as_deref(), Some("Tide notes"));
        assert_eq!(p.published_at.as_deref(), Some("2026-02-20T08:00:00+01:00"));
        assert_eq!(p.byline.as_deref(), Some("Ines Varga"));
        assert_eq!(
            p.canonical.as_deref().map(normalize_url).as_deref(),
            Some("https://example.invalid/notes/tide")
        );
        assert_eq!(p.method, "readability");
        assert!(p.markdown.starts_with("The tide table") && !p.markdown.contains("cookies"));
    }

    #[test]
    fn a_login_wall_is_reported() {
        let p = extract(
            "<html><body><main><p>Please sign in or subscribe to read on.</p></main></body></html>",
        );
        assert!(p.paywall);
        assert_eq!(p.markdown, "Please sign in or subscribe to read on.");
    }

    #[test]
    fn snapshot_has_no_scripts() {
        let s = snapshot("<html><body onload=\"x()\"><script>evil()</script><p>Hi <a href=\"javascript:x()\">l</a></p><iframe src=x></iframe></body></html>");
        assert!(
            !s.contains("evil")
                && !s.contains("onload")
                && !s.contains("javascript")
                && !s.contains("iframe")
        );
        assert!(s.contains("<p>Hi <a>l</a></p>"));
    }

    #[test]
    fn local_addresses_are_private() {
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "192.168.0.9",
            "169.254.1.1",
            "172.16.0.1",
            "::1",
            "fd00::1",
            "fe80::1",
            "::ffff:10.0.0.1",
        ] {
            assert!(ip.parse().is_ok_and(is_private_address), "{ip}");
        }
        for ip in ["93.184.216.34", "2606:2800:220:1::1"] {
            assert!(ip.parse().is_ok_and(|a| !is_private_address(a)), "{ip}");
        }
    }
}
