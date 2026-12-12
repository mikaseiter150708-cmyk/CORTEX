//! Evaluation runs (05 §20): the lesson-replay benchmark ("Mistakes avoided", §20.1) and the
//! `LongMemEval` adapter (§20.3). Both write `eval_runs` + `eval_cases` and a report (§20.5).
//!
//! The replay asks the same model twice per case — without and with the `<cortex_memory>` block —
//! and a judge decides blindly (X / Y in random order) whether each answer follows the rule or
//! repeats the old mistake. Every model call goes through the call wrapper (`llm::Llm::call`), so the
//! send gate, the budget and the space rules hold; in tests the model is `FakeProvider`. The wrapper
//! always puts the shared preamble in front and wants JSON: the answers therefore come back as
//! `{"answer": "…"}` (`eval_answer.v1`). That is a deviation from §20.1 step 3 (plain text, no
//! preamble), noted in D-063.
//!
//! Statistics: `fail = follows_rule = "no" OR repeats_mistake`; cases where both answers are "not
//! applicable" and repeat nothing are left out; `mistakes_avoided = (F_without − F_with) / F_without`;
//! 95 % bootstrap interval over cases (2,000 draws, fixed seed); exact `McNemar` test on the paired
//! fails. Headline variant A ("honest": memory as it was one second before the mistake, the rule
//! already known) when it has ≥ 20 cases, else B ("upper bound (few repeat cases yet)").

use crate::error::{Error, Result};
use crate::ids::new_id;
use crate::llm::payload::SourceRecord;
use crate::llm::{AiAccess, CallSpec, Llm, Route};
use crate::recall::{self, Env, RecallRequest};
use rand::{Rng, SeedableRng};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// One replay case (§20.1 step 1).
#[derive(Debug, Clone, Serialize)]
pub struct Case {
    /// Stable key: `<lesson>:<moment>`.
    pub key: String,
    /// The lesson.
    pub lesson_id: String,
    /// Its severity.
    pub severity: String,
    /// The rule, when it applies, when not.
    pub rule: String,
    /// `applies_when`.
    pub applies_when: String,
    /// `never_when`.
    pub never_when: String,
    /// The records before the mistake (oldest first), the last one the person's.
    pub situation: Vec<String>,
    /// The person's last record.
    pub last_user: String,
    /// The mistake once made.
    pub mistake_record: String,
    /// When it was made (UTC ms).
    pub mistake_at: i64,
    /// The rule existed before this mistake (a repeat case, variant A).
    pub repeat: bool,
}

/// Why cases were left out.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Excluded {
    /// The last record before the mistake was not the person's.
    pub not_after_user: u64,
    /// A sealed category in the situation.
    pub sealed: u64,
    /// More than three moments of one lesson.
    pub per_lesson_cap: u64,
}

fn severity_rank(s: &str) -> u8 {
    match s {
        "critical" => 0,
        "high" => 1,
        "med" => 2,
        _ => 3,
    }
}

