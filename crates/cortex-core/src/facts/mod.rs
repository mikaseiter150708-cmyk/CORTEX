//! Entities and facts (05 §5–§7): jobs `extract_conv` (J2), `resolve_entities` (J3) and
//! `reconcile_facts` (J4).
//!
//! * [`rules`] — the No-AI reading of §2.2: known names (gazetteer), patterns (file paths, URLs,
//!   `@handles`, versions), capitalised proper names, and the two rule facts (`uses` from import
//!   statements and `package.json`, `located_in` from the project path).
//! * [`prompt`] — the model reading: schema and prompt `extract.v3` (§5.3, §5.4) word for word, the
//!   checks of §5.5; schema and prompt of the entity confirmation (§6.2, §6.3) and of the
//!   contradiction judge (§7.3).
//! * [`resolve`] — entity resolution (§6.1): blocking, score, decision, merges that can be undone.
//! * [`reconcile`] — bi-temporal facts (§7.1), contradiction candidates and their resolution (§7.2),
//!   the judge's verdicts (§7.3), a person's own decision.
//! * [`store`] — the rows: candidates, entities, aliases, mentions, provenance, facts, Inbox.
//! * [`job`] — the three jobs.
//!
//! A reading never writes an entity or a fact itself: job J2 leaves **candidates**
//! (`entity_candidates`, `fact_candidates`), J3 decides which entity each one is, J4 turns the fact
//! candidates into facts. What a person set (`created_by = 'user'`, a `human_overrides` row) is never
//! changed by a job (§0.6).
//!
//! Where 03 and 05 name things differently, 03 holds: the type `organization` is stored as
//! `company`, the entity `user` is the `person` row with `is_self = 1`, `asserted_by` `tool` and
//! `quoted` are stored as `other` and `document`.

pub mod job;
pub mod norm;
pub mod prompt;
pub mod reconcile;
pub mod resolve;
pub mod rules;
pub mod store;

pub use job::{run_extract_job, run_reconcile_job, run_resolve_job, Deps};

/// Agent name in `derivation_runs`.
pub const AGENT: &str = concat!("cortex.facts@", env!("CARGO_PKG_VERSION"));
/// Job type and step of J2.
pub const STEP_EXTRACT: &str = "extract_conv";
/// Job type and step of J3.
pub const STEP_RESOLVE: &str = "resolve_entities";
/// Job type and step of J4.
pub const STEP_RECONCILE: &str = "reconcile_facts";
/// Queue priority of the three jobs: below lessons (05 §1.1: J2–J4 = 4, J5/J6 = 2).
pub const PRIORITY: i64 = 24;
/// `prompt_version` of a run without a model.
pub const RULES_VERSION: &str = "extract_rules.v1";

/// The entity types of 05 §5.2.
pub const ENTITY_TYPES: [&str; 10] = [
    "person",
    "project",
    "organization",
    "tool",
    "file",
    "place",
    "concept",
    "product",
    "event",
    "user",
];

/// The `entity_types.key` a type of §5.2 is stored under (03 names an organization `company`; the
/// user is a person).
#[must_use]
pub fn storage_type(spec_type: &str) -> &str {
    match spec_type {
        "organization" => "company",
        "user" => "person",
        other => other,
    }
}

/// How a predicate limits its objects (§5.2, column "funktional").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Functional {
    /// Several objects at the same time are fine.
    No,
    /// At most one valid object at a time.
    Yes,
    /// At most one per organization named in the object (`role`).
    PerOrg,
    /// At most one per key of an object `Key: Value` (`has_property`).
    PerKey,
}

/// The controlled predicate vocabulary of §5.2.
pub const PREDICATES: [(&str, Functional); 20] = [
    ("prefers", Functional::No),
    ("avoids", Functional::No),
    ("uses", Functional::No),
    ("works_on", Functional::No),
    ("works_at", Functional::Yes),
    ("role", Functional::PerOrg),
    ("lives_in", Functional::Yes),
    ("located_in", Functional::Yes),
    ("owns", Functional::No),
    ("has_status", Functional::Yes),
    ("has_deadline", Functional::Yes),
    ("has_price", Functional::Yes),
    ("has_version", Functional::Yes),
    ("depends_on", Functional::No),
    ("part_of", Functional::No),
    ("created_by", Functional::Yes),
    ("contact_of", Functional::No),
    ("knows_about", Functional::No),
    ("goal", Functional::No),
    ("has_property", Functional::PerKey),
];

/// How a predicate limits its objects; free predicates (`x_…`) and unknown ones do not.
#[must_use]
pub fn functional(predicate: &str) -> Functional {
    PREDICATES
        .iter()
        .find(|(p, _)| *p == predicate)
        .map_or(Functional::No, |(_, f)| *f)
}

/// A place in a record that supports an object.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Evidence {
    /// The record.
    pub record_id: String,
    /// Character offset of the quote in `records.text`; `None`: the record as a whole.
    pub quote_start: Option<i64>,
    /// One past its last character.
    pub quote_end: Option<i64>,
}

