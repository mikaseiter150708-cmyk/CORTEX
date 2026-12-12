//! Tagging schemas (05 §17.5): a set of labels the person defines ("Art": idea · decision · mistake ·
//! question), applied to the entries of a scope — by a rule where a label has one, by a model for
//! the rest, and never before the cost was shown and accepted.
//!
//! - A schema is a row in `schemas` with its definition; every label has a row in `schema_labels`
//!   and a tag (`tags.name = "<schema>/<key>"`). The current labels of an object are `taggings`.
//! - What one run said about one object — "none" included — is a row in `schema_run_items`; coverage
//!   ([`coverage`]) and the comparison of two runs ([`compare_runs`]) read those.
//! - A second run over the same objects is reconciled as 05 §1.4 says for tags, by the key (object,
//!   schema, label): a label both runs give stays with the higher confidence, a new one is added, one
//!   only the old run gave leaves the current state (its run item stays). A label the person set
//!   ([`set_label`]) is never changed by a run.
//! - [`job`] is J12 `run_schema`: scope, estimate, the yes, rules first, the rest in batches.

pub mod job;

pub use job::{approve, plan, run_schema_job, Plan};

use crate::error::{Error, Result};
use crate::ids::new_id;
use regex::Regex;
use rusqlite::{params, Connection, OptionalExtension as _};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// `jobs.type` of J12.
pub const STEP: &str = "run_schema";
/// Who derives: the agent name of every run of this module.
pub const AGENT: &str = concat!("cortex.schemas@", env!("CARGO_PKG_VERSION"));
/// Priority of J12 in the queue: the band of the derivations (20) plus `10 − rank` of 05 §1.1 (8).
pub const PRIORITY: i64 = 22;
/// Prompt version of the tagging call.
pub const PROMPT_VERSION: &str = "tag_apply.v1";
/// Schema version of the answer.
pub const SCHEMA_VERSION: &str = "tags.v1";
/// Name of the rule pass (`derivation_runs.prompt_version` of a run without a model).
pub const RULES_VERSION: &str = "tag_rules.v1";
/// The label key that means "no label fits".
pub const NONE: &str = "none";
/// Below this confidence a label counts as "low confidence" (§17.5 coverage).
pub const CONFIDENT: f64 = 0.5;
/// `inbox_items.kind` of the summary after a second run.
pub const INBOX_SUMMARY: &str = "reprocess_summary";

/// The system prompt of 05 §17.5, word for word; the `{{multi ? … : …}}` part is resolved by
/// [`system_prompt`].
pub const SYSTEM_TEMPLATE: &str = r#"{{PREAMBLE}}

TASK: Apply the tagging schema in <context><schema> to each item in <records>.
For each item choose the label key whose description fits best ({{multi ? "one or more labels" : "exactly one label"}}),
or "none" if no label fits and allow_none is true. Judge only by the item's own text and the schema
descriptions. confidence 0–1. Return {"tags": [{"r": "r1", "labels": ["idea"], "confidence": 0.8}, ...]}
with one entry per item in input order.
"#;

const MULTI_SWITCH: &str = r#"{{multi ? "one or more labels" : "exactly one label"}}"#;

/// The prompt for a schema: the template with the `multi` switch resolved.
#[must_use]
pub fn system_prompt(multi: bool) -> String {
    SYSTEM_TEMPLATE.replace(
        MULTI_SWITCH,
        if multi {
            "one or more labels"
        } else {
            "exactly one label"
        },
    )
}

/// A rule that decides a label without a model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Rule {
    /// A regular expression over the entry's text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regex: Option<String>,
    /// Words or phrases; one of them in the text (without case) is a hit.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
}

/// One label of a schema.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Label {
    /// Key the runs store (`idea`).
    pub key: String,
    /// Name shown (`Idea`).
    pub label: String,
    /// What the label means; the model judges by it.
    #[serde(default)]
    pub description: String,
    /// A rule, if the label can be decided without a model.
    #[serde(default)]
    pub rule: Option<Rule>,
}

/// Which entries a schema looks at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Filter {
    /// Only these speakers (`user`, `assistant`, …); empty: all.
    #[serde(default)]
    pub speaker: Vec<String>,
    /// Only entries with at least this many tokens.
    #[serde(default)]
    pub min_tokens: u32,
}

fn records_only() -> Vec<String> {
    vec!["record".to_string()]
}

fn yes() -> bool {
    true
}

/// The definition of a schema (`schemas.definition`, 05 §17.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Definition {
    /// Name ("Art").
    pub name: String,
    /// What the schema is about.
    #[serde(default)]
    pub description: String,
    /// Kinds of objects; only `record` is supported.
    #[serde(default = "records_only")]
    pub applies_to: Vec<String>,
    /// Which entries.
    #[serde(default)]
    pub filter: Filter,
    /// May an entry have several labels?
    #[serde(default)]
    pub multi: bool,
    /// The labels.
    pub labels: Vec<Label>,
    /// May an entry have no label?
    #[serde(default = "yes")]
    pub allow_none: bool,
}

