//! Jobs J8 and J9 with a language model (05 §13.2–§13.5): records go through `llm::call`, the
//! answer is checked, and what holds becomes drafts of directions, dead ends and outcomes.
//!
//! The schema `directions.v2` and the system prompt of the same name are the spec's text, kept as
//! files next to this module and compared with the spec in a test. J9 uses the same schema and
//! prompt for its pre-check and reads only `outcomes` from the answer (§13.4).

use super::store::{DeadEndDraft, DirectionDraft, Open, OutcomeDraft};
use crate::derive::RunTotals;
use crate::lessons::signals::{Speaker, Turn};
use crate::llm::budget::BudgetRefusal;
use crate::llm::payload::SourceRecord;
use crate::llm::{AiAccess, CallSpec, Llm, Outcome, Refusal, Route};
use crate::prefs::extract::{usage, why_not};
use crate::prefs::Evidence;
use crate::Result;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Version of the system prompt.
pub const PROMPT_VERSION: &str = "directions.v2";
/// Version of the answer schema.
pub const SCHEMA_VERSION: &str = "directions.v2";
/// The system prompt of 05 §13.3, verbatim.
pub const SYSTEM: &str = include_str!("prompts/directions.v2.txt");
/// The schema of 05 §13.2, verbatim.
pub const SCHEMA_JSON: &str = include_str!("prompts/directions.v2.json");
/// Most open directions listed in `<context>`.
pub const MAX_KNOWN: usize = 30;

/// The schema `directions.v2` as JSON.
#[must_use]
pub fn schema() -> Value {
    serde_json::from_str(SCHEMA_JSON).unwrap_or(Value::Null)
}

/// The `<context>` of §13.3: the open directions of the project or topic under Y-ids.
#[must_use]
pub fn context(project: Option<&str>, space: Option<&str>, known: &[Open]) -> String {
    let mut s = format!(
        "project: {}\nspace: {}\nopen_directions:",
        project.unwrap_or("(none)"),
        space.unwrap_or("(unsorted)")
    );
    if known.is_empty() {
        s.push_str(" (none)");
    }
    for (i, d) in known.iter().enumerate() {
        let _ = write!(s, "\nY{}: {}", i + 1, d.statement);
    }
    s
}

/// The direction a Y-id stands for.
fn known_id<'k>(known: &'k [Open], y: &str) -> Option<&'k str> {
    let n: usize = y.strip_prefix('Y')?.parse().ok()?;
    known.get(n.checked_sub(1)?).map(|d| d.id.as_str())
}

/// The drafts of one answer.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drafts {
    /// Directions.
    pub directions: Vec<DirectionDraft>,
    /// Dead ends.
    pub dead_ends: Vec<DeadEndDraft>,
    /// Outcomes of known directions.
    pub outcomes: Vec<OutcomeDraft>,
    /// Objects dropped: no checked quote, no reason, an unknown Y-id.
    pub dropped: u64,
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "a confidence between 0 and 1"
)]
fn confidence(v: &Value) -> f32 {
    v.get("confidence")
        .and_then(Value::as_f64)
        .unwrap_or(0.5)
        .clamp(0.0, 1.0) as f32
}

fn text<'v>(v: &'v Value, key: &str) -> &'v str {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
}

