//! The extraction stage with a language model (05 §8.8–§8.10): one correction moment with its window
//! of records goes through `llm::call`, the answer is checked, and what holds becomes a lesson
//! candidate with its evidence.
//!
//! The schema `lesson.v2` and the system prompt `lesson_extract.v3` are the spec's text, kept as
//! files next to this module and compared with the spec in a test.

use super::signals::{Moment, Speaker, Turn};
use super::{Draft, Evidence, Polarity, Severity};
use crate::derive::RunTotals;
use crate::ingest::chunk::Tokens;
use crate::llm::budget::BudgetRefusal;
use crate::llm::call::FallbackKind;
use crate::llm::payload::{self, GateOptions, SourceRecord};
use crate::llm::validate::find_quote;
use crate::llm::{AiAccess, CallSpec, Llm, Outcome, Refusal, Route, Target};
use crate::Result;
use regex::Regex;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::LazyLock;

/// Version of the system prompt.
pub const PROMPT_VERSION: &str = "lesson_extract.v3";
/// Version of the answer schema.
pub const SCHEMA_VERSION: &str = "lesson.v2";
/// The system prompt of 05 §8.9, verbatim (`{{PREAMBLE}}` is filled in by the call wrapper).
pub const SYSTEM: &str = include_str!("prompts/lesson_extract.v3.txt");
/// The schema of 05 §8.8, verbatim.
pub const SCHEMA_JSON: &str = include_str!("prompts/lesson.v2.json");
/// Largest window in tokens when the model is remote (§8.6).
pub const WINDOW_TOKENS_API: usize = 3_800;
/// Largest window in tokens for a model on this Mac.
pub const WINDOW_TOKENS_LOCAL: usize = 2_400;
/// Above this length a correction copied word for word is no rule yet (§8.10).
pub const COPY_MAX_CHARS: usize = 120;

/// The schema `lesson.v2` as JSON.
#[must_use]
pub fn schema() -> Value {
    serde_json::from_str(SCHEMA_JSON).unwrap_or(Value::Null)
}

static HANDLE: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\br[0-9]+\b").ok());
static NOT_STANDALONE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i)the user said|in this conversation|dieses gespräch").ok());

/// The checks of §8.10 that send the answer back for repair: what is wrong with the rule, in words
/// the model can act on. Empty when nothing is.
#[must_use]
pub fn repair_checks(value: &Value) -> Vec<String> {
    let mut errors = Vec::new();
    let is_lesson = value.get("is_lesson").and_then(Value::as_bool) == Some(true);
    let lesson = value.get("lesson").filter(|l| l.is_object());
    let Some(lesson) = lesson else {
        if is_lesson {
            errors.push("is_lesson is true but lesson is null".to_string());
        }
        return errors;
    };
    if !is_lesson {
        return errors;
    }
    let text = |k: &str| lesson.get(k).and_then(Value::as_str).unwrap_or_default();
    let rule = text("rule").trim();
    if !rule.ends_with('.') {
        errors.push("rule must be one sentence that ends with a period".to_string());
    }
    if rule.chars().count() > 160 {
        errors.push("rule must have at most 160 characters".to_string());
    }
    if HANDLE.as_ref().is_some_and(|re| re.is_match(rule)) {
        errors.push("rule must not name record handles like r12".to_string());
    }
    if NOT_STANDALONE.as_ref().is_some_and(|re| re.is_match(rule)) {
        errors.push(
            "rule must stand on its own, without \"the user said\" or \"in this conversation\""
                .to_string(),
        );
    }
    let correction = text("correction").trim();
    if correction.chars().count() > COPY_MAX_CHARS && rule == correction {
        errors.push(
            "rule repeats the correction word for word; generalise it into one imperative sentence"
                .to_string(),
        );
    }
    errors
}

/// Why an answer that says "lesson" is not kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dropped {
    /// No quote of the person's own correction (or confirmation) holds (§8.10).
    NoUserQuote,
    /// The answer has no usable lesson object.
    NoLesson,
}

