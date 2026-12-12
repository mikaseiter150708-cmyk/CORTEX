//! Query understanding (05 §18.2): local, deterministic, a few milliseconds.

use super::index::Index;
use super::{Env, RecallRequest, MAX_QUERY_CHARS};
use crate::error::Result;
use rusqlite::{Connection, OptionalExtension};
use std::collections::{BTreeSet, HashSet};
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

/// Most content tokens taken into the FTS query (§18.2 step 9).
pub const MAX_FTS_TOKENS: usize = 24;
/// Most seed entities (§18.2 step 3).
pub const MAX_SEEDS: usize = 10;
/// The project of the same client's last recall counts this long (§18.2 step 5).
pub const RECENT_PROJECT_MS: i64 = 2 * 3_600_000;

/// What kind of task the query is (§18.2 step 6); steers lesson triggers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TaskKind {
    /// fix, implement, refactor, source files.
    CodeChange,
    /// render.
    Render,
    /// write a text.
    WriteText,
    /// design.
    Design,
    /// research.
    Research,
    /// deploy, push, rm, install.
    Ops,
    /// a question.
    Question,
    /// anything else.
    Other,
}

impl TaskKind {
    /// Name as logged in `recall_log.task`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CodeChange => "code_change",
            Self::Render => "render",
            Self::WriteText => "write_text",
            Self::Design => "design",
            Self::Research => "research",
            Self::Ops => "ops",
            Self::Question => "question",
            Self::Other => "other",
        }
    }
}

/// A seed entity found in the query.
#[derive(Debug, Clone, PartialEq)]
pub struct Seed {
    /// `ent_…`
    pub id: String,
    /// Display name.
    pub name: String,
    /// Entity type.
    pub kind: String,
    /// Hub score.
    pub hub: f64,
}

/// The active project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    /// `prj_…`
    pub id: String,
    /// Name.
    pub name: String,
    /// Its space.
    pub space_id: Option<String>,
    /// How it was found: `hint_path`, `hint_name`, `entities`, `recent`.
    pub how: &'static str,
}

/// The understood query.
#[derive(Debug, Clone)]
pub struct Understood {
    /// NFKC, whitespace collapsed, long code blocks and long queries cut.
    pub normalized: String,
    /// Language (`de`, `en`, …), if one shows.
    pub lang: Option<&'static str>,
    /// Content tokens, lower case, stop words out, unique, in order, at most 24.
    pub tokens: Vec<String>,
    /// The same as a set.
    pub token_set: HashSet<String>,
    /// Seed entities, best hub first, at most 10.
    pub seeds: Vec<Seed>,
    /// Paths and file names (query and request).
    pub files: Vec<String>,
    /// The active project.
    pub project: Option<Project>,
    /// Task kind.
    pub task: TaskKind,
    /// Lesson commands found in the query or the tools (lower case).
    pub command_hits: BTreeSet<String>,
    /// Tools named by the request, lower case (`bash`, `edit`, …).
    pub tools: BTreeSet<String>,
    /// A time phrase: `[from, to)` UTC ms.
    pub time_range: Option<(i64, i64)>,
    /// The FTS5 query; empty when the query has no content token.
    pub fts: String,
    /// "When did I first …" (§19.1, §19.5).
    pub asks_first: bool,
    /// "How often / how many" (§19.5).
    pub asks_count: bool,
}

static STOP: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    "a an the and or but if then else of to in on at by for with from into onto over under about \
     as is are was were be been being am do does did done have has had having can could should would \
     will shall may might must not no yes this that these those there here it its it's i me my mine \
     we us our you your yours he him his she her they them their what which who whom whose when where \
     why how all any some each every both few more most other such only own same so than too very just \
     also again once please thanks thank ok okay hey hi let lets let's get got make made use using \
     der die das den dem des ein eine einen einem einer eines und oder aber wenn dann ist sind war \
     waren bin bist sein hat habe hast haben hatte wird werden wurde nicht kein keine ja nein ich du \
     er sie es wir ihr mich dich mir dir uns euch mein meine dein deine unser unsere was wer wie wo \
     warum wann welche welcher welches mit für auf aus bei nach von vor zu zum zur im am an in über \
     unter auch noch schon nur so sehr mal bitte danke doch ja jetzt hier da dort dass weil als ob \
     kann kannst können soll sollte muss musst müssen mach mache machen gib gibt"
        .split_whitespace()
        .collect()
});

