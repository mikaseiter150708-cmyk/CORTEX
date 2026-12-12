//! The embed step (04 S11, jobs `embed` and `reembed`) and the embedding generations of 03 §9.3.
//!
//! **What is embedded.** Chunks of current, visible records that no rule keeps away from AI. Speakers
//! `user`, `assistant` and `other` always; `machine` only when the record's kind is `error` or the
//! setting `embed_machine_output` is on — the others are marked `skipped` (and come back to `pending`
//! when the setting or the kind changes later). Every text gets the provider's document prefix and a
//! context head (`"{conversation title} · {speaker} · {project}\n"`, at most 40 tokens) that is sent
//! but never stored.
//!
//! **The remote gate.** A provider that is not on this Mac only gets chunks of records in a space with
//! `ai_access = 'all'`; records without a space count as `local_only`, sealed categories and sealed
//! spaces never go out. On top of that every text has to pass the second check step of 06 §12, handed
//! in as a function — without one nothing is sent at all (`no_outbound_check`).
//!
//! **Generations.** Vectors live under an `embedding_sets` row. The first set is active at once. A
//! provider with another model opens a new set in state `building`; it is filled while search keeps
//! using the old one, and when no chunk is left the two change places in one transaction (old
//! `retired`, new `active`). Vectors of retired sets are deleted seven days after the change.

use super::{
    normalize, quantize, to_le_bytes, Embedder, OllamaEmbedder, ProviderError, BATCH, DIMS,
    NO_OUTBOUND_CHECK, NO_PROVIDER,
};
use crate::clock::Clock;
use crate::db::{get_setting, Db};
use crate::error::{Error, Result};
use crate::ingest::chunk::{Tokens, MAX, MIN_EMBED};
use crate::jobs;
use rusqlite::{named_params, params, Connection, OptionalExtension};
use serde_json::{json, Value};

/// Upper bound of the context head in tokens (04 S11).
pub const HEAD_MAX: usize = 40;
/// A chunk may grow to 1.15 × 800 tokens in the tokenizer of a new model before its record has to be
/// chunked again (04 §5).
pub const RECHUNK_LIMIT: usize = MAX * 115 / 100;
/// Vectors of a retired set are kept this long after the change of model (03 §9.3).
pub const RETIRED_KEEP_MS: i64 = 7 * 86_400_000;
/// Setting that names the embedding provider: `{"kind": "ollama", "model": "nomic-embed-text",
/// "url": "http://127.0.0.1:11434", "dim": 768}` (`url` and, for known models, `dim` are optional).
/// Absent, `null` or `{"kind": "none"}`: no provider.
pub const PROVIDER_SETTING: &str = "embedding_provider";

/// One embedding generation (`embedding_sets`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EmbeddingSet {
    /// Generation number.
    pub id: i64,
    /// Provider name.
    pub provider: String,
    /// Model name.
    pub model: String,
    /// Values per vector.
    pub dim: usize,
    /// Prefix of stored texts.
    pub doc_prefix: Option<String>,
    /// Prefix of queries.
    pub query_prefix: Option<String>,
    /// `building`, `active` or `retired`.
    pub status: String,
    /// Vectors stored in this set.
    pub chunk_count: i64,
}

impl EmbeddingSet {
    /// Was this set made by this provider and model?
    #[must_use]
    pub fn matches(&self, embedder: &dyn Embedder) -> bool {
        self.provider == embedder.provider()
            && self.model == embedder.model()
            && self.dim == embedder.dim()
    }
}

const SET_COLS: &str = "id, provider, model, dim, doc_prefix, query_prefix, status, chunk_count";

fn set_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<EmbeddingSet> {
    Ok(EmbeddingSet {
        id: r.get(0)?,
        provider: r.get(1)?,
        model: r.get(2)?,
        dim: usize::try_from(r.get::<_, i64>(3)?).unwrap_or(0),
        doc_prefix: r.get(4)?,
        query_prefix: r.get(5)?,
        status: r.get(6)?,
        chunk_count: r.get(7)?,
    })
}

/// The set search uses, if any.
pub fn active_set(conn: &Connection) -> Result<Option<EmbeddingSet>> {
    Ok(conn
        .query_row(
            &format!("SELECT {SET_COLS} FROM embedding_sets WHERE status = 'active'"),
            [],
            set_row,
        )
        .optional()?)
}

