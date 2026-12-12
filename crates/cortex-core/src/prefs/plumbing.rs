//! What the jobs of steps 5.5 and 5.9 share: the mode a step works in, the run rows of one job, the
//! list of conversations that are due, similarity of two statements with and without an embedding
//! provider, and the small writers every derived object needs (evidence, links, Inbox cards, the
//! marks of a person).

use crate::clock::Clock;
use crate::derive::{self, RunSpec, RunStatus, RunTotals};
use crate::embed::{self, cosine, normalize, Embedder};
use crate::ids::new_id;
use crate::lessons::{Ai, Deps};
use crate::llm::mode::MemorySettings;
use crate::llm::{Llm, Mode};
use crate::Result;
use rusqlite::{params, Connection, OptionalExtension as _};
use serde_json::{json, Value};

/// A conversation counts as resting ten minutes after its last message (05 §1.2).
pub(crate) const REST_MS: i64 = 10 * 60_000;
/// Conversations read per round.
pub(crate) const BATCH: usize = 50;
/// Error code of a job that waits for budget.
pub(crate) const WAITING_BUDGET: &str = "E_BUDGET";

pub(crate) fn int(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// A confidence as it is stored: six decimals, so 0.35 is 0.35 and not the nearest `f32`.
pub(crate) fn stored(x: f32) -> f64 {
    (f64::from(x.clamp(0.0, 1.0)) * 1e6).round() / 1e6
}

/// The mode a step works in with these means: `None` is the No-AI way.
pub(crate) fn mode(deps: &Deps<'_>, conn: &Connection, step: &str) -> Result<Option<Mode>> {
    let Some(ai) = deps.ai else { return Ok(None) };
    let remote = ai.route.provider.is_remote();
    Ok(
        match (MemorySettings::load(conn)?.step_mode(step), remote) {
            (Mode::NoAi, _) | (Mode::Local, true) => None,
            (_, true) => Some(Mode::Api),
            (_, false) => Some(Mode::Local),
        },
    )
}

/// The call wrapper for one connection.
pub(crate) fn llm<'c>(
    deps: &Deps<'c>,
    conn: &'c Connection,
    clock: &'c dyn Clock,
    ai: &'c Ai<'_>,
) -> Llm<'c> {
    Llm {
        conn,
        clock,
        tok: deps.tokens,
        sleeper: ai.sleeper,
        jitter: ai.jitter,
        tz: ai.tz.clone(),
    }
}

/// The embedder, if it runs on this Mac. Derived statements never go to a remote embedding provider
/// from here (the second check of 06 §12 does not exist yet — fail closed).
pub(crate) fn local_embedder<'a>(deps: &Deps<'a>) -> Option<&'a dyn Embedder> {
    deps.embedder.filter(|e| !e.is_remote())
}

/// The run rows of one job: the main one, and a `no_ai` one opened when a unit falls back, so no
/// object claims a model that never saw it.
pub(crate) struct Runs<'a> {
    agent: &'a str,
    step: &'a str,
    job_id: &'a str,
    pub(crate) main: String,
    pub(crate) main_totals: RunTotals,
    with_model: bool,
    pub(crate) no_ai: Option<String>,
    no_ai_totals: RunTotals,
    no_ai_version: &'a str,
}

impl<'a> Runs<'a> {
    #[allow(clippy::too_many_arguments, reason = "the columns of a run row")]
    pub(crate) fn open(
        conn: &Connection,
        agent: &'a str,
        step: &'a str,
        job_id: &'a str,
        mode: Option<Mode>,
        ai: Option<&Ai<'_>>,
        versions: (&'a str, &'a str),
        no_ai_version: &'a str,
        scope: Value,
        now: i64,
    ) -> Result<Self> {
        let provider = ai.filter(|_| mode.is_some()).map(|a| a.route.provider);
        let main = derive::start(
            conn,
            &RunSpec {
                step,
                agent,
                mode: mode.unwrap_or(Mode::NoAi),
                provider: provider.map(<dyn crate::llm::Provider>::name),
                model: provider.map(<dyn crate::llm::Provider>::model),
                prompt_version: Some(if mode.is_some() {
                    versions.0
                } else {
                    no_ai_version
                }),
                schema_version: mode.is_some().then_some(versions.1),
                scope,
                job_id: Some(job_id),
            },
            now,
        )?;
        Ok(Self {
            agent,
            step,
            job_id,
            main,
            main_totals: RunTotals::default(),
            with_model: mode.is_some(),
            no_ai: None,
            no_ai_totals: RunTotals::default(),
            no_ai_version,
        })
    }