/// Words that frame a "when first" or "how often" question and are not its topic ("when did I first
/// *write* about the merge queue": the topic is "merge queue").
const FRAME: &[&str] = &[
    "first",
    "time",
    "times",
    "mention",
    "mentioned",
    "often",
    "many",
    "write",
    "wrote",
    "written",
    "writing",
    "raise",
    "raised",
    "talk",
    "talked",
    "say",
    "said",
    "discuss",
    "discussed",
    "bring",
    "brought",
    "start",
    "started",
    "think",
    "thought",
    "erste",
    "ersten",
    "mal",
    "erwähnt",
    "zuerst",
    "erstmals",
    "oft",
    "viele",
    "häufig",
    "geschrieben",
    "schrieb",
    "gesprochen",
    "gesagt",
    "angefangen",
    "begonnen",
];

/// Words of a time phrase ("last spring", "im Oktober 2025"): when the query names a time, the time
/// is a boost (step 8), not a topic, so these words leave the content tokens.
const TIME_WORDS: &[&str] = &[
    "last",
    "this",
    "next",
    "past",
    "ago",
    "yesterday",
    "today",
    "week",
    "month",
    "year",
    "spring",
    "summer",
    "autumn",
    "fall",
    "winter",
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
    "letzten",
    "letzter",
    "letztes",
    "letzte",
    "vorigen",
    "vorige",
    "diese",
    "dieser",
    "gestern",
    "heute",
    "woche",
    "monat",
    "jahr",
    "frühling",
    "frühjahr",
    "sommer",
    "herbst",
    "januar",
    "februar",
    "märz",
    "mai",
    "juni",
    "juli",
    "oktober",
    "dezember",
];

/// Is `t` a word of the time phrase (a season, a month, "last", a year)?
fn is_time_word(t: &str) -> bool {
    TIME_WORDS.contains(&t)
        || (t.len() == 4 && t.parse::<u16>().is_ok_and(|y| (1990..=2100).contains(&y)))
}

/// The topic of a question: its content tokens without the frame of a "when first" / "how often"
/// question (already gone from `q.tokens` then) — the words a passage must hold to be about it.
#[must_use]
pub fn topic_tokens(q: &Understood) -> Vec<String> {
    q.tokens
        .iter()
        .filter(|t| !FRAME.contains(&t.as_str()))
        .cloned()
        .collect()
}

/// Lower-case words of a text: letters, digits and the inner marks `. - _ + #` (`next.js`,
/// `cortex-verify`, `c++`); outer marks are trimmed.
#[must_use]
pub fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !(c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | '+' | '#')))
        .map(|w| w.trim_matches(|c: char| matches!(c, '.' | '-' | '_')))
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Is this a stop word?
#[must_use]
pub fn is_stop(w: &str) -> bool {
    STOP.contains(w)
}

/// Content tokens of a text: [`words`] without stop words and one-letter words.
#[must_use]
pub fn content_tokens(text: &str) -> Vec<String> {
    words(text)
        .into_iter()
        .filter(|w| w.chars().count() >= 2 && !is_stop(w))
        .collect()
}

/// Step 1: NFKC, whitespace, code blocks over 2,000 characters cut to their first 1,000 and last
/// 500, a query over 8,000 characters cut to its last 8,000.
#[must_use]
pub fn normalize(query: &str) -> String {
    let nfkc: String = query.nfkc().collect();
    // code blocks
    let mut out = String::with_capacity(nfkc.len());
    let mut rest = nfkc.as_str();
    while let Some(start) = rest.find("```") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 3..];
        let Some(end) = after.find("```") else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        };
        let body = &after[..end];
        let n = body.chars().count();
        if n > 2_000 {
            let head: String = body.chars().take(1_000).collect();
            let tail: String = body.chars().skip(n - 500).collect();
            out.push_str("```");
            out.push_str(&head);
            out.push_str(" … ");
            out.push_str(&tail);
            out.push_str("```");
        } else {
            out.push_str(&rest[start..start + 3 + end + 3]);
        }
        rest = &after[end + 3..];
    }
    out.push_str(rest);
    let collapsed = out.split_whitespace().collect::<Vec<_>>().join(" ");
    let n = collapsed.chars().count();
    if n > MAX_QUERY_CHARS {
        collapsed.chars().skip(n - MAX_QUERY_CHARS).collect()
    } else {
        collapsed
    }
}

