//! Markdown folders (04 §15.10): one conversation per note, one record per section (04 §2.1).
//! Frontmatter, wiki links, tags, block ids, tasks and daily notes are read without changing a
//! word of the note. An Obsidian vault is the same engine under the kind `obsidian`.

use super::text::{self, Block, Claimed, FileOptions, Whose};
use super::{NormConversation, NormMessage, Parsed, Sniff};
use crate::error::Result;
use serde_json::{json, Map, Value};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// `sources.kind` (04 §15.0).
pub const KIND: &str = "markdown";
/// Dedupe family of the kind (`source_kinds.family`).
pub const FAMILY: &str = "notes";
/// Goes to `records.meta.pv`.
pub const PARSER_VERSION: u32 = 1;

const IGNORED_DIRS: &[&str] = &[".obsidian", ".trash", ".git", "node_modules"];

fn is_md(name: &str) -> bool {
    has_ext(name, &["md", "markdown"])
}

fn has_ext(name: &str, exts: &[&str]) -> bool {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| exts.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Number of Markdown files in a folder listing, and whether it is an Obsidian vault.
pub(crate) fn folder_census(s: &Sniff) -> (usize, bool) {
    let vault = s
        .dir_entries
        .iter()
        .any(|e| e == ".obsidian" || e.starts_with(".obsidian/"));
    let notes = s
        .dir_entries
        .iter()
        .filter(|e| is_md(e) && !e.starts_with('.'))
        .count();
    (notes, vault)
}

/// Recognise a Markdown folder (five or more `.md` files, no `.obsidian/`, 04 §15.10) or a single
/// note whose content is readable text. A vault belongs to `obsidian`; a folder with fewer notes
/// is not claimed (the person can still choose it).
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    if !s.dir_entries.is_empty() {
        // an export of a note tool that is Markdown inside is claimed by its own importer
        let tool = [
            super::logseq::sniff,
            super::capacities::sniff,
            super::heptabase::sniff,
            super::notion::sniff,
        ]
        .iter()
        .any(|f| f(s).is_some());
        return match folder_census(s) {
            (n, false) if n >= 5 && tool => Some(0.6),
            (n, false) if n >= 5 => Some(0.9),
            _ => None,
        };
    }
    if !is_md(&s.name) || !text::looks_textual(&s.head) {
        return None;
    }
    let (head, _) = text::decode(&s.head);
    let marks = head.starts_with("---\n")
        || head.lines().any(|l| {
            l.starts_with("# ") || l.starts_with("## ") || l.starts_with("- ") || l.contains("[[")
        });
    Some(if marks { 0.8 } else { 0.6 })
}

/// Parse a folder of notes, or one note, with the defaults.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    parse_with(path, &FileOptions::default())
}

/// Parse with the hub's choices. The default answer to "Whose words are these?" is `Mine`.
pub fn parse_with(path: &Path, opts: &FileOptions<'_>) -> Result<Vec<Parsed>> {
    parse_tree(path, opts).map(|p| text::versioned(p, PARSER_VERSION))
}

// ---------------------------------------------------------------------------------------------
// Blocks: headings outside code open sections
// ---------------------------------------------------------------------------------------------

fn fence(line: &str) -> Option<&'static str> {
    let t = line.trim_start();
    if t.starts_with("```") {
        Some("```")
    } else if t.starts_with("~~~") {
        Some("~~~")
    } else {
        None
    }
}

/// Split Markdown into blocks at headings of level 1–3 that stand outside fenced code. The text
/// of the blocks, joined with `\n`, is the input again.
pub(crate) fn blocks(body: &str) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let mut cur = Block::default();
    let mut lines: Vec<&str> = Vec::new();
    let mut open: Option<&'static str> = None;
    let close = |cur: &mut Block, lines: &mut Vec<&str>, out: &mut Vec<Block>| {
        cur.text = lines.join("\n");
        lines.clear();
        out.push(std::mem::take(cur));
    };
    for line in body.lines() {
        match (open, fence(line)) {
            (None, Some(f)) => open = Some(f),
            (Some(o), Some(f)) if o == f => open = None,
            _ => {}
        }
        let level = line.chars().take_while(|c| *c == '#').count();
        if open.is_none() && (1..=3).contains(&level) && line[level..].starts_with(' ') {
            if !lines.is_empty() {
                close(&mut cur, &mut lines, &mut out);
            }
            cur.level = u8::try_from(level).unwrap_or(3);
            cur.title = line[level..]
                .trim()
                .trim_end_matches('#')
                .trim()
                .to_string();
        }
        lines.push(line);
    }
    close(&mut cur, &mut lines, &mut out);
    out
}

