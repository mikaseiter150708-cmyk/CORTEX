//! The classify job (05 §4, J1): two passes over the stored records, both safe to stop anywhere.
//!
//! **Rules pass** (every mode, no provider): every readable record that was never classified gets its
//! kind by R1–R8, its space by rule, kNN or keyword prior, its project from its conversation, its
//! language and its importance. Records the rules could not decide (`kind_conf < 0.8` or
//! `space_conf < 0.75`) are noted in `classify_queue`.
//!
//! **Model pass** (API and local mode, when a provider is handed in): the queue is worked off in calls
//! of 40 (API) or 15 (local) records, each record cut to 300 tokens, through [`Llm::call`] — the only way
//! to a provider. Answers are merged with what the rules said (§4.2) and written under the same run.
//! What a gate keeps on this Mac is marked `held`, what the retry ladder gives up on `failed`; a budget
//! stop leaves the rest `pending` and the job `waiting_budget`.
//!
//! Every run that writes opens one `derivation_runs` row; every annotation carries its `run_id`.
//! Thresholds of §4.4: below 0.6 a space is not mirrored into `records` (*Unsorted*); between 0.6 and
//! 0.75 it is, and one Inbox card per conversation asks about it when the conversation as a whole is
//! below 0.75.

use super::prompt::{self, ConvContext, ProjectInfo};
use super::rules::{self, ImportanceInput, RuleHit, RuleInput};
use super::space::{self, Centroids, KeywordPrior, SpaceInfo};
use super::{
    lang, merge_assigned, merge_kind, needs_model, Assigned, By, AGENT, ASK_BELOW,
    CONVERSATION_CONF, PRIORITY, STEP, UNSORTED_BELOW,
};
use crate::clock::Clock;
use crate::db::Db;
use crate::derive::{self, RunSpec, RunStatus, RunTotals};
use crate::embed::active_set;
use crate::exclude::AI_READABLE_SQL;
use crate::ingest::chunk::Tokens;
use crate::llm::call::{FallbackKind, Jitter, Mixing, Sleeper};
use crate::llm::mode::MemorySettings;
use crate::llm::payload::{SourceRecord, Withheld};
use crate::llm::{AiAccess, CallSpec, Llm, Mode, Outcome, Refusal, Route, Target};
use crate::{ids, jobs, Result};
use rusqlite::{params, Connection, OptionalExtension as _};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Records per transaction in the rules pass.
pub const SCAN_BATCH: usize = 200;
/// At most this many projects are named in a call's context (the most recently active ones).
pub const MAX_PROJECTS: usize = 150;
/// `inbox_items.kind` of the question about a space.
pub const CARD_SPACE: &str = "space_unsure";
/// `inbox_items.kind` of the question about a project.
pub const CARD_PROJECT: &str = "project_unsure";

/// Which records a run looks at.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Scope {
    /// Every record that needs it.
    #[default]
    All,
    /// The records of one conversation (the session-end hook of 05 §1.1).
    Conversation(String),
}

/// Everything the model pass needs from outside.
pub struct ModelPass<'a> {
    /// The provider of the light tier, the stronger one for rung 4 of the ladder.
    pub route: Route<'a>,
    /// Waits between attempts.
    pub sleeper: &'a dyn Sleeper,
    /// Randomness of the backoff.
    pub jitter: &'a dyn Jitter,
    /// The owner's time zone, for the calendar month of the budget.
    pub tz: jiff::tz::TimeZone,
}

impl std::fmt::Debug for ModelPass<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModelPass")
            .field("route", &self.route)
            .finish_non_exhaustive()
    }
}

/// Called between two batches with the counters so far; `false` stops the run.
pub type Between<'a> = &'a dyn Fn(&ClassifyStats) -> Result<bool>;

/// What one run of the step works with.
pub struct ClassifyRun<'a> {
    /// Counts tokens (shortening of records, the call wrapper).
    pub tokens: &'a dyn Tokens,
    /// The model pass; `None` runs the rules pass alone (always so in No AI).
    pub model: Option<&'a ModelPass<'a>>,
    /// Which records.
    pub scope: Scope,
    /// The job that drives the run.
    pub job_id: Option<&'a str>,
    /// Records per transaction of the rules pass.
    pub scan_batch: usize,
    /// Stop after this many batches of either pass (the next run continues).
    pub max_batches: usize,
    /// Called after every batch; `false` stops the run.
    pub between: Option<Between<'a>>,
}

impl<'a> ClassifyRun<'a> {
    /// A run to the end over all records.
    #[must_use]
    pub fn new(tokens: &'a dyn Tokens, model: Option<&'a ModelPass<'a>>) -> Self {
        Self {
            tokens,
            model,
            scope: Scope::All,
            job_id: None,
            scan_batch: SCAN_BATCH,
            max_batches: usize::MAX,
            between: None,
        }
    }
}

/// Counters of one run.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct ClassifyStats {
    /// The derivation run; `None` when nothing was written.
    pub run_id: Option<String>,
    /// `no_ai`, `local` or `api`: how the run worked.
    pub mode: String,
    /// Records never classified when the run began.
    pub todo: u64,
    /// Records the rules pass classified.
    pub classified: u64,
    /// Of those, how many each rule decided (`R1` … `R8`; `none` for records no rule matched).
    pub by_rule: BTreeMap<String, u64>,
    /// Of those, records left for a model (`kind_conf < 0.8` or `space_conf < 0.75`).
    pub queued: u64,
    /// Records waiting for a model when the model pass began.
    pub model_todo: u64,
    /// Calls of the wrapper that were answered.
    pub model_calls: u64,
    /// Records a model classified.
    pub answered: u64,
    /// Records a gate kept on this Mac (space access, sealed, a secret): they keep their No-AI result.
    pub held: u64,
    /// Records the retry ladder gave up on: they keep their No-AI result.
    pub failed: u64,
    /// Records the run wrote that have no space at its end (confidence below 0.6, or nothing to go by).
    pub unsorted: u64,
    /// Fields a person had set and the step left alone.
    pub protected: u64,
    /// Inbox cards created.
    pub cards: u64,
    /// Tokens sent.
    pub tokens_in: u64,
    /// Of those, read from the provider's cache.
    pub tokens_cached: u64,
    /// Tokens received.
    pub tokens_out: u64,
    /// Cost in US dollars.
    pub cost_usd: f64,
    /// Why no model was asked: `mode_no_ai` (the owner's mode), `no_provider` (none handed in),
    /// or empty when the model pass ran.
    pub model_pass: String,
    /// The run was stopped from outside between two batches (pause, cancel, batch limit).
    pub stopped: bool,
    /// The budget said no; the rest of the queue waits.
    pub waiting_budget: Option<String>,
    /// The set-up does not allow the model pass (no account for the provider, a remote provider in
    /// local mode).
    pub blocked: Option<String>,
    /// The provider failed; the rest of the queue waits for a retry.
    pub provider_error: Option<String>,
}

