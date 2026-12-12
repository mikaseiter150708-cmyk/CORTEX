//! The call wrapper of 05 §3.1 — the one way from a memory step to a language model.
//!
//! [`Llm::call`] takes the records of one unit of work and a step's prompt and schema, and either
//! returns validated JSON or says exactly why nothing was sent. In this order:
//!
//! 1. **Mode.** `settings.memory.mode` with the step's override. `no_ai`: refused. `local` with a
//!    provider that is not on this machine: refused.
//! 2. **Space cap.** The strictest `ai_access` of the unit's records decides (§2.1); a batch of
//!    unrelated records may instead be filtered record by record ([`Mixing::Filter`]).
//! 3. **Gate of §2.5** ([`super::payload::prepare`]): access, sealed categories, redaction, other
//!    people's names, second check — and the second check again over the system prompt, the task and
//!    every later turn.
//! 4. **Provider chosen.** The owner has set up an account for this provider (`ai_accounts`).
//! 5. **Cache** (§3.5): a hit costs nothing and calls nobody.
//! 6. **Budget** (§2.6), before every single request, with the output counted at `max_tokens`.
//! 7. The request, with its own backoff for a busy provider (§2.7), usage written to `ai_usage`, an
//!    entry without content in `egress_log`.
//! 8. **Validation** (§3.3) and the **retry ladder** (§3.4): normal call, repair message, input halved,
//!    stronger tier; what still fails is handed back for the step's No-AI way.
//!
//! Time, sleeping and randomness are injected, so the ladder and the backoff are tested without a
//! clock or a network.

use super::budget::{self, Account, Ask, Billing, BudgetRefusal, UsageRow};
use super::cache;
use super::mode::{unit_mode, MemorySettings, Mode, Target};
use super::payload::{self, GateOptions, GateStop, Prepared, SourceRecord, Withheld};
use super::pricing::{cost, tokens_f64};
use super::provider::{
    LlmRequest, LlmResponse, Message, Provider, ProviderError, Role, Stop, Usage,
};
use super::steps::{backoff_ms, MAX_BUSY_ATTEMPTS};
use super::validate::{self, EvidenceReport, MAX_REPAIR_ERRORS};
use crate::clock::Clock;
use crate::ingest::chunk::Tokens;
use crate::{Error, Result};
use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

// ---------- the wrapper's own rows, kept back while a long call runs (critic 8A G15) ----------

/// One row the wrapper writes about a call: usage, the cached answer, the egress line, a paused
/// account. Inside [`deferred`] these are kept and written afterwards on the single writer.
#[derive(Debug)]
enum Pending {
    Usage {
        account_id: String,
        run_id: Option<String>,
        job_id: Option<String>,
        step: String,
        model: String,
        usage: Usage,
        batch_api: bool,
        cost_usd: f64,
        duration_ms: i64,
        at_ms: i64,
    },
    Cache {
        key: [u8; 32],
        step: String,
        model: String,
        value: Value,
        record_ids: Vec<String>,
        at_ms: i64,
    },
    Egress {
        host: String,
        bytes: usize,
        segments: usize,
        withheld: usize,
        outcome: &'static str,
        at_ms: i64,
    },
    Pause {
        account_id: String,
        until_ms: Option<i64>,
    },
}

impl Pending {
    fn write(self, conn: &Connection) -> Result<()> {
        match self {
            Self::Usage {
                account_id,
                run_id,
                job_id,
                step,
                model,
                usage,
                batch_api,
                cost_usd,
                duration_ms,
                at_ms,
            } => budget::record(
                conn,
                &UsageRow {
                    account_id: &account_id,
                    run_id: run_id.as_deref(),
                    job_id: job_id.as_deref(),
                    step: &step,
                    model: &model,
                    usage,
                    batch_api,
                    cost_usd,
                    duration_ms,
                    at_ms,
                },
            ),
            Self::Cache {
                key,
                step,
                model,
                value,
                record_ids,
                at_ms,
            } => cache::put(conn, &key, &step, &model, &value, &record_ids, at_ms),
            Self::Egress {
                host,
                bytes,
                segments,
                withheld,
                outcome,
                at_ms,
            } => {
                conn.execute(
                    "INSERT INTO egress_log(route, destination_host, bytes, segments, withheld, outcome, created_at) \
                     VALUES ('ai', ?1, ?2, ?3, ?4, ?5, ?6)",
                    params![host, as_i64(bytes), as_i64(segments), as_i64(withheld), outcome, at_ms],
                )?;
                Ok(())
            }
            Self::Pause {
                account_id,
                until_ms,
            } => Account::pause(conn, &account_id, until_ms),
        }
    }
}

