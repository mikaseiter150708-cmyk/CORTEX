//! The recall engine (05 §18) and Ask with evidence (05 §19): what the AI a person works with gets
//! back from the record, packed into a token budget, and nothing the person did not allow.
//!
//! One entry point for every door — MCP, the Claude Code hooks, the CLI, the proxy and the window:
//! [`recall`] takes a [`RecallRequest`] and gives a [`RecallAnswer`] (the `<cortex_memory>` text of
//! §18.9 and the same content as data). [`recall_and_log`] also writes `recall_log` / `recall_items`
//! (§18.12); a service writes the log after it answered with [`log::write`].
//!
//! The path, in the order of §18:
//!
//! 1. [`query`] — query understanding (§18.2): normalising, language, entities, files, project,
//!    task kind, command hits, time phrases, the FTS query.
//! 2. [`mask`] — the visibility mask (§18.4): spaces, `ai_access`, the client's space rights,
//!    sealed categories, hidden / "Not mine" / excluded records, `as_of`.
//! 3. [`channels`] — BM25, vector, graph, project and recency channels (§18.3).
//! 4. [`index`] — the mandatory share (§18.7) from an in-memory index of lessons, preferences,
//!    decisions and dead ends (a byte-limited cache, 20 §3.2).
//! 5. [`fuse`] — RRF fusion with the multipliers of §18.5 (strength of §16.3 included) and the
//!    rule-based part of §18.6 (MMR, adjacent records, coverage by higher layers). The optional
//!    cross-encoder is not available in this build; the answer says so in `degraded`.
//! 6. [`pack`] — the packer (§18.8) and the output format (§18.9).
//! 7. [`log`] — `recall_log`, `recall_items`, the lessons' "triggered" count, feedback (§18.12).
//!
//! [`ask`] builds Ask on top (§19), with the No-AI answer of §19.5. [`fields`] is the hook of
//! spec 19 §4 ("from another field"). No language model is ever called on the recall path.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    reason = "scores, ranks, token counts and day numbers are small"
)]
#![allow(
    clippy::similar_names,
    clippy::many_single_char_names,
    clippy::type_complexity,
    clippy::format_push_string,
    clippy::implicit_hasher,
    reason = "SQL rows read into tuples and conditions built from parts, as elsewhere in the crate"
)]

pub mod ask;
pub mod carry;
pub mod channels;
pub mod fields;
pub mod fuse;
pub mod index;
pub mod log;
pub mod mask;
pub mod pack;
pub mod query;
pub mod show;
pub mod tokens;

use crate::cache::Caches;
use crate::db::Db;
use crate::embed::Embedder;
use crate::error::{Error, Result};
use crate::ingest::chunk::Tokens;
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Instant;

/// Standard budget of a recall (§18.1).
pub const DEFAULT_BUDGET: u32 = 2_000;
/// Smallest budget (§18.8: below it `budget_too_small`).
pub const MIN_BUDGET: u32 = 300;
/// Largest budget of a recall (§18.1).
pub const MAX_BUDGET: u32 = 16_000;
/// Largest budget of Ask (§19.1).
pub const MAX_ASK_BUDGET: u32 = 32_000;
/// Standard budget of the `SessionStart` brief (§18.8).
pub const BRIEF_BUDGET: u32 = 1_200;
/// Longest query that is looked at (§18.2: the last 8,000 characters).
pub const MAX_QUERY_CHARS: usize = 8_000;

/// What a recall is for (§18.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecallMode {
    /// Everything: lessons, preferences, decisions, dead ends, context.
    #[default]
    Full,
    /// Only LESSONS (and PREFERENCES when there is room): `lessons_for`, `PreToolUse`.
    LessonsOnly,
    /// `SessionStart`: the project's WHERE IT STANDS and OPEN, its critical/high lessons, decisions.
    Brief,
    /// Carry over (spec 25): one conversation, named in [`RecallRequest::source_conversation`], taken
    /// to another AI — FROM, LAST WORDS, OPEN, then the usual sections narrowed to it.
    CarryOver,
}