impl Definition {
    /// Check a definition: a name, at least one label, unique keys, rules that compile.
    pub fn validate(&self) -> Result<()> {
        let bad = |why: String| Err(Error::Invalid(why));
        if self.name.trim().is_empty() || self.name.contains('/') {
            return bad("a schema needs a name without a slash".into());
        }
        if self.applies_to != records_only() {
            return bad("a schema applies to records only".into());
        }
        if self.labels.is_empty() {
            return bad("a schema needs at least one label".into());
        }
        let mut seen = std::collections::BTreeSet::new();
        for l in &self.labels {
            let key_ok = !l.key.is_empty()
                && l.key != NONE
                && l.key
                    .chars()
                    .all(|c| c.is_alphanumeric() || c == '_' || c == '-');
            if !key_ok {
                return bad(format!("label key \"{}\" is not usable", l.key));
            }
            if !seen.insert(l.key.as_str()) {
                return bad(format!("label key \"{}\" is used twice", l.key));
            }
            if let Some(re) = l.rule.as_ref().and_then(|r| r.regex.as_ref()) {
                if let Err(e) = Regex::new(re) {
                    return bad(format!("the rule of \"{}\" does not compile: {e}", l.key));
                }
            }
        }
        Ok(())
    }

    /// Does any label have a rule?
    #[must_use]
    pub fn has_rules(&self) -> bool {
        self.labels.iter().any(|l| {
            l.rule
                .as_ref()
                .is_some_and(|r| r.regex.is_some() || !r.keywords.is_empty())
        })
    }

    /// Does every label have a rule (no model needed)?
    #[must_use]
    pub fn all_rules(&self) -> bool {
        self.labels.iter().all(|l| {
            l.rule
                .as_ref()
                .is_some_and(|r| r.regex.is_some() || !r.keywords.is_empty())
        })
    }

    /// What the model sees of the schema inside `<context>`.
    #[must_use]
    pub fn context(&self) -> String {
        let labels: Vec<Value> = self
            .labels
            .iter()
            .map(|l| json!({"key": l.key, "label": l.label, "description": l.description}))
            .collect();
        format!(
            "<schema>{}</schema>",
            json!({"name": self.name, "description": self.description, "multi": self.multi,
                   "allow_none": self.allow_none, "labels": labels})
        )
    }

    /// The JSON schema of the answer for this definition (`tags.v1`).
    #[must_use]
    pub fn answer_schema(&self) -> Value {
        let mut keys: Vec<&str> = self.labels.iter().map(|l| l.key.as_str()).collect();
        if self.allow_none {
            keys.push(NONE);
        }
        json!({
            "$id": "cortex/tags.v1",
            "type": "object", "required": ["tags"],
            "properties": { "tags": { "type": "array", "items": {
                "type": "object", "required": ["r", "labels", "confidence"],
                "properties": {
                    "r": { "type": "string", "pattern": "^r[0-9]+$" },
                    "labels": { "type": "array", "minItems": 1, "items": { "enum": keys } },
                    "confidence": { "type": "number", "minimum": 0, "maximum": 1 } } } } }
        })
    }

    /// The step's own checks on a schema-valid answer: one label unless `multi`, "none" alone.
    #[must_use]
    pub fn answer_checks(&self, answer: &Value) -> Vec<String> {
        let mut errors = Vec::new();
        for t in answer
            .get("tags")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
        {
            let r = t.get("r").and_then(Value::as_str).unwrap_or("?");
            let labels: Vec<&str> = t
                .get("labels")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            if !self.multi && labels.len() != 1 {
                errors.push(format!("{r}: exactly one label, got {}", labels.len()));
            } else if labels.len() > 1 && labels.contains(&NONE) {
                errors.push(format!("{r}: \"none\" cannot stand next to a label"));
            }
        }
        errors
    }
}

/// The rules of a definition, compiled.
#[derive(Debug)]
pub struct Rules {
    multi: bool,
    rules: Vec<(String, Option<Regex>, Vec<String>)>,
}

impl Rules {
    /// Compile the rules of a definition.
    pub fn compile(def: &Definition) -> Result<Self> {
        let mut rules = Vec::new();
        for l in &def.labels {
            let Some(rule) = &l.rule else { continue };
            let re = rule
                .regex
                .as_ref()
                .map(|r| {
                    Regex::new(r).map_err(|e| Error::Invalid(format!("rule of {}: {e}", l.key)))
                })
                .transpose()?;
            let words: Vec<String> = rule
                .keywords
                .iter()
                .map(|k| k.trim().to_lowercase())
                .filter(|k| !k.is_empty())
                .collect();
            if re.is_some() || !words.is_empty() {
                rules.push((l.key.clone(), re, words));
            }
        }
        Ok(Self {
            multi: def.multi,
            rules,
        })
    }

    /// The labels the rules give a text: the first that hits, or all that hit for a `multi` schema.
    /// Empty: no rule decides.
    #[must_use]
    pub fn decide(&self, text: &str) -> Vec<String> {
        let lower = text.to_lowercase();
        let mut out = Vec::new();
        for (key, re, words) in &self.rules {
            let hit = re.as_ref().is_some_and(|r| r.is_match(text))
                || words.iter().any(|w| lower.contains(w.as_str()));
            if hit {
                out.push(key.clone());
                if !self.multi {
                    break;
                }
            }
        }
        out
    }
}

