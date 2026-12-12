//! The model path of the notebook's studio outputs (15 B2, D-081): quiz, mind map, "What is
//! missing?", Compare and the audio script are written by a model when the person has chosen one,
//! and laid out by rules otherwise.
//!
//! Every call goes through `llm::call` like the other memory tasks: mode, space cap, the send gate
//! (redaction, pseudonyms, sealed categories), budget, the answer schema and the **quote check** —
//! each item carries evidence objects `{ "r": "r3", "quote": "…" }`, the call wrapper keeps a piece
//! of evidence only when its quote stands verbatim (or nearly) in the material item it names, and an
//! item without kept evidence is dropped here. A refusal, an empty answer or a provider error hands
//! the output back to the rules, which say so ("Laid out by rules — no model ran").
#![allow(
    clippy::too_many_lines,
    clippy::too_many_arguments,
    reason = "a prompt, a schema and its mapping read best in one place"
)]

use super::chat::who;
use super::studio::{
    cap_first, gaps, item, AudioOptions, Ctx, Doc, MindMap, MindNode, Quiz, QuizQuestion, Research,
    Script, ScriptLine, Section, VoicePlan,
};
use super::text::Notes;
use crate::error::Result;
use crate::llm::call::{CallSpec, Mixing, Outcome};
use crate::llm::mode::AiAccess;
use crate::llm::payload::SourceRecord;
use crate::llm::validate::find_quote;
use crate::recall::ask::AskModel;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// Prompt version of all notebook studio prompts.
pub const PROMPT_VERSION: &str = "notebook_studio.v1";
/// Schema version of all notebook studio answers.
pub const SCHEMA_VERSION: &str = "notebook_studio.v1";
/// Material items in one call (the built-in model reads 8,192 tokens).
pub const MAX_ITEMS: usize = 14;
/// Characters of one material item.
const ITEM_CHARS: usize = 700;

/// How an output was made, kept in its body as `made`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Made {
    /// `model` or `rules`.
    pub by: String,
    /// The model that wrote it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Plain words for the person: why no model ran, or how many items were dropped.
    pub note: String,
}

impl Made {
    /// Laid out by rules, with the reason.
    #[must_use]
    pub fn rules(why: Option<&str>) -> Self {
        let note = match why {
            Some(w) if !w.is_empty() => format!("Laid out by rules \u{2014} no model ran ({w})."),
            _ => "Laid out by rules \u{2014} no model ran.".into(),
        };
        Self {
            by: "rules".into(),
            model: None,
            note,
        }
    }

    fn model(model: &str, dropped: u32) -> Self {
        let mut note = format!("Written by {model} from the sources; every line has its source.");
        if dropped > 0 {
            note.push_str(&format!(
                " {dropped} item{} without a matching quote dropped.",
                if dropped == 1 { "" } else { "s" }
            ));
        }
        Self {
            by: "model".into(),
            model: Some(model.into()),
            note,
        }
    }
}

/// A validated answer and what it needs to turn evidence into footnotes.
pub struct Called {
    /// The JSON (names put back, quotes checked).
    pub value: Value,
    /// The model that answered.
    pub model: String,
    /// Material items the gate held back.
    pub withheld: u32,
    /// Handle (`r3`) → material index.
    sent: HashMap<String, usize>,
}

/// The material of a call: (passage, its most central sentence).
pub type Material = Vec<(usize, usize)>;

/// The most central passages of `scope` (one sentence each), best first.
#[must_use]
pub fn material(ctx: &Ctx, scope: &[usize], max: usize) -> Material {
    let mut out = Vec::new();
    let mut used = HashSet::new();
    for s in ctx.central(scope) {
        let p = ctx.ix.sents[s].p;
        if used.insert(p) {
            out.push((p, s));
            if out.len() >= max {
                return out;
            }
        }
    }
    // passages that only ask (no statement to rank) come last, with their first sentence
    for s in scope {
        let p = ctx.ix.sents[*s].p;
        if used.insert(p) {
            out.push((p, *s));
            if out.len() >= max {
                break;
            }
        }
    }
    out
}

/// The material of "What is missing?", in time order (so "a later item answers it" can be judged).
#[must_use]
pub fn gaps_material(ctx: &Ctx) -> Material {
    let mut mat = material_with_questions(ctx, MAX_ITEMS);
    mat.sort_by_key(|(p, _)| (ctx.ix.passages[*p].at, *p));
    mat
}

/// The material for "What is missing?": the person's questions first (up to half), then the most
/// central passages.
fn material_with_questions(ctx: &Ctx, max: usize) -> Material {
    let mut out: Material = Vec::new();
    let mut used = HashSet::new();
    for s in 0..ctx.ix.sents.len() {
        let pass = ctx.ix.passage(s);
        if super::text::is_question(ctx.ix.text(s))
            && pass.speaker.as_deref() == Some("user")
            && !is_offer(ctx.ix.text(s))
            && used.insert(ctx.ix.sents[s].p)
        {
            let p = ctx.ix.sents[s].p;
            out.push((p, s));
            // the assistant's reply that follows in the same source (after tool lines, if any), so an
            // answered question can be seen as such
            let reply = (p + 1..(p + 4).min(ctx.ix.passages.len())).find(|n| {
                let q = &ctx.ix.passages[*n];
                q.source_id == pass.source_id && q.speaker.as_deref() == Some("assistant")
            });
            if let Some(next) = reply {
                if used.insert(next) {
                    if let Some(ns) = ctx.ix.of_passage(next).next() {
                        out.push((next, ns));
                    }
                }
            }
            if out.len() >= max * 2 / 3 {
                break;
            }
        }
    }
    for (p, s) in material(ctx, &ctx.all(), max) {
        if out.len() >= max {
            break;
        }
        if used.insert(p) {
            out.push((p, s));
        }
    }
    out
}