impl RecallMode {
    /// Name as stored in `recall_log.mode`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::LessonsOnly => "lessons_only",
            Self::Brief => "brief",
            Self::CarryOver => "carry_over",
        }
    }
}

/// Text block or data (§18.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputFormat {
    /// The `<cortex_memory>` block (hooks, proxy, MCP `recall`). 07 calls it `cortex_memory`.
    #[default]
    #[serde(alias = "cortex_memory", alias = "markdown")]
    Text,
    /// The JSON of §18.9 (MCP `structuredContent`, CLI `--json`); `text` is still filled.
    Json,
}

/// Where the answer goes, which decides what may be in it (§18.4, 07 §2.2.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Destination {
    /// The person's own window or terminal: everything visible.
    Ui,
    /// A client whose model runs on this Mac: spaces `all` and `local_only`, nothing the owner sealed.
    Local,
    /// A client whose answers are made by a cloud provider (all known agents; also `unknown`):
    /// spaces `all` only, no sealed category.
    Remote,
}

impl Destination {
    /// Name for logs and errors.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ui => "ui",
            Self::Local => "local",
            Self::Remote => "remote",
        }
    }
}

/// One recall (§18.1, input of MCP `recall` in 07 §2.8.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecallRequest {
    /// Prompt, task or question, in the user's words.
    pub query: String,
    /// `claude-code`, `cursor`, `proxy:raycast`, `app`, `cli`, … (agent slug of `agent_clients`).
    pub client: String,
    /// Where the answer goes; `None`: from the client (`app`/`ui`/`cli` are the person, a known agent
    /// by its `locality`, anything else counts as remote).
    pub destination: Option<Destination>,
    /// For "triggered" counted once per session (§9.5).
    pub session_id: Option<String>,
    /// Conversation key of the session (`claude_code:<session>`), when the door knows it.
    pub conv_key: Option<String>,
    /// Project name, `prj_` id or a path (cwd).
    #[serde(alias = "project")]
    pub project_hint: Option<String>,
    /// Files mentioned or open.
    pub files: Vec<String>,
    /// Tools about to run (`PreToolUse`, `lessons_for.tool`), e.g. `Bash: rm -rf build`.
    pub tools: Vec<String>,
    /// Token budget, 300..=16,000 (Ask: up to 32,000).
    pub budget_tokens: u32,
    /// Full, lessons only, brief.
    pub mode: RecallMode,
    /// Time travel: the memory as it was known at this moment (UTC ms). `None`: now.
    pub as_of: Option<i64>,
    /// Text or JSON.
    pub format: OutputFormat,
    /// Sections to fill (07 `include`): `lessons`, `preferences`, `decisions`, `dead_ends`,
    /// `notes`, `evidence`. `None`: all of them.
    pub include: Option<Vec<String>>,
    /// Only these spaces (names or `spc_` ids; `unsorted` for entries without a space). Narrows the
    /// client's rights, never widens them.
    pub spaces: Option<Vec<String>>,
    /// Door for the log: `mcp`, `hook`, `proxy`, `cli`, `ui`, `api`.
    pub channel: String,
    /// Tool for the log: `recall`, `lessons_for`, `hook:UserPromptSubmit`, `ask`, `carry_over`, ….
    pub tool: String,
    /// The conversation a carry over is about (`conv_…`, spec 25 §2); only with
    /// [`RecallMode::CarryOver`].
    pub source_conversation: Option<String>,
}

impl Default for RecallRequest {
    fn default() -> Self {
        Self {
            query: String::new(),
            client: "app".into(),
            destination: None,
            session_id: None,
            conv_key: None,
            project_hint: None,
            files: Vec::new(),
            tools: Vec::new(),
            budget_tokens: DEFAULT_BUDGET,
            mode: RecallMode::Full,
            as_of: None,
            format: OutputFormat::Text,
            include: None,
            spaces: None,
            channel: "api".into(),
            tool: "recall".into(),
            source_conversation: None,
        }
    }
}

