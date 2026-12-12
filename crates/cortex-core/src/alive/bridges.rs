//! Bridges between distant thoughts (05 §14, sleep task S10): pairs (A, C) that together give a new
//! idea but were never connected — different spaces or at least 120 days apart, and far apart in
//! the graph. They go into the morning brief as "Unconnected thoughts", at most three a day.
//!
//! Similarity is the embedding cosine of the active embedding set when both sides have vectors;
//! without vectors (No AI, no provider) the binary bag-of-words cosine of the recall engine stands
//! in for it, with the same band 0.55–0.85 (`Method::Words` in the run's scope).
//!
//! No AI: the top three by score that share a telling word (no stop or common word, the rarest in the
//! record first; a pair without one is left out), worded "Both talk about *X* and *Y*" with the two shared words of
//! highest c-TF-IDF. With a model the top 20 go to the judge of §14.4; only score ≥ 4 is kept.

use crate::error::{Error, Result};
use crate::ids::new_id;
use crate::llm::payload::SourceRecord;
use crate::llm::{AiAccess, CallSpec, Llm, Route};
use crate::recall::index::{bag, bow_cos};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

const DAY_MS: i64 = 86_400_000;
/// Items kept in memory for one run (spec 20: bounded, never the whole record).
const MAX_ITEMS: usize = 4_000;
const MAX_ANCHORS: usize = 200;
const K: usize = 40;

/// How similarity was measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    /// Embedding cosine of the active set.
    Vectors,
    /// Bag-of-words cosine (no vectors).
    Words,
}

/// One thought that can be one end of a bridge.
#[derive(Debug, Clone)]
pub struct Item {
    /// `direction`, `dead_end`, `note`, `record`.
    pub ty: &'static str,
    /// Its id.
    pub id: String,
    /// Words.
    pub text: String,
    /// Space.
    pub space: Option<String>,
    /// When it was said (UTC ms).
    pub at: i64,
    /// Importance in `[0, 1]`.
    pub importance: f64,
    /// Said or made by the person.
    pub human: bool,
    /// Conversation (records, and directions through their first record).
    pub conv: Option<String>,
    /// Primary folder.
    pub folder: Option<String>,
    bag: HashSet<String>,
    vec: Option<Vec<f32>>,
}

/// A scored candidate pair.
#[derive(Debug, Clone, Serialize)]
pub struct Candidate {
    /// End A (`type`, `id`).
    pub a: (String, String),
    /// End C.
    pub c: (String, String),
    /// The connecting item of a triad.
    pub via: Vec<(String, String)>,
    /// Cosine.
    pub cos: f64,
    /// Score of §14.3.
    pub score: f64,
    /// Graph distance (`None` = unreachable within 3 steps).
    pub dist: Option<u8>,
    /// The two shared words of highest c-TF-IDF.
    pub words: Vec<String>,
    /// Time apart in days.
    pub days_apart: i64,
}

fn avg_vec(
    conn: &Connection,
    set: i64,
    owner_type: &str,
    owner_id: &str,
) -> Result<Option<Vec<f32>>> {
    let mut st = conn.prepare_cached(
        "SELECT v.v_i8, v.scale FROM chunk_vectors v JOIN chunks c ON c.num = v.chunk_num \
          WHERE v.set_id = ?1 AND c.owner_type = ?2 AND c.owner_id = ?3",
    )?;
    let mut acc: Option<Vec<f32>> = None;
    let rows = st.query_map(params![set, owner_type, owner_id], |r| {
        Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, f64>(1)?))
    })?;
    for row in rows {
        let (b, scale) = row?;
        #[allow(clippy::cast_possible_truncation, reason = "a scale factor")]
        let v = crate::embed::dequantize(&b, scale as f32);
        match &mut acc {
            None => acc = Some(v),
            Some(a) if a.len() == v.len() => {
                for (x, y) in a.iter_mut().zip(v) {
                    *x += y;
                }
            }
            Some(_) => {}
        }
    }
    Ok(acc.and_then(|mut v| crate::embed::normalize(&mut v).then_some(v)))
}

fn folder(conn: &Connection, ty: &str, id: &str, conv: Option<&str>) -> Result<Option<String>> {
    if let Some(f) = crate::folders::folder_of(conn, ty, id)? {
        return Ok(Some(f));
    }
    match conv {
        Some(c) => crate::folders::folder_of(conn, "conversation", c),
        None => Ok(None),
    }
}