/// A record as the step reads it.
#[derive(Debug, Clone)]
struct Rec {
    num: i64,
    id: String,
    conversation_id: Option<String>,
    position: i64,
    speaker: String,
    text: String,
    code_format: bool,
    token_count: i64,
    reaction: Option<String>,
    space_id: Option<String>,
    space_conf: Option<f64>,
    project_id: Option<String>,
    tool: Option<String>,
    kind_by_user: bool,
    from_file: bool,
    conv_project: Option<String>,
    conv_title: Option<String>,
    conv_path: Option<String>,
    links_in: i64,
}

const REC_COLS: &str =
    "r.num, r.id, r.conversation_id, r.position, r.speaker, r.text, r.text_format, \
    r.token_count, r.reaction, r.space_id, r.space_conf, r.project_id, \
    CASE WHEN json_type(r.meta, '$.tool') = 'text' THEN json_extract(r.meta, '$.tool') END, \
    coalesce(json_extract(r.meta, '$.kind_by') = 'user', 0), \
    coalesce(sk.family = 'files', 0), cv.project_id, cv.title, \
    (SELECT p.path FROM projects p WHERE p.id = coalesce(r.project_id, cv.project_id)), \
    (SELECT count(*) FROM links l WHERE l.to_type = 'record' AND l.to_id = r.id)";
const REC_FROM: &str = "FROM records r JOIN sources s ON s.id = r.source_id \
    LEFT JOIN source_kinds sk ON sk.kind = s.kind \
    LEFT JOIN conversations cv ON cv.id = r.conversation_id";
/// A record the step has not written yet: every classified record has an importance annotation of the
/// step (one a person wrote does not count).
const UNCLASSIFIED: &str = "NOT EXISTS (SELECT 1 FROM record_annotations a \
    WHERE a.record_id = r.id AND a.field = 'importance' AND a.created_by <> 'user')";

fn rec_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Rec> {
    Ok(Rec {
        num: r.get(0)?,
        id: r.get(1)?,
        conversation_id: r.get(2)?,
        position: r.get(3)?,
        speaker: r.get(4)?,
        // the echo rule (spec 25 §6): classification never reads a block that came back
        text: crate::echo::blanked(r.get(5)?),
        code_format: r.get::<_, String>(6)? == "code",
        token_count: r.get(7)?,
        reaction: r.get(8)?,
        space_id: r.get(9)?,
        space_conf: r.get(10)?,
        project_id: r.get(11)?,
        tool: r.get(12)?,
        kind_by_user: r.get(13)?,
        from_file: r.get(14)?,
        conv_project: r.get(15)?,
        conv_title: r.get(16)?,
        conv_path: r.get(17)?,
        links_in: r.get(18)?,
    })
}

/// The condition of a scope on `records r`, with its argument at parameter `n`.
fn scope_sql(scope: &Scope, n: u8) -> (String, Option<&str>) {
    match scope {
        Scope::All => (format!("?{n} IS NULL"), None),
        Scope::Conversation(id) => (format!("r.conversation_id = ?{n}"), Some(id.as_str())),
    }
}

fn limit(n: usize) -> i64 {
    i64::try_from(n.max(1)).unwrap_or(i64::MAX)
}

fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// The next records after `after` that were never classified.
fn load_unclassified(conn: &Connection, scope: &Scope, after: i64, n: usize) -> Result<Vec<Rec>> {
    let (filter, arg) = scope_sql(scope, 3);
    let mut st = conn.prepare_cached(&format!(
        "SELECT {REC_COLS} {REC_FROM} WHERE r.num > ?1 AND {AI_READABLE_SQL} AND {UNCLASSIFIED} AND {filter} \
          ORDER BY r.num LIMIT ?2"
    ))?;
    let rows = st.query_map(params![after, limit(n), arg], rec_row)?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// The next records after `after` that wait for a model.
fn load_queue(conn: &Connection, scope: &Scope, after: i64, n: usize) -> Result<Vec<Rec>> {
    let (filter, arg) = scope_sql(scope, 3);
    let mut st = conn.prepare_cached(&format!(
        "SELECT {REC_COLS} {REC_FROM} JOIN classify_queue q ON q.record_id = r.id \
          WHERE q.state = 'pending' AND r.num > ?1 AND {AI_READABLE_SQL} AND {filter} ORDER BY r.num LIMIT ?2"
    ))?;
    let rows = st.query_map(params![after, limit(n), arg], rec_row)?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

fn count_sql(conn: &Connection, scope: &Scope, from_where: &str) -> Result<u64> {
    let (filter, arg) = scope_sql(scope, 1);
    let n: i64 = conn.query_row(
        &format!("SELECT count(*) {from_where} AND {AI_READABLE_SQL} AND {filter}"),
        [arg],
        |r| r.get(0),
    )?;
    Ok(u64::try_from(n).unwrap_or(0))
}

/// Which fields of a record a person set (they are never overwritten).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "one flag per field of a record"
)]
struct Protected {
    kind: bool,
    space: bool,
    project: bool,
    lang: bool,
    importance: bool,
}

fn protected(conn: &Connection, rec: &Rec) -> Result<Protected> {
    let mut p = Protected {
        kind: rec.kind_by_user,
        ..Protected::default()
    };
    let mut st = conn.prepare_cached(
        "SELECT field FROM record_annotations WHERE record_id = ?1 AND created_by = 'user' AND is_current = 1 \
         UNION SELECT field FROM human_overrides WHERE object_type = 'record' AND object_id = ?1",
    )?;
    let mut rows = st.query([&rec.id])?;
    while let Some(row) = rows.next()? {
        match row.get_ref(0)?.as_str().unwrap_or_default() {
            "kind" => p.kind = true,
            "space" => p.space = true,
            "project" => p.project = true,
            "lang" => p.lang = true,
            "importance" => p.importance = true,
            _ => {}
        }
    }
    Ok(p)
}

/// The space of a record's conversation, and whether a person set it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ConvSpace {
    id: String,
    human: bool,
}