/// All sets, oldest first.
pub fn sets(conn: &Connection) -> Result<Vec<EmbeddingSet>> {
    let mut st = conn.prepare(&format!(
        "SELECT {SET_COLS} FROM embedding_sets ORDER BY id"
    ))?;
    let rows = st.query_map([], set_row)?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// The set this provider writes into; created when there is none. Without an active set the new one is
/// active at once; next to an active set of another model it starts as `building`. A half-built set of
/// yet another model is given up (`retired`).
pub fn target_set(conn: &Connection, embedder: &dyn Embedder, now: i64) -> Result<EmbeddingSet> {
    if !DIMS.contains(&embedder.dim()) {
        return Err(Error::Invalid(format!(
            "embedding dimension {} is not supported",
            embedder.dim()
        )));
    }
    let dim = i64::try_from(embedder.dim()).unwrap_or(0);
    let tx = conn.unchecked_transaction()?;
    let found = tx
        .query_row(
            &format!(
                "SELECT {SET_COLS} FROM embedding_sets WHERE provider = ?1 AND model = ?2 AND dim = ?3 \
                   AND status IN ('building', 'active') ORDER BY id DESC LIMIT 1"
            ),
            params![embedder.provider(), embedder.model(), dim],
            set_row,
        )
        .optional()?;
    let active: Option<i64> = tx
        .query_row(
            "SELECT id FROM embedding_sets WHERE status = 'active'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let stale: Vec<i64> = {
        let mut st =
            tx.prepare("SELECT id FROM embedding_sets WHERE status = 'building' AND id IS NOT ?1")?;
        let rows = st.query_map([found.as_ref().map(|s| s.id)], |r| r.get(0))?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    for id in stale {
        if let Some(active) = active {
            // chunks that still have their vector in the active set belong to it again
            tx.execute(
                "UPDATE chunks SET embedded_set = ?1 WHERE embedded_set = ?2 AND EXISTS \
                   (SELECT 1 FROM chunk_vectors v WHERE v.set_id = ?1 AND v.chunk_num = chunks.num)",
                params![active, id],
            )?;
        }
        tx.execute(
            "UPDATE embedding_sets SET status = 'retired' WHERE id = ?1",
            [id],
        )?;
    }
    let set = if let Some(set) = found {
        set
    } else {
        let id: i64 = tx.query_row(
            "SELECT coalesce(max(id), 0) + 1 FROM embedding_sets",
            [],
            |r| r.get(0),
        )?;
        let status = if active.is_some() {
            "building"
        } else {
            "active"
        };
        tx.execute(
            "INSERT INTO embedding_sets(id, provider, model, dim, doc_prefix, query_prefix, vec_table, status, \
               created_at, activated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                id,
                embedder.provider(),
                embedder.model(),
                dim,
                embedder.doc_prefix(),
                embedder.query_prefix(),
                format!("vec_chunks_g{id}"),
                status,
                now,
                active.is_none().then_some(now),
            ],
        )?;
        tx.query_row(
            &format!("SELECT {SET_COLS} FROM embedding_sets WHERE id = ?1"),
            [id],
            set_row,
        )?
    };
    tx.commit()?;
    Ok(set)
}

/// Make a `building` set the active one: the old set retires, in one transaction.
fn switch(conn: &Connection, set_id: i64, now: i64) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "UPDATE embedding_sets SET status = 'retired' WHERE status = 'active'",
        [],
    )?;
    let n = tx.execute(
        "UPDATE embedding_sets SET status = 'active', activated_at = ?2 WHERE id = ?1 AND status = 'building'",
        params![set_id, now],
    )?;
    if n != 1 {
        return Err(Error::Invalid(format!(
            "embedding set {set_id} is not building"
        )));
    }
    tx.commit()?;
    Ok(())
}