    /// The run that objects made without a model belong to.
    pub(crate) fn without_model(&mut self, conn: &Connection, now: i64) -> Result<String> {
        if !self.with_model {
            return Ok(self.main.clone());
        }
        if let Some(id) = &self.no_ai {
            return Ok(id.clone());
        }
        let id = derive::start(
            conn,
            &RunSpec {
                step: self.step,
                agent: self.agent,
                mode: Mode::NoAi,
                provider: None,
                model: None,
                prompt_version: Some(self.no_ai_version),
                schema_version: None,
                scope: json!({"fallback_of": self.main}),
                job_id: Some(self.job_id),
            },
            now,
        )?;
        self.no_ai = Some(id.clone());
        Ok(id)
    }

    pub(crate) fn job_id(&self) -> &str {
        self.job_id
    }

    pub(crate) fn count(&mut self, run: &str, inputs: u64, outputs: u64) {
        let t = if run == self.main {
            &mut self.main_totals
        } else {
            &mut self.no_ai_totals
        };
        t.input_count += inputs;
        t.output_count += outputs;
    }

    pub(crate) fn close(&self, conn: &Connection, status: RunStatus, now: i64) -> Result<()> {
        derive::finish(conn, &self.main, &self.main_totals, status, now)?;
        if let Some(id) = &self.no_ai {
            derive::finish(conn, id, &self.no_ai_totals, status, now)?;
        }
        Ok(())
    }
}

/// Park a job until there is budget again.
pub(crate) fn wait_for_budget(conn: &Connection, job_id: &str, why: &str) -> Result<()> {
    conn.execute(
        "UPDATE jobs SET status = 'waiting_budget', error_kind = 'needs_user', error_code = ?2, error = ?3, \
           lease_owner = NULL, lease_until = NULL WHERE id = ?1 AND status = 'running'",
        params![job_id, WAITING_BUDGET, why],
    )?;
    Ok(())
}