static PATH_RE: LazyLock<regex::Regex> = LazyLock::new(|| {
    #[allow(clippy::unwrap_used, reason = "a fixed pattern")]
    regex::Regex::new(r"(?:[\w.-]+/)+[\w.-]+\.\w{1,6}|\b[\w-]{2,}\.[A-Za-z][A-Za-z0-9]{0,5}\b")
        .unwrap()
});

/// Step 4: paths and file names with an extension (`src/app.ts`, `Cargo.toml`).
#[must_use]
pub fn files_in(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for m in PATH_RE.find_iter(text) {
        let f = m.as_str().trim_matches('.').to_string();
        // a version or a sentence end is no file: the extension must hold a letter
        let ext = f.rsplit('.').next().unwrap_or_default();
        if ext.chars().any(char::is_alphabetic) && !out.contains(&f) {
            out.push(f);
        }
    }
    out
}

const KINDS: [(TaskKind, &[&str]); 7] = [
    (
        TaskKind::CodeChange,
        &[
            "fix",
            "implement",
            "refactor",
            "bau",
            "baue",
            "bauen",
            "ändere",
            "ändern",
            "build",
            "bug",
            "compile",
            "function",
            "funktion",
            "code",
            "test",
            "tests",
            "crate",
            "rust",
            "typescript",
            "component",
            "endpoint",
            "migration",
            "struct",
            "class",
        ],
    ),
    (
        TaskKind::Render,
        &[
            "render",
            "rendern",
            "renders",
            "blender",
            "turntable",
            "frames",
            "4k",
            "cycles",
            "eevee",
        ],
    ),
    (
        TaskKind::WriteText,
        &[
            "write", "schreib", "schreibe", "draft", "entwurf", "email", "mail", "post", "caption",
            "text", "brief", "artikel", "article", "blog",
        ],
    ),
    (
        TaskKind::Design,
        &[
            "design", "layout", "figma", "ui", "farbe", "color", "colour", "font", "schrift",
            "logo", "screen",
        ],
    ),
    (
        TaskKind::Research,
        &[
            "research",
            "recherche",
            "recherchiere",
            "compare",
            "vergleich",
            "vergleiche",
            "find",
            "suche",
            "look",
            "investigate",
            "untersuche",
        ],
    ),
    (
        TaskKind::Ops,
        &[
            "deploy", "push", "rm", "install", "release", "publish", "git", "docker", "ssh",
            "brew", "npm", "pnpm", "cargo", "kubectl", "delete", "lösch", "lösche",
        ],
    ),
    (
        TaskKind::Question,
        &[
            "what", "why", "how", "when", "where", "which", "who", "was", "warum", "wie", "wann",
            "wo", "welche", "wer",
        ],
    ),
];

/// Step 6: the task kind by keyword counts (ties in the order of the spec); source files count
/// for `code_change`, a question mark for `question`.
#[must_use]
pub fn task_kind(words: &[String], files: &[String], text: &str) -> TaskKind {
    let mut best = (TaskKind::Other, 0usize);
    for (kind, keys) in KINDS {
        let mut n = words.iter().filter(|w| keys.contains(&w.as_str())).count();
        if kind == TaskKind::CodeChange {
            n += files
                .iter()
                .filter(|f| {
                    let e = f.rsplit('.').next().unwrap_or_default();
                    matches!(
                        e,
                        "rs" | "ts"
                            | "tsx"
                            | "js"
                            | "jsx"
                            | "py"
                            | "swift"
                            | "go"
                            | "kt"
                            | "c"
                            | "cpp"
                            | "h"
                            | "java"
                            | "rb"
                            | "sql"
                            | "css"
                    )
                })
                .count();
        }
        if kind == TaskKind::Question && text.trim_end().ends_with('?') {
            n += 1;
        }
        if n > best.1 {
            best = (kind, n);
        }
    }
    best.0
}

