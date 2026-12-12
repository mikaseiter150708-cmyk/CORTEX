//! The three model calls of the step, each through `llm::call` only:
//!
//! * `extract.v3` (05 §5.3, §5.4) — one conversation window → entities, facts, carry summary; the
//!   checks of §5.5;
//! * `er_confirm.v1` (§6.2, §6.3) — are two entity descriptions the same thing;
//! * `contradiction.v1` (§7.3) — how an older and a newer fact relate.
//!
//! Schemas and system prompts are the spec's text, kept as files next to this module and compared
//! with the spec in a test.

use super::store::{ConvInfo, Known};
use super::{parse_date, storage_type, EntityDraft, Evidence, FactDraft, Reading, Ref};
use crate::derive::RunTotals;
use crate::llm::budget::BudgetRefusal;
use crate::llm::call::FallbackKind;
use crate::llm::payload::SourceRecord;
use crate::llm::{AiAccess, CallResult, CallSpec, Llm, Outcome, Refusal, Route};
use crate::Result;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

/// Version of the extraction prompt and schema.
pub const EXTRACT_VERSION: &str = "extract.v3";
/// System prompt of §5.4.
pub const EXTRACT_SYSTEM: &str = include_str!("prompts/extract.v3.txt");
/// Schema of §5.3.
pub const EXTRACT_SCHEMA: &str = include_str!("prompts/extract.v3.json");
/// Version of the entity confirmation.
pub const ER_VERSION: &str = "er_confirm.v1";
/// System prompt of §6.3.
pub const ER_SYSTEM: &str = include_str!("prompts/er_confirm.v1.txt");
/// Schema of §6.2.
pub const ER_SCHEMA: &str = include_str!("prompts/er_confirm.v1.json");
/// Version of the contradiction judge.
pub const JUDGE_VERSION: &str = "contradiction.v1";
/// System prompt of §7.3.
pub const JUDGE_SYSTEM: &str = include_str!("prompts/contradiction.v1.txt");
/// Schema of §7.3.
pub const JUDGE_SCHEMA: &str = include_str!("prompts/contradiction.v1.json");

/// Most facts one window may give (§5.5).
pub const MAX_FACTS: usize = 80;
/// Facts below this confidence are dropped (§5.5).
pub const MIN_CONFIDENCE: f64 = 0.5;
/// Most known entities named in the context (§5.1).
pub const MAX_KNOWN: usize = 60;

/// A schema text as JSON.
#[must_use]
pub fn schema(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or(Value::Null)
}

/// The known entities of a window under the handles the model sees (`E1`, `E2`, …).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct KnownList {
    /// `E1 | Tauri | tool | aliases: tauri 2, tauri v2`
    pub lines: Vec<String>,
    /// Handle → entity id.
    pub by_handle: BTreeMap<String, String>,
}

impl KnownList {
    /// Up to 60 entities.
    #[must_use]
    pub fn of(known: &[&Known]) -> Self {
        let mut out = Self::default();
        for (i, k) in known.iter().take(MAX_KNOWN).enumerate() {
            let handle = format!("E{}", i + 1);
            let kind = if k.kind == "company" {
                "organization"
            } else {
                &k.kind
            };
            let mut line = format!("{handle} | {} | {kind}", k.name);
            if !k.aliases.is_empty() {
                line.push_str(" | aliases: ");
                line.push_str(&k.aliases.join(", "));
            }
            out.lines.push(line);
            out.by_handle.insert(handle, k.id.clone());
        }
        out
    }
}

