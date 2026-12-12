//! Merging lessons, confidence and severity (05 §9): the rules that decide whether a new candidate
//! is a lesson of its own or one more confirmation of a lesson that exists, how sure a lesson is, and
//! how grave. Everything here is pure, except [`judge`], which asks a model through `llm::call`.

use super::{Polarity, Severity};
use crate::derive::RunTotals;
use crate::llm::budget::BudgetRefusal;
use crate::llm::call::FallbackKind;
use crate::llm::payload::SourceRecord;
use crate::llm::{AiAccess, CallSpec, Llm, Outcome, Refusal, Route};
use crate::Result;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Version of the merge prompt.
pub const PROMPT_VERSION: &str = "lesson_merge.v1";
/// Version of the merge schema.
pub const SCHEMA_VERSION: &str = "lesson_merge.v1";
/// Name of the rule set a run without a model works by (stored as its `prompt_version`).
pub const RULES_VERSION: &str = "lesson_merge.rules.v1";
/// The system prompt of 05 §9.2, verbatim.
pub const SYSTEM: &str = include_str!("prompts/lesson_merge.v1.txt");
/// The schema of 05 §9.2, verbatim.
pub const SCHEMA_JSON: &str = include_str!("prompts/lesson_merge.v1.json");
/// Neighbours looked at per candidate (§9.1).
pub const KNN: usize = 8;
/// Lowest cosine of a neighbour.
pub const COS_MIN: f32 = 0.80;
/// From here a candidate joins a lesson without a model being asked.
pub const COS_AUTO: f32 = 0.93;
/// The same without any model (05 §2.2 and §9.1: stricter than asking, looser than nothing).
pub const COS_AUTO_NO_AI: f32 = 0.92;
/// A second run over the same moment is the same lesson from this cosine (§1.4).
pub const COS_REPROCESS: f32 = 0.86;
/// Lessons a model sees at once, the candidate included (§2.7).
pub const CLUSTER_API: usize = 8;
/// The same for a model on this Mac.
pub const CLUSTER_LOCAL: usize = 4;
/// Two corrections in one conversation count as two when they lie this far apart (§9.4).
pub const DISTINCT_GAP_MS: i64 = 6 * 3_600_000;
/// A confirmation older than this counts 0.8 (§9.3).
pub const RECENT_MS: i64 = 365 * 86_400_000;
/// No machine-made lesson is surer than this.
pub const MAX_CONFIDENCE: f32 = 0.99;
/// `src` of a correction captured live (verified).
pub const SRC_LIVE: f32 = 1.0;
/// `src` of a correction from an import (claimed time).
pub const SRC_IMPORTED: f32 = 0.9;
/// `src` of an MCP `correct`.
pub const SRC_MCP: f32 = 1.0;
/// `src` of a sentence from an imported memory file.
pub const SRC_MEMORY_FILE: f32 = 0.85;

/// The schema `lesson_merge.v1` as JSON.
#[must_use]
pub fn schema() -> Value {
    serde_json::from_str(SCHEMA_JSON).unwrap_or(Value::Null)
}

/// What a lesson is embedded as (§9.1): `rule | applies_when`.
#[must_use]
pub fn embed_text(rule: &str, applies_when: &str) -> String {
    format!("{} | {}", rule.trim(), applies_when.trim())
}

/// Where a lesson applies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scoped {
    /// `global`, `space` or `project`.
    pub scope: String,
    /// The space or project (`None` for global).
    pub scope_id: Option<String>,
    /// Projects of the conversations it was learned in.
    pub origins: BTreeSet<String>,
}

impl Scoped {
    /// A scope with its id.
    #[must_use]
    pub fn new(scope: &str, scope_id: Option<&str>, origins: &[&str]) -> Self {
        Self {
            scope: scope.to_string(),
            scope_id: scope_id.map(str::to_string),
            origins: origins.iter().map(|s| (*s).to_string()).collect(),
        }
    }
}

/// `scope_ok` of §9.1: the same scope (and the same space or project), or one is global and the
/// other belongs to a project.
#[must_use]
pub fn scope_ok(l: &Scoped, m: &Scoped) -> bool {
    if l.scope == m.scope {
        return l.scope == "global" || l.scope_id == m.scope_id;
    }
    matches!(
        (l.scope.as_str(), m.scope.as_str()),
        ("global", "project") | ("project", "global")
    )
}

