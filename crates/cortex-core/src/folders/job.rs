//! J11 `assign_folders` (05 §17.2, §17.3): the running assignment of conversations that have no
//! folder yet, then the clustering of what is left over.
//!
//! One vector per conversation: the importance-weighted mean of the stored chunk vectors of what the
//! person wrote (all records when they wrote nothing), at unit length. While no embedding exists the
//! same pipeline runs on a stand-in the record itself provides ([`Basis::Lexical`]): the hashed words
//! of the person's messages plus the conversation's project — conversations of one project land in
//! one folder, the others group by vocabulary. Nothing in a run is random: the same record gives the
//! same folders.
//!
//! The job works through the unfiled conversations in batches with a checkpoint after each and looks
//! at its status in between (pause, cancel). The clustering afterwards is one piece of arithmetic
//! without the writer and one transaction that stores its result.

use super::cluster::{self, cohesion, dot, match_folders, MIN_CLUSTER_SIZE};
use super::names::{self, ClusterInfo, Naming};
use super::{AGENT, INBOX_MERGE, INBOX_NAME, STEP};
use crate::clock::Clock;
use crate::db::Db;
use crate::derive::{self, RunSpec, RunStatus, RunTotals};
use crate::embed::{dequantize, from_le_bytes, normalize};
use crate::inbox::{self, Dedupe, NewItem};
use crate::ingest::chunk::Tokens;
use crate::jobs;
use crate::lessons::Ai;
use crate::llm::mode::MemorySettings;
use crate::llm::{AiAccess, Llm, Mode};
use crate::Result;
use rusqlite::{params, Connection, OptionalExtension as _};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Conversations read per round.
pub const BATCH: usize = 50;
/// A conversation rests when its last message is this old (05 §1.2).
pub const REST_MS: i64 = 10 * 60_000;
/// Only conversations with at least this many records are clustered (§17.2).
pub const MIN_RECORDS: i64 = 3;
/// Most conversations one clustering looks at (the newest). §17.2 asks for a UMAP reduction from
/// 5,000 on, which is not built; older conversations are filed by the running assignment.
pub const MAX_CLUSTER_ITEMS: usize = 5_000;
/// Dimension of the keyword vectors of the No-AI fallback.
pub const LEXICAL_DIM: usize = 512;
/// Centroid cosine from which two folders are suggested as one (§17.4).
pub const MERGE_SUGGEST_COSINE: f64 = 0.85;
/// Error code of a job that waits for budget.
pub const WAITING_BUDGET: &str = "E_BUDGET";
/// Records of a conversation read for its words, and characters of each.
const TEXT_RECORDS: i64 = 40;
const TEXT_CHARS: i64 = 2_000;

const READABLE: &str = "r.is_current = 1 AND r.hidden = 0 AND r.ai_excluded = 0";

/// The cosines that decide (§17.2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thresholds {
    /// A conversation joins the nearest folder from this cosine on.
    pub assign: f64,
    /// … when the second nearest folder is at least this much further away.
    pub margin: f64,
    /// A cluster below this cohesion is not proposed.
    pub cohesion: f64,
}

/// The values of §17.2 for embeddings.
pub const EMBEDDED: Thresholds = Thresholds {
    assign: 0.62,
    margin: 0.04,
    cohesion: 0.45,
};
/// The values for keyword vectors, which lie further apart than embeddings of the same subject.
pub const LEXICAL: Thresholds = Thresholds {
    assign: 0.45,
    margin: 0.04,
    cohesion: 0.30,
};

/// What the vectors of a run are made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Basis {
    /// The stored chunk vectors of this embedding generation.
    Set(i64),
    /// No vectors exist: hashed words and the project of a conversation.
    Lexical,
}

impl Basis {
    /// Key in `folder_centroids.basis`.
    #[must_use]
    pub fn key(self) -> String {
        match self {
            Basis::Set(id) => format!("set:{id}"),
            Basis::Lexical => "lexical.v1".to_string(),
        }
    }

    /// The thresholds that fit this kind of vector.
    #[must_use]
    pub fn thresholds(self) -> Thresholds {
        match self {
            Basis::Set(_) => EMBEDDED,
            Basis::Lexical => LEXICAL,
        }
    }

    /// The basis of a run: the active embedding generation when it holds vectors, else the fallback.
    pub fn choose(conn: &Connection) -> Result<Self> {
        let set: Option<i64> = conn
            .query_row(
                "SELECT s.id FROM embedding_sets s WHERE s.status = 'active' \
                    AND EXISTS (SELECT 1 FROM chunk_vectors v WHERE v.set_id = s.id)",
                [],
                |r| r.get(0),
            )
            .optional()?;
        Ok(set.map_or(Basis::Lexical, Basis::Set))
    }

    fn created_by(self) -> &'static str {
        match self {
            Basis::Set(_) => "ai",
            Basis::Lexical => "rules",
        }
    }
}

/// What the job gets from outside.
#[derive(Clone, Copy)]
pub struct Deps<'a> {
    /// Token counter (for the call wrapper).
    pub tokens: &'a dyn Tokens,
    /// A language model for the names; `None`: names from the distinguishing words.
    pub ai: Option<&'a Ai<'a>>,
}

impl std::fmt::Debug for Deps<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Deps")
            .field("ai", &self.ai.is_some())
            .finish_non_exhaustive()
    }
}

impl<'a> Deps<'a> {
    /// The No-AI way.
    #[must_use]
    pub fn no_ai(tokens: &'a dyn Tokens) -> Self {
        Self { tokens, ai: None }
    }

    /// The mode a step works in with these means: `None` is the No-AI way.
    pub(crate) fn mode(&self, conn: &Connection, step: &str) -> Result<Option<Mode>> {
        let Some(ai) = self.ai else { return Ok(None) };
        let remote = ai.route.provider.is_remote();
        Ok(
            match (MemorySettings::load(conn)?.step_mode(step), remote) {
                (Mode::NoAi, _) | (Mode::Local, true) => None,
                (_, true) => Some(Mode::Api),
                (_, false) => Some(Mode::Local),
            },
        )
    }

    pub(crate) fn llm<'c>(
        &self,
        conn: &'c Connection,
        clock: &'c dyn Clock,
        ai: &'c Ai<'_>,
    ) -> Llm<'c>
    where
        'a: 'c,
    {
        Llm {
            conn,
            clock,
            tok: self.tokens,
            sleeper: ai.sleeper,
            jitter: ai.jitter,
            tz: ai.tz.clone(),
        }
    }
}