/// The text with code blanked out (fenced blocks and inline code), same length and line breaks,
/// so that links and tags inside code are not found (04 §15.10).
fn without_code(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut open: Option<&'static str> = None;
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let f = fence(line);
        let inside = open.is_some();
        match (open, f) {
            (None, Some(f)) => open = Some(f),
            (Some(o), Some(f)) if o == f => open = None,
            _ => {}
        }
        if inside || f.is_some() {
            out.extend(line.chars().map(|_| ' '));
            continue;
        }
        let mut in_code = false;
        for c in line.chars() {
            if c == '`' {
                in_code = !in_code;
                out.push(' ');
            } else {
                out.push(if in_code { ' ' } else { c });
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Frontmatter
// ---------------------------------------------------------------------------------------------

fn scalar(raw: &str) -> std::result::Result<Value, ()> {
    let s = raw.trim();
    for q in ['"', '\''] {
        if let Some(rest) = s.strip_prefix(q) {
            return rest
                .strip_suffix(q)
                .filter(|inner| !inner.contains(q) || q == '\'')
                .map(|inner| json!(inner))
                .ok_or(());
        }
    }
    let s = s.split(" #").next().unwrap_or(s).trim();
    Ok(match s {
        "" | "~" | "null" => Value::Null,
        "true" => json!(true),
        "false" => json!(false),
        _ => s.parse::<i64>().map_or_else(|_| json!(s), |n| json!(n)),
    })
}

fn inline_list(raw: &str) -> std::result::Result<Value, ()> {
    let inner = raw
        .trim()
        .strip_prefix('[')
        .and_then(|r| r.strip_suffix(']'))
        .ok_or(())?;
    if inner.contains('[') || inner.contains(']') {
        return Err(());
    }
    inner
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(scalar)
        .collect::<std::result::Result<Vec<_>, ()>>()
        .map(Value::Array)
}

/// The narrow YAML that note frontmatter uses: `key: value`, quoted strings, inline lists
/// `[a, b]`, block lists (`- item`), and one level of nested keys. Anything else is an error, and
/// the caller then keeps the frontmatter as text (`W_FRONTMATTER`) instead of guessing.
pub(crate) fn frontmatter(yaml: &str) -> std::result::Result<Map<String, Value>, ()> {
    let mut map = Map::new();
    let mut key: Option<String> = None;
    for line in yaml.lines() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let indented = line.starts_with([' ', '\t']);
        let t = line.trim();
        if let Some(item) = t.strip_prefix("- ").or_else(|| (t == "-").then_some("")) {
            let k = key.as_ref().ok_or(())?;
            let slot = map.entry(k.clone()).or_insert(Value::Null);
            if slot.is_null() {
                *slot = json!([]);
            }
            slot.as_array_mut().ok_or(())?.push(scalar(item)?);
            continue;
        }
        let (k, v) = t.split_once(':').ok_or(())?;
        let (k, v) = (k.trim().trim_matches(['"', '\'']), v.trim());
        if k.is_empty() || !(v.is_empty() || line.contains(": ")) {
            return Err(());
        }
        let value = if v.starts_with('[') {
            inline_list(v)?
        } else if v.starts_with('{') || v.starts_with('|') || v.starts_with('>') {
            return Err(());
        } else {
            scalar(v)?
        };
        if indented {
            let parent = key.as_ref().ok_or(())?;
            let slot = map.entry(parent.clone()).or_insert(Value::Null);
            if slot.is_null() {
                *slot = json!({});
            }
            slot.as_object_mut().ok_or(())?.insert(k.to_string(), value);
        } else {
            key = Some(k.to_string());
            map.insert(k.to_string(), value);
        }
    }
    Ok(map)
}

/// Split a note into its frontmatter block (between `---` lines at the very start) and the body.
fn split_frontmatter(text: &str) -> Option<(&str, &str)> {
    let rest = text.strip_prefix("---\n")?;
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        if matches!(line.trim_end(), "---" | "...") {
            return Some((&rest[..at], &rest[at + line.len()..]));
        }
        at += line.len();
    }
    None
}

fn string_list(v: Option<&Value>) -> Vec<String> {
    let clean = |s: &str| s.trim().trim_start_matches('#').to_string();
    match v {
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|x| match x {
                Value::String(s) => Some(clean(s)),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            })
            .filter(|s| !s.is_empty())
            .collect(),
        Some(Value::String(s)) => s
            .split([',', ' '])
            .map(clean)
            .filter(|s| !s.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

/// [`split_frontmatter`] for the importers of the note tools (`tools_common`).
pub(crate) fn front_split(text: &str) -> Option<(&str, &str)> {
    split_frontmatter(text)
}

/// [`string_list`] for the importers of the note tools (`tools_common`).
pub(crate) fn tag_list(v: Option<&Value>) -> Vec<String> {
    string_list(v)
}

// ---------------------------------------------------------------------------------------------
// Daily notes
// ---------------------------------------------------------------------------------------------

const MONTHS: &[(&str, i8)] = &[
    ("jan", 1),
    ("feb", 2),
    ("mar", 3),
    ("mär", 3),
    ("apr", 4),
    ("may", 5),
    ("mai", 5),
    ("jun", 6),
    ("jul", 7),
    ("aug", 8),
    ("sep", 9),
    ("oct", 10),
    ("okt", 10),
    ("nov", 11),
    ("dec", 12),
    ("dez", 12),
];

/// The daily-note setting of a vault: folder and date format as a pattern.
#[derive(Debug, Clone)]
struct Daily {
    folder: String,
    pattern: regex::Regex,
    with_path: bool,
}

/// Translate a Moment.js date format (`YYYY-MM-DD`, `DD.MM.YYYY`, `YYYY/MM/[day] D`) into a
/// pattern with the groups `y`, `m`, `d`, `mon`.
fn moment_pattern(format: &str) -> Option<regex::Regex> {
    const TOKENS: &[(&str, &str, &str)] = &[
        ("YYYY", "y", r"\d{4}"),
        ("YY", "y", r"\d{2}"),
        ("MMMM", "mon", r"\p{L}+"),
        ("MMM", "mon", r"\p{L}+\.?"),
        ("MM", "m", r"\d{2}"),
        ("M", "m", r"\d{1,2}"),
        ("DD", "d", r"\d{2}"),
        ("Do", "d", r"\d{1,2}(?:st|nd|rd|th|\.)"),
        ("D", "d", r"\d{1,2}"),
        ("dddd", "", r"\p{L}+"),
        ("ddd", "", r"\p{L}+\.?"),
        ("dd", "", r"\p{L}+\.?"),
    ];
    let mut out = String::from("^");
    let mut used: Vec<&str> = Vec::new();
    let mut rest = format;
    'outer: while let Some(c) = rest.chars().next() {
        if let Some(lit) = rest.strip_prefix('[') {
            let end = lit.find(']')?;
            out.push_str(&regex::escape(&lit[..end]));
            rest = &lit[end + 1..];
            continue;
        }
        for (tok, group, pat) in TOKENS {
            if let Some(after) = rest.strip_prefix(tok) {
                if group.is_empty() || used.contains(group) {
                    let _ = write!(out, "(?:{pat})");
                } else if *group == "d" && tok.starts_with("Do") {
                    out.push_str(r"(?P<d>\d{1,2})(?:st|nd|rd|th|\.)");
                    used.push(group);
                } else {
                    let _ = write!(out, "(?P<{group}>{pat})");
                    used.push(group);
                }
                rest = after;
                continue 'outer;
            }
        }
        out.push_str(&regex::escape(&c.to_string()));
        rest = &rest[c.len_utf8()..];
    }
    out.push('$');
    (used.contains(&"y") && used.contains(&"d")).then(|| regex::Regex::new(&out).ok())?
}

impl Daily {
    fn new(folder: &str, format: &str) -> Option<Daily> {
        let format = if format.trim().is_empty() {
            "YYYY-MM-DD"
        } else {
            format.trim()
        };
        Some(Daily {
            folder: folder.trim().trim_matches('/').to_string(),
            pattern: moment_pattern(format)?,
            with_path: format.contains('/'),
        })
    }

    /// The day a note stands for, when its name fits the format.
    fn date(&self, rel: &str) -> Option<(i16, i8, i8)> {
        let no_ext = rel.rsplit_once('.').map_or(rel, |(a, _)| a);
        let name = if self.with_path {
            no_ext
                .strip_prefix(&format!("{}/", self.folder))
                .unwrap_or(no_ext)
        } else {
            no_ext.rsplit('/').next().unwrap_or(no_ext)
        };
        let c = self.pattern.captures(name)?;
        let mut y: i16 = c.name("y")?.as_str().parse().ok()?;
        if y < 100 {
            y += 2000;
        }
        let m: i8 = match (c.name("m"), c.name("mon")) {
            (Some(m), _) => m.as_str().parse().ok()?,
            (None, Some(mon)) => {
                let low = mon.as_str().to_lowercase();
                MONTHS.iter().find(|(p, _)| low.starts_with(p))?.1
            }
            (None, None) => return None,
        };
        let d: i8 = c.name("d")?.as_str().parse().ok()?;
        jiff::civil::Date::new(y, m, d).ok()?;
        Some((y, m, d))
    }
}

// ---------------------------------------------------------------------------------------------
// The vault
// ---------------------------------------------------------------------------------------------

/// What a walk over the folder found.
#[derive(Debug, Default)]
struct Tree {
    root: PathBuf,
    id: String,
    /// Notes to import, relative paths with `/`.
    notes: Vec<String>,
    canvases: Vec<String>,
    /// Every file that a link may point to.
    files: Vec<String>,
    daily: Option<Daily>,
    ignored: u64,
}

fn read_json(path: &Path) -> Option<Value> {
    let (raw, _) = text::read_capped(path, 1024 * 1024).ok()?;
    serde_json::from_slice(&raw).ok()
}

/// One of Obsidian's "Excluded files" filters: a path prefix, or a pattern between slashes.
fn excluded(rel: &str, filters: &[String]) -> bool {
    filters.iter().any(|f| {
        if let Some(pat) = f.strip_prefix('/').and_then(|p| p.strip_suffix('/')) {
            regex::Regex::new(pat).is_ok_and(|re| re.is_match(rel))
        } else {
            let f = f.trim_start_matches('/');
            !f.is_empty() && (rel.starts_with(f) || format!("{rel}/").starts_with(f))
        }
    })
}

fn walk(root: &Path) -> Tree {
    let mut tree = Tree {
        root: root.to_path_buf(),
        id: text::doc_id(root)[..16].to_string(),
        ..Tree::default()
    };
    let cfg = root.join(".obsidian");
    let filters: Vec<String> = read_json(&cfg.join("app.json"))
        .as_ref()
        .and_then(|v| v.get("userIgnoreFilters"))
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let periodic = read_json(&cfg.join("plugins/periodic-notes/data.json"));
    let daily_cfg = read_json(&cfg.join("daily-notes.json")).or_else(|| {
        periodic
            .as_ref()
            .and_then(|v| v.get("daily"))
            .filter(|d| d.get("enabled").and_then(Value::as_bool) != Some(false))
            .cloned()
    });
    let field = |k: &str| {
        daily_cfg
            .as_ref()
            .and_then(|v| v.get(k))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    tree.daily =
        Daily::new(&field("folder"), &field("format")).or_else(|| Daily::new("", "YYYY-MM-DD"));
    let mut stack = vec![(root.to_path_buf(), String::new(), 0_u8)];
    while let Some((dir, prefix, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            let name = e.file_name().to_string_lossy().into_owned();
            let rel = format!("{prefix}{name}");
            if ft.is_symlink() {
                continue; // never followed: loops (04 §15.10)
            }
            if ft.is_dir() {
                let own_notes = depth == 0 && name == "CORTEX";
                if IGNORED_DIRS.contains(&name.as_str()) || own_notes || excluded(&rel, &filters) {
                    tree.ignored += 1;
                } else if depth < 32 {
                    stack.push((e.path(), format!("{rel}/"), depth + 1));
                }
                continue;
            }
            if excluded(&rel, &filters) {
                tree.ignored += 1;
                continue;
            }
            if is_md(&name) {
                tree.notes.push(rel.clone());
            } else if has_ext(&name, &["canvas"]) {
                tree.canvases.push(rel.clone());
            }
            tree.files.push(rel);
        }
    }
    tree.files.sort();
    let root = tree.root.clone();
    tree.notes
        .sort_by_key(|rel| (text::file_times(&root.join(rel)).1, rel.clone()));
    tree.canvases.sort();
    tree
}

impl Tree {
    /// Resolve a link target the way Obsidian does: exact path, then a unique file name, then the
    /// shortest path among several (04 §15.10).
    fn resolve(&self, target: &str) -> Option<&str> {
        let t = target.trim().trim_start_matches('/');
        if t.is_empty() {
            return None;
        }
        let low = t.to_lowercase();
        let candidates = [low.clone(), format!("{low}.md")];
        if let Some(hit) = self
            .files
            .iter()
            .find(|f| candidates.contains(&f.to_lowercase()))
        {
            return Some(hit);
        }
        self.files
            .iter()
            .filter(|f| {
                let name = f.rsplit('/').next().unwrap_or(f).to_lowercase();
                let fl = f.to_lowercase();
                candidates.contains(&name)
                    || candidates.iter().any(|c| fl.ends_with(&format!("/{c}")))
            })
            .min_by_key(|f| (f.matches('/').count(), f.len()))
            .map(String::as_str)
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%')
            .then(|| b.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        if let Some(byte) = hex {
            out.push(byte);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// What one section says beyond its words: links, tags, block ids, tasks.
#[allow(
    clippy::too_many_lines,
    reason = "five kinds of marks, each with its pattern"
)]
fn section_facts(
    tree: &Tree,
    opts: &FileOptions<'_>,
    section: &str,
    front_tags: &[String],
) -> Value {
    static WIKI: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(!?)\[\[([^\]|#^]+)(#\^?[^\]|]+)?(\|[^\]]+)?\]\]").ok()
    });
    static MDLINK: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"\[([^\]]*)\]\(<?([^)\s>]+\.(?i:md|markdown))(#[^)\s>]*)?>?\)").ok()
    });
    static TAG: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?m)(?:^|[\s(])#([\p{L}\p{N}_\-/]*[\p{L}_\-/][\p{L}\p{N}_\-/]*)").ok()
    });
    static ADDRESS: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"\]\([^)\n]*\)|[A-Za-z][A-Za-z0-9+.\-]*://\S+").ok()
    });
    static BLOCK: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?m)(?:^|\s)\^([A-Za-z0-9-]+)[ \t]*$").ok()
    });
    static TASK: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?m)^[ \t]*[-*+][ \t]+\[([ xX])\][ \t]+(.*)$").ok()
    });
    let plain = without_code(section);
    let mut links = Vec::new();
    let mut unresolved: Vec<String> = Vec::new();
    let mut add = |target: &str, anchor: Option<&str>, display: Option<&str>, embed: bool| {
        let hit = tree.resolve(target);
        let (heading, block) = match anchor {
            Some(a) if a.starts_with('^') => (None, Some(&a[1..])),
            Some(a) => (Some(a), None),
            None => (None, None),
        };
        if hit.is_none() && !unresolved.iter().any(|u| u == target) {
            unresolved.push(target.to_string());
        }
        links.push(json!({
            "target": target,
            "heading": heading,
            "block": block,
            "display": display,
            "embed": embed,
            "rel": "mentions",
            "to_path": hit,
            "to": hit
                .filter(|h| is_md(h))
                .map(|h| text::doc_id(&opts.identity_path(&tree.root.join(h)))),
        }));
    };
    if let Some(re) = WIKI.as_ref() {
        for c in re.captures_iter(&plain) {
            add(
                c.get(2).map_or("", |m| m.as_str()).trim(),
                c.get(3).map(|m| m.as_str()[1..].trim()),
                c.get(4).map(|m| m.as_str()[1..].trim()),
                c.get(1).is_some_and(|m| !m.as_str().is_empty()),
            );
        }
    }
    if let Some(re) = MDLINK.as_ref() {
        for c in re.captures_iter(&plain) {
            let target = percent_decode(c.get(2).map_or("", |m| m.as_str()));
            if target.contains("://") {
                continue;
            }
            add(
                &target,
                c.get(3).map(|m| &m.as_str()[1..]),
                c.get(1).map(|m| m.as_str()).filter(|d| !d.is_empty()),
                false,
            );
        }
    }
    // link targets and addresses are blanked first: `[up](#top)` and `https://x/#a` are not tags
    let no_addresses = ADDRESS.as_ref().map_or_else(
        || plain.clone(),
        |re| {
            re.replace_all(&plain, |c: &regex::Captures<'_>| {
                " ".repeat(c.get(0).map_or(0, |m| m.as_str().chars().count()))
            })
            .into_owned()
        },
    );
    let mut tags: Vec<String> = front_tags.to_vec();
    if let Some(re) = TAG.as_ref() {
        for c in re.captures_iter(&no_addresses) {
            let t = c.get(1).map_or("", |m| m.as_str()).to_string();
            if !tags.contains(&t) {
                tags.push(t);
            }
        }
    }
    let block_ids: Vec<&str> = BLOCK.as_ref().map_or_else(Vec::new, |re| {
        re.captures_iter(&plain)
            .filter_map(|c| c.get(1).map(|m| m.as_str()))
            .collect()
    });
    let tasks: Vec<Value> = TASK.as_ref().map_or_else(Vec::new, |re| {
        re.captures_iter(&plain)
            .map(|c| {
                let raw = c.get(2).map_or("", |m| m.as_str()).trim();
                let text = BLOCK
                    .as_ref()
                    .map_or(raw.into(), |b| b.replace(raw, ""))
                    .trim()
                    .to_string();
                json!({"text": text, "done": c.get(1).is_some_and(|m| m.as_str() != " ")})
            })
            .collect()
    });
    let mut m = json!({});
    if !links.is_empty() {
        m["links"] = Value::Array(links);
    }
    if !unresolved.is_empty() {
        m["unresolved_links"] = json!(unresolved);
    }
    if !tags.is_empty() {
        m["tags"] = json!(tags);
    }
    if !block_ids.is_empty() {
        m["block_ids"] = json!(block_ids);
    }
    if !tasks.is_empty() {
        m["tasks"] = Value::Array(tasks);
    }
    m
}

