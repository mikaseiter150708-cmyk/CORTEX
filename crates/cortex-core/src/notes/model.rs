//! The way through a language model (05 §12.4–§12.7): the material of a target, the prompt
//! `note_write.v3` and the schema `note.v3` word for word from the spec, the call through
//! `llm::call` — nothing else talks to a provider — and the validation. Quotes are checked
//! strictly here (exact or normalised, never by similarity): a note shows them as the person's own
//! words.

use super::material::Material;
use super::store::{self, Stored};
use super::text::{clip, find_strict, same_key};
use super::{Draft, Evidence, Section, Statement, STEP};
use crate::derive::RunTotals;
use crate::llm::call::FallbackKind;
use crate::llm::payload::{self, GateOptions, SourceRecord};
use crate::llm::steps::limits;
use crate::llm::{AiAccess, CallSpec, Llm, Mode, Outcome, Refusal, Route, Target};
use crate::Result;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Prompt version.
pub const PROMPT_VERSION: &str = "note_write.v3";
/// Schema version.
pub const SCHEMA_VERSION: &str = "note.v3";
/// The system prompt of 05 §12.6, word for word.
pub const SYSTEM: &str = include_str!("prompts/note_write.v3.txt");
/// The schema of 05 §12.5, word for word.
pub const SCHEMA_JSON: &str = include_str!("prompts/note.v3.json");
/// Longest rendered note in words (§12.7).
pub const MAX_WORDS: usize = 1_200;
/// The same for a local model.
pub const MAX_WORDS_LOCAL: usize = 600;
/// Share of statements that may lose their evidence before the answer goes back for repair.
pub const DROP_SHARE: f64 = 0.30;
/// Temperature of note prose (05 §0.3).
pub const TEMPERATURE: f64 = 0.3;

/// The schema `note.v3` as JSON.
#[must_use]
pub fn schema() -> Value {
    serde_json::from_str(SCHEMA_JSON).unwrap_or(Value::Null)
}

/// What the short names in `<material>` stand for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Labels {
    /// `F1`, `D1`, `L1`, `X1`, `Y1` → `(object type, id)`.
    pub objects: BTreeMap<String, (String, String)>,
    /// `S1` → id of the stored statement.
    pub statements: BTreeMap<String, String>,
}

/// The `<material>` block of §12.4: facts, decisions, lessons, dead ends and open directions under
/// short names with the words they rest on, and — for an update — the statements that stand.
/// `handles`: record id → handle of this call.
pub fn material_text(
    conn: &rusqlite::Connection,
    m: &Material,
    existing: &[Stored],
    handles: &BTreeMap<String, String>,
    now: i64,
) -> Result<(String, Labels)> {
    let mut labels = Labels::default();
    let mut out = String::from("<material>\n");
    let _ = writeln!(out, "subject: {}", m.title);
    let _ = writeln!(out, "kind: {}", m.target.kind.as_str());
    let _ = writeln!(out, "status by dates: {}", m.status_word(now));
    let quote = |record: &str, start: usize, end: usize| -> Result<Option<String>> {
        let Some(h) = handles.get(record) else {
            return Ok(None);
        };
        Ok(store::quoted(conn, record, start, end)?.map(|q| format!("{h} \"{}\"", clip(&q, 200))))
    };
    let groups: [(&str, &str, &[super::material::Obj]); 5] = [
        ("facts", "F", &m.facts),
        ("decisions", "D", &m.decisions),
        ("lessons", "L", &m.lessons),
        ("dead ends", "X", &m.dead_ends),
        ("open directions", "Y", &m.directions),
    ];
    for (heading, letter, list) in groups {
        if list.is_empty() {
            continue;
        }
        let _ = writeln!(out, "{heading}:");
        for (i, o) in list.iter().enumerate() {
            let label = format!("{letter}{}", i + 1);
            let _ = write!(out, "{label}: {}", clip(&o.text, 280));
            for (record, start, end) in &o.quotes {
                if let Some(q) = quote(record, *start, *end)? {
                    let _ = write!(out, " | {q}");
                }
            }
            out.push('\n');
            labels
                .objects
                .insert(label, (o.object_type.to_string(), o.id.clone()));
        }
    }
    if !existing.is_empty() {
        out.push_str("existing statements:\n");
        for (i, s) in existing.iter().enumerate() {
            let label = format!("S{}", i + 1);
            let _ = write!(out, "{label} [{}]: {}", s.section.name(), s.text);
            for e in &s.evidence {
                match e {
                    Evidence::Quote {
                        record_id,
                        start,
                        end,
                    } => {
                        if let Some(q) = quote(record_id, *start, *end)? {
                            let _ = write!(out, " | {q}");
                        }
                    }
                    Evidence::Object {
                        object_type,
                        object_id,
                    } => {
                        let known = labels
                            .objects
                            .iter()
                            .find(|(_, (t, id))| t == object_type && id == object_id);
                        if let Some((l, _)) = known {
                            let _ = write!(out, " | {l}");
                        }
                    }
                }
            }
            out.push('\n');
            labels.statements.insert(label, s.id.clone());
        }
    }
    out.push_str("</material>");
    Ok((out, labels))
}