/// A schema as stored.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Schema {
    /// `sch_…`
    pub id: String,
    /// Version, raised with every change of the definition.
    pub version: i64,
    /// Who made it: `user`, `system` (the four built-in ones), `ai`.
    pub created_by: String,
    /// The definition.
    pub definition: Definition,
}

fn sync_labels(
    conn: &Connection,
    id: &str,
    def: &Definition,
    created_by: &str,
    now: i64,
) -> Result<()> {
    for (sort, l) in def.labels.iter().enumerate() {
        let existing: Option<String> = conn
            .query_row(
                "SELECT id FROM schema_labels WHERE schema_id = ?1 AND label = ?2",
                params![id, l.key],
                |r| r.get(0),
            )
            .optional()?;
        let label_id = if let Some(label_id) = existing {
            conn.execute(
                "UPDATE schema_labels SET description = ?2, sort = ?3 WHERE id = ?1",
                params![label_id, l.description, i64::try_from(sort).unwrap_or(0)],
            )?;
            label_id
        } else {
            let label_id = new_id("lbl");
            conn.execute(
                "INSERT INTO schema_labels(id, schema_id, label, description, sort) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![label_id, id, l.key, l.description, i64::try_from(sort).unwrap_or(0)],
            )?;
            label_id
        };
        let name = format!("{}/{}", def.name, l.key);
        let n = conn.execute(
            "UPDATE tags SET name = ?2 WHERE label_id = ?1",
            params![label_id, name],
        )?;
        if n == 0 {
            conn.execute(
                "INSERT INTO tags(id, name, label_id, created_by, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![new_id("tag"), name, label_id, created_by, now],
            )?;
        }
    }
    Ok(())
}

/// Store a new schema with its labels and their tags. Returns its id.
pub fn define(conn: &Connection, def: &Definition, created_by: &str, now: i64) -> Result<String> {
    def.validate()?;
    let taken: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM schemas WHERE name = ?1 COLLATE NOCASE)",
        [&def.name],
        |r| r.get(0),
    )?;
    if taken {
        return Err(Error::Invalid(format!(
            "a schema named {} exists already",
            def.name
        )));
    }
    let id = new_id("sch");
    conn.execute(
        "INSERT INTO schemas(id, name, description, version, definition, created_by, created_at, updated_at) \
         VALUES (?1, ?2, ?3, 1, ?4, ?5, ?6, ?6)",
        params![id, def.name, def.description, serde_json::to_string(def)?, created_by, now],
    )?;
    sync_labels(conn, &id, def, created_by, now)?;
    Ok(id)
}

/// Change the definition of a schema: the version goes up, new labels get their rows. Labels that
/// were removed keep their rows and tags, so what earlier runs said stays readable.
pub fn update(conn: &Connection, id: &str, def: &Definition, now: i64) -> Result<i64> {
    def.validate()?;
    let old = get(conn, id)?;
    conn.execute(
        "UPDATE schemas SET name = ?2, description = ?3, definition = ?4, version = version + 1, updated_at = ?5 \
          WHERE id = ?1",
        params![id, def.name, def.description, serde_json::to_string(def)?, now],
    )?;
    sync_labels(conn, id, def, &old.created_by, now)?;
    Ok(old.version + 1)
}

fn schema_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<(String, i64, String, String)> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
}

fn to_schema(row: (String, i64, String, String)) -> Result<Schema> {
    Ok(Schema {
        id: row.0,
        version: row.1,
        created_by: row.2,
        definition: serde_json::from_str(&row.3)?,
    })
}

/// One schema.
pub fn get(conn: &Connection, id: &str) -> Result<Schema> {
    let row = conn
        .query_row(
            "SELECT id, version, created_by, definition FROM schemas WHERE id = ?1",
            [id],
            schema_row,
        )
        .optional()?
        .ok_or_else(|| Error::NotFound(id.into()))?;
    to_schema(row)
}

/// All schemas, by name.
pub fn list(conn: &Connection) -> Result<Vec<Schema>> {
    let mut st = conn.prepare(
        "SELECT id, version, created_by, definition FROM schemas ORDER BY name COLLATE NOCASE, id",
    )?;
    let rows: Vec<(String, i64, String, String)> = st
        .query_map([], schema_row)?
        .collect::<std::result::Result<_, _>>()?;
    rows.into_iter().map(to_schema).collect()
}