fn merge(into: &mut Value, from: Value) {
    if let (Some(a), Value::Object(b)) = (into.as_object_mut(), from) {
        a.extend(b);
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "the fields of a note are read in the order of 04 §15.10"
)]
fn parse_note(
    tree: &Tree,
    rel: &str,
    opts: &FileOptions<'_>,
    kind_is_vault: bool,
) -> Result<Parsed> {
    let path = tree.root.join(rel);
    let (raw, cut) = text::read_capped(&path, text::MAX_FILE)?;
    if !raw.is_empty() && !text::looks_textual(&raw[..raw.len().min(64 * 1024)]) {
        return Err(text::not_a("a text note"));
    }
    let (decoded, encoding) = text::decode(&raw);
    let content = decoded.replace("\r\n", "\n").replace('\r', "\n");
    let zone = opts.zone();
    let mut meta = json!({
        "path": rel,
        "vault_id": tree.id,
        "content_sha256": text::sha_hex(&raw),
    });
    if kind_is_vault {
        meta["vault"] = json!(text::stem(&tree.root));
    }
    if encoding != "utf-8" {
        meta["encoding"] = json!(encoding);
    }
    if cut {
        text::warn(&mut meta, "W_FILE_TOO_LARGE");
    }
    let lower = rel.to_lowercase();
    if lower.contains("(conflicted copy)") || lower.contains(".sync-conflict-") {
        meta["sync_conflict"] = json!(true);
    }

    let mut front = Map::new();
    let mut body = content.as_str();
    if let Some((yaml, rest)) = split_frontmatter(&content) {
        if let Ok(map) = frontmatter(yaml) {
            front = map;
            body = rest;
        } else {
            text::warn(&mut meta, "W_FRONTMATTER"); // the block stays part of the text
        }
    }
    let mut tags = string_list(front.remove("tags").as_ref());
    tags.extend(string_list(front.remove("tag").as_ref()));
    let aliases = string_list(front.remove("aliases").as_ref());
    let title = front
        .remove("title")
        .and_then(|v| v.as_str().map(str::to_string))
        .filter(|t| !t.trim().is_empty());
    let mut claimed: Option<Claimed> = None;
    let mut leftover = Map::new();
    for key in ["created", "date", "creation date"] {
        if let Some(v) = front.remove(key) {
            let raw_date = v.as_str().map_or_else(|| v.to_string(), str::to_string);
            match text::parse_date(&raw_date, &zone, "frontmatter") {
                Some(c) if claimed.is_none() => claimed = Some(c),
                Some(_) => {}
                None => {
                    text::warn(&mut meta, "W_DATE_UNPARSED");
                    leftover.insert(key.to_string(), v);
                }
            }
        }
    }
    if let Some(v) = front.remove("updated").or_else(|| front.remove("modified")) {
        meta["updated"] = v;
    }
    leftover.extend(front);
    if !leftover.is_empty() {
        meta["frontmatter"] = Value::Object(leftover);
    }
    if !tags.is_empty() {
        meta["tags"] = json!(tags);
    }
    if !aliases.is_empty() {
        meta["aliases"] = json!(aliases);
    }
    if let Some(day) = tree.daily.as_ref().and_then(|d| d.date(rel)) {
        meta["daily_note"] = json!(format!("{:04}-{:02}-{:02}", day.0, day.1, day.2));
        if claimed.is_none() {
            claimed = text::local_time(day, None, &zone, "daily_note");
        }
    }
    let claimed = claimed.or_else(|| text::file_claimed(&path));
    if let Some(c) = &claimed {
        meta["claimed_from"] = json!(c.from);
        c.stamp(&mut meta);
    }
    let whose = opts.whose.unwrap_or(Whose::Mine);
    text::note_whose(
        &mut meta,
        whose,
        if opts.whose.is_some() {
            "hub"
        } else {
            "default"
        },
    );

    // identity: the path at first import, so a moved note keeps its conversation and records
    let id_path = opts.identity_path(&path);
    let id_rel = id_path
        .strip_prefix(text::absolute(&tree.root))
        .map_or_else(|_| rel.to_string(), |p| p.to_string_lossy().into_owned());
    let messages: Vec<NormMessage> = text::sections(&blocks(body), "\n")
        .iter()
        .map(|s| {
            let (speaker, author) = text::voice(whose, &s.text);
            let mut m = s.meta();
            merge(&mut m, section_facts(tree, opts, &s.text, &tags));
            if let Some(c) = &claimed {
                c.stamp(&mut m);
            }
            NormMessage {
                external_id: format!("{}#{id_rel}#{}", tree.id, s.key),
                part: s.part,
                speaker: speaker.into(),
                author: author.into(),
                claimed_at_ms: claimed.as_ref().map(|c| c.ms),
                text: s.text.clone(),
                meta: m,
                is_file: true,
                dedupe_extra: Some(text::sha8(&s.text)),
                ..NormMessage::default()
            }
        })
        .collect();
    if messages.is_empty() {
        meta["empty"] = json!(true);
    }
    Ok(Parsed {
        conv: NormConversation {
            external_id: text::doc_id(&id_path),
            title: title.or_else(|| Some(text::stem(&path))),
            meta,
            ..NormConversation::default()
        },
        messages,
    })
}