/// The space the surroundings of a record point to (§4.2 "space per rule"): the conversation's space,
/// else the space of its project, else the space most of the conversation's surely placed records are
/// in. `human` is true when a person set it — a row in `human_overrides` for the conversation or the
/// project, or a project the person created.
fn conversation_space(conn: &Connection, rec: &Rec) -> Result<Option<ConvSpace>> {
    if let Some(conversation) = &rec.conversation_id {
        let found: Option<(Option<String>, bool)> = conn
            .prepare_cached(
                "SELECT c.space_id, EXISTS (SELECT 1 FROM human_overrides h WHERE h.object_type = 'conversation' \
                   AND h.object_id = c.id AND h.field = 'space') FROM conversations c WHERE c.id = ?1",
            )?
            .query_row([conversation], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        if let Some((Some(id), human)) = found {
            return Ok(Some(ConvSpace { id, human }));
        }
    }
    if let Some(project) = rec.project_id.as_ref().or(rec.conv_project.as_ref()) {
        let found: Option<(Option<String>, bool)> = conn
            .prepare_cached(
                "SELECT p.space_id, p.created_by = 'user' OR EXISTS (SELECT 1 FROM human_overrides h \
                   WHERE h.object_type = 'project' AND h.object_id = p.id AND h.field = 'space') \
                   FROM projects p WHERE p.id = ?1",
            )?
            .query_row([project], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        if let Some((Some(id), human)) = found {
            return Ok(Some(ConvSpace { id, human }));
        }
    }
    let Some(conversation) = &rec.conversation_id else {
        return Ok(None);
    };
    let majority: Option<String> = conn
        .prepare_cached(
            "SELECT space_id FROM records WHERE conversation_id = ?1 AND space_id IS NOT NULL \
               AND space_conf >= ?2 AND is_current = 1 AND hidden = 0 AND id <> ?3 \
              GROUP BY space_id ORDER BY count(*) DESC, space_id LIMIT 1",
        )?
        .query_row(params![conversation, ASK_BELOW, rec.id], |r| r.get(0))
        .optional()?;
    Ok(majority.map(|id| ConvSpace { id, human: false }))
}

/// The language of the nearest earlier record of the conversation that has one.
fn conversation_lang(conn: &Connection, rec: &Rec) -> Result<Option<String>> {
    let Some(conversation) = &rec.conversation_id else {
        return Ok(None);
    };
    Ok(conn
        .prepare_cached(
            "SELECT lang FROM records WHERE conversation_id = ?1 AND lang IS NOT NULL AND position <= ?2 \
               AND id <> ?3 ORDER BY position DESC, num DESC LIMIT 1",
        )?
        .query_row(params![conversation, rec.position, rec.id], |r| r.get(0))
        .optional()?)
}

/// What is the same for every record of a run.
struct Ctx {
    spaces: Vec<SpaceInfo>,
    prior: KeywordPrior,
    centroids: Option<Centroids>,
    /// Names of other people the record knows (entities of type person): the gate replaces them.
    persons: Vec<String>,
}

impl Ctx {
    fn load(conn: &Connection, now: i64) -> Result<Self> {
        let spaces = space::load_spaces(conn)?;
        let centroids = match active_set(conn)? {
            Some(set) => Some(Centroids::load(conn, set.id, now)?),
            None => None,
        };
        let persons = {
            let mut st = conn.prepare(
                "SELECT e.name FROM entities e WHERE e.type = 'person' AND e.is_self = 0 AND e.status = 'active' \
                 UNION SELECT a.alias FROM entity_aliases a JOIN entities e ON e.id = a.entity_id \
                  WHERE e.type = 'person' AND e.is_self = 0 AND e.status = 'active'",
            )?;
            let rows = st.query_map([], |r| r.get(0))?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        Ok(Self {
            prior: KeywordPrior::new(&spaces),
            spaces,
            centroids,
            persons,
        })
    }
}

/// What the step decided for one record.
#[derive(Debug, Clone)]
struct Decision {
    rule: Option<RuleHit>,
    kind: Option<(&'static str, f64, By)>,
    space: Option<Assigned>,
    project: Option<Assigned>,
    lang: Option<(String, By)>,
    importance: (f64, By),
    vector: Option<Vec<f32>>,
    conv_space: Option<String>,
    protected: Protected,
}

fn importance_of(rec: &Rec, kind: Option<&str>, llm: Option<f64>) -> f64 {
    rules::importance(&ImportanceInput {
        llm,
        kind,
        speaker: &rec.speaker,
        token_count: rec.token_count,
        links_in: rec.links_in,
        reaction: rec.reaction.as_deref(),
    })
}

/// The No-AI decision for one record: rules, space by rule / kNN / keyword prior / conversation,
/// project from the conversation, language, importance.
fn decide(conn: &Connection, ctx: &Ctx, rec: &Rec) -> Result<Decision> {
    let rule = rules::apply(&RuleInput {
        speaker: &rec.speaker,
        text: &rec.text,
        from_file: rec.from_file,
        tool_edit: rec.tool.as_deref().is_some_and(rules::is_edit_tool),
        code_format: rec.code_format,
    });
    let vector = match &ctx.centroids {
        Some(c) => space::record_vector(conn, c.set_id, &rec.id)?,
        None => None,
    };
    let around = conversation_space(conn, rec)?;
    let guess = |g: space::Guess| Assigned {
        id: g.space_id,
        conf: g.conf,
        by: By::Rules,
        fixed: false,
    };
    let space = match &around {
        Some(c) if c.human => Some(Assigned {
            id: c.id.clone(),
            conf: 1.0,
            by: By::Rules,
            fixed: true,
        }),
        _ => vector
            .as_ref()
            .and_then(|v| ctx.centroids.as_ref().and_then(|c| c.knn(v)))
            .or_else(|| ctx.prior.guess(&rec.text))
            .map(guess)
            .or_else(|| {
                around.as_ref().map(|c| Assigned {
                    id: c.id.clone(),
                    conf: CONVERSATION_CONF,
                    by: By::Rules,
                    fixed: false,
                })
            }),
    };
    let project = rec
        .project_id
        .as_ref()
        .or(rec.conv_project.as_ref())
        .map(|id| Assigned {
            id: id.clone(),
            conf: 1.0,
            by: By::Rules,
            fixed: true,
        });
    let lang = match lang::detect(&rec.text) {
        Some(l) => Some(l.to_string()),
        None => conversation_lang(conn, rec)?,
    };
    let kind = rule.map(|h| (h.kind, h.conf, By::Rules));
    Ok(Decision {
        importance: (importance_of(rec, kind.map(|k| k.0), None), By::Rules),
        rule,
        kind,
        space,
        project,
        lang: lang.map(|l| (l, By::Rules)),
        vector,
        conv_space: around.map(|c| c.id),
        protected: protected(conn, rec)?,
    })
}

/// Does the record still need a model, given what a person already set?
fn wants_model(d: &Decision) -> bool {
    let kind_conf = if d.protected.kind {
        Some(1.0)
    } else {
        d.kind.map(|k| k.1)
    };
    let fixed = Assigned {
        id: String::new(),
        conf: 1.0,
        by: By::Rules,
        fixed: true,
    };
    let space = if d.protected.space {
        Some(&fixed)
    } else {
        d.space.as_ref()
    };
    needs_model(kind_conf, space)
}

/// What happens to the record's row in `classify_queue` when it is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Queue {
    /// Rules pass: note it for a model when the rules left it open.
    NoteIfOpen,
    /// Model pass: a model answered.
    Answered,
}

/// The state of one run: its derivation run (opened with the first write) and its counters.
struct Session<'a> {
    clock: &'a dyn Clock,
    job_id: Option<&'a str>,
    mode: Mode,
    provider: Option<(String, String)>,
    scope: Value,
    run_id: Option<String>,
    written: u64,
    /// Centroid changes of the current batch: (add?, space, vector).
    ops: Vec<(bool, String, Vec<f32>)>,
}

impl Session<'_> {
    fn run_id(&mut self, conn: &Connection) -> Result<String> {
        if let Some(id) = &self.run_id {
            return Ok(id.clone());
        }
        let model = self.mode != Mode::NoAi;
        let id = derive::start(
            conn,
            &RunSpec {
                step: STEP,
                agent: AGENT,
                mode: self.mode,
                provider: self.provider.as_ref().map(|p| p.0.as_str()),
                model: self.provider.as_ref().map(|p| p.1.as_str()),
                prompt_version: Some(if model {
                    prompt::PROMPT_VERSION
                } else {
                    prompt::RULES_VERSION
                }),
                schema_version: model.then_some(prompt::SCHEMA_VERSION),
                scope: self.scope.clone(),
                job_id: self.job_id,
            },
            self.clock.now_ms(),
        )?;
        self.run_id = Some(id.clone());
        Ok(id)
    }
}

/// One annotation row; `current` is false next to a value a person set ("AI would say …").
#[allow(clippy::too_many_arguments, reason = "one argument per column")]
fn annotate(
    conn: &Connection,
    record: &str,
    field: &str,
    value: &str,
    confidence: Option<f64>,
    by: By,
    run_id: &str,
    at: i64,
    current: bool,
) -> Result<()> {
    if current {
        conn.prepare_cached(
            "UPDATE record_annotations SET is_current = 0 WHERE record_id = ?1 AND field = ?2 AND is_current = 1",
        )?
        .execute(params![record, field])?;
    }
    conn.prepare_cached(
        "INSERT INTO record_annotations(record_id, field, value, confidence, run_id, created_by, created_at, is_current) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?
    .execute(params![
        record,
        field,
        value,
        confidence.map(|c| c.clamp(0.0, 1.0)),
        run_id,
        by.as_str(),
        at,
        current
    ])?;
    Ok(())
}

/// Write one record's classification: annotations with the run, the mirror in `records` for every
/// field no person set, the queue row, the centroid change. Returns the number of annotation rows.
#[allow(
    clippy::too_many_lines,
    reason = "the five fields are written one after the other"
)]
fn store(
    conn: &Connection,
    session: &mut Session<'_>,
    stats: &mut ClassifyStats,
    rec: &Rec,
    d: &Decision,
    queue: Queue,
) -> Result<()> {
    let run_id = session.run_id(conn)?;
    let now = session.clock.now_ms();
    // the key of an annotation is (record, field, moment): never the same moment twice
    let last: i64 = conn
        .prepare_cached(
            "SELECT coalesce(max(created_at), 0) FROM record_annotations WHERE record_id = ?1",
        )?
        .query_row([&rec.id], |r| r.get(0))?;
    let at = now.max(last + 1);
    let p = d.protected;
    let mut rows = 0u64;
    let mut kept = 0u64;
    if let Some((kind, conf, by)) = d.kind {
        annotate(
            conn,
            &rec.id,
            "kind",
            kind,
            Some(conf),
            by,
            &run_id,
            at,
            !p.kind,
        )?;
        rows += 1;
        if p.kind {
            kept += 1;
        } else {
            conn.prepare_cached(
                "UPDATE records SET kind = ?2, kind_conf = ?3, meta = json_set(meta, '$.kind_by', ?4) WHERE id = ?1",
            )?
            .execute(params![rec.id, kind, conf.clamp(0.0, 1.0), by.as_str()])?;
        }
    }
    let mut assigned_space: Option<(String, f64)> = rec.space_id.clone().zip(rec.space_conf);
    if let Some(a) = &d.space {
        annotate(
            conn,
            &rec.id,
            "space",
            &a.id,
            Some(a.conf),
            a.by,
            &run_id,
            at,
            !p.space,
        )?;
        rows += 1;
        if p.space {
            kept += 1;
        } else {
            // §4.4: below 0.6 the space is not mirrored, the record stays Unsorted
            let mirror = (a.conf >= UNSORTED_BELOW).then(|| (a.id.clone(), a.conf.clamp(0.0, 1.0)));
            conn.prepare_cached("UPDATE records SET space_id = ?2, space_conf = ?3 WHERE id = ?1")?
                .execute(params![
                    rec.id,
                    mirror.as_ref().map(|m| m.0.as_str()),
                    mirror.as_ref().map(|m| m.1)
                ])?;
            conn.prepare_cached("UPDATE chunks SET space_id = ?2 WHERE record_id = ?1")?
                .execute(params![rec.id, mirror.as_ref().map(|m| m.0.as_str())])?;
            assigned_space = mirror;
        }
    }
    if let Some(a) = &d.project {
        annotate(
            conn,
            &rec.id,
            "project",
            &a.id,
            Some(a.conf),
            a.by,
            &run_id,
            at,
            !p.project,
        )?;
        rows += 1;
        if p.project {
            kept += 1;
        } else if a.conf >= UNSORTED_BELOW {
            conn.prepare_cached("UPDATE records SET project_id = ?2 WHERE id = ?1")?
                .execute(params![rec.id, a.id])?;
        }
    }
    if let Some((l, by)) = &d.lang {
        annotate(conn, &rec.id, "lang", l, None, *by, &run_id, at, !p.lang)?;
        rows += 1;
        if p.lang {
            kept += 1;
        } else {
            conn.prepare_cached("UPDATE records SET lang = ?2 WHERE id = ?1")?
                .execute(params![rec.id, l])?;
        }
    }
    let (importance, by) = d.importance;
    annotate(
        conn,
        &rec.id,
        "importance",
        &format!("{importance:.4}"),
        None,
        by,
        &run_id,
        at,
        !p.importance,
    )?;
    rows += 1;
    if p.importance {
        kept += 1;
    } else {
        conn.prepare_cached("UPDATE records SET importance = ?2 WHERE id = ?1")?
            .execute(params![rec.id, importance])?;
    }
    match queue {
        Queue::NoteIfOpen if wants_model(d) => {
            conn.prepare_cached(
                "INSERT OR IGNORE INTO classify_queue(record_id, state, updated_at) VALUES (?1, 'pending', ?2)",
            )?
            .execute(params![rec.id, now])?;
            stats.queued += 1;
        }
        Queue::NoteIfOpen => {}
        Queue::Answered => {
            conn.prepare_cached("DELETE FROM classify_queue WHERE record_id = ?1")?
                .execute([&rec.id])?;
        }
    }
    // the centroid of a space follows its confident records
    let member =
        |s: Option<(&String, f64)>| s.filter(|s| s.1 >= space::CONFIDENT).map(|s| s.0.clone());
    let (before, after) = (
        member(rec.space_id.as_ref().zip(rec.space_conf)),
        member(assigned_space.as_ref().map(|s| (&s.0, s.1))),
    );
    if before != after {
        if let Some(v) = &d.vector {
            if let Some(s) = before {
                session.ops.push((false, s, v.clone()));
            }
            if let Some(s) = after {
                session.ops.push((true, s, v.clone()));
            }
        }
    }
    session.written += rows;
    stats.protected += kept;
    Ok(())
}