/// Label key → tag id of a schema.
pub fn tag_ids(conn: &Connection, schema_id: &str) -> Result<BTreeMap<String, String>> {
    let mut st = conn.prepare(
        "SELECT l.label, t.id FROM schema_labels l JOIN tags t ON t.label_id = l.id WHERE l.schema_id = ?1",
    )?;
    let rows = st.query_map([schema_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

fn simple(name: &str, description: &str, labels: &[(&str, &str, &str)]) -> Definition {
    Definition {
        name: name.to_string(),
        description: description.to_string(),
        applies_to: records_only(),
        filter: Filter {
            speaker: vec!["user".to_string()],
            min_tokens: 5,
        },
        multi: false,
        labels: labels
            .iter()
            .map(|(key, label, description)| Label {
                key: (*key).to_string(),
                label: (*label).to_string(),
                description: (*description).to_string(),
                rule: None,
            })
            .collect(),
        allow_none: true,
    }
}

/// The four schemas CORTEX offers from the start (§17.5 `propose_schemas`, the part without a
/// model): Art, Mood, Phase, Origin.
#[must_use]
pub fn builtin() -> Vec<Definition> {
    let mut art = simple(
        "Art",
        "What kind of thought an entry is.",
        &[
            ("idea", "Idea", "A new idea or possibility."),
            ("decision", "Decision", "A choice that was made."),
            ("mistake", "Mistake", "Something went wrong."),
            ("question", "Question", "An open question."),
        ],
    );
    art.labels[2].rule = Some(Rule {
        regex: Some(r"(?i)\b(fehler|bug|error|kaputt|broken)\b".to_string()),
        keywords: Vec::new(),
    });
    vec![
        art,
        simple(
            "Mood",
            "How the person felt when writing the entry.",
            &[
                ("energized", "Energized", "Full of drive, excited."),
                ("calm", "Calm", "Relaxed, composed."),
                ("frustrated", "Frustrated", "Annoyed, stuck."),
                ("anxious", "Anxious", "Worried, under pressure."),
                ("proud", "Proud", "Pleased with something achieved."),
                ("neutral", "Neutral", "No clear feeling."),
            ],
        ),
        simple(
            "Phase",
            "Which phase of a project the entry belongs to.",
            &[
                (
                    "explore",
                    "Explore",
                    "Looking around, collecting possibilities.",
                ),
                ("plan", "Plan", "Deciding what to build and how."),
                ("build", "Build", "Making the thing."),
                ("polish", "Polish", "Refining what exists."),
                ("ship", "Ship", "Releasing, publishing, delivering."),
                ("maintain", "Maintain", "Keeping it running, fixing."),
            ],
        ),
        simple(
            "Origin",
            "Whose idea the entry is.",
            &[
                ("mine", "Mine", "The person's own idea."),
                ("ais", "AI's", "An idea the AI brought up."),
                (
                    "together",
                    "Together",
                    "Developed together in the conversation.",
                ),
                (
                    "someone_elses",
                    "Someone else's",
                    "An idea of another person.",
                ),
            ],
        ),
    ]
}

/// What a run covers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Scope {
    /// Only entries of this folder (conversations filed there, merges followed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Only entries of this space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<String>,
    /// Only entries from this moment on (UTC ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<i64>,
    /// Only entries before this moment (UTC ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<i64>,
}

/// The entries of a scope that a schema looks at, as a `FROM … WHERE` over `records r` with the
/// parameters `?1` space, `?2` from, `?3` to, `?4` minimum tokens, `?5` speakers (`,user,…,` or
/// empty), `?6` folder rows as a JSON list (or NULL).
pub(crate) const IN_SCOPE: &str =
    "FROM records r WHERE r.is_current = 1 AND r.hidden = 0 AND r.ai_excluded = 0 \
    AND (?1 IS NULL OR r.space_id = ?1) AND (?2 IS NULL OR r.created_at >= ?2) \
    AND (?3 IS NULL OR r.created_at < ?3) AND r.token_count >= ?4 \
    AND (?5 = '' OR instr(?5, ',' || r.speaker || ',') > 0) \
    AND (?6 IS NULL OR EXISTS (SELECT 1 FROM folder_membership m WHERE m.is_primary = 1 \
          AND m.folder_id IN (SELECT value FROM json_each(?6)) \
          AND ((m.object_type = 'conversation' AND m.object_id = r.conversation_id) \
            OR (m.object_type = 'record' AND m.object_id = r.id))))";

/// The parameters of [`IN_SCOPE`] for a definition and a scope.
pub(crate) struct ScopeArgs {
    pub(crate) space: Option<String>,
    pub(crate) from: Option<i64>,
    pub(crate) to: Option<i64>,
    pub(crate) min_tokens: i64,
    pub(crate) speakers: String,
    pub(crate) folders: Option<String>,
}

impl ScopeArgs {
    pub(crate) fn new(conn: &Connection, def: &Definition, scope: &Scope) -> Result<Self> {
        let folders = scope
            .folder
            .as_ref()
            .map(|f| crate::folders::family(conn, f))
            .transpose()?
            .map(|ids| serde_json::to_string(&ids))
            .transpose()?;
        let speakers = if def.filter.speaker.is_empty() {
            String::new()
        } else {
            format!(",{},", def.filter.speaker.join(","))
        };
        Ok(Self {
            space: scope.space.clone(),
            from: scope.from,
            to: scope.to,
            min_tokens: i64::from(def.filter.min_tokens),
            speakers,
            folders,
        })
    }
}

/// The person sets the labels of an entry by hand (gold labels; an empty list is "none"). No run
/// changes them afterwards.
pub fn set_label(
    conn: &Connection,
    schema_id: &str,
    object_type: &str,
    object_id: &str,
    labels: &[&str],
    now: i64,
) -> Result<()> {
    let tags = tag_ids(conn, schema_id)?;
    for l in labels {
        if !tags.contains_key(*l) {
            return Err(Error::Invalid(format!("{l} is not a label of this schema")));
        }
    }
    for tag in tags.values() {
        conn.execute(
            "DELETE FROM taggings WHERE tag_id = ?1 AND object_type = ?2 AND object_id = ?3",
            params![tag, object_type, object_id],
        )?;
    }
    for l in labels {
        conn.execute(
            "INSERT INTO taggings(tag_id, object_type, object_id, confidence, created_by, created_at) \
             VALUES (?1, ?2, ?3, 1.0, 'user', ?4)",
            params![tags[*l], object_type, object_id, now],
        )?;
    }
    let field = format!("schema:{schema_id}");
    conn.execute(
        "DELETE FROM human_overrides WHERE object_type = ?1 AND object_id = ?2 AND field = ?3",
        params![object_type, object_id, field],
    )?;
    conn.execute(
        "INSERT INTO human_overrides(object_type, object_id, field, value, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![object_type, object_id, field, labels.join(","), now],
    )?;
    Ok(())
}

/// The current labels of an entry in a schema (keys, sorted).
pub fn labels_of(
    conn: &Connection,
    schema_id: &str,
    object_type: &str,
    object_id: &str,
) -> Result<Vec<String>> {
    let mut st = conn.prepare_cached(
        "SELECT l.label FROM taggings g JOIN tags t ON t.id = g.tag_id JOIN schema_labels l ON l.id = t.label_id \
          WHERE l.schema_id = ?1 AND g.object_type = ?2 AND g.object_id = ?3 ORDER BY l.label",
    )?;
    let rows = st.query_map(params![schema_id, object_type, object_id], |r| r.get(0))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// What the reconciliation of one object changed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Change {
    pub(crate) new: u64,
    pub(crate) kept: u64,
    pub(crate) retired: u64,
}

/// Store what a run said about one record and bring `taggings` in step (05 §1.4 for tags).
#[allow(clippy::too_many_arguments, reason = "the columns of a run item")]
pub(crate) fn apply(
    conn: &Connection,
    schema_id: &str,
    tags: &BTreeMap<String, String>,
    record_id: &str,
    labels: &[String],
    confidence: f64,
    decided_by: &str,
    run_id: &str,
    now: i64,
) -> Result<Change> {
    let labels: Vec<&String> = labels.iter().filter(|l| l.as_str() != NONE).collect();
    let confidence = confidence.clamp(0.0, 1.0);
    conn.execute(
        "INSERT OR REPLACE INTO schema_run_items(run_id, schema_id, object_type, object_id, labels, confidence, \
            decided_by, created_at) VALUES (?1, ?2, 'record', ?3, ?4, ?5, ?6, ?7)",
        params![run_id, schema_id, record_id, serde_json::to_string(&labels)?, confidence, decided_by, now],
    )?;
    let mut change = Change::default();
    let by_person: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM human_overrides WHERE object_type = 'record' AND object_id = ?1 AND field = ?2)",
        params![record_id, format!("schema:{schema_id}")],
        |r| r.get(0),
    )?;
    if by_person {
        return Ok(change);
    }
    for (key, tag) in tags {
        let wanted = labels.contains(&key);
        let existing: Option<String> = conn
            .query_row(
                "SELECT created_by FROM taggings WHERE tag_id = ?1 AND object_type = 'record' AND object_id = ?2",
                params![tag, record_id],
                |r| r.get(0),
            )
            .optional()?;
        let evidence = format!("{tag}:{record_id}");
        match (wanted, existing) {
            (true, Some(_)) => {
                conn.execute(
                    "UPDATE taggings SET confidence = max(coalesce(confidence, 0), ?3) \
                      WHERE tag_id = ?1 AND object_type = 'record' AND object_id = ?2",
                    params![tag, record_id, confidence],
                )?;
                change.kept += 1;
            }
            (true, None) => {
                conn.execute(
                    "INSERT INTO taggings(tag_id, object_type, object_id, run_id, confidence, created_by, created_at) \
                     VALUES (?1, 'record', ?2, ?3, ?4, ?5, ?6)",
                    params![tag, record_id, run_id, confidence, decided_by, now],
                )?;
                conn.execute(
                    "INSERT INTO provenance(object_type, object_id, record_id, created_at) \
                     SELECT 'tagging', ?1, ?2, ?3 WHERE NOT EXISTS (SELECT 1 FROM provenance \
                        WHERE object_type = 'tagging' AND object_id = ?1 AND record_id = ?2)",
                    params![evidence, record_id, now],
                )?;
                change.new += 1;
            }
            (false, Some(by)) if by != "user" => {
                conn.execute(
                    "DELETE FROM taggings WHERE tag_id = ?1 AND object_type = 'record' AND object_id = ?2",
                    params![tag, record_id],
                )?;
                conn.execute(
                    "DELETE FROM provenance WHERE object_type = 'tagging' AND object_id = ?1",
                    [&evidence],
                )?;
                change.retired += 1;
            }
            _ => {}
        }
    }
    Ok(change)
}

