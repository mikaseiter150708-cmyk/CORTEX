//! Job J7 with a language model (05 §11.3–§11.5): one conversation goes through `llm::call`, the
//! answer is checked, and what holds becomes preference and decision drafts with their evidence.
//!
//! The schema `prefs_decisions.v2` and the system prompt of the same name are the spec's text, kept
//! as files next to this module and compared with the spec in a test. The prompt is the delivered
//! version of §11.5: preferences are written in English.

use super::lexicon;
use super::plumbing::Evidence;
use super::signals::{BASE_ABSOLUTE, BASE_CLEAR, BASE_IMPLIED};
use super::store::{Alternative, DecDraft, PrefDraft};
use crate::derive::RunTotals;
use crate::lessons::signals::{Speaker, Turn};
use crate::lessons::text::char_slice;
use crate::llm::budget::BudgetRefusal;
use crate::llm::call::FallbackKind;
use crate::llm::payload::SourceRecord;
use crate::llm::{AiAccess, CallResult, CallSpec, Llm, Outcome, Refusal, Route};
use crate::Result;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Version of the system prompt.
pub const PROMPT_VERSION: &str = "prefs_decisions.v2";
/// Version of the answer schema.
pub const SCHEMA_VERSION: &str = "prefs_decisions.v2";
/// The system prompt of 05 §11.4 in its delivered version (§11.5), verbatim.
pub const SYSTEM: &str = include_str!("prompts/prefs_decisions.v2.txt");
/// The schema of 05 §11.3, verbatim.
pub const SCHEMA_JSON: &str = include_str!("prompts/prefs_decisions.v2.json");
/// Most known preferences and decisions listed in `<context>`.
pub const MAX_KNOWN: usize = 30;

/// The schema `prefs_decisions.v2` as JSON.
#[must_use]
pub fn schema() -> Value {
    serde_json::from_str(SCHEMA_JSON).unwrap_or(Value::Null)
}

/// What is already known in the place of a conversation, under the short ids the model sees.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Known {
    /// `P1` → (`pref_…`, statement).
    pub preferences: Vec<(String, String)>,
    /// `D1` → (`dec_…`, "title: decision").
    pub decisions: Vec<(String, String)>,
}

impl Known {
    /// The `<context>` of §11.4: project, space, `known_preferences` (P-ids), `known_decisions`
    /// (D-ids).
    #[must_use]
    pub fn context(&self, project: Option<&str>, space: Option<&str>) -> String {
        let mut s = format!(
            "project: {}\nspace: {}\nknown_preferences:",
            project.unwrap_or("(none)"),
            space.unwrap_or("(unsorted)")
        );
        if self.preferences.is_empty() {
            s.push_str(" (none)");
        }
        for (i, (_, text)) in self.preferences.iter().enumerate() {
            let _ = write!(s, "\nP{}: {text}", i + 1);
        }
        s.push_str("\nknown_decisions:");
        if self.decisions.is_empty() {
            s.push_str(" (none)");
        }
        for (i, (_, text)) in self.decisions.iter().enumerate() {
            let _ = write!(s, "\nD{}: {text}", i + 1);
        }
        s
    }