/// The material as records for the send gate: item `[n]` is the record `rn`. Entries keep their
/// space (their `ai_access`), notes and lessons the strictest space of their evidence.
pub fn records(
    conn: &Connection,
    ctx: &Ctx,
    mat: &[(usize, usize)],
    tag: &dyn Fn(usize) -> String,
) -> Result<(Vec<SourceRecord>, Vec<String>)> {
    let mut records = Vec::new();
    let mut ids = Vec::new();
    for (i, (p, s)) in mat.iter().enumerate() {
        let pass = &ctx.ix.passages[*p];
        let excerpt = excerpt(&pass.text, ctx.ix.sents[*s].start, ITEM_CHARS);
        // the source's title is left out: a conversation's title is its first line, cut at 70
        // characters, and a model would quote the cut words
        let line = format!(
            "[{}] {}{} \u{b7} {} \u{b7} \"{}\"",
            i + 1,
            tag(*p),
            who(pass, false),
            crate::recall::pack::day(pass.at, &ctx.tz),
            excerpt.replace('"', "'")
        );
        if pass.unit_type == "record" {
            if let Some(mut rec) =
                SourceRecord::load(conn, &[pass.unit_id.as_str()], AiAccess::LocalOnly)?.pop()
            {
                rec.text = line;
                records.push(rec);
                ids.push(pass.unit_id.clone());
            }
        } else {
            let mut st = conn.prepare_cached(
                "SELECT DISTINCT record_id FROM provenance WHERE object_type = ?1 AND object_id = ?2",
            )?;
            let ev: Vec<String> = st
                .query_map([&pass.unit_type, &pass.unit_id], |r| r.get::<_, String>(0))?
                .collect::<std::result::Result<_, _>>()?;
            let refs: Vec<&str> = ev.iter().map(String::as_str).collect();
            let access = crate::lessons::store::access_of(conn, &refs)?;
            records.push(SourceRecord::derived(&pass.unit_id, "other", &line, access));
            ids.push(pass.unit_id.clone());
        }
    }
    Ok((records, ids))
}

/// At most `max` characters of `text` around byte `at`, cut at sentence or word bounds.
fn excerpt(text: &str, at: usize, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    // start at the sentence of `at` (or a little before), never in the middle of a word
    let start = text[..at.min(text.len())]
        .char_indices()
        .rev()
        .nth(max / 4)
        .map_or(0, |(i, _)| i);
    let start = text[start..]
        .find(' ')
        .map_or(start, |k| if start == 0 { 0 } else { start + k + 1 });
    let piece: String = text[start..].chars().take(max).collect();
    let cut = piece.rfind(['.', '?', '!']).filter(|k| *k > max / 2);
    match cut {
        Some(k) => piece[..=k].to_string(),
        None => piece,
    }
}

/// One evidence object of the schemas.
#[must_use]
pub fn evidence_schema(min: u64, max: u64) -> Value {
    json!({"type": "array", "minItems": min, "maxItems": max, "items": {
        "type": "object", "additionalProperties": false, "required": ["r", "quote"],
        "properties": {
            "r": {"type": "string", "minLength": 2, "maxLength": 6},
            "quote": {"type": "string", "minLength": 8, "maxLength": 200}
        }
    }})
}

const CONTEXT: &str = "The numbered material is given as the records below: material item [n] is the record with handle rn. Lines start with who said them: \"You wrote\" is the user, \"The assistant said\" is an AI assistant. Every evidence object names one record by its handle in `r` and copies a short quote (8 to 200 characters) verbatim from that record's text.";

/// Ask the model through every gate. `Ok(Err(reason))`: refused or nothing usable; the caller takes
/// the rules' way and shows the reason.
pub fn call(
    conn: &Connection,
    ctx: &Ctx,
    mat: &[(usize, usize)],
    tag: &dyn Fn(usize) -> String,
    m: AskModel<'_>,
    step: &str,
    system: &str,
    task: &str,
    schema: &Value,
    max_tokens: u32,
    semantic: Option<crate::llm::call::Semantic<'_>>,
) -> Result<std::result::Result<Called, String>> {
    if mat.is_empty() {
        return Ok(Err("nothing in the sources to write from".into()));
    }
    let (records, ids) = records(conn, ctx, mat, tag)?;
    let mut spec = CallSpec::new(
        step,
        PROMPT_VERSION,
        SCHEMA_VERSION,
        system,
        schema,
        &records,
    );
    spec.context = Some(CONTEXT);
    spec.task = task;
    spec.temperature = 0.2;
    spec.max_tokens = max_tokens;
    spec.max_input_tokens = 7_000;
    spec.mixing = Mixing::Filter;
    spec.semantic = semantic;
    let res = match m.llm.call(&spec, &m.route)? {
        Outcome::Refused(r) => return Ok(Err(r.to_string())),
        Outcome::Answered(r) => r,
    };
    let withheld = u32::try_from(res.withheld.len()).unwrap_or(u32::MAX);
    if let Some(f) = res.fallback.first() {
        if res.parts.is_empty() {
            return Ok(Err(match &f.kind {
                crate::llm::call::FallbackKind::Declined => "the model declined".into(),
                crate::llm::call::FallbackKind::Provider(e) => format!("the model failed: {e}"),
                _ => "the model gave no valid answer".into(),
            }));
        }
    }
    let Some(part) = res.parts.into_iter().next() else {
        return Ok(Err("the model gave no usable answer".into()));
    };
    let idx_of: HashMap<&str, usize> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), i))
        .collect();
    let sent: HashMap<String, usize> = part
        .handles
        .iter()
        .filter_map(|(h, id)| Some((h.clone(), *idx_of.get(id.as_str())?)))
        .collect();
    Ok(Ok(Called {
        value: part.value,
        model: part.model,
        withheld,
        sent,
    }))
}