/// Something that gets a folder: a conversation, or a single record without one.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Unit {
    kind: String,
    id: String,
    records: i64,
}

fn int(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

// ------------------------------------------------------------------------------------ vectors

fn stored_vector(f32_bytes: Option<&[u8]>, i8_bytes: &[u8], scale: f64) -> Vec<f32> {
    if let Some(v) = f32_bytes.and_then(from_le_bytes) {
        return v;
    }
    #[allow(
        clippy::cast_possible_truncation,
        reason = "the stored scale is an f32"
    )]
    let scale = scale as f32;
    dequantize(i8_bytes, scale)
}

fn add_scaled(sum: &mut Vec<f64>, v: &[f32], weight: f64) {
    if sum.is_empty() {
        *sum = vec![0.0; v.len()];
    }
    if sum.len() == v.len() {
        for (s, x) in sum.iter_mut().zip(v) {
            *s += f64::from(*x) * weight;
        }
    }
}

fn unit_vector(sum: &[f64]) -> Option<Vec<f32>> {
    #[allow(
        clippy::cast_possible_truncation,
        reason = "sums of unit vectors fit f32"
    )]
    let mut v: Vec<f32> = sum.iter().map(|x| *x as f32).collect();
    (!v.is_empty() && normalize(&mut v)).then_some(v)
}

/// `emb(conv)` of §17.2 from the stored chunk vectors of one embedding generation.
fn embedded_vector(conn: &Connection, set_id: i64, unit: &Unit) -> Result<Option<Vec<f32>>> {
    let filter = if unit.kind == "conversation" {
        "r.conversation_id = ?1"
    } else {
        "r.id = ?1"
    };
    let mut st = conn.prepare_cached(&format!(
        "SELECT r.num, r.speaker, coalesce(r.importance, 0.5), v.v_f32, v.v_i8, v.scale \
           FROM records r JOIN chunks c ON c.record_id = r.id \
           JOIN chunk_vectors v ON v.chunk_num = c.num AND v.set_id = ?2 \
          WHERE {filter} AND {READABLE} ORDER BY r.num, c.idx"
    ))?;
    let mut rows = st.query(params![unit.id, set_id])?;
    let (mut user, mut all): (Vec<f64>, Vec<f64>) = (Vec::new(), Vec::new());
    let mut current: Option<(i64, bool, f64)> = None;
    let mut record: Vec<f64> = Vec::new();
    let mut flush = |record: &mut Vec<f64>, of: Option<(i64, bool, f64)>| {
        if let (Some((_, is_user, weight)), Some(v)) = (of, unit_vector(record)) {
            let w = weight.max(0.05);
            add_scaled(&mut all, &v, w);
            if is_user {
                add_scaled(&mut user, &v, w);
            }
        }
        record.clear();
    };
    while let Some(row) = rows.next()? {
        let num: i64 = row.get(0)?;
        if current.is_some_and(|c| c.0 != num) {
            flush(&mut record, current);
        }
        let speaker: String = row.get(1)?;
        current = Some((num, speaker == "user", row.get(2)?));
        let f32_bytes: Option<Vec<u8>> = row.get(3)?;
        let i8_bytes: Vec<u8> = row.get(4)?;
        let v = stored_vector(f32_bytes.as_deref(), &i8_bytes, row.get(5)?);
        add_scaled(&mut record, &v, 1.0);
    }
    flush(&mut record, current);
    Ok(unit_vector(if user.is_empty() { &all } else { &user }))
}