/// The scope of two lessons that become one. Same scope: it stays. Global with project: the wider
/// one only when the two were learned in different projects — otherwise it stays with the project.
#[must_use]
pub fn merged_scope(l: &Scoped, m: &Scoped) -> (String, Option<String>) {
    if l.scope == m.scope {
        return (l.scope.clone(), l.scope_id.clone());
    }
    let (global, project) = if l.scope == "global" { (l, m) } else { (m, l) };
    let Some(p) = project.scope_id.as_ref() else {
        return ("global".to_string(), None);
    };
    let elsewhere = global.origins.is_empty() || global.origins.iter().any(|o| o != p);
    if elsewhere {
        ("global".to_string(), None)
    } else {
        ("project".to_string(), Some(p.clone()))
    }
}

/// A lesson near a candidate.
#[derive(Debug, Clone, PartialEq)]
pub struct Neighbour {
    /// The lesson.
    pub lesson_id: String,
    /// Cosine between the two `rule | applies_when` embeddings.
    pub cosine: f32,
    /// `scope_ok` holds.
    pub scope_ok: bool,
    /// Both say "avoid", or both "keep doing".
    pub same_polarity: bool,
}

/// What to do with a candidate (§9.1).
#[derive(Debug, Clone, PartialEq)]
pub enum Decision {
    /// It is a lesson of its own.
    New,
    /// It joins this lesson, no model asked.
    Join {
        /// The lesson.
        lesson_id: String,
        /// How close.
        cosine: f32,
    },
    /// A model has to say: the candidate with these lessons (closest first).
    Ask(Vec<Neighbour>),
}

/// The neighbours that count: cosine ≥ 0.80, the eight closest, closest first.
#[must_use]
pub fn nearest(mut all: Vec<Neighbour>) -> Vec<Neighbour> {
    all.retain(|n| n.cosine >= COS_MIN);
    all.sort_by(|a, b| {
        b.cosine
            .total_cmp(&a.cosine)
            .then(a.lesson_id.cmp(&b.lesson_id))
    });
    all.truncate(KNN);
    all
}

/// The table of §9.1. `cluster` is how many lessons a model may see at once (0: no model).
#[must_use]
pub fn decide(neighbours: &[Neighbour], cluster: usize) -> Decision {
    let auto = if cluster == 0 {
        COS_AUTO_NO_AI
    } else {
        COS_AUTO
    };
    let join = neighbours
        .iter()
        .find(|n| n.cosine >= auto && n.scope_ok && n.same_polarity);
    if let Some(n) = join {
        return Decision::Join {
            lesson_id: n.lesson_id.clone(),
            cosine: n.cosine,
        };
    }
    if cluster >= 2 && !neighbours.is_empty() {
        return Decision::Ask(neighbours.iter().take(cluster - 1).cloned().collect());
    }
    Decision::New
}

/// One confirmation of a lesson: a correction moment, an MCP `correct`, a line of a memory file.
#[derive(Debug, Clone, PartialEq)]
pub struct Confirmation {
    /// Confidence of the extraction (`c_i`).
    pub c: f32,
    /// Weight of the source (`src_i`).
    pub src: f32,
    /// When it happened, UTC ms.
    pub occurred_at: i64,
    /// The correction moment, if it came from one.
    pub moment: Option<String>,
    /// The conversation.
    pub conversation: Option<String>,
    /// It carried `never_again` or `reminder`.
    pub insistent: bool,
    /// Severity the extraction gave.
    pub severity: Severity,
}

/// `q_i = c_i · src_i · rec_i` (§9.3).
#[must_use]
pub fn q(c: f32, src: f32, age_ms: i64) -> f32 {
    let rec = if age_ms <= RECENT_MS { 1.0 } else { 0.8 };
    (c * src * rec).clamp(0.0, 1.0)
}