thread_local! {
    /// Rows kept back by [`deferred`] on this thread (the call runs on the caller's thread).
    static KEPT: std::cell::RefCell<Option<Vec<Pending>>> = const { std::cell::RefCell::new(None) };
}

/// The rows a call kept back: write them with [`Deferred::write`] on the single writer once the model
/// has answered.
#[derive(Debug, Default)]
#[must_use = "the call's usage, cache and egress rows are only written by `write`"]
pub struct Deferred(Vec<Pending>);

impl Deferred {
    /// Write every kept row, in the order the call made them.
    pub fn write(self, conn: &Connection) -> Result<()> {
        for p in self.0 {
            p.write(conn)?;
        }
        Ok(())
    }
    /// How many rows wait.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }
    /// No row waits.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Run `f` — calls through [`Llm::call`] on this thread — with the wrapper's own writes kept back.
/// The `Llm`'s connection is then only read, so it may be a reader: a call that takes minutes no
/// longer holds the single writer for its whole length (critic 8A G15, 03 §1.2). The caller writes
/// the returned rows on the writer afterwards, together with its own result.
pub fn deferred<T>(f: impl FnOnce() -> T) -> (T, Deferred) {
    // on a panic in `f` the outer state comes back as well
    struct Restore {
        prev: Option<Vec<Pending>>,
        done: bool,
    }
    impl Drop for Restore {
        fn drop(&mut self) {
            if !self.done {
                let prev = self.prev.take();
                KEPT.with(|k| *k.borrow_mut() = prev);
            }
        }
    }
    let prev = KEPT.with(|k| k.borrow_mut().replace(Vec::new()));
    let mut guard = Restore { prev, done: false };
    let out = f();
    let kept = KEPT.with(|k| std::mem::replace(&mut *k.borrow_mut(), guard.prev.take()));
    guard.done = true;
    (out, Deferred(kept.unwrap_or_default()))
}

/// Keep `p` back inside [`deferred`], else write it through `conn` now.
fn store(conn: &Connection, p: Pending) -> Result<()> {
    let p = KEPT.with(|k| match k.borrow_mut().as_mut() {
        Some(v) => {
            v.push(p);
            None
        }
        None => Some(p),
    });
    match p {
        Some(p) => p.write(conn),
        None => Ok(()),
    }
}

/// Waits between attempts.
pub trait Sleeper {
    /// Wait this long.
    fn sleep_ms(&self, ms: u64);
}

/// Really sleeps.
#[derive(Debug, Default, Clone, Copy)]
pub struct ThreadSleeper;

impl Sleeper for ThreadSleeper {
    fn sleep_ms(&self, ms: u64) {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
}

/// The random part of the backoff.
pub trait Jitter {
    /// A number in `[0, 1)`.
    fn unit(&self) -> f64;
}

/// Real randomness.
#[derive(Debug, Default, Clone, Copy)]
pub struct RandJitter;

impl Jitter for RandJitter {
    fn unit(&self) -> f64 {
        rand::Rng::gen::<f64>(&mut rand::thread_rng())
    }
}

/// How records of different spaces in one call are treated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mixing {
    /// One unit (a conversation, a window): the strictest space decides for all of it (§2.1).
    Strictest,
    /// A batch of unrelated records: those whose space does not allow the target are taken out and
    /// reported, the rest goes (§2.5).
    Filter,
}

/// A step's own checks on a schema-valid answer; the messages go into the repair turn.
pub type Semantic<'a> = &'a dyn Fn(&Value) -> Vec<String>;

/// What a step wants from a model.
#[derive(Clone, Copy)]
pub struct CallSpec<'a> {
    /// Step (`jobs.type`).
    pub step: &'a str,
    /// Prompt version (`lesson_extract.v3`).
    pub prompt_version: &'a str,
    /// Schema version (`lesson.v2`).
    pub schema_version: &'a str,
    /// The step's system prompt; `{{PREAMBLE}}` is filled in, or the preamble put in front.
    pub system: &'a str,
    /// JSON schema of the answer.
    pub schema: &'a Value,
    /// The records of the unit.
    pub records: &'a [SourceRecord],
    /// Optional context (known entities, project, carried summary).
    pub context: Option<&'a str>,
    /// Task line.
    pub task: &'a str,
    /// Names of other people, to be replaced by placeholders.
    pub known_persons: &'a [String],
    /// Records of several spaces.
    pub mixing: Mixing,
    /// Replace names for a local model too.
    pub pseudonymize_local: bool,
    /// Output limit.
    pub max_tokens: u32,
    /// Input limit of one request; above it the input is halved.
    pub max_input_tokens: u32,
    /// 0 for extraction.
    pub temperature: f64,
    /// Priority in the job graph (0 = highest), for the budget states.
    pub priority: u8,
    /// Derivation run for `ai_usage`.
    pub run_id: Option<&'a str>,
    /// Job for `ai_usage`.
    pub job_id: Option<&'a str>,
    /// The step's own checks on a schema-valid answer; messages go into the repair turn.
    pub semantic: Option<Semantic<'a>>,
}