/// Apply the centroid changes of a batch and store them.
fn update_centroids(conn: &Connection, ctx: &mut Ctx, session: &mut Session<'_>) -> Result<()> {
    let ops = std::mem::take(&mut session.ops);
    let Some(c) = ctx.centroids.as_mut() else {
        return Ok(());
    };
    for (add, space, v) in ops {
        if add {
            c.add(&space, &v);
        } else {
            c.remove(&space, &v);
        }
    }
    c.save(conn, session.clock.now_ms())
}

fn set_queue(conn: &Connection, record: &str, state: &str, reason: &str, now: i64) -> Result<()> {
    conn.prepare_cached(
        "UPDATE classify_queue SET state = ?2, reason = ?3, updated_at = ?4 WHERE record_id = ?1",
    )?
    .execute(params![record, state, reason, now])?;
    Ok(())
}

/// Put `held` or `failed` records back in line for the model pass (after a change of provider, of a
/// space's access, or on the owner's "Retry"). Returns how many.
pub fn retry(conn: &Connection, state: &str, now: i64) -> Result<usize> {
    Ok(conn.execute(
        "UPDATE classify_queue SET state = 'pending', reason = NULL, updated_at = ?2 \
          WHERE state = ?1 AND state IN ('held', 'failed')",
        params![state, now],
    )?)
}