/// An entity as one reading names it.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityDraft {
    /// Name as written.
    pub name: String,
    /// Type as stored (`entity_types.key`).
    pub kind: String,
    /// The entity it is, when the reading knows (gazetteer hit, `known_id` of an answer).
    pub known_id: Option<String>,
    /// Other names used for it.
    pub aliases: Vec<String>,
    /// Short description, if the reading gave one.
    pub description: Option<String>,
    /// Up to three places.
    pub evidence: Vec<Evidence>,
    /// How often it was named.
    pub mentions: u32,
}

/// What a fact points at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ref {
    /// The person the record belongs to.
    User,
    /// An entity that exists (`ent_…`).
    Known(String),
    /// The entity draft at this index of the same reading.
    New(usize),
}

/// A fact as one reading states it (the fields of §5.3).
#[derive(Debug, Clone, PartialEq)]
pub struct FactDraft {
    /// Subject.
    pub subject: Ref,
    /// Predicate (vocabulary of §5.2 or `x_…`).
    pub predicate: String,
    /// Object as text.
    pub object_text: String,
    /// Object as entity, if it is one.
    pub object: Option<Ref>,
    /// "no longer", "not".
    pub negated: bool,
    /// World time it became true (ms), if the text says.
    pub valid_from: Option<i64>,
    /// `day`, `month`, `year`, `unknown`.
    pub precision: String,
    /// World time it stopped being true (ms).
    pub valid_to: Option<i64>,
    /// `none`, `now`, `since`, `until`, `switched`, `no_longer`, `planned`.
    pub cue: String,
    /// 0..1.
    pub confidence: f64,
    /// `user`, `assistant`, `tool`, `quoted`.
    pub asserted_by: String,
    /// One to three places.
    pub evidence: Vec<Evidence>,
}

/// What one reading of a conversation (or of one window of it) found.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reading {
    /// Entities.
    pub entities: Vec<EntityDraft>,
    /// Facts.
    pub facts: Vec<FactDraft>,
    /// What the next window needs to know (model readings only).
    pub carry_summary: String,
    /// What was left out and why (`facts over the limit`, …).
    pub warnings: Vec<String>,
}

/// One record of a conversation as the step reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    /// `rec_…`
    pub id: String,
    /// `records.num`: the order inside one import.
    pub num: i64,
    /// `user`, `assistant`, `machine`, `other`.
    pub speaker: String,
    /// Text as sealed.
    pub text: String,
    /// Content time (ms).
    pub created_at: i64,
    /// When CORTEX sealed it (ms).
    pub sealed_at: i64,
    /// Language, if classification set one.
    pub lang: Option<String>,
}

/// A calendar day `YYYY-MM-DD` (or a full RFC 3339 instant) as milliseconds, UTC midnight for a day.
#[must_use]
pub fn parse_date(s: &str) -> Option<i64> {
    let s = s.trim();
    if let Ok(d) = s.parse::<jiff::civil::Date>() {
        return d
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .ok()
            .map(|z| z.timestamp().as_millisecond());
    }
    if let Ok(t) = s.parse::<jiff::Timestamp>() {
        return Some(t.as_millisecond());
    }
    // 'YYYY-MM' and 'YYYY'
    let parts: Vec<&str> = s.split('-').collect();
    let num = |p: &str| p.parse::<i16>().ok();
    let (y, m) = match parts.as_slice() {
        [y] if y.len() == 4 => (num(y)?, 1),
        [y, m] if y.len() == 4 && m.len() == 2 => (num(y)?, num(m)?),
        _ => return None,
    };
    let d = jiff::civil::Date::new(y, i8::try_from(m).ok()?, 1).ok()?;
    d.to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .ok()
        .map(|z| z.timestamp().as_millisecond())
}

/// The UTC calendar day of a moment, as milliseconds at its midnight (`date(recorded_at)` of §7.2).
#[must_use]
pub fn day_start(ms: i64) -> i64 {
    ms.div_euclid(86_400_000) * 86_400_000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vocabulary_is_the_table_of_the_spec() {
        let spec = std::fs::read_to_string(format!(
            "{}/../../spec/05_gedaechtnis_recall.md",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        for (p, f) in PREDICATES {
            let row = spec
                .lines()
                .find(|l| l.starts_with(&format!("| `{p}` |")))
                .unwrap_or_else(|| panic!("{p} is not in the table of §5.2"));
            let last = row.trim_end_matches('|').rsplit('|').next().unwrap().trim();
            assert_eq!(last.starts_with("ja"), f != Functional::No, "{p}: {last}");
        }
        assert_eq!(functional("x_render_engine"), Functional::No);
        assert_eq!(functional("role"), Functional::PerOrg);
        assert_eq!(functional("has_property"), Functional::PerKey);
        for t in ENTITY_TYPES {
            assert!(spec.contains(&format!("`{t}`")));
        }
        assert_eq!(storage_type("organization"), "company");
        assert_eq!(storage_type("user"), "person");
        assert_eq!(storage_type("tool"), "tool");
    }

    #[test]
    fn dates() {
        assert_eq!(parse_date("1970-01-02"), Some(86_400_000));
        assert_eq!(parse_date("1970-02"), Some(31 * 86_400_000));
        assert_eq!(parse_date("1971"), Some(365 * 86_400_000));
        assert_eq!(parse_date("1970-01-01T00:00:01Z"), Some(1_000));
        assert_eq!(parse_date("next week"), None);
        assert_eq!(day_start(86_400_000 + 5), 86_400_000);
    }
}