impl std::fmt::Debug for CallSpec<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CallSpec")
            .field("step", &self.step)
            .field("prompt_version", &self.prompt_version)
            .field("records", &self.records.len())
            .finish_non_exhaustive()
    }
}

impl<'a> CallSpec<'a> {
    /// A call with the limits of the step's row in the table of §2.7 (a step outside the table gets
    /// 8 000 tokens in, 1 500 out, priority 5).
    #[must_use]
    pub fn new(
        step: &'a str,
        prompt_version: &'a str,
        schema_version: &'a str,
        system: &'a str,
        schema: &'a Value,
        records: &'a [SourceRecord],
    ) -> Self {
        let l = super::steps::limits(step);
        Self {
            step,
            prompt_version,
            schema_version,
            system,
            schema,
            records,
            context: None,
            task: payload::TASK,
            known_persons: &[],
            mixing: Mixing::Strictest,
            pseudonymize_local: false,
            max_tokens: l.map_or(1_500, |l| l.max_output),
            max_input_tokens: l.map_or(8_000, |l| l.max_input),
            temperature: 0.0,
            priority: l.map_or(5, |l| l.priority),
            run_id: None,
            job_id: None,
            semantic: None,
        }
    }
}

/// Where a call may go.
#[derive(Clone, Copy)]
pub struct Route<'a> {
    /// The provider for this step.
    pub provider: &'a dyn Provider,
    /// The stronger tier for rung 4 of the ladder, when `provider` is the light one.
    pub escalate: Option<&'a dyn Provider>,
    /// A model on this machine can be reached (for the space cap: `local_only` without one is `no_ai`).
    pub local_available: bool,
}

impl std::fmt::Debug for Route<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Route")
            .field("provider", &self.provider.name())
            .field("model", &self.provider.model())
            .finish_non_exhaustive()
    }
}

/// Why nothing was sent.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "gate", rename_all = "snake_case")]
pub enum Refusal {
    /// The mode of this step is `no_ai`.
    ModeNoAi,
    /// The mode is `local`, but the provider is not on this machine.
    ModeLocalOnly,
    /// The spaces of the records allow at most this mode, which the provider does not satisfy.
    SpaceCap {
        /// The strictest mode of the unit.
        allowed: Mode,
    },
    /// Every record was taken out before sending (hidden, old version, "Not mine", sealed).
    NothingToSend,
    /// The second check stopped the call.
    SecondCheck {
        /// Where it found something: `context`, `system`, `task`, `too_little_left`.
        part: &'static str,
    },
    /// The owner has not set up this provider.
    ProviderNotChosen {
        /// Provider name.
        provider: String,
    },
    /// The budget does not allow the call. The job waits (`waiting_budget`); no attempt is used up.
    Budget(BudgetRefusal),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ModeNoAi => f.write_str("AI is off for this step"),
            Self::ModeLocalOnly => {
                f.write_str("Only a model on this Mac may be used for this step")
            }
            Self::SpaceCap { allowed } => {
                write!(
                    f,
                    "The space of these entries allows at most mode {}",
                    allowed.as_str()
                )
            }
            Self::NothingToSend => f.write_str("No entry may be sent"),
            Self::SecondCheck { part } => write!(f, "The second check stopped the call ({part})"),
            Self::ProviderNotChosen { provider } => {
                write!(f, "No account is set up for {provider}")
            }
            Self::Budget(b) => b.fmt(f),
        }
    }
}

/// One validated answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    /// The JSON, names put back. Every object that names a record by its handle (`"r": "r2"`)
    /// carries that record's id as `record_id`; evidence items also `quote_start` and `quote_end`.
    /// **Store `record_id`, never `r`:** handles repeat in every call.
    pub value: Value,
    /// Handle → record id for the records this answer is about.
    pub handles: BTreeMap<String, String>,
    /// `r` fields in the answer that named no record of this call (they got no `record_id`).
    pub unknown_handles: u32,
    /// From the cache; nothing was sent.
    pub cached: bool,
    /// Model that answered.
    pub model: String,
    /// What the quote check did.
    pub evidence: EvidenceReport,
}

