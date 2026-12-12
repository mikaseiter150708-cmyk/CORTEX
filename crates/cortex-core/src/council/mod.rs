//! Council (spec 13 §1): one hard question to several models with the same memory, checked by each
//! other and on this Mac, composed with the origin of every sentence, and a score per model × task
//! kind that learns from it.
//!
//! The stages ARRIVE → RECALL → DECOMPOSE → SOLVE → VERIFY → COMPOSE → ANSWER → LEARN each leave rows
//! in `council_steps`; the run itself is a row of `council_runs`. Rules of 13 §1.2:
//!
//! * **Budget first:** the cost is estimated before anything is sent (tokens × models × stages);
//!   above the limit (`max_cost_usd`, standard 0.50) the run stops as `over_budget` and asks.
//! * **Same context for all:** one recall, one block; its SHA-256 is `council_runs.recall_hash`, and
//!   every member gets exactly these bytes.
//! * **Spaces per provider:** with a cloud model among the members the recall is made for a remote
//!   destination, so `local_only` spaces stay out for everyone; what was left out is said.
//! * **No fake agreement:** members that disagree are shown side by side, `agreement = disputed`.
//! * **Abort at any time:** the flag is looked at before every call; what was paid is shown.
//!
//! The models are behind [`Member`]. No provider is wired into the service yet (05 §2.3), so the
//! service runs without members and says so; tests and the demo use scripted members.
#![allow(
    clippy::format_push_string,
    clippy::type_complexity,
    clippy::too_many_lines,
    clippy::needless_range_loop,
    clippy::if_not_else,
    clippy::case_sensitive_file_extension_comparisons,
    clippy::map_unwrap_or,
    reason = "SQL rows read into tuples, answers built up from parts, paths compared as the transcript writes them"
)]

pub mod check;
pub mod router;
pub mod views;

use crate::error::{Error, Result};
use crate::ids::new_id;
use crate::ingest::chunk::Tokens;
use crate::recall::{self, Destination, RecallRequest};
use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicBool, Ordering};

/// Standard cost limit of one Council (13 §1.2), USD.
pub const DEFAULT_MAX_COST_USD: f64 = 0.50;
/// Members of a Council: 2 to 5, standard 3.
pub const MIN_MEMBERS: usize = 2;
/// Most members.
pub const MAX_MEMBERS: usize = 5;
/// Sub-questions of a decomposed question.
pub const MAX_SUBQUESTIONS: usize = 7;
/// Expected answer length for the estimate, tokens.
const EST_ANSWER: u64 = 600;
/// Recall budget of the shared block.
const BLOCK_BUDGET: u32 = 2_000;

/// What one call to a member asks for.
#[derive(Debug, Clone, Copy)]
pub enum Task<'a> {
    /// Split the question into 2–7 sub-questions, one per line.
    Decompose {
        /// The question.
        question: &'a str,
        /// The shared memory block.
        block: &'a str,
    },
    /// Answer one sub-question.
    Solve {
        /// The whole question.
        question: &'a str,
        /// The sub-question.
        sub: &'a str,
        /// The shared memory block.
        block: &'a str,
    },
    /// Check another member's answer: reply `OK` or `REJECT: <reason>`.
    Verify {
        /// The sub-question.
        sub: &'a str,
        /// The shared memory block.
        block: &'a str,
        /// The answer under test.
        answer: &'a str,
        /// Who wrote it.
        author: &'a str,
    },
}

impl Task<'_> {
    /// The shared block the call carries.
    #[must_use]
    pub fn block(&self) -> &str {
        match self {
            Self::Decompose { block, .. }
            | Self::Solve { block, .. }
            | Self::Verify { block, .. } => block,
        }
    }
}

/// A member's answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    /// Text.
    pub text: String,
    /// Tokens sent.
    pub tokens_in: u64,
    /// Tokens received.
    pub tokens_out: u64,
    /// Cost, USD.
    pub cost_usd: f64,
}