fn fnv(parts: &[&str]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for p in parts {
        for b in p.bytes().chain([0]) {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    h
}

fn hashed_slot(parts: &[&str]) -> (usize, f64) {
    let h = fnv(parts);
    let dim = u64::try_from(LEXICAL_DIM).unwrap_or(512);
    let at = usize::try_from((h >> 1) % dim).unwrap_or(0);
    (at, if h & 1 == 0 { 1.0 } else { -1.0 })
}

/// The keyword vector of texts: every content word at a hashed place with weight `1 + ln(count)`,
/// unit length; then the project, strong enough that two conversations of one project are closer
/// than [`LEXICAL`]`.assign` whatever their words (cosine 0.6), and two of different projects never are.
#[must_use]
pub fn lexical_vector(texts: &[String], project: Option<&str>) -> Option<Vec<f32>> {
    let mut counts: BTreeMap<String, f64> = BTreeMap::new();
    for t in texts {
        for w in names::content_words(t).into_iter().flatten() {
            *counts.entry(w).or_default() += 1.0;
        }
    }
    let mut sum = vec![0f64; LEXICAL_DIM];
    for (w, c) in &counts {
        let (at, sign) = hashed_slot(&["w", w]);
        sum[at] += sign * (1.0 + c.ln());
    }
    let words = unit_vector(&sum);
    let Some(project) = project else { return words };
    let mut sum: Vec<f64> = words.map_or_else(
        || vec![0.0; LEXICAL_DIM],
        |v| v.iter().map(|x| f64::from(*x)).collect(),
    );
    let (at, _) = hashed_slot(&["project", project]);
    sum[at] += 1.5f64.sqrt();
    unit_vector(&sum)
}

/// What the person wrote in a unit (all speakers when they wrote nothing), shortened.
fn unit_texts(conn: &Connection, unit: &Unit, user_only: bool) -> Result<Vec<String>> {
    let filter = if unit.kind == "conversation" {
        "r.conversation_id = ?1"
    } else {
        "r.id = ?1"
    };
    let mut st = conn.prepare_cached(&format!(
        "SELECT substr(r.text, 1, ?2) FROM records r \
          WHERE {filter} AND {READABLE} AND (?3 = 0 OR r.speaker = 'user') \
          ORDER BY r.position, r.num LIMIT ?4"
    ))?;
    let rows = st.query_map(
        params![unit.id, TEXT_CHARS, i64::from(user_only), TEXT_RECORDS],
        |r| r.get(0),
    )?;
    let texts: Vec<String> = rows.collect::<std::result::Result<_, _>>()?;
    if texts.is_empty() && user_only {
        return unit_texts(conn, unit, false);
    }
    Ok(texts)
}

fn unit_project(conn: &Connection, unit: &Unit) -> Result<Option<String>> {
    let sql = if unit.kind == "conversation" {
        "SELECT project_id FROM conversations WHERE id = ?1"
    } else {
        "SELECT project_id FROM records WHERE id = ?1"
    };
    Ok(conn
        .query_row(sql, [&unit.id], |r| r.get::<_, Option<String>>(0))
        .optional()?
        .flatten())
}

fn vector_of(conn: &Connection, basis: Basis, unit: &Unit) -> Result<Option<Vec<f32>>> {
    match basis {
        Basis::Set(id) => embedded_vector(conn, id, unit),
        Basis::Lexical => Ok(lexical_vector(
            &unit_texts(conn, unit, true)?,
            unit_project(conn, unit)?.as_deref(),
        )),
    }
}

// ---------------------------------------------------------------------------------- centroids

/// The sum of the member vectors of a folder and how many they are.
#[derive(Debug, Clone, Default)]
struct Mean {
    sum: Vec<f64>,
    n: i64,
    changed: bool,
}

impl Mean {
    fn add(&mut self, v: &[f32]) {
        add_scaled(&mut self.sum, v, 1.0);
        self.n += 1;
        self.changed = true;
    }

    fn unit(&self) -> Option<Vec<f32>> {
        unit_vector(&self.sum)
    }
}

/// The primary members of a folder, merges followed.
fn folder_units(conn: &Connection, root: &str) -> Result<Vec<(Unit, String)>> {
    Ok(super::members(conn, root, usize::MAX, 0)?
        .into_iter()
        .map(|m| {
            (
                Unit {
                    kind: m.object_type,
                    id: m.object_id,
                    records: 0,
                },
                m.created_by,
            )
        })
        .collect())
}

/// Centroids of all folders that are not merged away: read from `folder_centroids`, computed from
/// the members where no row is stored.
fn load_centroids(conn: &Connection, basis: Basis) -> Result<BTreeMap<String, Mean>> {
    let key = basis.key();
    let mut out: BTreeMap<String, Mean> = BTreeMap::new();
    let roots: Vec<String> = {
        let mut st =
            conn.prepare("SELECT id FROM folders WHERE merged_into IS NULL ORDER BY id")?;
        let rows = st.query_map([], |r| r.get(0))?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    for root in roots {
        let stored: Option<(i64, Vec<u8>)> = conn
            .query_row(
                "SELECT n, mean_f32 FROM folder_centroids WHERE folder_id = ?1 AND basis = ?2",
                params![root, key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let mean = if let Some((n, bytes)) = stored {
            #[allow(clippy::cast_precision_loss, reason = "a member count")]
            let sum = from_le_bytes(&bytes)
                .unwrap_or_default()
                .iter()
                .map(|x| f64::from(*x) * n as f64)
                .collect();
            Mean {
                sum,
                n,
                changed: false,
            }
        } else {
            let mut m = Mean::default();
            for (unit, _) in folder_units(conn, &root)? {
                if let Some(v) = vector_of(conn, basis, &unit)? {
                    m.add(&v);
                }
            }
            m
        };
        out.insert(root, mean);
    }
    Ok(out)
}

fn store_centroids(
    conn: &Connection,
    basis: Basis,
    centroids: &mut BTreeMap<String, Mean>,
    now: i64,
) -> Result<()> {
    let key = basis.key();
    for (folder, mean) in centroids.iter_mut().filter(|(_, m)| m.changed) {
        mean.changed = false;
        if mean.n == 0 {
            conn.execute(
                "DELETE FROM folder_centroids WHERE folder_id = ?1 AND basis = ?2",
                params![folder, key],
            )?;
            continue;
        }
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_precision_loss,
            reason = "a mean of unit vectors fits f32"
        )]
        let bytes: Vec<u8> = mean
            .sum
            .iter()
            .flat_map(|x| ((*x / mean.n as f64) as f32).to_le_bytes())
            .collect();
        conn.execute(
            "INSERT INTO folder_centroids(folder_id, basis, n, mean_f32, updated_at) VALUES (?1, ?2, ?3, ?4, ?5) \
             ON CONFLICT(folder_id, basis) DO UPDATE SET n = excluded.n, mean_f32 = excluded.mean_f32, \
               updated_at = excluded.updated_at",
            params![folder, key, mean.n, bytes, now],
        )?;
    }
    Ok(())
}

// -------------------------------------------------------------------------------- memberships

/// File a unit by a run. A row a person wrote is never touched: returns `false` then.
fn put(
    conn: &Connection,
    unit: &Unit,
    folder: &str,
    confidence: f64,
    created_by: &str,
    run_id: &str,
    now: i64,
) -> Result<bool> {
    if held_by_person(conn, unit)? {
        return Ok(false);
    }
    // evidence first: a membership without a record behind it is not stored (05 §0.2)
    let filter = if unit.kind == "conversation" {
        "r.conversation_id = ?1"
    } else {
        "r.id = ?1"
    };
    let record: Option<String> = conn
        .query_row(
            &format!(
                "SELECT r.id FROM records r WHERE {filter} AND {READABLE} \
                  ORDER BY (r.speaker = 'user') DESC, r.position, r.num LIMIT 1"
            ),
            [&unit.id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(record) = record else {
        return Ok(false);
    };
    conn.execute(
        "DELETE FROM folder_membership WHERE object_type = ?1 AND object_id = ?2 AND is_primary = 1",
        params![unit.kind, unit.id],
    )?;
    conn.execute(
        "INSERT INTO folder_membership(folder_id, object_type, object_id, is_primary, confidence, created_by, \
            run_id, created_at) VALUES (?1, ?2, ?3, 1, ?4, ?5, ?6, ?7) \
         ON CONFLICT(folder_id, object_type, object_id) DO UPDATE SET is_primary = 1, \
            confidence = excluded.confidence, created_by = excluded.created_by, run_id = excluded.run_id",
        params![folder, unit.kind, unit.id, confidence.clamp(0.0, 1.0), created_by, run_id, now],
    )?;
    conn.execute(
        "INSERT INTO provenance(object_type, object_id, record_id, created_at) \
         SELECT 'folder_membership', ?1, ?2, ?3 WHERE NOT EXISTS (SELECT 1 FROM provenance \
            WHERE object_type = 'folder_membership' AND object_id = ?1 AND record_id = ?2)",
        params![unit.id, record, now],
    )?;
    Ok(true)
}

/// Did a person file this unit (into a folder, or on purpose into none)?
fn held_by_person(conn: &Connection, unit: &Unit) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM folder_membership WHERE object_type = ?1 AND object_id = ?2 \
                          AND is_primary = 1 AND created_by = 'user') \
             OR EXISTS (SELECT 1 FROM human_overrides WHERE object_type = ?1 AND object_id = ?2 AND field = 'folder')",
        params![unit.kind, unit.id],
        |r| r.get(0),
    )?)
}

/// Take a unit a run had filed out of its folder again (back into the Inbox).
fn unfile(conn: &Connection, unit: &Unit) -> Result<()> {
    let n = conn.execute(
        "DELETE FROM folder_membership WHERE object_type = ?1 AND object_id = ?2 AND is_primary = 1 \
            AND created_by <> 'user'",
        params![unit.kind, unit.id],
    )?;
    if n > 0 {
        conn.execute(
            "DELETE FROM provenance WHERE object_type = 'folder_membership' AND object_id = ?1",
            [&unit.id],
        )?;
    }
    Ok(())
}

// -------------------------------------------------------------------------------------- units

const UNITS: &str = "FROM ( \
      SELECT 'conversation' AS kind, c.id AS id, c.ended_at AS at, \
             (SELECT count(*) FROM records r WHERE r.conversation_id = c.id AND r.is_current = 1 \
                 AND r.hidden = 0 AND r.ai_excluded = 0) AS n \
        FROM conversations c WHERE c.not_mine = 0 \
      UNION ALL \
      SELECT 'record', r.id, r.created_at, 1 FROM records r \
       WHERE r.conversation_id IS NULL AND r.speaker = 'user' AND r.is_current = 1 AND r.hidden = 0 \
         AND r.ai_excluded = 0 \
    ) u WHERE u.n > 0 \
      AND NOT EXISTS (SELECT 1 FROM human_overrides h WHERE h.object_type = u.kind AND h.object_id = u.id \
                        AND h.field = 'folder') \
      AND NOT EXISTS (SELECT 1 FROM folder_membership m WHERE m.object_type = u.kind AND m.object_id = u.id \
                        AND m.is_primary = 1 AND m.created_by = 'user')";

const UNFILED: &str =
    "AND NOT EXISTS (SELECT 1 FROM folder_membership m WHERE m.object_type = u.kind \
                         AND m.object_id = u.id AND m.is_primary = 1)";

fn unit_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Unit> {
    Ok(Unit {
        kind: r.get(0)?,
        id: r.get(1)?,
        records: r.get(2)?,
    })
}

/// Units without a folder that rest, in the order of `kind:id`, after `after`.
fn unfiled_batch(
    conn: &Connection,
    after: &str,
    rested_before: i64,
    limit: usize,
) -> Result<Vec<Unit>> {
    let mut st = conn.prepare_cached(&format!(
        "SELECT u.kind, u.id, u.n {UNITS} {UNFILED} AND u.at <= ?2 AND (u.kind || ':' || u.id) > ?1 \
          ORDER BY u.kind || ':' || u.id LIMIT ?3"
    ))?;
    let rows = st.query_map(params![after, rested_before, int(limit)], unit_row)?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

fn unfiled_count(conn: &Connection, after: &str, rested_before: i64) -> Result<u64> {
    let n: i64 = conn.query_row(
        &format!(
            "SELECT count(*) {UNITS} {UNFILED} AND u.at <= ?2 AND (u.kind || ':' || u.id) > ?1"
        ),
        params![after, rested_before],
        |r| r.get(0),
    )?;
    Ok(u64::try_from(n).unwrap_or(0))
}

/// One conversation named in the payload, if it may be filed by a run.
fn named_unit(conn: &Connection, conversation: &str) -> Result<Option<Unit>> {
    Ok(conn
        .query_row(
            &format!("SELECT u.kind, u.id, u.n {UNITS} {UNFILED} AND u.kind = 'conversation' AND u.id = ?1"),
            [conversation],
            unit_row,
        )
        .optional()?)
}

/// The conversations a clustering looks at: unfiled ones, or (re-clustering) every conversation a
/// person has not filed by hand — the newest [`MAX_CLUSTER_ITEMS`], in the order of their ids.
fn cluster_pool(conn: &Connection, recluster: bool, rested_before: i64) -> Result<Vec<Unit>> {
    let unfiled = if recluster { "" } else { UNFILED };
    let mut st = conn.prepare(&format!(
        "SELECT u.kind, u.id, u.n {UNITS} {unfiled} AND u.kind = 'conversation' AND u.n >= ?1 AND u.at <= ?2 \
          ORDER BY u.id DESC LIMIT ?3"
    ))?;
    let rows = st.query_map(
        params![MIN_RECORDS, rested_before, int(MAX_CLUSTER_ITEMS)],
        unit_row,
    )?;
    let mut units: Vec<Unit> = rows.collect::<std::result::Result<_, _>>()?;
    units.sort();
    Ok(units)
}

// ---------------------------------------------------------------------------------------- job

/// Counters of an `assign_folders` job.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct AssignStats {
    /// `set:<id>` or `lexical.v1`.
    pub basis: String,
    /// Conversations and single records looked at by the running assignment.
    pub units: u64,
    /// Of those, filed into an existing folder.
    pub assigned: u64,
    /// Conversations the clustering looked at.
    pub clustered: u64,
    /// Clusters found that hold together.
    pub clusters: u64,
    /// Folders made.
    pub folders_created: u64,
    /// Folders that a new cluster matched (kept, with their name).
    pub folders_kept: u64,
    /// Derived folders no cluster matched any more (removed; their conversations are in the Inbox).
    pub folders_dissolved: u64,
    /// Conversations filed by the clustering.
    pub filed: u64,
    /// Clusters left unnamed in the Inbox ("… look related. Name them?").
    pub unnamed: u64,
    /// "Same project?" cards written.
    pub merge_suggestions: u64,
    /// Naming calls that reached a model.
    pub model_calls: u64,
    /// Why names came from the distinguishing words although a model was there.
    pub fallback_reason: Option<String>,
    /// Set when the budget stopped the naming; the job waits.
    pub waiting_budget: Option<String>,
    /// The job was paused or cancelled meanwhile.
    pub stopped: bool,
    /// The run row.
    pub run_id: Option<String>,
    /// The run row of folders named without a model in a run that had one.
    pub no_ai_run_id: Option<String>,
}

fn conversations_of(payload: &Value) -> Option<Vec<String>> {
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

/// The nearest folder of a vector and the cosine of the second nearest.
fn nearest<'m>(
    v: &[f32],
    centroids: &'m BTreeMap<String, Vec<f32>>,
) -> Option<(&'m str, f64, f64)> {
    let mut best: Option<(&str, f64)> = None;
    let mut second = f64::NEG_INFINITY;
    for (id, c) in centroids {
        if c.len() != v.len() {
            continue;
        }
        let cos = dot(v, c);
        match best {
            Some((_, b)) if cos <= b => second = second.max(cos),
            Some((_, b)) => {
                second = b;
                best = Some((id, cos));
            }
            None => best = Some((id, cos)),
        }
    }
    best.map(|(id, cos)| (id, cos, second))
}

fn unit_centroids(means: &BTreeMap<String, Mean>) -> BTreeMap<String, Vec<f32>> {
    means
        .iter()
        .filter(|(_, m)| m.n > 0)
        .filter_map(|(id, m)| Some((id.clone(), m.unit()?)))
        .collect()
}

/// Run a claimed job `assign_folders` to its end.
///
/// Payload: `{}` — every resting conversation without a folder; `{"conversation": "conv_…"}` or
/// `{"conversations": […]}` — exactly these; `{"recluster": true}` in addition clusters everything a
/// person has not filed by hand again and matches the result with the folders that exist (the folder
/// care of the consolidation, 05 §15 S9).
///
/// The job ends `done`, or `waiting_budget` when the budget refused the naming call (the clusters
/// stay in the Inbox until the next run). Returns the counters.
#[allow(
    clippy::too_many_lines,
    reason = "the loop of one job with its checkpoints"
)]
pub fn run_assign_job(db: &Db, clock: &dyn Clock, job_id: &str, deps: &Deps<'_>) -> Result<Value> {
    let (job, mode, basis) = {
        let w = db.writer();
        (
            jobs::get(&w, job_id)?,
            deps.mode(&w, STEP)?,
            Basis::choose(&w)?,
        )
    };
    let only = conversations_of(&job.payload);
    let recluster = job.payload.get("recluster").and_then(Value::as_bool) == Some(true);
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
    let thresholds = basis.thresholds();
    let provider = deps.ai.filter(|_| mode.is_some()).map(|a| a.route.provider);
    let (run_id, total, mut means) = {
        let w = db.writer();
        let now = clock.now_ms();
        let total = match &only {
            Some(list) => list.len() as u64,
            None => done + unfiled_count(&w, &after, now - REST_MS)?,
        };
        let run_id = derive::start(
            &w,
            &RunSpec {
                step: STEP,
                agent: AGENT,
                mode: mode.unwrap_or(Mode::NoAi),
                provider: provider.map(<dyn crate::llm::Provider>::name),
                model: provider.map(<dyn crate::llm::Provider>::model),
                prompt_version: Some(if mode.is_some() {
                    names::PROMPT_VERSION
                } else {
                    names::NO_AI_VERSION
                }),
                schema_version: mode.is_some().then_some(names::SCHEMA_VERSION),
                scope: json!({"conversations": only.as_ref().map(Vec::len), "recluster": recluster,
                              "basis": basis.key()}),
                job_id: Some(job_id),
            },
            now,
        )?;
        (run_id, total, load_centroids(&w, basis)?)
    };
    let mut st = AssignStats {
        basis: basis.key(),
        run_id: Some(run_id.clone()),
        ..AssignStats::default()
    };
    let mut totals = RunTotals::default();
    // ---- the running assignment (§17.2): nearest folder, clear enough ahead of the second
    'rounds: loop {
        let w = db.writer();
        if jobs::status(&w, job_id)? != "running" {
            st.stopped = true;
            break 'rounds;
        }
        let now = clock.now_ms();
        #[allow(
            clippy::single_match_else,
            reason = "two ways to the next batch, side by side"
        )]
        let batch: Vec<Unit> = match &only {
            Some(list) => {
                let next: Vec<&String> = list
                    .iter()
                    .filter(|c| format!("conversation:{c}") > after)
                    .take(BATCH)
                    .collect();
                if next.is_empty() {
                    break 'rounds;
                }
                let mut units = Vec::new();
                for c in next {
                    after = format!("conversation:{c}");
                    done += 1;
                    units.extend(named_unit(&w, c)?);
                }
                units
            }
            None => {
                let units = unfiled_batch(&w, &after, now - REST_MS, BATCH)?;
                if units.is_empty() {
                    break 'rounds;
                }
                units
            }
        };
        let tx = w.unchecked_transaction()?;
        let centroids = unit_centroids(&means);
        for unit in &batch {
            st.units += 1;
            totals.input_count += 1;
            if only.is_none() {
                after = format!("{}:{}", unit.kind, unit.id);
                done += 1;
            }
            let Some(v) = vector_of(&tx, basis, unit)? else {
                continue;
            };
            let Some((folder, cos, second)) = nearest(&v, &centroids) else {
                continue;
            };
            if cos >= thresholds.assign
                && cos - second >= thresholds.margin
                && put(&tx, unit, folder, cos, basis.created_by(), &run_id, now)?
            {
                st.assigned += 1;
                totals.output_count += 1;
                if let Some(m) = means.get_mut(folder) {
                    m.add(&v);
                }
            }
        }
        store_centroids(&tx, basis, &mut means, now)?;
        super::refresh_counts(&tx)?;
        #[allow(
            clippy::cast_precision_loss,
            reason = "a share of counts for a progress bar"
        )]
        let progress = if total == 0 {
            1.0
        } else {
            (done as f64 / total as f64).min(0.95)
        };
        jobs::checkpoint(
            &tx,
            job_id,
            progress,
            &json!({"done": done, "total": total, "unit": "conversations"}),
            &json!({"after": after, "done": done}),
            now,
        )?;
        tx.commit()?;
    }
    // ---- the clustering of what is left (§17.2), or of everything (re-clustering)
    if !st.stopped {
        cluster_phase(
            db,
            clock,
            deps,
            mode,
            basis,
            recluster,
            &run_id,
            job_id,
            &mut means,
            &mut st,
            &mut totals,
        )?;
    }
    let w = db.writer();
    let now = clock.now_ms();
    let partial = st.stopped || st.waiting_budget.is_some();
    let status = if partial {
        RunStatus::Partial
    } else {
        RunStatus::Ok
    };
    derive::finish(&w, &run_id, &totals, status, now)?;
    if let Some(id) = &st.no_ai_run_id {
        let t = RunTotals {
            output_count: st.folders_created,
            ..RunTotals::default()
        };
        derive::finish(&w, id, &t, status, now)?;
    }
    let detail = serde_json::to_value(&st)?;
    if let Some(why) = &st.waiting_budget {
        w.execute(
            "UPDATE jobs SET status = 'waiting_budget', error_kind = 'needs_user', error_code = ?2, error = ?3, \
               lease_owner = NULL, lease_until = NULL WHERE id = ?1 AND status = 'running'",
            params![job_id, WAITING_BUDGET, why],
        )?;
    } else if !st.stopped {
        jobs::done(&w, job_id, &detail, now)?;
    }
    Ok(detail)
}