/// How far a schema has got in a scope (§17.5).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Coverage {
    /// Entries in the scope.
    pub objects: u64,
    /// With at least one label and confidence ≥ 0.5.
    pub tagged: u64,
    /// Judged, no label fits.
    pub none: u64,
    /// With a label, but confidence below 0.5.
    pub low: u64,
    /// `tagged / objects`.
    pub coverage: f64,
}

impl Coverage {
    /// From the counts.
    #[must_use]
    pub fn of(objects: u64, tagged: u64, none: u64, low: u64) -> Self {
        #[allow(clippy::cast_precision_loss, reason = "entry counts")]
        let coverage = if objects == 0 {
            0.0
        } else {
            tagged as f64 / objects as f64
        };
        Self {
            objects,
            tagged,
            none,
            low,
            coverage,
        }
    }

    /// The line of the view: `82 % tagged · 1,204 none · 96 low confidence`.
    #[must_use]
    pub fn line(&self) -> String {
        format!(
            "{:.0} % tagged \u{b7} {} none \u{b7} {} low confidence",
            self.coverage * 100.0,
            thousands(self.none),
            thousands(self.low)
        )
    }
}

fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Coverage of a schema in a scope, from the newest run item of every entry.
pub fn coverage(conn: &Connection, schema_id: &str, scope: &Scope) -> Result<Coverage> {
    let schema = get(conn, schema_id)?;
    let a = ScopeArgs::new(conn, &schema.definition, scope)?;
    let mut st = conn.prepare(&format!(
        "SELECT (SELECT i.labels || '|' || coalesce(i.confidence, 0) FROM schema_run_items i \
                  WHERE i.schema_id = ?7 AND i.object_type = 'record' AND i.object_id = r.id \
                  ORDER BY i.created_at DESC, i.run_id DESC LIMIT 1) {IN_SCOPE}"
    ))?;
    let mut rows = st.query(params![
        a.space,
        a.from,
        a.to,
        a.min_tokens,
        a.speakers,
        a.folders,
        schema_id
    ])?;
    let (mut objects, mut tagged, mut none, mut low) = (0u64, 0u64, 0u64, 0u64);
    while let Some(row) = rows.next()? {
        objects += 1;
        let item: Option<String> = row.get(0)?;
        let Some((labels, confidence)) = item.as_deref().and_then(|s| s.rsplit_once('|')) else {
            continue;
        };
        if labels == "[]" {
            none += 1;
        } else if confidence.parse::<f64>().unwrap_or(0.0) >= CONFIDENT {
            tagged += 1;
        } else {
            low += 1;
        }
    }
    Ok(Coverage::of(objects, tagged, none, low))
}