/// A model in the Council.
pub trait Member: Send + Sync {
    /// Name as shown and scored (`claude`, `gpt`, `gemini`, `local`).
    fn name(&self) -> &str;
    /// Runs on this Mac (may see `local_only` spaces).
    fn is_local(&self) -> bool;
    /// Estimated cost of a call, USD.
    fn price(&self, tokens_in: u64, tokens_out: u64) -> f64;
    /// Ask. `Err` = the call failed (the stage notes it and goes on without this member).
    fn ask(&self, task: Task<'_>) -> std::result::Result<Reply, String>;
}

/// A Council question.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    /// The question.
    pub question: String,
    /// `ui`, `cli` or `mcp:<client>`.
    pub origin: String,
    /// Cost limit, USD (`None`: `settings['council.max_cost_usd']`, else 0.50).
    pub max_cost_usd: Option<f64>,
    /// Decompose: `None` = by the question's shape.
    pub decompose: Option<bool>,
    /// The person said yes to an estimate above the limit.
    pub confirmed: bool,
}

impl Request {
    /// A question from `origin` with the standard settings.
    #[must_use]
    pub fn new(question: &str, origin: &str) -> Self {
        Self {
            question: question.into(),
            origin: origin.into(),
            max_cost_usd: None,
            decompose: None,
            confirmed: false,
        }
    }
}

/// What the engine needs from outside.
pub struct Env<'a> {
    /// The store (written: runs, steps, recall log, scores).
    pub conn: &'a Connection,
    /// Time.
    pub clock: &'a dyn crate::clock::Clock,
    /// Token counter for the recall packer and the estimate.
    pub tokens: &'a dyn Tokens,
    /// Set to stop the run.
    pub abort: &'a AtomicBool,
}

impl std::fmt::Debug for Env<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Env").finish_non_exhaustive()
    }
}

/// One sentence of the final answer with where it comes from.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Sentence {
    /// The sentence.
    pub text: String,
    /// Member that wrote it.
    pub model: String,
    /// Index of the sub-question.
    pub sub: usize,
    /// Memory items it rests on (ids from the shared block).
    pub sources: Vec<String>,
    /// `2/3`: members whose answer to this sub-question was kept.
    pub agreed_by: String,
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Outcome {
    /// Answered.
    Done {
        /// `agreed`, `partial` or `disputed`.
        agreement: String,
        /// The answer, Markdown, with origins.
        answer_md: String,
        /// Every sentence with its origin.
        sentences: Vec<Sentence>,
    },
    /// The estimate is above the limit; nothing was sent.
    OverBudget {
        /// Estimated cost, USD.
        estimate_usd: f64,
        /// The limit.
        limit_usd: f64,
    },
    /// Stopped by the person.
    Aborted {
        /// Stage it stopped in.
        stage: String,
    },
    /// Fewer than two members could take part.
    NoMembers {
        /// Why.
        message: String,
    },
}

/// The result of a run.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Ran {
    /// `cou_…`
    pub run_id: String,
    /// Task kind.
    pub task_kind: String,
    /// How it ended.
    pub outcome: Outcome,
    /// What was paid, USD (also when aborted).
    pub cost_usd: f64,
    /// Estimate before the run, USD.
    pub estimate_usd: f64,
    /// SHA-256 of the shared block, hex.
    pub recall_hash: Option<String>,
    /// Notes shown with the answer (left-out spaces, failed members, cross-field hints).
    pub notes: Vec<String>,
    /// Answers kept / declined at VERIFY.
    pub kept: usize,
    /// Declined.
    pub declined: usize,
}

struct Run<'a> {
    env: &'a Env<'a>,
    id: String,
    cost: f64,
}

