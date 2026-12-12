//! Step 5.1 "Classify" (05 §4, job J1 `classify`): every record gets its kind, space, project, language
//! and importance — by rules first, by the centroid kNN and a keyword prior without any model, and by a
//! language model for what the rules leave open, when the owner's mode allows one.
//!
//! * [`rules`] — R1–R8 of §4.2 in their order, and the importance formula of §4.3.
//! * [`signals`] — the correction and praise scores R6 and R7 need (the lexicon of §8.2 and §8.4).
//! * [`lang`] — the language of a record without a model.
//! * [`space`] — space centroids over the stored embeddings, softmax with temperature 0.05, the keyword
//!   prior (BM25) while a space has fewer than 20 confident records.
//! * [`prompt`] — the system prompt `classify.v2`, its JSON schema, the context block, the shortening of
//!   a record to 300 tokens.
//! * [`step`] — the job: a rules pass over every record not yet classified, a model pass over what the
//!   rules left open (through [`crate::llm::Llm::call`] only), thresholds, the one Inbox card per
//!   conversation, annotations with their run, the mirror in `records`.
//!
//! **What a person set stays.** A field with a current annotation of `created_by = 'user'`, a row in
//! `human_overrides` for the record, or `records.meta.kind_by = 'user'` is never overwritten: the step
//! writes its own annotation next to it with `is_current = 0` ("AI would say …") and leaves the record.
//!
//! The pure parts of the merge of §4.2 (what counts when rule, kNN and model disagree) are here.

pub mod lang;
pub mod prompt;
pub mod rules;
pub mod signals;
pub mod space;
pub mod step;

pub use rules::{Rule, RuleHit};
pub use step::{
    classify_pending, enqueue, retry, run_job, ClassifyRun, ClassifyStats, ModelPass, Scope,
};

/// `jobs.type` and `derivation_runs.step`.
pub const STEP: &str = "classify";
/// `derivation_runs.agent`.
pub const AGENT: &str = concat!("cortex.classify@", env!("CARGO_PKG_VERSION"));
/// Priority of the job in the queue of 04 §3.2 (higher runs first): after `embed` (30), before
/// `reembed` (10).
pub const PRIORITY: i64 = 25;

/// §4.4: below this confidence a space or project is not assigned (*Unsorted*).
pub const UNSORTED_BELOW: f64 = 0.6;
/// §4.4: below this confidence an assignment is collected for the Inbox question; §4.2: below it a
/// record goes to the model.
pub const ASK_BELOW: f64 = 0.75;
/// §4.2: below this confidence of its kind a record goes to the model.
pub const KIND_SURE: f64 = 0.8;
/// A model's kind below this confidence gives way to a rule that matched (the "rule fallback" of the
/// example in §4.7).
pub const KIND_FALLBACK_BELOW: f64 = 0.6;
/// Confidence of a space a record only takes over from its conversation because it has no evidence of
/// its own ("ok", "danke"): the value the example of §4.7 shows for such a record.
pub const CONVERSATION_CONF: f64 = 0.7;

/// Who decided a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    /// Rules, the kNN or the keyword prior: no model.
    Rules,
    /// A language model (alone or agreeing with the rules).
    Ai,
}

impl By {
    /// Value of `record_annotations.created_by` and `records.meta.kind_by`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            By::Rules => "rules",
            By::Ai => "ai",
        }
    }
}

/// A space or project a record is put in, with its confidence.
#[derive(Debug, Clone, PartialEq)]
pub struct Assigned {
    /// `spc_…` or `prj_…`
    pub id: String,
    /// Confidence 0 … 1.
    pub conf: f64,
    /// Who decided.
    pub by: By,
    /// Taken over from what a person set for the conversation or project (or from the project path):
    /// nothing changes it.
    pub fixed: bool,
}

/// The kind after rule and model are merged.
///
/// A rule that is sure (≥ 0.8) stays — the record was sent for its space. Where rule and model agree the
/// higher confidence counts. A model that is unsure (< 0.6) gives way to a rule that matched at least as
/// surely. Otherwise the model decides.
#[must_use]
pub fn merge_kind(
    rule: Option<&RuleHit>,
    model_kind: &'static str,
    model_conf: f64,
) -> (&'static str, f64, By) {
    match rule {
        Some(h) if h.conf >= KIND_SURE => (h.kind, h.conf, By::Rules),
        Some(h) if h.kind == model_kind => (h.kind, h.conf.max(model_conf), By::Ai),
        Some(h) if model_conf < KIND_FALLBACK_BELOW && h.conf >= model_conf => {
            (h.kind, h.conf, By::Rules)
        }
        _ => (model_kind, model_conf, By::Ai),
    }
}

/// The space (or project) after the No-AI guess and the model are merged (§4.2).
///
/// What a person set stays. A model that names nothing leaves the guess as it is. Where both name the
/// same, `conf = max(model, guess)`. Where they differ the higher confidence wins, the model on a tie.
#[must_use]
pub fn merge_assigned(guess: Option<Assigned>, model: Option<(&str, f64)>) -> Option<Assigned> {
    let Some((id, conf)) = model else {
        return guess;
    };
    let from_model = |conf: f64| Assigned {
        id: id.to_string(),
        conf,
        by: By::Ai,
        fixed: false,
    };
    match guess {
        Some(g) if g.fixed => Some(g),
        Some(g) if g.id == id => Some(from_model(g.conf.max(conf))),
        Some(g) if g.conf > conf => Some(g),
        _ => Some(from_model(conf)),
    }
}