/// One entry two runs disagree about.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Disagreement {
    /// The entry.
    pub object_id: String,
    /// What the first run said.
    pub a: String,
    /// What the second run said.
    pub b: String,
    /// Sum of both confidences.
    pub confidence_sum: f64,
}

/// Two runs side by side (§17.5 `compare_runs`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Comparison {
    /// Entries both runs judged.
    pub objects: u64,
    /// Of those, with the same labels.
    pub agree: u64,
    /// Observed agreement.
    pub p_o: f64,
    /// Agreement expected by chance, from the label frequencies of each run.
    pub p_e: f64,
    /// Cohen's κ.
    pub kappa: f64,
    /// Label of run a × label of run b × count, largest first.
    pub confusion: Vec<(String, String, u64)>,
    /// The 20 disagreements both runs were surest about.
    pub disagreements: Vec<Disagreement>,
}

impl Comparison {
    /// The line of the report: `Runs agree on 91 % (κ = 0.84). Most disagreements: idea ↔ plan (37).`
    #[must_use]
    pub fn line(&self) -> String {
        let mut s = format!(
            "Runs agree on {:.0} % (\u{3ba} = {:.2}).",
            self.p_o * 100.0,
            self.kappa
        );
        // the same pair in both directions is one kind of disagreement
        let mut pairs: BTreeMap<(String, String), u64> = BTreeMap::new();
        for (a, b, n) in self.confusion.iter().filter(|(a, b, _)| a != b) {
            let key = if a <= b {
                (a.clone(), b.clone())
            } else {
                (b.clone(), a.clone())
            };
            *pairs.entry(key).or_default() += n;
        }
        if let Some(((a, b), n)) = pairs.iter().max_by(|x, y| x.1.cmp(y.1).then(y.0.cmp(x.0))) {
            // writing to a String cannot fail
            let _ = write!(s, " Most disagreements: {a} \u{2194} {b} ({n}).");
        }
        s
    }
}

