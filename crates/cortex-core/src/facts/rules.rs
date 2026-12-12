//! Entities and facts without a model (05 §2.2, column "No AI"):
//!
//! * entities by **gazetteer** — the names and aliases of the entities that exist, found at word
//!   borders;
//! * by **pattern** — file paths, URLs, `@handles`, names with a version number;
//! * by **capitalisation** — proper names in English text; in German (and where the language is not
//!   known) only a capitalised word that is named at least three times;
//! * **no facts** except the two rule facts: `uses` from import statements and `package.json`,
//!   `located_in` from the project path.
//!
//! Patterns and capitalisation are read in what people and assistants wrote; tool output is searched
//! for known names and for imports only (a directory listing is not a list of things worth knowing).

use super::norm::{norm_name, norm_text, LEGAL_FORMS};
use super::store::{fp_norm, Gazetteer, Known};
use super::{EntityDraft, Evidence, FactDraft, Reading, Ref, Turn};
use regex::Regex;
use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

/// Most new entities one reading of a conversation proposes (the limit of §5.3 for one window).
pub const MAX_NEW: usize = 60;
/// A capitalised word in German text is a name only when it is named this often (§2.2).
pub const DE_MIN_MENTIONS: u32 = 3;
/// Confidence of `uses` from an import statement.
pub const C_IMPORT: f64 = 0.7;
/// Confidence of `uses` from a `package.json` dependency.
pub const C_MANIFEST: f64 = 0.85;
/// Confidence of `located_in` from the project path.
pub const C_PATH: f64 = 0.9;

fn re(p: &str) -> Option<Regex> {
    Regex::new(p).ok()
}

static URL: LazyLock<Option<Regex>> = LazyLock::new(|| re(r#"https?://[^\s<>"'`)\]]+"#));
static PATH: LazyLock<Option<Regex>> =
    LazyLock::new(|| re(r"(?:~|\.{1,2})?/(?:[\w.@+-]+/)+[\w.@+-]*\w"));
static FILE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    re(
        r"\b(?:[\w.@+-]+/)*[\w-]+\.(?:rs|py|ts|tsx|js|jsx|json|md|toml|yaml|yml|blend|sql|html|css|sh|txt|csv|pdf|png|jpg|mp4|lua|cpp|go|java|swift|kt|psd|aep|fbx|glb)\b",
    )
});
static HANDLE: LazyLock<Option<Regex>> =
    LazyLock::new(|| re(r"(?:^|[\s(])(@[A-Za-z0-9_][A-Za-z0-9_.-]{1,38}[A-Za-z0-9_])"));
static VERSION: LazyLock<Option<Regex>> =
    LazyLock::new(|| re(r"\b([A-Za-z][A-Za-z0-9+#]{1,30}) (v\d+(?:\.\d+)*|\d+\.\d+(?:\.\d+)*)\b"));
static PY_IMPORT: LazyLock<Option<Regex>> = LazyLock::new(|| {
    re(
        r"(?m)^[ \t]*(?:import[ \t]+([a-z_][a-z0-9_]*)(?:\.[\w.]+)?(?:[ \t]+as[ \t]+\w+)?[ \t]*$|from[ \t]+([a-z_][a-z0-9_]*)(?:\.[\w.]+)?[ \t]+import[ \t]+\S)",
    )
});
static JS_IMPORT: LazyLock<Option<Regex>> = LazyLock::new(|| {
    re(
        r#"(?m)(?:^[ \t]*import[ \t][^\n;]*?from[ \t]+|^[ \t]*import[ \t]+|\brequire\([ \t]*)['"]((?:@[\w.-]+/)?[A-Za-z][\w.-]*)(?:/[^'"]*)?['"]"#,
    )
});
static RUST_USE: LazyLock<Option<Regex>> =
    LazyLock::new(|| re(r"(?m)^[ \t]*(?:pub[ \t]+)?use[ \t]+([a-z_][a-z0-9_]*)::"));