/// The conversations a payload names (`conversation` / `conversations`), sorted; `None`: all due.
pub(crate) fn conversations_of(payload: &Value) -> Option<Vec<String>> {
    let mut list: Vec<String> = payload
        .get("conversations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .chain(payload.get("conversation"))
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    if list.is_empty() {
        return None;
    }
    list.sort();
    list.dedup();
    Some(list)
}

const DUE: &str = "FROM conversations c \
    WHERE c.not_mine = 0 AND (?1 IS NULL OR c.id > ?1) AND (c.resting = 1 OR c.ended_at <= ?2) \
      AND EXISTS (SELECT 1 FROM records r WHERE r.conversation_id = c.id AND r.speaker = 'user' \
                    AND r.is_current = 1 AND r.hidden = 0 AND r.ai_excluded = 0) \
      AND coalesce((SELECT s.last_record_num FROM memory_scans s \
                     WHERE s.step = ?3 AND s.conversation_id = c.id), -1) \
          < (SELECT max(r.num) FROM records r WHERE r.conversation_id = c.id)";

/// Conversations a step has to look at: resting, with something the person said, and grown since
/// the step last looked. In the order of their ids, after `after`.
pub(crate) fn due(
    conn: &Connection,
    step: &str,
    after: Option<&str>,
    now: i64,
    limit: usize,
) -> Result<Vec<String>> {
    let mut st = conn.prepare_cached(&format!("SELECT c.id {DUE} ORDER BY c.id LIMIT ?4"))?;
    let rows = st.query_map(params![after, now - REST_MS, step, int(limit)], |r| {
        r.get(0)
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// How many conversations are due.
pub(crate) fn due_count(
    conn: &Connection,
    step: &str,
    after: Option<&str>,
    now: i64,
) -> Result<u64> {
    let n: i64 = conn.query_row(
        &format!("SELECT count(*) {DUE}"),
        params![after, now - REST_MS, step],
        |r| r.get(0),
    )?;
    Ok(u64::try_from(n).unwrap_or(0))
}

/// Note that a step looked at a conversation, up to its newest record.
pub(crate) fn mark_scanned(
    conn: &Connection,
    step: &str,
    conversation_id: &str,
    run_id: &str,
    now: i64,
) -> Result<()> {
    conn.execute(
        "INSERT INTO memory_scans(step, conversation_id, last_record_num, scanned_at, run_id) \
         SELECT ?1, ?2, coalesce(max(num), 0), ?3, ?4 FROM records WHERE conversation_id = ?2 \
         ON CONFLICT(step, conversation_id) DO UPDATE SET last_record_num = excluded.last_record_num, \
           scanned_at = excluded.scanned_at, run_id = excluded.run_id",
        params![step, conversation_id, now, run_id],
    )?;
    Ok(())
}

/// The loop every job of these steps runs: conversations one at a time, a checkpoint after each,
/// a look at the job's status in between. `unit` returns `false` when the budget said no (the job
/// then waits and the conversation is looked at again).
pub(crate) struct Loop<'a> {
    pub(crate) db: &'a crate::db::Db,
    pub(crate) clock: &'a dyn Clock,
    pub(crate) job_id: &'a str,
    pub(crate) step: &'a str,
}

/// How a loop ended.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct LoopEnd {
    /// The job was paused or cancelled meanwhile.
    pub(crate) stopped: bool,
    /// The budget refused a call.
    pub(crate) waiting: bool,
}

impl Loop<'_> {
    pub(crate) fn run(&self, unit: &mut dyn FnMut(&str) -> Result<bool>) -> Result<LoopEnd> {
        let job = crate::jobs::get(&self.db.writer(), self.job_id)?;
        let only = conversations_of(&job.payload);
        let mut after: Option<String> = job
            .checkpoint
            .get("after")
            .and_then(Value::as_str)
            .map(str::to_string);
        let mut done: u64 = job
            .checkpoint
            .get("done")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let total = match &only {
            Some(list) => list.len() as u64,
            None => {
                done + due_count(
                    &self.db.writer(),
                    self.step,
                    after.as_deref(),
                    self.clock.now_ms(),
                )?
            }
        };
        let mut end = LoopEnd::default();
        'rounds: loop {
            let batch: Vec<String> = match &only {
                Some(list) => list
                    .iter()
                    .filter(|c| after.as_ref().is_none_or(|a| *c > a))
                    .take(BATCH)
                    .cloned()
                    .collect(),
                None => due(
                    &self.db.writer(),
                    self.step,
                    after.as_deref(),
                    self.clock.now_ms(),
                    BATCH,
                )?,
            };
            if batch.is_empty() {
                break;
            }
            for conv in batch {
                if crate::jobs::status(&self.db.writer(), self.job_id)? != "running" {
                    end.stopped = true;
                    break 'rounds;
                }
                if !unit(&conv)? {
                    end.waiting = true;
                    break 'rounds;
                }
                done += 1;
                after = Some(conv);
                #[allow(
                    clippy::cast_precision_loss,
                    reason = "a share of counts for a progress bar"
                )]
                let progress = if total == 0 {
                    1.0
                } else {
                    done as f64 / total as f64
                };
                crate::jobs::checkpoint(
                    &self.db.writer(),
                    self.job_id,
                    progress,
                    &json!({"done": done, "total": total, "unit": "conversations"}),
                    &json!({"after": after, "done": done}),
                    self.clock.now_ms(),
                )?;
            }
        }
        Ok(end)
    }
}