/// Every thought that can be an end of a bridge (bounded to [`MAX_ITEMS`], most important first).
#[allow(
    clippy::too_many_lines,
    reason = "four kinds of items, read the same way"
)]
pub fn items(conn: &Connection) -> Result<(Vec<Item>, Method)> {
    let set: Option<i64> = conn
        .query_row(
            "SELECT id FROM embedding_sets WHERE status = 'active'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let mut out: Vec<Item> = Vec::new();
    let mut push = |ty: &'static str,
                    id: String,
                    text: String,
                    space: Option<String>,
                    at: i64,
                    importance: f64,
                    human: bool,
                    conv: Option<String>| {
        out.push(Item {
            ty,
            id,
            bag: bag(&text),
            text,
            space,
            at,
            importance,
            human,
            conv,
            folder: None,
            vec: None,
        });
    };
    {
        let mut st = conn.prepare(
            "SELECT d.id, d.statement, d.space_id, d.created_at, d.strength, d.created_by, r.conversation_id \
               FROM directions d LEFT JOIN records r ON r.id = d.first_record_id",
        )?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, f64>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, Option<String>>(6)?,
            ))
        })?;
        for row in rows {
            let (id, text, space, at, s, by, conv) = row?;
            push(
                "direction",
                id,
                text,
                space,
                at,
                s.max(0.6),
                by == "user",
                conv,
            );
        }
        let mut st = conn.prepare(
            "SELECT id, statement || ' ' || reason, space_id, created_at, created_by FROM dead_ends",
        )?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?;
        for row in rows {
            let (id, text, space, at, by) = row?;
            push("dead_end", id, text, space, at, 0.6, by == "user", None);
        }
        let mut st = conn.prepare(
            "SELECT id, title || ' ' || COALESCE(summary, substr(body_md, 1, 400)), space_id, updated_at, \
                    hub_score, created_by FROM notes",
        )?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, f64>(4)?,
                r.get::<_, String>(5)?,
            ))
        })?;
        for row in rows {
            let (id, text, space, at, hub, by) = row?;
            push(
                "note",
                id,
                text,
                space,
                at,
                hub.max(0.6),
                by == "user",
                None,
            );
        }
        let mut st = conn.prepare(
            "SELECT r.id, r.text, r.space_id, r.created_at, r.importance, r.author, r.conversation_id \
               FROM records r LEFT JOIN conversations c ON c.id = r.conversation_id \
              WHERE r.speaker = 'user' AND r.importance >= 0.5 AND r.is_current = 1 AND r.hidden = 0 \
                AND r.sealed_category IS NULL AND COALESCE(c.not_mine, 0) = 0 \
              ORDER BY r.importance DESC, r.created_at DESC LIMIT ?1",
        )?;
        let rows = st.query_map([i64::try_from(MAX_ITEMS).unwrap_or(4000)], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, f64>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, Option<String>>(6)?,
            ))
        })?;
        for row in rows {
            let (id, text, space, at, imp, author, conv) = row?;
            let text: String = text.chars().take(2_000).collect();
            push("record", id, text, space, at, imp, author == "human", conv);
        }
    }
    out.truncate(MAX_ITEMS);
    let mut have_vectors = set.is_some();
    for it in &mut out {
        it.folder = folder(conn, it.ty, &it.id, it.conv.as_deref())?;
        if let Some(set) = set {
            it.vec = avg_vec(conn, set, it.ty, &it.id)?;
            if it.vec.is_none() {
                have_vectors = false;
            }
        }
    }
    let method = if have_vectors && !out.is_empty() {
        Method::Vectors
    } else {
        Method::Words
    };
    Ok((out, method))
}

fn similarity(a: &Item, c: &Item, m: Method) -> f64 {
    match (m, &a.vec, &c.vec) {
        (Method::Vectors, Some(x), Some(y)) => f64::from(crate::embed::cosine(x, y)),
        _ => bow_cos(&a.bag, &c.bag),
    }
}

type Key = (String, String);

/// The neighbourhood graph of §14.2: links, shared entities (record ↔ entity), evidence
/// (object ↔ record) and a direction's first record.
struct Graph {
    adj: HashMap<Key, Vec<Key>>,
}

impl Graph {
    fn load(conn: &Connection) -> Result<Self> {
        let mut adj: HashMap<Key, Vec<Key>> = HashMap::new();
        let mut add = |a: Key, b: Key| {
            adj.entry(a.clone()).or_default().push(b.clone());
            adj.entry(b).or_default().push(a);
        };
        let mut st = conn.prepare("SELECT from_type, from_id, to_type, to_id FROM links")?;
        for r in st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))? {
            let (a, b, c, d): (String, String, String, String) = r?;
            add((a, b), (c, d));
        }
        let mut st = conn.prepare("SELECT entity_id, record_id FROM entity_mentions")?;
        for r in st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))? {
            let (e, rec): (String, String) = r?;
            add(("entity".into(), e), ("record".into(), rec));
        }
        let mut st = conn.prepare(
            "SELECT object_type, object_id, record_id FROM provenance WHERE record_id IS NOT NULL",
        )?;
        for r in st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))? {
            let (t, o, rec): (String, String, String) = r?;
            add((t, o), ("record".into(), rec));
        }
        let mut st = conn.prepare(
            "SELECT id, first_record_id FROM directions WHERE first_record_id IS NOT NULL",
        )?;
        for r in st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))? {
            let (d, rec): (String, String) = r?;
            add(("direction".into(), d), ("record".into(), rec));
        }
        Ok(Self { adj })
    }

    /// Distances up to 3 from `from`.
    fn near(&self, from: &Key) -> HashMap<Key, u8> {
        let mut seen: HashMap<Key, u8> = HashMap::new();
        seen.insert(from.clone(), 0);
        let mut q = VecDeque::from([from.clone()]);
        while let Some(k) = q.pop_front() {
            let d = seen[&k];
            if d >= 3 {
                continue;
            }
            for n in self.adj.get(&k).into_iter().flatten() {
                if !seen.contains_key(n) {
                    seen.insert(n.clone(), d + 1);
                    q.push_back(n.clone());
                }
            }
        }
        seen
    }

    fn weight_links(conn: &Connection) -> Result<HashMap<Key, Vec<(Key, f64)>>> {
        let mut m: HashMap<Key, Vec<(Key, f64)>> = HashMap::new();
        let mut st = conn.prepare(
            "SELECT from_type, from_id, to_type, to_id, weight FROM links WHERE weight >= 0.5",
        )?;
        for r in st.query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })? {
            let (a, b, c, d, w): (String, String, String, String, f64) = r?;
            m.entry((a.clone(), b.clone()))
                .or_default()
                .push(((c.clone(), d.clone()), w));
            m.entry((c, d)).or_default().push(((a, b), w));
        }
        Ok(m)
    }
}