static DEPS: LazyLock<Option<Regex>> =
    LazyLock::new(|| re(r#"(?s)"(?:dependencies|devDependencies)"\s*:\s*\{([^}]*)\}"#));
static DEP: LazyLock<Option<Regex>> =
    LazyLock::new(|| re(r#""((?:@[\w.-]+/)?[A-Za-z][\w.-]*)"\s*:\s*"[^"]*""#));

/// Words in front of a number that are not the name of a thing.
const NOT_A_BASE: &[&str] = &[
    "version", "release", "update", "step", "chapter", "section", "about", "around", "only",
    "just", "with", "für", "fur", "von", "mit", "auf", "bei", "nach", "unter", "über", "um", "ca",
    "circa", "the", "a", "an", "to", "of", "in", "at", "is", "was", "on", "by", "from", "and",
    "or", "than", "over", "ist", "sind", "und", "oder", "zu",
];
/// Parts of a language itself, not things a project uses.
const BUILTIN: &[&str] = &[
    "os",
    "sys",
    "re",
    "json",
    "math",
    "time",
    "datetime",
    "typing",
    "pathlib",
    "subprocess",
    "collections",
    "itertools",
    "functools",
    "random",
    "logging",
    "argparse",
    "unittest",
    "io",
    "shutil",
    "glob",
    "csv",
    "copy",
    "enum",
    "dataclasses",
    "abc",
    "asyncio",
    "hashlib",
    "base64",
    "uuid",
    "tempfile",
    "threading",
    "std",
    "core",
    "alloc",
    "crate",
    "self",
    "super",
    "fs",
    "path",
    "http",
    "util",
    "events",
];
/// Capitalised English words that are no names.
const EN_STOP: &[&str] = &[
    "i",
    "i'm",
    "i've",
    "i'll",
    "i'd",
    "ok",
    "okay",
    "yes",
    "no",
    "the",
    "a",
    "an",
    "we",
    "you",
    "it",
    "this",
    "that",
    "he",
    "she",
    "they",
    "my",
    "our",
    "and",
    "but",
    "or",
    "so",
    "if",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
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
    "todo",
    "please",
    "thanks",
    "sorry",
    "hi",
    "hello",
    "hey",
    "what",
    "why",
    "how",
    "when",
    "where",
    "who",
    "can",
    "could",
    "would",
    "should",
    "is",
    "are",
    "do",
];
/// Capitalised German words that are no names even when repeated.
const DE_STOP: &[&str] = &[
    "ich",
    "du",
    "er",
    "sie",
    "es",
    "wir",
    "ihr",
    "der",
    "die",
    "das",
    "ein",
    "eine",
    "und",
    "oder",
    "aber",
    "ja",
    "nein",
    "bitte",
    "danke",
    "hallo",
    "montag",
    "dienstag",
    "mittwoch",
    "donnerstag",
    "freitag",
    "samstag",
    "sonntag",
    "januar",
    "februar",
    "märz",
    "april",
    "mai",
    "juni",
    "juli",
    "august",
    "september",
    "oktober",
    "november",
    "dezember",
    "heute",
    "morgen",
    "gestern",
    "was",
    "wie",
    "warum",
    "wann",
    "wo",
    "wer",
    "kannst",
    "kann",
    "ok",
    "okay",
    "nicht",
    "dann",
    "jetzt",
    "noch",
];

/// The project of the conversation, as far as the rule facts need it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Project<'a> {
    /// Name.
    pub name: &'a str,
    /// Folder.
    pub path: Option<&'a str>,
    /// Its entity, if it has one.
    pub entity: Option<&'a str>,
}

/// Byte offsets of a text as character offsets.
struct Offsets(Vec<usize>);

impl Offsets {
    fn new(text: &str) -> Self {
        let mut v = vec![0usize; text.len() + 1];
        let mut n = 0;
        for (b, c) in text.char_indices() {
            for slot in &mut v[b..b + c.len_utf8()] {
                *slot = n;
            }
            n += 1;
        }
        v[text.len()] = n;
        Self(v)
    }

    fn at(&self, byte: usize) -> i64 {
        i64::try_from(self.0.get(byte).copied().unwrap_or(0)).unwrap_or(0)
    }
}

#[derive(Debug)]
struct Token<'a> {
    /// Byte span of the word without the punctuation around it.
    start: usize,
    end: usize,
    text: &'a str,
    /// First word of a sentence.
    first: bool,
}

fn tokens(text: &str) -> Vec<Token<'_>> {
    let mut out = Vec::new();
    let mut sentence_start = true;
    let mut pos = 0;
    for raw in text.split_inclusive(char::is_whitespace) {
        let begin = pos;
        pos += raw.len();
        let word = raw.trim_end();
        if word.is_empty() {
            if raw.contains('\n') {
                sentence_start = true;
            }
            continue;
        }
        let lead = word.len()
            - word
                .trim_start_matches(|c: char| !c.is_alphanumeric() && c != '@')
                .len();
        let core =
            word[lead..].trim_end_matches(|c: char| !c.is_alphanumeric() && c != '+' && c != '#');
        if !core.is_empty() {
            out.push(Token {
                start: begin + lead,
                end: begin + lead + core.len(),
                text: core,
                first: sentence_start,
            });
        }
        sentence_start = word.ends_with(['.', '!', '?', ':']) || raw.contains('\n');
    }
    out
}

struct Found {
    draft: EntityDraft,
    /// Named in the middle of an English sentence, or found by a pattern.
    strong: bool,
}

#[derive(Default)]
struct Builder {
    found: Vec<Found>,
    by_key: HashMap<String, usize>,
}

impl Builder {
    fn slot(&mut self, key: String, make: impl FnOnce() -> EntityDraft) -> usize {
        if let Some(i) = self.by_key.get(&key) {
            return *i;
        }
        self.found.push(Found {
            draft: make(),
            strong: false,
        });
        self.by_key.insert(key, self.found.len() - 1);
        self.found.len() - 1
    }

    fn note(&mut self, i: usize, written: &str, ev: Evidence, strong: bool, count: bool) {
        let f = &mut self.found[i];
        f.strong |= strong;
        let d = &mut f.draft;
        d.mentions += u32::from(count);
        if d.evidence.len() < 3 && !d.evidence.contains(&ev) {
            d.evidence.push(ev);
        }
        let w = fp_norm(written);
        if w != fp_norm(&d.name)
            && d.aliases.len() < 8
            && !d.aliases.iter().any(|a| fp_norm(a) == w)
        {
            d.aliases.push(written.to_string());
        }
    }

    /// An entity that exists. `count`: this is a mention of its own (a pattern that only adds a
    /// spelling to a name the gazetteer already counted is not).
    fn known(&mut self, k: &Known, written: &str, ev: Evidence, count: bool) -> usize {
        let i = self.slot(format!("id:{}", k.id), || EntityDraft {
            name: k.name.clone(),
            kind: k.kind.clone(),
            known_id: Some(k.id.clone()),
            aliases: Vec::new(),
            description: None,
            evidence: Vec::new(),
            mentions: 0,
        });
        // a spelling the entity already has is no new alias
        let has = std::iter::once(&k.name)
            .chain(&k.aliases)
            .any(|a| fp_norm(a) == fp_norm(written));
        let name = k.name.clone();
        self.note(i, if has { &name } else { written }, ev, true, count);
        i
    }

    /// A name: the known entity of that name, or a new one.
    fn named(
        &mut self,
        gaz: &Gazetteer,
        name: &str,
        written: &str,
        kind: &str,
        ev: Evidence,
        strong: bool,
    ) -> usize {
        if let Some(k) = gaz.find(&norm_text(name)) {
            return self.known(k, written, ev, false);
        }
        let i = self.slot(format!("n:{}", norm_name(name)), || EntityDraft {
            name: name.to_string(),
            kind: kind.to_string(),
            known_id: None,
            aliases: Vec::new(),
            description: None,
            evidence: Vec::new(),
            mentions: 0,
        });
        self.note(i, written, ev, strong, true);
        i
    }
}

fn ev(turn: &Turn, off: &Offsets, start: usize, end: usize) -> Evidence {
    Evidence {
        record_id: turn.id.clone(),
        quote_start: Some(off.at(start)),
        quote_end: Some(off.at(end)),
    }
}

fn capitalised(word: &str) -> bool {
    let mut cs = word.chars();
    cs.next().is_some_and(char::is_uppercase) && word.chars().count() >= 2
}

fn all_caps(word: &str) -> bool {
    !word.chars().any(char::is_lowercase)
}

fn guess_kind(name: &str) -> &'static str {
    let n = norm_text(name);
    if n.split(' ').any(|w| LEGAL_FORMS.contains(&w)) && n.contains(' ') {
        "company"
    } else {
        "concept"
    }
}