impl Part {
    /// The record a handle of this call stands for.
    #[must_use]
    pub fn record_id(&self, handle: &str) -> Option<&str> {
        self.handles.get(handle).map(String::as_str)
    }
}

/// Why a unit goes the step's No-AI way.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum FallbackKind {
    /// Still invalid after the whole ladder; the last messages.
    Invalid(Vec<String>),
    /// The provider failed (after its own retries for a busy answer).
    Provider(String),
    /// The model declined to answer.
    Declined,
    /// One record alone is larger than the input limit.
    TooLarge,
    /// The budget ran out during the ladder; this unit waits, it does not count as failed.
    Budget(BudgetRefusal),
}

/// Records without an answer.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Fallback {
    /// The records of the unit.
    pub record_ids: Vec<String>,
    /// Why.
    pub kind: FallbackKind,
}

/// What a call did.
#[derive(Debug, Clone, PartialEq)]
pub struct CallResult {
    /// Where the payload went.
    pub target: Target,
    /// Validated answers: one, or several after the input was halved.
    pub parts: Vec<Part>,
    /// Units without an answer.
    pub fallback: Vec<Fallback>,
    /// Records the gate took out, with the reason.
    pub withheld: Vec<(String, Withheld)>,
    /// Secrets the gate replaced before sending.
    pub redactions: usize,
    /// Tokens of all requests of this call.
    pub usage: Usage,
    /// Cost of all requests of this call.
    pub cost: f64,
    /// Requests that reached a provider (cache hits are not among them).
    pub provider_calls: u32,
}

/// Result of [`Llm::call`].
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// The call ran (or was answered from the cache).
    Answered(CallResult),
    /// A gate refused; nothing was sent.
    Refused(Refusal),
}

impl Outcome {
    /// The result, if the call ran.
    #[must_use]
    pub fn answered(self) -> Option<CallResult> {
        match self {
            Self::Answered(r) => Some(r),
            Self::Refused(_) => None,
        }
    }

    /// The refusal, if a gate stopped the call.
    #[must_use]
    pub fn refusal(&self) -> Option<&Refusal> {
        match self {
            Self::Refused(r) => Some(r),
            Self::Answered(_) => None,
        }
    }
}

/// The wrapper with everything it needs from outside.
pub struct Llm<'a> {
    /// The store (settings, accounts, usage, cache, egress log).
    pub conn: &'a Connection,
    /// Time.
    pub clock: &'a dyn Clock,
    /// Token counter.
    pub tok: &'a dyn Tokens,
    /// Waits between attempts.
    pub sleeper: &'a dyn Sleeper,
    /// Randomness of the backoff.
    pub jitter: &'a dyn Jitter,
    /// The owner's time zone, for the calendar month of the budget.
    pub tz: jiff::tz::TimeZone,
}

impl std::fmt::Debug for Llm<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Llm").finish_non_exhaustive()
    }
}

struct Run<'a> {
    spec: &'a CallSpec<'a>,
    prepared: &'a Prepared,
    system: String,
    result: CallResult,
    /// The budget said no: stop sending, hand the rest back as waiting.
    budget_stop: Option<BudgetRefusal>,
}

enum Tried {
    Valid(Part),
    Invalid(Vec<String>),
    TooLarge,
    Failed(FallbackKind),
}

enum Sent {
    Answer(LlmResponse),
    Stopped(FallbackKind),
}

/// What one request of a unit needs: who is asked, on whose account, for which records, under which
/// cache key.
struct Unit<'a> {
    provider: &'a dyn Provider,
    account: &'a Account,
    idx: &'a [usize],
    key: [u8; 32],
}

enum Asked {
    /// Settled: valid, or failed for a reason the ladder does not cure.
    Done(Tried),
    /// The answer and what is wrong with it.
    Invalid(LlmResponse, Vec<String>),
}