impl RecallRequest {
    /// A recall of `query` for `client` with the standard settings.
    #[must_use]
    pub fn new(query: &str, client: &str) -> Self {
        Self {
            query: query.into(),
            client: client.into(),
            ..Self::default()
        }
    }

    fn includes(&self, section: &str) -> bool {
        self.include
            .as_ref()
            .is_none_or(|v| v.iter().any(|s| s == section))
    }
}

/// A lesson in the answer (§18.9 JSON).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LessonOut {
    /// `les_…`
    pub id: String,
    /// `critical` … `low`.
    pub severity: String,
    /// `avoid` or `keep_doing`.
    pub polarity: String,
    /// The rule.
    pub rule: String,
    /// When it applies.
    pub applies_when: String,
    /// When not.
    pub never_when: String,
    /// How often the person had to correct it.
    pub corrected: i64,
    /// Last correction, `YYYY-MM-DD`.
    pub last: String,
    /// Rank score.
    pub score: f64,
}

/// A preference in the answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PreferenceOut {
    /// `pref_…`
    pub id: String,
    /// The statement.
    pub statement: String,
    /// `global`, `space`, `project`.
    pub scope: String,
    /// Rank score.
    pub score: f64,
}

/// A decision in the answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecisionOut {
    /// `dec_…`
    pub id: String,
    /// `YYYY-MM-DD`.
    pub date: String,
    /// Title.
    pub title: String,
    /// What was decided.
    pub decision: String,
    /// Why.
    pub reasoning: String,
    /// Rejected alternatives.
    pub rejected: Vec<String>,
    /// Rank score.
    pub score: f64,
}

/// A dead end in the answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeadEndOut {
    /// `dead_…`
    pub id: String,
    /// What was tried.
    pub statement: String,
    /// Why it failed.
    pub reason: String,
    /// `YYYY-MM-DD`.
    pub date: String,
    /// Rank score.
    pub score: f64,
}

/// One unit of the CONTEXT section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContextOut {
    /// `record`, `note_statement`, `note`, `fact`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Full id.
    pub id: String,
    /// The text as packed (full or short form).
    pub text: String,
    /// Evidence records (`rec_…`), the unit itself for a record.
    pub sources: Vec<String>,
    /// Final score.
    pub score: f64,
    /// `YYYY-MM-DD` of the unit (claimed date when the source claims one).
    pub date: Option<String>,
    /// `user`, `assistant`, `machine`, `other` for records.
    pub speaker: Option<String>,
    /// Marked "from another field" (19 §4), with the field's name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub other_field: Option<String>,
}

/// Results left out because the client may not read their space (07 §2.4: count only, no titles).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hidden {
    /// How many.
    pub count: u64,
    /// `space_not_allowed`.
    pub reason: String,
}

/// One delivered object, as `recall_items` keeps it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecallItem {
    /// Section: `LESSONS`, `PREFERENCES`, `DECISIONS`, `DEAD_ENDS`, `CONTEXT`.
    pub section: String,
    /// `lesson`, `preference`, `decision`, `dead_end`, `record`, `note_statement`, `note`, `fact`.
    pub object_type: String,
    /// Full id.
    pub object_id: String,
    /// Rank inside the answer, from 1.
    pub rank: u32,
    /// Score.
    pub score: f64,
    /// Tokens of its line.
    pub tokens: u32,
}