/// How close two statements are: by meaning when an embedding provider runs on this Mac, else only
/// "the same words" (1.0) or not (0.0).
pub struct Similarity<'a> {
    embedder: Option<&'a dyn Embedder>,
}

impl std::fmt::Debug for Similarity<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Similarity")
            .field("by_meaning", &self.embedder.is_some())
            .finish()
    }
}

impl<'a> Similarity<'a> {
    /// With an embedding provider on this Mac, or without one.
    #[must_use]
    pub fn new(embedder: Option<&'a dyn Embedder>) -> Self {
        Self { embedder }
    }

    /// Is there a provider that compares by meaning?
    #[must_use]
    pub fn by_meaning(&self) -> bool {
        self.embedder.is_some()
    }

    fn vectors(&self, texts: &[String]) -> Option<Vec<Vec<f32>>> {
        let e = self.embedder?;
        let prefix = e.doc_prefix().unwrap_or_default();
        let mut out = Vec::with_capacity(texts.len());
        for batch in texts.chunks(embed::BATCH) {
            let inputs: Vec<String> = batch.iter().map(|t| format!("{prefix}{t}")).collect();
            match e.embed(&inputs) {
                Ok(vs) if vs.len() == inputs.len() => {
                    for mut v in vs {
                        normalize(&mut v);
                        out.push(v);
                    }
                }
                Ok(_) => return None,
                Err(err) => {
                    tracing::warn!(event = "memory.embed_failed", error = %err);
                    return None;
                }
            }
        }
        Some(out)
    }

    /// Similarity of `text` to each of `others`. When the provider does not deliver, the comparison
    /// falls back to "the same words".
    pub(crate) fn to_each(&self, text: &str, others: &[String]) -> Vec<f32> {
        if others.is_empty() {
            return Vec::new();
        }
        let mut all = Vec::with_capacity(others.len() + 1);
        all.push(text.to_string());
        all.extend(others.iter().cloned());
        if let Some(vs) = self.vectors(&all) {
            return vs[1..].iter().map(|v| cosine(&vs[0], v)).collect();
        }
        let key = super::lexicon::text_key(text);
        others
            .iter()
            .map(|o| {
                if !key.is_empty() && super::lexicon::text_key(o) == key {
                    1.0
                } else {
                    0.0
                }
            })
            .collect()
    }

    /// The closest of `others` at or above `threshold`: its index and similarity.
    pub(crate) fn best(
        &self,
        text: &str,
        others: &[String],
        threshold: f32,
    ) -> Option<(usize, f32)> {
        self.to_each(text, others)
            .into_iter()
            .enumerate()
            .filter(|(_, s)| *s >= threshold)
            .max_by(|a, b| a.1.total_cmp(&b.1))
    }
}

/// One piece of evidence: the place in a record that led to an object.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Evidence {
    /// The record (`rec_…`).
    pub record_id: String,
    /// Character offsets `[quote_start, quote_end)` in `records.text`.
    pub quote_start: usize,
    /// See `quote_start`.
    pub quote_end: usize,
}

impl Evidence {
    /// Read the evidence items of an answer of `llm::call`: only items the quote check passed carry
    /// `record_id`, `quote_start` and `quote_end`.
    pub(crate) fn of(object: &Value) -> Vec<Self> {
        let mut out: Vec<Self> = Vec::new();
        for item in object
            .get("evidence")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let (Some(id), Some(a), Some(b)) = (
                item.get("record_id").and_then(Value::as_str),
                item.get("quote_start").and_then(Value::as_u64),
                item.get("quote_end").and_then(Value::as_u64),
            ) else {
                continue;
            };
            let e = Self {
                record_id: id.to_string(),
                quote_start: usize::try_from(a).unwrap_or(0),
                quote_end: usize::try_from(b).unwrap_or(0),
            };
            if e.quote_end > e.quote_start && !out.contains(&e) {
                out.push(e);
            }
        }
        out
    }
}