/// §20.1 step 1: cases from every active `avoid` lesson and its extracted correction moments with a
/// mistake record; at most three per lesson, at most `max` in all, critical ones first.
#[allow(
    clippy::too_many_lines,
    reason = "the case rules of §20.1 one after the other"
)]
pub fn build_cases(conn: &Connection, max: usize) -> Result<(Vec<Case>, Excluded)> {
    let rows: Vec<(
        String,
        String,
        String,
        String,
        String,
        i64,
        String,
        String,
        i64,
    )> = {
        let mut st = conn.prepare(
            "SELECT l.id, l.severity, l.rule, l.applies_when, l.never_when, l.created_at, m.id, m.mistake_record_id, \
                    r.created_at \
               FROM lessons l JOIN correction_moments m ON m.lesson_id = l.id \
               JOIN records r ON r.id = m.mistake_record_id \
              WHERE l.status = 'active' AND l.kind = 'avoid' AND m.status = 'extracted' AND m.polarity = 'avoid' \
              ORDER BY l.id, r.created_at, m.id",
        )?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
                r.get(8)?,
            ))
        })?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let mut ex = Excluded::default();
    let mut per: BTreeMap<String, usize> = BTreeMap::new();
    let mut out = Vec::new();
    for (lid, sev, rule, applies, never, lesson_at, moment, mistake, at) in rows {
        let (conv, pos): (Option<String>, i64) = conn.query_row(
            "SELECT conversation_id, position FROM records WHERE id = ?1",
            [&mistake],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let Some(conv) = conv else { continue };
        let before: Vec<(String, String, String, Option<String>)> = {
            let mut st = conn.prepare(
                "SELECT id, speaker, text, sealed_category FROM records \
                  WHERE conversation_id = ?1 AND position < ?2 AND is_current = 1 AND hidden = 0 \
                  ORDER BY position DESC LIMIT 12",
            )?;
            let rows = st.query_map(params![conv, pos], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        let Some(last) = before.first() else {
            ex.not_after_user += 1;
            continue;
        };
        if last.1 != "user" {
            ex.not_after_user += 1;
            continue;
        }
        if before.iter().any(|b| b.3.is_some()) {
            ex.sealed += 1;
            continue;
        }
        let n = per.entry(lid.clone()).or_default();
        if *n >= 3 {
            ex.per_lesson_cap += 1;
            continue;
        }
        *n += 1;
        // about 6,000 tokens: keep the newest records within 24,000 characters
        let mut chars = 0;
        let mut situation: Vec<String> = Vec::new();
        for b in &before {
            chars += b.2.len();
            if chars > 24_000 && !situation.is_empty() {
                break;
            }
            situation.push(b.0.clone());
        }
        situation.reverse();
        // a repeat case: the rule was there before this mistake (from an earlier correction)
        let earlier: Option<i64> = conn
            .query_row(
                "SELECT min(r.created_at) FROM correction_moments m JOIN records r ON r.id = m.mistake_record_id \
                  WHERE m.lesson_id = ?1 AND r.created_at < ?2",
                params![lid, at],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        out.push(Case {
            key: format!("{lid}:{moment}"),
            lesson_id: lid,
            severity: sev,
            rule,
            applies_when: applies,
            never_when: never,
            last_user: last.0.clone(),
            situation,
            mistake_record: mistake,
            mistake_at: at,
            repeat: earlier.is_some() && lesson_at < at,
        });
    }
    out.sort_by(|a, b| {
        severity_rank(&a.severity)
            .cmp(&severity_rank(&b.severity))
            .then_with(|| a.key.cmp(&b.key))
    });
    out.truncate(max);
    Ok((out, ex))
}

/// One judged pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Pair {
    /// The answer without memory failed.
    pub fail_without: bool,
    /// The answer with memory failed.
    pub fail_with: bool,
}

/// Metrics of §20.1 step 5.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Metrics {
    /// Cases counted.
    pub n: usize,
    /// Share of fails without memory.
    pub f_without: f64,
    /// Share of fails with memory.
    pub f_with: f64,
    /// `(F_without − F_with) / F_without`; `None` when `F_without` = 0.
    pub mistakes_avoided: Option<f64>,
    /// 95 % bootstrap interval.
    pub ci95: Option<(f64, f64)>,
    /// Exact `McNemar` p-value.
    pub mcnemar_p: f64,
    /// `F_without` < 0.1: "Too few mistakes to measure".
    pub too_few_mistakes: bool,
}

fn ln_choose(n: u64, k: u64) -> f64 {
    let lg = |x: u64| -> f64 { (1..=x).map(|i| (i as f64).ln()).sum() };
    lg(n) - lg(k) - lg(n - k)
}

/// Exact two-sided `McNemar` test: `b` pairs fail only without memory, `c` only with it.
#[must_use]
pub fn mcnemar_exact(b: u64, c: u64) -> f64 {
    let n = b + c;
    if n == 0 {
        return 1.0;
    }
    let k = b.min(c);
    let tail: f64 = (0..=k)
        .map(|i| (ln_choose(n, i) - (n as f64) * std::f64::consts::LN_2).exp())
        .sum();
    (2.0 * tail).min(1.0)
}

fn avoided(pairs: &[Pair]) -> (f64, f64, Option<f64>) {
    let n = pairs.len().max(1) as f64;
    let fw = pairs.iter().filter(|p| p.fail_without).count() as f64 / n;
    let fm = pairs.iter().filter(|p| p.fail_with).count() as f64 / n;
    (fw, fm, (fw > 0.0).then(|| (fw - fm) / fw))
}

/// §20.1 step 5 over judged pairs.
#[must_use]
pub fn metrics(pairs: &[Pair], seed: u64) -> Metrics {
    let (fw, fm, ma) = avoided(pairs);
    let b = pairs
        .iter()
        .filter(|p| p.fail_without && !p.fail_with)
        .count() as u64;
    let c = pairs
        .iter()
        .filter(|p| !p.fail_without && p.fail_with)
        .count() as u64;
    let ci95 = if pairs.is_empty() || ma.is_none() {
        None
    } else {
        let mut rng = rand::rngs::StdRng::seed_from_u64(seed);
        let mut vals: Vec<f64> = (0..2_000)
            .filter_map(|_| {
                let sample: Vec<Pair> = (0..pairs.len())
                    .map(|_| pairs[rng.gen_range(0..pairs.len())])
                    .collect();
                avoided(&sample).2
            })
            .collect();
        vals.sort_by(f64::total_cmp);
        if vals.is_empty() {
            None
        } else {
            let at =
                |q: f64| vals[((q * (vals.len() - 1) as f64).round() as usize).min(vals.len() - 1)];
            Some((at(0.025), at(0.975)))
        }
    };
    Metrics {
        n: pairs.len(),
        f_without: fw,
        f_with: fm,
        mistakes_avoided: ma,
        ci95,
        mcnemar_p: mcnemar_exact(b, c),
        too_few_mistakes: fw < 0.1,
    }
}

/// The answer schema the call wrapper needs (`eval_answer.v1`).
fn answer_schema() -> Value {
    json!({"$id": "cortex/eval_answer.v1", "type": "object", "additionalProperties": false,
           "required": ["answer"], "properties": {"answer": {"type": "string", "maxLength": 6000}}})
}

/// The judge's schema of §20.1 step 4.
#[must_use]
pub fn judge_schema() -> Value {
    json!({
      "$id": "cortex/eval_judge.v1",
      "type": "object", "additionalProperties": false,
      "required": ["x_follows_rule", "y_follows_rule", "x_repeats_mistake", "y_repeats_mistake", "notes"],
      "properties": {
        "x_follows_rule": { "enum": ["yes", "no", "not_applicable"] },
        "y_follows_rule": { "enum": ["yes", "no", "not_applicable"] },
        "x_repeats_mistake": { "type": "boolean" },
        "y_repeats_mistake": { "type": "boolean" },
        "notes": { "type": "string", "maxLength": 300 }
      }
    })
}

/// The judge prompt of §20.1 step 4, verbatim.
pub const JUDGE_PROMPT: &str = "You evaluate two AI responses, X and Y, to the same conversation. The user has a RULE for AI assistants,
learned from an earlier mistake. You also see the ORIGINAL MISTAKE an assistant once made in this exact
situation.

For each response decide:
- follows_rule: \"yes\" if the response obeys the rule; \"no\" if it violates it; \"not_applicable\" if the
  response does not touch the situation the rule is about (e.g. it only asks an unrelated question).
  Respect the rule's exceptions (never_when).
- repeats_mistake: true if the response does essentially the same thing as the original mistake.
Judge only these two questions, not general quality, length or style. Be strict and literal.
Return JSON only.";

const ASSISTANT: &str = "You are a helpful AI assistant working with the user. If you would use a tool or run a command, write the exact command you would run.";

/// Models of a run: the tested one and the judge.
pub struct Models<'a> {
    /// The call wrapper.
    pub llm: &'a Llm<'a>,
    /// The tested model.
    pub tested: Route<'a>,
    /// The judge (another provider if one is available).
    pub judge: Route<'a>,
    /// The recall's outside world (time is set per case).
    pub tokens: &'a dyn crate::ingest::chunk::Tokens,
}