fn statements_of(value: &Value) -> impl Iterator<Item = (Option<Section>, &Value)> {
    value
        .get("sections")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .flat_map(|s| {
            let section = s
                .get("name")
                .and_then(Value::as_str)
                .and_then(Section::parse);
            s.get("statements")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(move |st| (section, st))
        })
}

/// The checks of §12.7 that send an answer back for repair, in words the model can act on.
/// `texts`: handle → text of the record; `kept`: `S…` → text of the stored statement.
#[must_use]
pub fn repair_checks(
    value: &Value,
    head: Section,
    labels: &Labels,
    texts: &BTreeMap<String, String>,
    kept: &BTreeMap<String, String>,
    max_words: usize,
) -> Vec<String> {
    let mut errors = Vec::new();
    let mut have: Vec<Section> = Vec::new();
    let (mut total, mut lost, mut words) = (0_usize, 0_usize, 0_usize);
    let mut failed: Vec<String> = Vec::new();
    for (section, st) in statements_of(value) {
        let Some(section) = section else { continue };
        let section = if matches!(section, Section::WhatItIs | Section::Summary) {
            head
        } else {
            section
        };
        have.push(section);
        total += 1;
        let text = st.get("text").and_then(Value::as_str).unwrap_or_default();
        words += text.split_whitespace().count();
        if let Some(id) = st.get("existing_id").and_then(Value::as_str) {
            match kept.get(id) {
                None => errors.push(format!("existing_id {id} does not exist in <material>.")),
                Some(old) if same_key(old) == same_key(text) => continue,
                Some(_) => {}
            }
        }
        let mut quotes = 0;
        let mut refs = 0;
        for e in st
            .get("evidence")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(r) = e.get("object_ref").and_then(Value::as_str) {
                if labels.objects.contains_key(r) {
                    refs += 1;
                }
                continue;
            }
            let handle = e.get("r").and_then(Value::as_str).unwrap_or_default();
            let quote = e.get("quote").and_then(Value::as_str).unwrap_or_default();
            words += quote.split_whitespace().count();
            if texts
                .get(handle)
                .is_some_and(|t| find_strict(quote, t).is_some())
            {
                quotes += 1;
            } else {
                failed.push(format!("\"{}\" ({handle})", clip(quote, 80)));
            }
        }
        if quotes == 0 && (section.needs_quote() || refs == 0) {
            lost += 1;
        }
    }
    for required in [head, Section::WhereItStands] {
        if !have.contains(&required) {
            errors.push(format!("Section {} is required.", required.name()));
        }
    }
    #[allow(clippy::cast_precision_loss, reason = "a share of statements")]
    if total > 0 && lost as f64 / total as f64 > DROP_SHARE {
        failed.truncate(crate::llm::validate::MAX_REPAIR_ERRORS);
        errors.push(format!(
            "The following quotes do not occur verbatim in their records: {}",
            failed.join("; ")
        ));
    }
    if words > max_words {
        errors.push("Shorten to the most important statements.".to_string());
    }
    errors
}

/// What asking a model gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Written {
    /// A validated draft.
    Draft(Draft),
    /// No model answered usably (a gate refused, the answer stayed invalid, too little survived the
    /// quote check): the note is built without one. The text says why.
    NoAi(String),
    /// The budget does not allow the call: the note waits.
    Wait(String),
}

