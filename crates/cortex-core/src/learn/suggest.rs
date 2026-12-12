//! Cards from the record (15 A4): proposals made from a Hub note, a lesson, a reader highlight, an
//! entity or a record/conversation, never cards on their own. Every proposal carries an evidence
//! quote that is verbatim in its source (test 10), passes the quality rules (test 11: one fact,
//! no yes/no question, answer of at most 25 words — shortened or dropped —, no answer given away
//! in the question) and the duplicate check (test 12: similarity > 0.92 to an existing note →
//! a merge proposal instead of a new card). Proposals stay inert until accepted (test 13).
//!
//! Two ways make the candidates: the No-AI rules here (definitions "X is Y", bold terms and
//! key terms as cloze, lesson → "situation → rule", entity → definition from its most confident
//! fact), and, when a model is set up, a model call through `llm::call` whose answer goes through
//! exactly the same checks.

use super::store::{self, NewNote};
use super::template::strip_html;
use super::{int, invalid, Env};
use crate::embed::{cosine, Embedder};
use crate::{Error, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};

/// Most words of an answer (15 A4).
pub const MAX_ANSWER_WORDS: usize = 25;
/// Above this similarity a proposal is a duplicate (15 A4).
pub const DUPLICATE_AT: f32 = 0.92;
/// From this similarity on a candidate is the same card as one the record holds: it is not offered
/// at all, not even as a merge (D-090, critic round 2 G5: "duplicate · 100 %" with "Merge").
pub const SAME_AT: f32 = 0.995;

/// A candidate card before the checks.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Candidate {
    /// `basic`, `cloze`, `definition`, `lesson`.
    pub note_type: String,
    /// Field values in the note type's order.
    pub fields: Vec<String>,
    /// Evidence, verbatim in the source.
    pub quote: String,
}

/// A source to make cards from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// `note`, `lesson`, `highlight`, `entity`, `record`, `conversation`.
    pub kind: String,
    /// Its id.
    pub id: String,
}

impl Source {
    /// From `note:note_…` or a bare id (the prefix tells the kind).
    pub fn parse(s: &str) -> Result<Self> {
        let s = s.trim();
        let (kind, id) = match s.split_once(':') {
            Some((k, id)) => (k.to_string(), id.to_string()),
            None => {
                let k = match s.split('_').next().unwrap_or_default() {
                    "note" => "note",
                    "les" => "lesson",
                    "hl" => "highlight",
                    "ent" => "entity",
                    "rec" => "record",
                    "conv" => "conversation",
                    _ => return Err(invalid(format!("unknown source {s}"))),
                };
                (k.to_string(), s.to_string())
            }
        };
        if !matches!(
            kind.as_str(),
            "note" | "lesson" | "highlight" | "entity" | "record" | "conversation"
        ) {
            return Err(invalid(format!("cards are made from notes, lessons, highlights, entities, records or conversations, not {kind}")));
        }
        Ok(Self { kind, id })
    }
}

/// The text a source offers (and its quote must come from).
pub fn source_text(conn: &Connection, src: &Source) -> Result<String> {
    let one = |sql: &str| -> Result<Option<String>> {
        Ok(conn.query_row(sql, [&src.id], |r| r.get(0)).optional()?)
    };
    let t = match src.kind.as_str() {
        "note" => one("SELECT body_md FROM notes WHERE id = ?1")?,
        "lesson" => one(
            "SELECT trim(rule || char(10) || applies_when || char(10) || mistake || char(10) || correction)
             FROM lessons WHERE id = ?1 AND status = 'active'",
        )?,
        "highlight" => one(
            "SELECT r.text FROM highlights h JOIN records r ON r.id = h.record_id WHERE h.id = ?1",
        )?,
        "entity" => one(
            "SELECT coalesce(e.summary, '') || char(10) || coalesce((SELECT group_concat(object_text, char(10))
               FROM facts f WHERE f.subject_entity_id = e.id AND f.status = 'active'), '')
             FROM entities e WHERE e.id = ?1",
        )?,
        "record" => one("SELECT text FROM records WHERE id = ?1 AND hidden = 0")?,
        "conversation" => one(
            "SELECT group_concat(text, char(10)) FROM (SELECT text FROM records
             WHERE conversation_id = ?1 AND hidden = 0 AND is_current = 1 ORDER BY position)",
        )?,
        _ => None,
    };
    t.ok_or_else(|| Error::NotFound(format!("{} {}", src.kind, src.id)))
}