/// Keep the evidence whose records still exist.
pub(crate) fn existing(conn: &Connection, evidence: &[Evidence]) -> Result<Vec<Evidence>> {
    let mut st = conn.prepare_cached("SELECT 1 FROM records WHERE id = ?1")?;
    let mut out = Vec::with_capacity(evidence.len());
    for e in evidence {
        if st.exists([&e.record_id])? {
            out.push(e.clone());
        }
    }
    Ok(out)
}

/// Write the evidence of an object (05 §0.2). `weight` is stored with every row. Returns how many
/// rows are new.
pub(crate) fn add_provenance(
    conn: &Connection,
    object_type: &str,
    object_id: &str,
    evidence: &[Evidence],
    weight: f64,
    now: i64,
) -> Result<usize> {
    let mut st = conn.prepare_cached(
        "INSERT OR IGNORE INTO provenance(object_type, object_id, record_id, quote_start, quote_end, weight, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?;
    let mut n = 0;
    for e in evidence {
        n += st.execute(params![
            object_type,
            object_id,
            e.record_id,
            int(e.quote_start),
            int(e.quote_end),
            weight,
            now
        ])?;
    }
    Ok(n)
}

/// Has a person decided anything about an object? `created_by = 'user'` on its row, or any entry in
/// `human_overrides`. No run changes such an object (05 §0.6).
pub(crate) fn human_touched(
    conn: &Connection,
    object_type: &str,
    table: &str,
    id: &str,
) -> Result<bool> {
    let by_user: bool = conn
        .query_row(
            &format!("SELECT created_by = 'user' FROM {table} WHERE id = ?1"),
            [id],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(false);
    Ok(by_user
        || conn
            .prepare_cached(
                "SELECT 1 FROM human_overrides WHERE object_type = ?1 AND object_id = ?2",
            )?
            .exists(params![object_type, id])?)
}

/// Did a person delete an object of this kind that rested on the same words? A deleted object
/// leaves a `human_overrides` row (`field = 'deleted'`) and its evidence rows; a run that finds the
/// same place again does not bring it back.
pub(crate) fn deleted_by_person(
    conn: &Connection,
    object_type: &str,
    evidence: &[Evidence],
) -> Result<bool> {
    let mut st = conn.prepare_cached(
        "SELECT 1 FROM human_overrides h JOIN provenance p \
           ON p.object_type = h.object_type AND p.object_id = h.object_id \
          WHERE h.object_type = ?1 AND h.field = 'deleted' AND p.record_id = ?2 AND p.quote_start = ?3",
    )?;
    for e in evidence {
        if st.exists(params![object_type, e.record_id, int(e.quote_start)])? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Write a link between two objects; one per pair and relation.
#[allow(clippy::too_many_arguments, reason = "the columns of a link")]
pub(crate) fn link(
    conn: &Connection,
    from: (&str, &str),
    to: (&str, &str),
    rel: &str,
    agent: &str,
    run_id: &str,
    now: i64,
) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO links(id, from_type, from_id, to_type, to_id, rel, created_at, created_by, run_id) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![new_id("link"), from.0, from.1, to.0, to.1, rel, now, agent, run_id],
    )?;
    Ok(())
}

/// Put a card into the Inbox; returns its id.
pub(crate) fn inbox(
    conn: &Connection,
    kind: &str,
    object: (&str, &str),
    payload: &Value,
    now: i64,
) -> Result<String> {
    let id = new_id("inb");
    conn.execute(
        "INSERT INTO inbox_items(id, kind, object_type, object_id, payload_json, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![id, kind, object.0, object.1, payload.to_string(), now],
    )?;
    Ok(id)
}

/// Is there an open card of this kind about this object?
pub(crate) fn inbox_open(conn: &Connection, kind: &str, object_id: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached(
            "SELECT 1 FROM inbox_items WHERE kind = ?1 AND object_id = ?2 AND status = 'open'",
        )?
        .exists(params![kind, object_id])?)
}