/// The Inbox cards of §4.4 for one field: every conversation in which this run left an assignment
/// between 0.6 and 0.75 gets one card — if the conversation as a whole is below 0.75 and was never
/// asked about before. A record without a conversation gets its own card.
fn cards(conn: &Connection, run_id: &str, field: &str, kind: &str, now: i64) -> Result<u64> {
    let unsure: Vec<(Option<String>, String)> = {
        let mut st = conn.prepare(
            "SELECT r.conversation_id, min(r.id) FROM record_annotations a JOIN records r ON r.id = a.record_id \
              WHERE a.run_id = ?1 AND a.field = ?2 AND a.is_current = 1 AND a.confidence >= ?3 AND a.confidence < ?4 \
              GROUP BY coalesce(r.conversation_id, r.id) ORDER BY min(r.num)",
        )?;
        let rows = st.query_map(params![run_id, field, UNSORTED_BELOW, ASK_BELOW], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let table = if field == "space" {
        "spaces"
    } else {
        "projects"
    };
    let mut made = 0;
    for (conv, record) in unsure {
        let (object_type, object_id) = match &conv {
            Some(c) => ("conversation", c.as_str()),
            None => ("record", record.as_str()),
        };
        let asked: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM inbox_items WHERE kind = ?1 AND object_type = ?2 AND object_id = ?3)",
            params![kind, object_type, object_id],
            |r| r.get(0),
        )?;
        if asked {
            continue;
        }
        // the conversation as a whole: the mean confidence of everything assigned in it
        let scope = "(r.conversation_id = ?1 OR (?1 IS NULL AND r.id = ?2)) AND a.field = ?3 AND a.is_current = 1 \
                     AND r.is_current = 1 AND r.hidden = 0";
        let mean: Option<f64> = conn.query_row(
            &format!(
                "SELECT avg(a.confidence) FROM record_annotations a JOIN records r ON r.id = a.record_id \
                  WHERE {scope} AND a.confidence >= ?4"
            ),
            params![conv, record, field, UNSORTED_BELOW],
            |r| r.get(0),
        )?;
        let Some(mean) = mean.filter(|m| *m < ASK_BELOW) else {
            continue;
        };
        // what to ask about: the value most of the unsure records carry
        let (value, n): (String, i64) = conn.query_row(
            &format!(
                "SELECT a.value, count(*) FROM record_annotations a JOIN records r ON r.id = a.record_id \
                  WHERE {scope} AND a.confidence >= ?4 AND a.confidence < ?5 \
                  GROUP BY a.value ORDER BY count(*) DESC, a.value LIMIT 1"
            ),
            params![conv, record, field, UNSORTED_BELOW, ASK_BELOW],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let name: Option<String> = conn
            .query_row(
                &format!("SELECT name FROM {table} WHERE id = ?1"),
                [&value],
                |r| r.get(0),
            )
            .optional()?;
        let Some(name) = name else { continue };
        let payload = json!({
            "question": format!("Is this {name}?"),
            "field": field,
            "value": value,
            "name": name,
            "conversation_id": conv,
            "record_id": record,
            "records": n,
            "mean_conf": (mean * 1000.0).round() / 1000.0,
            "run_id": run_id,
        });
        conn.execute(
            "INSERT INTO inbox_items(id, kind, object_type, object_id, payload_json, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                ids::new_id("inb"),
                kind,
                object_type,
                object_id,
                payload.to_string(),
                now
            ],
        )?;
        made += 1;
    }
    Ok(made)
}

/// The rules pass: every record never classified, in batches of one transaction each.
fn rules_pass(
    db: &Db,
    run: &ClassifyRun<'_>,
    ctx: &mut Ctx,
    session: &mut Session<'_>,
    stats: &mut ClassifyStats,
    rounds: &mut usize,
) -> Result<bool> {
    let mut after = 0;
    loop {
        if *rounds >= run.max_batches {
            stats.stopped = true;
            return Ok(false);
        }
        *rounds += 1;
        {
            let mut w = db.writer();
            let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let recs = load_unclassified(&tx, &run.scope, after, run.scan_batch)?;
            let Some(last) = recs.last().map(|r| r.num) else {
                return Ok(true);
            };
            for rec in &recs {
                let d = decide(&tx, ctx, rec)?;
                store(&tx, session, stats, rec, &d, Queue::NoteIfOpen)?;
                stats.classified += 1;
                let rule = d
                    .rule
                    .map_or_else(|| "none".to_string(), |h| format!("{:?}", h.rule));
                *stats.by_rule.entry(rule).or_insert(0) += 1;
            }
            update_centroids(&tx, ctx, session)?;
            tx.commit()?;
            after = last;
        }
        if let Some(between) = run.between {
            if !between(stats)? {
                stats.stopped = true;
                return Ok(false);
            }
        }
    }
}

/// One record of a call: what the rules said, and what is sent.
struct Sent {
    rec: Rec,
    decision: Decision,
}