/// Delete the vectors of retired sets once the active set has been active for seven days (03 §9.3).
/// Returns how many vectors were deleted.
pub fn purge_retired(conn: &Connection, now: i64) -> Result<u64> {
    let tx = conn.unchecked_transaction()?;
    let n = tx.execute(
        "DELETE FROM chunk_vectors WHERE set_id IN (SELECT id FROM embedding_sets WHERE status = 'retired') \
           AND (SELECT activated_at FROM embedding_sets WHERE status = 'active') <= ?1",
        [now - RETIRED_KEEP_MS],
    )?;
    if n > 0 {
        tx.execute(
            "UPDATE embedding_sets SET chunk_count = \
               (SELECT count(*) FROM chunk_vectors v WHERE v.set_id = embedding_sets.id) WHERE status = 'retired'",
            [],
        )?;
    }
    tx.commit()?;
    Ok(u64::try_from(n).unwrap_or(0))
}

fn cut_last_word(s: &mut Option<String>) -> bool {
    let Some(text) = s.as_mut() else { return false };
    if let Some(at) = text.rfind(' ') {
        text.truncate(at);
    } else {
        // one long word: drop its last quarter
        let keep = text.chars().count() * 3 / 4;
        *text = text.chars().take(keep).collect();
    }
    if text.is_empty() {
        *s = None;
    }
    true
}

/// The context head of 04 S11: `"{conversation title} · {speaker} · {project}\n"`, parts that are
/// missing left out, at most [`HEAD_MAX`] tokens — a long title is shortened first, then the project.
/// Empty when nothing is known.
#[must_use]
pub fn context_head(
    title: Option<&str>,
    speaker: Option<&str>,
    project: Option<&str>,
    tok: &dyn Tokens,
) -> String {
    let clean = |s: Option<&str>, max: usize| {
        s.map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
            .map(|s| s.chars().take(max).collect::<String>())
            .filter(|s| !s.is_empty())
    };
    let mut title = clean(title, 240);
    let speaker = clean(speaker, 40);
    let mut project = clean(project, 120);
    loop {
        let parts: Vec<&str> = [title.as_deref(), speaker.as_deref(), project.as_deref()]
            .into_iter()
            .flatten()
            .collect();
        if parts.is_empty() {
            return String::new();
        }
        let head = format!("{}\n", parts.join(" · "));
        if tok.count(&head) <= HEAD_MAX {
            return head;
        }
        if !cut_last_word(&mut title) && !cut_last_word(&mut project) {
            // only the speaker is left and it is still too long: no head
            return String::new();
        }
    }
}

/// Counters of one run of the step.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct EmbedStats {
    /// The set written into.
    pub set_id: Option<i64>,
    /// Eligible chunks without a vector in that set when the run began.
    pub todo: u64,
    /// Provider calls made.
    pub batches: u64,
    /// Vectors stored.
    pub embedded: u64,
    /// Machine chunks marked `skipped` by the speaker rule.
    pub skipped_machine: u64,
    /// Skipped machine chunks set back to `pending` (setting switched on, or the record is an error).
    pub requeued: u64,
    /// Chunks whose vector could not be used (no direction, not finite); marked `failed`.
    pub failed: u64,
    /// Chunks a remote provider may not see: their record is not in a space with `ai_access = 'all'`.
    /// They stay as they are.
    pub held_local: u64,
    /// Chunks the outbound check refused in this run. They stay as they are.
    pub held_outbound: u64,
    /// Eligible chunks still without a vector in the set after the run.
    pub remaining: u64,
    /// The run looked at every chunk (it did not stop early).
    pub exhausted: bool,
    /// The run was stopped from outside between two batches (pause, cancel).
    pub stopped: bool,
    /// A `building` set became the active one in this run.
    pub switched: bool,
    /// Why nothing can be done: `no_embedding_provider` or `no_outbound_check`.
    pub blocked: Option<String>,
    /// The provider failed; the chunks of that batch are untouched.
    pub provider_error: Option<ProviderError>,
}

/// The second check step of 06 §12 for a text that would leave this Mac: `false` keeps it here.
pub type OutboundCheck<'a> = &'a dyn Fn(&str) -> bool;
/// Called between two batches with the counters so far; `false` stops the run.
pub type Between<'a> = &'a dyn Fn(&EmbedStats) -> Result<bool>;

