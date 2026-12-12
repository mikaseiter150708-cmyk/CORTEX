//! Directions, dead ends and outcomes (05 §13, step 5.9; jobs J8 `extract_directions` and J9
//! `detect_outcomes`).
//!
//! A **direction** is an idea, hypothesis, open question or plan that is not done yet. It keeps the
//! date it first came up: `first_seq` is the ledger entry of its earliest evidence. A **dead end**
//! is something that was tried and failed, or considered and dropped — with the reason, so that no
//! assistant suggests it again. An **outcome** says what became of a direction; each one is a new
//! sealed ledger entry `op = outcome` that points back at the direction's first entry. The
//! direction itself is never reworded.
//!
//! - [`signals`] is the pre-selection of §13.1, in every mode (word lists, open questions).
//! - With a model, [`extract`] sends a conversation through `llm::call` with the schema and prompt
//!   `directions.v2`. Without one (05 §2.2), what the word lists find is stored as it stands, with
//!   confidence 0.35 (a view marks such a row as unconfirmed).
//! - [`store`] writes: one row per idea however often it is raised (§13.4), status changes only
//!   through outcomes, and the lifeline a view draws.
//! - [`predict`] is the check date of a hypothesis (spec 24): the commitment as a sealed record of
//!   the person, the columns parsed from it, "Add a check date?" and "Did it hold?" in the Inbox,
//!   and the count with its base.
//!
//! What never happens here: a record is never changed, nothing exists without evidence (record and
//! quote offsets), and what a person wrote or marked is never changed by a run.

pub mod extract;
pub mod job;
pub mod predict;
pub mod signals;
pub mod store;

pub use crate::lessons::{Ai, Deps};
pub use crate::prefs::Evidence;
pub use job::{run_directions_job, run_outcomes_job};

/// Who derives: the agent name of every run of this module (`derivation_runs.agent`).
pub const AGENT: &str = concat!("cortex.directions@", env!("CARGO_PKG_VERSION"));
/// `jobs.type` of J8.
pub const STEP_DIRECTIONS: &str = "extract_directions";
/// `jobs.type` of J9.
pub const STEP_OUTCOMES: &str = "detect_outcomes";
/// Priority of J8 in the queue (band 20 of 04 §3.2 plus `10 − rank`, rank 5 of 05 §1.1).
pub const PRIORITY_DIRECTIONS: i64 = 25;
/// Priority of J9 (rank 6).
pub const PRIORITY_OUTCOMES: i64 = 24;
/// Name of the rule set of the path without a model (`derivation_runs.prompt_version`).
pub const LEXICON_VERSION: &str = "directions_lexicon.v1";
/// Confidence of what the word lists alone find (05 §2.2).
pub const LEXICON_CONFIDENCE: f32 = 0.35;

/// Queue J8 for everything that is due; one queued job at a time. Returns the job id.
pub fn enqueue_directions(conn: &rusqlite::Connection, now: i64) -> crate::Result<String> {
    crate::jobs::enqueue(
        conn,
        STEP_DIRECTIONS,
        &serde_json::json!({}),
        PRIORITY_DIRECTIONS,
        Some(STEP_DIRECTIONS),
        now,
    )
}

/// Queue J9 for everything that is due; one queued job at a time. Returns the job id.
pub fn enqueue_outcomes(conn: &rusqlite::Connection, now: i64) -> crate::Result<String> {
    crate::jobs::enqueue(
        conn,
        STEP_OUTCOMES,
        &serde_json::json!({}),
        PRIORITY_OUTCOMES,
        Some(STEP_OUTCOMES),
        now,
    )
}