fn shown_pairs(conn: &Connection) -> Result<HashSet<(Key, Key)>> {
    let mut st = conn.prepare("SELECT a_type, a_id, c_type, c_id FROM bridges")?;
    let rows = st.query_map([], |r| {
        Ok((
            (r.get::<_, String>(0)?, r.get::<_, String>(1)?),
            (r.get::<_, String>(2)?, r.get::<_, String>(3)?),
        ))
    })?;
    let mut out = HashSet::new();
    for row in rows {
        let (a, c) = row?;
        out.insert((c.clone(), a.clone()));
        out.insert((a, c));
    }
    Ok(out)
}

/// Common words in English and German that the recall stop list lets through but that say nothing
/// about what two thoughts share ("between", "before", "find", "zwischen", "finden"): never the words
/// of a No-AI bridge (D-087).
const COMMON: &[&str] = &[
    // English
    "about",
    "above",
    "after",
    "again",
    "against",
    "almost",
    "along",
    "already",
    "also",
    "always",
    "among",
    "another",
    "anything",
    "around",
    "away",
    "back",
    "because",
    "become",
    "been",
    "before",
    "begin",
    "behind",
    "being",
    "below",
    "best",
    "better",
    "between",
    "both",
    "bring",
    "call",
    "came",
    "cannot",
    "come",
    "comes",
    "could",
    "days",
    "does",
    "done",
    "down",
    "each",
    "early",
    "either",
    "else",
    "enough",
    "even",
    "ever",
    "every",
    "everything",
    "fine",
    "find",
    "finds",
    "first",
    "found",
    "from",
    "full",
    "gets",
    "give",
    "given",
    "goes",
    "going",
    "gone",
    "good",
    "great",
    "half",
    "have",
    "having",
    "help",
    "here",
    "high",
    "however",
    "idea",
    "into",
    "just",
    "keep",
    "keeps",
    "kind",
    "know",
    "last",
    "late",
    "later",
    "least",
    "less",
    "like",
    "little",
    "long",
    "look",
    "lots",
    "made",
    "make",
    "makes",
    "many",
    "maybe",
    "might",
    "more",
    "most",
    "much",
    "must",
    "need",
    "needs",
    "never",
    "next",
    "nothing",
    "often",
    "once",
    "only",
    "other",
    "over",
    "overnight",
    "part",
    "perhaps",
    "put",
    "quite",
    "rather",
    "really",
    "right",
    "same",
    "seem",
    "seems",
    "should",
    "show",
    "shows",
    "side",
    "since",
    "small",
    "some",
    "something",
    "soon",
    "start",
    "still",
    "such",
    "sure",
    "take",
    "takes",
    "than",
    "that",
    "then",
    "there",
    "these",
    "thing",
    "things",
    "think",
    "this",
    "those",
    "though",
    "through",
    "time",
    "times",
    "today",
    "together",
    "took",
    "toward",
    "towards",
    "under",
    "until",
    "upon",
    "used",
    "uses",
    "using",
    "very",
    "want",
    "wants",
    "week",
    "well",
    "went",
    "were",
    "what",
    "when",
    "where",
    "whether",
    "which",
    "while",
    "will",
    "with",
    "within",
    "without",
    "work",
    "works",
    "would",
    "year",
    "years",
    "yesterday",
    // everyday verbs: they say how, not what
    "remember",
    "remembers",
    "forget",
    "forgets",
    "tried",
    "tries",
    "said",
    "says",
    "tell",
    "told",
    "asked",
    "asks",
    "feel",
    "feels",
    "felt",
    "looks",
    "looked",
    "seemed",
    "started",
    "stopped",
    "trying",
    "wanted",
    "needed",
    "thought",
    "knew",
    "known",
    "getting",
    "making",
    "taking",
    // Deutsch
    "aber",
    "alle",
    "allem",
    "allen",
    "alles",
    "also",
    "andere",
    "anderen",
    "auch",
    "bald",
    "beim",
    "bereits",
    "besser",
    "bevor",
    "bisher",
    "bitte",
    "dabei",
    "dafür",
    "damit",
    "danach",
    "dann",
    "darauf",
    "darum",
    "dass",
    "davon",
    "dazu",
    "denn",
    "deshalb",
    "diese",
    "diesem",
    "diesen",
    "dieser",
    "dieses",
    "doch",
    "dort",
    "durch",
    "eben",
    "eher",
    "eigentlich",
    "einfach",
    "einige",
    "einmal",
    "etwa",
    "etwas",
    "finden",
    "findet",
    "früh",
    "ganz",
    "gehen",
    "geht",
    "gerade",
    "gibt",
    "gleich",
    "gut",
    "haben",
    "hatte",
    "heute",
    "hier",
    "immer",
    "jede",
    "jeden",
    "jeder",
    "jetzt",
    "kann",
    "kein",
    "keine",
    "kommen",
    "kommt",
    "können",
    "machen",
    "macht",
    "mehr",
    "meist",
    "muss",
    "müssen",
    "nach",
    "neben",
    "noch",
    "nur",
    "oben",
    "oder",
    "ohne",
    "schon",
    "sehr",
    "sein",
    "seit",
    "selbst",
    "sich",
    "sind",
    "soll",
    "sollte",
    "später",
    "über",
    "unter",
    "viel",
    "viele",
    "vielleicht",
    "von",
    "vor",
    "vorher",
    "während",
    "wann",
    "warum",
    "weil",
    "weiter",
    "wenig",
    "wenn",
    "werden",
    "wieder",
    "will",
    "wird",
    "wirklich",
    "woche",
    "wohl",
    "würde",
    "zeit",
    "zwischen",
];