/// What one run of the step works with.
pub struct EmbedRun<'a> {
    /// The provider; `None` when none is set up.
    pub embedder: Option<&'a dyn Embedder>,
    /// Counts tokens for the context head.
    pub tokens: &'a dyn Tokens,
    /// The second check step of 06 §12 for text that leaves this Mac: `false` keeps a text here.
    /// A remote provider without it gets nothing.
    pub outbound: Option<OutboundCheck<'a>>,
    /// Stop after this many batches (the next run continues).
    pub max_batches: usize,
    /// Called after every batch with the counters so far; `false` stops the run.
    pub between: Option<Between<'a>>,
}

impl<'a> EmbedRun<'a> {
    /// A run to the end with this provider.
    #[must_use]
    pub fn new(embedder: Option<&'a dyn Embedder>, tokens: &'a dyn Tokens) -> Self {
        Self {
            embedder,
            tokens,
            outbound: None,
            max_batches: usize::MAX,
            between: None,
        }
    }
}

const FROM: &str = "FROM chunks c \
    LEFT JOIN records r ON r.id = c.record_id \
    LEFT JOIN conversations cv ON cv.id = r.conversation_id \
    LEFT JOIN projects p ON p.id = coalesce(r.project_id, cv.project_id) \
    LEFT JOIN spaces s ON s.id = CASE WHEN c.record_id IS NULL THEN c.space_id ELSE r.space_id END";
/// May this chunk be embedded at all (visibility, exclusion, speaker rule)?
const ELIGIBLE: &str =
    "(c.record_id IS NULL OR (r.is_current = 1 AND r.hidden = 0 AND r.ai_excluded = 0 \
    AND (r.speaker <> 'machine' OR r.kind IS 'error' OR :machine = 1)))";
/// May this chunk go to a provider that is not on this Mac?
const REMOTE_OK: &str = "(s.ai_access = 'all' AND s.sealed = 0 \
    AND (c.record_id IS NULL OR r.sealed_category IS NULL) AND coalesce(cv.not_mine, 0) = 0)";

/// Which chunks a run works on.
struct Selection {
    set_id: i64,
    machine: bool,
    remote: bool,
    /// More than one set exists: chunks done in another set count as work too.
    reembed: bool,
}

impl Selection {
    fn work(&self) -> &'static str {
        if self.reembed {
            "(c.embed_status = 'pending' OR (c.embed_status = 'done' AND c.embedded_set IS NOT :set))"
        } else {
            // the common case stays on the partial index of pending chunks
            "c.embed_status = 'pending' AND :set IS NOT NULL"
        }
    }

    fn count(&self, conn: &Connection, held: bool) -> Result<u64> {
        let gate = if held {
            format!(":remote = 1 AND NOT coalesce({REMOTE_OK}, 0)")
        } else {
            format!("(:remote = 0 OR {REMOTE_OK})")
        };
        let n: i64 = conn.query_row(
            &format!(
                "SELECT count(*) {FROM} WHERE {} AND {ELIGIBLE} AND {gate}",
                self.work()
            ),
            named_params! {":set": self.set_id, ":machine": self.machine, ":remote": self.remote},
            |r| r.get(0),
        )?;
        Ok(u64::try_from(n).unwrap_or(0))
    }

    /// The next chunks after `after`, each with its head and text.
    fn batch(&self, conn: &Connection, after: i64, tok: &dyn Tokens) -> Result<Vec<(i64, String)>> {
        let mut st = conn.prepare_cached(&format!(
            "SELECT c.num, \
                    CASE WHEN c.record_id IS NULL THEN c.text \
                         ELSE substr(r.text, c.start_char + 1, c.end_char - c.start_char) END, \
                    cv.title, r.speaker, p.name \
               {FROM} WHERE c.num > :after AND {} AND {ELIGIBLE} AND (:remote = 0 OR {REMOTE_OK}) \
              ORDER BY c.num LIMIT :limit",
            self.work()
        ))?;
        let rows = st.query_map(
            named_params! {":set": self.set_id, ":machine": self.machine, ":remote": self.remote,
            ":after": after, ":limit": i64::try_from(BATCH).unwrap_or(64)},
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<String>>(4)?,
                ))
            },
        )?;
        let mut out = Vec::new();
        for row in rows {
            let (num, text, title, speaker, project) = row?;
            let head = context_head(
                title.as_deref(),
                speaker.as_deref(),
                project.as_deref(),
                tok,
            );
            out.push((num, format!("{head}{text}")));
        }
        Ok(out)
    }
}