/// `confidence(L) = min(0.99, 1 − Π (1 − q_i))` (§9.3). Two readings of the same moment (a second
/// run, §1.4) count once, with the higher value.
#[must_use]
pub fn confidence(confirmations: &[Confirmation], now: i64) -> f32 {
    let mut by_moment: BTreeMap<String, f32> = BTreeMap::new();
    let mut loose = Vec::new();
    for c in confirmations {
        let v = q(c.c, c.src, now - c.occurred_at);
        match &c.moment {
            Some(m) => {
                let e = by_moment.entry(m.clone()).or_insert(0.0);
                *e = e.max(v);
            }
            None => loose.push(v),
        }
    }
    let product = by_moment
        .values()
        .chain(&loose)
        .fold(1.0f64, |p, v| p * (1.0 - f64::from(*v)));
    #[allow(clippy::cast_possible_truncation, reason = "a value between 0 and 1")]
    let conf = (1.0 - product) as f32;
    conf.min(MAX_CONFIDENCE)
}

/// `n_corr` of §9.4: corrections that count as separate — in different conversations, or at least
/// six hours apart.
#[must_use]
pub fn n_corrections(confirmations: &[Confirmation]) -> usize {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut sorted: Vec<&Confirmation> = confirmations
        .iter()
        .filter(|c| c.moment.as_deref().is_none_or(|m| seen.insert(m)))
        .collect();
    sorted.sort_by_key(|c| c.occurred_at);
    let mut counted: Vec<&Confirmation> = Vec::new();
    for c in sorted {
        let same = counted.iter().any(|k| {
            k.conversation == c.conversation
                && (c.occurred_at - k.occurred_at).abs() < DISTINCT_GAP_MS
        });
        if !same {
            counted.push(c);
        }
    }
    counted.len()
}

/// Severity of a lesson (§9.4): the highest the extractions gave; `high` after two separate
/// corrections or when the person said "never again" / "I told you"; `critical` after three; one
/// level up when the rule was broken although the AI had it. Never lower than it is, and a
/// `keep_doing` lesson never above `high`.
#[must_use]
pub fn severity(
    confirmations: &[Confirmation],
    times_violated: i64,
    polarity: Polarity,
    current: Option<Severity>,
) -> Severity {
    let mut sev = confirmations
        .iter()
        .map(|c| c.severity)
        .max()
        .unwrap_or(Severity::Med);
    match n_corrections(confirmations) {
        0 | 1 => {}
        2 => sev = sev.max(Severity::High),
        _ => sev = Severity::Critical,
    }
    if confirmations.iter().any(|c| c.insistent) {
        sev = sev.max(Severity::High);
    }
    if times_violated >= 1 {
        sev = sev.up();
    }
    if let Some(c) = current {
        sev = sev.max(c);
    }
    if polarity == Polarity::KeepDoing {
        sev = sev.min(Severity::High);
    }
    sev
}

/// A lesson as a model sees it in a merge call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// Label in the call (`L1`, …).
    pub label: String,
    /// Day it was learned (`YYYY-MM-DD`).
    pub date: String,
    /// `avoid` or `keep_doing`.
    pub polarity: String,
    /// `global`, `space`, `project`.
    pub scope: String,
    /// The rule.
    pub rule: String,
    /// When it applies.
    pub applies_when: String,
    /// When it does not.
    pub never_when: String,
    /// Strictest `ai_access` of the records it was learned from.
    pub access: AiAccess,
}

impl Member {
    /// The text a model reads.
    #[must_use]
    pub fn text(&self) -> String {
        format!(
            "{} · {} · {} · scope {}\nrule: {}\napplies_when: {}\nnever_when: {}",
            self.label,
            self.date,
            self.polarity,
            self.scope,
            self.rule,
            self.applies_when,
            self.never_when
        )
    }
}

/// The checks on a merge answer (§9.2): every lesson in exactly one group, a merged text only where
/// the lessons are one.
#[must_use]
pub fn merge_checks(value: &Value, labels: &[String]) -> Vec<String> {
    let mut errors = Vec::new();
    let mut seen: BTreeMap<&str, u32> = BTreeMap::new();
    for g in value
        .get("groups")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let members: Vec<&str> = g
            .get("members")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        for m in &members {
            *seen.entry(m).or_insert(0) += 1;
            if !labels.iter().any(|l| l == m) {
                errors.push(format!("{m} is not one of the lessons given"));
            }
        }
        let relation = g
            .get("relation")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let merged = g.get("merged").is_some_and(Value::is_object);
        let one = matches!(relation, "same_rule" | "one_generalizes_other");
        if one && members.len() >= 2 && !merged {
            errors.push(format!(
                "group {} is {relation} but has no merged rule",
                members.join("+")
            ));
        }
        if !one && merged {
            errors.push(format!(
                "group {} is {relation}: merged must be null",
                members.join("+")
            ));
        }
        if one && members.len() < 2 {
            errors.push(format!(
                "group {} is {relation} but has one member",
                members.join("+")
            ));
        }
    }
    for l in labels {
        match seen.get(l.as_str()).copied().unwrap_or(0) {
            1 => {}
            0 => errors.push(format!(
                "{l} is missing: every lesson must appear in exactly one group"
            )),
            _ => errors.push(format!("{l} appears in more than one group")),
        }
    }
    errors
}