/// Compare what two runs said: `object → (labels, confidence)` each. Only entries both judged count.
#[must_use]
pub fn compare(
    a: &BTreeMap<String, (String, f64)>,
    b: &BTreeMap<String, (String, f64)>,
) -> Comparison {
    let mut confusion: BTreeMap<(String, String), u64> = BTreeMap::new();
    let (mut count_a, mut count_b): (BTreeMap<&str, u64>, BTreeMap<&str, u64>) =
        (BTreeMap::new(), BTreeMap::new());
    let mut disagreements = Vec::new();
    let (mut objects, mut agree) = (0u64, 0u64);
    for (id, (la, ca)) in a {
        let Some((lb, cb)) = b.get(id) else { continue };
        objects += 1;
        *confusion.entry((la.clone(), lb.clone())).or_default() += 1;
        *count_a.entry(la.as_str()).or_default() += 1;
        *count_b.entry(lb.as_str()).or_default() += 1;
        if la == lb {
            agree += 1;
        } else {
            disagreements.push(Disagreement {
                object_id: id.clone(),
                a: la.clone(),
                b: lb.clone(),
                confidence_sum: ca + cb,
            });
        }
    }
    #[allow(clippy::cast_precision_loss, reason = "entry counts")]
    let n = objects.max(1) as f64;
    #[allow(clippy::cast_precision_loss, reason = "entry counts")]
    let p_o = agree as f64 / n;
    #[allow(clippy::cast_precision_loss, reason = "entry counts")]
    let p_e: f64 = count_a
        .iter()
        .map(|(l, x)| (*x as f64 / n) * (count_b.get(l).copied().unwrap_or(0) as f64 / n))
        .sum();
    let kappa = if (1.0 - p_e).abs() < 1e-12 {
        1.0
    } else {
        (p_o - p_e) / (1.0 - p_e)
    };
    disagreements.sort_by(|x, y| {
        y.confidence_sum
            .total_cmp(&x.confidence_sum)
            .then(x.object_id.cmp(&y.object_id))
    });
    disagreements.truncate(20);
    let mut confusion: Vec<(String, String, u64)> =
        confusion.into_iter().map(|((x, y), n)| (x, y, n)).collect();
    confusion.sort_by(|x, y| y.2.cmp(&x.2).then(x.0.cmp(&y.0)).then(x.1.cmp(&y.1)));
    Comparison {
        objects,
        agree,
        p_o,
        p_e,
        kappa,
        confusion,
        disagreements,
    }
}

fn run_items(conn: &Connection, runs: &[&str]) -> Result<BTreeMap<String, (String, f64)>> {
    let mut out = BTreeMap::new();
    let mut st = conn.prepare(
        "SELECT object_id, labels, coalesce(confidence, 0) FROM schema_run_items WHERE run_id = ?1 ORDER BY object_id",
    )?;
    for run in runs {
        let mut rows = st.query([run])?;
        while let Some(row) = rows.next()? {
            let labels: String = row.get(1)?;
            let mut keys: Vec<String> = serde_json::from_str(&labels).unwrap_or_default();
            keys.sort();
            let label = if keys.is_empty() {
                NONE.to_string()
            } else {
                keys.join("+")
            };
            out.insert(row.get(0)?, (label, row.get(2)?));
        }
    }
    Ok(out)
}

