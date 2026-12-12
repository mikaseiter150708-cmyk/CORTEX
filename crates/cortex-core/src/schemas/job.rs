//! J12 `run_schema` (05 §17.5): apply a tagging schema to the entries of a scope.
//!
//! In the order of the spec: the scope is counted, the cost is estimated (05 §2.8) and — when the
//! run is large — nothing happens until the person said yes; then labels with a rule are decided by
//! the rule (free), and the rest goes to a model in batches through `llm::call`. Without a model
//! only the rules run; a schema without any rule then does nothing and says so.
//!
//! The job works page by page with a checkpoint after each and looks at its status in between. A
//! job that waits for the yes has status `waiting_approval` and carries the estimate in its
//! progress detail; [`approve`] records the answer and puts it back into the queue.

use super::{
    apply, Change, Rules, Schema, Scope, ScopeArgs, AGENT, INBOX_SUMMARY, IN_SCOPE, PROMPT_VERSION,
    RULES_VERSION, SCHEMA_VERSION, STEP,
};
use crate::clock::Clock;
use crate::db::Db;
use crate::derive::{self, RunSpec, RunStatus, RunTotals};
use crate::folders::Deps;
use crate::inbox::{self, Dedupe, NewItem};
use crate::jobs;
use crate::lessons::Ai;
use crate::llm::call::{CallSpec, FallbackKind, Mixing};
use crate::llm::estimate::{self, Estimate, Speed, StepInput, StepParams, DEFAULT_CONCURRENCY};
use crate::llm::payload::SourceRecord;
use crate::llm::pricing::Price;
use crate::llm::{AiAccess, Mode, Outcome, Refusal};
use crate::{Error, Result};
use rusqlite::{params, Connection, OptionalExtension as _};
use serde::Serialize;
use serde_json::{json, Value};

/// Entries read per round.
pub const PAGE: usize = 200;
/// Tokens of an entry that are sent at most (05 §2.7).
pub const ITEM_TOKENS: usize = 200;
/// Characters of an entry the rules look at.
pub const RULE_CHARS: i64 = 8_000;
/// Error code of a job that waits for budget.
pub const WAITING_BUDGET: &str = "E_BUDGET";
/// Error code of a job that waits for the yes to its estimate.
pub const WAITING_APPROVAL: &str = "E_NEEDS_CONFIRMATION";
/// Tokens of prompt, schema and label descriptions sent with every call (05 §2.8 has no row for
/// this step; a starting value until `ai_usage` knows better).
pub const FIXED_TOKENS: f64 = 700.0;
/// Output tokens per tagged entry (`{"r":"r12","labels":["idea"],"confidence":0.8}`).
pub const OUT_TOKENS_PER_ITEM: f64 = 15.0;
/// Seconds per call over an API (the value of the other light step, classify).
pub const LATENCY_S: f64 = 6.0;

/// What a run would do, before it starts.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Plan {
    /// Entries in the scope.
    pub objects: u64,
    /// Of those, decided by a rule.
    pub by_rule: u64,
    /// The rest: needs a model.
    pub for_model: u64,
    /// Tokens of the rest, each entry counted up to [`ITEM_TOKENS`].
    pub content_tokens: u64,
    /// The cost estimate for the rest; `None` without a model or when nothing is left for one.
    pub estimate: Option<Estimate>,
}

struct Entry {
    id: String,
    tokens: u64,
    text: String,
}

fn page(conn: &Connection, a: &ScopeArgs, after: &str, limit: usize) -> Result<Vec<Entry>> {
    let mut st = conn.prepare_cached(&format!(
        "SELECT r.id, r.token_count, substr(r.text, 1, ?9) {IN_SCOPE} AND r.id > ?7 ORDER BY r.id LIMIT ?8"
    ))?;
    let rows = st.query_map(
        params![
            a.space,
            a.from,
            a.to,
            a.min_tokens,
            a.speakers,
            a.folders,
            after,
            i64::try_from(limit).unwrap_or(i64::MAX),
            RULE_CHARS
        ],
        |r| {
            Ok(Entry {
                id: r.get(0)?,
                tokens: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0),
                text: r.get(2)?,
            })
        },
    )?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Count a run before it starts: how many entries, how many a rule decides, and what the rest costs