fn gazetteer_pass(
    b: &mut Builder,
    gaz: &Gazetteer,
    turn: &Turn,
    off: &Offsets,
    toks: &[Token<'_>],
) -> Vec<bool> {
    let mut taken = vec![false; toks.len()];
    if gaz.max_words == 0 {
        return taken;
    }
    let norms: Vec<String> = toks.iter().map(|t| norm_text(t.text)).collect();
    let mut i = 0;
    while i < toks.len() {
        let mut hit = 0;
        for n in (1..=gaz.max_words.min(4).min(toks.len() - i)).rev() {
            let phrase = norms[i..i + n]
                .iter()
                .filter(|s| !s.is_empty())
                .cloned()
                .collect::<Vec<_>>()
                .join(" ");
            if let Some(k) = gaz.find(&phrase) {
                let (s, e) = (toks[i].start, toks[i + n - 1].end);
                b.known(k, &turn.text[s..e], ev(turn, off, s, e), true);
                hit = n;
                break;
            }
        }
        if hit == 0 {
            i += 1;
        } else {
            for t in &mut taken[i..i + hit] {
                *t = true;
            }
            i += hit;
        }
    }
    taken
}

fn pattern_pass(
    b: &mut Builder,
    gaz: &Gazetteer,
    turn: &Turn,
    off: &Offsets,
) -> Vec<(usize, usize)> {
    let text = turn.text.as_str();
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let free =
        |spans: &[(usize, usize)], s: usize, e: usize| !spans.iter().any(|(a, z)| s < *z && *a < e);
    if let Some(r) = URL.as_ref() {
        for m in r.find_iter(text) {
            let url = m.as_str().trim_end_matches(['.', ',', ';', ':', '!', '?']);
            let (s, e) = (m.start(), m.start() + url.len());
            b.named(gaz, url, url, "file", ev(turn, off, s, e), true);
            spans.push((s, e));
        }
    }
    for r in [PATH.as_ref(), FILE.as_ref()].into_iter().flatten() {
        for m in r.find_iter(text) {
            if !free(&spans, m.start(), m.end()) {
                continue;
            }
            // a path inside a longer word (an URL without scheme, a fraction) is none
            if text[..m.start()]
                .chars()
                .next_back()
                .is_some_and(char::is_alphanumeric)
            {
                continue;
            }
            b.named(
                gaz,
                m.as_str(),
                m.as_str(),
                "file",
                ev(turn, off, m.start(), m.end()),
                true,
            );
            spans.push((m.start(), m.end()));
        }
    }
    if let Some(r) = HANDLE.as_ref() {
        for c in r.captures_iter(text) {
            let Some(m) = c.get(1) else { continue };
            if !free(&spans, m.start(), m.end()) || text[m.end()..].starts_with('/') {
                continue;
            }
            b.named(
                gaz,
                m.as_str(),
                m.as_str(),
                "person",
                ev(turn, off, m.start(), m.end()),
                true,
            );
            spans.push((m.start(), m.end()));
        }
    }
    if let Some(r) = VERSION.as_ref() {
        for c in r.captures_iter(text) {
            let (Some(all), Some(base)) = (c.get(0), c.get(1)) else {
                continue;
            };
            if !free(&spans, all.start(), all.end())
                || NOT_A_BASE.contains(&base.as_str().to_lowercase().as_str())
            {
                continue;
            }
            b.named(
                gaz,
                base.as_str(),
                all.as_str(),
                "tool",
                ev(turn, off, all.start(), all.end()),
                true,
            );
            spans.push((all.start(), all.end()));
        }
    }
    spans
}

/// What the capitalisation pass keeps per name until the whole conversation is read.
struct Seen {
    name: String,
    evidence: Vec<Evidence>,
    total: u32,
    strong: u32,
}

fn capital_pass(
    seen: &mut BTreeMap<String, Seen>,
    turn: &Turn,
    off: &Offsets,
    toks: &[Token<'_>],
    taken: &[bool],
    spans: &[(usize, usize)],
) {
    let lang = turn
        .lang
        .as_deref()
        .or_else(|| crate::classify::lang::detect(&turn.text));
    let english = lang == Some("en");
    let mut i = 0;
    while i < toks.len() {
        let tok = &toks[i];
        let blocked = |j: usize| {
            taken[j]
                || spans
                    .iter()
                    .any(|(a, z)| toks[j].start < *z && *a < toks[j].end)
        };
        if blocked(i) || !capitalised(tok.text) || tok.text.chars().any(|c| c == '/' || c == '@') {
            i += 1;
            continue;
        }
        // a run of capitalised words inside one sentence; in German every noun is capitalised, so
        // two in a row are two words, not one name
        let mut j = i + 1;
        while english
            && j < toks.len()
            && j - i < 4
            && !toks[j].first
            && !blocked(j)
            && capitalised(toks[j].text)
        {
            j += 1;
        }
        let mut from = i;
        let stop = |w: &str| {
            let l = w.to_lowercase();
            EN_STOP.contains(&l.as_str()) || DE_STOP.contains(&l.as_str())
        };
        while from < j && stop(toks[from].text) {
            from += 1;
        }
        let mut to = j;
        while to > from && stop(toks[to - 1].text) {
            to -= 1;
        }
        if from < to {
            let (begin, end) = (toks[from].start, toks[to - 1].end);
            let name = &turn.text[begin..end];
            let key = norm_name(name);
            if key.chars().count() >= 2 {
                // strong: English, not the first word of its sentence, not shouted
                let strong = english && !(toks[from].first && to - from == 1) && !all_caps(name);
                let entry = seen.entry(key).or_insert_with(|| Seen {
                    name: name.to_string(),
                    evidence: Vec::new(),
                    total: 0,
                    strong: 0,
                });
                entry.total += 1;
                entry.strong += u32::from(strong);
                if strong && all_caps(&entry.name) {
                    entry.name = name.to_string();
                }
                if entry.evidence.len() < 3 {
                    entry.evidence.push(ev(turn, off, begin, end));
                }
            }
        }
        i = j.max(i + 1);
    }
}

fn speaker_asserts(speaker: &str) -> &'static str {
    match speaker {
        "user" => "user",
        "assistant" => "assistant",
        "machine" => "tool",
        _ => "quoted",
    }
}

fn package_name(raw: &str) -> Option<&str> {
    let name = raw.trim();
    let base = name.rsplit('/').next().unwrap_or(name);
    (!name.is_empty() && !BUILTIN.contains(&base) && !BUILTIN.contains(&name)).then_some(name)
}

/// One import of a package.
struct Import {
    name: String,
    /// Byte span of the statement (the evidence of the fact).
    statement: (usize, usize),
    /// Byte span of the name in it (the evidence of the entity).
    at: (usize, usize),
    confidence: f64,
}

/// The packages a record imports.
fn imports(text: &str) -> Vec<Import> {
    let mut out: Vec<Import> = Vec::new();
    let mut push = |name: regex::Match<'_>, offset: usize, s: usize, e: usize, c: f64| {
        if let Some(n) = package_name(name.as_str()) {
            if !out.iter().any(|have| have.name == n) {
                out.push(Import {
                    name: n.to_string(),
                    statement: (s, e),
                    at: (offset + name.start(), offset + name.end()),
                    confidence: c,
                });
            }
        }
    };
    if let (Some(block), Some(dep)) = (DEPS.as_ref(), DEP.as_ref()) {
        for b in block.captures_iter(text) {
            let Some(inner) = b.get(1) else { continue };
            for d in dep.captures_iter(inner.as_str()) {
                if let (Some(all), Some(name)) = (d.get(0), d.get(1)) {
                    push(
                        name,
                        inner.start(),
                        inner.start() + all.start(),
                        inner.start() + all.end(),
                        C_MANIFEST,
                    );
                }
            }
        }
    }
    if let Some(r) = PY_IMPORT.as_ref() {
        for c in r.captures_iter(text) {
            if let (Some(all), Some(name)) = (c.get(0), c.get(1).or_else(|| c.get(2))) {
                let line = all.as_str();
                let lead = line.len() - line.trim_start().len();
                push(
                    name,
                    0,
                    all.start() + lead,
                    all.start() + line.trim_end().len(),
                    C_IMPORT,
                );
            }
        }
    }
    for r in [JS_IMPORT.as_ref(), RUST_USE.as_ref()]
        .into_iter()
        .flatten()
    {
        for c in r.captures_iter(text) {
            if let (Some(all), Some(name)) = (c.get(0), c.get(1)) {
                let line = all.as_str();
                let lead = line.len() - line.trim_start().len();
                push(name, 0, all.start() + lead, all.end(), C_IMPORT);
            }
        }
    }
    out
}