// ---------------------------------------------------------------- text helpers

/// Sentences of a (markdown) text, markup removed but wording kept verbatim.
#[must_use]
pub fn sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line
            .trim()
            .trim_start_matches(['#', '>', '-', '*', '+'])
            .trim();
        if line.is_empty() || line.starts_with("```") || line.starts_with('|') {
            continue;
        }
        let mut cur = String::new();
        let cs: Vec<char> = line.chars().collect();
        for (i, c) in cs.iter().enumerate() {
            cur.push(*c);
            let end = matches!(c, '.' | '!' | '?')
                && cs.get(i + 1).is_none_or(|n| n.is_whitespace())
                && !cur
                    .trim_end_matches('.')
                    .ends_with(|ch: char| ch.is_ascii_digit());
            if end {
                let s = cur.trim().to_string();
                if !s.is_empty() {
                    out.push(s);
                }
                cur.clear();
            }
        }
        let s = cur.trim().to_string();
        if !s.is_empty() {
            out.push(s);
        }
    }
    out
}

fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn word_count(s: &str) -> usize {
    strip_html(s).split_whitespace().count()
}

/// Whitespace-normalized, for "is the quote verbatim in the source".
fn norm(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Remove markdown emphasis but keep the words.
fn unmark(s: &str) -> String {
    s.replace("**", "").replace("__", "").replace('`', "")
}

const YES_NO: &[&str] = &[
    "is", "are", "was", "were", "do", "does", "did", "can", "could", "will", "would", "should",
    "has", "have", "had", "may", "must", "shall", "ist", "sind", "war", "hat", "haben", "kann",
    "können", "wird", "soll", "gibt",
];

// ---------------------------------------------------------------- quality rules

/// What the checks did with a candidate.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Checked {
    /// The candidate after shortening.
    pub card: Candidate,
    /// Rules passed / what was changed.
    pub notes: Vec<String>,
}

/// Why a candidate was dropped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Dropped {
    /// The rule.
    pub rule: &'static str,
    /// Question or text of the candidate.
    pub text: String,
}

/// Shorten an answer to at most 25 words at a clause boundary, if that keeps it meaningful.
fn shorten(answer: &str) -> Option<String> {
    let plain = unmark(answer);
    for sep in [
        ";",
        " – ",
        " - ",
        ", which",
        ", where",
        ", because",
        ", so",
        " (",
        ", ",
    ] {
        if let Some(p) = plain.find(sep) {
            let head = plain[..p]
                .trim()
                .trim_end_matches([',', ';', ':'])
                .to_string();
            let n = head.split_whitespace().count();
            if (2..=MAX_ANSWER_WORDS).contains(&n) {
                return Some(head);
            }
        }
    }
    None
}