/// (05 §2.8 with the batch size of §2.7 for the mode). Reads every entry of the scope once, page by
/// page.
pub fn plan(conn: &Connection, schema: &Schema, scope: &Scope, deps: &Deps<'_>) -> Result<Plan> {
    let rules = Rules::compile(&schema.definition)?;
    let args = ScopeArgs::new(conn, &schema.definition, scope)?;
    let mut p = Plan {
        objects: 0,
        by_rule: 0,
        for_model: 0,
        content_tokens: 0,
        estimate: None,
    };
    let mut after = String::new();
    loop {
        let entries = page(conn, &args, &after, PAGE)?;
        let Some(last) = entries.last() else { break };
        after.clone_from(&last.id);
        for e in &entries {
            p.objects += 1;
            if rules.decide(&e.text).is_empty() {
                p.for_model += 1;
                p.content_tokens += e.tokens.min(ITEM_TOKENS as u64);
            } else {
                p.by_rule += 1;
            }
        }
    }
    if let (Some(mode), Some(ai), true) = (deps.mode(conn, STEP)?, deps.ai, p.for_model > 0) {
        p.estimate = Some(estimate_for(conn, mode, ai, p.for_model, p.content_tokens)?);
    }
    Ok(p)
}

fn estimate_for(
    conn: &Connection,
    mode: Mode,
    ai: &Ai<'_>,
    units: u64,
    content_tokens: u64,
) -> Result<Estimate> {
    let provider = ai.route.provider;
    let batch = crate::llm::steps::limits(STEP).map_or(50, |l| l.batch(mode).max(1));
    let input = StepInput {
        step: STEP.to_string(),
        units,
        content_tokens,
        batch_size: batch,
        params: StepParams {
            trunc: 1.0,
            p_fixed: FIXED_TOKENS,
            out_per_call: f64::from(batch) * OUT_TOKENS_PER_ITEM,
            latency_s: LATENCY_S,
        },
        price: provider.price().unwrap_or(Price::FREE),
        caching: provider.caps().prompt_cache,
    };
    let speed = if provider.is_remote() {
        Speed::Api {
            concurrency: DEFAULT_CONCURRENCY,
        }
    } else {
        Speed::local_from_settings(conn)?
    };
    Ok(estimate::estimate(
        mode,
        &[input],
        speed,
        provider.caps().batch,
    ))
}

/// Counters of a `run_schema` job.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct SchemaStats {
    /// The schema.
    pub schema: String,
    /// Entries looked at in this invocation.
    pub objects: u64,
    /// Decided by a rule.
    pub by_rule: u64,
    /// Decided by a model.
    pub by_model: u64,
    /// Of all decided: "none".
    pub none: u64,
    /// Entries a gate kept on this Mac (space access, sealed, secret): not judged.
    pub held: u64,
    /// Entries without a valid answer after the whole retry ladder: not judged.
    pub failed: u64,
    /// Entries no rule decides, left alone because no model may be asked.
    pub left_for_model: u64,
    /// Labels added.
    pub new: u64,
    /// Labels an earlier run had given too.
    pub kept: u64,
    /// Labels of an earlier run this run did not give again (taken out of the current state).
    pub retired: u64,
    /// Calls that reached a model.
    pub model_calls: u64,
    /// The schema has no rule and no model may be asked: nothing was done.
    pub needs_model: bool,
    /// Why the model was not asked although one is there.
    pub blocked: Option<String>,
    /// Set when the run waits for the yes: `{"estimate_id", "headline", "estimate"}`.
    pub waiting_approval: Option<Value>,
    /// Set when the budget stopped the run; the job waits.
    pub waiting_budget: Option<String>,
    /// The job was paused or cancelled meanwhile.
    pub stopped: bool,
    /// Coverage of the scope after this invocation.
    pub coverage: Option<super::Coverage>,
    /// The run row.
    pub run_id: Option<String>,
}