/// A `.canvas` board: its text cards become records (04 §15.10); the board itself belongs to the
/// canvas function.
fn parse_canvas(tree: &Tree, rel: &str, opts: &FileOptions<'_>) -> Option<Parsed> {
    let path = tree.root.join(rel);
    let board = read_json(&path)?;
    let claimed = text::file_claimed(&path);
    let whose = opts.whose.unwrap_or(Whose::Mine);
    let messages: Vec<NormMessage> = board
        .get("nodes")?
        .as_array()?
        .iter()
        .filter(|n| n.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|n| {
            let id = n.get("id").and_then(Value::as_str)?;
            let body = n.get("text").and_then(Value::as_str)?;
            let (speaker, author) = text::voice(whose, body);
            let mut meta = json!({"canvas_node": id});
            merge(&mut meta, section_facts(tree, opts, body, &[]));
            Some(NormMessage {
                external_id: format!("{}#{rel}#node:{id}", tree.id),
                speaker: speaker.into(),
                author: author.into(),
                claimed_at_ms: claimed.as_ref().map(|c| c.ms),
                text: body.to_string(),
                meta,
                is_file: true,
                dedupe_extra: Some(text::sha8(body)),
                ..NormMessage::default()
            })
        })
        .collect();
    if messages.is_empty() {
        return None;
    }
    let mut meta = json!({"path": rel, "vault_id": tree.id, "canvas": true});
    if let Some(c) = &claimed {
        meta["claimed_from"] = json!(c.from);
    }
    Some(Parsed {
        conv: NormConversation {
            external_id: text::doc_id(&path),
            title: Some(text::stem(&path)),
            meta,
            ..NormConversation::default()
        },
        messages,
    })
}