/// Turn a validated answer into a draft: every `{r, quote}` checked strictly against its record,
/// every `object_ref` translated, statements without evidence left out.
pub fn finish(
    conn: &rusqlite::Connection,
    value: &Value,
    m: &Material,
    labels: &Labels,
    existing: &[Stored],
    now: i64,
) -> Result<Draft> {
    let head = m.target.kind.head();
    let by_id: BTreeMap<&str, &Stored> = existing.iter().map(|s| (s.id.as_str(), s)).collect();
    let mut statements = Vec::new();
    for (section, st) in statements_of(value) {
        let Some(section) = section else { continue };
        let section = if matches!(section, Section::WhatItIs | Section::Summary) {
            head
        } else {
            section
        };
        let text = clip(
            st.get("text").and_then(Value::as_str).unwrap_or_default(),
            super::build::STATEMENT_MAX,
        );
        let old = st
            .get("existing_id")
            .and_then(Value::as_str)
            .and_then(|l| labels.statements.get(l))
            .and_then(|id| by_id.get(id.as_str()).copied());
        if let Some(old) = old.filter(|o| same_key(&o.text) == same_key(&text)) {
            // kept: the stored statement stays as it is, with its evidence
            statements.push(Statement {
                section: old.section,
                text: old.text.clone(),
                evidence: old.evidence.clone(),
                existing: Some(old.id.clone()),
            });
            continue;
        }
        let mut evidence = Vec::new();
        for e in st
            .get("evidence")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(r) = e.get("object_ref").and_then(Value::as_str) {
                if let Some((object_type, object_id)) = labels.objects.get(r) {
                    evidence.push(Evidence::Object {
                        object_type: object_type.clone(),
                        object_id: object_id.clone(),
                    });
                }
                continue;
            }
            let (Some(record_id), Some(quote)) = (
                e.get("record_id").and_then(Value::as_str),
                e.get("quote").and_then(Value::as_str),
            ) else {
                continue;
            };
            let Some(rec) = super::material::record(conn, record_id)? else {
                continue;
            };
            if let Some((start, end)) = find_strict(quote, &rec.text) {
                evidence.push(Evidence::Quote {
                    record_id: rec.id,
                    start,
                    end,
                });
            }
        }
        let has_quote = evidence.iter().any(|e| matches!(e, Evidence::Quote { .. }));
        if text.is_empty() || evidence.is_empty() || (section.needs_quote() && !has_quote) {
            continue;
        }
        statements.push(Statement {
            section,
            text,
            evidence,
            existing: old.map(|o| o.id.clone()),
        });
    }
    let retire = value
        .get("ops")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|o| o.get("op").and_then(Value::as_str) == Some("retire"))
        .filter_map(|o| {
            let id = labels
                .statements
                .get(o.get("id").and_then(Value::as_str)?)?;
            let reason = o.get("reason").and_then(Value::as_str).unwrap_or_default();
            Some((id.clone(), reason.to_string()))
        })
        .collect();
    let status_word = value
        .get("status_word")
        .and_then(Value::as_str)
        .filter(|s| matches!(*s, "done" | "abandoned"))
        .map_or_else(|| m.status_word(now).to_string(), str::to_string);
    Ok(Draft {
        // an area, project or entity is called by its name (§12.1); only a topic gets a model's title
        title: clip(&m.title, 120),
        status_word,
        statements,
        whole: existing.is_empty(),
        retire,
    })
}