impl Run<'_> {
    #[allow(clippy::too_many_arguments, reason = "one step row")]
    fn step(
        &self,
        stage: &str,
        model: Option<&str>,
        sub: Option<usize>,
        content: &str,
        verdict: Option<&str>,
        reason: Option<&str>,
        reply: Option<&Reply>,
    ) -> Result<()> {
        self.env.conn.execute(
            "INSERT INTO council_steps(id, run_id, stage, model, subquestion_idx, content, verdict, reason,
               tokens_in, tokens_out, cost_minor, created_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
            params![
                new_id("cst"),
                self.id,
                stage,
                model,
                sub.map(|s| i64::try_from(s).unwrap_or(0)),
                content,
                verdict,
                reason,
                reply.map(|r| i64::try_from(r.tokens_in).unwrap_or(i64::MAX)),
                reply.map(|r| i64::try_from(r.tokens_out).unwrap_or(i64::MAX)),
                reply.map(|r| cents(r.cost_usd)),
                self.env.clock.now_ms(),
            ],
        )?;
        Ok(())
    }

    fn ask(
        &mut self,
        m: &dyn Member,
        task: Task<'_>,
    ) -> Option<std::result::Result<Reply, String>> {
        if self.env.abort.load(Ordering::SeqCst) {
            return None;
        }
        let r = m.ask(task);
        if let Ok(reply) = &r {
            self.cost += reply.cost_usd;
        }
        Some(r)
    }

    fn finish(&self, status: &str, answer: Option<&str>, agreement: Option<&str>) -> Result<()> {
        self.env.conn.execute(
            "UPDATE council_runs SET status = ?2, finished_at = ?3, cost_minor = ?4, answer_md = ?5, agreement = ?6 WHERE id = ?1",
            params![self.id, status, self.env.clock.now_ms(), cents(self.cost), answer, agreement],
        )?;
        Ok(())
    }
}

/// USD → cents, rounded up so a paid call never shows as free.
#[must_use]
pub fn cents(usd: f64) -> i64 {
    #[allow(clippy::cast_possible_truncation, reason = "cents of one run")]
    let c = (usd * 100.0).ceil() as i64;
    c.max(0)
}

fn should_decompose(q: &str) -> bool {
    let questions = q.matches('?').count();
    let ands = q.to_lowercase().matches(" and ").count();
    q.split_whitespace().count() > 25 || questions >= 2 || (ands >= 2 && q.len() > 80)
}

fn hash_hex(block: &str) -> String {
    hex::encode(Sha256::digest(block.as_bytes()))
}

fn words(s: &str) -> std::collections::HashSet<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 3)
        .map(str::to_lowercase)
        .collect()
}

/// The estimate of 13 §1.2: (block + question) in and an answer out, per member, for SOLVE and for
/// each cross-check of VERIFY, plus DECOMPOSE once.
#[must_use]
pub fn estimate(members: &[&dyn Member], block_tokens: u64, q_tokens: u64, subs: usize) -> f64 {
    let n = members.len();
    let subs = u64::try_from(subs.max(1)).unwrap_or(1);
    let input = block_tokens + q_tokens;
    let mut total = 0.0;
    for m in members {
        total += m.price(input, EST_ANSWER) * f64::from(u32::try_from(subs).unwrap_or(1));
        let checks = u64::try_from(n.saturating_sub(1)).unwrap_or(0) * subs;
        total += m.price(input + EST_ANSWER, 20) * f64::from(u32::try_from(checks).unwrap_or(0));
    }
    if let Some(p) = members.first() {
        total += p.price(input, 200);
    }
    total
}

/// One answer at VERIFY.
struct Answer {
    sub: usize,
    model: String,
    text: String,
    local_fail: Vec<String>,
    rejects: Vec<(String, String)>,
    checks: usize,
    kept: bool,
}