/// The speaker rule of 04 S11 on chunk states: machine output that is not embedded becomes `skipped`,
/// and skipped machine chunks that are wanted now (setting on, or the record turned out to be an
/// error) come back to `pending`. Returns (skipped, requeued).
fn apply_speaker_rule(conn: &Connection, machine: bool) -> Result<(u64, u64)> {
    let min = i64::try_from(MIN_EMBED).unwrap_or(4);
    let requeued = conn.execute(
        "UPDATE chunks SET embed_status = 'pending' \
          WHERE embed_status = 'skipped' AND token_count >= ?2 AND EXISTS \
            (SELECT 1 FROM records r WHERE r.id = chunks.record_id AND r.speaker = 'machine' \
               AND (?1 = 1 OR r.kind IS 'error'))",
        params![machine, min],
    )?;
    let skipped = conn.execute(
        "UPDATE chunks SET embed_status = 'skipped' \
          WHERE embed_status = 'pending' AND EXISTS \
            (SELECT 1 FROM records r WHERE r.id = chunks.record_id AND r.speaker = 'machine' \
               AND NOT (?1 = 1 OR r.kind IS 'error'))",
        params![machine],
    )?;
    Ok((
        u64::try_from(skipped).unwrap_or(0),
        u64::try_from(requeued).unwrap_or(0),
    ))
}

/// Store the vectors of one batch in one transaction. Returns (stored, failed).
fn store(
    conn: &Connection,
    set_id: i64,
    nums: &[i64],
    vectors: Vec<Vec<f32>>,
    keep_f32: bool,
) -> Result<(u64, u64)> {
    let (mut stored, mut failed) = (0, 0);
    let tx = conn.unchecked_transaction()?;
    {
        let mut insert = tx.prepare_cached(
            "INSERT INTO chunk_vectors(set_id, chunk_num, v_i8, scale, v_f32) \
             SELECT ?1, ?2, ?3, ?4, ?5 WHERE EXISTS (SELECT 1 FROM chunks WHERE num = ?2) \
             ON CONFLICT(set_id, chunk_num) DO UPDATE SET \
               v_i8 = excluded.v_i8, scale = excluded.scale, v_f32 = excluded.v_f32",
        )?;
        let mut done = tx.prepare_cached(
            "UPDATE chunks SET embed_status = 'done', embedded_set = ?1 WHERE num = ?2",
        )?;
        let mut fail =
            tx.prepare_cached("UPDATE chunks SET embed_status = 'failed' WHERE num = ?1")?;
        for (num, mut v) in nums.iter().zip(vectors) {
            if !normalize(&mut v) {
                failed += u64::try_from(fail.execute([num])?).unwrap_or(0);
                continue;
            }
            let (q, scale) = quantize(&v);
            let n = insert.execute(params![
                set_id,
                num,
                q,
                f64::from(scale),
                keep_f32.then(|| to_le_bytes(&v)),
            ])?;
            if n > 0 {
                done.execute(params![set_id, num])?;
                stored += 1;
            }
        }
    }
    tx.execute(
        "UPDATE embedding_sets SET chunk_count = (SELECT count(*) FROM chunk_vectors WHERE set_id = ?1) \
          WHERE id = ?1",
        [set_id],
    )?;
    tx.commit()?;
    Ok((stored, failed))
}

/// The start of a run: speaker rule, target set, what to work on and how to store.
fn begin(
    db: &Db,
    clock: &dyn Clock,
    embedder: &dyn Embedder,
    stats: &mut EmbedStats,
) -> Result<(EmbeddingSet, Selection, bool)> {
    let w = db.writer();
    let machine = get_setting(&w, "embed_machine_output")?
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let (skipped, requeued) = apply_speaker_rule(&w, machine)?;
    stats.skipped_machine = skipped;
    stats.requeued = requeued;
    let set = target_set(&w, embedder, clock.now_ms())?;
    let sets: i64 = w.query_row("SELECT count(*) FROM embedding_sets", [], |r| r.get(0))?;
    let keep_f32 = get_setting(&w, "embedding_storage")?
        .and_then(|v| v.as_str().map(|s| s != "int8"))
        .unwrap_or(true);
    let sel = Selection {
        set_id: set.id,
        machine,
        remote: embedder.is_remote(),
        reembed: sets > 1,
    };
    stats.set_id = Some(set.id);
    stats.todo = sel.count(&w, false)?;
    stats.held_local = sel.count(&w, true)?;
    Ok((set, sel, keep_f32))
}