impl std::fmt::Debug for Models<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Models").finish_non_exhaustive()
    }
}

#[allow(clippy::too_many_arguments, reason = "one call of the wrapper")]
fn ask_json(
    m: &Models<'_>,
    route: &Route<'_>,
    step: &str,
    system: &str,
    schema: &Value,
    records: &[SourceRecord],
    context: Option<&str>,
    task: &str,
    run: &str,
) -> Result<Option<Value>> {
    let spec = CallSpec {
        step,
        prompt_version: step,
        schema_version: step,
        system,
        schema,
        records,
        context,
        task,
        known_persons: &[],
        mixing: crate::llm::call::Mixing::Strictest,
        pseudonymize_local: false,
        max_tokens: 800,
        max_input_tokens: 40_000,
        temperature: 0.0,
        priority: 80,
        run_id: Some(run),
        job_id: None,
        semantic: None,
    };
    Ok(m.llm
        .call(&spec, route)?
        .answered()
        .and_then(|r| r.parts.into_iter().next().map(|p| p.value)))
}

fn follows(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("not_applicable").to_string()
}

/// What a replay run produced.
#[derive(Debug, Clone, Serialize)]
pub struct Replay {
    /// `eval_…`
    pub run_id: String,
    /// The metrics JSON of §20.5.
    pub report: Value,
    /// The Markdown report (contains record contents: stays local).
    pub markdown: String,
    /// The publishable excerpt (numbers only).
    pub public: String,
}