/// Apply the quality rules of 15 A4 to a candidate whose quote must lie in `source`.
pub fn check(c: &Candidate, source: &str) -> std::result::Result<Checked, Dropped> {
    let mut card = c.clone();
    let mut notes = Vec::new();
    let drop = |rule: &'static str| Dropped {
        rule,
        text: strip_html(c.fields.first().map_or("", String::as_str)),
    };
    // evidence: verbatim in the source
    // verbatim: the same words in the same order (markdown emphasis aside)
    if c.quote.trim().is_empty() || !norm(&unmark(source)).contains(&norm(&unmark(&c.quote))) {
        return Err(drop("quote_not_in_source"));
    }
    notes.push("quote verbatim in source".into());
    match c.note_type.as_str() {
        "cloze" => {
            let text = c.fields.first().cloned().unwrap_or_default();
            let nums = super::template::cloze_numbers(&text);
            if nums.len() != 1 {
                return Err(drop("one_fact_per_card"));
            }
            let answer = super::template::cloze_answers(&text, 1);
            if answer.trim().is_empty() {
                return Err(drop("empty_answer"));
            }
            if word_count(&answer) > MAX_ANSWER_WORDS {
                return Err(drop("answer_too_long"));
            }
            // the hidden words must not stand elsewhere in the text
            let shown = super::template::render_cloze(&text, 1, false);
            let shown_words = words(&strip_html(&shown));
            let hidden: Vec<String> = words(&answer)
                .into_iter()
                .filter(|w| w.len() >= 4)
                .collect();
            if !hidden.is_empty() && hidden.iter().all(|w| shown_words.contains(w)) {
                return Err(drop("question_gives_answer_away"));
            }
        }
        _ => {
            let q = strip_html(c.fields.first().map_or("", String::as_str));
            let a = strip_html(c.fields.get(1).map_or("", String::as_str));
            if q.split_whitespace().count() < 1 || a.trim().is_empty() {
                return Err(drop("unclear_question"));
            }
            let first = q
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .to_lowercase();
            if q.trim_end().ends_with('?') && YES_NO.contains(&first.as_str()) {
                return Err(drop("yes_no_question"));
            }
            let is_list = a
                .lines()
                .filter(|l| l.trim_start().starts_with('-'))
                .count()
                >= 2;
            if !is_list && sentences(&a).len() > 1 {
                return Err(drop("one_fact_per_card"));
            }
            if !is_list && word_count(&a) > MAX_ANSWER_WORDS {
                match shorten(&a) {
                    Some(s) => {
                        notes.push(format!("answer shortened from {} words", word_count(&a)));
                        if let Some(f) = card.fields.get_mut(1) {
                            *f = s;
                        }
                    }
                    None => return Err(drop("answer_too_long")),
                }
            }
            let a2 = strip_html(card.fields.get(1).map_or("", String::as_str));
            let qw = words(&q);
            let key: Vec<String> = words(&a2).into_iter().filter(|w| w.len() >= 4).collect();
            if !key.is_empty() && key.iter().all(|w| qw.contains(w)) {
                return Err(drop("question_gives_answer_away"));
            }
        }
    }
    notes.push("one fact, no yes/no question, answer within 25 words".into());
    Ok(Checked { card, notes })
}

// ---------------------------------------------------------------- similarity

/// Character-trigram vector of a text (the No-AI stand-in for an embedding).
fn trigrams(s: &str) -> std::collections::HashMap<[char; 3], f32> {
    let t: Vec<char> = format!("  {}  ", norm(&strip_html(s)).to_lowercase())
        .chars()
        .collect();
    let mut m = std::collections::HashMap::new();
    for w in t.windows(3) {
        *m.entry([w[0], w[1], w[2]]).or_insert(0.0) += 1.0;
    }
    m
}

/// Similarity of two card texts: cosine of their embeddings when an embedder on this Mac is
/// given, else of their character trigrams.
#[must_use]
pub fn similarity(a: &str, b: &str, embedder: Option<&dyn Embedder>) -> f32 {
    if let Some(e) = embedder.filter(|e| !e.is_remote()) {
        if let Ok(v) = e.embed(&[strip_html(a), strip_html(b)]) {
            if let [x, y] = v.as_slice() {
                return cosine(x, y).clamp(-1.0, 1.0);
            }
        }
    }
    let (x, y) = (trigrams(a), trigrams(b));
    let dot: f32 = x
        .iter()
        .map(|(k, v)| v * y.get(k).copied().unwrap_or(0.0))
        .sum();
    let n = |m: &std::collections::HashMap<[char; 3], f32>| {
        m.values().map(|v| v * v).sum::<f32>().sqrt()
    };
    let d = n(&x) * n(&y);
    if d == 0.0 {
        0.0
    } else {
        // rounding can carry a cosine a hair past 1
        (dot / d).clamp(-1.0, 1.0)
    }
}