impl Called {
    /// Footnotes for an evidence list that survived the quote check: the sentence of the passage
    /// that holds the quote. Evidence naming an item that was not sent is ignored.
    pub fn refs(
        &self,
        ctx: &Ctx,
        mat: &[(usize, usize)],
        ev: &Value,
        notes: &mut Notes<'_>,
    ) -> Vec<usize> {
        let mut out = Vec::new();
        for e in ev.as_array().into_iter().flatten() {
            let Some(mi) = e["r"].as_str().and_then(|r| self.sent.get(r)) else {
                continue;
            };
            let (p, s) = mat[*mi];
            let quote = e["quote"].as_str().unwrap_or_default();
            let text = &ctx.ix.passages[p].text;
            let sent = find_quote(quote, text)
                .and_then(|(a, _)| {
                    let byte = text.char_indices().nth(a).map_or(text.len(), |(b, _)| b);
                    ctx.ix.of_passage(p).find(|x| {
                        ctx.ix.sents[*x].start <= byte
                            && byte < ctx.ix.sents[*x].end.max(ctx.ix.sents[*x].start + 1)
                    })
                })
                .unwrap_or(s);
            let n = notes.of(sent);
            if !out.contains(&n) {
                out.push(n);
            }
        }
        out
    }

    /// The source (`source_id`) of each piece of evidence.
    fn sources(&self, ctx: &Ctx, mat: &[(usize, usize)], ev: &Value) -> HashSet<String> {
        ev.as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| e["r"].as_str().and_then(|r| self.sent.get(r)))
            .map(|mi| ctx.ix.passages[mat[*mi].0].source_id.clone())
            .collect()
    }
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or_default().trim().to_string()
}

fn words(t: &str) -> usize {
    t.split_whitespace().count()
}

// ------------------------------------------------------------------------------------------------
// quiz
// ------------------------------------------------------------------------------------------------

/// An option without the letter a model sometimes writes in front of it ("a) 20,000 changes",
/// "(c) Tauri", "B. Postgres"): the page shuffles and letters the options itself, so a written letter
/// ended up as "a) … c) … d) … c) …" (agent S, round 3).
fn without_letter(t: &str) -> String {
    let t = t.trim();
    let b = t.as_bytes();
    let letter = |c: u8| matches!(c.to_ascii_lowercase(), b'a'..=b'd');
    let cut = if b.len() > 4 && b[0] == b'(' && letter(b[1]) && b[2] == b')' && b[3] == b' ' {
        4
    } else if b.len() > 3 && letter(b[0]) && (b[1] == b')' || b[1] == b'.') && b[2] == b' ' {
        3
    } else {
        0
    };
    t[cut..].trim().to_string()
}

const QUIZ_PROMPT: &str = "{{PREAMBLE}}\n\nWrite a multiple-choice quiz that checks whether someone understood the material. Each question asks about one concrete point the material states: a decision, a reason, a number, a person, a date. The question is a whole English sentence ending with a question mark and does not give the answer away. Give exactly four options: one right answer taken from the material and three wrong ones that sound plausible for the same question and are of the same kind (numbers for a number, names for a name). `answer` is the index (0 to 3) of the right option. `evidence` quotes the words of the material that prove the right answer. Never ask about things the material does not state. Never ask what the assistant offered to do.";

fn quiz_check(v: &Value) -> Vec<String> {
    let mut errs = Vec::new();
    for (i, q) in v["questions"].as_array().into_iter().flatten().enumerate() {
        let text = s(&q["question"]);
        if !text.ends_with('?') {
            errs.push(format!(
                "$.questions[{i}].question: must end with a question mark"
            ));
        }
        let opts: Vec<String> = q["options"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|o| without_letter(&s(o)).to_lowercase())
            .collect();
        let distinct: HashSet<&String> = opts.iter().collect();
        if distinct.len() != opts.len() {
            errs.push(format!(
                "$.questions[{i}].options: the four options must differ"
            ));
        }
        let right = q["answer"]
            .as_u64()
            .and_then(|a| opts.get(usize::try_from(a).ok()?));
        if let Some(r) = right {
            if r.len() > 3 && text.to_lowercase().contains(r.as_str()) {
                errs.push(format!(
                    "$.questions[{i}]: the question gives the answer away"
                ));
            }
        }
    }
    errs
}