/// The answer of a recall (§18.1 `RecallResponse`, JSON of §18.9).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecallAnswer {
    /// `rcl_…`
    pub recall_id: String,
    /// Project name, or `None`.
    pub project: Option<String>,
    /// `prj_…` of the project.
    pub project_id: Option<String>,
    /// `YYYY-MM-DD` the memory is as of.
    pub as_of: String,
    /// When it was made, ISO 8601 local.
    pub generated: String,
    /// Tokens of `text`.
    pub tokens: u32,
    /// Time taken, ms.
    pub latency_ms: u32,
    /// What did not run fully: `vector`, `rerank`, `budget_exceeded_for_critical`, ….
    pub degraded: Vec<String>,
    /// Answered from the result cache.
    pub cache_hit: bool,
    /// The task kind found in the query (§18.2).
    pub task: String,
    /// Lessons.
    pub lessons: Vec<LessonOut>,
    /// Preferences.
    pub preferences: Vec<PreferenceOut>,
    /// Decisions.
    pub decisions: Vec<DecisionOut>,
    /// Dead ends.
    pub dead_ends: Vec<DeadEndOut>,
    /// Context units.
    pub context: Vec<ContextOut>,
    /// Left out for the client's space rights.
    pub hidden: Option<Hidden>,
    /// Passages replaced by `‹withheld:sealed›` by the second check.
    pub withheld_count: u32,
    /// Every delivered object in order (for `recall_items`).
    pub items: Vec<RecallItem>,
    /// The `<cortex_memory>` block.
    pub text: String,
    /// Milliseconds per step of the path (§18.10), for the latency budget and Pulse.
    #[serde(default)]
    pub timings_ms: std::collections::BTreeMap<String, u32>,
    /// Carry over only (spec 25): the conversation, whether it rests, and the ids quoted in LAST
    /// WORDS and listed in OPEN.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carry: Option<Value>,
}

/// What the engine needs from outside.
pub struct Env<'a> {
    /// Now, UTC ms.
    pub now_ms: i64,
    /// The service's caches (in-memory index, query embeddings, results); `None` builds per call.
    pub caches: Option<&'a Caches>,
    /// The embedding provider of the active set; `None`: no vector channel (`degraded: vector`).
    pub embedder: Option<&'a dyn Embedder>,
    /// Token counter of the packer (`cl100k`, see [`tokens::shared`]).
    pub tokens: &'a dyn Tokens,
}

impl std::fmt::Debug for Env<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Env")
            .field("now_ms", &self.now_ms)
            .field("caches", &self.caches.is_some())
            .field("embedder", &self.embedder.map(Embedder::model))
            .finish_non_exhaustive()
    }
}

/// Knobs that differ between a recall and the retrieval of Ask (§19.1).
#[derive(Debug, Clone, Copy)]
pub struct Tuning {
    /// Lessons need at least this match (recall 0.45, Ask 0.6).
    pub lesson_min: f64,
    /// Critical lessons come in whatever the query (recall yes, Ask no).
    pub forced_critical: bool,
    /// Extra channel of the oldest hits ("when first", §19.1).
    pub first_mention: bool,
    /// Preferences of the context come in whatever the query (recall yes, Ask no).
    pub standing_prefs: bool,
}

impl Tuning {
    /// A recall.
    pub const RECALL: Self = Self {
        lesson_min: 0.45,
        forced_critical: true,
        first_mention: false,
        standing_prefs: true,
    };
}

fn check(req: &RecallRequest, max_budget: u32) -> Result<()> {
    if req.mode == RecallMode::CarryOver {
        // the conversation is always named, never guessed (spec 25 §5); the query may be empty
        let ok = req
            .source_conversation
            .as_deref()
            .is_some_and(|c| c.starts_with("conv_") && c.len() <= 64);
        if !ok {
            return Err(Error::Invalid(
                "carry_over needs source_conversation (a conv_ id)".into(),
            ));
        }
    } else if req.source_conversation.is_some() {
        return Err(Error::Invalid(
            "source_conversation belongs to mode carry_over".into(),
        ));
    } else if req.query.trim().is_empty() && req.mode != RecallMode::Brief {
        return Err(Error::Invalid("the query is empty".into()));
    }
    if req.budget_tokens < MIN_BUDGET {
        return Err(Error::Invalid(format!(
            "budget_too_small: at least {MIN_BUDGET} tokens"
        )));
    }
    if req.budget_tokens > max_budget {
        return Err(Error::Invalid(format!(
            "budget_tokens must be at most {max_budget}"
        )));
    }
    Ok(())
}