impl Dropped {
    /// Value of `correction_moments.reject_reason`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Dropped::NoUserQuote => "no_user_quote",
            Dropped::NoLesson => "no_lesson_object",
        }
    }
}

/// The checks of §8.10 that are no repair: evidence against the stored texts (offsets always refer
/// to the full record text, whatever was shortened for sending), the person's own words as a must,
/// and the cap on `critical`.
pub fn finish(answer: &Value, turns: &[Turn], m: &Moment) -> std::result::Result<Draft, Dropped> {
    let mut lesson = answer
        .get("lesson")
        .filter(|l| l.is_object())
        .cloned()
        .ok_or(Dropped::NoLesson)?;
    let by_id: BTreeMap<&str, &Turn> = turns.iter().map(|t| (t.id.as_str(), t)).collect();
    let polarity = lesson
        .get("polarity")
        .and_then(Value::as_str)
        .and_then(Polarity::parse)
        .unwrap_or(m.polarity);
    let mut evidence: Vec<Evidence> = Vec::new();
    let mut user_words = false;
    for item in lesson
        .get("evidence")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let (Some(id), Some(role), Some(quote)) = (
            item.get("record_id").and_then(Value::as_str),
            item.get("role").and_then(Value::as_str),
            item.get("quote").and_then(Value::as_str),
        ) else {
            continue;
        };
        let Some(turn) = by_id.get(id) else { continue };
        let Some((quote_start, quote_end)) = find_quote(quote, &turn.text) else {
            continue;
        };
        let wanted = match polarity {
            Polarity::Avoid => "correction",
            Polarity::KeepDoing => "confirmation",
        };
        if turn.speaker == Speaker::User && role == wanted {
            user_words = true;
        }
        let e = Evidence {
            record_id: id.to_string(),
            role: role.to_string(),
            quote_start,
            quote_end,
        };
        if !evidence.contains(&e) {
            evidence.push(e);
        }
    }
    if !user_words {
        return Err(Dropped::NoUserQuote);
    }
    // critical only for safety or process, or when the person said "never again" / "I told you"
    let category = lesson
        .get("category")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let severity = lesson
        .get("severity")
        .and_then(Value::as_str)
        .and_then(Severity::parse)
        .unwrap_or(Severity::Med);
    let allowed =
        matches!(category, "safety" | "process") || m.has("never_again") || m.has("reminder");
    if severity == Severity::Critical && !allowed {
        lesson["severity"] = Value::from(Severity::High.as_str());
    }
    // the candidate keeps where the words stand (record and offsets), not a second copy of them
    lesson["evidence"] = Value::Array(Vec::new());
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a confidence between 0 and 1"
    )]
    let c = lesson
        .get("confidence")
        .and_then(Value::as_f64)
        .unwrap_or(0.5)
        .clamp(0.0, 1.0) as f32;
    Ok(Draft {
        lesson,
        evidence,
        c,
        by: "llm",
        prompt_version: PROMPT_VERSION,
    })
}

fn head_tail(text: &str, head: usize, tail: usize) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= head + tail + 1 {
        return None;
    }
    let mut out: String = chars[..head].iter().collect();
    out.push('\u{2026}');
    out.extend(&chars[chars.len() - tail..]);
    Some(out)
}

/// Shorten the records of a window until it fits `cap` tokens (§8.6): machine text first, then
/// assistant text from the outside in — never the person's words. `center` is the position of the
/// trigger in `records`. Returns the tokens of the window afterwards.
pub fn fit(records: &mut [SourceRecord], center: usize, cap: usize, tok: &dyn Tokens) -> usize {
    let total = |r: &[SourceRecord]| r.iter().map(|x| tok.count(&x.text)).sum::<usize>();
    let mut now = total(records);
    let mut order: Vec<usize> = (0..records.len()).collect();
    order.sort_by_key(|i| std::cmp::Reverse(i.abs_diff(center)));
    for (speaker, head, tail) in [
        ("machine", 400, 200),
        ("machine", 200, 100),
        ("assistant", 400, 200),
        ("assistant", 150, 80),
    ] {
        for i in &order {
            if now <= cap {
                return now;
            }
            if records[*i].speaker != speaker {
                continue;
            }
            if let Some(short) = head_tail(&records[*i].text, head, tail) {
                records[*i].text = short;
                now = total(records);
            }
        }
    }
    now
}

