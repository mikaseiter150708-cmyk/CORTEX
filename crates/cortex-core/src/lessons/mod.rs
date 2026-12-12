//! Lessons — the heart of the memory (05 §8 and §9): what the person had to correct, and what they
//! want repeated, turned into rules an AI can follow, each with the original words as evidence.
//!
//! Two jobs:
//! - **`detect_lessons`** (J5, [`run_detect_job`]). The signal stage reads every user record of a
//!   conversation against the lexicon ([`lexicon`], §8.2 and §8.4) and the course of the conversation
//!   ([`signals`], §8.3), applies the dampers (§8.5) and forms correction moments (§8.6). Each moment
//!   becomes at most one lesson candidate: written by a model through `llm::call` ([`extract`],
//!   §8.8–§8.10) or, without a model, built from the person's own words ([`template`], §8.7).
//! - **`merge_lessons`** (J6, [`run_merge_job`]). Every candidate is compared with the lessons that
//!   exist ([`merge`], §9.1–§9.2); it joins one of them or becomes a new lesson. Confidence (§9.3) and
//!   severity (§9.4) are recomputed from all confirmations of a lesson.
//!
//! What never happens here: a record is never changed, a lesson never exists without evidence
//! (`provenance` rows with the record and the quote offsets), and a lesson a person wrote, edited,
//! confirmed or archived is never overwritten by a run ([`store::Human`]).

pub mod extract;
pub mod job;
pub mod lexicon;
pub mod merge;
pub mod signals;
pub mod store;
pub mod template;
pub mod text;

pub use job::{run_detect_job, run_merge_job, Ai, Deps};

/// Who derives: the agent name of every run of this module (`derivation_runs.agent`).
pub const AGENT: &str = concat!("cortex.lessons@", env!("CARGO_PKG_VERSION"));
/// `jobs.type` of J5.
pub const STEP_DETECT: &str = "detect_lessons";
/// `jobs.type` of J6.
pub const STEP_MERGE: &str = "merge_lessons";
/// Priority of J5 and J6 in the queue. 04 §3.2 puts the derivations of 05 at 20 (higher runs first);
/// inside that band the rank of 05 §1.1 (0 = highest, lessons = 2) is kept as `20 + (10 − rank)`.
pub const PRIORITY: i64 = 28;
/// The same for a session that just ended (05 §1.1: rank 1 — the correction of a moment ago must be
/// in the next session): ahead of backlog imports, chunking and embedding, behind what the person
/// started by hand.
pub const PRIORITY_SESSION: i64 = 70;

/// Correction score of one user message (05 §8.2): the noisy-OR of the explicit signals the lexicon
/// finds in it — 0 when nothing is found, 0.846 for example A of §8.11. Hits inside code, block
/// quotes and quotation marks do not count. Context (the dampers of §8.5, the course of the
/// conversation) is not part of it. Classification rule R6 (05 §4.2) compares it with 0.5.
#[must_use]
pub fn correction_score(text: &str) -> f32 {
    lexicon::scan(text).explicit()
}

/// Praise score of one user message (05 §8.4): the noisy-OR of the positive signals. Negated praise
/// ("not exactly") and praise words inside a question do not count. Classification rule R7 (05 §4.2)
/// compares it with 0.5.
#[must_use]
pub fn praise_score(text: &str) -> f32 {
    lexicon::scan(text).praise()
}

/// One piece of evidence of a lesson: the place in a record that led to it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Evidence {
    /// The record (`rec_…`).
    pub record_id: String,
    /// `mistake`, `correction`, `confirmation` or `original_instruction`.
    pub role: String,
    /// Character offsets `[quote_start, quote_end)` in `records.text`.
    pub quote_start: usize,
    /// See `quote_start`.
    pub quote_end: usize,
}

/// A lesson candidate as an extraction hands it on: the `lesson` object of schema `lesson.v2` and
/// where its words come from.
#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    /// The `lesson` object of `lesson.v2` (its `evidence` entries name handles; the checked
    /// evidence with record ids is in `evidence`).
    pub lesson: serde_json::Value,
    /// Checked evidence: at least the person's own words.
    pub evidence: Vec<Evidence>,
    /// Confidence of the extraction (`c_i` of §9.3).
    pub c: f32,
    /// `template` or `llm`.
    pub by: &'static str,
    /// `lesson_template.v1` or `lesson_extract.v3`.
    pub prompt_version: &'static str,
}