/// The text of a card note used for the duplicate check (its fields, cloze opened).
fn note_text(fields: &[String]) -> String {
    let mut parts = Vec::new();
    for f in fields {
        let open = super::template::render_cloze(f, usize::MAX, true);
        let t = strip_html(&open);
        if !t.is_empty() {
            parts.push(t);
        }
    }
    parts.join(" ")
}

/// The most similar existing (accepted or open) note in the record, if above [`DUPLICATE_AT`].
fn duplicate_of(
    conn: &Connection,
    fields: &[String],
    embedder: Option<&dyn Embedder>,
) -> Result<Option<(String, f32)>> {
    let me = note_text(fields);
    let mut st = conn.prepare(
        "SELECT id, fields_json FROM card_notes WHERE rejected_at IS NULL ORDER BY created_at DESC LIMIT 5000",
    )?;
    let mut rows = st.query([])?;
    let mut best: Option<(String, f32)> = None;
    while let Some(r) = rows.next()? {
        let id: String = r.get(0)?;
        let f: Vec<String> = serde_json::from_str(&r.get::<_, String>(1)?).unwrap_or_default();
        let s = similarity(&me, &note_text(&f), embedder);
        if s > DUPLICATE_AT && best.as_ref().is_none_or(|b| s > b.1) {
            best = Some((id, s));
        }
    }
    Ok(best)
}

// ---------------------------------------------------------------- No-AI candidates

/// A gap card of one content phrase of a sentence (a number with its unit, a named thing, a noun
/// phrase; [`super::phrase::best_gap`]), or none when the sentence holds no good one.
fn cloze_of(sentence: &str) -> Option<String> {
    // a **bold** term the person marked, when it is a content phrase
    if let Some(a) = sentence.find("**") {
        if let Some(b) = sentence[a + 2..].find("**") {
            let term = sentence[a + 2..a + 2 + b].trim();
            let plain = unmark(sentence);
            if super::phrase::kind_of(term).is_some()
                && super::phrase::card_sentence(&plain)
                && plain.matches(term).count() == 1
            {
                let s = format!(
                    "{}{{{{c1::{}}}}}{}",
                    &sentence[..a],
                    term,
                    &sentence[a + 2 + b + 2..]
                );
                return Some(unmark(&s));
            }
        }
    }
    let plain = unmark(sentence);
    let p = super::phrase::best_gap(&plain)?;
    Some(super::phrase::cloze(&plain, &p))
}

/// "X is a/the Y" → ("What is X?", Y) when X is a content phrase ([`super::phrase::definition`]).
fn definition_of(sentence: &str) -> Option<(String, String)> {
    super::phrase::definition(&unmark(sentence))
}

/// A sentence of talk rather than a fact to learn ([`super::phrase::is_talk`]).
fn is_talk(sentence: &str) -> bool {
    super::phrase::is_talk(sentence)
}