/// A quiz written by the model. `Ok(Err(reason))` when no model answer can be used.
pub fn quiz(
    conn: &Connection,
    ctx: &Ctx,
    count: usize,
    m: AskModel<'_>,
) -> Result<std::result::Result<(Quiz, Made), String>> {
    let count = count.clamp(3, 10);
    let mat = material(ctx, &ctx.all(), MAX_ITEMS);
    let schema = json!({
        "type": "object", "additionalProperties": false, "required": ["questions"],
        "properties": {"questions": {"type": "array", "minItems": 1, "maxItems": count, "items": {
            "type": "object", "additionalProperties": false,
            "required": ["question", "options", "answer", "evidence"],
            "properties": {
                "question": {"type": "string", "minLength": 10, "maxLength": 240},
                "options": {"type": "array", "minItems": 4, "maxItems": 4,
                            "items": {"type": "string", "minLength": 1, "maxLength": 120}},
                "answer": {"type": "integer", "minimum": 0, "maximum": 3},
                "evidence": evidence_schema(1, 2)
            }
        }}}
    });
    let task = format!("Write {count} questions.");
    let check: &dyn Fn(&Value) -> Vec<String> = &quiz_check;
    let c = match call(
        conn,
        ctx,
        &mat,
        &|_| String::new(),
        m,
        "notebook_quiz",
        QUIZ_PROMPT,
        &task,
        &schema,
        3_000,
        Some(check),
    )? {
        Ok(c) => c,
        Err(why) => return Ok(Err(why)),
    };
    let mut notes = ctx.notes();
    let mut questions = Vec::new();
    let mut dropped = 0u32;
    for q in c.value["questions"].as_array().into_iter().flatten() {
        let refs = c.refs(ctx, &mat, &q["evidence"], &mut notes);
        let options: Vec<String> = q["options"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|o| without_letter(&s(o)))
            .collect();
        let a = q["answer"]
            .as_u64()
            .and_then(|a| usize::try_from(a).ok())
            .unwrap_or(9);
        if refs.is_empty() || options.len() != 4 || a > 3 {
            dropped += 1;
            continue;
        }
        questions.push(QuizQuestion {
            i: questions.len(),
            kind: "multiple_choice".into(),
            prompt: s(&q["question"]),
            answer: options[a].clone(),
            options,
            refs,
        });
    }
    if questions.is_empty() {
        return Ok(Err(
            "no question of the model had a quote from the sources".into()
        ));
    }
    let made = Made::model(&c.model, dropped);
    Ok(Ok((
        Quiz {
            title: format!("Quiz: {}", ctx.title),
            questions,
            footnotes: notes.list,
        },
        made,
    )))
}

// ------------------------------------------------------------------------------------------------
// mind map
// ------------------------------------------------------------------------------------------------

const MAP_PROMPT: &str = "{{PREAMBLE}}\n\nMake a mind map of the material: 3 to 7 main topics, each with up to 4 sub-topics. A label is a short noun phrase of one to four words that names a subject the material discusses (for example \"Replication test\", \"Conflict copies\", \"Relay costs\"). Never use filler words, pronouns, verbs alone or dates as labels. Each topic and sub-topic has evidence: a quote of the material where it is discussed.";

/// A mind map written by the model.
pub fn mindmap(
    conn: &Connection,
    ctx: &Ctx,
    m: AskModel<'_>,
) -> Result<std::result::Result<(MindMap, Made), String>> {
    let mat = material(ctx, &ctx.all(), MAX_ITEMS);
    let node = |children: Option<Value>| {
        let mut props = json!({
            "label": {"type": "string", "minLength": 2, "maxLength": 40},
            "evidence": evidence_schema(1, 2)
        });
        let mut req = vec!["label", "evidence"];
        if let Some(c) = children {
            props["children"] = c;
            req.push("children");
        }
        json!({"type": "object", "additionalProperties": false, "required": req, "properties": props})
    };
    let schema = json!({
        "type": "object", "additionalProperties": false, "required": ["topics"],
        "properties": {"topics": {"type": "array", "minItems": 1, "maxItems": 7,
            "items": node(Some(json!({"type": "array", "maxItems": 4, "items": node(None)})))}}
    });
    let c = match call(
        conn,
        ctx,
        &mat,
        &|_| String::new(),
        m,
        "notebook_mindmap",
        MAP_PROMPT,
        "Make the mind map.",
        &schema,
        1_500,
        None,
    )? {
        Ok(c) => c,
        Err(why) => return Ok(Err(why)),
    };
    let mut notes = ctx.notes();
    let mut n = 0u32;
    let mut dropped = 0u32;
    let make = |label: &str, refs: Vec<usize>, children: Vec<MindNode>, n: &mut u32| {
        *n += 1;
        MindNode {
            id: format!("m{n}"),
            label: cap_first(label),
            weight: u32::try_from(refs.len() + children.len())
                .unwrap_or(1)
                .max(1),
            question: format!("What do my sources say about {}?", label.to_lowercase()),
            refs,
            children,
        }
    };
    let mut topics = Vec::new();
    let mut seen = HashSet::new();
    for t in c.value["topics"].as_array().into_iter().flatten() {
        let label = s(&t["label"]);
        let refs = c.refs(ctx, &mat, &t["evidence"], &mut notes);
        if refs.is_empty() || !seen.insert(label.to_lowercase()) {
            dropped += 1;
            continue;
        }
        let mut kids = Vec::new();
        for k in t["children"].as_array().into_iter().flatten() {
            let kl = s(&k["label"]);
            let kr = c.refs(ctx, &mat, &k["evidence"], &mut notes);
            if kr.is_empty() || !seen.insert(kl.to_lowercase()) {
                dropped += 1;
                continue;
            }
            kids.push(make(&kl, kr, Vec::new(), &mut n));
        }
        topics.push(make(&label, refs, kids, &mut n));
    }
    if topics.is_empty() {
        return Ok(Err(
            "no topic of the model had a quote from the sources".into()
        ));
    }
    let root = MindNode {
        id: "m0".into(),
        label: ctx.title.clone(),
        weight: u32::try_from(topics.len()).unwrap_or(1),
        refs: Vec::new(),
        question: format!("What do my sources say about {}?", ctx.title.to_lowercase()),
        children: topics,
    };
    Ok(Ok((
        MindMap {
            title: ctx.title.clone(),
            root,
            nodes: n + 1,
            footnotes: notes.list,
        },
        Made::model(&c.model, dropped),
    )))
}