/// Turn one validated answer into drafts. Evidence is what the quote check of `llm::call` left. A
/// direction the person is said to have come up with (`author = human`) must rest on a quote from a
/// user record; a dead end needs its reason (§13.3); an outcome needs a known Y-id.
#[must_use]
pub fn finish(answer: &Value, turns: &[Turn], known: &[Open]) -> Drafts {
    let by_id: BTreeMap<&str, &Turn> = turns.iter().map(|t| (t.id.as_str(), t)).collect();
    let evidence = |object: &Value| -> Vec<Evidence> {
        Evidence::of(object)
            .into_iter()
            .filter(|e| by_id.contains_key(e.record_id.as_str()))
            .collect()
    };
    let by_user = |ev: &[Evidence]| {
        ev.iter().any(|e| {
            by_id
                .get(e.record_id.as_str())
                .is_some_and(|t| t.speaker == Speaker::User)
        })
    };
    let list = |key: &str| {
        answer
            .get(key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let mut out = Drafts::default();
    for d in list("directions") {
        let ev = evidence(&d);
        let author = text(&d, "author");
        if ev.is_empty() || text(&d, "statement").is_empty() || (author == "human" && !by_user(&ev))
        {
            out.dropped += 1;
            continue;
        }
        out.directions.push(DirectionDraft {
            statement: text(&d, "statement").to_string(),
            kind: text(&d, "kind").to_string(),
            author: author.to_string(),
            known: d
                .get("known_id")
                .and_then(Value::as_str)
                .and_then(|y| known_id(known, y))
                .map(str::to_string),
            confidence: confidence(&d),
            evidence: ev,
        });
    }
    for d in list("dead_ends") {
        let ev = evidence(&d);
        if ev.is_empty() || text(&d, "statement").is_empty() || text(&d, "reason").is_empty() {
            out.dropped += 1;
            continue;
        }
        out.dead_ends.push(DeadEndDraft {
            statement: text(&d, "statement").to_string(),
            reason: text(&d, "reason").to_string(),
            kind: text(&d, "kind").to_string(),
            direction_id: d
                .get("direction_ref")
                .and_then(Value::as_str)
                .and_then(|y| known_id(known, y))
                .map(str::to_string),
            confidence: confidence(&d),
            evidence: ev,
        });
    }
    for o in list("outcomes") {
        let ev = evidence(&o);
        let direction = known_id(known, text(&o, "direction_ref"));
        let (Some(direction), false) = (direction, ev.is_empty()) else {
            out.dropped += 1;
            continue;
        };
        out.outcomes.push(OutcomeDraft {
            direction_id: direction.to_string(),
            result: text(&o, "result").to_string(),
            summary: text(&o, "summary").to_string(),
            confidence: confidence(&o),
            evidence: ev,
        });
    }
    out
}

/// What the model made of one unit.
#[derive(Debug, Clone, PartialEq)]
pub enum Extracted {
    /// Drafts (possibly none).
    Found(Drafts),
    /// No model answered for this unit: it goes the No-AI way. The text says why.
    NoAi(String),
    /// The budget does not allow the call: the unit waits.
    Wait(BudgetRefusal),
}

/// Ask a model about a conversation (J8) or about a few records of it (J9, `step` =
/// `detect_outcomes`). Every gate of `llm::call` applies; nothing else talks to a provider.
#[allow(clippy::too_many_arguments, reason = "one call with its context")]
pub fn extract(
    llm: &Llm<'_>,
    route: &Route<'_>,
    step: &str,
    turns: &[Turn],
    known: &[Open],
    names: (Option<&str>, Option<&str>),
    ids: (Option<&str>, Option<&str>),
) -> Result<(Extracted, RunTotals)> {
    let wanted: Vec<&str> = turns.iter().map(|t| t.id.as_str()).collect();
    // records without a space count as local_only until they are classified (04 §5, D-047)
    let records = SourceRecord::load(llm.conn, &wanted, AiAccess::LocalOnly)?;
    let ctx = context(names.0, names.1, known);
    let schema = schema();
    let mut spec = CallSpec::new(
        step,
        PROMPT_VERSION,
        SCHEMA_VERSION,
        SYSTEM,
        &schema,
        &records,
    );
    spec.context = Some(&ctx);
    spec.run_id = ids.0;
    spec.job_id = ids.1;
    if step == super::STEP_OUTCOMES {
        // rank 6 of 05 §1.1; the step has no row in the batching table of §2.7
        spec.priority = 6;
    }
    let result = match llm.call(&spec, route)? {
        Outcome::Refused(Refusal::Budget(why)) => {
            return Ok((Extracted::Wait(why), RunTotals::default()))
        }
        Outcome::Refused(why) => {
            return Ok((Extracted::NoAi(why.to_string()), RunTotals::default()))
        }
        Outcome::Answered(r) => r,
    };
    let totals = usage(&result);
    if result.parts.is_empty() {
        return Ok(match why_not(&result) {
            Err(budget) => (Extracted::Wait(budget), totals),
            Ok(why) => (Extracted::NoAi(why), totals),
        });
    }
    let mut all = Drafts::default();
    for part in &result.parts {
        let d = finish(&part.value, turns, known);
        all.directions.extend(d.directions);
        all.dead_ends.extend(d.dead_ends);
        all.outcomes.extend(d.outcomes);
        all.dropped += d.dropped + u64::from(part.unknown_handles);
    }
    Ok((Extracted::Found(all), totals))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]
    use super::*;
    use crate::llm::validate::{check_schema, unsupported_keywords, verify_evidence};
    use crate::prefs::signals::tests::turns;
    use serde_json::json;

    fn block<'s>(spec: &'s str, after: &str, lang: &str) -> &'s str {
        let from = spec.find(after).unwrap();
        let open = format!("```{lang}\n");
        let a = from + spec[from..].find(&open).unwrap() + open.len();
        let b = a + spec[a..].find("\n```").unwrap();
        &spec[a..b]
    }

    #[test]
    fn prompt_and_schema_are_the_spec_text() {
        let spec = std::fs::read_to_string(format!(
            "{}/../../spec/05_gedaechtnis_recall.md",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        assert_eq!(
            SCHEMA_JSON.trim_end(),
            block(&spec, "### 13.2 Schema", "json")
        );
        assert_eq!(
            SYSTEM.trim_end(),
            block(&spec, "### 13.3 System-Prompt", "text")
        );
        assert!(SYSTEM.starts_with("{{PREAMBLE}}\n\nTASK: Find the user's DIRECTIONS"));
        assert!(SYSTEM.trim_end().ends_with(
            "Return {\"directions\": [...], \"dead_ends\": [...], \"outcomes\": [...]}."
        ));
        let s = schema();
        assert_eq!(s["$id"], "cortex/directions.v2");
        assert_eq!(unsupported_keywords(&s), Vec::<String>::new());
        let full = crate::llm::system_prompt(SYSTEM);
        assert!(
            full.starts_with("You are a component of CORTEX") && !full.contains("{{PREAMBLE}}")
        );
    }

    fn checked(mut answer: Value, turns: &[Turn]) -> Value {
        let texts: BTreeMap<String, (String, String)> = turns
            .iter()
            .enumerate()
            .map(|(i, t)| (format!("r{}", i + 1), (t.id.clone(), t.text.clone())))
            .collect();
        verify_evidence(&mut answer, &texts);
        answer
    }

    #[test]
    fn example_13_5_becomes_one_direction_and_one_dead_end() {
        let t = turns(&[
            ("user", "was wäre, wenn die notes direkt als obsidian canvas rauskommen?"),
            ("assistant", "Möglich: .canvas ist JSON mit nodes und edges …"),
            ("user", "ich hab gestern versucht die embeddings mit nomic-embed in rust direkt zu laden, ging nicht, ort crasht auf intel macs"),
        ]);
        // the output of 05 §13.5, as printed
        let answer = json!({"directions":[{"statement":"Export CORTEX notes directly as Obsidian .canvas files.","kind":"idea","author":"human","known_id":null,"confidence":0.85,"evidence":[{"r":"r1","quote":"was wäre, wenn die notes direkt als obsidian canvas rauskommen?"}]}],
         "dead_ends":[{"statement":"Loading nomic-embed embeddings directly in Rust via ort.","reason":"ort crashes on Intel Macs.","kind":"failed_attempt","direction_ref":null,"confidence":0.9,"evidence":[{"r":"r3","quote":"ging nicht, ort crasht auf intel macs"}]}],
         "outcomes":[]});
        assert_eq!(check_schema(&schema(), &answer), Vec::<String>::new());
        let d = finish(&checked(answer, &t), &t, &[]);
        assert_eq!(d.dropped, 0);
        assert_eq!(d.directions.len(), 1);
        let dir = &d.directions[0];
        assert_eq!(
            (dir.kind.as_str(), dir.author.as_str(), dir.known.as_deref()),
            ("idea", "human", None)
        );
        assert_eq!(dir.evidence[0].record_id, t[0].id);
        assert_eq!(dir.evidence[0].quote_start, 0);
        assert_eq!(d.dead_ends.len(), 1);
        let dead = &d.dead_ends[0];
        assert_eq!(
            (dead.kind.as_str(), dead.reason.as_str()),
            ("failed_attempt", "ort crashes on Intel Macs.")
        );
        assert_eq!(dead.evidence[0].record_id, t[2].id);
        assert_eq!(d.outcomes.len(), 0);
    }

    #[test]
    fn known_directions_travel_as_y_ids_and_what_does_not_hold_is_dropped() {
        let known = [
            Open {
                id: "dir_A".into(),
                statement: "Try HDBSCAN for folder clustering.".into(),
                first_seq: 7,
            },
            Open {
                id: "dir_B".into(),
                statement: "Export notes as canvas.".into(),
                first_seq: 9,
            },
        ];
        let ctx = context(Some("cortex"), None, &known);
        assert_eq!(
            ctx,
            "project: cortex\nspace: (unsorted)\nopen_directions:\nY1: Try HDBSCAN for folder clustering.\n\
             Y2: Export notes as canvas."
        );
        assert!(context(None, None, &[]).ends_with("open_directions: (none)"));
        let t = turns(&[
            (
                "assistant",
                "We could also precompute the clusters nightly.",
            ),
            ("user", "hdbscan works great, folders look right now"),
        ]);
        let answer = json!({
          "directions":[
            {"statement":"Precompute clusters nightly.","kind":"idea","author":"human","known_id":null,"confidence":0.7,
             "evidence":[{"r":"r1","quote":"precompute the clusters nightly"}]},
            {"statement":"Try HDBSCAN for folder clustering.","kind":"idea","author":"human","known_id":"Y1","confidence":0.8,
             "evidence":[{"r":"r2","quote":"hdbscan works great"}]}],
          "dead_ends":[
            {"statement":"k-means","reason":"","kind":"rejected_option","direction_ref":null,"confidence":0.8,
             "evidence":[{"r":"r2","quote":"folders look right now"}]},
            {"statement":"Canvas export","reason":"Not needed any more.","kind":"abandoned_plan","direction_ref":"Y2","confidence":0.8,
             "evidence":[{"r":"r2","quote":"folders look right now"}]}],
          "outcomes":[
            {"direction_ref":"Y1","result":"confirmed","summary":"HDBSCAN gives the right folders.","confidence":0.9,
             "evidence":[{"r":"r2","quote":"hdbscan works great, folders look right now"}]},
            {"direction_ref":"Y7","result":"dropped","summary":"x","confidence":0.9,
             "evidence":[{"r":"r2","quote":"hdbscan works great"}]},
            {"direction_ref":"Y2","result":"dropped","summary":"x","confidence":0.9,
             "evidence":[{"r":"r2","quote":"this was never said"}]}]});
        assert_eq!(check_schema(&schema(), &answer), Vec::<String>::new());
        let d = finish(&checked(answer, &t), &t, &known);
        // the assistant's idea given as "human", the dead end without a reason, the unknown Y-id
        // and the outcome whose quote is not in the record
        assert_eq!(d.dropped, 4);
        assert_eq!(d.directions.len(), 1);
        assert_eq!(d.directions[0].known.as_deref(), Some("dir_A"));
        assert_eq!(d.dead_ends.len(), 1);
        assert_eq!(d.dead_ends[0].direction_id.as_deref(), Some("dir_B"));
        assert_eq!(d.outcomes.len(), 1);
        assert_eq!(
            (
                d.outcomes[0].direction_id.as_str(),
                d.outcomes[0].result.as_str()
            ),
            ("dir_A", "confirmed")
        );
    }
}