/// One recall on a read connection: nothing is written (the log is the caller's, see
/// [`log::write`]). `Error::Invalid` for an empty query or a budget out of range.
pub fn recall(conn: &Connection, env: &Env<'_>, req: &RecallRequest) -> Result<RecallAnswer> {
    check(req, MAX_BUDGET)?;
    let t0 = Instant::now();
    let mut answer = run(conn, env, req, Tuning::RECALL, t0)?.answer;
    answer.latency_ms = elapsed_ms(t0);
    Ok(answer)
}

/// [`recall`] on a reader of `db`, then the log on the writer (CLI, tests).
pub fn recall_and_log(db: &Db, env: &Env<'_>, req: &RecallRequest) -> Result<RecallAnswer> {
    let answer = {
        let r = db.reader()?;
        recall(&r, env, req)?
    };
    let w = db.writer();
    log::write(&w, req, &answer, env.now_ms)?;
    Ok(answer)
}

pub(crate) fn elapsed_ms(t0: Instant) -> u32 {
    u32::try_from(t0.elapsed().as_millis()).unwrap_or(u32::MAX)
}

/// What [`run`] found, before and after packing.
pub(crate) struct Run {
    pub answer: RecallAnswer,
    /// The fused and re-ranked context candidates (Ask numbers them as material).
    pub ranked: Vec<fuse::Scored>,
    /// The understood query.
    pub q: query::Understood,
}

#[allow(
    clippy::too_many_lines,
    reason = "the path of §18 in its order, with the timing of each step"
)]
pub(crate) fn run(
    conn: &Connection,
    env: &Env<'_>,
    req: &RecallRequest,
    tuning: Tuning,
    t0: Instant,
) -> Result<Run> {
    let tz = owner_tz(conn);
    let mut timings = std::collections::BTreeMap::new();
    let mut t = Instant::now();
    let mut lap = |name: &str, timings: &mut std::collections::BTreeMap<String, u32>| {
        timings.insert(name.to_string(), elapsed_ms(t));
        t = Instant::now();
    };
    let mask = mask::Mask::load(conn, req)?;
    let ix = index::load(conn, env)?;
    lap("index", &mut timings);
    if req.mode == RecallMode::CarryOver {
        return run_carry(conn, env, req, &mask, &ix, t0, timings);
    }
    let q = query::understand(conn, env, req, &ix)?;
    lap("query", &mut timings);
    let version = cache_version(conn)?;
    let cache_key = result_key(req, &mask, &q, &version);
    if let Some(hit) = env.caches.and_then(|c| cached(c, &cache_key)) {
        let mut answer = (*hit).clone();
        let id = crate::ids::new_id("rcl");
        answer.text = answer.text.replace(&answer.recall_id, &id);
        answer.recall_id = id;
        answer.cache_hit = true;
        return Ok(Run {
            answer,
            ranked: Vec::new(),
            q,
        });
    }
    let mut degraded: Vec<String> = Vec::new();
    // channels (§18.3); the vector channel only with a local provider of the active set
    let qvec = channels::query_vector(conn, env, &q, &mut degraded)?;
    lap("embedding", &mut timings);
    let found = channels::all(conn, env, req, &q, &mask, qvec.as_deref(), tuning)?;
    for (k, v) in &found.timings {
        timings.insert(format!("channel.{k}"), *v);
    }
    lap("channels", &mut timings);
    // mandatory share (§18.7)
    let mandatory = if req.mode == RecallMode::Brief {
        index::brief(conn, &ix, &q, &mask, env.now_ms, req.as_of)?
    } else {
        index::select(
            conn,
            &ix,
            &q,
            &mask,
            qvec.as_deref(),
            &found,
            tuning,
            env.now_ms,
        )?
    };
    // fusion, re-ranking (§18.5, §18.6)
    lap("mandatory", &mut timings);
    let mut ranked = fuse::fuse(conn, &found, &q, &mask, env.now_ms)?;
    lap("fusion", &mut timings);
    degraded.push("rerank".into());
    ranked = fuse::rerank(conn, ranked, &q)?;
    fields::mark_other_fields(conn, &mut ranked)?;
    lap("rerank", &mut timings);
    let hidden = channels::hidden(conn, &q, &mask)?;
    lap("hidden", &mut timings);
    let id = crate::ids::new_id("rcl");
    let packed = pack::pack(
        &pack::Input {
            req,
            q: &q,
            mask: &mask,
            mandatory: &mandatory,
            ranked: &ranked,
            tz: &tz,
            now_ms: env.now_ms,
            recall_id: &id,
            tokens: env.tokens,
            carry: None,
        },
        &mut degraded,
    )?;
    let answer = RecallAnswer {
        recall_id: id,
        project: q.project.as_ref().map(|p| p.name.clone()),
        project_id: q.project.as_ref().map(|p| p.id.clone()),
        as_of: pack::day(req.as_of.unwrap_or(env.now_ms), &tz),
        generated: pack::local_iso(env.now_ms, &tz),
        tokens: packed.tokens,
        latency_ms: elapsed_ms(t0),
        degraded,
        cache_hit: false,
        task: q.task.as_str().into(),
        lessons: packed.lessons,
        preferences: packed.preferences,
        decisions: packed.decisions,
        dead_ends: packed.dead_ends,
        context: packed.context,
        hidden,
        withheld_count: packed.withheld,
        items: packed.items,
        text: packed.text,
        timings_ms: {
            lap("pack", &mut timings);
            timings
        },
        carry: None,
    };
    if let Some(c) = env.caches {
        store_cached(c, &cache_key, &answer);
    }
    Ok(Run { answer, ranked, q })
}