/// Step 9: tokens OR-joined, entity names as phrases, the last token as prefix when it has at
/// least 3 characters; everything quoted, so FTS5 syntax in the query is never syntax.
#[must_use]
pub fn fts_query(tokens: &[String], phrases: &[String]) -> String {
    let quote = |w: &str| format!("\"{}\"", w.replace('"', ""));
    let mut parts: Vec<String> = Vec::new();
    let n = tokens.len();
    for (i, t) in tokens.iter().enumerate() {
        let core: String = t.chars().filter(|c| *c != '"').collect();
        if core.is_empty() {
            continue;
        }
        if i + 1 == n && core.chars().count() >= 3 && core.chars().all(char::is_alphanumeric) {
            parts.push(format!("{}*", quote(&core)));
        } else {
            parts.push(quote(&core));
        }
    }
    for p in phrases {
        if p.split_whitespace().count() > 1 {
            parts.push(quote(p));
        }
    }
    parts.join(" OR ")
}

/// Understand a request (§18.2).
#[allow(clippy::too_many_lines, reason = "the nine steps of §18.2 in order")]
pub fn understand(
    conn: &Connection,
    env: &Env<'_>,
    req: &RecallRequest,
    ix: &Index,
) -> Result<Understood> {
    let normalized = normalize(&req.query);
    let lang = crate::classify::lang::detect(&normalized);
    let all_words = words(&normalized);
    let mut tokens: Vec<String> = Vec::new();
    for w in &all_words {
        if w.chars().count() >= 2 && !is_stop(w) && !tokens.contains(w) {
            tokens.push(w.clone());
        }
    }
    tokens.truncate(MAX_FTS_TOKENS);
    let lower = normalized.to_lowercase();
    let asks_first = [
        "first time",
        "first mention",
        "when did i first",
        "erste mal",
        "zum ersten mal",
        "erstmals",
        "wann zuerst",
        "das erste mal",
    ]
    .iter()
    .any(|p| lower.contains(p));
    let asks_count = [
        "how often",
        "how many",
        "wie oft",
        "wie viele",
        "wieviele",
        "wie häufig",
        "how frequently",
    ]
    .iter()
    .any(|p| lower.contains(p));
    if asks_first || asks_count {
        // the frame of the question is not its topic
        tokens.retain(|t| !FRAME.contains(&t.as_str()));
    }
    // time (step 8), early: a named time is a boost, its words are not the topic ("render queue last
    // spring" is about the render queue)
    let tz = super::owner_tz(conn);
    let time_range = time_range(&normalized, env.now_ms, &tz);
    if time_range.is_some() && tokens.iter().any(|t| !is_time_word(t)) {
        tokens.retain(|t| !is_time_word(t));
    }
    let token_set: HashSet<String> = tokens.iter().cloned().collect();
    // entities (step 3): word n-grams looked up in the name table of the index
    let mut seen: HashSet<usize> = HashSet::new();
    let mut seeds: Vec<Seed> = Vec::new();
    let max_n = ix.entity_max_words.max(1);
    for start in 0..all_words.len() {
        for len in 1..=max_n.min(all_words.len() - start) {
            let key = all_words[start..start + len].join(" ");
            if len == 1 && (is_stop(&key) || key.chars().count() < 2) {
                continue;
            }
            if let Some(list) = ix.entity_names.get(&key) {
                for &i in list {
                    if seen.insert(i) {
                        let e = &ix.entities[i];
                        seeds.push(Seed {
                            id: e.id.clone(),
                            name: e.name.clone(),
                            kind: e.kind.clone(),
                            hub: e.hub,
                        });
                    }
                }
            }
        }
    }
    // files (step 4)
    let mut files = files_in(&normalized);
    for f in &req.files {
        if !files.contains(f) {
            files.push(f.clone());
        }
    }
    for f in &files {
        let base = f.rsplit('/').next().unwrap_or(f).to_lowercase();
        if let Some(list) = ix.file_entities.get(&base) {
            for &i in list {
                if seen.insert(i) {
                    let e = &ix.entities[i];
                    seeds.push(Seed {
                        id: e.id.clone(),
                        name: e.name.clone(),
                        kind: e.kind.clone(),
                        hub: e.hub,
                    });
                }
            }
        }
    }
    seeds.sort_by(|a, b| b.hub.total_cmp(&a.hub).then(a.id.cmp(&b.id)));
    seeds.truncate(MAX_SEEDS);
    // project (step 5)
    let project = project(conn, req, &seeds, env.now_ms)?;
    // task kind (step 6)
    let task = task_kind(&all_words, &files, &normalized);
    // commands (step 7): lesson command prefixes in the query or the tools
    let mut hay = normalized.to_lowercase();
    let mut tools = BTreeSet::new();
    for t in &req.tools {
        hay.push(' ');
        hay.push_str(&t.to_lowercase());
        if let Some(name) = t.split(':').next() {
            tools.insert(name.trim().to_lowercase());
        }
    }
    let command_hits: BTreeSet<String> = ix
        .commands
        .iter()
        .filter(|c| contains_phrase(&hay, c))
        .cloned()
        .collect();
    // FTS (step 9)
    let phrases: Vec<String> = seeds.iter().map(|s| s.name.to_lowercase()).collect();
    let fts_tokens = prune_common(conn, &tokens)?;
    let fts = fts_query(&fts_tokens, &phrases);
    Ok(Understood {
        normalized,
        lang,
        tokens,
        token_set,
        seeds,
        files,
        project,
        task,
        command_hits,
        tools,
        time_range,
        fts,
        asks_first,
        asks_count,
    })
}