fn as_i64(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

impl Llm<'_> {
    /// Ask a model, through every gate. `Err` only for store errors and for a schema this module
    /// cannot check; everything else is an [`Outcome`].
    pub fn call(&self, spec: &CallSpec<'_>, route: &Route<'_>) -> Result<Outcome> {
        let unknown = validate::unsupported_keywords(spec.schema);
        if !unknown.is_empty() {
            return Err(Error::Invalid(format!(
                "schema {} uses keywords the validator does not cover: {}",
                spec.schema_version,
                unknown.join(", ")
            )));
        }
        let target = if route.provider.is_remote() {
            Target::Remote
        } else {
            Target::Local
        };
        // 1.–3. mode, space cap, the gate of §2.5
        let (prepared, system) = match self.gates(spec, route, target)? {
            Ok(passed) => passed,
            Err(refusal) => return Ok(Outcome::Refused(refusal)),
        };
        // 4. provider chosen
        let Some(account) = Account::for_provider(self.conn, route.provider.name())? else {
            return Ok(Outcome::Refused(Refusal::ProviderNotChosen {
                provider: route.provider.name().to_string(),
            }));
        };
        let mut run = Run {
            spec,
            prepared: &prepared,
            system,
            result: CallResult {
                target,
                parts: Vec::new(),
                fallback: Vec::new(),
                withheld: prepared.withheld.clone(),
                redactions: prepared.redactions,
                usage: Usage::default(),
                cost: 0.0,
                provider_calls: 0,
            },
            budget_stop: None,
        };
        let all: Vec<usize> = (0..prepared.records.len()).collect();
        self.unit(&mut run, route, &account, &all)?;
        // a budget stop before anything was sent or answered is a refusal of the whole call
        if let Some(why) = &run.budget_stop {
            if run.result.provider_calls == 0 && run.result.parts.is_empty() {
                return Ok(Outcome::Refused(Refusal::Budget(why.clone())));
            }
        }
        Ok(Outcome::Answered(run.result))
    }

    /// Mode, space cap and the gate of §2.5. On success: the records that may leave and the system
    /// prompt, both through the second check.
    fn gates(
        &self,
        spec: &CallSpec<'_>,
        route: &Route<'_>,
        target: Target,
    ) -> Result<std::result::Result<(Prepared, String), Refusal>> {
        // 1. mode
        let step_mode = MemorySettings::load(self.conn)?.step_mode(spec.step);
        match (step_mode, target) {
            (Mode::NoAi, _) => return Ok(Err(Refusal::ModeNoAi)),
            (Mode::Local, Target::Remote) => return Ok(Err(Refusal::ModeLocalOnly)),
            _ => {}
        }
        // 2. space cap
        let local_available = route.local_available || target == Target::Local;
        if spec.mixing == Mixing::Strictest {
            let accesses = spec
                .records
                .iter()
                .filter(|r| r.visible().is_none())
                .map(|r| r.access);
            let allowed = unit_mode(step_mode, accesses, local_available);
            let fits = match allowed {
                Mode::Api => true,
                Mode::Local => target == Target::Local,
                Mode::NoAi => false,
            };
            if !fits {
                return Ok(Err(Refusal::SpaceCap { allowed }));
            }
        }
        // 3. the gate of §2.5
        let opts = GateOptions {
            target,
            known_persons: spec.known_persons,
            pseudonymize_local: spec.pseudonymize_local,
        };
        let n = spec.records.len();
        let prepared = match payload::prepare(spec.records, spec.context, &opts, self.tok) {
            Ok(p) => p,
            Err(stop) => {
                let refusal = match stop {
                    GateStop::SpaceAccess => Refusal::SpaceCap {
                        allowed: unit_mode(
                            step_mode,
                            spec.records.iter().map(|r| r.access),
                            local_available,
                        ),
                    },
                    GateStop::NothingLeft => Refusal::NothingToSend,
                    GateStop::SecretInContext => Refusal::SecondCheck { part: "context" },
                    GateStop::TooLittleLeft => Refusal::SecondCheck {
                        part: "too_little_left",
                    },
                };
                if matches!(refusal, Refusal::SecondCheck { .. }) {
                    self.log_egress(route.provider, 0, n, n, "blocked")?;
                }
                return Ok(Err(refusal));
            }
        };
        let mut system = super::system_prompt(spec.system);
        if !route.provider.caps().json_schema {
            system.push_str("\n\nJSON schema of the answer:\n");
            system.push_str(&spec.schema.to_string());
        }
        for (part, text) in [("system", system.as_str()), ("task", spec.task)] {
            if !payload::clean(text) {
                let n = prepared.records.len();
                self.log_egress(route.provider, 0, n, n, "blocked")?;
                return Ok(Err(Refusal::SecondCheck { part }));
            }
        }
        Ok(Ok((prepared, system)))
    }

    /// The retry ladder of §3.4 for the records at `idx`.
    fn unit(
        &self,
        run: &mut Run<'_>,
        route: &Route<'_>,
        account: &Account,
        idx: &[usize],
    ) -> Result<()> {
        // rungs 1 and 2: the call, then the same call with the repair message
        let errors = match self.attempt(run, route.provider, account, idx, true)? {
            Tried::Valid(part) => {
                run.result.parts.push(part);
                return Ok(());
            }
            Tried::Failed(kind) => {
                Self::give_up(run, idx, kind);
                return Ok(());
            }
            Tried::TooLarge => None,
            Tried::Invalid(errors) => Some(errors),
        };
        // rung 3: halve the input, both halves on their own
        if idx.len() > 1 {
            let (a, b) = idx.split_at(idx.len() / 2);
            for half in [a, b] {
                self.half(run, route, account, half)?;
            }
            return Ok(());
        }
        // a single record cannot be halved: straight to rung 4
        if let Some(errors) = errors {
            return self.stronger(run, route, idx, errors);
        }
        Self::give_up(run, idx, FallbackKind::TooLarge);
        Ok(())
    }

    fn half(
        &self,
        run: &mut Run<'_>,
        route: &Route<'_>,
        account: &Account,
        idx: &[usize],
    ) -> Result<()> {
        match self.attempt(run, route.provider, account, idx, false)? {
            Tried::Valid(part) => run.result.parts.push(part),
            Tried::Failed(kind) => Self::give_up(run, idx, kind),
            // still too large for one request: keep halving (this is no retry, nothing was sent)
            Tried::TooLarge if idx.len() > 1 => {
                let (a, b) = idx.split_at(idx.len() / 2);
                for h in [a, b] {
                    self.half(run, route, account, h)?;
                }
            }
            Tried::TooLarge => Self::give_up(run, idx, FallbackKind::TooLarge),
            Tried::Invalid(errors) => self.stronger(run, route, idx, errors)?,
        }
        Ok(())
    }

    /// Rung 4: the stronger tier, if the call ran on the light one. After it: the No-AI way.
    fn stronger(
        &self,
        run: &mut Run<'_>,
        route: &Route<'_>,
        idx: &[usize],
        errors: Vec<String>,
    ) -> Result<()> {
        let other = route
            .escalate
            .filter(|e| e.name() != route.provider.name() || e.model() != route.provider.model());
        let Some(strong) = other else {
            Self::give_up(run, idx, FallbackKind::Invalid(errors));
            return Ok(());
        };
        // the stronger model passes the same gates: same place or stricter, and chosen by the owner
        let fits = !strong.is_remote() || run.result.target == Target::Remote;
        let account = if fits {
            Account::for_provider(self.conn, strong.name())?
        } else {
            None
        };
        let Some(account) = account else {
            Self::give_up(run, idx, FallbackKind::Invalid(errors));
            return Ok(());
        };
        match self.attempt(run, strong, &account, idx, false)? {
            Tried::Valid(part) => run.result.parts.push(part),
            Tried::Failed(kind) => Self::give_up(run, idx, kind),
            Tried::TooLarge => Self::give_up(run, idx, FallbackKind::TooLarge),
            Tried::Invalid(errors) => Self::give_up(run, idx, FallbackKind::Invalid(errors)),
        }
        Ok(())
    }

    fn give_up(run: &mut Run<'_>, idx: &[usize], kind: FallbackKind) {
        let record_ids = idx
            .iter()
            .filter_map(|i| run.prepared.records.get(*i))
            .map(|r| r.id.clone())
            .collect();
        tracing::info!(
            event = "llm.fallback",
            step = run.spec.step,
            records = idx.len()
        );
        run.result.fallback.push(Fallback { record_ids, kind });
    }

    /// One request for the records at `idx`, with the repair turn if asked for.
    fn attempt(
        &self,
        run: &mut Run<'_>,
        provider: &dyn Provider,
        account: &Account,
        idx: &[usize],
        repair: bool,
    ) -> Result<Tried> {
        if let Some(why) = &run.budget_stop {
            return Ok(Tried::Failed(FallbackKind::Budget(why.clone())));
        }
        let spec = run.spec;
        let request = LlmRequest::passed(
            run.system.clone(),
            vec![Message {
                role: Role::User,
                content: run.prepared.user_message(idx, spec.task),
            }],
            spec.max_tokens,
            spec.temperature,
            Some(spec.schema.clone()),
            spec.schema_version,
        );
        if self.tok.count(&request.outgoing_text()) > spec.max_input_tokens as usize {
            return Ok(Tried::TooLarge);
        }
        // 5. cache
        let key = cache::key(
            spec.step,
            spec.prompt_version,
            spec.schema_version,
            provider.model(),
            &cache::input_hash(&request),
        );
        if let Some(value) = cache::get(self.conn, &key)? {
            let part = Self::finish(run, idx, value, provider.model(), true);
            return Ok(Tried::Valid(part));
        }
        let unit = Unit {
            provider,
            account,
            idx,
            key,
        };
        // 6. budget, 7. request, 8. validation
        let (first, errors) = match self.ask(run, &unit, &request)? {
            Asked::Done(tried) => return Ok(tried),
            Asked::Invalid(answer, errors) => (answer, errors),
        };
        if !repair {
            return Ok(Tried::Invalid(errors));
        }
        // rung 2: the old output as an assistant turn, then the repair message
        let listed: Vec<&str> = errors
            .iter()
            .take(MAX_REPAIR_ERRORS)
            .map(String::as_str)
            .collect();
        let repair_msg = format!(
            "Your previous output was invalid: {}. Return the corrected JSON only.",
            listed.join("; ")
        );
        // the old output goes back to where it came from; it still passes the second check
        if first.text.trim().is_empty()
            || !payload::clean(&first.text)
            || !payload::clean(&repair_msg)
        {
            return Ok(Tried::Invalid(errors));
        }
        let mut messages = request.messages.clone();
        messages.push(Message {
            role: Role::Assistant,
            content: first.text,
        });
        messages.push(Message {
            role: Role::User,
            content: repair_msg,
        });
        let second = LlmRequest::passed(
            request.system.clone(),
            messages,
            spec.max_tokens,
            spec.temperature,
            Some(spec.schema.clone()),
            spec.schema_version,
        );
        Ok(match self.ask(run, &unit, &second)? {
            Asked::Done(tried) => tried,
            Asked::Invalid(_, errors) => Tried::Invalid(errors),
        })
    }

    /// Send one request and validate the answer. A valid answer is cached under the unit's key.
    fn ask(&self, run: &mut Run<'_>, unit: &Unit<'_>, request: &LlmRequest) -> Result<Asked> {
        let spec = run.spec;
        let answer = match self.send(run, unit.provider, unit.account, request, unit.idx.len())? {
            Sent::Answer(r) => r,
            Sent::Stopped(kind) => return Ok(Asked::Done(Tried::Failed(kind))),
        };
        if answer.stop == Stop::Refusal {
            return Ok(Asked::Done(Tried::Failed(FallbackKind::Declined)));
        }
        let outgoing = unit.idx.iter().filter_map(|i| run.prepared.records.get(*i));
        let handles: HashSet<String> = outgoing.clone().map(|r| r.handle.clone()).collect();
        match Self::check(spec, &answer.text, &handles) {
            Ok(value) => {
                let record_ids: Vec<String> = outgoing.map(|r| r.id.clone()).collect();
                store(
                    self.conn,
                    Pending::Cache {
                        key: unit.key,
                        step: spec.step.to_string(),
                        model: unit.provider.model().to_string(),
                        value: value.clone(),
                        record_ids,
                        at_ms: self.clock.now_ms(),
                    },
                )?;
                let part = Self::finish(run, unit.idx, value, &answer.model, false);
                Ok(Asked::Done(Tried::Valid(part)))
            }
            Err(errors) => Ok(Asked::Invalid(answer, errors)),
        }
    }

    /// §3.3 steps 1–3 on an answer text: the validated JSON, or the messages for the repair turn.
    fn check(
        spec: &CallSpec<'_>,
        text: &str,
        handles: &HashSet<String>,
    ) -> std::result::Result<Value, Vec<String>> {
        let value = validate::extract_json(text).map_err(|e| vec![e])?;
        let mut errors = validate::check_schema(spec.schema, &value);
        errors.extend(validate::check_handles(&value, "r", handles));
        errors.extend(validate::check_confidences(&value));
        if errors.is_empty() {
            if let Some(semantic) = spec.semantic {
                errors.extend(semantic(&value));
            }
        }
        if errors.is_empty() {
            Ok(value)
        } else {
            Err(errors)
        }
    }

    /// Names back, quotes checked against the stored texts.
    fn finish(run: &Run<'_>, idx: &[usize], mut value: Value, model: &str, cached: bool) -> Part {
        run.prepared.pseudonyms.restore_value(&mut value);
        let texts = run.prepared.texts(idx);
        let evidence = validate::verify_evidence(&mut value, &texts);
        let unknown_handles = validate::attach_record_ids(&mut value, &texts);
        Part {
            value,
            unknown_handles,
            handles: texts.into_iter().map(|(h, (id, _))| (h, id)).collect(),
            cached,
            model: model.to_string(),
            evidence,
        }
    }

    /// Budget check, then the request with the backoff for a busy provider. Usage of every answer is
    /// written, whether the answer turns out valid or not: it was paid for.
    fn send(
        &self,
        run: &mut Run<'_>,
        provider: &dyn Provider,
        account: &Account,
        request: &LlmRequest,
        segments: usize,
    ) -> Result<Sent> {
        let spec = run.spec;
        let price = provider.price();
        let text = request.outgoing_text();
        let tokens_in = u64::try_from(self.tok.count(&text)).unwrap_or(u64::MAX);
        let ask = Ask {
            step: spec.step,
            priority: spec.priority,
            call_max_cost: price
                .map(|p| tokens_f64(tokens_in) * p.p_in + f64::from(spec.max_tokens) * p.p_out),
            call_max_tokens: tokens_in + u64::from(spec.max_tokens),
        };
        if let Err(why) = budget::check(self.conn, account, &ask, self.clock.now_ms(), &self.tz)? {
            run.budget_stop = Some(why.clone());
            return Ok(Sent::Stopped(FallbackKind::Budget(why)));
        }
        let withheld = run.prepared.withheld.len();
        for attempt in 0..MAX_BUSY_ATTEMPTS {
            let awake_from = std::time::Instant::now();
            let t0 = self.clock.now_ms();
            let answer = provider.complete(request);
            let t1 = self.clock.now_ms();
            let awake = i64::try_from(awake_from.elapsed().as_millis()).unwrap_or(i64::MAX);
            run.result.provider_calls += 1;
            match answer {
                Ok(resp) => {
                    let call_cost = price.map_or(0.0, |p| cost(&resp.usage, &p, false));
                    store(
                        self.conn,
                        Pending::Usage {
                            account_id: account.id.clone(),
                            run_id: spec.run_id.map(str::to_string),
                            job_id: spec.job_id.map(str::to_string),
                            step: spec.step.to_string(),
                            model: provider.model().to_string(),
                            usage: resp.usage,
                            batch_api: false,
                            cost_usd: call_cost,
                            duration_ms: budget::busy_ms(t1 - t0, awake),
                            at_ms: t1,
                        },
                    )?;
                    run.result.usage.add(&resp.usage);
                    run.result.cost += call_cost;
                    self.log_egress(provider, text.len(), segments, withheld, "sent")?;
                    return Ok(Sent::Answer(resp));
                }
                Err(e) => {
                    self.log_egress(provider, text.len(), segments, withheld, "failed")?;
                    tracing::warn!(event = "llm.provider_error", step = spec.step, error = %e);
                    if let (Billing::Quota, ProviderError::Busy { retry_after_s, .. }) =
                        (account.billing, &e)
                    {
                        // a subscription reported its limit: pause until the reset it names, else
                        // for an hour (§2.6); no backoff loop against a used-up window
                        let wait_ms = retry_after_s.map_or(budget::QUOTA_PAUSE_MS, |s| {
                            i64::try_from(s).unwrap_or(i64::MAX).saturating_mul(1000)
                        });
                        let until_ms = t1.saturating_add(wait_ms);
                        store(
                            self.conn,
                            Pending::Pause {
                                account_id: account.id.clone(),
                                until_ms: Some(until_ms),
                            },
                        )?;
                        let why = BudgetRefusal::AccountPaused { until_ms };
                        run.budget_stop = Some(why.clone());
                        return Ok(Sent::Stopped(FallbackKind::Budget(why)));
                    }
                    if !e.is_transient() || attempt + 1 == MAX_BUSY_ATTEMPTS {
                        return Ok(Sent::Stopped(FallbackKind::Provider(e.to_string())));
                    }
                    let retry_after = match e {
                        ProviderError::Busy { retry_after_s, .. } => retry_after_s,
                        _ => None,
                    };
                    self.sleeper
                        .sleep_ms(backoff_ms(attempt, self.jitter.unit(), retry_after));
                }
            }
        }
        Ok(Sent::Stopped(FallbackKind::Provider("busy".into())))
    }

    /// One line in `egress_log`: where, how much, how it ended — never what.
    fn log_egress(
        &self,
        provider: &dyn Provider,
        bytes: usize,
        segments: usize,
        withheld: usize,
        outcome: &'static str,
    ) -> Result<()> {
        store(
            self.conn,
            Pending::Egress {
                host: provider.host(),
                bytes,
                segments,
                withheld,
                outcome,
                at_ms: self.clock.now_ms(),
            },
        )
    }
}