/// Compare two runs of a schema over the entries both judged. A run that was paused and continued
/// has several rows in `derivation_runs`: pass all of them.
pub fn compare_runs(conn: &Connection, a: &[&str], b: &[&str]) -> Result<Comparison> {
    Ok(compare(&run_items(conn, a)?, &run_items(conn, b)?))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]
    use super::*;
    use crate::llm::validate::{check_schema, unsupported_keywords};

    #[test]
    fn the_prompt_is_the_spec_text_with_the_switch_resolved() {
        let spec = std::fs::read_to_string(format!(
            "{}/../../spec/05_gedaechtnis_recall.md",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        assert!(
            spec.contains(SYSTEM_TEMPLATE.trim_end()),
            "the tagging prompt differs from 05 §17.5"
        );
        assert!(SYSTEM_TEMPLATE.contains(MULTI_SWITCH));
        let one = system_prompt(false);
        let many = system_prompt(true);
        assert!(one.contains("fits best (exactly one label),") && !one.contains("multi ?"));
        assert!(many.contains("fits best (one or more labels),") && !many.contains("multi ?"));
        assert!(one.starts_with("{{PREAMBLE}}"));
    }

    #[test]
    fn the_definition_of_the_spec_parses_and_its_rule_decides() {
        let spec = r#"{
          "name": "Art",
          "description": "What kind of thought an entry is.",
          "applies_to": ["record"],
          "filter": { "speaker": ["user"], "min_tokens": 5 },
          "multi": false,
          "labels": [
            { "key": "idea", "label": "Idea", "description": "A new idea or possibility.", "rule": null },
            { "key": "decision", "label": "Decision", "description": "A choice that was made.", "rule": null },
            { "key": "mistake", "label": "Mistake", "description": "Something went wrong.", "rule": { "regex": "(?i)\\b(fehler|bug|error|kaputt|broken)\\b" } },
            { "key": "question", "label": "Question", "description": "An open question.", "rule": null }
          ],
          "allow_none": true
        }"#;
        let def: Definition = serde_json::from_str(spec).unwrap();
        def.validate().unwrap();
        assert_eq!(def, builtin()[0]);
        assert!(def.has_rules() && !def.all_rules());
        let rules = Rules::compile(&def).unwrap();
        assert_eq!(
            rules.decide("Der Build ist KAPUTT, schon wieder"),
            ["mistake"]
        );
        assert_eq!(
            rules.decide("was wäre wenn wir das anders machen"),
            Vec::<String>::new()
        );
        // the answer schema of this definition, and the step's own checks
        let s = def.answer_schema();
        assert_eq!(unsupported_keywords(&s), Vec::<String>::new());
        let ok = json!({"tags": [{"r": "r1", "labels": ["idea"], "confidence": 0.8},
                                 {"r": "r2", "labels": ["none"], "confidence": 0.6}]});
        assert!(check_schema(&s, &ok).is_empty() && def.answer_checks(&ok).is_empty());
        let bad = json!({"tags": [{"r": "r1", "labels": ["plan"], "confidence": 0.8}]});
        assert_eq!(check_schema(&s, &bad).len(), 1);
        let two = json!({"tags": [{"r": "r1", "labels": ["idea", "decision"], "confidence": 0.8}]});
        assert_eq!(def.answer_checks(&two).len(), 1);
        assert!(
            def.context().starts_with("<schema>{") && def.context().contains("\"key\":\"idea\"")
        );
        // four schemas are offered, all valid
        let all = builtin();
        assert_eq!(
            all.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(),
            ["Art", "Mood", "Phase", "Origin"]
        );
        assert!(all.iter().all(|d| d.validate().is_ok()));
        assert_eq!(
            (
                all[1].labels.len(),
                all[2].labels.len(),
                all[3].labels.len()
            ),
            (6, 6, 4)
        );
    }

    #[test]
    fn definitions_that_cannot_work_are_refused() {
        let mut d = builtin().remove(0);
        d.labels[0].key = "none".into();
        assert!(d.validate().is_err());
        let mut d = builtin().remove(0);
        d.labels[1].key = "idea".into();
        assert!(d.validate().is_err());
        let mut d = builtin().remove(0);
        d.labels[0].rule = Some(Rule {
            regex: Some("(".into()),
            keywords: vec![],
        });
        assert!(d.validate().is_err());
        let mut d = builtin().remove(0);
        d.labels.clear();
        assert!(d.validate().is_err());
        let mut d = builtin().remove(0);
        d.applies_to = vec!["note".into()];
        assert!(d.validate().is_err());
        // keywords are rules too, and a multi schema collects every hit
        let mut d = builtin().remove(0);
        d.multi = true;
        d.labels[3].rule = Some(Rule {
            regex: None,
            keywords: vec!["Warum".into(), " ".into()],
        });
        let rules = Rules::compile(&d).unwrap();
        assert_eq!(
            rules.decide("warum ist das kaputt"),
            ["mistake", "question"]
        );
    }

    #[test]
    fn test_50_coverage_by_the_formula() {
        // 1,000 objects, 820 with a label at 0.5 or more
        let c = Coverage::of(1_000, 820, 120, 60);
        assert!((c.coverage - 0.82).abs() < 1e-12);
        assert_eq!(
            c.line(),
            "82 % tagged \u{b7} 120 none \u{b7} 60 low confidence"
        );
        assert_eq!(
            Coverage::of(5_000, 4_100, 1_204, 96).line(),
            "82 % tagged \u{b7} 1,204 none \u{b7} 96 low confidence"
        );
        assert!(Coverage::of(0, 0, 0, 0).coverage.abs() < f64::EPSILON);
        assert_eq!(thousands(1_234_567), "1,234,567");
    }

    #[test]
    fn test_49_kappa_of_two_runs_with_known_agreement() {
        // 100 entries: both idea 45, a idea / b plan 5, a plan / b idea 10, both plan 40
        let mut a = BTreeMap::new();
        let mut b = BTreeMap::new();
        for i in 0..100u32 {
            let (la, lb) = match i {
                0..=44 => ("idea", "idea"),
                45..=49 => ("idea", "plan"),
                50..=59 => ("plan", "idea"),
                _ => ("plan", "plan"),
            };
            let conf = 0.5 + f64::from(i % 10) / 20.0;
            a.insert(format!("rec_{i:03}"), (la.to_string(), conf));
            b.insert(format!("rec_{i:03}"), (lb.to_string(), 0.9));
        }
        // entries only one run judged do not count
        a.insert("rec_only_a".into(), ("idea".into(), 1.0));
        b.insert("rec_only_b".into(), ("plan".into(), 1.0));
        let c = compare(&a, &b);
        assert_eq!((c.objects, c.agree), (100, 85));
        assert!((c.p_o - 0.85).abs() < 1e-12 && (c.p_e - 0.5).abs() < 1e-12);
        assert_eq!(format!("{:.3}", c.kappa), "0.700");
        assert_eq!(c.confusion[0], ("idea".to_string(), "idea".to_string(), 45));
        assert_eq!(c.confusion.len(), 4);
        assert_eq!(c.disagreements.len(), 15);
        assert!(c.disagreements[0].confidence_sum >= c.disagreements[14].confidence_sum);
        assert_eq!(
            c.line(),
            "Runs agree on 85 % (\u{3ba} = 0.70). Most disagreements: idea \u{2194} plan (15)."
        );
        // full agreement
        let same = compare(&a, &a);
        assert!((same.kappa - 1.0).abs() < 1e-12 && same.disagreements.is_empty());
    }
}
