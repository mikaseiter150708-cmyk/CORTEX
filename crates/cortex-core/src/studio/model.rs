//! The model path of Studio (02 §6.1 step 3): numbered material from the selection goes through
//! every gate of `llm::call` (mode, space caps, sealed categories, names, budget); the model answers
//! with statements that cite material numbers; the **evidence check** keeps a statement only when it
//! cites at least one item that was really sent, and counts the others as dropped
//! (`2 statements dropped (no source)`, 02 test 20). Kept statements carry footnotes on the best
//! sentence of each cited item, exactly like the notebook chat.
#![allow(
    clippy::format_push_string,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::type_complexity,
    clippy::format_collect,
    reason = "texts built up from parts, steps of the spec kept in one function, SQL rows as tuples"
)]

use crate::error::Result;
use crate::llm::call::{CallSpec, Mixing, Outcome};
use crate::llm::mode::AiAccess;
use crate::llm::payload::SourceRecord;
use crate::notebooks::chat::who;
use crate::notebooks::studio::Ctx;
use crate::notebooks::text::Notes;
use crate::recall::ask::AskModel;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// Most material items in one call.
pub const MAX_MATERIAL: usize = 24;

/// A statement that survived the evidence check.
#[derive(Debug, Clone, PartialEq)]
pub struct Statement {
    /// The text, as the model wrote it.
    pub text: String,
    /// Footnote numbers (each a verbatim sentence of a cited item).
    pub refs: Vec<usize>,
    /// `A` or `B` (audio), else empty.
    pub voice: String,
    /// Speaker notes (outline), may be empty.
    pub notes: String,
}

/// A group of statements (a report section, a slide, a chapter).
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    /// The key the prompt asked for (`summary`, `slide`, `chapter`).
    pub key: String,
    /// Title the model gave (slides, chapters).
    pub title: String,
    /// Kept statements.
    pub statements: Vec<Statement>,
}

/// What the model gave back.
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    /// Groups in the model's order.
    pub groups: Vec<Group>,
    /// Statements without a valid citation, removed.
    pub dropped: u32,
    /// The model that answered.
    pub model: String,
    /// Material items the gate held back (their spaces do not allow this model).
    pub withheld: u32,
}

/// The JSON schema every Studio model answer uses.
#[must_use]
pub fn schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["groups"],
        "properties": {"groups": {"type": "array", "maxItems": 40, "items": {
            "type": "object", "additionalProperties": false, "required": ["key", "statements"],
            "properties": {
                "key": {"type": "string", "maxLength": 40},
                "title": {"type": "string", "maxLength": 200},
                "statements": {"type": "array", "maxItems": 80, "items": {
                    "type": "object", "additionalProperties": false, "required": ["text", "cites"],
                    "properties": {
                        "text": {"type": "string", "minLength": 1, "maxLength": 2000},
                        "cites": {"type": "array", "maxItems": 8, "items": {"type": "integer", "minimum": 1}},
                        "voice": {"type": "string", "enum": ["A", "B"]},
                        "notes": {"type": "string", "maxLength": 2000}
                    }
                }}
            }
        }}}
    })
}

/// The best passages of the selection with their most central sentence, most central first.
#[must_use]
pub fn material(ctx: &Ctx, max: usize) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    let mut used = HashSet::new();
    for s in ctx.central(&ctx.all()) {
        let p = ctx.ix.sents[s].p;
        if used.insert(p) {
            out.push((p, s));
            if out.len() >= max {
                break;
            }
        }
    }
    out
}

/// Ask the model. `Ok(Err(reason))` when a gate refused or nothing usable came back (the caller then
/// takes the No-AI way or says that a model is needed).
#[allow(clippy::too_many_arguments, reason = "one call with its prompt parts")]
pub fn ask(
    conn: &Connection,
    ctx: &Ctx,
    mat: &[(usize, usize)],
    m: AskModel<'_>,
    step: &str,
    prompt_version: &str,
    system: &str,
    task: &str,
    notes: &mut Notes<'_>,
) -> Result<std::result::Result<Answer, String>> {
    if mat.is_empty() {
        return Ok(Err("nothing in the selection to write from".into()));
    }
    let tz = &ctx.tz;
    let mut records: Vec<SourceRecord> = Vec::new();
    let mut ids: Vec<String> = Vec::new();
    for (i, (p, _)) in mat.iter().enumerate() {
        let pass = &ctx.ix.passages[*p];
        let excerpt: String = pass.text.chars().take(1_500).collect();
        let line = format!(
            "[{}] {} \u{b7} {} \u{b7} {} \u{b7} \"{}\"",
            i + 1,
            who(pass, false),
            crate::recall::pack::day(pass.at, tz),
            pass.label,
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
    let schema = schema();
    let context = "The numbered material is given as the records below: material item [n] is the record with id \"rn\". Cite items by their number n in `cites`.";
    let mut spec = CallSpec::new(step, prompt_version, "studio.v1", system, &schema, &records);
    spec.context = Some(context);
    spec.task = task;
    spec.temperature = 0.2;
    spec.max_tokens = 4_000;
    spec.max_input_tokens = 40_000;
    spec.mixing = Mixing::Filter;
    let res = match m.llm.call(&spec, &m.route)? {
        Outcome::Refused(r) => return Ok(Err(r.to_string())),
        Outcome::Answered(r) => r,
    };
    let withheld = u32::try_from(res.withheld.len()).unwrap_or(u32::MAX);
    let Some(part) = res.parts.into_iter().next() else {
        return Ok(Err("the model gave no usable answer".into()));
    };
    // handle `rk` → unit id → material index; only items that were really sent count as evidence
    let idx_of: HashMap<&str, usize> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), i))
        .collect();
    let sent: HashMap<usize, usize> = part
        .handles
        .iter()
        .filter_map(|(h, id)| {
            let k: usize = h.trim_start_matches('r').parse().ok()?;
            Some((k, *idx_of.get(id.as_str())?))
        })
        .collect();
    let mut dropped = 0u32;
    let mut groups = Vec::new();
    for g in part.value["groups"].as_array().into_iter().flatten() {
        let mut statements = Vec::new();
        for st in g["statements"].as_array().into_iter().flatten() {
            let text = st["text"].as_str().unwrap_or_default().trim().to_string();
            let mut refs: Vec<usize> = Vec::new();
            for c in st["cites"].as_array().into_iter().flatten() {
                let Some(k) = c.as_u64().and_then(|k| usize::try_from(k).ok()) else {
                    continue;
                };
                if let Some(mi) = sent.get(&k) {
                    let n = notes.of(mat[*mi].1);
                    if !refs.contains(&n) {
                        refs.push(n);
                    }
                }
            }
            if text.is_empty() || refs.is_empty() {
                dropped += 1;
                continue;
            }
            statements.push(Statement {
                text,
                refs,
                voice: st["voice"].as_str().unwrap_or_default().to_string(),
                notes: st["notes"].as_str().unwrap_or_default().to_string(),
            });
        }
        groups.push(Group {
            key: g["key"].as_str().unwrap_or_default().to_string(),
            title: g["title"].as_str().unwrap_or_default().to_string(),
            statements,
        });
    }
    if groups.iter().all(|g| g.statements.is_empty()) {
        return Ok(Err(format!(
            "the model's statements had no valid source ({dropped} dropped)"
        )));
    }
    Ok(Ok(Answer {
        groups,
        dropped,
        model: part.model,
        withheld,
    }))
}