fn day(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms)
        .map(|t| t.strftime("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

/// The `<context>` of an extraction call (§5.1).
#[must_use]
pub fn context(conv: &ConvInfo, known: &KnownList, carry: &str) -> String {
    let mut s = String::new();
    if let Some(t) = conv.title.as_deref().filter(|t| !t.trim().is_empty()) {
        s.push_str("conversation: ");
        s.push_str(t.trim());
        s.push('\n');
    }
    if let Some(p) = &conv.project {
        s.push_str("project: ");
        s.push_str(p);
        s.push('\n');
    }
    if let Some(sp) = &conv.space {
        s.push_str("space: ");
        s.push_str(sp);
        s.push('\n');
    }
    let _ = writeln!(
        s,
        "dates: {} to {}",
        day(conv.started_at),
        day(conv.ended_at)
    );
    s.push_str("<known_entities>\n");
    for l in &known.lines {
        s.push_str(l);
        s.push('\n');
    }
    s.push_str("</known_entities>");
    if !carry.trim().is_empty() {
        s.push_str("\ncarry_summary: ");
        s.push_str(carry.trim());
    }
    s
}

fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

/// The checks of §5.5 that send an answer back for repair: references that point nowhere and dates
/// that are none. Empty when nothing is wrong.
#[must_use]
pub fn extract_checks(value: &Value, known: &KnownList) -> Vec<String> {
    let mut errors = Vec::new();
    let mut keys: Vec<&str> = Vec::new();
    for e in value
        .get("entities")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let key = text(e, "key").unwrap_or_default();
        if keys.contains(&key) {
            errors.push(format!("entity key {key} is used twice"));
        }
        keys.push(key);
        if let Some(id) = text(e, "known_id") {
            if !known.by_handle.contains_key(id) {
                errors.push(format!(
                    "entity {key}: known_id {id} is not in known_entities"
                ));
            }
        }
    }
    let valid = |r: &str| r == "user" || keys.contains(&r) || known.by_handle.contains_key(r);
    for (i, f) in value
        .get("facts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        let n = i + 1;
        let subject = text(f, "subject").unwrap_or_default();
        if !valid(subject) {
            errors.push(format!(
                "fact {n}: subject {subject} is no entity key, known E-id or 'user'"
            ));
        }
        if let Some(o) = f.get("object").and_then(|o| text(o, "entity")) {
            if !valid(o) {
                errors.push(format!(
                    "fact {n}: object.entity {o} is no entity key, known E-id or 'user'"
                ));
            }
        }
        for field in ["valid_from", "valid_to"] {
            if let Some(d) = text(f, field) {
                if parse_date(d).is_none() {
                    errors.push(format!("fact {n}: {field} '{d}' is not an ISO date"));
                }
            }
        }
        if text(f, "predicate") == Some("has_deadline") {
            let d = f
                .get("object")
                .and_then(|o| text(o, "text"))
                .unwrap_or_default();
            if parse_date(d).is_none() {
                errors.push(format!(
                    "fact {n}: has_deadline needs an ISO date as object.text, got '{d}'"
                ));
            }
        }
    }
    errors
}

fn evidence_of(v: &Value) -> Vec<Evidence> {
    v.get("evidence")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|e| {
            // the wrapper put record_id and the offsets next to every quote it found; `r` is never stored
            Some(Evidence {
                record_id: text(e, "record_id")?.to_string(),
                quote_start: Some(e.get("quote_start")?.as_i64()?),
                quote_end: Some(e.get("quote_end")?.as_i64()?),
            })
        })
        .take(3)
        .collect()
}

/// A predicate as the table stores it: lowercase letters and `_` only.
#[must_use]
pub fn stored_predicate(p: &str) -> Option<String> {
    let cleaned: String = p
        .chars()
        .filter(|c| c.is_ascii_lowercase() || *c == '_')
        .collect();
    let cleaned = cleaned
        .split('_')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("_");
    let cleaned = if p.starts_with("x_") && !cleaned.starts_with("x_") {
        format!("x_{cleaned}")
    } else {
        cleaned
    };
    (!cleaned.is_empty() && cleaned != "x").then_some(cleaned)
}