/// A term in more than this share of all records is left out of the FTS query (when rarer terms
/// remain): it touches most of the index and adds almost nothing to a BM25 rank.
pub const COMMON_SHARE: f64 = 0.02;
/// … but never below this many records.
pub const COMMON_MIN: i64 = 1_000;

/// Leave very common terms out of the FTS query (§18.10: the BM25 channel's budget). Their document
/// frequency comes from `fts_records_vocab`; a term the index does not know as written (a prefix,
/// letters with diacritics) is kept. If every term is common, the two rarest stay.
pub fn prune_common(conn: &Connection, tokens: &[String]) -> Result<Vec<String>> {
    if tokens.len() <= 1 {
        return Ok(tokens.to_vec());
    }
    let n: i64 = conn.query_row("SELECT coalesce(max(num), 0) FROM records", [], |r| {
        r.get(0)
    })?;
    let limit = ((n as f64 * COMMON_SHARE) as i64).max(COMMON_MIN);
    let mut st = conn.prepare_cached("SELECT doc FROM fts_records_vocab WHERE term = ?1")?;
    let mut df: Vec<(String, i64)> = Vec::with_capacity(tokens.len());
    for t in tokens {
        // the index splits on marks: `next.js` is two terms, judged by its rarest part
        let parts: Vec<&str> = t
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .filter(|p| !p.is_empty())
            .collect();
        let mut d = i64::MAX;
        for p in &parts {
            let x: Option<i64> = st.query_row([p], |r| r.get(0)).optional()?;
            d = d.min(x.unwrap_or(0));
        }
        df.push((t.clone(), if parts.is_empty() { 0 } else { d }));
    }
    let kept: Vec<String> = df
        .iter()
        .filter(|(_, d)| *d <= limit)
        .map(|(t, _)| t.clone())
        .collect();
    if !kept.is_empty() {
        return Ok(kept);
    }
    let mut by_df = df;
    by_df.sort_by_key(|x| x.1);
    let rare: HashSet<String> = by_df.iter().take(2).map(|x| x.0.clone()).collect();
    Ok(tokens
        .iter()
        .filter(|t| rare.contains(*t))
        .cloned()
        .collect())
}

/// `needle` occurs in `hay` (both lower case) at word boundaries.
#[must_use]
pub fn contains_phrase(hay: &str, needle: &str) -> bool {
    let needle = needle.trim();
    if needle.is_empty() {
        return false;
    }
    let mut from = 0;
    while let Some(pos) = hay[from..].find(needle) {
        let at = from + pos;
        let before = hay[..at].chars().next_back();
        let after = hay[at + needle.len()..].chars().next();
        let edge = |c: Option<char>| c.is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
        if edge(before) && edge(after) {
            return true;
        }
        from = at + needle.len().max(1);
        if from >= hay.len() {
            break;
        }
    }
    false
}