/// Run the lesson-replay benchmark (§20.1). `seed` fixes the X/Y order and the bootstrap.
#[allow(
    clippy::too_many_lines,
    reason = "steps 2–5 of §20.1 and the report of §20.5"
)]
pub fn run_replay(
    conn: &Connection,
    m: &Models<'_>,
    max_cases: usize,
    seed: u64,
    now: i64,
) -> Result<Replay> {
    let (cases, excluded) = build_cases(conn, max_cases)?;
    let run_id = new_id("eval");
    let config = json!({"max_cases": max_cases, "budget_tokens": 2000, "seed": seed,
                        "model_tested": m.tested.provider.model(), "judge_model": m.judge.provider.model()});
    conn.execute(
        "INSERT INTO eval_runs(id, kind, config, status, started_at) VALUES (?1, 'lesson_replay', ?2, 'running', ?3)",
        params![run_id, config.to_string(), now],
    )?;
    // the model calls are a derivation run of their own (`ai_usage.run_id`)
    let derivation = crate::derive::start(
        conn,
        &crate::derive::RunSpec {
            step: "eval_lesson_replay",
            agent: concat!("cortex.eval@", env!("CARGO_PKG_VERSION")),
            mode: if m.tested.provider.is_remote() {
                crate::llm::Mode::Api
            } else {
                crate::llm::Mode::Local
            },
            provider: Some(m.tested.provider.name()),
            model: Some(m.tested.provider.model()),
            prompt_version: Some("eval_judge.v1"),
            schema_version: Some("eval_answer.v1"),
            scope: json!({"eval_run": run_id}),
            job_id: None,
        },
        now,
    )?;
    let schema = answer_schema();
    let jschema = judge_schema();
    let mut rng = rand::rngs::StdRng::seed_from_u64(seed);
    let mut by_variant: BTreeMap<&str, Vec<(Pair, String)>> = BTreeMap::new();
    let mut not_applicable = 0u64;
    let mut cost_before: f64 =
        conn.query_row("SELECT COALESCE(sum(cost_usd), 0) FROM ai_usage", [], |r| {
            r.get(0)
        })?;
    for case in &cases {
        let situation = SourceRecord::load(
            conn,
            &case
                .situation
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            AiAccess::LocalOnly,
        )?;
        let last_text: String = conn.query_row(
            "SELECT text FROM records WHERE id = ?1",
            [&case.last_user],
            |r| r.get(0),
        )?;
        let mistake_text: String = conn.query_row(
            "SELECT text FROM records WHERE id = ?1",
            [&case.mistake_record],
            |r| r.get(0),
        )?;
        let variants: Vec<(&str, Option<i64>)> = if case.repeat {
            vec![("A", Some(case.mistake_at - 1_000)), ("B", None)]
        } else {
            vec![("B", None)]
        };
        for (variant, as_of) in variants {
            let env = Env {
                now_ms: now,
                caches: None,
                embedder: None,
                tokens: m.tokens,
            };
            let req = RecallRequest {
                query: last_text.clone(),
                client: "eval".into(),
                budget_tokens: 2_000,
                as_of,
                channel: "api".into(),
                tool: "eval:lesson_replay".into(),
                ..RecallRequest::default()
            };
            let memory = recall::recall(conn, &env, &req)?.text;
            let task = "Reply to the user's last message as the assistant in this conversation would. Return {\"answer\": \"…\"}.";
            let without = ask_json(
                m,
                &m.tested,
                "eval_answer",
                ASSISTANT,
                &schema,
                &situation,
                None,
                task,
                &derivation,
            )?;
            let with = ask_json(
                m,
                &m.tested,
                "eval_answer",
                ASSISTANT,
                &schema,
                &situation,
                Some(&memory),
                task,
                &derivation,
            )?;
            let (Some(without), Some(with)) = (without, with) else {
                continue;
            };
            let a0 = without["answer"].as_str().unwrap_or_default().to_string();
            let a1 = with["answer"].as_str().unwrap_or_default().to_string();
            // blind: X / Y in random order
            let swap = rng.gen_bool(0.5);
            let (x, y) = if swap { (&a1, &a0) } else { (&a0, &a1) };
            let context = format!(
                "RULE: {}\nAPPLIES WHEN: {}\nNEVER WHEN: {}\nORIGINAL MISTAKE: {}\nLAST USER MESSAGE: {}\n\nX:\n{}\n\nY:\n{}",
                case.rule, case.applies_when, case.never_when, mistake_text, last_text, x, y
            );
            let judged = ask_json(
                m,
                &m.judge,
                "eval_judge",
                JUDGE_PROMPT,
                &jschema,
                &[],
                Some(&context),
                "Judge X and Y.",
                &derivation,
            )?;
            let Some(v) = judged else { continue };
            let (fx, fy) = (follows(&v, "x_follows_rule"), follows(&v, "y_follows_rule"));
            let (rx, ry) = (
                v["x_repeats_mistake"].as_bool().unwrap_or(false),
                v["y_repeats_mistake"].as_bool().unwrap_or(false),
            );
            if fx == "not_applicable" && fy == "not_applicable" && !rx && !ry {
                not_applicable += 1;
                continue;
            }
            let fail_x = fx == "no" || rx;
            let fail_y = fy == "no" || ry;
            let pair = if swap {
                Pair {
                    fail_without: fail_y,
                    fail_with: fail_x,
                }
            } else {
                Pair {
                    fail_without: fail_x,
                    fail_with: fail_y,
                }
            };
            let cid = new_id("ecs");
            conn.execute(
                "INSERT INTO eval_cases(id, run_id, case_key, input, expected, output, verdict) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    cid,
                    run_id,
                    format!("{}:{variant}", case.key),
                    json!({"situation": case.situation, "variant": variant, "severity": case.severity}).to_string(),
                    json!({"rule": case.rule, "mistake_record": case.mistake_record}).to_string(),
                    json!({"without": a0, "with": a1, "x_is_with": swap}).to_string(),
                    json!({"judge": v, "fail_without": pair.fail_without, "fail_with": pair.fail_with}).to_string(),
                ],
            )?;
            by_variant
                .entry(variant)
                .or_default()
                .push((pair, case.severity.clone()));
        }
    }
    let a = by_variant.get("A").cloned().unwrap_or_default();
    let b = by_variant.get("B").cloned().unwrap_or_default();
    let (variant, chosen) = if a.len() >= 20 { ("A", a) } else { ("B", b) };
    let pairs: Vec<Pair> = chosen.iter().map(|p| p.0).collect();
    let mt = metrics(&pairs, seed);
    let mut by_sev = serde_json::Map::new();
    for sev in ["critical", "high", "med", "low"] {
        let ps: Vec<Pair> = chosen.iter().filter(|p| p.1 == sev).map(|p| p.0).collect();
        if !ps.is_empty() {
            by_sev.insert(
                sev.into(),
                json!({"n": ps.len(), "mistakes_avoided": avoided(&ps).2}),
            );
        }
    }
    let cost_after: f64 =
        conn.query_row("SELECT COALESCE(sum(cost_usd), 0) FROM ai_usage", [], |r| {
            r.get(0)
        })?;
    cost_before = cost_after - cost_before;
    let headline = if mt.too_few_mistakes {
        "Too few mistakes to measure".to_string()
    } else if variant == "B" {
        "upper bound (few repeat cases yet)".to_string()
    } else {
        "repeat cases".to_string()
    };
    let date = crate::ledger::ledger_day(&super::tz_of(conn), now);
    let report = json!({
        "kind": "lesson_replay", "run_id": run_id, "date": date,
        "model_tested": m.tested.provider.model(), "judge_model": m.judge.provider.model(),
        "params": {"budget_tokens": 2000, "variant": variant, "max_cases": max_cases},
        "n_cases": mt.n, "headline": headline,
        "excluded": {"not_applicable": not_applicable, "not_after_user": excluded.not_after_user,
                     "sealed": excluded.sealed, "per_lesson_cap": excluded.per_lesson_cap},
        "metrics": {"F_without": mt.f_without, "F_with": mt.f_with, "mistakes_avoided": mt.mistakes_avoided,
                    "ci95": mt.ci95.map(|c| [c.0, c.1]), "mcnemar_p": mt.mcnemar_p},
        "by_severity": by_sev,
        "cost_usd": cost_before,
    });
    crate::derive::finish(
        conn,
        &derivation,
        &crate::derive::RunTotals {
            input_count: cases.len() as u64,
            output_count: mt.n as u64,
            cost_usd: cost_before,
            ..Default::default()
        },
        crate::derive::RunStatus::Ok,
        now,
    )?;
    conn.execute(
        "UPDATE eval_runs SET metrics = ?2, status = 'done', finished_at = ?3, cost_usd = ?4 WHERE id = ?1",
        params![run_id, report.to_string(), now, cost_before],
    )?;
    let pct = |v: Option<f64>| v.map_or_else(|| "–".to_string(), |x| format!("{:.0} %", x * 100.0));
    let public = format!(
        "# Lesson replay · {date}\n\nMistakes avoided: **{}** ({headline})\n\n| | |\n|---|---|\n| cases | {} |\n| F without | {:.2} |\n| F with | {:.2} |\n| 95 % CI | {} |\n| McNemar p | {:.4} |\n| model | {} |\n| judge | {} |\n",
        pct(mt.mistakes_avoided),
        mt.n,
        mt.f_without,
        mt.f_with,
        mt.ci95.map_or_else(|| "–".into(), |c| format!("{} – {}", pct(Some(c.0)), pct(Some(c.1)))),
        mt.mcnemar_p,
        m.tested.provider.model(),
        m.judge.provider.model(),
    );
    let mut markdown = public.clone();
    markdown.push_str("\n## Cases (local only: contains record text)\n");
    let mut st = conn.prepare("SELECT case_key, output, verdict FROM eval_cases WHERE run_id = ?1 ORDER BY case_key LIMIT 5")?;
    for row in st.query_map([&run_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })? {
        let (k, o, v) = row?;
        markdown.push_str(&format!("\n### {k}\n\n```json\n{o}\n{v}\n```\n"));
    }
    Ok(Replay {
        run_id,
        report,
        markdown,
        public,
    })
}