/// Turn a checked answer into a reading: the rules of §5.5 that drop an object instead of asking
/// again. `speakers` maps a record id to who spoke.
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "one rule after the other, as §5.5 lists them"
)]
pub fn finish<S: std::hash::BuildHasher>(
    value: &Value,
    known: &KnownList,
    speakers: &HashMap<String, String, S>,
) -> Reading {
    let mut reading = Reading {
        carry_summary: text(value, "carry_summary").unwrap_or_default().to_string(),
        ..Reading::default()
    };
    let mut refs: HashMap<String, Ref> = HashMap::new();
    refs.insert("user".to_string(), Ref::User);
    for e in value
        .get("entities")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let (Some(key), Some(name), Some(kind)) =
            (text(e, "key"), text(e, "name"), text(e, "type"))
        else {
            continue;
        };
        if kind == "user" {
            refs.insert(key.to_string(), Ref::User);
            continue;
        }
        let evidence = evidence_of(e);
        if evidence.is_empty() || name.trim().is_empty() {
            reading
                .warnings
                .push(format!("entity {name}: no quote found in the records"));
            continue;
        }
        let known_id = text(e, "known_id")
            .and_then(|h| known.by_handle.get(h))
            .cloned();
        reading.entities.push(EntityDraft {
            name: name.trim().to_string(),
            kind: storage_type(kind).to_string(),
            known_id,
            aliases: e
                .get("aliases")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect(),
            description: text(e, "description")
                .map(str::to_string)
                .filter(|d| !d.trim().is_empty()),
            mentions: u32::try_from(evidence.len()).unwrap_or(1),
            evidence,
        });
        refs.insert(key.to_string(), Ref::New(reading.entities.len() - 1));
    }
    for (handle, id) in &known.by_handle {
        refs.entry(handle.clone())
            .or_insert_with(|| Ref::Known(id.clone()));
    }
    let mut facts: Vec<FactDraft> = Vec::new();
    for f in value
        .get("facts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let mut drop = |why: &str| {
            reading.warnings.push(format!(
                "fact {} {}: {why}",
                text(f, "subject").unwrap_or("?"),
                text(f, "predicate").unwrap_or("?")
            ));
        };
        let Some(subject) = text(f, "subject").and_then(|s| refs.get(s)).cloned() else {
            drop("its subject has no evidence");
            continue;
        };
        let Some(predicate) = text(f, "predicate").and_then(stored_predicate) else {
            drop("no predicate");
            continue;
        };
        let object_text = f
            .get("object")
            .and_then(|o| text(o, "text"))
            .unwrap_or_default()
            .trim()
            .to_string();
        if object_text.is_empty() {
            drop("no object");
            continue;
        }
        let confidence = f.get("confidence").and_then(Value::as_f64).unwrap_or(0.0);
        if confidence < MIN_CONFIDENCE {
            drop("confidence below 0.5");
            continue;
        }
        let evidence = evidence_of(f);
        if evidence.is_empty() {
            drop("no quote found in the records");
            continue;
        }
        let asserted_by = text(f, "asserted_by").unwrap_or("user").to_string();
        if asserted_by == "assistant"
            && evidence
                .iter()
                .all(|e| speakers.get(&e.record_id).is_some_and(|s| s == "assistant"))
        {
            drop("asserted by the assistant alone");
            continue;
        }
        let valid_from = text(f, "valid_from").and_then(parse_date);
        let valid_to = text(f, "valid_to").and_then(parse_date);
        if text(f, "valid_from").is_some() && valid_from.is_none()
            || text(f, "valid_to").is_some() && valid_to.is_none()
            || predicate == "has_deadline" && parse_date(&object_text).is_none()
        {
            drop("a date that cannot be read");
            continue;
        }
        if let (Some(a), Some(b)) = (valid_from, valid_to) {
            if b < a {
                drop("valid_to before valid_from");
                continue;
            }
        }
        let negated = f.get("negated").and_then(Value::as_bool).unwrap_or(false);
        facts.push(FactDraft {
            subject,
            predicate,
            object_text,
            object: f
                .get("object")
                .and_then(|o| text(o, "entity"))
                .and_then(|k| refs.get(k))
                .cloned(),
            negated,
            valid_from,
            precision: if valid_from.is_some() {
                text(f, "valid_from_precision")
                    .unwrap_or("unknown")
                    .to_string()
            } else {
                "unknown".to_string()
            },
            valid_to,
            cue: text(f, "temporal_cue").unwrap_or("none").to_string(),
            confidence,
            asserted_by,
            evidence,
        });
    }
    if facts.len() > MAX_FACTS {
        // stable: among equals the earlier fact stays
        facts.sort_by(|a, b| b.confidence.total_cmp(&a.confidence));
        reading.warnings.push(format!(
            "{} facts over the limit of {MAX_FACTS} left out",
            facts.len() - MAX_FACTS
        ));
        facts.truncate(MAX_FACTS);
    }
    reading.facts = facts;
    reading
}