/// A cluster that holds together, before it has a folder.
struct Found {
    members: Vec<usize>,
    centroid: Vec<f32>,
}

fn strictest_access(conn: &Connection, units: &[&Unit]) -> Result<AiAccess> {
    let mut st = conn.prepare_cached(
        "SELECT s.ai_access FROM conversations c LEFT JOIN spaces s ON s.id = c.space_id WHERE c.id = ?1",
    )?;
    let mut out = AiAccess::All;
    for u in units {
        let a: Option<String> = st
            .query_row([&u.id], |r| r.get::<_, Option<String>>(0))
            .optional()?
            .flatten();
        // a conversation without a space counts as `local_only` until it is classified (04 §5)
        match a.as_deref().map_or(AiAccess::LocalOnly, AiAccess::parse) {
            AiAccess::None => return Ok(AiAccess::None),
            AiAccess::LocalOnly => out = AiAccess::LocalOnly,
            AiAccess::All => {}
        }
    }
    Ok(out)
}

fn titles_and_projects(conn: &Connection, units: &[&Unit]) -> Result<(Vec<String>, Vec<String>)> {
    let mut st = conn.prepare_cached(
        "SELECT c.title, p.name FROM conversations c LEFT JOIN projects p ON p.id = c.project_id WHERE c.id = ?1",
    )?;
    let mut titles = Vec::new();
    let mut projects: BTreeMap<String, usize> = BTreeMap::new();
    for u in units {
        let row: Option<(Option<String>, Option<String>)> = st
            .query_row([&u.id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let Some((title, project)) = row else {
            continue;
        };
        if let Some(t) = title.filter(|t| !t.trim().is_empty()) {
            if titles.len() < names::TITLES && !titles.contains(&t) {
                titles.push(t.chars().take(120).collect());
            }
        }
        if let Some(p) = project {
            *projects.entry(p).or_default() += 1;
        }
    }
    let mut by_count: Vec<(usize, String)> = projects.into_iter().map(|(p, n)| (n, p)).collect();
    by_count.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    Ok((
        titles,
        by_count.into_iter().take(3).map(|(_, p)| p).collect(),
    ))
}

fn name_taken(conn: &Connection, name: &str) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM folders WHERE name = ?1 COLLATE NOCASE AND merged_into IS NULL)",
        [name],
        |r| r.get(0),
    )?)
}