impl Draft {
    fn text(&self, field: &str) -> &str {
        self.lesson
            .get(field)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
    }

    /// The rule.
    #[must_use]
    pub fn rule(&self) -> &str {
        self.text("rule")
    }

    /// Avoid or keep doing.
    #[must_use]
    pub fn polarity(&self) -> Polarity {
        Polarity::parse(self.text("polarity")).unwrap_or(Polarity::Avoid)
    }

    /// Severity the extraction gave.
    #[must_use]
    pub fn severity(&self) -> Severity {
        Severity::parse(self.text("severity")).unwrap_or(Severity::Med)
    }
}

/// Does a lesson say what to avoid or what to keep doing?
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize)]
pub enum Polarity {
    /// A rule that would have prevented a mistake.
    #[serde(rename = "avoid")]
    Avoid,
    /// A way of working the person praised and wants repeated.
    #[serde(rename = "keep_doing")]
    KeepDoing,
}

impl Polarity {
    /// Value of `lessons.kind`, `lesson_signals.polarity` and `correction_moments.polarity`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Polarity::Avoid => "avoid",
            Polarity::KeepDoing => "keep_doing",
        }
    }

    /// Read a stored value.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "avoid" => Some(Polarity::Avoid),
            "keep_doing" => Some(Polarity::KeepDoing),
            _ => None,
        }
    }
}

/// Severity of a lesson, in rising order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// A small style preference.
    Low,
    /// A normal correction.
    Med,
    /// The person was clearly frustrated, or work had to be redone.
    High,
    /// Irreversible damage, or corrected three times.
    Critical,
}

impl Severity {
    /// Value of `lessons.severity`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Low => "low",
            Severity::Med => "med",
            Severity::High => "high",
            Severity::Critical => "critical",
        }
    }

    /// Read a stored value.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "low" => Some(Severity::Low),
            "med" => Some(Severity::Med),
            "high" => Some(Severity::High),
            "critical" => Some(Severity::Critical),
            _ => None,
        }
    }

    /// One level up; `critical` stays.
    #[must_use]
    pub fn up(self) -> Self {
        match self {
            Severity::Low => Severity::Med,
            Severity::Med => Severity::High,
            Severity::High | Severity::Critical => Severity::Critical,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_scores_other_steps_use() {
        // example A of 05 §8.11
        let a =
            "STOPP. frag bitte IMMER bevor du einen langen render startest, das blockiert mir den \
                 mac. ich hab das schon mal gesagt";
        assert!((correction_score(a) - 0.846).abs() < 0.001);
        assert!(praise_score(a).abs() < f32::EPSILON);
        // example D
        let d = "genau so. so will ich das ab jetzt bei allen kundenseiten";
        assert!((praise_score(d) - 0.88).abs() < 0.001);
        assert!(correction_score(d).abs() < f32::EPSILON);
        // a plain question is neither
        let q = "kannst du mir die tabelle exportieren?";
        assert!(correction_score(q).abs() < f32::EPSILON && praise_score(q).abs() < f32::EPSILON);
        // example C on its own: a short negation is 0.45, below the 0.5 of rule R6
        assert!((correction_score("nein") - 0.45).abs() < 1e-6);
        assert!((praise_score("danke") - 0.2).abs() < 1e-6);
    }

    #[test]
    fn severity_and_polarity_round_trip() {
        for s in [
            Severity::Low,
            Severity::Med,
            Severity::High,
            Severity::Critical,
        ] {
            assert_eq!(Severity::parse(s.as_str()), Some(s));
        }
        assert!(Severity::Low < Severity::Med && Severity::High < Severity::Critical);
        assert_eq!(Severity::Med.up(), Severity::High);
        assert_eq!(Severity::Critical.up(), Severity::Critical);
        assert_eq!(Polarity::parse("keep_doing"), Some(Polarity::KeepDoing));
        assert_eq!(Polarity::parse("x"), None);
    }
}
