//! Preferences and decisions (05 §10 and §11, step 5.5, job J7 `extract_prefs_decisions`).
//!
//! A **preference** is a lasting wish about how the person wants things done, independent of any
//! mistake ("answer in German"). A **decision** is a choice that closes a question, so that an AI
//! does not reopen it ("SQLite, not Postgres").
//!
//! - [`signals`] is the pre-selection of §10.2 and §11.1, in every mode: the word lists of
//!   [`lexicon`], short yes/no answers to a question of the assistant (§8.5), records classified as
//!   `decision`, and a 1-in-3 sample of long conversations.
//! - With a model, [`extract`] sends a selected conversation through `llm::call` with the schema
//!   and prompt `prefs_decisions.v2`; [`store`] writes what holds: preferences with their strength
//!   (§10.3) and conflicts (§10.4), decisions with their status (§11.2), rejected alternatives as
//!   dead ends (§13.1).
//! - Without a model (05 §2.2) the lexicon proposes: a candidate with a card in the Inbox, never
//!   active by itself ([`store::propose`], [`store::accept`], [`store::dismiss`]).
//!
//! What never happens here: a record is never changed, nothing exists without evidence (record and
//! quote offsets), and what a person wrote, confirmed or archived is never changed by a run.

pub mod extract;
pub mod job;
pub mod lexicon;
pub(crate) mod plumbing;
pub mod signals;
pub mod store;

pub use crate::lessons::{Ai, Deps};
pub use job::run_job;
pub use plumbing::{Evidence, Similarity};

/// Who derives: the agent name of every run of this module (`derivation_runs.agent`).
pub const AGENT: &str = concat!("cortex.prefs@", env!("CARGO_PKG_VERSION"));
/// `jobs.type` of J7.
pub const STEP: &str = "extract_prefs_decisions";
/// Priority of J7 in the queue: the band of 04 §3.2 for derivations (20) plus `10 − rank` of 05 §1.1
/// (rank 3), as the lessons jobs do it.
pub const PRIORITY: i64 = 27;
/// Name of the rule set of the path without a model (`derivation_runs.prompt_version`).
pub const LEXICON_VERSION: &str = "prefs_lexicon.v1";
/// Confidence of a candidate the lexicon proposes.
pub const CANDIDATE_CONFIDENCE: f32 = 0.4;

/// Queue J7 for everything that is due; one queued job at a time. Returns the job id.
pub fn enqueue(conn: &rusqlite::Connection, now: i64) -> crate::Result<String> {
    crate::jobs::enqueue(
        conn,
        STEP,
        &serde_json::json!({}),
        PRIORITY,
        Some(STEP),
        now,
    )
}