/// Run the embed step: every eligible chunk without a vector in the provider's set gets one, in
/// batches of 64. The database is only locked to read a batch and to store it, never during the
/// provider call. Safe to stop anywhere and to call again.
///
/// Without a provider nothing changes and the result says `blocked = "no_embedding_provider"`; chunks
/// stay `pending` and search works on full text alone.
pub fn embed_pending(db: &Db, clock: &dyn Clock, run: &EmbedRun<'_>) -> Result<EmbedStats> {
    let mut stats = EmbedStats::default();
    let Some(embedder) = run.embedder else {
        let w = db.writer();
        let n: i64 = w.query_row(
            "SELECT count(*) FROM chunks WHERE embed_status = 'pending'",
            [],
            |r| r.get(0),
        )?;
        stats.remaining = u64::try_from(n).unwrap_or(0);
        stats.todo = stats.remaining;
        stats.blocked = Some(NO_PROVIDER.into());
        return Ok(stats);
    };
    let remote = embedder.is_remote();
    let (set, sel, keep_f32) = begin(db, clock, embedder, &mut stats)?;
    if remote && run.outbound.is_none() {
        // fail closed: nothing leaves this Mac without the second check step
        stats.remaining = stats.todo;
        stats.blocked = Some(NO_OUTBOUND_CHECK.into());
        return Ok(stats);
    }
    let prefix = embedder.doc_prefix().unwrap_or_default();
    let mut cursor = 0;
    let mut rounds = 0;
    while rounds < run.max_batches {
        rounds += 1;
        let batch = {
            let w = db.writer();
            sel.batch(&w, cursor, run.tokens)?
        };
        let Some(last) = batch.last().map(|b| b.0) else {
            stats.exhausted = true;
            break;
        };
        let mut nums = Vec::with_capacity(batch.len());
        let mut inputs = Vec::with_capacity(batch.len());
        for (num, text) in batch {
            let input = format!("{prefix}{text}");
            if remote && !run.outbound.is_some_and(|check| check(&input)) {
                stats.held_outbound += 1;
                continue;
            }
            nums.push(num);
            inputs.push(input);
        }
        if !inputs.is_empty() {
            let vectors = match embedder.embed(&inputs) {
                Ok(v) => v,
                Err(e) => {
                    stats.provider_error = Some(e);
                    break;
                }
            };
            if vectors.len() != inputs.len() || vectors.iter().any(|v| v.len() != set.dim) {
                stats.provider_error = Some(ProviderError::permanent(format!(
                    "the provider did not return {} vectors of {} values",
                    inputs.len(),
                    set.dim
                )));
                break;
            }
            let w = db.writer();
            let (stored, failed) = store(&w, set.id, &nums, vectors, keep_f32)?;
            stats.batches += 1;
            stats.embedded += stored;
            stats.failed += failed;
        }
        cursor = last;
        if let Some(between) = run.between {
            if !between(&stats)? {
                stats.stopped = true;
                break;
            }
        }
    }
    let w = db.writer();
    stats.remaining = sel.count(&w, false)?;
    stats.held_local = sel.count(&w, true)?;
    // complete: the run saw every chunk and only texts the outbound check keeps here are left
    if set.status == "building"
        && stats.exhausted
        && stats.provider_error.is_none()
        && stats.remaining == stats.held_outbound
    {
        switch(&w, set.id, clock.now_ms())?;
        stats.switched = true;
    }
    Ok(stats)
}

/// From this many stored vectors on the int8 form alone is suggested (04 S11, §17.4).
pub const INT8_SUGGEST_AT: u64 = 300_000;

/// How the vectors are stored, for Settings and the hint of 04 §17.4.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct StorageAdvice {
    /// Vectors stored over all sets.
    pub vectors: u64,
    /// Of these, how many keep the f32 form.
    pub with_f32: u64,
    /// The setting `embedding_storage` is `int8`.
    pub int8_only: bool,
    /// Suggest `int8`: [`INT8_SUGGEST_AT`] vectors or more and the setting is still `f32`.
    pub suggest_int8: bool,
}