/// Does a record still need a model after the rules pass (§4.2)?
#[must_use]
pub fn needs_model(kind_conf: Option<f64>, space: Option<&Assigned>) -> bool {
    kind_conf.is_none_or(|c| c < KIND_SURE) || space.is_none_or(|s| !s.fixed && s.conf < ASK_BELOW)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(kind: &'static str, conf: f64) -> RuleHit {
        RuleHit {
            rule: Rule::R8,
            kind,
            conf,
        }
    }

    #[allow(
        clippy::unnecessary_wraps,
        reason = "the merge takes an optional guess"
    )]
    fn guess(id: &str, conf: f64, fixed: bool) -> Option<Assigned> {
        Some(Assigned {
            id: id.into(),
            conf,
            by: By::Rules,
            fixed,
        })
    }

    #[test]
    fn kind_of_rule_and_model() {
        // a sure rule stays whatever the model says
        assert_eq!(
            merge_kind(Some(&hit("log", 0.9)), "error", 0.95),
            ("log", 0.9, By::Rules)
        );
        // agreement: the higher confidence (§4.7 r2: R8 0.6, model 0.8)
        assert_eq!(
            merge_kind(Some(&hit("answer", 0.6)), "answer", 0.8),
            ("answer", 0.8, By::Ai)
        );
        // the model decides what the rule was not sure of
        assert_eq!(
            merge_kind(Some(&hit("answer", 0.6)), "plan", 0.85),
            ("plan", 0.85, By::Ai)
        );
        assert_eq!(
            merge_kind(Some(&hit("correction", 0.75)), "decision", 0.7),
            ("decision", 0.7, By::Ai)
        );
        // an unsure model gives way to a rule that matched
        assert_eq!(
            merge_kind(Some(&hit("correction", 0.75)), "fact", 0.5),
            ("correction", 0.75, By::Rules)
        );
        // §4.7 r3: "ok" matches no rule (praise score 0.2), so the model's `fact` 0.5 stays
        assert_eq!(merge_kind(None, "fact", 0.5), ("fact", 0.5, By::Ai));
        assert_eq!(merge_kind(None, "decision", 0.9), ("decision", 0.9, By::Ai));
    }

    #[test]
    fn space_of_guess_and_model() {
        // same space: max of both (§4.2)
        let m = merge_assigned(guess("spc_a", 0.7, false), Some(("spc_a", 0.92))).unwrap();
        assert_eq!(
            (m.id.as_str(), m.conf, m.by, m.fixed),
            ("spc_a", 0.92, By::Ai, false)
        );
        let m = merge_assigned(guess("spc_a", 0.8, false), Some(("spc_a", 0.6))).unwrap();
        assert_eq!((m.conf, m.by), (0.8, By::Ai));
        // what a person set is never changed
        let m = merge_assigned(guess("spc_a", 1.0, true), Some(("spc_b", 0.99))).unwrap();
        assert_eq!(
            (m.id.as_str(), m.conf, m.by, m.fixed),
            ("spc_a", 1.0, By::Rules, true)
        );
        // the model names nothing: the guess stays; no guess: the model's space
        let m = merge_assigned(guess("spc_a", 0.65, false), None).unwrap();
        assert_eq!((m.id.as_str(), m.conf, m.by), ("spc_a", 0.65, By::Rules));
        let m = merge_assigned(None, Some(("spc_b", 0.7))).unwrap();
        assert_eq!((m.id.as_str(), m.conf, m.by), ("spc_b", 0.7, By::Ai));
        assert!(merge_assigned(None, None).is_none());
        // different spaces: the surer one, the model on a tie
        let m = merge_assigned(guess("spc_a", 0.9, false), Some(("spc_b", 0.7))).unwrap();
        assert_eq!((m.id.as_str(), m.by), ("spc_a", By::Rules));
        let m = merge_assigned(guess("spc_a", 0.6, false), Some(("spc_b", 0.7))).unwrap();
        assert_eq!((m.id.as_str(), m.by), ("spc_b", By::Ai));
        let m = merge_assigned(guess("spc_a", 0.7, false), Some(("spc_b", 0.7))).unwrap();
        assert_eq!(m.id, "spc_b");
    }

    #[test]
    fn what_goes_to_the_model() {
        let sure = guess("spc_a", 0.75, false);
        let unsure = guess("spc_a", 0.74, false);
        let fixed = guess("spc_a", 1.0, true);
        assert!(!needs_model(Some(0.8), sure.as_ref()));
        assert!(needs_model(Some(0.79), sure.as_ref()), "kind_conf < 0.8");
        assert!(
            needs_model(Some(0.95), unsure.as_ref()),
            "space_conf < 0.75"
        );
        assert!(needs_model(Some(0.95), None), "no space at all");
        assert!(needs_model(None, fixed.as_ref()), "no rule matched");
        assert!(!needs_model(Some(0.9), fixed.as_ref()));
    }
}