/// Carry over (spec 25): no search and no fusion — the conversation is named, so its own records
/// and what is derived from it and its project are read directly. A conversation the client may
/// not read gives an empty block with `hidden` (count only, 07 §2.4).
#[allow(
    clippy::too_many_lines,
    reason = "the carry path in its order, like `run`"
)]
fn run_carry(
    conn: &Connection,
    env: &Env<'_>,
    req: &RecallRequest,
    mask: &mask::Mask,
    ix: &std::sync::Arc<index::Index>,
    t0: Instant,
    mut timings: std::collections::BTreeMap<String, u32>,
) -> Result<Run> {
    let tz = owner_tz(conn);
    let conv_id = req.source_conversation.clone().unwrap_or_default();
    let conv = carry::conversation(conn, &conv_id, env.now_ms)?
        .ok_or_else(|| Error::NotFound(format!("conversation {conv_id}")))?;
    // the query understanding only names the project: the conversation's own, never a guess
    let mut qreq = req.clone();
    qreq.query = String::new();
    qreq.files.clear();
    qreq.tools.clear();
    qreq.project_hint.clone_from(&conv.project_id);
    let mut q = query::understand(conn, env, &qreq, ix)?;
    if conv.project_id.is_none() {
        q.project = None;
    }
    let version = cache_version(conn)?;
    // a conversation that comes to rest loses its marker: the state is part of the key
    let cache_key = format!(
        "{}:{}",
        result_key(req, mask, &q, &version),
        u8::from(conv.resting)
    );
    if let Some(hit) = env.caches.and_then(|c| cached(c, &cache_key)) {
        let mut answer = (*hit).clone();
        let id = crate::ids::new_id("rcl");
        answer.text = answer.text.replace(&answer.recall_id, &id);
        answer.recall_id = id;
        answer.cache_hit = true;
        return Ok(Run {
            answer,
            ranked: Vec::new(),
            q,
        });
    }
    let id = crate::ids::new_id("rcl");
    let mut degraded: Vec<String> = Vec::new();
    let t = Instant::now();
    let withheld = carry::withheld(conn, mask, &conv)?;
    let (head, mandatory) = if withheld.is_some() {
        (
            None,
            index::Mandatory {
                ix: ix.clone(),
                ..index::Mandatory::default()
            },
        )
    } else {
        (
            Some(carry::head(conn, mask, &conv)?),
            carry::mandatory(conn, ix, &q, mask, &conv, env.now_ms)?,
        )
    };
    timings.insert("carry".into(), elapsed_ms(t));
    let t = Instant::now();
    let packed = if let Some(h) = &head {
        pack::pack(
            &pack::Input {
                req,
                q: &q,
                mask,
                mandatory: &mandatory,
                ranked: &[],
                tz: &tz,
                now_ms: env.now_ms,
                recall_id: &id,
                tokens: env.tokens,
                carry: Some(h),
            },
            &mut degraded,
        )?
    } else {
        // nothing of it may leave: the bare frame with `hidden` in it (spec 25 test 1: "ein leerer
        // Block mit hidden"), so the reading AI knows something was left out and why
        let (count, reason) = withheld
            .as_ref()
            .map_or((0, ""), |h| (h.count, h.reason.as_str()));
        let text = format!(
            "<cortex_memory source=\"carry_over\" conversation=\"{}\" project=\"none\" generated=\"{}\" recall_id=\"{id}\" as_of=\"{}\" hidden=\"{count}\" hidden_reason=\"{reason}\">\n</cortex_memory>",
            conv.id,
            pack::local_iso(env.now_ms, &tz),
            pack::day(req.as_of.unwrap_or(env.now_ms), &tz)
        );
        pack::Packed {
            tokens: u32::try_from(env.tokens.count(&text)).unwrap_or(u32::MAX),
            text,
            ..pack::Packed::default()
        }
    };
    timings.insert("pack".into(), elapsed_ms(t));
    let carry_info = serde_json::json!({
        "conversation": conv.id,
        "title": if withheld.is_some() { Value::Null } else { serde_json::json!(conv.title) },
        "source": conv.source,
        "source_kind": conv.source_kind,
        "resting": conv.resting,
        "mcp_source": carry::MCP_SOURCES.contains(&conv.source_kind.as_str()),
        "last_words": packed.items.iter().filter(|i| i.section == "EVIDENCE").map(|i| i.object_id.clone()).collect::<Vec<_>>(),
        "open": packed.items.iter().filter(|i| i.object_type == "direction").map(|i| i.object_id.clone()).collect::<Vec<_>>(),
    });
    let answer = RecallAnswer {
        recall_id: id,
        project: q.project.as_ref().map(|p| p.name.clone()),
        project_id: q.project.as_ref().map(|p| p.id.clone()),
        as_of: pack::day(req.as_of.unwrap_or(env.now_ms), &tz),
        generated: pack::local_iso(env.now_ms, &tz),
        tokens: packed.tokens,
        latency_ms: elapsed_ms(t0),
        degraded,
        cache_hit: false,
        task: q.task.as_str().into(),
        lessons: packed.lessons,
        preferences: packed.preferences,
        decisions: packed.decisions,
        dead_ends: packed.dead_ends,
        context: packed.context,
        hidden: withheld,
        withheld_count: packed.withheld,
        items: packed.items,
        text: packed.text,
        timings_ms: timings,
        carry: Some(carry_info),
    };
    if let Some(c) = env.caches {
        store_cached(c, &cache_key, &answer);
    }
    Ok(Run {
        answer,
        ranked: Vec::new(),
        q,
    })
}