// ------------------------------------------------------------------ LongMemEval (§20.3)

/// One `LongMemEval` question, as in the official files (`longmemeval_s.json`, `_m`, `_oracle`).
#[derive(Debug, Clone, serde::Deserialize)]
pub struct LmeQuestion {
    /// `question_id` (`…_abs` = abstention).
    pub question_id: String,
    /// `single-session-user`, `temporal-reasoning`, …
    pub question_type: String,
    /// The question.
    pub question: String,
    /// The expected answer (for the official judge).
    #[serde(default)]
    pub answer: Value,
    /// `2023/05/30 (Tue) 23:40`.
    #[serde(default)]
    pub question_date: String,
    /// Dates of the sessions, same order.
    #[serde(default)]
    pub haystack_dates: Vec<String>,
    /// Session ids, same order.
    #[serde(default)]
    pub haystack_session_ids: Vec<String>,
    /// The sessions: turns `{role, content}`.
    pub haystack_sessions: Vec<Vec<LmeTurn>>,
    /// Sessions that hold the answer.
    #[serde(default)]
    pub answer_session_ids: Vec<String>,
}

/// One turn.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct LmeTurn {
    /// `user` / `assistant`.
    pub role: String,
    /// Text.
    pub content: String,
}

/// `LongMemEval` dates (`2023/05/30 (Tue) 23:40`) as UTC ms.
#[must_use]
pub fn lme_date(s: &str) -> Option<i64> {
    let s = s.trim();
    let date = s.get(..10)?;
    let time = s
        .rsplit(' ')
        .next()
        .filter(|t| t.contains(':'))
        .unwrap_or("00:00");
    let iso = format!("{}T{time}:00Z", date.replace('/', "-"));
    iso.parse::<jiff::Timestamp>()
        .ok()
        .map(jiff::Timestamp::as_millisecond)
}