/// What a model call gave.
#[derive(Debug, Clone, PartialEq)]
pub enum Asked<T> {
    /// Checked answers.
    Done(T),
    /// No model answered (a gate refused, or the answer stayed invalid): the unit goes the No-AI
    /// way. The text says why.
    NoAi(String),
    /// The budget does not allow the call: the unit waits.
    Wait(BudgetRefusal),
}

fn totals(r: &CallResult) -> RunTotals {
    RunTotals {
        tokens_in: r.usage.tokens_in,
        tokens_cached: r.usage.tokens_cached,
        tokens_out: r.usage.tokens_out,
        cost_usd: r.cost,
        ..RunTotals::default()
    }
}

fn why(r: &CallResult) -> Asked<Vec<Value>> {
    if let Some(b) = r.fallback.iter().find_map(|f| match &f.kind {
        FallbackKind::Budget(b) => Some(b.clone()),
        _ => None,
    }) {
        return Asked::Wait(b);
    }
    Asked::NoAi(r.fallback.first().map_or_else(
        || "no answer".to_string(),
        |f| match &f.kind {
            FallbackKind::Invalid(errors) => format!("invalid answer: {}", errors.join("; ")),
            FallbackKind::Provider(e) => format!("provider: {e}"),
            FallbackKind::Declined => "the model declined".to_string(),
            FallbackKind::TooLarge => "window too large".to_string(),
            FallbackKind::Budget(b) => b.to_string(),
        },
    ))
}

/// Run one call and hand back the checked answers of all its parts, or why there are none. A call
/// that answered for only some of its records counts as not answered: the unit is read as a whole.
fn ask(
    llm: &Llm<'_>,
    route: &Route<'_>,
    spec: &CallSpec<'_>,
) -> Result<(Asked<Vec<Value>>, RunTotals)> {
    let result = match llm.call(spec, route)? {
        Outcome::Refused(Refusal::Budget(b)) => return Ok((Asked::Wait(b), RunTotals::default())),
        Outcome::Refused(r) => return Ok((Asked::NoAi(r.to_string()), RunTotals::default())),
        Outcome::Answered(r) => r,
    };
    let t = totals(&result);
    if result.parts.is_empty() || !result.fallback.is_empty() {
        return Ok((why(&result), t));
    }
    Ok((
        Asked::Done(result.parts.into_iter().map(|p| p.value).collect()),
        t,
    ))
}

/// Ask a model to read one window (§5). `records` are the window's records in order.
pub fn read_window(
    llm: &Llm<'_>,
    route: &Route<'_>,
    records: &[SourceRecord],
    ctx: &str,
    known: &KnownList,
    ids: (Option<&str>, Option<&str>),
) -> Result<(Asked<Vec<Reading>>, RunTotals)> {
    let schema = schema(EXTRACT_SCHEMA);
    let semantic = |v: &Value| extract_checks(v, known);
    let mut spec = CallSpec::new(
        super::STEP_EXTRACT,
        EXTRACT_VERSION,
        EXTRACT_VERSION,
        EXTRACT_SYSTEM,
        &schema,
        records,
    );
    spec.context = Some(ctx);
    spec.run_id = ids.0;
    spec.job_id = ids.1;
    spec.semantic = Some(&semantic);
    let speakers: HashMap<String, String> = records
        .iter()
        .map(|r| (r.id.clone(), r.speaker.clone()))
        .collect();
    let (asked, t) = ask(llm, route, &spec)?;
    Ok((
        match asked {
            Asked::Done(values) => {
                Asked::Done(values.iter().map(|v| finish(v, known, &speakers)).collect())
            }
            Asked::NoAi(w) => Asked::NoAi(w),
            Asked::Wait(b) => Asked::Wait(b),
        },
        t,
    ))
}

/// One side of a pair an entity confirmation is asked about.
#[derive(Debug, Clone, PartialEq)]
pub struct Side {
    /// Name.
    pub name: String,
    /// Type.
    pub kind: String,
    /// Other names.
    pub aliases: Vec<String>,
    /// Short description.
    pub description: Option<String>,
    /// Up to three sentences from the records.
    pub context: Vec<String>,
}