/// Is a word one a No-AI bridge may name: a content word of at least four letters, not a common
/// word, not an adverb in "-ly", not a number.
#[must_use]
pub fn telling(word: &str) -> bool {
    let w = word.to_lowercase();
    w.chars().count() >= 4
        && w.chars().any(char::is_alphabetic)
        && !w.chars().all(|c| c.is_ascii_digit())
        && !w.ends_with("ly")
        && !COMMON.contains(&w.as_str())
}

/// A shared word is too common in the record when more than this share of the thoughts use it.
const COMMON_SHARE: f64 = 0.05;

/// The two rarest telling words the pair shares (the items as corpus), as the person wrote them.
/// Empty when they share none: the No-AI path then shows no bridge for the pair.
fn top_words(a: &Item, c: &Item, df: &HashMap<String, usize>, n_docs: usize) -> Vec<String> {
    let mut shared: Vec<(usize, usize, String)> = a
        .bag
        .intersection(&c.bag)
        .filter_map(|w| {
            // the words as the person wrote them, not their stems ("between", not "betwe")
            let word = surface(&a.text, w).unwrap_or_else(|| w.clone());
            let d = *df.get(w).unwrap_or(&0);
            #[allow(clippy::cast_precision_loss, reason = "counts of thoughts")]
            let too_common = n_docs >= 20 && d as f64 / n_docs as f64 > COMMON_SHARE;
            (telling(&word) && !too_common).then(|| (d, usize::MAX - word.chars().count(), word))
        })
        .collect();
    // rarest first, then the longer word, then alphabetically (a stable choice)
    shared.sort();
    shared.into_iter().take(2).map(|(_, _, w)| w).collect()
}

/// The first word of `text` whose stem is `stem_word`, in lower case.
fn surface(text: &str, stem_word: &str) -> Option<String> {
    crate::recall::query::content_tokens(text)
        .into_iter()
        .find(|w| bag(w).contains(stem_word))
        .map(|w| w.to_lowercase())
}

/// Why a pair the search looked at did not become a candidate (the Lab's Candidates view, 13 §2.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Cut {
    /// Similarity outside the band 0.55–0.85.
    Band,
    /// Same space and close in time, or the same conversation or folder.
    Near,
    /// Already linked within two steps in the graph (or the triad's ends are linked).
    Graph,
    /// Shown before.
    Blocked,
    /// The same pair was found twice.
    Duplicate,
}

/// One thought the search looked at (the trace of a run).
#[derive(Debug, Clone)]
pub struct TraceItem {
    /// `direction`, `dead_end`, `note`, `record`.
    pub ty: &'static str,
    /// Its id.
    pub id: String,
    /// When it was said.
    pub at: i64,
    /// Space.
    pub space: Option<String>,
    /// Its first words (at most 160 characters).
    pub text: String,
}

/// One pair the search looked at: indices into [`Trace::items`], its similarity and why it was cut
/// (`None`: it became a candidate). `via` is the connecting item of a triad.
#[derive(Debug, Clone)]
pub struct TracePair {
    /// End A.
    pub a: usize,
    /// End C.
    pub c: usize,
    /// The connecting item (triads).
    pub via: Option<usize>,
    /// Similarity.
    pub cos: f64,
    /// Why it was cut.
    pub cut: Option<Cut>,
}

/// Everything one search looked at, in the order it looked (only filled when asked for).
#[derive(Debug, Clone, Default)]
pub struct Trace {
    /// The thoughts.
    pub items: Vec<TraceItem>,
    /// The anchors (indices into `items`), in the order they were searched from.
    pub anchors: Vec<usize>,
    /// Every pair looked at.
    pub pairs: Vec<TracePair>,
}

/// Candidates of §14.2 with the score of §14.3, best first.
pub fn candidates(conn: &Connection, now: i64) -> Result<(Vec<Candidate>, Method)> {
    candidates_traced(conn, now, None)
}