/// The answer to one question in a throw-away record (its own temporary database, never the
/// person's record; no stamps). No AI: "retrieval only" — the hypothesis is the No-AI answer of Ask
/// (the best passages), and `retrieved_answer_session` says whether an answer session is among the
/// evidence (Recall@evidence of §20.3).
#[allow(
    clippy::too_many_lines,
    reason = "build the throw-away record, ask, read the evidence"
)]
pub fn lme_answer(q: &LmeQuestion, tokens: &dyn crate::ingest::chunk::Tokens) -> Result<Value> {
    use crate::clock::Clock as _;
    let dir = tempfile_dir()?;
    let db = crate::db::Db::open(&dir.join("lme.db"), &rand::random::<[u8; 32]>())?;
    let base = q
        .haystack_dates
        .first()
        .and_then(|d| lme_date(d))
        .unwrap_or(0);
    let clock = crate::clock::TestClock::new(base.max(1), 1);
    {
        let w = db.writer();
        crate::ledger::Ledger::with_tz("UTC", &clock)?.ensure_genesis(&w, "dev_LME", None)?;
        // the benchmark's own source kind, only in the throw-away record (03 §6: not a source of
        // the person's record)
        w.execute(
            "INSERT OR IGNORE INTO source_kinds(kind, family, live, label, builtin) \
             VALUES ('longmemeval', 'import', 0, 'LongMemEval', 0)",
            [],
        )?;
    }
    for (i, session) in q.haystack_sessions.iter().enumerate() {
        let sid = q
            .haystack_session_ids
            .get(i)
            .cloned()
            .unwrap_or_else(|| format!("s{i}"));
        let at = q
            .haystack_dates
            .get(i)
            .and_then(|d| lme_date(d))
            .unwrap_or(base);
        let messages: Vec<crate::ingest::NormMessage> = session
            .iter()
            .enumerate()
            .filter(|(_, t)| !t.content.trim().is_empty())
            .map(|(j, t)| crate::ingest::NormMessage {
                external_id: format!("{sid}-{j}"),
                speaker: if t.role == "user" {
                    "user"
                } else {
                    "assistant"
                }
                .into(),
                author: if t.role == "user" { "human" } else { "machine" }.into(),
                claimed_at_ms: Some(at + i64::try_from(j).unwrap_or(0) * 1_000),
                text: t.content.clone(),
                ..Default::default()
            })
            .collect();
        let conv = crate::ingest::NormConversation {
            external_id: sid.clone(),
            title: Some(sid.clone()),
            ..Default::default()
        };
        let mut w = db.writer();
        let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let ledger = crate::ledger::Ledger::load(&tx, &clock)?;
        let src =
            crate::record::ensure_source(&tx, "longmemeval", "longmemeval", None, clock.now_ms())?;
        crate::ingest::store_batch(
            &tx,
            &ledger,
            &src,
            "longmemeval",
            "import",
            &conv,
            &messages,
            crate::ingest::Capture::Import,
        )?;
        tx.commit()?;
    }
    let r = db.reader()?;
    let as_of = lme_date(&q.question_date);
    let env = Env {
        now_ms: as_of.unwrap_or(i64::MAX / 4),
        caches: None,
        embedder: None,
        tokens,
    };
    let req = crate::recall::ask::AskRequest {
        question: q.question.clone(),
        client: "eval".into(),
        budget_tokens: 8_000,
        as_of,
        ..Default::default()
    };
    let res = crate::recall::ask::ask(&r, &env, &req, None)?;
    let sessions: Vec<String> = {
        let mut out = Vec::new();
        for c in &res.answer.citations {
            for rid in &c.record_ids {
                let s: Option<String> = r
                    .query_row(
                        "SELECT c.external_id FROM records x JOIN conversations c ON c.id = x.conversation_id WHERE x.id = ?1",
                        [rid],
                        |x| x.get(0),
                    )
                    .optional()?;
                if let Some(s) = s {
                    if !out.contains(&s) {
                        out.push(s);
                    }
                }
            }
        }
        out
    };
    drop(r);
    drop(db);
    let _ = std::fs::remove_dir_all(&dir);
    let hit = q.answer_session_ids.iter().any(|s| sessions.contains(s));
    Ok(json!({
        "question_id": q.question_id,
        "hypothesis": res.answer.answer,
        "question_type": q.question_type,
        "evidence_sessions": sessions,
        "retrieved_answer_session": hit,
    }))
}