/// The value of a nullable name field of an answer item, mapped to an id.
fn named(item: &Value, field: &str, names: &HashMap<String, String>) -> Option<(String, f64)> {
    let name = item.get(field)?.as_str()?;
    let id = names.get(&name.trim().to_lowercase())?;
    let conf = item
        .get(format!("{field}_conf"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    Some((id.clone(), conf.clamp(0.0, 1.0)))
}

/// The step's own check of a schema-valid answer: spaces and projects must be ones the context named,
/// and no record may be answered twice.
fn semantic_errors(
    value: &Value,
    spaces: &HashMap<String, String>,
    projects: &HashMap<String, String>,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for item in value
        .get("items")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
    {
        let handle = item.get("r").and_then(Value::as_str).unwrap_or("?");
        if !seen.insert(handle.to_string()) {
            out.push(format!("{handle} is answered more than once"));
        }
        for (field, names) in [("space", spaces), ("project", projects)] {
            if let Some(name) = item.get(field).and_then(Value::as_str) {
                if !names.contains_key(&name.trim().to_lowercase()) {
                    out.push(format!(
                        "{handle}: {field} \"{name}\" is not one of the {field}s in <context>; use one of them or null"
                    ));
                }
            }
        }
    }
    out
}

/// The spaces a target may hear about: a remote model only those open to it, a local one all but the
/// ones closed to any model; sealed spaces never.
fn listed_spaces(spaces: &[SpaceInfo], target: Target) -> Vec<SpaceInfo> {
    spaces
        .iter()
        .filter(|s| !s.sealed && AiAccess::parse(&s.ai_access).allows(target))
        .cloned()
        .collect()
}

fn load_projects(
    conn: &Connection,
    spaces: &[SpaceInfo],
    target: Target,
) -> Result<Vec<ProjectInfo>> {
    let mut st = conn.prepare(
        "SELECT id, name, space_id, description FROM projects WHERE status IN ('active', 'paused') \
          ORDER BY coalesce(last_active, created_at) DESC, name LIMIT ?1",
    )?;
    let rows = st.query_map([limit(MAX_PROJECTS)], |r| {
        Ok(ProjectInfo {
            id: r.get(0)?,
            name: r.get(1)?,
            space_id: r.get(2)?,
            description: r.get(3)?,
        })
    })?;
    let all: Vec<ProjectInfo> = rows.collect::<std::result::Result<_, _>>()?;
    // a project in a space the target may not hear about is not named either; a remote model only
    // hears of projects that are in a space at all
    Ok(all
        .into_iter()
        .filter(|p| match &p.space_id {
            Some(id) => spaces.iter().any(|s| &s.id == id),
            None => target == Target::Local,
        })
        .collect())
}

/// What one call of the model pass did.
enum CallEnd {
    /// Go on with the next batch.
    Next,
    /// Stop the pass (budget, set-up, provider failure — the reason is in the counters).
    Stop,
}

/// The model pass: the queue in calls of 40 (API) or 15 (local) records.
#[allow(
    clippy::too_many_lines,
    reason = "one call from the queue to the stored answer"
)]
fn model_call(
    conn: &Connection,
    run: &ClassifyRun<'_>,
    model: &ModelPass<'_>,
    ctx: &mut Ctx,
    session: &mut Session<'_>,
    stats: &mut ClassifyStats,
    recs: Vec<Rec>,
) -> Result<CallEnd> {
    let target = if model.route.provider.is_remote() {
        Target::Remote
    } else {
        Target::Local
    };
    let now = session.clock.now_ms();
    // what the rules say now (centroids may have moved since the rules pass)
    let mut sent: Vec<Sent> = Vec::with_capacity(recs.len());
    let mut sources: Vec<SourceRecord> = Vec::with_capacity(recs.len());
    for rec in recs {
        let decision = decide(conn, ctx, &rec)?;
        let Some(mut source) =
            SourceRecord::load(conn, &[rec.id.as_str()], AiAccess::LocalOnly)?.pop()
        else {
            continue;
        };
        // the gate judges by the space the record is surely in — the one a person gave it, else the
        // step's own when it is sure; a record without one counts as `local_only` (04 §5, D-047)
        let sure = if decision.protected.space {
            rec.space_id.as_deref()
        } else {
            sure_space(&decision)
        }
        .and_then(|id| ctx.spaces.iter().find(|s| s.id == id));
        source.space_id = sure.map(|s| s.id.clone());
        source.access = sure.map_or(AiAccess::LocalOnly, |s| AiAccess::parse(&s.ai_access));
        source.space_sealed = sure.is_some_and(|s| s.sealed);
        let why = if let Some(w) = source.visible() {
            Some(w)
        } else if !source.access.allows(target) {
            Some(Withheld::SpaceAccess)
        } else if source.sealed_for(target) {
            Some(Withheld::Sealed)
        } else {
            None
        };
        if let Some(why) = why {
            set_queue(conn, &rec.id, "held", &format!("{why:?}"), now)?;
            stats.held += 1;
            continue;
        }
        source.text = prompt::shorten(&source.text, run.tokens);
        sources.push(source);
        sent.push(Sent { rec, decision });
    }
    if sent.is_empty() {
        return Ok(CallEnd::Next);
    }
    // context: spaces, projects, and what is known about each conversation
    let spaces = listed_spaces(&ctx.spaces, target);
    let projects = load_projects(conn, &spaces, target)?;
    let space_names: HashMap<String, String> = spaces
        .iter()
        .map(|s| (s.name.trim().to_lowercase(), s.id.clone()))
        .collect();
    let project_names: HashMap<String, String> = projects
        .iter()
        .map(|p| (p.name.trim().to_lowercase(), p.id.clone()))
        .collect();
    let mut convs: Vec<ConvContext> = Vec::new();
    let mut conv_ids: Vec<Option<&str>> = Vec::new();
    for (i, s) in sent.iter().enumerate() {
        let conversation = s.rec.conversation_id.as_deref();
        if let (Some(last), Some(id)) = (convs.last_mut(), conversation) {
            if conv_ids.last().copied().flatten() == Some(id) {
                last.end = i + 1;
                continue;
            }
        }
        conv_ids.push(conversation);
        // title and project path are words of the conversation as a whole: they travel only when the
        // conversation is known to be in a space this target may hear about
        let open = s
            .decision
            .conv_space
            .as_ref()
            .and_then(|id| spaces.iter().find(|sp| &sp.id == id));
        convs.push(ConvContext {
            first: i,
            end: i + 1,
            title: open.and(s.rec.conv_title.clone()),
            path: open.and(s.rec.conv_path.clone()),
            space: open.map(|sp| sp.name.clone()),
        });
    }
    let several = convs.len() > 1;
    let context = prompt::context(&spaces, &projects, &convs);
    let schema = prompt::schema()?;
    let semantic = |v: &Value| semantic_errors(v, &space_names, &project_names);
    let run_id = session.run_id(conn)?;
    let mut spec = CallSpec::new(
        STEP,
        prompt::PROMPT_VERSION,
        prompt::SCHEMA_VERSION,
        prompt::SYSTEM_PROMPT,
        &schema,
        &sources,
    );
    spec.context = Some(&context);
    spec.known_persons = &ctx.persons;
    spec.mixing = Mixing::Filter;
    spec.run_id = Some(&run_id);
    spec.job_id = session.job_id;
    spec.semantic = Some(&semantic);
    let llm = Llm {
        conn,
        clock: session.clock,
        tok: run.tokens,
        sleeper: model.sleeper,
        jitter: model.jitter,
        tz: model.tz.clone(),
    };
    let result = match llm.call(&spec, &model.route)? {
        Outcome::Answered(r) => r,
        Outcome::Refused(Refusal::Budget(b)) => {
            stats.waiting_budget = Some(b.to_string());
            return Ok(CallEnd::Stop);
        }
        Outcome::Refused(
            r @ (Refusal::ModeNoAi | Refusal::ModeLocalOnly | Refusal::ProviderNotChosen { .. }),
        ) => {
            stats.blocked = Some(r.to_string());
            return Ok(CallEnd::Stop);
        }
        Outcome::Refused(r) => {
            // a gate keeps this batch here: the records keep their No-AI result
            for s in &sent {
                set_queue(conn, &s.rec.id, "held", &r.to_string(), now)?;
            }
            stats.held += count(sent.len());
            return Ok(CallEnd::Next);
        }
    };
    stats.model_calls += 1;
    stats.tokens_in += result.usage.tokens_in;
    stats.tokens_cached += result.usage.tokens_cached;
    stats.tokens_out += result.usage.tokens_out;
    stats.cost_usd += result.cost;
    let by_id: HashMap<&str, usize> = sent
        .iter()
        .enumerate()
        .map(|(i, s)| (s.rec.id.as_str(), i))
        .collect();
    let tx = conn.unchecked_transaction()?;
    let mut done: HashSet<usize> = HashSet::new();
    for part in &result.parts {
        for item in part
            .value
            .get("items")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
        {
            let Some(i) = item
                .get("record_id")
                .and_then(Value::as_str)
                .and_then(|id| by_id.get(id).copied())
            else {
                continue;
            };
            let Some(kind) = item
                .get("kind")
                .and_then(Value::as_str)
                .and_then(prompt::kind_name)
            else {
                continue;
            };
            if !done.insert(i) {
                continue;
            }
            let s = &sent[i];
            // with several conversations in one call the context names records by handle: trust the
            // model's space only when the record travelled under the handle the context used
            let aligned =
                !several || part.record_id(&format!("r{}", i + 1)) == Some(s.rec.id.as_str());
            let kind_conf = item
                .get("kind_conf")
                .and_then(Value::as_f64)
                .unwrap_or(0.0)
                .clamp(0.0, 1.0);
            let (kind, kind_conf, kind_by) = merge_kind(s.decision.rule.as_ref(), kind, kind_conf);
            let model_space = named(item, "space", &space_names).filter(|_| aligned);
            let model_project = named(item, "project", &project_names).filter(|_| aligned);
            let mut d = s.decision.clone();
            d.kind = Some((kind, kind_conf, kind_by));
            d.space = merge_assigned(
                d.space.take(),
                model_space.as_ref().map(|m| (m.0.as_str(), m.1)),
            );
            d.project = merge_assigned(
                d.project.take(),
                model_project.as_ref().map(|m| (m.0.as_str(), m.1)),
            );
            if let Some(l) = item.get("lang").and_then(Value::as_str) {
                d.lang = Some((l.to_string(), By::Ai));
            }
            let importance = item.get("importance").and_then(Value::as_f64);
            d.importance = (importance_of(&s.rec, Some(kind), importance), By::Ai);
            store(&tx, session, stats, &s.rec, &d, Queue::Answered)?;
            stats.answered += 1;
        }
    }
    let mut end = CallEnd::Next;
    for f in &result.fallback {
        match &f.kind {
            FallbackKind::Budget(b) => {
                stats.waiting_budget = Some(b.to_string());
                end = CallEnd::Stop;
            }
            FallbackKind::Provider(msg) => {
                stats.provider_error = Some(msg.clone());
                end = CallEnd::Stop;
            }
            FallbackKind::Invalid(_) | FallbackKind::Declined | FallbackKind::TooLarge => {
                let reason = match &f.kind {
                    FallbackKind::Invalid(_) => "invalid",
                    FallbackKind::Declined => "declined",
                    _ => "too_large",
                };
                for id in &f.record_ids {
                    if let Some(i) = by_id.get(id.as_str()).copied() {
                        if done.insert(i) {
                            set_queue(&tx, id, "failed", reason, now)?;
                            stats.failed += 1;
                        }
                    }
                }
            }
        }
    }
    for (id, why) in &result.withheld {
        if let Some(i) = by_id.get(id.as_str()).copied() {
            if done.insert(i) {
                set_queue(&tx, id, "held", &format!("{why:?}"), now)?;
                stats.held += 1;
            }
        }
    }
    if matches!(end, CallEnd::Next) {
        // sent, but the model left it out: no second try
        for (i, s) in sent.iter().enumerate() {
            if done.insert(i) {
                set_queue(&tx, &s.rec.id, "failed", "no_item", now)?;
                stats.failed += 1;
            }
        }
    }
    update_centroids(&tx, ctx, session)?;
    tx.commit()?;
    Ok(end)
}