/// Run a Council. `env.conn` is the writer outside a transaction: the recall writes its log in a
/// transaction of its own, and every stage stays written even when a later one fails.
#[allow(clippy::too_many_lines, reason = "the eight stages in order")]
pub fn run(env: &Env<'_>, req: &Request, members: &[&dyn Member]) -> Result<Ran> {
    let now = env.clock.now_ms();
    let kind = check::task_kind(&req.question);
    let origin_ok = ["ui", "cli"].contains(&req.origin.as_str()) || req.origin.starts_with("mcp:");
    if !origin_ok || req.question.trim().is_empty() {
        return Err(Error::Invalid(
            "council: question and origin ui|cli|mcp:<client>".into(),
        ));
    }
    let names: Vec<&str> = members.iter().map(|m| m.name()).collect();
    let id = new_id("cou");
    let limit = req.max_cost_usd.unwrap_or_else(|| {
        crate::db::get_setting(env.conn, "council.max_cost_usd")
            .ok()
            .flatten()
            .and_then(|v| v.as_f64())
            .unwrap_or(DEFAULT_MAX_COST_USD)
    });
    env.conn.execute(
        "INSERT INTO council_runs(id, question, origin, task_kind, models_json, status, max_cost_minor, started_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 'running', ?6, ?7)",
        params![id, req.question, req.origin, kind, json!(names).to_string(), cents(limit), now],
    )?;
    let mut run = Run {
        env,
        id: id.clone(),
        cost: 0.0,
    };
    let mut notes = Vec::new();
    // ARRIVE
    run.step(
        "arrive",
        None,
        None,
        &req.question,
        None,
        Some(&req.origin),
        None,
    )?;
    if members.len() < MIN_MEMBERS || members.len() > MAX_MEMBERS {
        let message = if members.is_empty() {
            "No model is set up. A Council needs 2 to 5 models; the record answers on its own with Ask.".to_string()
        } else {
            format!("A Council needs 2 to 5 models, {} given.", members.len())
        };
        run.step("answer", None, None, &message, None, None, None)?;
        run.finish("aborted", Some(&message), None)?;
        return Ok(Ran {
            run_id: id,
            task_kind: kind.into(),
            outcome: Outcome::NoMembers { message },
            cost_usd: 0.0,
            estimate_usd: 0.0,
            recall_hash: None,
            notes,
            kept: 0,
            declined: 0,
        });
    }
    // RECALL: one block for all; remote members keep local_only spaces out for everyone
    let any_remote = members.iter().any(|m| !m.is_local());
    let dest = if any_remote {
        Destination::Remote
    } else {
        Destination::Local
    };
    let mut rq = RecallRequest::new(&req.question, "council");
    rq.destination = Some(dest);
    rq.budget_tokens = BLOCK_BUDGET;
    rq.channel = "api".into();
    rq.tool = "council".into();
    let renv = recall::Env {
        now_ms: now,
        caches: None,
        embedder: None,
        tokens: env.tokens,
    };
    let answer = recall::recall(env.conn, &renv, &rq)?;
    recall::log::write(env.conn, &rq, &answer, now)?;
    if any_remote {
        let mut local = rq.clone();
        local.destination = Some(Destination::Local);
        let wider = recall::recall(env.conn, &renv, &local)?;
        let have: std::collections::HashSet<&str> =
            answer.items.iter().map(|i| i.object_id.as_str()).collect();
        let left = wider
            .items
            .iter()
            .filter(|i| !have.contains(i.object_id.as_str()))
            .count();
        if left > 0 {
            let remote: Vec<&str> = members
                .iter()
                .filter(|m| !m.is_local())
                .map(|m| m.name())
                .collect();
            notes.push(format!(
                "{left} entries from local-only spaces were left out: {} runs in the cloud and there is no answer without them from a local model alone.",
                remote.join(", ")
            ));
        }
    }
    let block = answer.text.clone();
    let rhash = Sha256::digest(block.as_bytes());
    env.conn.execute(
        "UPDATE council_runs SET recall_id = ?2, recall_hash = ?3 WHERE id = ?1",
        params![id, answer.recall_id, rhash.as_slice()],
    )?;
    let cross: Vec<String> = answer
        .context
        .iter()
        .filter_map(|c| c.other_field.as_ref().map(|f| format!("{} ({f})", c.id)))
        .collect();
    if !cross.is_empty() {
        notes.push(format!(
            "cross-field: the record holds {} entr{} from another field: {}",
            cross.len(),
            if cross.len() == 1 { "y" } else { "ies" },
            cross.join(", ")
        ));
    }
    let used: Vec<String> = answer
        .items
        .iter()
        .map(|i| format!("{} {}", i.section, i.object_id))
        .collect();
    run.step(
        "recall",
        None,
        None,
        &json!({"items": used, "hash": hash_hex(&block), "cross_field": cross, "notes": notes})
            .to_string(),
        None,
        None,
        None,
    )?;
    // budget first
    let block_tokens = u64::try_from(env.tokens.count(&block)).unwrap_or(0);
    let q_tokens = u64::try_from(env.tokens.count(&req.question)).unwrap_or(0);
    let decompose = req
        .decompose
        .unwrap_or_else(|| should_decompose(&req.question));
    let est = estimate(
        members,
        block_tokens,
        q_tokens,
        if decompose { 3 } else { 1 },
    );
    if est > limit && !req.confirmed {
        run.step(
            "answer",
            None,
            None,
            &format!("Estimated ${est:.2}, above the limit of ${limit:.2}. Nothing was sent; confirm to run."),
            None,
            None,
            None,
        )?;
        run.finish("over_budget", None, None)?;
        return Ok(Ran {
            run_id: id,
            task_kind: kind.into(),
            outcome: Outcome::OverBudget {
                estimate_usd: est,
                limit_usd: limit,
            },
            cost_usd: 0.0,
            estimate_usd: est,
            recall_hash: Some(hash_hex(&block)),
            notes,
            kept: 0,
            declined: 0,
        });
    }
    macro_rules! aborted {
        ($stage:expr) => {{
            run.step(
                "answer",
                None,
                None,
                &format!("Stopped during {}. Paid so far: ${:.4}.", $stage, run.cost),
                None,
                None,
                None,
            )?;
            run.finish("aborted", None, None)?;
            return Ok(Ran {
                run_id: id,
                task_kind: kind.into(),
                outcome: Outcome::Aborted {
                    stage: $stage.into(),
                },
                cost_usd: run.cost,
                estimate_usd: est,
                recall_hash: Some(hash_hex(&block)),
                notes,
                kept: 0,
                declined: 0,
            });
        }};
    }
    // DECOMPOSE
    let mut subs: Vec<String> = vec![req.question.clone()];
    if decompose {
        let planner = members[0];
        match run.ask(
            planner,
            Task::Decompose {
                question: &req.question,
                block: &block,
            },
        ) {
            None => aborted!("decompose"),
            Some(Ok(reply)) => {
                let parts: Vec<String> = reply
                    .text
                    .lines()
                    .map(|l| {
                        l.trim()
                            .trim_start_matches(|c: char| {
                                c.is_ascii_digit() || matches!(c, '.' | ')' | '-' | '*')
                            })
                            .trim()
                            .to_string()
                    })
                    .filter(|l| !l.is_empty())
                    .take(MAX_SUBQUESTIONS)
                    .collect();
                if parts.len() >= 2 {
                    subs = parts;
                }
                for (i, s) in subs.iter().enumerate() {
                    run.step(
                        "decompose",
                        Some(planner.name()),
                        Some(i),
                        s,
                        None,
                        None,
                        Some(&reply),
                    )?;
                }
            }
            Some(Err(e)) => {
                notes.push(format!(
                    "{} could not split the question: {e}",
                    planner.name()
                ));
                run.step(
                    "decompose",
                    Some(planner.name()),
                    Some(0),
                    &req.question,
                    None,
                    Some(&e),
                    None,
                )?;
            }
        }
    } else {
        run.step(
            "decompose",
            None,
            Some(0),
            &req.question,
            None,
            Some("simple question, not split"),
            None,
        )?;
    }
    // SOLVE
    let mut answers: Vec<Answer> = Vec::new();
    for (si, sub) in subs.iter().enumerate() {
        for m in members {
            match run.ask(
                *m,
                Task::Solve {
                    question: &req.question,
                    sub,
                    block: &block,
                },
            ) {
                None => aborted!("solve"),
                Some(Ok(reply)) => {
                    run.step(
                        "solve",
                        Some(m.name()),
                        Some(si),
                        &reply.text,
                        Some("pending"),
                        None,
                        Some(&reply),
                    )?;
                    answers.push(Answer {
                        sub: si,
                        model: m.name().into(),
                        text: reply.text,
                        local_fail: Vec::new(),
                        rejects: Vec::new(),
                        checks: 0,
                        kept: true,
                    });
                }
                Some(Err(e)) => {
                    notes.push(format!("{} failed on part {}: {e}", m.name(), si + 1));
                    run.step(
                        "solve",
                        Some(m.name()),
                        Some(si),
                        "",
                        Some("declined"),
                        Some(&e),
                        None,
                    )?;
                }
            }
        }
    }
    // VERIFY: local checks first, then every member checks the others
    for a in &mut answers {
        a.local_fail.extend(check::arithmetic_errors(&a.text));
        a.local_fail.extend(
            check::conflicts(env.conn, &a.text)?
                .into_iter()
                .map(|c| c.reason),
        );
    }
    for i in 0..answers.len() {
        for m in members {
            if m.name() == answers[i].model {
                continue;
            }
            let (sub, text, author) = (
                answers[i].sub,
                answers[i].text.clone(),
                answers[i].model.clone(),
            );
            match run.ask(
                *m,
                Task::Verify {
                    sub: &subs[sub],
                    block: &block,
                    answer: &text,
                    author: &author,
                },
            ) {
                None => aborted!("verify"),
                Some(Ok(reply)) => {
                    let t = reply.text.trim();
                    let ok = t.to_uppercase().starts_with("OK");
                    answers[i].checks += 1;
                    if !ok {
                        let why = t.split_once(':').map_or(t, |(_, r)| r).trim().to_string();
                        answers[i].rejects.push((m.name().to_string(), why.clone()));
                        run.step(
                            "verify",
                            Some(m.name()),
                            Some(sub),
                            &format!("{author}: rejected"),
                            None,
                            Some(&why),
                            Some(&reply),
                        )?;
                    } else {
                        run.step(
                            "verify",
                            Some(m.name()),
                            Some(sub),
                            &format!("{author}: ok"),
                            None,
                            None,
                            Some(&reply),
                        )?;
                    }
                }
                Some(Err(e)) => notes.push(format!("{} could not check {author}: {e}", m.name())),
            }
        }
    }
    // verdicts: a local check failed, or every other member rejected it while another answer of the
    // same part was rejected by nobody
    let clean: Vec<usize> = answers
        .iter()
        .filter(|a| a.local_fail.is_empty() && a.rejects.is_empty())
        .map(|a| a.sub)
        .collect();
    for a in &mut answers {
        let all_rejected = a.checks > 0 && a.rejects.len() == a.checks && clean.contains(&a.sub);
        a.kept = a.local_fail.is_empty() && !all_rejected;
    }
    for a in &answers {
        let reason = if a.local_fail.is_empty() {
            if a.kept {
                None
            } else {
                Some(format!(
                    "rejected by {}",
                    a.rejects
                        .iter()
                        .map(|r| r.0.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
            }
        } else {
            Some(a.local_fail.join("; "))
        };
        run.step(
            "verify",
            Some("local"),
            Some(a.sub),
            &format!("{}: {}", a.model, if a.kept { "kept" } else { "declined" }),
            Some(if a.kept { "kept" } else { "declined" }),
            reason.as_deref(),
            None,
        )?;
    }
    // COMPOSE
    let ranked: Vec<String> = router::cells(env.conn, kind)?
        .into_iter()
        .filter(|c| c.score.is_some())
        .map(|c| c.model)
        .collect();
    let rank = |m: &str| -> usize {
        ranked
            .iter()
            .position(|x| x == m)
            .unwrap_or(ranked.len() + names.iter().position(|x| *x == m).unwrap_or(9))
    };
    let mut md = String::new();
    let mut sentences = Vec::new();
    let mut agreements = Vec::new();
    let items: Vec<(String, std::collections::HashSet<String>)> = answer
        .context
        .iter()
        .map(|c| (c.id.clone(), words(&c.text)))
        .collect();
    for (si, sub) in subs.iter().enumerate() {
        let all: Vec<&Answer> = answers.iter().filter(|a| a.sub == si).collect();
        let kept: Vec<&Answer> = all.iter().copied().filter(|a| a.kept).collect();
        let n = all.len();
        let agreed_by = format!("{}/{}", kept.len(), members.len());
        let disputed = kept.len() >= 2 && kept.iter().any(|a| !a.rejects.is_empty());
        let agreement = if disputed {
            "disputed"
        } else if kept.len() == members.len() && kept.iter().all(|a| a.rejects.is_empty()) {
            "agreed"
        } else {
            "partial"
        };
        agreements.push(agreement);
        if subs.len() > 1 {
            md.push_str(&format!("**{}. {sub}**\n\n", si + 1));
        }
        if kept.is_empty() {
            md.push_str(&format!("No answer held up ({n} given, all declined).\n\n"));
            continue;
        }
        let chosen: Vec<&Answer> = if disputed {
            kept.clone()
        } else {
            let mut k = kept.clone();
            k.sort_by_key(|a| rank(&a.model));
            k.truncate(1);
            k
        };
        if disputed {
            md.push_str("Positions differ:\n\n");
        }
        for a in chosen {
            if disputed {
                md.push_str(&format!("- **{}**: ", a.model));
            }
            for s in a
                .text
                .split_inclusive(['.', '!', '?', '\n'])
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let w = words(s);
                let sources: Vec<String> = items
                    .iter()
                    .filter(|(_, iw)| iw.intersection(&w).count() >= 2)
                    .map(|(id, _)| id.clone())
                    .collect();
                md.push_str(&format!(
                    "{s} [{}{}{}] ",
                    a.model,
                    if sources.is_empty() { "" } else { " · " },
                    sources.join(", ")
                ));
                sentences.push(Sentence {
                    text: s.to_string(),
                    model: a.model.clone(),
                    sub: si,
                    sources,
                    agreed_by: agreed_by.clone(),
                });
            }
            md.push_str("\n\n");
        }
        md.push_str(&format!("_{agreement} · kept by {agreed_by}_\n\n"));
    }
    let agreement = if agreements.contains(&"disputed") {
        "disputed"
    } else if agreements.iter().all(|a| *a == "agreed") {
        "agreed"
    } else {
        "partial"
    };
    if !notes.is_empty() {
        for n in &notes {
            md.push_str("> ");
            md.push_str(n);
            md.push('\n');
        }
    }
    let md = md.trim_end().to_string();
    run.step("compose", None, None, &md, None, None, None)?;
    // ANSWER
    let kept_n = answers.iter().filter(|a| a.kept).count();
    let declined_n = answers.len() - kept_n;
    let status_line = match agreement {
        "agreed" => format!("agreed by {kept_n}/{}", answers.len()),
        other => format!("{other} · {kept_n} kept · {declined_n} declined"),
    };
    run.step("answer", None, None, &status_line, None, None, None)?;
    run.finish("done", Some(&md), Some(agreement))?;
    // LEARN: every answer is one observation for its member
    for a in &answers {
        router::observe(
            env.conn,
            &a.model,
            kind,
            if a.kept { 1.0 } else { 0.0 },
            env.clock.now_ms(),
        )?;
    }
    run.step(
        "learn",
        None,
        None,
        &format!("scores updated for {} ({kind})", names.join(", ")),
        None,
        None,
        None,
    )?;
    Ok(Ran {
        run_id: id,
        task_kind: kind.into(),
        outcome: Outcome::Done {
            agreement: agreement.into(),
            answer_md: md,
            sentences,
        },
        cost_usd: run.cost,
        estimate_usd: est,
        recall_hash: Some(hash_hex(&block)),
        notes,
        kept: kept_n,
        declined: declined_n,
    })
}

/// Feedback on a run (LEARN, 13 §1.1): 👍 counts as a win, 👎 as a loss for the member whose answer
/// was chosen (or the one named).
pub fn feedback(
    conn: &Connection,
    run_id: &str,
    model: Option<&str>,
    up: bool,
    now: i64,
) -> Result<Value> {
    let (kind, models): (String, String) = conn
        .query_row(
            "SELECT task_kind, models_json FROM council_runs WHERE id = ?1",
            [run_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|_| Error::NotFound(format!("council run {run_id}")))?;
    let chosen = match model {
        Some(m) => m.to_string(),
        None => conn
            .query_row(
                "SELECT content FROM council_steps WHERE run_id = ?1 AND stage = 'verify' AND model = 'local'
                  AND verdict = 'kept' ORDER BY created_at LIMIT 1",
                [run_id],
                |r| r.get::<_, String>(0),
            )
            .map(|s| s.split(':').next().unwrap_or("").to_string())
            .or_else(|_| {
                serde_json::from_str::<Vec<String>>(&models)
                    .ok()
                    .and_then(|v| v.into_iter().next())
                    .ok_or(rusqlite::Error::QueryReturnedNoRows)
            })?,
    };
    router::observe(conn, &chosen, &kind, if up { 1.0 } else { 0.0 }, now)?;
    conn.execute(
        "INSERT INTO council_steps(id, run_id, stage, model, content, created_at) VALUES (?1, ?2, 'learn', ?3, ?4, ?5)",
        params![new_id("cst"), run_id, chosen, if up { "feedback: up" } else { "feedback: down" }, now],
    )?;
    Ok(json!({"run": run_id, "model": chosen, "task_kind": kind, "up": up}))
}