/// No-AI candidates from a source.
pub fn candidates(conn: &Connection, src: &Source, count: usize) -> Result<Vec<Candidate>> {
    let text = source_text(conn, src)?;
    let mut out = Vec::new();
    match src.kind.as_str() {
        "lesson" => {
            let (rule, when, mistake, correction): (String, String, String, String) = conn
                .query_row(
                    "SELECT rule, applies_when, mistake, correction FROM lessons WHERE id = ?1",
                    [&src.id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )?;
            let situation = if when.trim().is_empty() {
                mistake
            } else {
                when
            };
            if !situation.trim().is_empty() && !rule.trim().is_empty() {
                out.push(Candidate {
                    note_type: "lesson".into(),
                    fields: vec![situation, rule.clone(), correction],
                    quote: rule,
                });
            }
        }
        "entity" => {
            let name: String =
                conn.query_row("SELECT name FROM entities WHERE id = ?1", [&src.id], |r| {
                    r.get(0)
                })?;
            let best: Option<String> = conn
                .query_row(
                    "SELECT object_text FROM facts WHERE subject_entity_id = ?1 AND status = 'active' AND negated = 0
                     ORDER BY confidence DESC, recorded_at DESC LIMIT 1",
                    [&src.id],
                    |r| r.get(0),
                )
                .optional()?;
            let def = best.or_else(|| {
                text.lines()
                    .next()
                    .map(str::to_string)
                    .filter(|s| !s.trim().is_empty())
            });
            if let Some(d) = def {
                out.push(Candidate {
                    note_type: "definition".into(),
                    fields: vec![name.clone(), d.clone(), format!("entity:{}", src.id)],
                    quote: d,
                });
            }
        }
        _ => {
            for s in sentences(&text) {
                if out.len() >= count.saturating_mul(3) {
                    break;
                }
                let wc = s.split_whitespace().count();
                if !(4..=60).contains(&wc) || s.ends_with('?') || s.ends_with(':') || is_talk(&s) {
                    continue;
                }
                if let Some((q, a)) = definition_of(&s) {
                    out.push(Candidate {
                        note_type: "basic".into(),
                        fields: vec![q, a],
                        quote: unmark(&s),
                    });
                } else if let Some(c) = cloze_of(&s) {
                    out.push(Candidate {
                        note_type: "cloze".into(),
                        fields: vec![c, String::new()],
                        quote: unmark(&s),
                    });
                }
            }
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------- proposals

/// The outcome of making cards.
#[derive(Debug, Clone, Serialize, Default)]
pub struct Made {
    /// New proposals (`cnt_…`), inert until accepted.
    pub proposals: Vec<String>,
    /// Of these, proposed as a merge with an existing note.
    pub merges: Vec<String>,
    /// Candidates dropped by a rule.
    pub dropped: Vec<Dropped>,
    /// Candidates skipped because the same evidence was proposed before.
    pub seen_before: usize,
    /// Candidates skipped because the record already holds the same card (similarity ≥ [`SAME_AT`]).
    pub already_cards: usize,
    /// Why the model was not asked (the send gate, the mode, the budget), if it was not.
    pub refused: Option<String>,
}

/// Store checked candidates as proposals in `deck_id`.
#[allow(clippy::too_many_arguments, reason = "the parts of one request")]
pub fn propose(
    conn: &Connection,
    src: &Source,
    deck_id: &str,
    found: Vec<Candidate>,
    count: usize,
    made_by: &str,
    embedder: Option<&dyn Embedder>,
    now: i64,
) -> Result<Made> {
    let text = source_text(conn, src)?;
    let mut made = Made::default();
    for c in found {
        if made.proposals.len() >= count {
            break;
        }
        let checked = match check(&c, &text) {
            Ok(k) => k,
            Err(d) => {
                made.dropped.push(d);
                continue;
            }
        };
        let seen: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM card_notes WHERE source_type = ?1 AND source_id = ?2 AND quote = ?3
               AND fields_json = ?4)",
            params![
                src.kind,
                src.id,
                checked.card.quote,
                serde_json::to_string(&checked.card.fields)?
            ],
            |r| r.get(0),
        )?;
        if seen {
            made.seen_before += 1;
            continue;
        }
        let dup = duplicate_of(conn, &checked.card.fields, embedder)?;
        if dup.as_ref().is_some_and(|d| d.1 >= SAME_AT) {
            made.already_cards += 1;
            continue;
        }
        let (id, _) = store::add_note(
            conn,
            &NewNote {
                note_type: checked.card.note_type.clone(),
                deck_id: deck_id.to_string(),
                fields: checked.card.fields.clone(),
                tags: String::new(),
                source: Some((src.kind.clone(), src.id.clone())),
                quote: Some(checked.card.quote.clone()),
                created_by: "ai".into(),
            },
            now,
        )?;
        conn.execute(
            "UPDATE card_notes SET quality_json = ?2, duplicate_of = ?3, similarity = ?4 WHERE id = ?1",
            params![
                id,
                json!({"made_by": made_by, "checks": checked.notes}).to_string(),
                dup.as_ref().map(|d| d.0.clone()),
                dup.as_ref().map(|d| f64::from(d.1))
            ],
        )?;
        if dup.is_some() {
            made.merges.push(id.clone());
        }
        made.proposals.push(id);
    }
    Ok(made)
}

/// Make card proposals from a source without a model (15 A4, the No-AI way). Lessons need the
/// switch "learn my lessons" unless `asked` (the person asked for this very lesson).
#[allow(clippy::too_many_arguments, reason = "the parts of one request")]
pub fn make_cards(
    conn: &Connection,
    env: &Env,
    source: &str,
    deck: &str,
    count: usize,
    asked: bool,
    embedder: Option<&dyn Embedder>,
) -> Result<Made> {
    let src = Source::parse(source)?;
    if src.kind == "lesson" && !asked {
        let on = crate::db::get_setting(conn, super::LESSONS_SETTING)?
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !on {
            return Err(invalid(
                "cards from lessons need the switch \"learn my lessons\"",
            ));
        }
    }
    let deck_id = match store::deck_by_name(conn, deck)? {
        Some(id) => id,
        None if deck.starts_with("dck_") => deck.to_string(),
        None => store::create_deck(conn, deck, env.now)?,
    };
    let count = count.clamp(1, 50);
    let found = candidates(conn, &src, count)?;
    propose(
        conn, &src, &deck_id, found, count, "rules", embedder, env.now,
    )
}

/// The JSON schema a model answers in.
#[must_use]
pub fn model_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["cards"],
        "properties": {"cards": {"type": "array", "items": {
            "type": "object", "additionalProperties": false,
            "required": ["type", "front", "back", "quote"],
            "properties": {
                "type": {"type": "string", "enum": ["basic", "cloze"]},
                "front": {"type": "string"},
                "back": {"type": "string"},
                "quote": {"type": "string"}
            }
        }}}
    })
}