/// The person's answer to the estimate of a waiting job. Yes: the job goes back into the queue and
/// runs. No: it is cancelled. Returns whether it will run.
pub fn approve(conn: &Connection, job_id: &str, yes: bool, now: i64) -> Result<bool> {
    let job = jobs::get(conn, job_id)?;
    let estimate_id = job
        .progress_detail
        .get("waiting_approval")
        .and_then(|w| w.get("estimate_id"))
        .and_then(Value::as_str)
        .filter(|_| job.status == "waiting_approval")
        .ok_or_else(|| Error::Invalid(format!("job {job_id} does not wait for a yes")))?;
    estimate::decide(conn, estimate_id, yes, now)?;
    if yes {
        conn.execute(
            "UPDATE jobs SET status = 'queued', error = NULL, error_kind = NULL, error_code = NULL, \
               checkpoint = json_set(checkpoint, '$.approved_estimate', ?2) WHERE id = ?1",
            params![job_id, estimate_id],
        )?;
    } else {
        conn.execute(
            "UPDATE jobs SET status = 'cancelled', finished_at = ?2 WHERE id = ?1",
            params![job_id, now],
        )?;
    }
    Ok(yes)
}

/// What asking a model about one batch gave.
#[derive(Default)]
struct Asked {
    decided: Vec<(String, Vec<String>, f64)>,
    held: u64,
    failed: u64,
    calls: u64,
    wait: Option<String>,
    blocked: Option<String>,
    totals: RunTotals,
}

fn shorten(text: &str, tokens: usize) -> String {
    if tokens <= ITEM_TOKENS {
        return text.to_string();
    }
    let chars = text.chars().count();
    text.chars().take(chars * ITEM_TOKENS / tokens).collect()
}

fn ask(
    conn: &Connection,
    clock: &dyn Clock,
    deps: &Deps<'_>,
    ai: &Ai<'_>,
    schema: &Schema,
    ids: &[&str],
    run: (&str, &str),
) -> Result<Asked> {
    let def = &schema.definition;
    let mut out = Asked::default();
    let mut records = SourceRecord::load(conn, ids, AiAccess::LocalOnly)?;
    for r in &mut records {
        r.text = shorten(&r.text, deps.tokens.count(&r.text));
    }
    let system = super::system_prompt(def.multi);
    let answer = def.answer_schema();
    let context = def.context();
    let semantic = |v: &Value| def.answer_checks(v);
    let mut spec = CallSpec::new(
        STEP,
        PROMPT_VERSION,
        SCHEMA_VERSION,
        &system,
        &answer,
        &records,
    );
    spec.context = Some(&context);
    spec.mixing = Mixing::Filter;
    spec.run_id = Some(run.0);
    spec.job_id = Some(run.1);
    spec.semantic = Some(&semantic);
    let llm = deps.llm(conn, clock, ai);
    let n = ids.len() as u64;
    let result = match llm.call(&spec, &ai.route)? {
        Outcome::Answered(r) => r,
        Outcome::Refused(Refusal::Budget(b)) => {
            out.wait = Some(b.to_string());
            return Ok(out);
        }
        Outcome::Refused(
            r @ (Refusal::ModeNoAi | Refusal::ModeLocalOnly | Refusal::ProviderNotChosen { .. }),
        ) => {
            out.blocked = Some(r.to_string());
            return Ok(out);
        }
        Outcome::Refused(_) => {
            out.held = n;
            return Ok(out);
        }
    };
    out.calls = u64::from(result.provider_calls);
    out.totals.tokens_in = result.usage.tokens_in;
    out.totals.tokens_cached = result.usage.tokens_cached;
    out.totals.tokens_out = result.usage.tokens_out;
    out.totals.cost_usd = result.cost;
    out.held = result.withheld.len() as u64;
    for f in &result.fallback {
        if let FallbackKind::Budget(b) = &f.kind {
            out.wait = Some(b.to_string());
        } else {
            out.failed += f.record_ids.len() as u64;
        }
    }
    for part in &result.parts {
        for t in part
            .value
            .get("tags")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
        {
            let Some(id) = t.get("record_id").and_then(Value::as_str) else {
                continue;
            };
            let labels: Vec<String> = t
                .get("labels")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect();
            let confidence = t.get("confidence").and_then(Value::as_f64).unwrap_or(0.0);
            if !out.decided.iter().any(|d| d.0 == id) {
                out.decided.push((id.to_string(), labels, confidence));
            }
        }
    }
    Ok(out)
}