/// Parse a folder (vault or plain) or a single note. Notes come oldest first.
pub(crate) fn parse_tree(path: &Path, opts: &FileOptions<'_>) -> Result<Vec<Parsed>> {
    let md = std::fs::metadata(path)?;
    if !md.is_dir() {
        // a single note: the folder around it is not read, so links stay unresolved
        let root = path.parent().unwrap_or(Path::new("."));
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let tree = Tree {
            root: root.to_path_buf(),
            id: text::doc_id(root)[..16].to_string(),
            notes: vec![name.clone()],
            files: vec![name.clone()],
            daily: Daily::new("", "YYYY-MM-DD"),
            ..Tree::default()
        };
        return Ok(vec![parse_note(&tree, &name, opts, false)?]);
    }
    let tree = walk(path);
    let vault = path.join(".obsidian").is_dir();
    let mut out = Vec::new();
    for rel in &tree.notes {
        match parse_note(&tree, rel, opts, vault) {
            Ok(note) => out.push(note),
            // one unreadable note does not stop the folder: it is named with its reason
            Err(e) => out.push(Parsed {
                conv: NormConversation {
                    external_id: text::doc_id(&opts.identity_path(&tree.root.join(rel))),
                    title: Some(text::stem(Path::new(rel))),
                    meta: json!({
                        "path": rel,
                        "error": {"code": "E_NOT_READABLE", "kind": "permanent", "detail": e.to_string()},
                    }),
                    ..NormConversation::default()
                },
                messages: Vec::new(),
            }),
        }
    }
    for rel in &tree.canvases {
        out.extend(parse_canvas(&tree, rel, opts));
    }
    if let Some(first) = out.first_mut() {
        first.conv.meta["source_stats"] = json!({
            "notes": tree.notes.len(),
            "ignored": tree.ignored,
            "attachment_files": tree
                .files
                .iter()
                .filter(|f| !is_md(f) && !has_ext(f, &["canvas"]))
                .collect::<Vec<_>>(),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frontmatter_forms() {
        let m = frontmatter("tags: [atlas, sync]\ntitle: \"A: b\"\naliases:\n  - One\n  - Two\nn: 3\nnested:\n  a: 1\n");
        assert_eq!(
            m.map(Value::Object),
            Ok(
                json!({"tags": ["atlas", "sync"], "title": "A: b", "aliases": ["One", "Two"], "n": 3, "nested": {"a": 1}})
            )
        );
        assert!(frontmatter("tags: [unclosed\ncreated: x").is_err());
        assert!(frontmatter("just words").is_err());
        assert_eq!(
            string_list(Some(&json!("atlas, #queue"))),
            ["atlas", "queue"]
        );
    }

    #[test]
    fn headings_in_code_do_not_open_sections() {
        let b =
            blocks("intro\n# One\na\n```\n# not a heading\n```\n## Two ##\nb\n#### deep\n#nospace");
        let got: Vec<(u8, &str)> = b.iter().map(|x| (x.level, x.title.as_str())).collect();
        assert_eq!(got, [(0, ""), (1, "One"), (2, "Two")]);
        assert_eq!(
            b.iter()
                .map(|x| x.text.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            "intro\n# One\na\n```\n# not a heading\n```\n## Two ##\nb\n#### deep\n#nospace"
        );
    }

    #[test]
    fn moment_formats() {
        let d = |folder: &str, format: &str, rel: &str| {
            Daily::new(folder, format).and_then(|d| d.date(rel))
        };
        assert_eq!(
            d("Journal", "YYYY-MM-DD", "Journal/2026-03-03.md"),
            Some((2026, 3, 3))
        );
        assert_eq!(d("", "DD.MM.YYYY", "03.04.2026.md"), Some((2026, 4, 3)));
        assert_eq!(
            d("J", "YYYY/MM/[Day] D", "J/2026/03/Day 7.md"),
            Some((2026, 3, 7))
        );
        assert_eq!(
            d("", "dddd, MMMM Do YYYY", "Tuesday, March 3rd 2026.md"),
            Some((2026, 3, 3))
        );
        assert_eq!(d("", "YYYY-MM-DD", "2026-13-40.md"), None);
        assert_eq!(d("", "YYYY-MM-DD", "Atlas.md"), None);
    }

    #[test]
    fn excluded_files_filters() {
        let f = vec!["Archive/".to_string(), "/\\.tmp$/".to_string()];
        assert!(
            excluded("Archive", &f) && excluded("Archive/old.md", &f) && excluded("a/b.tmp", &f)
        );
        assert!(!excluded("Archived.md", &f) && !excluded("Atlas.md", &f));
    }
}
