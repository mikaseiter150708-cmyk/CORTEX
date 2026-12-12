//! Range (spec 19, phase-5 part): the field of every record and what the five Range views read.
//!
//! * [`fields`] — the taxonomy (seeded by V0036, extensible by the person) and the job
//!   `classify_fields`: every readable record gets 1–3 fields with weights. Without a model by the
//!   keywords of each field (scored like the keyword prior of `classify::space`), then by field
//!   centroids over the stored embeddings (the kNN of `classify::space`, softmax 0.05), then by the
//!   majority field of its conversation; with a model (through `llm::call` only) for what the keywords
//!   leave unsure. Every row carries its `run_id`; what a person set is never overwritten.
//! * [`view`] — the numbers of the views Range, Bridges, Fields × Time, Transfers and Lineage: active
//!   fields and their normalised entropy, the per-record field column for the canvas, the field × time
//!   matrix, bridges with their evidence verbatim, transfers with their gap, the lineage tree.
//!
//! Spaces and folders are not read: a field is a domain of knowledge, not a place the person files in.
//! Breadth is shown, never graded (19 §3).

#[cfg(debug_assertions)]
pub mod demo;
pub mod fields;
pub mod view;

pub use fields::{
    classify_pending, enqueue, run_job, set_fields, Deps, FieldDef, FieldGuess, FieldsRun,
    FieldsStats, KeywordIndex,
};

/// `jobs.type` and `derivation_runs.step` of the field classification.
pub const STEP: &str = "classify_fields";
/// `derivation_runs.agent`.
pub const AGENT: &str = concat!("cortex.range@", env!("CARGO_PKG_VERSION"));
/// Priority in the queue (higher runs first): right after `classify` (25).
pub const PRIORITY: i64 = 23;
/// A field counts as active in a period from this share of the period's fielded entries on (19 §1).
pub const ACTIVE_SHARE: f64 = 0.01;
/// `human_overrides.field` of a record whose fields a person set.
pub const OVERRIDE_FIELD: &str = "fields";