fn wait(
    conn: &Connection,
    job_id: &str,
    status: &str,
    code: &str,
    why: &str,
    detail: &Value,
) -> Result<()> {
    conn.execute(
        "UPDATE jobs SET status = ?2, error_kind = 'needs_user', error_code = ?3, error = ?4, progress_detail = ?5, \
           lease_owner = NULL, lease_until = NULL WHERE id = ?1 AND status = 'running'",
        params![job_id, status, code, why, detail.to_string()],
    )?;
    Ok(())
}

/// Run a claimed job `run_schema` to its end.
///
/// Payload: `{"schema": "sch_…", "scope": {"folder"|"space"|"from"|"to": …}, "confirmed": true}` —
/// `confirmed` is the yes given together with the start (the dialog's button, `--yes`). Without it a
/// large run stops as `waiting_approval` with its estimate; [`approve`] continues it.
///
/// The job ends `done`, `waiting_approval`, or `waiting_budget` when the budget refused a call (what
/// was tagged so far stays; the job continues from its checkpoint). Returns the counters.
#[allow(
    clippy::too_many_lines,
    reason = "the loop of one job with its checkpoints"
)]
pub fn run_schema_job(db: &Db, clock: &dyn Clock, job_id: &str, deps: &Deps<'_>) -> Result<Value> {
    let w = db.writer();
    let job = jobs::get(&w, job_id)?;
    let schema_id = job
        .payload
        .get("schema")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::Invalid("run_schema needs a schema".into()))?;
    let schema = super::get(&w, schema_id)?;
    let def = &schema.definition;
    let scope: Scope = job
        .payload
        .get("scope")
        .cloned()
        .map(serde_json::from_value)
        .transpose()?
        .unwrap_or_default();
    let confirmed = job.payload.get("confirmed").and_then(Value::as_bool) == Some(true);
    let mode = deps.mode(&w, STEP)?;
    let mut st = SchemaStats {
        schema: schema.id.clone(),
        ..SchemaStats::default()
    };
    let now = clock.now_ms();
    // No AI: only schemas with rules (05 §2.2)
    if mode.is_none() && !def.has_rules() {
        st.needs_model = true;
        let detail = serde_json::to_value(&st)?;
        jobs::done(&w, job_id, &detail, now)?;
        return Ok(detail);
    }
    // the estimate and the yes, once per job
    let mut estimate_id: Option<String> = job
        .checkpoint
        .get("estimate_id")
        .and_then(Value::as_str)
        .map(str::to_string);
    let mut estimate_json: Option<Value> = None;
    let authorized = job.checkpoint.get("authorized").and_then(Value::as_bool) == Some(true);
    if mode.is_some() && !authorized {
        let p = plan(&w, &schema, &scope, deps)?;
        if let Some(est) = &p.estimate {
            estimate_json = Some(serde_json::to_value(est)?);
            let approved = job
                .checkpoint
                .get("approved_estimate")
                .and_then(Value::as_str);
            let approved_ok = match approved {
                Some(id) => w
                    .query_row(
                        "SELECT status = 'approved' FROM run_estimates WHERE id = ?1",
                        [id],
                        |r| r.get::<_, bool>(0),
                    )
                    .optional()?
                    .unwrap_or(false),
                None => false,
            };
            if approved_ok {
                estimate_id = approved.map(str::to_string);
            } else {
                let scope_json = json!({"schema": schema.id, "scope": scope, "objects": p.objects,
                                        "by_rule": p.by_rule, "for_model": p.for_model});
                match estimate::authorize(&w, est, &scope_json, confirmed, now)? {
                    Ok(ticket) => estimate_id = ticket.estimate_id,
                    Err(needs) => {
                        st.waiting_approval = Some(json!({
                            "estimate_id": needs.estimate_id,
                            "headline": needs.estimate.headline(),
                            "estimate": needs.estimate,
                            "objects": p.objects, "by_rule": p.by_rule, "for_model": p.for_model,
                        }));
                        let detail = serde_json::to_value(&st)?;
                        wait(
                            &w,
                            job_id,
                            "waiting_approval",
                            WAITING_APPROVAL,
                            "This run is large: it waits for a yes to its estimate",
                            &detail,
                        )?;
                        return Ok(detail);
                    }
                }
            }
        }
    }
    let rules = Rules::compile(def)?;
    let tags = super::tag_ids(&w, &schema.id)?;
    let args = ScopeArgs::new(&w, def, &scope)?;
    let earlier_runs: i64 = w.query_row(
        "SELECT count(DISTINCT i.run_id) FROM schema_run_items i JOIN derivation_runs d ON d.id = i.run_id \
          WHERE i.schema_id = ?1 AND coalesce(d.job_id, '') <> ?2",
        params![schema.id, job_id],
        |r| r.get(0),
    )?;
    let provider = deps.ai.filter(|_| mode.is_some()).map(|a| a.route.provider);
    let run_id = derive::start(
        &w,
        &RunSpec {
            step: STEP,
            agent: AGENT,
            mode: mode.unwrap_or(Mode::NoAi),
            provider: provider.map(<dyn crate::llm::Provider>::name),
            model: provider.map(<dyn crate::llm::Provider>::model),
            prompt_version: Some(if mode.is_some() {
                PROMPT_VERSION
            } else {
                RULES_VERSION
            }),
            schema_version: mode.is_some().then_some(SCHEMA_VERSION),
            scope: json!({"schema": schema.id, "version": schema.version, "scope": scope}),
            job_id: Some(job_id),
        },
        now,
    )?;
    w.execute(
        "UPDATE derivation_runs SET schema_id = ?2, estimate_json = ?3, approved_at = ?4 WHERE id = ?1",
        params![
            run_id,
            schema.id,
            estimate_json.as_ref().map(Value::to_string),
            estimate_id.as_ref().map(|_| now)
        ],
    )?;
    st.run_id = Some(run_id.clone());
    drop(w);
    let batch = mode.map_or(0, |m| {
        crate::llm::steps::limits(STEP).map_or(50, |l| l.batch(m).max(1)) as usize
    });
    let mut after: String = job
        .checkpoint
        .get("after")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let mut done: u64 = job
        .checkpoint
        .get("done")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let mut totals = RunTotals::default();
    let mut change = Change::default();
    let mut ask_model = mode.is_some();
    'pages: loop {
        let w = db.writer();
        if jobs::status(&w, job_id)? != "running" {
            st.stopped = true;
            break 'pages;
        }
        let now = clock.now_ms();
        let entries = page(&w, &args, &after, PAGE)?;
        let Some(last) = entries.last().map(|e| e.id.clone()) else {
            break 'pages;
        };
        let tx = w.unchecked_transaction()?;
        let mut open: Vec<&str> = Vec::new();
        let mut add = |c: Change| {
            change.new += c.new;
            change.kept += c.kept;
            change.retired += c.retired;
        };
        // rules first: free
        for e in &entries {
            st.objects += 1;
            totals.input_count += 1;
            let labels = rules.decide(&e.text);
            if labels.is_empty() {
                open.push(&e.id);
            } else {
                st.by_rule += 1;
                totals.output_count += 1;
                add(apply(
                    &tx, &schema.id, &tags, &e.id, &labels, 1.0, "rules", &run_id, now,
                )?);
            }
        }
        // the rest in batches to the model
        let mut reached = last.clone();
        let mut stop = false;
        match (deps.ai, ask_model) {
            (Some(ai), true) => {
                for ids in open.chunks(batch.max(1)) {
                    let asked = ask(&tx, clock, deps, ai, &schema, ids, (&run_id, job_id))?;
                    totals.add(&asked.totals);
                    st.model_calls += asked.calls;
                    st.held += asked.held;
                    st.failed += asked.failed;
                    for (id, labels, confidence) in &asked.decided {
                        st.by_model += 1;
                        totals.output_count += 1;
                        if labels.iter().all(|l| l == super::NONE) {
                            st.none += 1;
                        }
                        add(apply(
                            &tx,
                            &schema.id,
                            &tags,
                            id,
                            labels,
                            *confidence,
                            "ai",
                            &run_id,
                            now,
                        )?);
                    }
                    if let Some(why) = asked.blocked {
                        // no model may be asked: the rules go on, the rest is left
                        st.blocked = Some(why);
                        ask_model = false;
                        st.left_for_model += ids.len() as u64;
                    }
                    if let Some(why) = asked.wait {
                        // continue with this batch when there is budget again
                        st.waiting_budget = Some(why);
                        reached = ids
                            .first()
                            .and_then(|first| {
                                entries
                                    .iter()
                                    .position(|e| e.id == *first)
                                    .and_then(|i| i.checked_sub(1))
                                    .map(|i| entries[i].id.clone())
                            })
                            .unwrap_or_else(|| after.clone());
                        stop = true;
                        break;
                    }
                }
            }
            _ => st.left_for_model += open.len() as u64,
        }
        done += entries.iter().filter(|e| e.id <= reached).count() as u64;
        after = reached;
        jobs::checkpoint(
            &tx,
            job_id,
            0.5,
            &json!({"done": done, "unit": "entries"}),
            &json!({"after": after, "done": done, "authorized": true, "estimate_id": estimate_id}),
            now,
        )?;
        tx.commit()?;
        if stop {
            break 'pages;
        }
    }
    st.new = change.new;
    st.kept = change.kept;
    st.retired = change.retired;
    let w = db.writer();
    let now = clock.now_ms();
    st.coverage = Some(super::coverage(&w, &schema.id, &scope)?);
    let partial = st.stopped || st.waiting_budget.is_some();
    derive::finish(
        &w,
        &run_id,
        &totals,
        if partial {
            RunStatus::Partial
        } else {
            RunStatus::Ok
        },
        now,
    )?;
    // 05 §1.4.5: a second run says what it changed
    if earlier_runs > 0 && !partial && change.new + change.retired > 0 {
        let payload = json!({
            "title": format!("Reprocessing found {} new tags, retired {}", change.new, change.retired),
            "schema": schema.id, "schema_name": def.name, "run_id": run_id,
            "new": change.new, "kept": change.kept, "retired": change.retired,
        });
        let card = NewItem {
            dedupe: Dedupe::None,
            ..NewItem::about(INBOX_SUMMARY, "schema", &schema.id, &payload)
        };
        inbox::add(&w, &card, now)?;
    }
    let detail = serde_json::to_value(&st)?;
    if let Some(why) = &st.waiting_budget {
        wait(&w, job_id, "waiting_budget", WAITING_BUDGET, why, &detail)?;
    } else if !st.stopped {
        jobs::done(&w, job_id, &detail, now)?;
    }
    Ok(detail)
}