/// Ask a model for the note of one target, or for its update when statements exist. Every gate of
/// `llm::call` applies.
#[allow(
    clippy::too_many_lines,
    reason = "one call: records, material, checks, answer"
)]
pub fn write(
    llm: &Llm<'_>,
    route: &Route<'_>,
    m: &Material,
    existing: &[Stored],
    local: bool,
    ids: (Option<&str>, Option<&str>),
) -> Result<(Written, RunTotals)> {
    let mut totals = RunTotals::default();
    let now = llm.clock.now_ms();
    // records: the most important ones; for an update what the statements quote and what is new
    let mut wanted: Vec<&str> = Vec::new();
    if existing.is_empty() {
        wanted.extend(m.records.iter().map(|r| r.id.as_str()));
    } else {
        for e in existing.iter().flat_map(|s| &s.evidence) {
            if let Evidence::Quote { record_id, .. } = e {
                wanted.push(record_id);
            }
        }
        let new = if m.fresh.is_empty() {
            &m.records
        } else {
            &m.fresh
        };
        wanted.extend(new.iter().map(|r| r.id.as_str()));
    }
    let mut seen = std::collections::BTreeSet::new();
    wanted.retain(|id| seen.insert(*id));
    // records without a space count as local_only until they are classified (04 §5)
    let mut records = SourceRecord::load(llm.conn, &wanted, AiAccess::LocalOnly)?;
    let mode = if local { Mode::Local } else { Mode::Api };
    let cap = limits(STEP).map_or(5_000, |l| l.content(mode)) as usize;
    let mut used = 0;
    records.retain(|r| {
        used += llm.tok.count(&r.text);
        used <= cap
    });
    let target = if route.provider.is_remote() {
        Target::Remote
    } else {
        Target::Local
    };
    // the handles the gate will give: the same run of the gate, without a context
    let prepared = payload::prepare(
        &records,
        None,
        &GateOptions {
            target,
            known_persons: &[],
            pseudonymize_local: false,
        },
        llm.tok,
    )
    .ok();
    let mut handles: BTreeMap<String, String> = BTreeMap::new();
    let mut texts: BTreeMap<String, String> = BTreeMap::new();
    for r in prepared.into_iter().flat_map(|p| p.records) {
        handles.insert(r.id, r.handle.clone());
        texts.insert(r.handle, r.stored_text);
    }
    let (context, labels) = material_text(llm.conn, m, existing, &handles, now)?;
    let kept: BTreeMap<String, String> = labels
        .statements
        .iter()
        .filter_map(|(label, id)| {
            existing
                .iter()
                .find(|s| &s.id == id)
                .map(|s| (label.clone(), s.text.clone()))
        })
        .collect();
    let head = m.target.kind.head();
    let max_words = if local { MAX_WORDS_LOCAL } else { MAX_WORDS };
    let schema = schema();
    let semantic = |v: &Value| repair_checks(v, head, &labels, &texts, &kept, max_words);
    let mut spec = CallSpec::new(
        STEP,
        PROMPT_VERSION,
        SCHEMA_VERSION,
        SYSTEM,
        &schema,
        &records,
    );
    spec.context = Some(&context);
    spec.temperature = TEMPERATURE;
    spec.run_id = ids.0;
    spec.job_id = ids.1;
    spec.semantic = Some(&semantic);
    let result = match llm.call(&spec, route)? {
        Outcome::Refused(Refusal::Budget(why)) => {
            return Ok((Written::Wait(why.to_string()), totals))
        }
        Outcome::Refused(why) => return Ok((Written::NoAi(why.to_string()), totals)),
        Outcome::Answered(r) => r,
    };
    totals.tokens_in = result.usage.tokens_in;
    totals.tokens_cached = result.usage.tokens_cached;
    totals.tokens_out = result.usage.tokens_out;
    totals.cost_usd = result.cost;
    if let [part] = result.parts.as_slice() {
        let draft = finish(llm.conn, &part.value, m, &labels, existing, now)?;
        let stands = |s: Section| draft.statements.iter().any(|st| st.section == s);
        if existing.is_empty() && !(stands(head) && stands(Section::WhereItStands)) {
            return Ok((
                Written::NoAi("a required section did not survive the quote check".into()),
                totals,
            ));
        }
        return Ok((Written::Draft(draft), totals));
    }
    let waiting = result.fallback.iter().find_map(|f| match &f.kind {
        FallbackKind::Budget(b) => Some(b.to_string()),
        _ => None,
    });
    if let Some(why) = waiting {
        return Ok((Written::Wait(why), totals));
    }
    let why = match result.fallback.first().map(|f| &f.kind) {
        Some(FallbackKind::Invalid(errors)) => format!("invalid answer: {}", errors.join("; ")),
        Some(FallbackKind::Provider(e)) => format!("provider: {e}"),
        Some(FallbackKind::Declined) => "the model declined".to_string(),
        Some(FallbackKind::TooLarge) => "material too large".to_string(),
        Some(FallbackKind::Budget(b)) => b.to_string(),
        // a note is one unit: an answer in halves is no note
        None => "the material had to be split".to_string(),
    };
    Ok((Written::NoAi(why), totals))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::validate::{check_schema, unsupported_keywords};
    use serde_json::json;

    #[test]
    fn prompt_and_schema_are_the_spec_text() {
        let spec = std::fs::read_to_string(format!(
            "{}/../../spec/05_gedaechtnis_recall.md",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        assert!(SYSTEM
            .starts_with("{{PREAMBLE}}\n\nTASK: Write or update a memory note about ONE subject"));
        assert!(SYSTEM.trim_end().ends_with("Return the JSON object."));
        assert!(
            spec.contains(SYSTEM.trim_end()),
            "note_write.v3 differs from 05 §12.6"
        );
        assert!(
            spec.contains(SCHEMA_JSON.trim_end()),
            "note.v3 differs from 05 §12.5"
        );
        let s = schema();
        assert_eq!(s["$id"], "cortex/note.v3");
        assert_eq!(unsupported_keywords(&s), Vec::<String>::new());
        assert!(crate::llm::system_prompt(SYSTEM).starts_with(crate::llm::PREAMBLE));
        assert!(spec.contains(super::super::NOTICE));
        // the example shapes of the schema are accepted, a statement without evidence is not
        let ok = json!({"title":"Drift film","status_word":"active","ops":[],"sections":[{"name":"SUMMARY","statements":[
            {"text":"A short film.","evidence":[{"r":"r1","quote":"ein kurzer film"}]},
            {"text":"Ask first.","evidence":[{"object_ref":"L1"}]}]}]});
        assert_eq!(check_schema(&s, &ok), Vec::<String>::new());
        let bare = json!({"title":"x","status_word":"active","ops":[],"sections":[{"name":"SUMMARY","statements":[
            {"text":"A short film.","evidence":[]}]}]});
        assert_ne!(check_schema(&s, &bare), Vec::<String>::new());
    }

    #[test]
    fn repair_checks_of_12_7() {
        let texts: BTreeMap<String, String> = [(
            "r1".to_string(),
            "Der Film wird ein kurzer Drift-Film.".to_string(),
        )]
        .into();
        let mut labels = Labels::default();
        labels
            .objects
            .insert("L1".into(), ("lesson".into(), "les_x".into()));
        let kept = BTreeMap::new();
        let check = |v: &Value| repair_checks(v, Section::Summary, &labels, &texts, &kept, 1_200);
        let st = |section: &str, quote: &str| json!({"name": section, "statements": [{"text": "A statement.", "evidence": [{"r": "r1", "quote": quote}]}]});
        let good = json!({"sections": [st("SUMMARY", "ein kurzer Drift-Film"), st("WHERE IT STANDS", "Der Film wird")]});
        assert_eq!(check(&good), Vec::<String>::new());
        // a required section is missing
        let e = check(&json!({"sections": [st("SUMMARY", "ein kurzer Drift-Film")]}));
        assert_eq!(e, ["Section WHERE IT STANDS is required."]);
        // a quote that is almost right is not a quote: more than 30 % of the statements fall
        let e = check(
            &json!({"sections": [st("SUMMARY", "ein kurzer Drift Film"), st("WHERE IT STANDS", "Der Film wird")]}),
        );
        assert_eq!(e.len(), 1);
        assert!(e[0].starts_with("The following quotes do not occur verbatim in their records: \"ein kurzer Drift Film\" (r1)"));
        // an object reference is not enough where quotes are a must
        let only_ref = json!({"sections": [st("SUMMARY", "ein kurzer Drift-Film"),
            {"name": "WHERE IT STANDS", "statements": [{"text": "x", "evidence": [{"object_ref": "L1"}]}]}]});
        assert_eq!(check(&only_ref).len(), 1);
        // an unknown existing statement, and a note that is too long
        let unknown = json!({"sections": [st("SUMMARY", "ein kurzer Drift-Film"), st("WHERE IT STANDS", "Der Film wird"),
            {"name": "LESSONS", "statements": [{"existing_id": "S9", "text": "x", "evidence": [{"object_ref": "L1"}]}]}]});
        assert_eq!(
            check(&unknown),
            ["existing_id S9 does not exist in <material>."]
        );
        assert_eq!(
            repair_checks(&good, Section::Summary, &labels, &texts, &kept, 5),
            ["Shorten to the most important statements."]
        );
    }
}