impl Side {
    fn text(&self, label: &str) -> String {
        let mut s = format!("{label}: name: {} | type: {}", self.name, self.kind);
        if !self.aliases.is_empty() {
            s.push_str(" | aliases: ");
            s.push_str(&self.aliases.join(", "));
        }
        if let Some(d) = &self.description {
            s.push_str(" | description: ");
            s.push_str(d);
        }
        for c in self.context.iter().take(3) {
            let _ = write!(s, "\n{label} context: {c}");
        }
        s
    }
}

/// A verdict of `er_confirm.v1`.
#[derive(Debug, Clone, PartialEq)]
pub struct ErVerdict {
    /// `same`, `different`, `unsure`.
    pub verdict: String,
    /// 0..1
    pub confidence: f64,
    /// Best full name, if `same`.
    pub canonical_name: Option<String>,
    /// One sentence.
    pub reason: String,
}

fn pair_checks(value: &Value, list: &str, n: usize) -> Vec<String> {
    let mut errors = Vec::new();
    let got: Vec<&str> = value
        .get(list)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|p| text(p, "pair"))
        .collect();
    for i in 1..=n {
        let label = format!("p{i}");
        match got.iter().filter(|g| **g == label).count() {
            1 => {}
            0 => errors.push(format!("no entry for pair {label}")),
            _ => errors.push(format!("more than one entry for pair {label}")),
        }
    }
    for g in got {
        if g.strip_prefix('p')
            .and_then(|d| d.parse::<usize>().ok())
            .is_none_or(|i| i == 0 || i > n)
        {
            errors.push(format!("{g} is not one of the pairs"));
        }
    }
    errors
}