/// The step prompt for the model way.
pub const MODEL_PROMPT: &str = "{{PREAMBLE}}\n\nTask: write flashcards for the user from the records. \
Rules: one piece of information per card; the question has exactly one correct answer; never a yes/no \
question; answers at most 25 words unless a list; the question must not contain the answer; for a cloze \
put the hidden part in {{c1::…}} in \"front\" and leave \"back\" empty; \"quote\" is the sentence of the \
record the card rests on, copied verbatim.";

/// Turn a model's answer into candidates.
#[must_use]
pub fn from_model(answer: &Value) -> Vec<Candidate> {
    answer["cards"]
        .as_array()
        .map(|cs| {
            cs.iter()
                .filter_map(|c| {
                    let kind = c["type"].as_str()?;
                    let front = c["front"].as_str()?.to_string();
                    let back = c["back"].as_str().unwrap_or_default().to_string();
                    Some(Candidate {
                        note_type: if kind == "cloze" { "cloze" } else { "basic" }.into(),
                        fields: vec![front, back],
                        quote: c["quote"].as_str()?.to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Make card proposals from a record or conversation with a model (only when one is set up; the
/// service has none wired, tests use `llm::FakeProvider`). The send gate of `llm::call` decides
/// what may leave; the answer passes the same checks as the No-AI way.
pub fn make_cards_with_model(
    conn: &Connection,
    llm: &crate::llm::Llm<'_>,
    route: &crate::llm::Route<'_>,
    env: &Env,
    source: &str,
    deck: &str,
    count: usize,
) -> Result<Made> {
    use crate::llm::payload::SourceRecord;
    let src = Source::parse(source)?;
    let ids: Vec<String> = match src.kind.as_str() {
        "record" => vec![src.id.clone()],
        "highlight" => conn
            .query_row("SELECT record_id FROM highlights WHERE id = ?1", [&src.id], |r| r.get(0))
            .optional()?
            .into_iter()
            .collect(),
        "conversation" => conn
            .prepare("SELECT id FROM records WHERE conversation_id = ?1 AND is_current = 1 ORDER BY position LIMIT 40")?
            .query_map([&src.id], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?,
        _ => return Err(invalid("the model way reads records, highlights or conversations")),
    };
    let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
    let records = SourceRecord::load(conn, &refs, crate::llm::AiAccess::LocalOnly)?;
    let schema = model_schema();
    let spec = crate::llm::CallSpec::new(
        "make_cards",
        "make_cards.v1",
        "cards.v1",
        MODEL_PROMPT,
        &schema,
        &records,
    );
    let outcome = llm.call(&spec, route)?;
    let refusal = outcome.refusal().map(|r| format!("{r:?}"));
    let Some(res) = outcome.answered() else {
        return Ok(Made {
            refused: Some(refusal.unwrap_or_else(|| "not answered".into())),
            ..Made::default()
        });
    };
    let found: Vec<Candidate> = res
        .parts
        .iter()
        .flat_map(|p| from_model(&p.value))
        .collect();
    let deck_id = match store::deck_by_name(conn, deck)? {
        Some(id) => id,
        None => store::create_deck(conn, deck, env.now)?,
    };
    let model = res
        .parts
        .first()
        .map_or_else(String::new, |p| p.model.clone());
    propose(
        conn,
        &src,
        &deck_id,
        found,
        count.clamp(1, 50),
        &model,
        None,
        env.now,
    )
}

/// Open proposals (newest first), with source chip, quote and duplicate.
pub fn proposals(conn: &Connection, limit: usize) -> Result<Vec<Value>> {
    let mut st = conn.prepare(
        "SELECT n.id, n.note_type_id, d.name, n.fields_json, n.source_type, n.source_id, n.quote,
                n.duplicate_of, n.similarity, n.quality_json, n.created_at
         FROM card_notes n JOIN decks d ON d.id = n.deck_id
         WHERE n.accepted_at IS NULL AND n.rejected_at IS NULL AND coalesce(n.similarity, 0) < 0.995
         ORDER BY n.created_at DESC, n.id LIMIT ?1",
    )?;
    let rows = st
        .query_map([int(limit)], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, Option<String>>(7)?,
                r.get::<_, Option<f64>>(8)?,
                r.get::<_, Option<String>>(9)?,
                r.get::<_, i64>(10)?,
            ))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    for (id, nt, deck, fields, st_, si, quote, dup, sim, quality, at) in rows {
        let fields: Vec<String> = serde_json::from_str(&fields).unwrap_or_default();
        out.push(json!({
            "id": id, "note_type": nt, "deck": deck, "fields": fields,
            "front": if nt == "cloze" { super::template::render_cloze(fields.first().map_or("", String::as_str), 1, false) } else { fields.first().cloned().unwrap_or_default() },
            "back": if nt == "cloze" { super::template::render_cloze(fields.first().map_or("", String::as_str), 1, true) } else { fields.get(1).cloned().unwrap_or_default() },
            "source": store::source_chip(conn, st_.as_deref(), si.as_deref(), at)?,
            "quote": quote, "duplicate_of": dup, "similarity": sim,
            "quality": quality.and_then(|q| serde_json::from_str::<Value>(&q).ok()),
            "created_at": at,
        }));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{cloze_of, definition_of, is_talk};

    #[test]
    fn talk_and_vague_questions_make_no_card() {
        // the assistant's plan and the conversation itself are not facts (critic 8A L6)
        assert!(is_talk("Here is how I would approach the SQLite schema."));
        assert!(is_talk(
            "Mara mentioned the bedtime last time, so it is worth keeping."
        ));
        assert!(is_talk(
            "Then the device database is the truth for the phone."
        ));
        assert!(!is_talk(
            "The merge queue holds at most 64 changes per device."
        ));
        // a subject that names nothing in particular (critic 8A L8)
        assert_eq!(
            definition_of("The risk is mostly in the sleep score."),
            None
        );
        assert_eq!(
            definition_of("A simpler option is to keep the queue."),
            None
        );
        assert_eq!(
            definition_of("The cell membrane is a phospholipid bilayer with proteins."),
            Some((
                "What is the cell membrane?".into(),
                "a phospholipid bilayer with proteins".into()
            ))
        );
        assert!(cloze_of("The merge queue holds at most 64 changes.").is_some());
    }
}