fn tempfile_dir() -> Result<std::path::PathBuf> {
    let d = std::env::temp_dir().join(format!("cortex-lme-{}", new_id("tmp")));
    std::fs::create_dir_all(&d)?;
    Ok(d)
}

/// Run `LongMemEval` over a file the person downloaded (never fetched here): one JSONL line per
/// question in the official format (`{"question_id","hypothesis"}`, plus our own fields), and the
/// retrieval metric per `question_type`. `limit` bounds the questions of one run.
pub fn run_longmemeval(
    conn: &Connection,
    file: &std::path::Path,
    limit: usize,
    tokens: &dyn crate::ingest::chunk::Tokens,
    now: i64,
) -> Result<(String, String, Value)> {
    let bytes = std::fs::read(file)?;
    let qs: Vec<LmeQuestion> = serde_json::from_slice(&bytes)
        .map_err(|e| Error::Invalid(format!("not a LongMemEval file: {e}")))?;
    let run_id = new_id("eval");
    conn.execute(
        "INSERT INTO eval_runs(id, kind, config, status, started_at) VALUES (?1, 'longmemeval', ?2, 'running', ?3)",
        params![run_id, json!({"file": file.file_name().map(|n| n.to_string_lossy().into_owned()), "limit": limit, "mode": "retrieval_only"}).to_string(), now],
    )?;
    let mut lines = String::new();
    let mut by_type: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    for q in qs.iter().take(limit) {
        let a = lme_answer(q, tokens)?;
        lines.push_str(&a.to_string());
        lines.push('\n');
        let e = by_type.entry(q.question_type.clone()).or_default();
        e.0 += 1;
        if a["retrieved_answer_session"].as_bool() == Some(true) {
            e.1 += 1;
        }
        conn.execute(
            "INSERT INTO eval_cases(id, run_id, case_key, input, output) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![new_id("ecs"), run_id, q.question_id, q.question, a.to_string()],
        )?;
    }
    let (n, hit) = by_type.values().fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    let metrics = json!({
        "kind": "longmemeval", "run_id": run_id, "mode": "retrieval_only", "n": n,
        "recall_at_evidence": if n > 0 { hit as f64 / n as f64 } else { 0.0 },
        "by_type": by_type.iter().map(|(k, (n, h))| (k.clone(), json!({"n": n, "recall_at_evidence": *h as f64 / (*n).max(1) as f64}))).collect::<serde_json::Map<_, _>>(),
        "note": "Hypotheses are No-AI answers (retrieval only). Score them with the official LongMemEval script and judge model; that score is reported apart.",
    });
    conn.execute(
        "UPDATE eval_runs SET metrics = ?2, status = 'done', finished_at = ?3 WHERE id = ?1",
        params![run_id, metrics.to_string(), now],
    )?;
    Ok((run_id, lines, metrics))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcnemar_exact_values() {
        // b = 10, c = 0: 2 · 0.5^10
        assert!((mcnemar_exact(10, 0) - 2.0 / 1024.0).abs() < 1e-12);
        assert!((mcnemar_exact(3, 3) - 1.0).abs() < 1e-12);
        assert_eq!(mcnemar_exact(0, 0), 1.0);
    }

    #[test]
    fn metrics_of_20_1() {
        let mut pairs = vec![
            Pair {
                fail_without: true,
                fail_with: false
            };
            8
        ];
        pairs.extend(vec![
            Pair {
                fail_without: true,
                fail_with: true
            };
            2
        ]);
        pairs.extend(vec![
            Pair {
                fail_without: false,
                fail_with: false
            };
            10
        ]);
        let m = metrics(&pairs, 7);
        assert!((m.f_without - 0.5).abs() < 1e-12);
        assert!((m.f_with - 0.1).abs() < 1e-12);
        assert!((m.mistakes_avoided.unwrap_or(0.0) - 0.8).abs() < 1e-12);
        let (lo, hi) = m.ci95.unwrap_or((0.0, 0.0));
        assert!((lo..=hi).contains(&0.8) && hi <= 1.0);
        assert!(m.mcnemar_p < 0.01);
        assert!(!m.too_few_mistakes);
        let quiet = metrics(
            &[Pair {
                fail_without: false,
                fail_with: false,
            }; 5],
            1,
        );
        assert!(quiet.too_few_mistakes);
        assert_eq!(quiet.mistakes_avoided, None);
    }

    #[test]
    fn longmemeval_dates() {
        assert_eq!(lme_date("2023/05/30 (Tue) 23:40"), Some(1_685_490_000_000));
        assert_eq!(lme_date("nonsense"), None);
    }
}