/// Count the stored vectors and say whether the int8 form alone should be suggested.
pub fn storage_advice(conn: &Connection) -> Result<StorageAdvice> {
    let (vectors, with_f32): (i64, i64) = conn.query_row(
        "SELECT count(*), count(v_f32) FROM chunk_vectors",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let int8_only =
        get_setting(conn, "embedding_storage")?.is_some_and(|v| v.as_str() == Some("int8"));
    let vectors = u64::try_from(vectors).unwrap_or(0);
    Ok(StorageAdvice {
        vectors,
        with_f32: u64::try_from(with_f32).unwrap_or(0),
        int8_only,
        suggest_int8: !int8_only && vectors >= INT8_SUGGEST_AT,
    })
}

/// Drop the f32 form of every stored vector (after `embedding_storage` was set to `int8`); search
/// goes on with the int8 form. Returns how many vectors were made smaller. The way back is a new
/// embedding run.
pub fn compact_to_int8(conn: &Connection) -> Result<u64> {
    let n = conn.execute(
        "UPDATE chunk_vectors SET v_f32 = NULL WHERE v_f32 IS NOT NULL",
        [],
    )?;
    Ok(u64::try_from(n).unwrap_or(0))
}

/// Which records a new tokenizer forces to be chunked again (04 §5 "Neu-Chunking").
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct RechunkReport {
    /// Chunks looked at.
    pub chunks: u64,
    /// Chunks above 1.15 × 800 tokens in the new tokenizer.
    pub chunks_over: u64,
    /// Records with at least one such chunk: the work of the job `rechunk`.
    pub records: Vec<String>,
}

impl RechunkReport {
    /// Number of records to chunk again; 0 means the chunks stay as they are.
    #[must_use]
    pub fn affected(&self) -> usize {
        self.records.len()
    }
}

/// Count the tokens of every record chunk with the tokenizer of a new embedding model. Chunks stay as
/// they are while all of them are within [`RECHUNK_LIMIT`]; the records of the others are returned.
/// Nothing is changed — chunking them again is the job `rechunk`.
pub fn rechunk_report(conn: &Connection, new_tok: &dyn Tokens) -> Result<RechunkReport> {
    let mut report = RechunkReport::default();
    let mut st = conn.prepare(
        "SELECT c.record_id, substr(r.text, c.start_char + 1, c.end_char - c.start_char) \
           FROM chunks c JOIN records r ON r.id = c.record_id \
          WHERE r.is_current = 1 AND r.hidden = 0 ORDER BY c.num",
    )?;
    let mut rows = st.query([])?;
    let mut seen = std::collections::HashSet::new();
    while let Some(row) = rows.next()? {
        let record: String = row.get(0)?;
        let text: String = row.get(1)?;
        report.chunks += 1;
        // a tokenizer never gives more tokens than the text has bytes (plus its two frame tokens)
        if text.len() + 2 <= RECHUNK_LIMIT || new_tok.count(&text) <= RECHUNK_LIMIT {
            continue;
        }
        report.chunks_over += 1;
        if seen.insert(record.clone()) {
            report.records.push(record);
        }
    }
    Ok(report)
}

/// The provider named in the settings ([`PROVIDER_SETTING`]); `None` when none is set up or the kind
/// is not one this build knows. Only builds the provider — nothing is called.
pub fn provider_from_settings(conn: &Connection) -> Result<Option<Box<dyn Embedder>>> {
    let Some(cfg) = get_setting(conn, PROVIDER_SETTING)? else {
        return Ok(None);
    };
    match cfg.get("kind").and_then(Value::as_str) {
        Some("ollama") => {
            let model = cfg.get("model").and_then(Value::as_str).unwrap_or_default();
            let url = cfg
                .get("url")
                .and_then(Value::as_str)
                .unwrap_or(OllamaEmbedder::DEFAULT_URL);
            let dim = cfg
                .get("dim")
                .and_then(Value::as_u64)
                .and_then(|d| usize::try_from(d).ok());
            Ok(Some(Box::new(OllamaEmbedder::new(url, model, dim)?)))
        }
        Some("none") | None => Ok(None),
        Some(other) => {
            tracing::warn!(event = "embed.provider_unknown", kind = %other);
            Ok(None)
        }
    }
}

/// Run a claimed job `embed` or `reembed` to its end: progress and lease after every batch, a stop
/// when the job is paused or cancelled meanwhile, then `done` — or `blocked` with the reason
/// (`no_embedding_provider`, `no_outbound_check`, a provider that needs a change of set-up), or
/// `retry_wait` when the provider did not answer. Returns the counters.
pub fn run_job(
    db: &Db,
    clock: &dyn Clock,
    job_id: &str,
    embedder: Option<&dyn Embedder>,
    tokens: &dyn Tokens,
) -> Result<Value> {
    let between = |st: &EmbedStats| -> Result<bool> {
        let w = db.writer();
        if jobs::status(&w, job_id)? != "running" {
            return Ok(false);
        }
        let seen = st.embedded + st.failed + st.held_outbound;
        #[allow(
            clippy::cast_precision_loss,
            reason = "a share of chunk counts for a progress bar"
        )]
        let progress = if st.todo == 0 {
            1.0
        } else {
            seen as f64 / st.todo as f64
        };
        jobs::checkpoint(
            &w,
            job_id,
            progress,
            &json!({"done": seen, "total": st.todo, "unit": "chunks"}),
            &json!({}),
            clock.now_ms(),
        )?;
        Ok(true)
    };
    let mut run = EmbedRun::new(embedder, tokens);
    run.between = Some(&between);
    let stats = embed_pending(db, clock, &run)?;
    let detail = serde_json::to_value(&stats)?;
    let w = db.writer();
    let now = clock.now_ms();
    if let Some(reason) = &stats.blocked {
        let text = if reason == NO_PROVIDER {
            "No embedding provider is set up. Search by meaning is off."
        } else {
            "Nothing was sent: the outbound check for remote embeddings is not available."
        };
        jobs::fail(
            &w,
            job_id,
            jobs::ErrorKind::NeedsUser,
            reason,
            text,
            None,
            now,
        )?;
    } else if let Some(e) = &stats.provider_error {
        let kind = if e.transient {
            jobs::ErrorKind::Transient
        } else {
            jobs::ErrorKind::NeedsUser
        };
        jobs::fail(&w, job_id, kind, "E_EMBED_PROVIDER", &e.message, None, now)?;
    } else if !stats.stopped {
        purge_retired(&w, now)?;
        jobs::done(&w, job_id, &detail, now)?;
    }
    Ok(detail)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One token per word.
    struct Words;
    impl Tokens for Words {
        fn count(&self, text: &str) -> usize {
            text.split_whitespace().count()
        }
    }

    #[test]
    fn the_head_names_title_speaker_and_project() {
        assert_eq!(
            context_head(
                Some("Fix the build script"),
                Some("user"),
                Some("atlas"),
                &Words
            ),
            "Fix the build script · user · atlas\n"
        );
        assert_eq!(
            context_head(None, Some("assistant"), None, &Words),
            "assistant\n"
        );
        assert_eq!(
            context_head(Some("  Two\nlines  "), Some("user"), Some(""), &Words),
            "Two lines · user\n"
        );
        assert_eq!(context_head(None, None, None, &Words), "");
    }

    #[test]
    fn a_long_title_is_cut_until_the_head_has_at_most_40_tokens() {
        let title = "word ".repeat(200);
        let head = context_head(Some(&title), Some("user"), Some("atlas"), &Words);
        assert_eq!(Words.count(&head), HEAD_MAX);
        assert!(head.ends_with(" · user · atlas\n"), "{head}");
        // a long project gives way after the title is gone
        let project = "p ".repeat(200);
        let head = context_head(Some("t"), Some("user"), Some(&project), &Words);
        assert!(Words.count(&head) <= HEAD_MAX);
        assert!(head.contains("user"));
        // with the real tokenizer a single endless word still ends within the bound
        let tok = crate::ingest::chunk::Cl100k::new().unwrap();
        let head = context_head(Some(&"x1y2".repeat(60)), Some("other"), None, &tok);
        assert!(tok.count(&head) <= HEAD_MAX, "{}", tok.count(&head));
        assert!(head.ends_with("other\n"));
    }

    #[test]
    fn the_rechunk_limit_is_920_tokens() {
        assert_eq!(RECHUNK_LIMIT, 920);
    }
}