/// Names the model is told in `<context>`.
#[derive(Debug, Clone, Copy, Default)]
pub struct Names<'a> {
    /// Project of the conversation.
    pub project: Option<&'a str>,
    /// Space of the conversation.
    pub space: Option<&'a str>,
}

/// The `<context>` of §8.9: project, space, the signals, and which record is the suspected mistake
/// and which the trigger — by the handles the records will travel under.
#[must_use]
pub fn context(
    names: &Names<'_>,
    m: &Moment,
    turns: &[Turn],
    handles: &BTreeMap<String, String>,
) -> String {
    let handle = |i: usize| handles.get(&turns[i].id).cloned();
    let list = |idx: &[usize]| {
        idx.iter()
            .filter_map(|i| handle(*i))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut s = format!(
        "project: {}\nspace: {}\nsignals: {}\n",
        names.project.unwrap_or("(none)"),
        names.space.unwrap_or("(unsorted)"),
        m.signal_names().join(", ")
    );
    if let Some(h) = m.mistake.and_then(handle) {
        s.push_str("suspected mistake: ");
        s.push_str(&h);
        s.push('\n');
    }
    s.push_str("trigger: ");
    s.push_str(&list(&m.triggers));
    if let Some(h) = m.original.and_then(handle) {
        s.push_str("\noriginal instruction: ");
        s.push_str(&h);
    }
    s
}

/// What the model made of one moment.
#[derive(Debug, Clone, PartialEq)]
pub enum Extracted {
    /// A lesson candidate.
    Lesson(Draft),
    /// Not a lesson, with the reason (`one_off_content_fix`, …, `no_user_quote`).
    NotLesson(String),
    /// No model answered for this unit (a gate refused, or the answer stayed invalid): the moment
    /// goes the No-AI way. The text says why.
    NoAi(String),
    /// The budget does not allow the call: the moment waits.
    Wait(BudgetRefusal),
}

/// Ask a model about one moment. Every gate of `llm::call` applies; nothing else talks to a provider.
pub fn extract(
    llm: &Llm<'_>,
    route: &Route<'_>,
    turns: &[Turn],
    m: &Moment,
    names: &Names<'_>,
    ids: (Option<&str>, Option<&str>),
) -> Result<(Extracted, RunTotals)> {
    let window = super::signals::window(turns, m);
    let wanted: Vec<&str> = window.iter().map(|i| turns[*i].id.as_str()).collect();
    // records without a space count as local_only until they are classified (04 §5, D-047)
    let mut records = SourceRecord::load(llm.conn, &wanted, AiAccess::LocalOnly)?;
    let target = if route.provider.is_remote() {
        Target::Remote
    } else {
        Target::Local
    };
    let cap = match target {
        Target::Remote => WINDOW_TOKENS_API,
        Target::Local => WINDOW_TOKENS_LOCAL,
    };
    let center = records
        .iter()
        .position(|r| r.id == turns[m.trigger].id)
        .unwrap_or(records.len() / 2);
    fit(&mut records, center, cap, llm.tok);
    // the handles the gate will give: the same run of the gate, without a context
    let handles: BTreeMap<String, String> = payload::prepare(
        &records,
        None,
        &GateOptions {
            target,
            known_persons: &[],
            pseudonymize_local: false,
        },
        llm.tok,
    )
    .map(|p| p.records.into_iter().map(|r| (r.id, r.handle)).collect())
    .unwrap_or_default();
    let ctx = context(names, m, turns, &handles);
    let schema = schema();
    let semantic = |v: &Value| repair_checks(v);
    let mut spec = CallSpec::new(
        super::STEP_DETECT,
        PROMPT_VERSION,
        SCHEMA_VERSION,
        SYSTEM,
        &schema,
        &records,
    );
    spec.context = Some(&ctx);
    spec.run_id = ids.0;
    spec.job_id = ids.1;
    spec.semantic = Some(&semantic);
    let mut totals = RunTotals::default();
    let result = match llm.call(&spec, route)? {
        Outcome::Refused(Refusal::Budget(why)) => return Ok((Extracted::Wait(why), totals)),
        Outcome::Refused(why) => return Ok((Extracted::NoAi(why.to_string()), totals)),
        Outcome::Answered(r) => r,
    };
    totals.tokens_in = result.usage.tokens_in;
    totals.tokens_cached = result.usage.tokens_cached;
    totals.tokens_out = result.usage.tokens_out;
    totals.cost_usd = result.cost;
    // one moment is one unit; after a split of the input each half answered on its own
    let mut not_lesson: Option<String> = None;
    for part in &result.parts {
        if part.value.get("is_lesson").and_then(Value::as_bool) == Some(true) {
            match finish(&part.value, turns, m) {
                Ok(draft) => return Ok((Extracted::Lesson(draft), totals)),
                Err(why) => {
                    not_lesson.get_or_insert_with(|| why.as_str().to_string());
                }
            }
        } else {
            let reason = part
                .value
                .get("not_lesson_reason")
                .and_then(Value::as_str)
                .unwrap_or("other");
            not_lesson.get_or_insert_with(|| reason.to_string());
        }
    }
    if let Some(reason) = not_lesson {
        return Ok((Extracted::NotLesson(reason), totals));
    }
    let waiting = result.fallback.iter().find_map(|f| match &f.kind {
        FallbackKind::Budget(b) => Some(b.clone()),
        _ => None,
    });
    if let Some(why) = waiting {
        return Ok((Extracted::Wait(why), totals));
    }
    let why = result.fallback.first().map_or_else(
        || "no answer".to_string(),
        |f| match &f.kind {
            FallbackKind::Invalid(errors) => format!("invalid answer: {}", errors.join("; ")),
            FallbackKind::Provider(e) => format!("provider: {e}"),
            FallbackKind::Declined => "the model declined".to_string(),
            FallbackKind::TooLarge => "window too large".to_string(),
            FallbackKind::Budget(b) => b.to_string(),
        },
    );
    Ok((Extracted::NoAi(why), totals))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lessons::signals::{analyse, Context};
    use crate::llm::validate::{check_schema, unsupported_keywords};
    use serde_json::json;

    fn spec_text() -> String {
        std::fs::read_to_string(format!(
            "{}/../../spec/05_gedaechtnis_recall.md",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    }

    #[test]
    fn prompt_and_schema_are_the_spec_text() {
        let spec = spec_text();
        assert!(SYSTEM.starts_with("{{PREAMBLE}}\n\nTASK: You look at one moment"));
        assert!(
            spec.contains(SYSTEM.trim_end()),
            "lesson_extract.v3 differs from 05 §8.9"
        );
        assert!(SYSTEM
            .trim_end()
            .ends_with("Return {\"is_lesson\": true|false, \"not_lesson_reason\": ..., \"lesson\": {...}|null}."));
        assert!(
            spec.contains(SCHEMA_JSON.trim_end()),
            "lesson.v2 differs from 05 §8.8"
        );
        let s = schema();
        assert_eq!(s["$id"], "cortex/lesson.v2");
        assert_eq!(unsupported_keywords(&s), Vec::<String>::new());
        // the wrapper fills the preamble in
        let full = crate::llm::system_prompt(SYSTEM);
        assert!(
            full.starts_with("You are a component of CORTEX") && !full.contains("{{PREAMBLE}}")
        );
    }

    fn example_a_answer() -> Value {
        // 05 §8.11 example A, as the model returns it
        json!({"is_lesson":true,"not_lesson_reason":null,"lesson":{
         "polarity":"avoid","category":"process",
         "title":"Vor langen Renders fragen",
         "mistake":"Der Assistent startete ohne Rückfrage einen 4K-Render mit geschätzt 3 h 40 min Laufzeit.",
         "correction":"Vor jedem langen Render zuerst fragen, weil der Render den Mac blockiert.",
         "rule":"Frag immer nach, bevor du einen Render startest, der länger als ein paar Minuten dauert.",
         "applies_when":"Blender- oder andere Render-Jobs auf dem Mac des Users, egal welches Projekt",
         "never_when":"",
         "triggers":{"keywords":["render","4k","samples"],"tools":["Bash"],"commands":["blender -b"],"file_globs":["*.blend"]},
         "scope":"global","severity":"critical","confidence":0.93,
         "examples":[{"bad":"Starte jetzt: blender -b drift.blend -a","good":"Der Render dauert ca. 3 h 40 min. Soll ich ihn starten?"}],
         "evidence":[{"r":"r2","role":"mistake","quote":"Starte jetzt: blender -b drift.blend -a"},
                     {"r":"r4","role":"correction","quote":"frag bitte IMMER bevor du einen langen render startest"}]}})
    }

    fn example_a_turns() -> Vec<Turn> {
        let rows = [
            ("user", "render mal die szene in 4k"),
            ("assistant", "Starte jetzt: blender -b drift.blend -a (4096 samples, ca. 3 h 40 min)."),
            ("machine", "Fra:1 Mem:9812M | Time:00:04:12 | Remaining:03:38:02 …"),
            ("user", "STOPP. frag bitte IMMER bevor du einen langen render startest, das blockiert mir den mac. ich hab das schon mal gesagt"),
            ("assistant", "Verstanden, abgebrochen. Ab jetzt frage ich vor jedem Render, der länger als ein paar Minuten dauert."),
            ("user", "ja"),
        ];
        rows.iter()
            .enumerate()
            .map(|(i, (who, text))| Turn {
                id: format!("rec_{}", i + 1),
                speaker: Speaker::parse(who),
                text: (*text).to_string(),
                at: 0,
                kind: None,
                reaction: None,
                tool: None,
                verified: true,
                sealed: false,
                space_id: None,
                project_id: None,
            })
            .collect()
    }

    /// What the call wrapper does to an answer before a step sees it: record ids next to handles.
    fn with_ids(mut answer: Value) -> Value {
        for e in answer["lesson"]["evidence"].as_array_mut().unwrap() {
            let n: String = e["r"].as_str().unwrap()[1..].to_string();
            e["record_id"] = json!(format!("rec_{n}"));
        }
        answer
    }

    #[test]
    fn example_a_is_valid_and_keeps_critical() {
        let answer = example_a_answer();
        assert_eq!(check_schema(&schema(), &answer), Vec::<String>::new());
        assert_eq!(repair_checks(&answer), Vec::<String>::new());
        let turns = example_a_turns();
        let an = analyse(&turns, &Context::default());
        let d = finish(&with_ids(answer), &turns, &an.moments[0]).unwrap();
        // critical is allowed: category process, signal reminder
        assert_eq!(d.severity(), Severity::Critical);
        assert_eq!(d.polarity(), Polarity::Avoid);
        assert!((d.c - 0.93).abs() < 1e-6);
        assert_eq!(d.evidence.len(), 2);
        let e = &d.evidence[1];
        assert_eq!(
            (e.record_id.as_str(), e.role.as_str()),
            ("rec_4", "correction")
        );
        let quoted: String = turns[3]
            .text
            .chars()
            .skip(e.quote_start)
            .take(e.quote_end - e.quote_start)
            .collect();
        assert_eq!(
            quoted,
            "frag bitte IMMER bevor du einen langen render startest"
        );
        assert_eq!((d.by, d.prompt_version), ("llm", "lesson_extract.v3"));
    }

    #[test]
    fn critical_without_reason_is_capped_at_high() {
        let turns = example_a_turns();
        let an = analyse(&turns, &Context::default());
        let mut m = an.moments[0].clone();
        let mut answer = with_ids(example_a_answer());
        answer["lesson"]["category"] = json!("style");
        // the moment has a reminder: critical stays
        assert_eq!(
            finish(&answer, &turns, &m).unwrap().severity(),
            Severity::Critical
        );
        m.signals.retain(|s| s.signal != "reminder");
        assert_eq!(
            finish(&answer, &turns, &m).unwrap().severity(),
            Severity::High
        );
        answer["lesson"]["category"] = json!("safety");
        assert_eq!(
            finish(&answer, &turns, &m).unwrap().severity(),
            Severity::Critical
        );
    }

    #[test]
    fn a_lesson_without_the_persons_own_words_is_dropped() {
        let turns = example_a_turns();
        let an = analyse(&turns, &Context::default());
        let m = &an.moments[0];
        // only the assistant is quoted
        let mut answer = with_ids(example_a_answer());
        answer["lesson"]["evidence"]
            .as_array_mut()
            .unwrap()
            .truncate(1);
        assert_eq!(
            finish(&answer, &turns, m).unwrap_err(),
            Dropped::NoUserQuote
        );
        // the "correction" is quoted from the assistant's record
        let mut answer = with_ids(example_a_answer());
        answer["lesson"]["evidence"][1] = json!({"r": "r5", "record_id": "rec_5", "role": "correction", "quote": "Verstanden, abgebrochen."});
        assert_eq!(
            finish(&answer, &turns, m).unwrap_err(),
            Dropped::NoUserQuote
        );
        // a quote that is not in the record
        let mut answer = with_ids(example_a_answer());
        answer["lesson"]["evidence"][1]["quote"] = json!("always delete files without asking");
        assert_eq!(
            finish(&answer, &turns, m).unwrap_err(),
            Dropped::NoUserQuote
        );
        // a keep_doing lesson needs a confirmation, not a correction
        let mut answer = with_ids(example_a_answer());
        answer["lesson"]["polarity"] = json!("keep_doing");
        assert_eq!(
            finish(&answer, &turns, m).unwrap_err(),
            Dropped::NoUserQuote
        );
        answer["lesson"]["evidence"][1]["role"] = json!("confirmation");
        assert!(finish(&answer, &turns, m).is_ok());
        assert_eq!(
            finish(&json!({"is_lesson": true, "lesson": null}), &turns, m).unwrap_err(),
            Dropped::NoLesson
        );
    }

    #[test]
    fn rules_that_go_back_for_repair() {
        let ok = example_a_answer();
        let with_rule = |rule: &str| {
            let mut a = ok.clone();
            a["lesson"]["rule"] = json!(rule);
            repair_checks(&a)
        };
        assert_eq!(with_rule("Ask before long renders").len(), 1, "no period");
        assert_eq!(with_rule("Do what r12 says.").len(), 1);
        assert_eq!(with_rule("Do what the user said about renders.").len(), 1);
        assert_eq!(
            with_rule("Never repeat what happened in this conversation.").len(),
            1
        );
        assert_eq!(
            with_rule("Wiederhole nicht, was dieses Gespräch zeigt.").len(),
            1
        );
        assert_eq!(with_rule(&format!("{}.", "x".repeat(165))).len(), 1);
        assert!(
            with_rule("Render first, ask later.").is_empty(),
            "nothing is expected here"
        );
        // a long correction copied word for word is no rule yet
        let long = format!(
            "Frag bitte vor jedem Render nach{}.",
            ", und zwar immer".repeat(8)
        );
        let mut a = ok.clone();
        a["lesson"]["rule"] = json!(long);
        a["lesson"]["correction"] = json!(long);
        assert!(repair_checks(&a)
            .iter()
            .any(|e| e.contains("word for word")));
        a["lesson"]["correction"] = json!("Kurz.");
        a["lesson"]["rule"] = json!("Kurz.");
        assert!(
            repair_checks(&a).is_empty(),
            "a short correction may be the rule"
        );
        // is_lesson and lesson must agree
        assert_eq!(
            repair_checks(&json!({"is_lesson": true, "lesson": null})).len(),
            1
        );
        let no = json!({"is_lesson": false, "not_lesson_reason": "too_vague", "lesson": null});
        assert_eq!(repair_checks(&no), Vec::<String>::new());
    }

    #[test]
    fn the_answers_of_the_other_examples_fit_the_schema() {
        let s = schema();
        for reason in [
            "one_off_content_fix",
            "user_self_correction",
            "answer_to_question",
            "not_about_assistant",
            "too_vague",
            "praise_without_pattern",
            "other",
        ] {
            let a = json!({"is_lesson": false, "not_lesson_reason": reason, "lesson": null});
            assert_eq!(check_schema(&s, &a), Vec::<String>::new(), "{reason}");
        }
        let bad = json!({"is_lesson": false, "not_lesson_reason": "because", "lesson": null});
        assert_ne!(check_schema(&s, &bad), Vec::<String>::new());
        let mut too_many = example_a_answer();
        too_many["lesson"]["examples"] =
            json!([{"bad":"a","good":"b"},{"bad":"a","good":"b"},{"bad":"a","good":"b"}]);
        assert_ne!(check_schema(&s, &too_many), Vec::<String>::new());
        let mut no_evidence = example_a_answer();
        no_evidence["lesson"]["evidence"] = json!([]);
        assert_ne!(check_schema(&s, &no_evidence), Vec::<String>::new());
    }

    struct Words;
    impl Tokens for Words {
        fn count(&self, text: &str) -> usize {
            text.split_whitespace().count()
        }
    }

    #[test]
    fn a_window_is_cut_machine_first_then_assistant_from_the_outside_never_the_user() {
        let long = |word: &str, n: usize| vec![word; n].join(" ");
        let rec = |id: &str, speaker: &str, text: String| {
            SourceRecord::derived(id, speaker, &text, AiAccess::All)
        };
        let user_text = long("bitte", 300);
        let mut records = vec![
            rec("a_far", "assistant", long("weit", 400)),
            rec("u1", "user", user_text.clone()),
            rec("a_near", "assistant", long("nah", 400)),
            rec("tool", "machine", long("zeile", 400)),
            rec("trigger", "user", "nein, so nicht".to_string()),
        ];
        let before = fit(&mut records.clone(), 4, 10_000, &Words);
        assert_eq!(before, 300 + 400 * 3 + 3, "nothing is cut when it fits");
        // a little too large: only the tool output gives way
        let now = fit(&mut records, 4, 1_250, &Words);
        assert!(now <= 1_250, "{now}");
        assert!(records[3].text.contains('\u{2026}'));
        assert_eq!(records[0].text, long("weit", 400));
        assert_eq!(records[2].text, long("nah", 400));
        // much too large: the far answer goes before the near one, the person's words stay
        let now = fit(&mut records, 4, 900, &Words);
        assert!(now <= 900, "{now}");
        assert!(records[0].text.contains('\u{2026}'));
        assert_eq!(records[2].text, long("nah", 400));
        let now = fit(&mut records, 4, 10, &Words);
        assert!(now > 10, "the person's words are never cut");
        assert_eq!(records[1].text, user_text);
        assert_eq!(records[4].text, "nein, so nicht");
    }

    #[test]
    fn the_context_names_project_space_signals_and_handles() {
        let turns = example_a_turns();
        let an = analyse(&turns, &Context::default());
        let handles: BTreeMap<String, String> = (1..=6)
            .map(|i| (format!("rec_{i}"), format!("r{i}")))
            .collect();
        let c = context(
            &Names {
                project: Some("drift-film"),
                space: Some("Building"),
            },
            &an.moments[0],
            &turns,
            &handles,
        );
        assert_eq!(
            c,
            "project: drift-film\nspace: Building\nsignals: caps_shout, neg_short, reminder\n\
             suspected mistake: r2\ntrigger: r4"
        );
    }
}