/// Ask a model about entity pairs (§6.2, §6.3): `pairs[i]` is pair `p{i+1}`. The descriptions travel
/// as derived records, so every gate of `llm::call` applies; `access` of a pair is the strictest of
/// the records it was read from. Returns one verdict per pair, in order.
pub fn confirm_entities(
    llm: &Llm<'_>,
    route: &Route<'_>,
    pairs: &[(Side, Side, AiAccess)],
    ids: (Option<&str>, Option<&str>),
) -> Result<(Asked<Vec<ErVerdict>>, RunTotals)> {
    let records: Vec<SourceRecord> = pairs
        .iter()
        .enumerate()
        .map(|(i, (a, b, access))| {
            let label = format!("p{}", i + 1);
            SourceRecord::derived(
                &label,
                "other",
                &format!("pair: {label}\n{}\n{}", a.text("A"), b.text("B")),
                *access,
            )
        })
        .collect();
    let schema = schema(ER_SCHEMA);
    let n = pairs.len();
    let semantic = |v: &Value| pair_checks(v, "pairs", n);
    let mut spec = CallSpec::new(
        super::STEP_RESOLVE,
        ER_VERSION,
        ER_VERSION,
        ER_SYSTEM,
        &schema,
        &records,
    );
    spec.run_id = ids.0;
    spec.job_id = ids.1;
    spec.semantic = Some(&semantic);
    let (asked, t) = ask(llm, route, &spec)?;
    let values = match asked {
        Asked::Done(v) => v,
        Asked::NoAi(w) => return Ok((Asked::NoAi(w), t)),
        Asked::Wait(b) => return Ok((Asked::Wait(b), t)),
    };
    // the pairs of one call are judged together; a split call would number them anew
    let [value] = values.as_slice() else {
        return Ok((
            Asked::NoAi("the pairs were not answered in one piece".to_string()),
            t,
        ));
    };
    let mut out = Vec::with_capacity(n);
    for i in 1..=n {
        let label = format!("p{i}");
        let Some(p) = value
            .get("pairs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find(|p| text(p, "pair") == Some(&label))
        else {
            return Ok((Asked::NoAi(format!("no entry for pair {label}")), t));
        };
        out.push(ErVerdict {
            verdict: text(p, "verdict").unwrap_or("unsure").to_string(),
            confidence: p.get("confidence").and_then(Value::as_f64).unwrap_or(0.0),
            canonical_name: text(p, "canonical_name")
                .map(str::to_string)
                .filter(|s| !s.trim().is_empty()),
            reason: text(p, "reason").unwrap_or_default().to_string(),
        });
    }
    Ok((Asked::Done(out), t))
}

/// A judgement of `contradiction.v1`.
#[derive(Debug, Clone, PartialEq)]
pub struct Judgement {
    /// One of the six relations of §7.3.
    pub relation: String,
    /// 0..1
    pub confidence: f64,
    /// When the world changed (ms), if the evidence shows it.
    pub valid_switch_date: Option<i64>,
    /// One sentence.
    pub reason: String,
}

/// Ask the judge about fact pairs (§7.3): `pairs[i]` is pair `p{i+1}`, each a text with OLD and NEW,
/// their quotes and dates. Returns one judgement per pair, in order.
pub fn judge_facts(
    llm: &Llm<'_>,
    route: &Route<'_>,
    pairs: &[(String, AiAccess)],
    ids: (Option<&str>, Option<&str>),
) -> Result<(Asked<Vec<Judgement>>, RunTotals)> {
    let records: Vec<SourceRecord> = pairs
        .iter()
        .enumerate()
        .map(|(i, (body, access))| {
            let label = format!("p{}", i + 1);
            SourceRecord::derived(&label, "other", &format!("pair: {label}\n{body}"), *access)
        })
        .collect();
    let schema = schema(JUDGE_SCHEMA);
    let n = pairs.len();
    let semantic = |v: &Value| {
        let mut errors = pair_checks(v, "judgements", n);
        for j in v
            .get("judgements")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(d) = text(j, "valid_switch_date") {
                if parse_date(d).is_none() {
                    errors.push(format!("valid_switch_date '{d}' is not an ISO date"));
                }
            }
        }
        errors
    };
    let mut spec = CallSpec::new(
        super::STEP_RECONCILE,
        JUDGE_VERSION,
        JUDGE_VERSION,
        JUDGE_SYSTEM,
        &schema,
        &records,
    );
    spec.run_id = ids.0;
    spec.job_id = ids.1;
    spec.semantic = Some(&semantic);
    let (asked, t) = ask(llm, route, &spec)?;
    let values = match asked {
        Asked::Done(v) => v,
        Asked::NoAi(w) => return Ok((Asked::NoAi(w), t)),
        Asked::Wait(b) => return Ok((Asked::Wait(b), t)),
    };
    let [value] = values.as_slice() else {
        return Ok((
            Asked::NoAi("the pairs were not answered in one piece".to_string()),
            t,
        ));
    };
    let mut out = Vec::with_capacity(n);
    for i in 1..=n {
        let label = format!("p{i}");
        let Some(j) = value
            .get("judgements")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find(|j| text(j, "pair") == Some(&label))
        else {
            return Ok((Asked::NoAi(format!("no entry for pair {label}")), t));
        };
        out.push(Judgement {
            relation: text(j, "relation")
                .unwrap_or("conflict_unclear")
                .to_string(),
            confidence: j.get("confidence").and_then(Value::as_f64).unwrap_or(0.0),
            valid_switch_date: text(j, "valid_switch_date").and_then(parse_date),
            reason: text(j, "reason").unwrap_or_default().to_string(),
        });
    }
    Ok((Asked::Done(out), t))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::validate::{check_schema, unsupported_keywords};
    use serde_json::json;

    #[test]
    fn prompts_and_schemas_are_the_spec_text() {
        let spec = std::fs::read_to_string(format!(
            "{}/../../spec/05_gedaechtnis_recall.md",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        for (name, body) in [
            ("extract.v3 prompt (§5.4)", EXTRACT_SYSTEM),
            ("extract.v3 schema (§5.3)", EXTRACT_SCHEMA),
            ("er_confirm.v1 prompt (§6.3)", ER_SYSTEM),
            ("er_confirm.v1 schema (§6.2)", ER_SCHEMA),
            ("contradiction.v1 prompt (§7.3)", JUDGE_SYSTEM),
            ("contradiction.v1 schema (§7.3)", JUDGE_SCHEMA),
        ] {
            assert!(
                spec.contains(body.trim_end()),
                "{name} differs from the spec"
            );
        }
        assert!(EXTRACT_SYSTEM
            .starts_with("{{PREAMBLE}}\n\nTASK: Extract the entities and atomic facts"));
        assert!(EXTRACT_SYSTEM
            .trim_end()
            .ends_with(r#"Return {"entities": [...], "facts": [...], "carry_summary": "..."}."#));
        assert!(
            ER_SYSTEM.starts_with("{{PREAMBLE}}\n\nTASK: Decide whether two entity descriptions")
        );
        assert!(JUDGE_SYSTEM.starts_with("{{PREAMBLE}}\n\nTASK: You see pairs of facts"));
        for s in [EXTRACT_SCHEMA, ER_SCHEMA, JUDGE_SCHEMA] {
            let v = schema(s);
            assert!(v.is_object());
            assert_eq!(unsupported_keywords(&v), Vec::<String>::new());
        }
        assert_eq!(schema(EXTRACT_SCHEMA)["$id"], "cortex/extract.v3");
        assert_eq!(schema(ER_SCHEMA)["$id"], "cortex/er_confirm.v1");
        assert_eq!(schema(JUDGE_SCHEMA)["$id"], "cortex/contradiction.v1");
    }

    fn known() -> KnownList {
        KnownList::of(&[&Known {
            id: "ent_BLENDER".into(),
            name: "Blender".into(),
            kind: "tool".into(),
            aliases: vec!["blender 4".into()],
            description: None,
            by_user: false,
        }])
    }

    #[test]
    fn known_entities_travel_under_handles() {
        let k = known();
        assert_eq!(k.lines, vec!["E1 | Blender | tool | aliases: blender 4"]);
        assert_eq!(k.by_handle["E1"], "ent_BLENDER");
        let conv = ConvInfo {
            id: "conv_X".into(),
            title: Some("Studio".into()),
            space: Some("Business".into()),
            project_id: None,
            project: Some("drift-film".into()),
            project_path: None,
            project_entity: None,
            started_at: 0,
            ended_at: 86_400_000,
        };
        let c = context(&conv, &k, "Der User baut einen Film.");
        assert_eq!(
            c,
            "conversation: Studio\nproject: drift-film\nspace: Business\ndates: 1970-01-01 to 1970-01-02\n\
             <known_entities>\nE1 | Blender | tool | aliases: blender 4\n</known_entities>\n\
             carry_summary: Der User baut einen Film."
        );
        assert!(!c.contains("ent_BLENDER"), "no real id leaves");
    }

    #[test]
    #[allow(clippy::too_many_lines, reason = "one answer with every case of §5.5")]
    fn checks_of_5_5() {
        let k = known();
        let ev = |id: &str| json!([{"r": "r1", "quote": "q", "record_id": id, "quote_start": 0, "quote_end": 1}]);
        let fact = |subject: &str, predicate: &str, object: Value, extra: Value| {
            let mut f = json!({"subject": subject, "predicate": predicate, "object": object,
                "valid_from": null, "valid_from_precision": "unknown", "temporal_cue": "none",
                "confidence": 0.9, "asserted_by": "user", "evidence": ev("rec_U")});
            for (key, v) in extra.as_object().unwrap() {
                f[key] = v.clone();
            }
            f
        };
        let answer = json!({
            "entities": [
                {"key": "e1", "name": "Clx Visuals GmbH", "type": "organization", "known_id": null, "aliases": [], "evidence": ev("rec_U")},
                {"key": "e2", "name": "Blender", "type": "tool", "known_id": "E1", "aliases": ["blender 4.2"], "evidence": ev("rec_U")},
                {"key": "e3", "name": "Ghost", "type": "tool", "known_id": null, "aliases": [], "evidence": []}
            ],
            "facts": [
                fact("user", "works_at", json!({"text": "Clx Visuals GmbH", "entity": "e1"}), json!({"valid_from": "2026-03-01", "valid_from_precision": "month", "temporal_cue": "since"})),
                fact("e1", "uses", json!({"text": "Blender 4.2", "entity": "e2"}), json!({})),
                fact("E1", "x_h264_export", json!({"text": "yes"}), json!({})),
                fact("user", "uses", json!({"text": "weak"}), json!({"confidence": 0.4})),
                fact("user", "uses", json!({"text": "suggested"}), json!({"asserted_by": "assistant", "evidence": ev("rec_A")})),
                fact("user", "uses", json!({"text": "accepted"}), json!({"asserted_by": "assistant", "evidence": [ev("rec_A")[0], ev("rec_U")[0]]})),
                fact("user", "lives_in", json!({"text": "Bern"}), json!({"valid_from": "2026-05-01", "valid_to": "2026-01-01"})),
                fact("e3", "uses", json!({"text": "x"}), json!({})),
                fact("user", "uses", json!({"text": "no quote"}), json!({"evidence": []})),
                fact("user", "has_deadline", json!({"text": "soon"}), json!({}))
            ],
            "carry_summary": "Der User arbeitet bei Clx Visuals."
        });
        assert_eq!(
            check_schema(&schema(EXTRACT_SCHEMA), &{
                let mut a = answer.clone();
                // the two facts the schema itself refuses are not part of this check
                let facts = a["facts"].as_array_mut().unwrap();
                facts.retain(|f| f["evidence"].as_array().is_some_and(|e| !e.is_empty()));
                a["entities"].as_array_mut().unwrap().pop();
                a
            }),
            Vec::<String>::new()
        );
        // repair: only what points nowhere or is no date
        assert_eq!(
            extract_checks(&answer, &k),
            vec!["fact 10: has_deadline needs an ISO date as object.text, got 'soon'"]
        );
        let bad = json!({"entities": [{"key": "e1", "known_id": "E9"}, {"key": "e1"}],
            "facts": [{"subject": "e7", "predicate": "uses", "object": {"text": "x", "entity": "ent_REAL"}, "valid_from": "März"}]});
        assert_eq!(extract_checks(&bad, &k).len(), 5);
        let speakers: HashMap<String, String> = [
            ("rec_U".to_string(), "user".to_string()),
            ("rec_A".to_string(), "assistant".to_string()),
        ]
        .into();
        let r = finish(&answer, &k, &speakers);
        assert_eq!(
            r.entities.len(),
            2,
            "an entity without a found quote is dropped"
        );
        assert_eq!(r.entities[0].kind, "company");
        assert_eq!(r.entities[1].known_id.as_deref(), Some("ent_BLENDER"));
        let kept: Vec<(&str, &str)> = r
            .facts
            .iter()
            .map(|f| (f.predicate.as_str(), f.object_text.as_str()))
            .collect();
        assert_eq!(
            kept,
            vec![
                ("works_at", "Clx Visuals GmbH"),
                ("uses", "Blender 4.2"),
                ("x_h_export", "yes"),
                ("uses", "accepted")
            ]
        );
        assert_eq!(r.facts[0].subject, Ref::User);
        assert_eq!(r.facts[0].object, Some(Ref::New(0)));
        assert_eq!(r.facts[0].valid_from, parse_date("2026-03-01"));
        assert_eq!(r.facts[0].precision, "month");
        assert_eq!(r.facts[1].subject, Ref::New(0));
        assert_eq!(r.facts[2].subject, Ref::Known("ent_BLENDER".into()));
        assert_eq!(r.warnings.len(), 7, "{:?}", r.warnings);
        assert_eq!(r.carry_summary, "Der User arbeitet bei Clx Visuals.");
        // more than 80 facts: the most confident stay
        let many: Vec<Value> = (0..90)
            .map(|i| {
                fact(
                    "user",
                    "uses",
                    json!({"text": format!("tool {i}")}),
                    json!({"confidence": if i < 10 { 0.6 } else { 0.9 }}),
                )
            })
            .collect();
        let r = finish(
            &json!({"entities": [], "facts": many, "carry_summary": ""}),
            &k,
            &speakers,
        );
        assert_eq!(r.facts.len(), MAX_FACTS);
        assert!(r.facts.iter().all(|f| f.confidence > 0.8));
        assert!(r.warnings[0].contains("10 facts over the limit"));
    }

    #[test]
    fn pairs_must_all_be_answered_once() {
        let v = json!({"pairs": [{"pair": "p1"}, {"pair": "p1"}, {"pair": "p4"}]});
        let e = pair_checks(&v, "pairs", 2);
        assert_eq!(
            e,
            vec![
                "more than one entry for pair p1",
                "no entry for pair p2",
                "p4 is not one of the pairs"
            ]
        );
        let fine = json!({"pairs": [{"pair": "p2"}, {"pair": "p1"}]});
        assert_eq!(pair_checks(&fine, "pairs", 2), Vec::<String>::new());
    }
}