    /// The decision a D-id stands for.
    #[must_use]
    pub fn decision(&self, d_id: &str) -> Option<&str> {
        let n: usize = d_id.strip_prefix('D')?.parse().ok()?;
        self.decisions.get(n.checked_sub(1)?).map(|d| d.0.as_str())
    }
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

/// Turn one validated answer into drafts. Evidence is what the quote check of `llm::call` left
/// (items whose quote is not in their record are gone). An object must rest on words of the person:
/// one without a checked quote from a user record is dropped — the assistant's proposals are not
/// the person's wishes or choices. Returns the drafts and how many objects were dropped.
#[must_use]
pub fn finish(
    answer: &Value,
    turns: &[Turn],
    known: &Known,
) -> (Vec<PrefDraft>, Vec<DecDraft>, u64) {
    let by_id: BTreeMap<&str, &Turn> = turns.iter().map(|t| (t.id.as_str(), t)).collect();
    let user_first = |object: &Value| -> Option<Vec<Evidence>> {
        let mut ev: Vec<Evidence> = Evidence::of(object)
            .into_iter()
            .filter(|e| by_id.contains_key(e.record_id.as_str()))
            .collect();
        let is_user = |e: &Evidence| {
            by_id
                .get(e.record_id.as_str())
                .is_some_and(|t| t.speaker == Speaker::User)
        };
        ev.sort_by_key(|e| !is_user(e));
        ev.first().is_some_and(is_user).then_some(ev)
    };
    let list = |key: &str| {
        answer
            .get(key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let mut dropped = 0;
    let mut prefs = Vec::new();
    for p in list("preferences") {
        let (Some(evidence), false) = (user_first(&p), text(&p, "statement").is_empty()) else {
            dropped += 1;
            continue;
        };
        let first = &evidence[0];
        let turn = by_id[first.record_id.as_str()];
        let src = char_slice(&turn.text, first.quote_start, first.quote_end);
        // "nicht mehr" / "no longer" count where the person said them: in the sentences quoted
        let takes_back = evidence.iter().any(|e| {
            by_id.get(e.record_id.as_str()).is_some_and(|t| {
                lexicon::NO_LONGER
                    .scan(&t.text)
                    .iter()
                    .any(|h| h.sentence.0 < e.quote_end && h.sentence.1 > e.quote_start)
            })
        });
        prefs.push(PrefDraft {
            statement: text(&p, "statement").to_string(),
            statement_src: Some(src),
            scope: text(&p, "scope").to_string(),
            base: match text(&p, "strength_cue") {
                "absolute" => BASE_ABSOLUTE,
                "implied" => BASE_IMPLIED,
                _ => BASE_CLEAR,
            },
            topic: Some(text(&p, "topic").to_string()).filter(|t| !t.is_empty()),
            confidence: confidence(&p),
            evidence,
            takes_back,
        });
    }
    let mut decisions = Vec::new();
    for d in list("decisions") {
        let (Some(evidence), false) = (
            user_first(&d),
            text(&d, "decision").is_empty() || text(&d, "title").is_empty(),
        ) else {
            dropped += 1;
            continue;
        };
        decisions.push(DecDraft {
            title: text(&d, "title").to_string(),
            decision: text(&d, "decision").to_string(),
            reasoning: text(&d, "reasoning").to_string(),
            alternatives: d
                .get("alternatives")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|a| Alternative {
                    name: text(a, "name").to_string(),
                    why_not: text(a, "why_not").to_string(),
                })
                .filter(|a| !a.name.is_empty())
                .collect(),
            scope: text(&d, "scope").to_string(),
            reverses: d
                .get("reverses_known")
                .and_then(Value::as_str)
                .and_then(|id| known.decision(id))
                .map(str::to_string),
            confidence: confidence(&d),
            evidence,
        });
    }
    (prefs, decisions, dropped)
}

/// What the model made of one conversation.
#[derive(Debug, Clone, PartialEq)]
pub enum Extracted {
    /// Drafts (possibly none), and how many objects were dropped for lack of evidence.
    Found(Vec<PrefDraft>, Vec<DecDraft>, u64),
    /// No model answered for this unit (a gate refused, or the answer stayed invalid): the
    /// conversation goes the No-AI way. The text says why.
    NoAi(String),
    /// The budget does not allow the call: the conversation waits.
    Wait(BudgetRefusal),
}

/// Usage of a call as run counters.
pub(crate) fn usage(result: &CallResult) -> RunTotals {
    RunTotals {
        tokens_in: result.usage.tokens_in,
        tokens_cached: result.usage.tokens_cached,
        tokens_out: result.usage.tokens_out,
        cost_usd: result.cost,
        ..RunTotals::default()
    }
}

/// Why a call left a unit without an answer: `Err` when the budget is the reason.
pub(crate) fn why_not(result: &CallResult) -> std::result::Result<String, BudgetRefusal> {
    if let Some(b) = result.fallback.iter().find_map(|f| match &f.kind {
        FallbackKind::Budget(b) => Some(b.clone()),
        _ => None,
    }) {
        return Err(b);
    }
    Ok(result.fallback.first().map_or_else(
        || "no answer".to_string(),
        |f| match &f.kind {
            FallbackKind::Invalid(errors) => format!("invalid answer: {}", errors.join("; ")),
            FallbackKind::Provider(e) => format!("provider: {e}"),
            FallbackKind::Declined => "the model declined".to_string(),
            FallbackKind::TooLarge => "record too large".to_string(),
            FallbackKind::Budget(b) => b.to_string(),
        },
    ))
}

/// Ask a model about one conversation. Every gate of `llm::call` applies; nothing else talks to a
/// provider. A conversation too large for one request is halved by the wrapper; every part answers
/// on its own.
pub fn extract(
    llm: &Llm<'_>,
    route: &Route<'_>,
    turns: &[Turn],
    known: &Known,
    names: (Option<&str>, Option<&str>),
    ids: (Option<&str>, Option<&str>),
) -> Result<(Extracted, RunTotals)> {
    let wanted: Vec<&str> = turns.iter().map(|t| t.id.as_str()).collect();
    // records without a space count as local_only until they are classified (04 §5, D-047)
    let records = SourceRecord::load(llm.conn, &wanted, AiAccess::LocalOnly)?;
    let ctx = known.context(names.0, names.1);
    let schema = schema();
    let mut spec = CallSpec::new(
        super::STEP,
        PROMPT_VERSION,
        SCHEMA_VERSION,
        SYSTEM,
        &schema,
        &records,
    );
    spec.context = Some(&ctx);
    spec.run_id = ids.0;
    spec.job_id = ids.1;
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
    let (mut prefs, mut decisions, mut dropped) = (Vec::new(), Vec::new(), 0);
    for part in &result.parts {
        let (p, d, n) = finish(&part.value, turns, known);
        prefs.extend(p);
        decisions.extend(d);
        dropped += n + u64::from(part.unknown_handles);
    }
    Ok((Extracted::Found(prefs, decisions, dropped), totals))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]
    use super::*;
    use crate::llm::validate::{check_schema, unsupported_keywords, verify_evidence};
    use crate::prefs::signals::tests::turns;
    use serde_json::json;

    fn spec_text() -> String {
        std::fs::read_to_string(format!(
            "{}/../../spec/05_gedaechtnis_recall.md",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    }

    fn block<'s>(spec: &'s str, after: &str, lang: &str) -> &'s str {
        let from = spec.find(after).unwrap();
        let open = format!("```{lang}\n");
        let a = from + spec[from..].find(&open).unwrap() + open.len();
        let b = a + spec[a..].find("\n```").unwrap();
        &spec[a..b]
    }

    #[test]
    fn prompt_and_schema_are_the_spec_text() {
        let spec = spec_text();
        // §11.3
        assert_eq!(
            SCHEMA_JSON.trim_end(),
            block(&spec, "### 11.3 Gemeinsames Schema", "json")
        );
        let s = schema();
        assert_eq!(s["$id"], "cortex/prefs_decisions.v2");
        assert_eq!(unsupported_keywords(&s), Vec::<String>::new());
        // §11.4 with the sentence §11.5 replaces "wörtlich" in the delivered version
        let printed = block(&spec, "### 11.4 System-Prompt", "text");
        let old = "Write each as one short third-person sentence starting with a verb: \"Prefers ...\",\n\
                   \"Wants ...\", \"Avoids ...\", \"Never wants ...\". Keep concrete details (numbers, names).";
        let new = block(&spec, "ersetzt in der ausgelieferten Version", "text");
        assert!(printed.contains(old));
        assert!(new.starts_with("Write each as one short third-person sentence in English"));
        assert_eq!(SYSTEM.trim_end(), printed.replace(old, new));
        assert!(SYSTEM.starts_with("{{PREAMBLE}}\n\nTASK: From this conversation"));
        assert!(SYSTEM
            .trim_end()
            .ends_with("Return {\"preferences\": [...], \"decisions\": [...]}."));
        let full = crate::llm::system_prompt(SYSTEM);
        assert!(
            full.starts_with("You are a component of CORTEX") && !full.contains("{{PREAMBLE}}")
        );
    }

    /// The output of 05 §11.5, as printed.
    pub(crate) fn example_answer() -> Value {
        json!({"preferences":[{"statement":"Wants answers in German, even when writing in English.","scope":"global","strength_cue":"absolute","topic":"language","confidence":0.95,"evidence":[{"r":"r3","quote":"antworte mir bitte immer auf deutsch, auch wenn ich englisch schreibe"}]}],
         "decisions":[
          {"title":"SQLite + SQLCipher als Datenbank","decision":"Die App nutzt SQLite mit SQLCipher.","reasoning":"Postgres ist für eine lokale App overkill.","alternatives":[{"name":"Postgres","why_not":"overkill für eine lokale app"}],"decided_at":"2026-11-30","scope":"project","reverses_known":null,"confidence":0.95,"evidence":[{"r":"r1","quote":"wir bleiben bei sqlite + sqlcipher"}]},
          {"title":"Keine Postgres-Abstraktion","decision":"Es wird keine Abstraktionsschicht für Postgres vorgesehen.","reasoning":"","alternatives":[],"decided_at":"2026-11-30","scope":"project","reverses_known":null,"confidence":0.85,"evidence":[{"r":"r3","quote":"nein."}]}]})
    }

    fn example_turns() -> Vec<Turn> {
        turns(&[
            (
                "user",
                "wir bleiben bei sqlite + sqlcipher, postgres ist overkill für eine lokale app",
            ),
            (
                "assistant",
                "Okay. Soll ich trotzdem eine Abstraktion für Postgres vorsehen?",
            ),
            (
                "user",
                "nein. und antworte mir bitte immer auf deutsch, auch wenn ich englisch schreibe",
            ),
        ])
    }

    /// What `llm::call` does to an answer: the quote check with record ids and offsets.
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
    fn example_11_5_becomes_one_preference_and_two_decisions() {
        let t = example_turns();
        let answer = example_answer();
        assert_eq!(check_schema(&schema(), &answer), Vec::<String>::new());
        let (prefs, decisions, dropped) = finish(&checked(answer, &t), &t, &Known::default());
        assert_eq!(dropped, 0);
        assert_eq!(prefs.len(), 1);
        let p = &prefs[0];
        assert_eq!(
            p.statement,
            "Wants answers in German, even when writing in English."
        );
        assert_eq!(
            p.statement_src.as_deref(),
            Some("antworte mir bitte immer auf deutsch, auch wenn ich englisch schreibe")
        );
        assert_eq!(
            (p.scope.as_str(), p.topic.as_deref()),
            ("global", Some("language"))
        );
        assert!((p.base - 0.9).abs() < f32::EPSILON && !p.takes_back);
        assert_eq!(p.evidence[0].record_id, t[2].id);
        assert_eq!(decisions.len(), 2);
        assert_eq!(decisions[0].title, "SQLite + SQLCipher als Datenbank");
        assert_eq!(
            decisions[0].alternatives,
            [Alternative {
                name: "Postgres".into(),
                why_not: "overkill für eine lokale app".into()
            }]
        );
        assert_eq!(decisions[0].evidence[0].record_id, t[0].id);
        assert_eq!(
            (
                decisions[0].evidence[0].quote_start,
                decisions[0].evidence[0].quote_end
            ),
            (0, 34)
        );
        // the "nein." of r3
        let e = &decisions[1].evidence[0];
        assert_eq!(
            (e.record_id.as_str(), e.quote_start, e.quote_end),
            (t[2].id.as_str(), 0, 5)
        );
        assert!(decisions[1].alternatives.is_empty() && decisions[1].reverses.is_none());
    }

    #[test]
    fn objects_without_the_persons_words_are_dropped() {
        let t = example_turns();
        // a quote that is not in the record, and a "preference" that only the assistant voiced
        let answer = json!({"preferences":[
            {"statement":"Prefers Postgres.","scope":"global","strength_cue":"clear","confidence":0.9,
             "evidence":[{"r":"r1","quote":"ich liebe postgres über alles"}]},
            {"statement":"Wants a Postgres abstraction.","scope":"project","strength_cue":"implied","confidence":0.6,
             "evidence":[{"r":"r2","quote":"eine Abstraktion für Postgres"}]}],
          "decisions":[]});
        let (prefs, decisions, dropped) = finish(&checked(answer, &t), &t, &Known::default());
        assert!(prefs.is_empty() && decisions.is_empty());
        assert_eq!(dropped, 2);
    }

    #[test]
    fn known_ids_travel_as_p_and_d_and_come_back_as_record_ids() {
        let known = Known {
            preferences: vec![("pref_A".into(), "Wants answers in German.".into())],
            decisions: vec![
                (
                    "dec_A".into(),
                    "Desktop framework: Use Tauri 2, not Electron.".into(),
                ),
                ("dec_B".into(), "Database: SQLite.".into()),
            ],
        };
        let ctx = known.context(Some("cortex"), None);
        assert_eq!(
            ctx,
            "project: cortex\nspace: (unsorted)\nknown_preferences:\nP1: Wants answers in German.\n\
             known_decisions:\nD1: Desktop framework: Use Tauri 2, not Electron.\nD2: Database: SQLite."
        );
        assert!(!ctx.contains("dec_") && !ctx.contains("pref_"));
        assert_eq!(known.decision("D2"), Some("dec_B"));
        assert_eq!(known.decision("D3"), None);
        assert_eq!(known.decision("D0"), None);
        assert_eq!(known.decision("dec_B"), None);
        let t = turns(&[(
            "user",
            "ich will electron doch nicht mehr ausschliessen, wir nehmen electron",
        )]);
        let answer = json!({"preferences":[],"decisions":[{"title":"Desktop framework","decision":"Use Electron.","reasoning":"","alternatives":[],"decided_at":"2026-12-01","scope":"project","reverses_known":"D1","confidence":0.9,"evidence":[{"r":"r1","quote":"wir nehmen electron"}]}]});
        let (_, decisions, _) = finish(&checked(answer, &t), &t, &known);
        assert_eq!(decisions[0].reverses.as_deref(), Some("dec_A"));
        assert!(Known::default()
            .context(None, Some("Work"))
            .ends_with("known_decisions: (none)"));
    }
}