/// The space a record is surely in (for the send gate): what a person set, or a guess of at least 0.75.
fn sure_space(d: &Decision) -> Option<&str> {
    d.space
        .as_ref()
        .filter(|a| a.fixed || a.conf >= ASK_BELOW)
        .map(|a| a.id.as_str())
}

fn model_pass(
    db: &Db,
    run: &ClassifyRun<'_>,
    model: &ModelPass<'_>,
    ctx: &mut Ctx,
    session: &mut Session<'_>,
    stats: &mut ClassifyStats,
    rounds: &mut usize,
) -> Result<()> {
    let batch = crate::llm::steps::limits(STEP).map_or(15, |l| l.batch(session.mode));
    let batch = usize::try_from(batch).unwrap_or(15).max(1);
    {
        let w = db.writer();
        stats.model_todo = count_sql(
            &w,
            &run.scope,
            "FROM records r JOIN classify_queue q ON q.record_id = r.id WHERE q.state = 'pending'",
        )?;
    }
    let mut after = 0;
    loop {
        if *rounds >= run.max_batches {
            stats.stopped = true;
            return Ok(());
        }
        *rounds += 1;
        let end = {
            // the call wrapper works on a connection: the writer is held for the length of one call
            let w = db.writer();
            let recs = load_queue(&w, &run.scope, after, batch)?;
            let Some(last) = recs.last().map(|r| r.num) else {
                return Ok(());
            };
            after = last;
            model_call(&w, run, model, ctx, session, stats, recs)?
        };
        if matches!(end, CallEnd::Stop) {
            return Ok(());
        }
        if let Some(between) = run.between {
            if !between(stats)? {
                stats.stopped = true;
                return Ok(());
            }
        }
    }
}

/// Close a run: the Inbox questions of what it left between 0.6 and 0.75, then its counters.
fn close_run(
    db: &Db,
    clock: &dyn Clock,
    job_id: Option<&str>,
    session: &Session<'_>,
    stats: &mut ClassifyStats,
    run_id: &str,
) -> Result<()> {
    let mut w = db.writer();
    let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let now = clock.now_ms();
    stats.cards = cards(&tx, run_id, "space", CARD_SPACE, now)?
        + cards(&tx, run_id, "project", CARD_PROJECT, now)?;
    let unsorted: i64 = tx.query_row(
        "SELECT count(*) FROM records r WHERE r.space_id IS NULL AND EXISTS \
           (SELECT 1 FROM record_annotations a WHERE a.record_id = r.id AND a.run_id = ?1)",
        [run_id],
        |r| r.get(0),
    )?;
    stats.unsorted = u64::try_from(unsorted).unwrap_or(0);
    let totals = RunTotals {
        input_count: stats.classified + stats.answered,
        output_count: session.written,
        tokens_in: stats.tokens_in,
        tokens_cached: stats.tokens_cached,
        tokens_out: stats.tokens_out,
        cost_usd: stats.cost_usd,
    };
    let cancelled = match job_id {
        Some(id) => jobs::status(&tx, id)? == "cancelled",
        None => false,
    };
    let outcome = if cancelled {
        RunStatus::Cancelled
    } else if stats.stopped
        || stats.failed > 0
        || stats.waiting_budget.is_some()
        || stats.blocked.is_some()
        || stats.provider_error.is_some()
    {
        RunStatus::Partial
    } else {
        RunStatus::Ok
    };
    derive::finish(&tx, run_id, &totals, outcome, now)?;
    tx.commit()?;
    Ok(())
}