/// Read a conversation without a model.
#[must_use]
#[allow(clippy::too_many_lines, reason = "one pass per kind of rule, in order")]
pub fn read(turns: &[Turn], gaz: &Gazetteer, project: Option<&Project<'_>>) -> Reading {
    let mut b = Builder::default();
    let mut seen: BTreeMap<String, Seen> = BTreeMap::new();
    let mut facts: Vec<FactDraft> = Vec::new();
    // the project of the conversation is the subject of what its code uses
    let project_at = project.map(|p| match p.entity.and_then(|id| gaz.get(id)) {
        Some(k) => b.slot(format!("id:{}", k.id), || EntityDraft {
            name: k.name.clone(),
            kind: k.kind.clone(),
            known_id: Some(k.id.clone()),
            aliases: Vec::new(),
            description: None,
            evidence: Vec::new(),
            mentions: 0,
        }),
        None => b.slot(format!("n:{}", norm_name(p.name)), || EntityDraft {
            name: p.name.to_string(),
            kind: "project".to_string(),
            known_id: None,
            aliases: Vec::new(),
            description: None,
            evidence: Vec::new(),
            mentions: 0,
        }),
    });
    let mut project_used = false;
    for turn in turns {
        let off = Offsets::new(&turn.text);
        let toks = tokens(&turn.text);
        let taken = gazetteer_pass(&mut b, gaz, turn, &off, &toks);
        let imported = imports(&turn.text);
        if turn.speaker != "machine" {
            let mut spans = pattern_pass(&mut b, gaz, turn, &off);
            // a line of code is not a sentence: its identifiers are no proper names
            spans.extend(imported.iter().map(|i| i.statement));
            capital_pass(&mut seen, turn, &off, &toks, &taken, &spans);
        }
        // an assistant's code is a suggestion until someone runs it (§5.4): no fact from it alone
        if turn.speaker != "assistant" {
            for Import {
                name,
                statement,
                at,
                confidence,
            } in imported
            {
                let place = ev(turn, &off, statement.0, statement.1);
                let tool = b.named(gaz, &name, &name, "tool", ev(turn, &off, at.0, at.1), true);
                let subject = match project_at {
                    Some(i) => {
                        project_used = true;
                        b.found[i].strong = true;
                        if b.found[i].draft.evidence.is_empty() {
                            b.found[i].draft.evidence.push(place.clone());
                            b.found[i].draft.mentions += 1;
                        }
                        Ref::New(i)
                    }
                    None => Ref::User,
                };
                facts.push(FactDraft {
                    subject,
                    predicate: "uses".to_string(),
                    object_text: name,
                    object: Some(Ref::New(tool)),
                    negated: false,
                    valid_from: None,
                    precision: "unknown".to_string(),
                    valid_to: None,
                    cue: "none".to_string(),
                    confidence,
                    asserted_by: speaker_asserts(&turn.speaker).to_string(),
                    evidence: vec![place],
                });
            }
        }
    }
    // the project path: the session ran in that folder
    if let (Some(p), Some(i), Some(first)) = (project, project_at, turns.first()) {
        if let Some(path) = p.path.filter(|s| !s.trim().is_empty()) {
            let place = Evidence {
                record_id: first.id.clone(),
                quote_start: None,
                quote_end: None,
            };
            project_used = true;
            b.found[i].strong = true;
            if b.found[i].draft.evidence.is_empty() {
                b.found[i].draft.evidence.push(place.clone());
                b.found[i].draft.mentions += 1;
            }
            facts.push(FactDraft {
                subject: Ref::New(i),
                predicate: "located_in".to_string(),
                object_text: path.to_string(),
                object: None,
                negated: false,
                valid_from: None,
                precision: "unknown".to_string(),
                valid_to: None,
                cue: "none".to_string(),
                confidence: C_PATH,
                asserted_by: "tool".to_string(),
                evidence: vec![place],
            });
        }
    }
    let _ = project_used;
    // proper names: English ones named mid-sentence, others only when repeated
    for (key, s) in seen {
        if !(s.strong >= 1 || s.total >= DE_MIN_MENTIONS)
            || b.by_key.contains_key(&format!("n:{key}"))
        {
            continue;
        }
        if gaz.find(&norm_text(&s.name)).is_some() {
            continue;
        }
        let kind = guess_kind(&s.name);
        let i = b.slot(format!("n:{key}"), || EntityDraft {
            name: s.name.clone(),
            kind: kind.to_string(),
            known_id: None,
            aliases: Vec::new(),
            description: None,
            evidence: s.evidence.clone(),
            mentions: s.total,
        });
        b.found[i].strong = true;
    }
    // drop what has no place in a record, keep the most named new ones, and renumber the references
    let mut order: Vec<usize> = (0..b.found.len())
        .filter(|i| !b.found[*i].draft.evidence.is_empty())
        .collect();
    let mut new: Vec<usize> = order
        .iter()
        .copied()
        .filter(|i| b.found[*i].draft.known_id.is_none())
        .collect();
    let mut warnings = Vec::new();
    if new.len() > MAX_NEW {
        let referenced = |i: usize| {
            facts
                .iter()
                .any(|f| f.subject == Ref::New(i) || f.object == Some(Ref::New(i)))
        };
        new.sort_by_key(|i| {
            (
                !referenced(*i),
                std::cmp::Reverse(b.found[*i].draft.mentions),
                *i,
            )
        });
        let cut: Vec<usize> = new.split_off(MAX_NEW);
        warnings.push(format!(
            "{} new names over the limit of {MAX_NEW} left out",
            cut.len()
        ));
        order.retain(|i| !cut.contains(i));
    }
    let place: HashMap<usize, usize> = order.iter().enumerate().map(|(n, i)| (*i, n)).collect();
    let remap = |r: &Ref| match r {
        Ref::New(i) => place.get(i).map(|n| Ref::New(*n)),
        other => Some(other.clone()),
    };
    let facts = facts
        .into_iter()
        .filter_map(|mut f| {
            f.subject = remap(&f.subject)?;
            f.object = match &f.object {
                Some(o) => Some(remap(o)?),
                None => None,
            };
            Some(f)
        })
        .collect();
    let mut drafts: Vec<Option<EntityDraft>> = b.found.into_iter().map(|f| Some(f.draft)).collect();
    Reading {
        entities: order.iter().filter_map(|i| drafts[*i].take()).collect(),
        facts,
        carry_summary: String::new(),
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(n: i64, speaker: &str, text: &str) -> Turn {
        Turn {
            id: format!("rec_{n:026}"),
            num: n,
            speaker: speaker.to_string(),
            text: text.to_string(),
            created_at: n * 60_000,
            sealed_at: n * 60_000,
            lang: None,
        }
    }

    fn quote(turns: &[Turn], e: &Evidence) -> String {
        let t = turns.iter().find(|t| t.id == e.record_id).unwrap();
        let (s, z) = (
            usize::try_from(e.quote_start.unwrap()).unwrap(),
            usize::try_from(e.quote_end.unwrap()).unwrap(),
        );
        t.text.chars().skip(s).take(z - s).collect()
    }

    fn names(r: &Reading) -> Vec<(&str, &str)> {
        r.entities
            .iter()
            .map(|e| (e.name.as_str(), e.kind.as_str()))
            .collect()
    }

    #[test]
    fn patterns_find_paths_urls_handles_and_versions_with_exact_offsets() {
        let turns = vec![
            turn(
                1,
                "user",
                "schau dir «~/code/drift/src/main.rs» an, läuft mit blender 4.2 – frag @lena_k",
            ),
            turn(
                2,
                "assistant",
                "See https://docs.example.org/guide. Then edit render.py and config.toml.",
            ),
            turn(3, "machine", "/usr/lib/a/b.so\n/usr/lib/a/c.so"),
        ];
        let r = read(&turns, &Gazetteer::default(), None);
        let n = names(&r);
        assert!(n.contains(&("~/code/drift/src/main.rs", "file")), "{n:?}");
        assert!(n.contains(&("blender", "tool")));
        assert!(n.contains(&("@lena_k", "person")));
        assert!(n.contains(&("https://docs.example.org/guide", "file")));
        assert!(n.contains(&("render.py", "file")) && n.contains(&("config.toml", "file")));
        assert!(
            !n.iter().any(|(name, _)| name.contains(".so")),
            "tool output is not searched for patterns"
        );
        let blender = r.entities.iter().find(|e| e.name == "blender").unwrap();
        assert_eq!(blender.aliases, vec!["blender 4.2"]);
        // offsets are characters, not bytes (the text has umlauts and guillemets before the quote)
        for e in &r.entities {
            let q = quote(&turns, &e.evidence[0]);
            assert!(q == e.name || e.aliases.contains(&q), "{q} for {}", e.name);
        }
        assert!(r.facts.is_empty(), "no facts without a rule for them");
    }

    #[test]
    fn known_names_are_found_at_word_borders_and_keep_their_entity() {
        let mut gaz = Gazetteer::default();
        gaz.add(&Known {
            id: "ent_TAURI".into(),
            name: "Tauri".into(),
            kind: "tool".into(),
            aliases: vec!["tauri 2".into()],
            description: None,
            by_user: false,
        });
        let turns = vec![
            turn(
                1,
                "user",
                "wir bauen das mit tauri 2, nicht mit electron. tauri v2 ist kleiner",
            ),
            turn(2, "user", "restauriert wird nichts"),
        ];
        let r = read(&turns, &gaz, None);
        let t = r
            .entities
            .iter()
            .find(|e| e.known_id.as_deref() == Some("ent_TAURI"))
            .unwrap();
        assert_eq!(t.name, "Tauri");
        assert_eq!(t.mentions, 2, "'restauriert' is not Tauri");
        assert_eq!(
            t.aliases,
            vec!["tauri v2"],
            "a spelling it has is no new alias: {:?}",
            t.aliases
        );
        assert_eq!(quote(&turns, &t.evidence[0]), "tauri 2");
    }

    #[test]
    fn proper_names_english_mid_sentence_german_only_when_repeated() {
        let en = vec![turn(
            1,
            "user",
            "Yesterday we talked to Meridian Labs about the shoot. The contract with Meridian Labs is signed. Great news",
        )];
        let r = read(&en, &Gazetteer::default(), None);
        assert_eq!(names(&r), vec![("Meridian Labs", "concept")]);
        assert_eq!(r.entities[0].mentions, 2);
        // German: every noun is capitalised; one or two mentions are not enough
        let de = vec![
            turn(
                1,
                "user",
                "ich habe das Angebot an die Firma Nordlicht geschickt und warte auf Antwort",
            ),
            turn(
                2,
                "user",
                "die Firma Nordlicht hat noch nicht geantwortet, obwohl Nordlicht es eilig hatte",
            ),
        ];
        let r = read(&de, &Gazetteer::default(), None);
        assert_eq!(
            names(&r),
            vec![("Nordlicht", "concept")],
            "three mentions of Nordlicht, two of Firma"
        );
        let org = vec![turn(
            1,
            "user",
            "I signed with Aurora Films GmbH and it went well with Aurora Films GmbH",
        )];
        assert_eq!(
            names(&read(&org, &Gazetteer::default(), None)),
            vec![("Aurora Films GmbH", "company")]
        );
    }

    #[test]
    fn rule_facts_uses_from_imports_and_manifest_located_in_from_the_project_path() {
        let turns = vec![
            turn(1, "user", "hier ist der fehler:\nimport numpy as np\nfrom pandas import DataFrame\nimport os"),
            turn(2, "assistant", "Try this:\nimport polars"),
            turn(
                3,
                "machine",
                "{\n  \"name\": \"drift\",\n  \"dependencies\": {\n    \"react\": \"^19.0.0\",\n    \"@tauri-apps/api\": \"^2.1.0\"\n  }\n}",
            ),
            turn(4, "user", "use serde_json::Value;\nconst x = require('lodash/fp')"),
        ];
        let p = Project {
            name: "drift-film",
            path: Some("/Users/lena/code/drift-film"),
            entity: None,
        };
        let r = read(&turns, &Gazetteer::default(), Some(&p));
        let project = r
            .entities
            .iter()
            .position(|e| e.name == "drift-film" && e.kind == "project")
            .unwrap();
        let uses: Vec<(&str, f64, &str)> = r
            .facts
            .iter()
            .filter(|f| f.predicate == "uses")
            .map(|f| (f.object_text.as_str(), f.confidence, f.asserted_by.as_str()))
            .collect();
        assert_eq!(
            uses,
            vec![
                ("numpy", C_IMPORT, "user"),
                ("pandas", C_IMPORT, "user"),
                ("react", C_MANIFEST, "tool"),
                ("@tauri-apps/api", C_MANIFEST, "tool"),
                ("lodash", C_IMPORT, "user"),
                ("serde_json", C_IMPORT, "user"),
            ],
            "no stdlib, nothing the assistant only suggested"
        );
        for f in &r.facts {
            assert_eq!(f.subject, Ref::New(project));
            assert_eq!(f.cue, "none");
        }
        let numpy = r.facts.iter().find(|f| f.object_text == "numpy").unwrap();
        assert_eq!(quote(&turns, &numpy.evidence[0]), "import numpy as np");
        let Some(Ref::New(tool)) = numpy.object else {
            panic!("object entity")
        };
        assert_eq!(
            (
                r.entities[tool].name.as_str(),
                r.entities[tool].kind.as_str()
            ),
            ("numpy", "tool")
        );
        let located = r
            .facts
            .iter()
            .find(|f| f.predicate == "located_in")
            .unwrap();
        assert_eq!(located.object_text, "/Users/lena/code/drift-film");
        assert_eq!(located.evidence[0].record_id, turns[0].id);
        assert_eq!(located.evidence[0].quote_start, None);
        // without a project the person is the subject and there is no path fact
        let r = read(&turns[..1], &Gazetteer::default(), None);
        assert!(r
            .facts
            .iter()
            .all(|f| f.subject == Ref::User && f.predicate == "uses"));
        assert_eq!(r.facts.len(), 2);
    }
}