// ------------------------------------------------------------------------------------------------
// what is missing
// ------------------------------------------------------------------------------------------------

const GAPS_PROMPT: &str = "{{PREAMBLE}}\n\nFind what the material leaves open: questions the user asked or raised that no later item answers, checks the user said they would make, and decisions that are still waiting. Write each as one plain question ending with a question mark, and say in `why` (one plain sentence for a person, without record handles like r3) why it is still open. Evidence quotes where the question was raised. Never list offers the assistant made (\"Want me to…\", \"I can draft…\"). Never list a question that the assistant or a later item answers. An empty list is a good answer when nothing is open.";

/// Record handles (`r13`) are the model's working names, never words for the person.
static HANDLE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    #[allow(clippy::unwrap_used, reason = "a fixed pattern")]
    regex::Regex::new(
        r"\s*\(?\b(?:in |from |see )?(?:records? |items? )?r\d+(?:\s*(?:,|and)\s*r\d+)*\b\)?",
    )
    .unwrap()
});

fn gaps_check(v: &Value) -> Vec<String> {
    v["open"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter(|(_, o)| HANDLE.is_match(o["why"].as_str().unwrap_or_default()))
        .map(|(i, _)| {
            format!("$.open[{i}].why: write it for a person, without record handles like r3")
        })
        .collect()
}

/// "What is missing?" written by the model; the rules' sections on time and coverage are kept.
pub fn gaps_doc(
    conn: &Connection,
    ctx: &Ctx,
    m: AskModel<'_>,
) -> Result<std::result::Result<(Doc, Made), String>> {
    let mat = gaps_material(ctx);
    let schema = json!({
        "type": "object", "additionalProperties": false, "required": ["open"],
        "properties": {"open": {"type": "array", "maxItems": 8, "items": {
            "type": "object", "additionalProperties": false, "required": ["question", "why", "evidence"],
            "properties": {
                "question": {"type": "string", "minLength": 8, "maxLength": 240},
                "why": {"type": "string", "minLength": 4, "maxLength": 300},
                "evidence": evidence_schema(1, 2)
            }
        }}}
    });
    let c = match call(
        conn,
        ctx,
        &mat,
        &|_| String::new(),
        m,
        "notebook_gaps",
        GAPS_PROMPT,
        "List what is still open. The items are in time order.",
        &schema,
        1_500,
        Some(&gaps_check as &dyn Fn(&Value) -> Vec<String>),
    )? {
        Ok(c) => c,
        Err(why) => return Ok(Err(why)),
    };
    let mut rules = gaps(ctx);
    let mut notes = ctx.notes();
    let mut items = Vec::new();
    let mut research = Vec::new();
    let mut dropped = 0u32;
    for o in c.value["open"].as_array().into_iter().flatten() {
        let q = s(&o["question"]);
        let refs = c.refs(ctx, &mat, &o["evidence"], &mut notes);
        if refs.is_empty() || !q.ends_with('?') || is_offer(&q) {
            dropped += 1;
            continue;
        }
        research.push(Research {
            question: q.clone(),
            needs_consent: true,
        });
        let why = HANDLE.replace_all(&s(&o["why"]), "").trim().to_string();
        items.push(item(Some(why).filter(|w| !w.is_empty()), q, refs));
    }
    // the rules' other sections, their footnotes renumbered into the model's list
    let mut sections = vec![Section {
        heading: "Questions your sources leave open".into(),
        items,
    }];
    for sec in rules.sections.drain(..) {
        if sec.heading == "Questions your sources leave open" {
            continue;
        }
        let items = sec
            .items
            .into_iter()
            .map(|mut it| {
                it.refs = it
                    .refs
                    .iter()
                    .filter_map(|r| rules.footnotes.iter().find(|f| f.n == *r))
                    .filter_map(|f| {
                        let p = ctx
                            .ix
                            .passages
                            .iter()
                            .position(|p| p.unit_id == f.unit_id)?;
                        let sx = ctx.ix.of_passage(p).find(|x| ctx.ix.text(*x) == f.quote)?;
                        Some(notes.of(sx))
                    })
                    .collect();
                it
            })
            .collect();
        sections.push(Section {
            heading: sec.heading,
            items,
        });
    }
    sections.retain(|s| !s.items.is_empty());
    let made = Made::model(&c.model, dropped);
    Ok(Ok((
        Doc {
            kind: "gaps".into(),
            title: format!("What is missing: {}", ctx.title),
            intro: ctx.intro(),
            sections,
            footnotes: notes.list,
            research,
            mode: "generative".into(),
        },
        made,
    )))
}

/// A plain denial in a sentence: `not`, `no`, `never` or a word ending in `n't`.
fn plain_no(s: &str) -> bool {
    s.split(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '\u{2019}'))
        .map(|w| w.to_lowercase().replace('\u{2019}', "'"))
        .any(|w| {
            matches!(
                w.as_str(),
                "not" | "no" | "never" | "nicht" | "kein" | "nie"
            ) || w.ends_with("n't")
        })
}