/// [`candidates`], and when `trace` is given every pair the search looked at, with the reason it was
/// cut (the Lab views Candidates and Hypothesis tree show one such run, 13 §2.3–2.4).
#[allow(
    clippy::too_many_lines,
    reason = "the two ways of §14.2 and the score of §14.3"
)]
pub fn candidates_traced(
    conn: &Connection,
    now: i64,
    mut trace: Option<&mut Trace>,
) -> Result<(Vec<Candidate>, Method)> {
    let (items, method) = items(conn)?;
    if let Some(t) = trace.as_deref_mut() {
        t.items = items
            .iter()
            .map(|it| TraceItem {
                ty: it.ty,
                id: it.id.clone(),
                at: it.at,
                space: it.space.clone(),
                text: it.text.chars().take(160).collect(),
            })
            .collect();
    }
    let mut note = |a: usize, c: usize, via: Option<usize>, cos: f64, cut: Option<Cut>| {
        if let Some(t) = trace.as_deref_mut() {
            t.pairs.push(TracePair {
                a,
                c,
                via,
                cos,
                cut,
            });
        }
    };
    let graph = Graph::load(conn)?;
    let blocked = shown_pairs(conn)?;
    let mut df: HashMap<String, usize> = HashMap::new();
    for it in &items {
        for w in &it.bag {
            *df.entry(w.clone()).or_default() += 1;
        }
    }
    let n_docs = items.len();
    let index: HashMap<Key, usize> = items
        .iter()
        .enumerate()
        .map(|(i, it)| ((it.ty.to_string(), it.id.clone()), i))
        .collect();
    // anchors: open directions, notes, important user records of the last 14 days
    let open: HashSet<String> = {
        let mut st = conn.prepare("SELECT id FROM directions WHERE status = 'open'")?;
        let rows = st.query_map([], |r| r.get::<_, String>(0))?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let mut anchors: Vec<usize> = (0..items.len())
        .filter(|&i| {
            let it = &items[i];
            it.at >= now - 14 * DAY_MS
                && match it.ty {
                    "direction" => open.contains(&it.id),
                    "note" => true,
                    "record" => it.importance >= 0.7,
                    _ => false,
                }
        })
        .collect();
    anchors.sort_by(|&a, &b| items[b].importance.total_cmp(&items[a].importance));
    anchors.truncate(MAX_ANCHORS);
    let anchor_list = anchors.clone();

    let score_of = |a: &Item, c: &Item, cos: f64, dist: Option<u8>| -> f64 {
        let dt = ((a.at - c.at).abs() / DAY_MS) as f64;
        let gap =
            1.0 + 0.3 * f64::from(u8::from(a.space != c.space)) + 0.2 * (1.0 + dt / 30.0).log10();
        let d = if dist.is_none() { 1.0 } else { 0.8 };
        let imp = (a.importance * c.importance).sqrt();
        let human = if a.human && c.human { 1.2 } else { 1.0 };
        cos * gap * d * imp * human
    };
    let far_enough =
        |a: &Item, c: &Item| -> bool { a.space != c.space || (a.at - c.at).abs() >= 120 * DAY_MS };
    let same_place = |a: &Item, c: &Item| -> bool {
        (a.conv.is_some() && a.conv == c.conv) || (a.folder.is_some() && a.folder == c.folder)
    };

    let mut seen_pairs: HashSet<(usize, usize)> = HashSet::new();
    let mut out: Vec<Candidate> = Vec::new();
    for &ai in &anchors {
        let a = &items[ai];
        let near = graph.near(&(a.ty.to_string(), a.id.clone()));
        let mut nn: Vec<(f64, usize)> = (0..items.len())
            .filter(|&j| j != ai)
            .map(|j| (similarity(a, &items[j], method), j))
            .collect();
        nn.sort_by(|x, y| y.0.total_cmp(&x.0).then_with(|| x.1.cmp(&y.1)));
        nn.truncate(K);
        for (cos, ci) in nn {
            let c = &items[ci];
            if !(0.55..=0.85).contains(&cos) {
                note(ai, ci, None, cos, Some(Cut::Band));
                continue;
            }
            if !far_enough(a, c) || same_place(a, c) {
                note(ai, ci, None, cos, Some(Cut::Near));
                continue;
            }
            let key_c = (c.ty.to_string(), c.id.clone());
            let dist = near.get(&key_c).copied();
            if dist.is_some_and(|d| d < 3) {
                note(ai, ci, None, cos, Some(Cut::Graph));
                continue;
            }
            let key_a = (a.ty.to_string(), a.id.clone());
            if blocked.contains(&(key_a.clone(), key_c.clone())) {
                note(ai, ci, None, cos, Some(Cut::Blocked));
                continue;
            }
            let pair = (ai.min(ci), ai.max(ci));
            if !seen_pairs.insert(pair) {
                note(ai, ci, None, cos, Some(Cut::Duplicate));
                continue;
            }
            note(ai, ci, None, cos, None);
            out.push(Candidate {
                a: key_a,
                c: key_c,
                via: Vec::new(),
                cos,
                score: score_of(a, c, cos, dist),
                dist,
                words: top_words(a, c, &df, n_docs),
                days_apart: (a.at - c.at).abs() / DAY_MS,
            });
        }
    }
    // way 2: triads A–B–C over strong links, A and C unlinked and in different spaces
    let strong = Graph::weight_links(conn)?;
    for (b, ends) in &strong {
        for (i, (ka, _)) in ends.iter().enumerate() {
            for (kc, _) in ends.iter().skip(i + 1) {
                let (Some(&ai), Some(&ci)) = (index.get(ka), index.get(kc)) else {
                    continue;
                };
                let (a, c) = (&items[ai], &items[ci]);
                let vi = index.get(b).copied();
                if a.space == c.space || same_place(a, c) {
                    note(ai, ci, vi, 0.0, Some(Cut::Near));
                    continue;
                }
                if strong
                    .get(ka)
                    .is_some_and(|v| v.iter().any(|(k, _)| k == kc))
                {
                    note(ai, ci, vi, 0.0, Some(Cut::Graph));
                    continue;
                }
                if blocked.contains(&(ka.clone(), kc.clone())) {
                    note(ai, ci, vi, 0.0, Some(Cut::Blocked));
                    continue;
                }
                let pair = (ai.min(ci), ai.max(ci));
                if !seen_pairs.insert(pair) {
                    note(ai, ci, vi, 0.0, Some(Cut::Duplicate));
                    continue;
                }
                let cos = similarity(a, c, method);
                note(ai, ci, vi, cos, None);
                out.push(Candidate {
                    a: ka.clone(),
                    c: kc.clone(),
                    via: vec![b.clone()],
                    cos,
                    score: score_of(a, c, cos, Some(2)),
                    dist: Some(2),
                    words: top_words(a, c, &df, n_docs),
                    days_apart: (a.at - c.at).abs() / DAY_MS,
                });
            }
        }
    }
    out.sort_by(|x, y| {
        y.score
            .total_cmp(&x.score)
            .then_with(|| x.a.cmp(&y.a))
            .then_with(|| x.c.cmp(&y.c))
    });
    if let Some(t) = trace {
        t.anchors = anchor_list;
    }
    Ok((out, method))
}

/// A bridge that was stored as shown.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Shown {
    /// `brg_…`
    pub id: String,
    /// The idea in words.
    pub idea: String,
    /// End A.
    pub a: (String, String),
    /// End C.
    pub c: (String, String),
}