/// What a model said about a cluster.
#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    /// The groups of the answer (`members`, `relation`, `merged`).
    Groups(Vec<Value>),
    /// No model answered (a gate refused, or the answer stayed invalid).
    NoAi(String),
    /// The budget does not allow the call.
    Wait(BudgetRefusal),
}

/// Ask a model how a small set of lessons relate (§9.2). The lessons travel as derived records, so
/// every gate of `llm::call` applies to them; `access` of each member decides where it may go.
pub fn judge(
    llm: &Llm<'_>,
    route: &Route<'_>,
    members: &[Member],
    ids: (Option<&str>, Option<&str>),
) -> Result<(Verdict, RunTotals)> {
    let records: Vec<SourceRecord> = members
        .iter()
        .map(|m| SourceRecord::derived(&m.label, "other", &m.text(), m.access))
        .collect();
    let labels: Vec<String> = members.iter().map(|m| m.label.clone()).collect();
    let schema = schema();
    let semantic = |v: &Value| merge_checks(v, &labels);
    let mut spec = CallSpec::new(
        super::STEP_MERGE,
        PROMPT_VERSION,
        SCHEMA_VERSION,
        SYSTEM,
        &schema,
        &records,
    );
    spec.run_id = ids.0;
    spec.job_id = ids.1;
    spec.semantic = Some(&semantic);
    let mut totals = RunTotals::default();
    let result = match llm.call(&spec, route)? {
        Outcome::Refused(Refusal::Budget(why)) => return Ok((Verdict::Wait(why), totals)),
        Outcome::Refused(why) => return Ok((Verdict::NoAi(why.to_string()), totals)),
        Outcome::Answered(r) => r,
    };
    totals.tokens_in = result.usage.tokens_in;
    totals.tokens_cached = result.usage.tokens_cached;
    totals.tokens_out = result.usage.tokens_out;
    totals.cost_usd = result.cost;
    // a cluster is judged as a whole; halves of it would each miss lessons
    if let ([part], true) = (result.parts.as_slice(), result.fallback.is_empty()) {
        let groups = part
            .value
            .get("groups")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        return Ok((Verdict::Groups(groups), totals));
    }
    let waiting = result.fallback.iter().find_map(|f| match &f.kind {
        FallbackKind::Budget(b) => Some(b.clone()),
        _ => None,
    });
    Ok((
        waiting.map_or_else(
            || Verdict::NoAi("no valid answer".to_string()),
            Verdict::Wait,
        ),
        totals,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::validate::{check_schema, unsupported_keywords};
    use serde_json::json;

    const DAY: i64 = 86_400_000;

    fn conf(c: f32, src: f32, at: i64, moment: &str, conv: &str) -> Confirmation {
        Confirmation {
            c,
            src,
            occurred_at: at,
            moment: Some(moment.to_string()),
            conversation: Some(conv.to_string()),
            insistent: false,
            severity: Severity::Med,
        }
    }

    #[test]
    fn prompt_and_schema_are_the_spec_text() {
        let spec = std::fs::read_to_string(format!(
            "{}/../../spec/05_gedaechtnis_recall.md",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        assert!(
            spec.contains(SYSTEM.trim_end()),
            "lesson_merge.v1 prompt differs from 05 §9.2"
        );
        assert!(
            spec.contains(SCHEMA_JSON.trim_end()),
            "lesson_merge.v1 schema differs from 05 §9.2"
        );
        assert!(SYSTEM.starts_with("{{PREAMBLE}}\n\nTASK: You get a small set of lessons"));
        assert!(SYSTEM
            .trim_end()
            .ends_with("every input lesson must appear in exactly one group."));
        let s = schema();
        assert_eq!(s["$id"], "cortex/lesson_merge.v1");
        assert_eq!(unsupported_keywords(&s), Vec::<String>::new());
    }

    #[test]
    fn thresholds_of_9_1() {
        assert_eq!(
            (KNN, COS_MIN, COS_AUTO, COS_AUTO_NO_AI, COS_REPROCESS),
            (8, 0.80, 0.93, 0.92, 0.86)
        );
        assert_eq!(
            embed_text(" Use pnpm. ", "repo atlas"),
            "Use pnpm. | repo atlas"
        );
    }

    #[test]
    fn scope_ok_table() {
        let g = Scoped::new("global", None, &[]);
        let pa = Scoped::new("project", Some("prj_A"), &["prj_A"]);
        let pb = Scoped::new("project", Some("prj_B"), &["prj_B"]);
        let sa = Scoped::new("space", Some("spc_A"), &[]);
        let sb = Scoped::new("space", Some("spc_B"), &[]);
        assert!(scope_ok(&g, &g));
        assert!(scope_ok(&pa, &pa) && !scope_ok(&pa, &pb));
        assert!(scope_ok(&sa, &sa) && !scope_ok(&sa, &sb));
        assert!(scope_ok(&g, &pa) && scope_ok(&pa, &g));
        assert!(!scope_ok(&g, &sa) && !scope_ok(&sa, &pa));
    }

    #[test]
    fn a_global_and_a_project_lesson_become_global_only_across_projects() {
        let pa = Scoped::new("project", Some("prj_A"), &["prj_A"]);
        // the global one was learned in another project: the rule holds everywhere
        let g_b = Scoped::new("global", None, &["prj_B"]);
        assert_eq!(merged_scope(&g_b, &pa), ("global".to_string(), None));
        assert_eq!(merged_scope(&pa, &g_b), ("global".to_string(), None));
        // both come from the same project: it stays with the project
        let g_a = Scoped::new("global", None, &["prj_A"]);
        assert_eq!(
            merged_scope(&g_a, &pa),
            ("project".to_string(), Some("prj_A".to_string()))
        );
        // a global lesson from a chat without a project counts as elsewhere
        let g = Scoped::new("global", None, &[]);
        assert_eq!(merged_scope(&g, &pa).0, "global");
        assert_eq!(
            merged_scope(&pa, &pa),
            ("project".to_string(), Some("prj_A".to_string()))
        );
    }

    fn n(id: &str, cosine: f32, scope_ok: bool, same_polarity: bool) -> Neighbour {
        Neighbour {
            lesson_id: id.to_string(),
            cosine,
            scope_ok,
            same_polarity,
        }
    }

    #[test]
    fn decision_table_of_9_1() {
        // cos >= 0.93, scope ok, same polarity: join without a model
        let near = nearest(vec![
            n("les_a", 0.95, true, true),
            n("les_b", 0.85, true, true),
            n("les_c", 0.5, true, true),
        ]);
        assert_eq!(near.len(), 2, "below 0.80 is no neighbour");
        assert_eq!(
            decide(&near, CLUSTER_API),
            Decision::Join {
                lesson_id: "les_a".into(),
                cosine: 0.95
            }
        );
        // between 0.80 and 0.93: a model is asked, with at most seven lessons next to the candidate
        let mid = nearest(vec![
            n("les_a", 0.9, true, true),
            n("les_b", 0.85, true, true),
        ]);
        assert_eq!(decide(&mid, CLUSTER_API), Decision::Ask(mid.clone()));
        assert_eq!(decide(&mid, CLUSTER_LOCAL), Decision::Ask(mid.clone()));
        let many: Vec<Neighbour> = (0..12)
            .map(|i| {
                n(
                    &format!("les_{i:02}"),
                    0.9 - 0.005 * f32::from(u8::try_from(i).unwrap()),
                    true,
                    true,
                )
            })
            .collect();
        let near = nearest(many);
        assert_eq!(near.len(), 8);
        match decide(&near, CLUSTER_API) {
            Decision::Ask(c) => assert_eq!(c.len(), 7),
            other => panic!("{other:?}"),
        }
        match decide(&near, CLUSTER_LOCAL) {
            Decision::Ask(c) => assert_eq!(c.len(), 3),
            other => panic!("{other:?}"),
        }
        // without a model: only from 0.92, otherwise a new lesson
        assert_eq!(decide(&mid, 0), Decision::New);
        let close = nearest(vec![n("les_a", 0.925, true, true)]);
        assert_eq!(
            decide(&close, 0),
            Decision::Join {
                lesson_id: "les_a".into(),
                cosine: 0.925
            }
        );
        assert_eq!(
            decide(&close, CLUSTER_API),
            Decision::Ask(close.clone()),
            "0.925 is below 0.93"
        );
        // very close but the other polarity or another project: never joined silently
        let opposite = nearest(vec![n("les_a", 0.97, true, false)]);
        assert_eq!(
            decide(&opposite, CLUSTER_API),
            Decision::Ask(opposite.clone())
        );
        assert_eq!(decide(&opposite, 0), Decision::New);
        let elsewhere = nearest(vec![n("les_a", 0.97, false, true)]);
        assert_eq!(decide(&elsewhere, 0), Decision::New);
        assert_eq!(decide(&[], CLUSTER_API), Decision::New);
    }

    #[test]
    fn confidence_formula_with_the_values_of_the_spec() {
        // test case 29: c = 0.93, 0.8, 0.7 (live, live, imported) -> q = 0.93, 0.8, 0.63 -> 0.9948 -> 0.99
        let now = 400 * DAY;
        let three = [
            conf(0.93, SRC_LIVE, now - 10 * DAY, "m1", "c1"),
            conf(0.8, SRC_LIVE, now - 5 * DAY, "m2", "c2"),
            conf(0.7, SRC_IMPORTED, now - DAY, "m3", "c3"),
        ];
        assert!((q(0.7, SRC_IMPORTED, DAY) - 0.63).abs() < 1e-6);
        assert!((confidence(&three, now) - 0.99).abs() < 1e-6);
        // without the cap it would be 0.9948
        assert!((confidence(&three[..2], now) - 0.986).abs() < 1e-6);
        // one template lesson: at most 0.4
        assert!((confidence(&[conf(0.4, SRC_LIVE, now, "m1", "c1")], now) - 0.4).abs() < 1e-6);
        // older than a year counts 0.8
        assert!(
            (confidence(&[conf(0.5, SRC_LIVE, now - 366 * DAY, "m1", "c1")], now) - 0.4).abs()
                < 1e-6
        );
        assert!(
            (confidence(&[conf(0.5, SRC_LIVE, now - 365 * DAY, "m1", "c1")], now) - 0.5).abs()
                < 1e-6
        );
        // the same moment read twice (a second run) counts once, with the higher value
        let twice = [
            conf(0.4, SRC_LIVE, now, "m1", "c1"),
            conf(0.9, SRC_LIVE, now, "m1", "c1"),
        ];
        assert!((confidence(&twice, now) - 0.9).abs() < 1e-6);
        assert!(confidence(&[], now).abs() < f32::EPSILON);
        assert_eq!((SRC_MCP, SRC_MEMORY_FILE), (1.0, 0.85));
    }

    #[test]
    fn corrections_count_as_separate_across_conversations_or_six_hours() {
        let h = 3_600_000;
        let same_talk = [
            conf(0.5, 1.0, 0, "m1", "c1"),
            conf(0.5, 1.0, 2 * h, "m2", "c1"),
        ];
        assert_eq!(n_corrections(&same_talk), 1);
        let later = [
            conf(0.5, 1.0, 0, "m1", "c1"),
            conf(0.5, 1.0, 6 * h, "m2", "c1"),
        ];
        assert_eq!(n_corrections(&later), 2);
        let other_talk = [
            conf(0.5, 1.0, 0, "m1", "c1"),
            conf(0.5, 1.0, 60_000, "m2", "c2"),
        ];
        assert_eq!(n_corrections(&other_talk), 2);
        // a second reading of the same moment is not a second correction
        let reread = [conf(0.4, 1.0, 0, "m1", "c1"), conf(0.9, 1.0, 0, "m1", "c1")];
        assert_eq!(n_corrections(&reread), 1);
    }

    #[test]
    fn severity_and_escalation() {
        let one = [conf(0.5, 1.0, 0, "m1", "c1")];
        let two = [one[0].clone(), conf(0.5, 1.0, 0, "m2", "c2")];
        let three = [
            two[0].clone(),
            two[1].clone(),
            conf(0.5, 1.0, 0, "m3", "c3"),
        ];
        let a = Polarity::Avoid;
        assert_eq!(severity(&one, 0, a, None), Severity::Med);
        assert_eq!(severity(&two, 0, a, None), Severity::High);
        // "corrected three times -> critical"
        assert_eq!(severity(&three, 0, a, None), Severity::Critical);
        // the rule was in the AI's context and broken anyway: one level up
        assert_eq!(severity(&one, 1, a, None), Severity::High);
        assert_eq!(severity(&two, 1, a, None), Severity::Critical);
        // "never again" or "I told you" in any moment
        let mut insistent = one.clone();
        insistent[0].insistent = true;
        assert_eq!(severity(&insistent, 0, a, None), Severity::High);
        // the highest the extractions gave
        let mut low = one.clone();
        low[0].severity = Severity::Low;
        assert_eq!(severity(&low, 0, a, None), Severity::Low);
        let mut crit = one.clone();
        crit[0].severity = Severity::Critical;
        assert_eq!(severity(&crit, 0, a, None), Severity::Critical);
        // never lowered by a run
        assert_eq!(severity(&low, 0, a, Some(Severity::High)), Severity::High);
        // keep_doing lessons end at high
        assert_eq!(
            severity(&three, 1, Polarity::KeepDoing, None),
            Severity::High
        );
    }

    #[test]
    fn merge_answers_are_checked() {
        let labels: Vec<String> = ["L1", "L2", "L3"]
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        let merged = json!({"title": "Ask before long renders", "rule": "Ask before any render longer than 2 minutes.",
                            "applies_when": "render jobs", "never_when": "", "scope": "global"});
        let good = json!({"groups": [
            {"members": ["L1", "L2"], "relation": "same_rule", "merged": merged},
            {"members": ["L3"], "relation": "distinct", "merged": null}]});
        assert_eq!(check_schema(&schema(), &good), Vec::<String>::new());
        assert_eq!(merge_checks(&good, &labels), Vec::<String>::new());
        let missing = json!({"groups": [{"members": ["L1", "L2"], "relation": "same_rule", "merged": merged}]});
        assert!(merge_checks(&missing, &labels)[0].contains("L3 is missing"));
        let twice = json!({"groups": [
            {"members": ["L1", "L2"], "relation": "same_rule", "merged": merged},
            {"members": ["L2", "L3"], "relation": "conflicting", "merged": null}]});
        assert!(merge_checks(&twice, &labels)
            .iter()
            .any(|e| e.contains("L2 appears in more than one")));
        let conflict_merged = json!({"groups": [
            {"members": ["L1", "L2"], "relation": "conflicting", "merged": merged},
            {"members": ["L3"], "relation": "distinct", "merged": null}]});
        assert!(merge_checks(&conflict_merged, &labels)[0].contains("merged must be null"));
        let no_text = json!({"groups": [
            {"members": ["L1", "L2"], "relation": "one_generalizes_other", "merged": null},
            {"members": ["L3"], "relation": "distinct", "merged": null}]});
        assert!(merge_checks(&no_text, &labels)[0].contains("no merged rule"));
        let foreign = json!({"groups": [
            {"members": ["L1", "L2", "L3", "L9"], "relation": "same_rule", "merged": merged}]});
        assert!(merge_checks(&foreign, &labels)
            .iter()
            .any(|e| e.contains("L9 is not one")));
        // the schema refuses labels that are no labels
        let bad = json!({"groups": [{"members": ["r1"], "relation": "distinct", "merged": null}]});
        assert_ne!(check_schema(&schema(), &bad), Vec::<String>::new());
    }

    #[test]
    fn a_member_reads_as_label_date_and_rule() {
        let m = Member {
            label: "L2".into(),
            date: "2026-11-28".into(),
            polarity: "avoid".into(),
            scope: "project".into(),
            rule: "Use pnpm, not npm.".into(),
            applies_when: "installing packages".into(),
            never_when: String::new(),
            access: AiAccess::All,
        };
        assert_eq!(
            m.text(),
            "L2 · 2026-11-28 · avoid · scope project\nrule: Use pnpm, not npm.\napplies_when: installing packages\nnever_when: "
        );
    }
}