/// An offer of the assistant ("Want me to …?"), which is not an open question of the person.
#[must_use]
pub fn is_offer(q: &str) -> bool {
    let l = q.trim().to_lowercase();
    [
        "want me to",
        "shall i",
        "should i draft",
        "i can ",
        "let me know",
        "do you want me",
        "would you like me",
        "should i start",
        "can i help",
    ]
    .iter()
    .any(|p| l.starts_with(p) || l.contains(&format!(" {p}")))
}

// ------------------------------------------------------------------------------------------------
// compare
// ------------------------------------------------------------------------------------------------

const COMPARE_PROMPT: &str = "{{PREAMBLE}}\n\nCompare two sources. Items marked A come from the first source, items marked B from the second. Write `differ`: points where A says one thing and B says another about the same subject — a decision that was changed, another number, a yes against a no (for example A: the meeting is on Monday; B: the meeting moved to Friday) — each with evidence from an A item and from a B item; `agree`: points both state — with evidence from both; `only_a` and `only_b`: important points only one of them covers. Something only one source mentions is never a contradiction: it goes to `only_a` or `only_b`. Every point is one plain sentence in your own words. Write nothing the material does not say.";

/// Compare written by the model.
pub fn compare(
    conn: &Connection,
    ctx: &Ctx,
    a: (&str, &str),
    b: (&str, &str),
    la: &str,
    lb: &str,
    m: AskModel<'_>,
) -> Result<std::result::Result<(Doc, Made), String>> {
    let sa = ctx.of_source(a.0, a.1);
    let sb = ctx.of_source(b.0, b.1);
    // first the sentences of A and B that speak of the same thing in other words (where a changed
    // view or number shows), then each source's most central passages
    let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
    for &x in &sa {
        for &y in &sb {
            let (j, inter) = super::text::overlap(&ctx.ix.sents[x].toks, &ctx.ix.sents[y].toks);
            if inter >= 2
                && (0.25..0.9).contains(&j)
                && ctx.ix.text(x).to_lowercase() != ctx.ix.text(y).to_lowercase()
            {
                pairs.push((j, x, y));
            }
        }
    }
    pairs.sort_by(|p, q| {
        q.0.partial_cmp(&p.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then((p.1, p.2).cmp(&(q.1, q.2)))
    });
    let mut mat: Vec<(usize, usize)> = Vec::new();
    let mut used = HashSet::new();
    for (_, x, y) in pairs {
        if mat.len() >= MAX_ITEMS / 2 {
            break;
        }
        let (px, py) = (ctx.ix.sents[x].p, ctx.ix.sents[y].p);
        if used.contains(&px) || used.contains(&py) {
            continue;
        }
        used.insert(px);
        used.insert(py);
        mat.push((px, x));
        mat.push((py, y));
    }
    let ma = material(ctx, &sa, MAX_ITEMS / 2);
    let mb = material(ctx, &sb, MAX_ITEMS / 2);
    for i in 0..ma.len().max(mb.len()) {
        for m in [ma.get(i), mb.get(i)].into_iter().flatten() {
            if mat.len() < MAX_ITEMS && used.insert(m.0) {
                mat.push(*m);
            }
        }
    }
    let src_a = a.1.to_string();
    let tag = move |p: usize| {
        if ctx.ix.passages[p].source_id == src_a {
            "A \u{b7} ".to_string()
        } else {
            "B \u{b7} ".to_string()
        }
    };
    // handle rN is material item N: which items come from A
    let from_a: HashSet<String> = mat
        .iter()
        .enumerate()
        .filter(|(_, (p, _))| ctx.ix.passages[*p].source_id == a.1)
        .map(|(i, _)| format!("r{}", i + 1))
        .collect();
    let compare_check = move |v: &Value| -> Vec<String> {
        let mut errs = Vec::new();
        for (i, d) in v["differ"].as_array().into_iter().flatten().enumerate() {
            let hs: Vec<&str> = d["evidence"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|e| e["r"].as_str())
                .collect();
            if !(hs.iter().any(|h| from_a.contains(*h)) && hs.iter().any(|h| !from_a.contains(*h)))
            {
                errs.push(format!(
                    "$.differ[{i}]: a contradiction quotes an A item and a B item"
                ));
            }
            let t = d["text"].as_str().unwrap_or_default().to_lowercase();
            if [
                "does not mention",
                "doesn't mention",
                "not mentioned",
                "does not say",
            ]
            .iter()
            .any(|w| t.contains(w))
            {
                errs.push(format!(
                    "$.differ[{i}]: what one source does not mention belongs to only_a or only_b"
                ));
            }
        }
        errs
    };
    let point = json!({"type": "object", "additionalProperties": false, "required": ["text", "evidence"],
        "properties": {"text": {"type": "string", "minLength": 4, "maxLength": 400},
                       "evidence": evidence_schema(1, 3)}});
    let list = json!({"type": "array", "maxItems": 6, "items": point});
    let schema = json!({
        "type": "object", "additionalProperties": false,
        "required": ["differ", "agree", "only_a", "only_b"],
        "properties": {"differ": list, "agree": list, "only_a": list, "only_b": list}
    });
    let c = match call(
        conn,
        ctx,
        &mat,
        &tag,
        m,
        "notebook_compare",
        COMPARE_PROMPT,
        "Compare source A and source B.",
        &schema,
        1_800,
        Some(&compare_check as &dyn Fn(&Value) -> Vec<String>),
    )? {
        Ok(c) => c,
        Err(why) => return Ok(Err(why)),
    };
    let mut notes = ctx.notes();
    let mut dropped = 0u32;
    let mut take = |key: &str, both: bool, notes: &mut Notes<'_>| -> Vec<super::studio::Item> {
        let mut out = Vec::new();
        for p in c.value[key].as_array().into_iter().flatten() {
            let refs = c.refs(ctx, &mat, &p["evidence"], notes);
            let srcs = c.sources(ctx, &mat, &p["evidence"]);
            if refs.is_empty() || (both && srcs.len() < 2) {
                dropped += 1;
                continue;
            }
            out.push(item(None, s(&p["text"]), refs));
        }
        out
    };
    let mut differ = take("differ", true, &mut notes);
    let mut agree = take("agree", true, &mut notes);
    let mut only_a = take("only_a", false, &mut notes);
    let mut only_b = take("only_b", false, &mut notes);
    // the rules check the model: where the sources' own words disagree (one says no, another number,
    // opposite words), that pair is a contradiction even if the model called it an agreement
    let rules = super::studio::compare(ctx, a, b)?;
    let sentence_of = |n: usize| -> Option<usize> {
        let f = rules.footnotes.iter().find(|f| f.n == n)?;
        let p = ctx
            .ix
            .passages
            .iter()
            .position(|p| p.unit_id == f.unit_id)?;
        ctx.ix.of_passage(p).find(|x| ctx.ix.text(*x) == f.quote)
    };
    let mut clash: HashSet<usize> = HashSet::new();
    for it in rules
        .sections
        .iter()
        .filter(|s| s.heading == "Contradictions")
        .flat_map(|s| s.items.iter())
    {
        let sents: Vec<usize> = it.refs.iter().filter_map(|r| sentence_of(*r)).collect();
        let (Some(&x), Some(&y)) = (sents.first(), sents.get(1)) else {
            continue;
        };
        let why = it.label.clone().unwrap_or_default();
        // "one says no" only for a plain no (not, no, never, n't): "without a copy" is no denial
        if why == "one says no" && plain_no(ctx.ix.text(x)) == plain_no(ctx.ix.text(y)) {
            continue;
        }
        clash.extend([x, y]);
        let refs = vec![notes.of(x), notes.of(y)];
        if !differ.iter().any(|d| d.refs == refs) {
            differ.push(item(
                Some(format!("{why} \u{b7} found by rules")),
                format!(
                    "{la}: \u{201c}{}\u{201d} \u{b7} {lb}: \u{201c}{}\u{201d}",
                    ctx.ix.text(x),
                    ctx.ix.text(y)
                ),
                refs,
            ));
        }
    }
    let note_sent: HashMap<usize, (String, String)> = notes
        .list
        .iter()
        .map(|f| (f.n, (f.unit_id.clone(), f.quote.clone())))
        .collect();
    let clash_keys: HashSet<(String, String)> = clash
        .iter()
        .map(|x| {
            (
                ctx.ix.passage(*x).unit_id.clone(),
                ctx.ix.text(*x).to_string(),
            )
        })
        .collect();
    let clear = |it: &super::studio::Item| {
        !it.refs
            .iter()
            .filter_map(|r| note_sent.get(r))
            .any(|k| clash_keys.contains(k))
    };
    let before = agree.len();
    agree.retain(clear);
    dropped += u32::try_from(before - agree.len()).unwrap_or(0);
    // a point "only in A" whose words are one side of a contradiction is said there already
    only_a.retain(clear);
    only_b.retain(clear);
    let sections = vec![
        Section {
            heading: "Contradictions".into(),
            items: differ,
        },
        Section {
            heading: "Agreements".into(),
            items: agree,
        },
        Section {
            heading: format!("Only in {la}"),
            items: only_a,
        },
        Section {
            heading: format!("Only in {lb}"),
            items: only_b,
        },
    ]
    .into_iter()
    .filter(|s| !s.items.is_empty())
    .collect::<Vec<_>>();
    if sections.is_empty() {
        return Ok(Err(
            "no point of the model had quotes from both sources".into()
        ));
    }
    Ok(Ok((
        Doc {
            kind: "compare".into(),
            title: format!("{la} \u{2194} {lb}"),
            intro: ctx.intro(),
            sections,
            footnotes: notes.list,
            research: Vec::new(),
            mode: "generative".into(),
        },
        Made::model(&c.model, dropped),
    )))
}