/// The share of "Useful" among the last 50 bridges with feedback (`None` without any).
pub fn useful_rate(conn: &Connection) -> Result<Option<f64>> {
    let (n, u): (i64, i64) = conn.query_row(
        "SELECT count(*), COALESCE(sum(status = 'useful'), 0) FROM \
           (SELECT status FROM bridges WHERE status IN ('useful','not_useful') \
             ORDER BY created_at DESC LIMIT 50)",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok((n > 0).then(|| u as f64 / n as f64))
}

fn store(
    conn: &Connection,
    c: &Candidate,
    judge: Option<i64>,
    idea: &str,
    day: &str,
    run: Option<&str>,
    now: i64,
) -> Result<String> {
    let id = new_id("brg");
    let via = (!c.via.is_empty()).then(|| {
        Value::Array(
            c.via
                .iter()
                .map(|(t, i)| json!({"type": t, "id": i}))
                .collect(),
        )
        .to_string()
    });
    conn.execute(
        "INSERT INTO bridges(id, a_type, a_id, c_type, c_id, via, score, judge_score, idea, status, shown_on, run_id, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'shown', ?10, ?11, ?12)",
        params![id, c.a.0, c.a.1, c.c.0, c.c.1, via, c.score, judge, idea, day, run, now],
    )?;
    Ok(id)
}

/// The No-AI sentence of §14.3.
#[must_use]
pub fn no_ai_idea(words: &[String]) -> String {
    match words {
        [x, y, ..] => format!("Both talk about {x} and {y}."),
        [x] => format!("Both talk about {x}."),
        [] => "Both touch the same subject.".into(),
    }
}

/// S10 without a model: the top three candidates become bridges shown today.
pub fn run_no_ai(conn: &Connection, day: &str, run: Option<&str>, now: i64) -> Result<Vec<Shown>> {
    let (cands, _) = candidates(conn, now)?;
    let mut out = Vec::new();
    // a pair that shares no telling word is no bridge without a model (D-087)
    for c in cands.into_iter().filter(|c| !c.words.is_empty()).take(3) {
        let idea = no_ai_idea(&c.words);
        let id = store(conn, &c, None, &idea, day, run, now)?;
        out.push(Shown {
            id,
            idea,
            a: c.a,
            c: c.c,
        });
    }
    Ok(out)
}

/// The judge's schema of §14.4.
#[must_use]
pub fn judge_schema() -> Value {
    json!({
      "$id": "cortex/bridge_judge.v1",
      "type": "object", "required": ["verdicts"],
      "properties": { "verdicts": { "type": "array", "items": {
        "type": "object", "additionalProperties": false,
        "required": ["pair", "score", "idea", "why_nonobvious"],
        "properties": {
          "pair": { "type": "string", "pattern": "^p[0-9]+$" },
          "score": { "type": "integer", "minimum": 1, "maximum": 5 },
          "idea": { "type": "string", "maxLength": 220 },
          "why_nonobvious": { "type": "string", "maxLength": 200 } } } } }
    })
}

/// The judge's prompt of §14.4, verbatim.
pub const JUDGE_PROMPT: &str = "{{PREAMBLE}}

TASK: Each pair shows two thoughts of the same user, A and C, from different areas of life or written far
apart in time, plus the connecting item B if there is one. Judge whether putting A and C together gives the
user a useful, non-obvious idea.

score:
5 – together they suggest a concrete new idea, solution or question the user has not stated anywhere
4 – a clear, useful connection the user would likely want to see
3 – related, but the connection is obvious or only thematic
2 – superficial overlap (same word, different meaning)
1 – unrelated
idea: if score >= 4, one sentence in English describing the new idea, addressed to the user (\"Your
pricing notes for LOOMseven could reuse the tier model you sketched for Fly Planes.\"). Otherwise \"\".
why_nonobvious: one short sentence.

Be strict. Most pairs should get 1–3. Never flatter.

Return {\"verdicts\": [...]}.";

fn text_of(conn: &Connection, (ty, id): &Key) -> Result<Option<SourceRecord>> {
    if ty == "record" {
        return Ok(
            SourceRecord::load(conn, &[id.as_str()], AiAccess::LocalOnly)?
                .into_iter()
                .next(),
        );
    }
    let sql = match ty.as_str() {
        "direction" => "SELECT statement FROM directions WHERE id = ?1",
        "dead_end" => "SELECT statement || ' — ' || reason FROM dead_ends WHERE id = ?1",
        "note" => "SELECT title || ': ' || COALESCE(summary, substr(body_md, 1, 600)) FROM notes WHERE id = ?1",
        _ => return Ok(None),
    };
    let t: Option<String> = conn.query_row(sql, [id], |r| r.get(0)).optional()?;
    Ok(t.map(|t| SourceRecord::derived(id, "user", &t, AiAccess::LocalOnly)))
}

/// S10 with a model: the top 20 go to the judge; score ≥ 4 (only 5 when fewer than 20 % of the last
/// 50 bridges were useful), at most three, become bridges shown today. A refusal of a gate (mode,
/// budget, space rules) falls back to the No-AI path.
pub fn run_judged(
    llm: &Llm<'_>,
    route: &Route<'_>,
    day: &str,
    run: Option<&str>,
    now: i64,
) -> Result<Vec<Shown>> {
    let conn = llm.conn;
    let (cands, _) = candidates(conn, now)?;
    let top: Vec<Candidate> = cands.into_iter().take(20).collect();
    if top.is_empty() {
        return Ok(Vec::new());
    }
    let mut records: Vec<SourceRecord> = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    let mut handle: HashMap<Key, usize> = HashMap::new();
    let mut h = |k: &Key, records: &mut Vec<SourceRecord>| -> Result<Option<usize>> {
        if let Some(&i) = handle.get(k) {
            return Ok(Some(i));
        }
        let Some(rec) = text_of(conn, k)? else {
            return Ok(None);
        };
        records.push(rec);
        handle.insert(k.clone(), records.len());
        Ok(Some(records.len()))
    };
    let mut kept: Vec<(String, Candidate)> = Vec::new();
    for (i, c) in top.into_iter().enumerate() {
        let (Some(a), Some(cc)) = (h(&c.a, &mut records)?, h(&c.c, &mut records)?) else {
            continue;
        };
        let b = match c.via.first() {
            Some(k) => h(k, &mut records)?,
            None => None,
        };
        let pair = format!("p{}", i + 1);
        lines.push(match b {
            Some(b) => format!("{pair}: A = r{a}, C = r{cc}, B = r{b}"),
            None => format!("{pair}: A = r{a}, C = r{cc}"),
        });
        kept.push((pair, c));
    }
    let schema = judge_schema();
    let context = lines.join("\n");
    let spec = CallSpec {
        step: "bridges",
        prompt_version: "bridge_judge.v1",
        schema_version: "bridge_judge.v1",
        system: JUDGE_PROMPT,
        schema: &schema,
        records: &records,
        context: Some(&context),
        task: "Judge each pair.",
        known_persons: &[],
        mixing: crate::llm::call::Mixing::Filter,
        pseudonymize_local: false,
        max_tokens: 2_000,
        max_input_tokens: 60_000,
        temperature: 0.0,
        priority: 60,
        run_id: run,
        job_id: None,
        semantic: None,
    };
    let outcome = llm.call(&spec, route)?;
    let Some(res) = outcome.answered() else {
        return run_no_ai(conn, day, run, now);
    };
    let only_five = useful_rate(conn)?.is_some_and(|r| r < 0.2);
    let min = if only_five { 5 } else { 4 };
    let mut verdicts: Vec<(i64, String, String)> = Vec::new();
    for part in &res.parts {
        for v in part.value["verdicts"].as_array().into_iter().flatten() {
            let score = v["score"].as_i64().unwrap_or(0);
            let idea = v["idea"].as_str().unwrap_or_default().trim().to_string();
            let pair = v["pair"].as_str().unwrap_or_default().to_string();
            if score >= min && !idea.is_empty() {
                verdicts.push((score, pair, idea));
            }
        }
    }
    verdicts.sort_by_key(|v| std::cmp::Reverse(v.0));
    let mut out = Vec::new();
    let mut used = BTreeSet::new();
    for (score, pair, idea) in verdicts {
        if out.len() >= 3 || !used.insert(pair.clone()) {
            continue;
        }
        let Some((_, c)) = kept.iter().find(|(p, _)| *p == pair) else {
            continue;
        };
        let id = store(conn, c, Some(score), &idea, day, run, now)?;
        out.push(Shown {
            id,
            idea,
            a: c.a.clone(),
            c: c.c.clone(),
        });
    }
    Ok(out)
}

/// Feedback of the brief (*Useful* · *Not useful*). Useful links A and C (`relates_to`, by the
/// person, weight 0.7) and, when asked, adds a direction "Combine A and C"; Not useful blocks the
/// pair for good (it stays in `bridges` and is never proposed again).
pub fn feedback(
    conn: &Connection,
    bridge_id: &str,
    useful: bool,
    with_direction: bool,
    now: i64,
) -> Result<Value> {
    let row: Option<(String, String, String, String, String, Option<String>)> = conn
        .query_row(
            "SELECT a_type, a_id, c_type, c_id, status, idea FROM bridges WHERE id = ?1",
            [bridge_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )
        .optional()?;
    let Some((at, ai, ct, ci, _status, idea)) = row else {
        return Err(Error::NotFound(format!("bridge {bridge_id}")));
    };
    conn.execute(
        "UPDATE bridges SET status = ?2 WHERE id = ?1",
        params![bridge_id, if useful { "useful" } else { "not_useful" }],
    )?;
    let mut link = None;
    let mut direction = None;
    if useful {
        let id = new_id("link");
        let n = conn.execute(
            "INSERT OR IGNORE INTO links(id, from_type, from_id, to_type, to_id, rel, weight, origin, meta, created_at, created_by) \
             VALUES (?1, ?2, ?3, ?4, ?5, 'relates_to', 0.7, 'bridge', json_object('bridge', ?6), ?7, 'user')",
            params![id, at, ai, ct, ci, bridge_id, now],
        )?;
        if n > 0 {
            link = Some(id);
        }
        if with_direction {
            let first_seq: i64 = conn.query_row(
                "SELECT COALESCE(max(seq), 0) FROM ledger_entries",
                [],
                |r| r.get(0),
            )?;
            let d = new_id("dir");
            let statement = idea
                .filter(|i| !i.is_empty())
                .unwrap_or_else(|| "Combine these two thoughts.".into());
            conn.execute(
                "INSERT INTO directions(id, statement, kind, first_seq, status, created_at, updated_at, created_by) \
                 VALUES (?1, ?2, 'idea', ?3, 'open', ?4, ?4, 'user')",
                params![d, statement, first_seq, now],
            )?;
            direction = Some(d);
        }
    }
    Ok(
        json!({"id": bridge_id, "status": if useful {"useful"} else {"not_useful"}, "link": link, "direction": direction}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thought(id: &str, text: &str) -> Item {
        Item {
            ty: "direction",
            id: id.into(),
            text: text.into(),
            space: None,
            at: 0,
            importance: 0.8,
            human: true,
            conv: None,
            folder: None,
            bag: bag(text),
            vec: None,
        }
    }

    #[test]
    fn no_ai_bridges_name_rare_content_words_never_common_ones() {
        // stop words, common words (English and German), adverbs in -ly, short words: never
        for w in [
            "between",
            "before",
            "find",
            "evenly",
            "overnight",
            "week",
            "zwischen",
            "finden",
            "über",
            "the",
            "and",
            "2026",
        ] {
            assert!(!telling(w), "{w} is not a telling word");
        }
        assert!(telling("landmarks") && telling("cider") && telling("Gletscher"));
        assert!(!telling("remember"), "an everyday verb");
        // the rarest shared words in the record, as written
        let a = thought(
            "a",
            "Bees remember landmarks to find the shortest route between flowers.",
        );
        let c = thought(
            "c",
            "Delivery vans could remember landmarks to find the shortest route between stops.",
        );
        let mut df: HashMap<String, usize> = HashMap::new();
        for (w, n) in [
            ("landmarks", 2),
            ("shortest", 3),
            ("route", 9),
            ("remember", 30),
        ] {
            for stem in bag(w) {
                df.insert(stem, n);
            }
        }
        let words = top_words(&a, &c, &df, 400);
        assert_eq!(words.len(), 2, "{words:?}");
        assert!(words.contains(&"landmarks".to_string()), "{words:?}");
        assert!(
            !words.iter().any(|w| w == "between" || w == "find"),
            "{words:?}"
        );
        // a word most of the record uses is too common to name
        let mut busy = df.clone();
        for k in a.bag.intersection(&c.bag) {
            busy.insert(k.clone(), 300);
        }
        assert_eq!(top_words(&a, &c, &busy, 400), Vec::<String>::new());
        // two thoughts that share only common words give no words, so no No-AI bridge
        let x = thought("x", "Before the week ends, find time between the meetings.");
        let y = thought(
            "y",
            "Find some time before the week is over, between two calls.",
        );
        assert_eq!(
            top_words(&x, &y, &HashMap::new(), 400),
            Vec::<String>::new()
        );
    }

    #[test]
    fn the_no_ai_sentence() {
        assert_eq!(
            no_ai_idea(&["pricing".into(), "seat".into()]),
            "Both talk about pricing and seat."
        );
        assert_eq!(no_ai_idea(&[]), "Both touch the same subject.");
    }
}