fn free_name(conn: &Connection, name: &str, terms: &[String]) -> Result<String> {
    if !name_taken(conn, name)? {
        return Ok(name.to_string());
    }
    if let Some(n) = names::with_suffix(name, terms) {
        if !name_taken(conn, &n)? {
            return Ok(n);
        }
    }
    for i in 2..1000 {
        let n = format!("{name} {i}");
        if !name_taken(conn, &n)? {
            return Ok(n);
        }
    }
    Ok(name.to_string())
}

#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "one clustering with the job's context"
)]
fn cluster_phase(
    db: &Db,
    clock: &dyn Clock,
    deps: &Deps<'_>,
    mode: Option<Mode>,
    basis: Basis,
    recluster: bool,
    run_id: &str,
    job_id: &str,
    means: &mut BTreeMap<String, Mean>,
    st: &mut AssignStats,
    totals: &mut RunTotals,
) -> Result<()> {
    let thresholds = basis.thresholds();
    // read: the pool with its vectors, and (re-clustering) what the derived folders hold today
    let (mut pool, mut vectors, human, mut held): (Vec<Unit>, Vec<Vec<f32>>, BTreeSet<String>, _) = {
        let w = db.writer();
        let mut units = Vec::new();
        let mut vectors = Vec::new();
        for u in cluster_pool(&w, recluster, clock.now_ms() - REST_MS)? {
            if let Some(v) = vector_of(&w, basis, &u)? {
                units.push(u);
                vectors.push(v);
            }
        }
        let mut human = BTreeSet::new();
        let mut held: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        if recluster {
            for f in super::list(&w)? {
                if f.human {
                    human.insert(f.id);
                    continue;
                }
                let ids: BTreeSet<String> = folder_units(&w, &f.id)?
                    .into_iter()
                    .filter(|(u, by)| by != "user" && u.kind == "conversation")
                    .map(|(u, _)| u.id)
                    .collect();
                held.insert(f.id, ids);
            }
        }
        (units, vectors, human, held)
    };
    if recluster {
        // anchors (§17.2): what is close to a folder of the person goes there before clustering,
        // and what a run filed there before stays
        let anchors: BTreeMap<String, Vec<f32>> = unit_centroids(means)
            .into_iter()
            .filter(|(id, _)| human.contains(id))
            .collect();
        let w = db.writer();
        let now = clock.now_ms();
        let tx = w.unchecked_transaction()?;
        let mut keep = Vec::new();
        for (i, unit) in pool.iter().enumerate() {
            let at = super::folder_of(&tx, &unit.kind, &unit.id)?;
            if at.as_ref().is_some_and(|f| human.contains(f)) {
                continue;
            }
            match nearest(&vectors[i], &anchors) {
                Some((folder, cos, _)) if cos >= thresholds.assign => {
                    if put(&tx, unit, folder, cos, basis.created_by(), run_id, now)? {
                        st.assigned += 1;
                        totals.output_count += 1;
                        if let Some(m) = means.get_mut(folder) {
                            m.add(&vectors[i]);
                        }
                        // its old derived folder no longer holds it
                        for ids in held.values_mut() {
                            ids.remove(&unit.id);
                        }
                    }
                }
                _ => keep.push(i),
            }
        }
        tx.commit()?;
        pool = keep.iter().map(|i| pool[*i].clone()).collect();
        vectors = keep.iter().map(|i| vectors[*i].clone()).collect();
    }
    st.clustered = pool.len() as u64;
    if pool.len() < MIN_CLUSTER_SIZE && !recluster {
        return Ok(());
    }
    // arithmetic, without the writer
    let refs: Vec<&[f32]> = vectors.iter().map(Vec::as_slice).collect();
    let labels = cluster::cluster_vectors(&refs, Some(1.0 - thresholds.cohesion));
    let mut by_label: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, l) in labels.iter().enumerate() {
        if let Some(l) = l {
            by_label.entry(*l).or_default().push(i);
        }
    }
    let found: Vec<Found> = by_label
        .into_values()
        .filter_map(|members| {
            let vs: Vec<&[f32]> = members.iter().map(|i| refs[*i]).collect();
            if cohesion(&vs) < thresholds.cohesion {
                return None;
            }
            let centroid = cluster::centroid(vs.iter().copied())?;
            Some(Found { members, centroid })
        })
        .collect();
    st.clusters = found.len() as u64;
    let member_sets: Vec<BTreeSet<String>> = found
        .iter()
        .map(|f| f.members.iter().map(|i| pool[*i].id.clone()).collect())
        .collect();
    let matched = match_folders(&member_sets, &held);

    let w = db.writer();
    let now = clock.now_ms();
    // names for the clusters that are new: their distinguishing words against everything else
    let fresh: Vec<usize> = (0..found.len())
        .filter(|i| !matched.contains_key(i))
        .collect();
    let mut infos: Vec<ClusterInfo> = Vec::new();
    if !fresh.is_empty() {
        let mut classes: Vec<Vec<String>> = Vec::new();
        let mut in_fresh: BTreeSet<usize> = BTreeSet::new();
        for ci in &fresh {
            let mut texts = Vec::new();
            for i in &found[*ci].members {
                in_fresh.insert(*i);
                texts.extend(unit_texts(&w, &pool[*i], true)?);
            }
            classes.push(texts);
        }
        // one more class for the rest, so that words everybody uses do not name a folder
        let mut rest = Vec::new();
        for (_, u) in pool
            .iter()
            .enumerate()
            .filter(|(i, _)| !in_fresh.contains(i))
            .take(200)
        {
            rest.extend(unit_texts(&w, u, true)?);
        }
        if !rest.is_empty() {
            classes.push(rest);
        }
        let terms = names::ctfidf(&classes, names::TERMS);
        for (n, ci) in fresh.iter().enumerate() {
            let units: Vec<&Unit> = found[*ci].members.iter().map(|i| &pool[*i]).collect();
            let (titles, projects) = titles_and_projects(&w, &units)?;
            infos.push(ClusterInfo {
                label: format!("c{}", n + 1),
                terms: terms.get(n).cloned().unwrap_or_default(),
                titles,
                projects,
                entities: Vec::new(),
                access: strictest_access(&w, &units)?,
            });
        }
    }
    let mut given: BTreeMap<String, names::Named> = BTreeMap::new();
    if let (Some(ai), true, false) = (deps.ai, mode.is_some(), infos.is_empty()) {
        let llm = deps.llm(&w, clock, ai);
        let (naming, t) = names::ask(&llm, &ai.route, &infos, (Some(run_id), Some(job_id)))?;
        totals.add(&t);
        match naming {
            Naming::Names(n) => {
                st.model_calls += 1;
                given = n;
            }
            Naming::NoAi(why) => st.fallback_reason = Some(why),
            Naming::Wait(why) => {
                // nothing new is made now; what exists is still kept in step below
                st.waiting_budget = Some(why);
            }
        }
    }
    let tx = w.unchecked_transaction()?;
    // clusters that are a folder already: same folder, same name, members brought in step
    for (ci, folder) in &matched {
        st.folders_kept += 1;
        let mut mean = Mean::default();
        let now_in: &BTreeSet<String> = &member_sets[*ci];
        for i in &found[*ci].members {
            let cos = dot(&vectors[*i], &found[*ci].centroid);
            if put(&tx, &pool[*i], folder, cos, basis.created_by(), run_id, now)? {
                st.filed += 1;
                totals.output_count += 1;
            }
        }
        // what the folder held and the cluster no longer does stays while it is still close
        // enough to be filed there (the rule of the running assignment); else back to the Inbox
        for id in held
            .get(folder)
            .into_iter()
            .flatten()
            .filter(|id| !now_in.contains(*id))
        {
            let Some(i) = pool.iter().position(|u| &u.id == id) else {
                continue;
            };
            let still_here = super::folder_of(&tx, "conversation", id)?.as_ref() == Some(folder);
            if still_here && dot(&vectors[i], &found[*ci].centroid) < thresholds.assign {
                unfile(&tx, &pool[i])?;
            }
        }
        for (unit, _) in folder_units(&tx, folder)? {
            if let Some(v) = vector_of(&tx, basis, &unit)? {
                mean.add(&v);
            }
        }
        means.insert(folder.clone(), mean);
    }
    if recluster {
        // derived folders no cluster matched: a folder that still holds together stays (a group
        // can fall below the smallest cluster size because the person took conversations out);
        // one that fell apart is dissolved, unless a person filed something there
        let kept: BTreeSet<&String> = matched.values().collect();
        for folder in held.keys().filter(|f| !kept.contains(f)) {
            let by_user: i64 = tx.query_row(
                "SELECT count(*) FROM folder_membership WHERE folder_id = ?1 AND created_by = 'user'",
                [folder],
                |r| r.get(0),
            )?;
            let merged_here: i64 = tx.query_row(
                "SELECT count(*) FROM folders WHERE merged_into = ?1",
                [folder],
                |r| r.get(0),
            )?;
            if by_user > 0 || merged_here > 0 {
                continue;
            }
            let left = folder_units(&tx, folder)?;
            let mut vs: Vec<Vec<f32>> = Vec::new();
            for (unit, _) in &left {
                vs.extend(vector_of(&tx, basis, unit)?);
            }
            let refs: Vec<&[f32]> = vs.iter().map(Vec::as_slice).collect();
            if left.len() >= 2 && cohesion(&refs) >= thresholds.cohesion {
                continue;
            }
            for (unit, _) in &left {
                unfile(&tx, unit)?;
            }
            tx.execute("DELETE FROM folders WHERE id = ?1", [folder])?;
            means.remove(folder);
            st.folders_dissolved += 1;
        }
    }
    // new clusters: a folder with a name, or a card in the Inbox
    let mut folder_of_label: BTreeMap<String, String> = BTreeMap::new();
    if st.waiting_budget.is_none() {
        for (n, ci) in fresh.iter().enumerate() {
            let info = &infos[n];
            let cluster = &found[*ci];
            let named = given.get(&info.label);
            let by_model =
                named.filter(|m| m.confidence >= names::MIN_CONFIDENCE && !names::blocked(&m.name));
            // the same project as an earlier cluster of this run: one folder for both
            let same = by_model
                .and_then(|m| m.same_as.as_ref())
                .and_then(|label| folder_of_label.get(label))
                .cloned();
            let unsure = named.is_some() && by_model.is_none();
            let name = match (by_model, unsure) {
                (Some(m), _) => Some(m.name.clone()),
                (None, true) => None,
                (None, false) => names::no_ai_name(&info.terms),
            };
            let (folder, new) = match (same, name) {
                (Some(folder), _) => (folder, false),
                (None, Some(name)) => {
                    let (created_by, run) = if by_model.is_some() {
                        ("ai", run_id.to_string())
                    } else if mode.is_some() {
                        // a run with a model, a name without one: its own run row says so
                        let id = match &st.no_ai_run_id {
                            Some(id) => id.clone(),
                            None => derive::start(
                                &tx,
                                &RunSpec {
                                    step: STEP,
                                    agent: AGENT,
                                    mode: Mode::NoAi,
                                    provider: None,
                                    model: None,
                                    prompt_version: Some(names::NO_AI_VERSION),
                                    schema_version: None,
                                    scope: json!({"fallback_of": run_id}),
                                    job_id: Some(job_id),
                                },
                                now,
                            )?,
                        };
                        st.no_ai_run_id = Some(id.clone());
                        ("rules", id)
                    } else {
                        ("rules", run_id.to_string())
                    };
                    let name = free_name(&tx, &name, &info.terms)?;
                    (
                        super::create_derived(&tx, &name, created_by, &run, now)?,
                        true,
                    )
                }
                (None, None) => {
                    // "12 conversations look related. Name them?" — once per cluster
                    let ids: Vec<&str> = cluster
                        .members
                        .iter()
                        .map(|i| pool[*i].id.as_str())
                        .collect();
                    let payload = json!({
                        "title": format!("{} conversations look related. Name them?", ids.len()),
                        "conversations": ids,
                        "terms": info.terms,
                        "titles": info.titles,
                        "suggested": named.map(|m| m.name.clone()),
                        "run_id": run_id,
                    });
                    let first = ids.first().copied().unwrap_or_default();
                    let card = NewItem {
                        dedupe: Dedupe::Ever,
                        ..NewItem::about(INBOX_NAME, "conversation", first, &payload)
                    };
                    if inbox::add(&tx, &card, now)?.is_new() {
                        st.unnamed += 1;
                    }
                    continue;
                }
            };
            if new {
                st.folders_created += 1;
            }
            folder_of_label.insert(info.label.clone(), folder.clone());
            let mean = means.entry(folder.clone()).or_default();
            for i in &cluster.members {
                let cos = dot(&vectors[*i], &cluster.centroid);
                if put(
                    &tx,
                    &pool[*i],
                    &folder,
                    cos,
                    basis.created_by(),
                    run_id,
                    now,
                )? {
                    st.filed += 1;
                    totals.output_count += 1;
                    mean.add(&vectors[*i]);
                }
            }
        }
    }
    if recluster {
        // their folders' centroids are computed again from who is left
        for folder in held.keys() {
            if means.contains_key(folder) && !matched.values().any(|f| f == folder) {
                let mut mean = Mean::default();
                for (unit, _) in folder_units(&tx, folder)? {
                    if let Some(v) = vector_of(&tx, basis, &unit)? {
                        mean.add(&v);
                    }
                }
                mean.changed = true;
                means.insert(folder.clone(), mean);
            }
        }
        // "Same project?" (§17.4): two folders whose centroids nearly coincide
        let cs = unit_centroids(means);
        let ids: Vec<&String> = cs.keys().collect();
        for (x, a) in ids.iter().enumerate() {
            for b in &ids[x + 1..] {
                let cos = dot(&cs[*a], &cs[*b]);
                if cos < MERGE_SUGGEST_COSINE {
                    continue;
                }
                let key = format!("{a}|{b}");
                let payload = json!({"title": "Same project?", "a": a, "b": b,
                                     "cosine": (cos * 1000.0).round() / 1000.0, "run_id": run_id});
                let card = NewItem {
                    kind: INBOX_MERGE,
                    object_type: Some("folder"),
                    object_id: Some(a.as_str()),
                    key: Some(&key),
                    payload: &payload,
                    priority: 0,
                    dedupe: Dedupe::Ever,
                };
                if inbox::add(&tx, &card, now)?.is_new() {
                    st.merge_suggestions += 1;
                }
            }
        }
    }
    store_centroids(&tx, basis, means, now)?;
    super::refresh_counts(&tx)?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn keyword_vectors_group_by_project_first_then_by_words() {
        let a = texts(&["hangar plane riot turret", "monster crate wing roblox"]);
        let b = texts(&[
            "pricing unifolio tier seat",
            "discount invoice annual checkout",
        ]);
        let cos = |x: &Option<Vec<f32>>, y: &Option<Vec<f32>>| match (x, y) {
            (Some(x), Some(y)) => dot(x, y),
            _ => f64::NAN,
        };
        // one project, nothing in common in the words: still close enough to be one folder
        let (pa, pb) = (
            lexical_vector(&a, Some("prj_1")),
            lexical_vector(&b, Some("prj_1")),
        );
        assert!(cos(&pa, &pb) >= EMBEDDED.assign - 0.03, "{}", cos(&pa, &pb));
        assert!(cos(&pa, &pb) >= LEXICAL.assign + LEXICAL.margin);
        // two projects, the same words: never filed together
        let other = lexical_vector(&a, Some("prj_2"));
        assert!(cos(&pa, &other) < LEXICAL.assign, "{}", cos(&pa, &other));
        // no project: the words decide
        let (wa, wa2, wb) = (
            lexical_vector(&a, None),
            lexical_vector(&texts(&["plane riot hangar wing crate turret"]), None),
            lexical_vector(&b, None),
        );
        assert!(cos(&wa, &wa2) > 0.7 && cos(&wa, &wb) < 0.2);
        // the same text gives the same vector; nothing to say gives none
        assert_eq!(wa, lexical_vector(&a, None));
        assert!(lexical_vector(&texts(&["und der die das", "ok"]), None).is_none());
        assert!(lexical_vector(&[], Some("prj_1")).is_some());
        assert_eq!(Basis::Lexical.key(), "lexical.v1");
        assert_eq!(Basis::Set(3).key(), "set:3");
    }

    #[test]
    fn the_nearest_folder_and_the_runner_up() {
        let mut centroids = BTreeMap::new();
        centroids.insert("fld_a".to_string(), vec![1.0f32, 0.0]);
        centroids.insert("fld_b".to_string(), vec![0.0f32, 1.0]);
        centroids.insert("fld_other_dim".to_string(), vec![1.0f32]);
        let (id, cos, second) = nearest(&[0.8, 0.6], &centroids).unwrap_or(("", 0.0, 0.0));
        assert_eq!(id, "fld_a");
        assert!((cos - 0.8).abs() < 1e-6 && (second - 0.6).abs() < 1e-6);
        assert!(nearest(&[1.0, 0.0], &BTreeMap::new()).is_none());
    }
}