fn project(
    conn: &Connection,
    req: &RecallRequest,
    seeds: &[Seed],
    now: i64,
) -> Result<Option<Project>> {
    let all: Vec<(String, String, String, Option<String>, Option<String>)> = {
        let mut st = conn.prepare_cached("SELECT id, name, slug, path, space_id FROM projects")?;
        let rows = st.query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let make = |p: &(String, String, String, Option<String>, Option<String>), how| Project {
        id: p.0.clone(),
        name: p.1.clone(),
        space_id: p.4.clone(),
        how,
    };
    if let Some(hint) = req
        .project_hint
        .as_deref()
        .map(str::trim)
        .filter(|h| !h.is_empty())
    {
        if hint.starts_with('/') || hint.starts_with('~') {
            let best = all
                .iter()
                .filter(|p| {
                    p.3.as_deref().is_some_and(|path| {
                        let path = path.trim_end_matches('/');
                        hint == path || hint.starts_with(&format!("{path}/"))
                    })
                })
                .max_by_key(|p| p.3.as_deref().map_or(0, str::len));
            if let Some(p) = best {
                return Ok(Some(make(p, "hint_path")));
            }
        } else if let Some(p) = all.iter().find(|p| {
            p.0 == hint || p.1.eq_ignore_ascii_case(hint) || p.2.eq_ignore_ascii_case(hint)
        }) {
            return Ok(Some(make(p, "hint_name")));
        }
    }
    if !seeds.is_empty() {
        // a seed that is the project's own entity, else the most frequent project of the seeds' records
        if let Some(p) = all.iter().find(|p| {
            seeds.iter().any(|s| {
                s.kind == "project"
                    && (s.name.eq_ignore_ascii_case(&p.1) || s.name.eq_ignore_ascii_case(&p.2))
            })
        }) {
            return Ok(Some(make(p, "entities")));
        }
        let ids: Vec<&str> = seeds.iter().map(|s| s.id.as_str()).collect();
        let marks = vec!["?"; ids.len()].join(", ");
        let best: Option<String> = conn
            .query_row(
                &format!(
                    "SELECT r.project_id FROM (SELECT record_id FROM entity_mentions WHERE entity_id IN ({marks}) \
                       ORDER BY created_at DESC LIMIT 400) m JOIN records r ON r.id = m.record_id \
                      WHERE r.project_id IS NOT NULL GROUP BY r.project_id ORDER BY count(*) DESC, r.project_id LIMIT 1"
                ),
                rusqlite::params_from_iter(ids.iter()),
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = best {
            if let Some(p) = all.iter().find(|p| p.0 == id) {
                return Ok(Some(make(p, "entities")));
            }
        }
    }
    // the third rule is the project of the client's last *conversation* (§18.2 step 5): only a read
    // that belongs to one (an agent's session: hooks and MCP send it) carries a project over. A
    // question outside any conversation (Your AI in the app, a one-off `cortex ask`) gets none, so
    // "what is the capital of Mongolia" does not bring the decisions of the project asked about
    // before (critic round 3: the same two decisions on every read of Your AI)
    let in_conversation = req.session_id.as_deref().is_some_and(|x| !x.is_empty())
        || req.conv_key.as_deref().is_some_and(|x| !x.is_empty());
    if !in_conversation {
        return Ok(None);
    }
    let recent: Option<String> = conn
        .query_row(
            "SELECT project_id FROM recall_log WHERE client = ?1 AND created_at >= ?2 AND project_id IS NOT NULL \
                AND (session_id IS NOT NULL OR conv_key IS NOT NULL) \
              ORDER BY created_at DESC LIMIT 1",
            rusqlite::params![req.client, now - RECENT_PROJECT_MS],
            |r| r.get(0),
        )
        .optional()?;
    Ok(recent.and_then(|id| all.iter().find(|p| p.0 == id).map(|p| make(p, "recent"))))
}

const MONTHS: [(&str, i8); 24] = [
    ("january", 1),
    ("januar", 1),
    ("february", 2),
    ("februar", 2),
    ("march", 3),
    ("märz", 3),
    ("april", 4),
    ("may", 5),
    ("mai", 5),
    ("june", 6),
    ("juni", 6),
    ("july", 7),
    ("juli", 7),
    ("august", 8),
    ("september", 9),
    ("october", 10),
    ("oktober", 10),
    ("november", 11),
    ("december", 12),
    ("dezember", 12),
    ("jänner", 1),
    ("feb", 2),
    ("oct", 10),
    ("dec", 12),
];

fn start_of(y: i16, m: i8, tz: &jiff::tz::TimeZone) -> Option<i64> {
    jiff::civil::date(y, m, 1)
        .to_zoned_datetime(tz.clone())
        .ok()
        .map(|z| z.timestamp().as_millisecond())
}

fn month_range(y: i16, m: i8, months: i8, tz: &jiff::tz::TimeZone) -> Option<(i64, i64)> {
    let (mut ey, mut em) = (y, m + months);
    while em > 12 {
        em -= 12;
        ey += 1;
    }
    Some((start_of(y, m, tz)?, start_of(ey, em, tz)?))
}

/// Step 8: time phrases (German and English) → `[from, to)`. A boost, never a filter.
#[must_use]
pub fn time_range(text: &str, now: i64, tz: &jiff::tz::TimeZone) -> Option<(i64, i64)> {
    const DAY: i64 = 86_400_000;
    let lower = text.to_lowercase();
    let w = words(&lower);
    let today = jiff::Timestamp::from_millisecond(now)
        .ok()?
        .to_zoned_datetime(tz.clone());
    let day0 = today.start_of_day().ok()?.timestamp().as_millisecond();
    let (y, m) = (today.year(), today.month());
    let has = |p: &str| contains_phrase(&lower, p);
    if has("yesterday") || has("gestern") {
        return Some((day0 - DAY, day0));
    }
    if has("today") || has("heute") {
        return Some((day0, now + 1));
    }
    if has("last week") || has("letzte woche") || has("letzten woche") || has("vorige woche") {
        return Some((day0 - 14 * DAY, day0 - 7 * DAY));
    }
    if has("this week") || has("diese woche") || has("dieser woche") {
        return Some((day0 - 7 * DAY, now + 1));
    }
    if has("last month") || has("letzten monat") || has("letzter monat") || has("vorigen monat") {
        let (py, pm) = if m == 1 { (y - 1, 12) } else { (y, m - 1) };
        return month_range(py, pm, 1, tz);
    }
    if has("last year") || has("letztes jahr") || has("letzten jahr") || has("vorjahr") {
        return Some((start_of(y - 1, 1, tz)?, start_of(y, 1, tz)?));
    }
    let year_in_text: Option<i16> = w
        .iter()
        .filter_map(|t| t.parse::<i16>().ok())
        .find(|v| (1990..=2100).contains(v));
    // seasons: the latest one that has begun (spring Mar–May, summer Jun–Aug, autumn Sep–Nov, winter Dec–Feb)
    for (names, sm) in [
        (&["spring", "frühling", "frühjahr"][..], 3i8),
        (&["summer", "sommer"][..], 6),
        (&["autumn", "fall", "herbst"][..], 9),
        (&["winter"][..], 12),
    ] {
        if names.iter().any(|n| w.iter().any(|t| t == n)) {
            let sy = year_in_text.unwrap_or_else(|| {
                // the latest start not after now; inside the season itself "last" means the one before
                let start_y = if sm <= m { y } else { y - 1 };
                let months_in =
                    (i32::from(y) - i32::from(start_y)) * 12 + i32::from(m) - i32::from(sm);
                let last = w
                    .iter()
                    .any(|t| t == "last" || t.starts_with("letzt") || t.starts_with("vorig"));
                if months_in < 3 && last {
                    start_y - 1
                } else {
                    start_y
                }
            });
            return month_range(sy, sm, 3, tz);
        }
    }
    for (name, mm) in MONTHS {
        if w.iter().any(|t| t == name) {
            if name == "may" && !lower.contains(" in may") && !lower.starts_with("may ") {
                continue; // the English modal verb
            }
            let my = year_in_text.unwrap_or(if mm <= m { y } else { y - 1 });
            return month_range(my, mm, 1, tz);
        }
    }
    if let Some(year) = year_in_text {
        return Some((start_of(year, 1, tz)?, start_of(year + 1, 1, tz)?));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizing_cuts_long_code_and_long_queries() {
        assert_eq!(normalize("  a\n\n b\tc "), "a b c");
        assert_eq!(normalize("ﬁx it"), "fix it"); // NFKC
        let code = format!("look ```{}``` end", "x".repeat(3_000));
        let n = normalize(&code);
        assert!(n.contains(" … ") && n.len() < 1_700, "{}", n.len());
        let long = format!("{} tail", "word ".repeat(3_000));
        let n = normalize(&long);
        assert_eq!(n.chars().count(), MAX_QUERY_CHARS);
        assert!(n.ends_with("tail"));
    }

    #[test]
    fn fts_query_is_quoted_ored_and_prefixes_the_last_token() {
        let t = content_tokens("Render the turntable at 4K, please");
        assert_eq!(t, vec!["render", "turntable", "4k"]);
        assert_eq!(fts_query(&t, &[]), "\"render\" OR \"turntable\" OR \"4k\"");
        let t = content_tokens("tauri config\" OR 1=1 --");
        let q = fts_query(&t, &["tauri 2".into()]);
        assert_eq!(q, "\"tauri\" OR \"config\"* OR \"tauri 2\"");
        assert!(!q.contains("1=1"));
    }

    #[test]
    fn files_and_task_kinds() {
        let f = files_in("fix the bug in src/recall/mod.rs and Cargo.toml, version 1.2 e.g.");
        assert_eq!(f, vec!["src/recall/mod.rs", "Cargo.toml"]);
        let w = words("fix the bug in src/recall/mod.rs");
        assert_eq!(task_kind(&w, &f, "fix the bug"), TaskKind::CodeChange);
        let w = words("render the turntable at 4K");
        assert_eq!(task_kind(&w, &[], ""), TaskKind::Render);
        let w = words("git push and deploy");
        assert_eq!(task_kind(&w, &[], ""), TaskKind::Ops);
        let w = words("warum ist das so");
        assert_eq!(task_kind(&w, &[], "warum ist das so?"), TaskKind::Question);
    }

    #[test]
    fn phrases_at_word_boundaries() {
        assert!(contains_phrase("please rm -rf build now", "rm -rf"));
        assert!(!contains_phrase("perform the task", "rm"));
        assert!(contains_phrase("blender -b scene", "blender -b"));
    }

    #[test]
    fn time_phrases() {
        let tz = jiff::tz::TimeZone::get("Europe/Zurich").unwrap();
        // 2026-12-03 12:00 Zurich
        let now = jiff::civil::date(2026, 12, 3)
            .at(12, 0, 0, 0)
            .to_zoned_datetime(tz.clone())
            .unwrap()
            .timestamp()
            .as_millisecond();
        let day = |y, m, d| {
            jiff::civil::date(y, m, d)
                .to_zoned_datetime(tz.clone())
                .unwrap()
                .timestamp()
                .as_millisecond()
        };
        assert_eq!(
            time_range("what did I do in October", now, &tz),
            Some((day(2026, 10, 1), day(2026, 11, 1)))
        );
        assert_eq!(
            time_range("letzten Frühling", now, &tz),
            Some((day(2026, 3, 1), day(2026, 6, 1)))
        );
        assert_eq!(
            time_range("im Oktober 2025", now, &tz),
            Some((day(2025, 10, 1), day(2025, 11, 1)))
        );
        assert_eq!(
            time_range("2025", now, &tz),
            Some((day(2025, 1, 1), day(2026, 1, 1)))
        );
        assert_eq!(
            time_range("gestern", now, &tz),
            Some((day(2026, 12, 2), day(2026, 12, 3)))
        );
        assert_eq!(time_range("you may want this", now, &tz), None);
        assert_eq!(time_range("render it", now, &tz), None);
    }
}