/// The owner's time zone (`settings.ledger.timezone`), else UTC.
pub fn owner_tz(conn: &Connection) -> jiff::tz::TimeZone {
    conn.query_row(
        "SELECT value FROM settings WHERE key = 'ledger.timezone'",
        [],
        |r| r.get::<_, String>(0),
    )
    .optional()
    .ok()
    .flatten()
    .and_then(|s| serde_json::from_str::<String>(&s).ok())
    .and_then(|n| jiff::tz::TimeZone::get(&n).ok())
    .unwrap_or(jiff::tz::TimeZone::UTC)
}

/// `memory_version` of §18.11, read instead of counted: any write to the memory, the records, the
/// spaces or the rights changes it. A handful of indexed aggregates, well under a millisecond.
pub(crate) fn cache_version(conn: &Connection) -> Result<String> {
    let v: String = conn.query_row(
        "SELECT (SELECT coalesce(max(num), 0) FROM records) || ':' || (SELECT count(*) FROM records WHERE hidden = 1) || '/' || \
                (SELECT count(*) || ':' || coalesce(max(updated_at), 0) FROM lessons) || '/' || \
                (SELECT count(*) || ':' || coalesce(max(updated_at), 0) FROM preferences) || '/' || \
                (SELECT count(*) || ':' || coalesce(max(updated_at), 0) FROM decisions) || '/' || \
                (SELECT count(*) || ':' || coalesce(max(updated_at), 0) FROM dead_ends) || '/' || \
                (SELECT count(*) || ':' || coalesce(max(updated_at), 0) FROM notes) || '/' || \
                (SELECT count(*) || ':' || coalesce(max(updated_at), 0) FROM facts) || '/' || \
                (SELECT count(*) || ':' || coalesce(max(updated_at), 0) FROM entities) || '/' || \
                (SELECT count(*) || ':' || coalesce(max(updated_at), 0) FROM directions) || '/' || \
                (SELECT count(*) FROM spaces) || ':' || (SELECT count(*) FROM agent_space_permissions) || '/' || \
                (SELECT count(*) FROM sealed_markers) || ':' || (SELECT count(*) FROM record_fields)",
        [],
        |r| r.get(0),
    )?;
    Ok(v)
}