/// Run the classify step: the rules pass over every record never classified, then — when the mode
/// allows a model and one is handed in — the model pass over what the rules left open. Safe to stop
/// anywhere and to call again; a second call finds nothing to do.
pub fn classify_pending(
    db: &Db,
    clock: &dyn Clock,
    run: &ClassifyRun<'_>,
) -> Result<ClassifyStats> {
    let mut stats = ClassifyStats::default();
    let (step_mode, mut ctx) = {
        let w = db.writer();
        stats.todo = count_sql(
            &w,
            &run.scope,
            &format!("FROM records r WHERE {UNCLASSIFIED}"),
        )?;
        (
            MemorySettings::load(&w)?.step_mode(STEP),
            Ctx::load(&w, clock.now_ms())?,
        )
    };
    // which mode the run works in: the owner's mode, and only with a provider that fits it
    let model = match (step_mode, run.model) {
        (Mode::NoAi, _) => {
            stats.model_pass = "mode_no_ai".into();
            None
        }
        (_, None) => {
            stats.model_pass = "no_provider".into();
            None
        }
        (Mode::Local, Some(m)) if m.route.provider.is_remote() => {
            stats.blocked = Some(Refusal::ModeLocalOnly.to_string());
            None
        }
        (_, Some(m)) => Some(m),
    };
    let mode = match model {
        None => Mode::NoAi,
        Some(m) if m.route.provider.is_remote() => Mode::Api,
        Some(_) => Mode::Local,
    };
    stats.mode = mode.as_str().to_string();
    let mut session = Session {
        clock,
        job_id: run.job_id,
        mode,
        provider: model.map(|m| {
            (
                m.route.provider.name().to_string(),
                m.route.provider.model().to_string(),
            )
        }),
        scope: match &run.scope {
            Scope::All => json!({}),
            Scope::Conversation(id) => json!({ "conversation": id }),
        },
        run_id: None,
        written: 0,
        ops: Vec::new(),
    };
    let mut rounds = 0;
    let finished = rules_pass(db, run, &mut ctx, &mut session, &mut stats, &mut rounds)?;
    if let (true, Some(model)) = (finished, model) {
        model_pass(
            db,
            run,
            model,
            &mut ctx,
            &mut session,
            &mut stats,
            &mut rounds,
        )?;
    }
    if let Some(run_id) = session.run_id.clone() {
        close_run(db, clock, run.job_id, &session, &mut stats, &run_id)?;
        stats.run_id = Some(run_id);
    }
    Ok(stats)
}

/// Queue the job `classify` (one at a time). A classify job that waits for the budget or for a change
/// of the set-up is woken instead: its rules pass has to see the new records, and its model pass asks
/// the budget again.
pub fn enqueue(conn: &Connection, now: i64) -> Result<String> {
    let waiting: Option<String> = conn
        .query_row(
            "SELECT id FROM jobs WHERE type = ?1 AND dedupe_key = ?1 AND status IN ('blocked', 'waiting_budget') \
              ORDER BY created_at LIMIT 1",
            [STEP],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = waiting {
        conn.execute(
            "UPDATE jobs SET status = 'queued', error = NULL, error_code = NULL, error_kind = NULL, \
               next_run_at = NULL WHERE id = ?1",
            [&id],
        )?;
        return Ok(id);
    }
    jobs::enqueue(conn, STEP, &json!({}), PRIORITY, Some(STEP), now)
}

/// Run a claimed job `classify` to its end: progress and lease after every batch, a stop when the job
/// is paused or cancelled meanwhile. Then `done` — or `waiting_budget` when the budget stopped the model
/// pass (no attempt is used up), `blocked` when the set-up does not allow it, `retry_wait` when the
/// provider did not answer. In every case the rules pass is complete and stored. The payload
/// `{"conversation_id": "conv_…"}` limits the job to one conversation. Returns the counters.
pub fn run_job(
    db: &Db,
    clock: &dyn Clock,
    job_id: &str,
    tokens: &dyn Tokens,
    model: Option<&ModelPass<'_>>,
) -> Result<Value> {
    let scope = {
        let w = db.writer();
        match jobs::get(&w, job_id)?
            .payload
            .get("conversation_id")
            .and_then(Value::as_str)
        {
            Some(id) => Scope::Conversation(id.to_string()),
            None => Scope::All,
        }
    };
    let between = |st: &ClassifyStats| -> Result<bool> {
        let w = db.writer();
        if jobs::status(&w, job_id)? != "running" {
            return Ok(false);
        }
        let seen = st.classified + st.answered + st.held + st.failed;
        let total = st.todo + st.model_todo;
        #[allow(
            clippy::cast_precision_loss,
            reason = "a share of record counts for a progress bar"
        )]
        let progress = if total == 0 {
            1.0
        } else {
            seen as f64 / total as f64
        };
        jobs::checkpoint(
            &w,
            job_id,
            progress,
            &json!({"done": seen, "total": total, "unit": "records"}),
            &json!({"classified": st.classified, "answered": st.answered}),
            clock.now_ms(),
        )?;
        Ok(true)
    };
    let mut run = ClassifyRun::new(tokens, model);
    run.scope = scope;
    run.job_id = Some(job_id);
    run.between = Some(&between);
    let stats = classify_pending(db, clock, &run)?;
    let detail = serde_json::to_value(&stats)?;
    let w = db.writer();
    let now = clock.now_ms();
    if stats.stopped {
        // paused or cancelled: the job keeps the state the person gave it
    } else if let Some(why) = &stats.waiting_budget {
        w.execute(
            "UPDATE jobs SET status = 'waiting_budget', error_kind = 'needs_user', error_code = 'waiting_budget', \
               error = ?2, progress_detail = ?3, lease_owner = NULL, lease_until = NULL \
              WHERE id = ?1 AND status = 'running'",
            params![job_id, why, detail.to_string()],
        )?;
    } else if let Some(why) = &stats.blocked {
        jobs::fail(
            &w,
            job_id,
            jobs::ErrorKind::NeedsUser,
            "E_CLASSIFY_SETUP",
            why,
            None,
            now,
        )?;
    } else if let Some(why) = &stats.provider_error {
        jobs::fail(
            &w,
            job_id,
            jobs::ErrorKind::Transient,
            "E_CLASSIFY_PROVIDER",
            why,
            None,
            now,
        )?;
    } else {
        jobs::done(&w, job_id, &detail, now)?;
    }
    Ok(detail)
}