// ------------------------------------------------------------------------------------------------
// audio script
// ------------------------------------------------------------------------------------------------

const AUDIO_PROMPT: &str = "{{PREAMBLE}}\n\nWrite the script of a spoken overview of the material for two hosts, A and B, who talk with each other in plain spoken English. Group it into three to six chapters, one per topic of the material, with four or more lines each. A host's line is one to three sentences. Every line carries evidence: a short quote of the material item it speaks about (a question of the other host quotes the item the answer will come from). Never invent facts, names or numbers. Do not read out dates or record numbers.";

/// The audio overview's script written by the model (the voice is added afterwards).
pub fn audio(
    conn: &Connection,
    ctx: &Ctx,
    opts: &AudioOptions,
    m: AskModel<'_>,
) -> Result<std::result::Result<(Script, Made), String>> {
    let target = opts.minutes * 150;
    let mat = material(ctx, &ctx.all(), MAX_ITEMS);
    let line = json!({"type": "object", "additionalProperties": false, "required": ["voice", "text", "evidence"],
        "properties": {"voice": {"type": "string", "enum": ["A", "B"]},
                       "text": {"type": "string", "minLength": 2, "maxLength": 400},
                       "evidence": evidence_schema(1, 2)}});
    let schema = json!({
        "type": "object", "additionalProperties": false, "required": ["chapters"],
        "properties": {"chapters": {"type": "array", "minItems": 3, "maxItems": 6, "items": {
            "type": "object", "additionalProperties": false, "required": ["title", "lines"],
            "properties": {"title": {"type": "string", "minLength": 2, "maxLength": 60},
                           "lines": {"type": "array", "minItems": 4, "maxItems": 16, "items": line}}
        }}}
    });
    let tone = match opts.tone.as_str() {
        "casual" => "relaxed and friendly",
        "critical" => "questioning: the hosts push on weak points",
        _ => "factual and calm",
    };
    let task = format!(
        "Write about {} words in all ({} minutes at 150 words a minute), in a {tone} tone. If the material holds less, write less; never pad.",
        target.min(900),
        opts.minutes
    );
    let c = match call(
        conn,
        ctx,
        &mat,
        &|_| String::new(),
        m,
        "notebook_audio",
        AUDIO_PROMPT,
        &task,
        &schema,
        2_400,
        None,
    )? {
        Ok(c) => c,
        Err(why) => return Ok(Err(why)),
    };
    let mut notes = ctx.notes();
    let mut chapters = Vec::new();
    let mut lines: Vec<ScriptLine> = Vec::new();
    let mut dropped = 0u32;
    for ch in c.value["chapters"].as_array().into_iter().flatten() {
        let ci = chapters.len();
        let mut any = false;
        for l in ch["lines"].as_array().into_iter().flatten() {
            let text = s(&l["text"]);
            let has_ev = l["evidence"].as_array().is_some_and(|a| !a.is_empty());
            let refs = c.refs(ctx, &mat, &l["evidence"], &mut notes);
            if has_ev && refs.is_empty() {
                dropped += 1;
                continue;
            }
            any = true;
            lines.push(ScriptLine {
                i: lines.len(),
                voice: if s(&l["voice"]) == "B" {
                    "VOICE_B".into()
                } else {
                    "VOICE_A".into()
                },
                chapter: ci,
                statement: !refs.is_empty(),
                text,
                refs,
                start_ms: None,
                end_ms: None,
            });
        }
        if any {
            chapters.push(s(&ch["title"]));
        }
    }
    if !lines.iter().any(|l| l.statement) {
        return Ok(Err(
            "no line of the model had a quote from the sources".into()
        ));
    }
    let words_written: u32 = lines
        .iter()
        .map(|l| u32::try_from(words(&l.text)).unwrap_or(0))
        .sum();
    Ok(Ok((
        Script {
            title: ctx.title.clone(),
            options: opts.clone(),
            target_words: target,
            words: words_written,
            chapters,
            short: words_written * 10 < target * 9,
            lines,
            footnotes: notes.list,
            voice: VoicePlan {
                engine: "none".into(),
                options: Vec::new(),
                calls_made: 0,
                note: String::new(),
            },
            file: None,
            duration_ms: None,
        },
        Made::model(&c.model, dropped),
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_never_reach_the_person() {
        let t = "The user asked this in r13, but no later record answers it.";
        assert_eq!(
            HANDLE.replace_all(t, "").trim(),
            "The user asked this, but no later record answers it."
        );
        assert!(!HANDLE.is_match("Ninety days is too long for phones."));
        assert_eq!(
            gaps_check(&json!({"open": [{"why": "see r2 and r4"}]})).len(),
            1
        );
        assert_eq!(
            gaps_check(&json!({"open": [{"why": "Nobody answered it."}]})).len(),
            0
        );
    }

    #[test]
    fn assistant_offers_are_no_open_questions() {
        assert!(is_offer("Want me to start with the SQLite schema?"));
        assert!(is_offer("I can draft the merge queue next if that helps."));
        assert!(!is_offer("Who pays for the relay?"));
    }

    #[test]
    fn a_written_letter_in_front_of_an_option_goes() {
        assert_eq!(without_letter("a) 20,000 changes"), "20,000 changes");
        assert_eq!(without_letter("(c) Tauri 2"), "Tauri 2");
        assert_eq!(without_letter("B. Postgres"), "Postgres");
        assert_eq!(without_letter("D) 4 minutes"), "4 minutes");
        // words that only start with a letter stay
        assert_eq!(without_letter("a device"), "a device");
        assert_eq!(without_letter("C++ core"), "C++ core");
        assert_eq!(without_letter("e) five"), "e) five");
    }

    #[test]
    fn quiz_check_finds_twin_options_and_give_aways() {
        let v = json!({"questions": [
            {"question": "Which database is enough?", "options": ["SQLite", "sqlite", "MySQL", "Redis"], "answer": 0},
            {"question": "Is SQLite enough for the sync server", "options": ["SQLite", "Postgres", "MySQL", "Redis"], "answer": 0}
        ]});
        let e = quiz_check(&v);
        assert!(e.iter().any(|m| m.contains("must differ")));
        assert!(e.iter().any(|m| m.contains("question mark")));
        assert!(e.iter().any(|m| m.contains("gives the answer away")));
    }
}