fn result_key(
    req: &RecallRequest,
    mask: &mask::Mask,
    q: &query::Understood,
    version: &str,
) -> String {
    let as_of_day = req.as_of.map(|t| t.div_euclid(86_400_000));
    let v = serde_json::json!([
        q.normalized,
        req.client,
        mask.destination.as_str(),
        q.project.as_ref().map(|p| &p.id),
        req.budget_tokens,
        req.mode.as_str(),
        as_of_day,
        req.files,
        req.tools,
        req.include,
        req.spaces,
        req.source_conversation,
        version
    ]);
    format!("recall.result:{}", sha_hex(&v.to_string()))
}

fn cached(c: &Caches, key: &str) -> Option<std::sync::Arc<RecallAnswer>> {
    let any = c.results.get(key)?;
    let (at, answer) = any
        .downcast_ref::<(i64, std::sync::Arc<RecallAnswer>)>()?
        .clone();
    // TTL 10 minutes (§18.11), against the wall clock of the cache, not the request
    (now_wall() - at <= RESULT_TTL_MS).then_some(answer)
}

pub(crate) fn sha_hex(s: &str) -> String {
    use sha2::Digest as _;
    hex::encode(sha2::Sha256::digest(s.as_bytes()))
}

/// Time-to-live of a cached result (§18.11).
pub const RESULT_TTL_MS: i64 = 10 * 60_000;

fn now_wall() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

fn store_cached(c: &Caches, key: &str, answer: &RecallAnswer) {
    let bytes = answer.text.len()
        + answer
            .context
            .iter()
            .map(|x| x.text.len() + 64)
            .sum::<usize>()
        + answer.items.len() * 96
        + 512;
    let value: std::sync::Arc<dyn std::any::Any + Send + Sync> =
        std::sync::Arc::new((now_wall(), std::sync::Arc::new(answer.clone())));
    c.results.insert(key, value, bytes);
}

/// JSON of §18.9 (the text included).
#[must_use]
pub fn to_json(a: &RecallAnswer) -> Value {
    serde_json::to_value(a).unwrap_or(Value::Null)
}
