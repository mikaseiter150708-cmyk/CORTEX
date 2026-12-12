//! The taxonomy of fields and the job `classify_fields` (spec 19 §1).
//!
//! A record gets one to three fields with weights that add up to 1. The ways, in order:
//!
//! 1. **Keywords.** Every field has keywords (V0036; a phrase is written with `_`). A record's words,
//!    word pairs and word triples are looked up; a matched keyword scores its inverse field frequency
//!    (a word many fields share says little), like the keyword prior of `classify::space`. The fields
//!    within 35 % of the best score are kept (at most three), their weights are their shares, and the
//!    record's confidence is `share · (1 − 0.5^hits)` of the best field, as in the keyword prior.
//! 2. **Model** (when the owner's mode allows one and a provider is handed in): what the keywords leave
//!    unsure (confidence below [`SURE`]) goes through `llm::call` in batches; the answer names fields of
//!    the taxonomy only. A record the model does not answer keeps the way of step 3–5.
//! 3. **Weak keywords:** a keyword guess below [`SURE`] still counts when nothing better exists.
//! 4. **Centroids:** with an active embedding set, every field with at least [`MIN_MEMBERS`] sure
//!    records gets a centroid; a record without keyword evidence takes the nearest one by the kNN of
//!    `classify::space` (softmax over the cosines, temperature 0.05) from confidence [`KNN_MIN`].
//! 5. **Conversation:** a record without any evidence ("ok", "go on") takes the field most of its
//!    conversation's records have.
//!
//! What a person set (a `human_overrides` row with `field = 'fields'`) is never touched; [`set_fields`]
//! is that edit. A record the run could not place stays without a field and is not counted in Range.
use super::{AGENT, OVERRIDE_FIELD, PRIORITY, STEP};
use crate::classify::space::{record_vector, softmax, TEMPERATURE};
use crate::classify::ModelPass;
use crate::clock::Clock;
use crate::db::Db;
use crate::derive::{self, RunSpec, RunStatus, RunTotals};
use crate::embed::{active_set, cosine, normalize};
use crate::error::Error;
use crate::ingest::chunk::Tokens;
use crate::jobs;
use crate::llm::call::{CallSpec, Mixing};
use crate::llm::mode::MemorySettings;
use crate::llm::payload::SourceRecord;
use crate::llm::{AiAccess, Llm, Mode, Outcome, Refusal};
use crate::Result;
use rusqlite::{params, Connection, OptionalExtension as _};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// From this confidence a keyword guess is sure: it is stored in the first pass and its record counts
/// for its field's centroid.
pub const SURE: f64 = 0.6;
/// A field keeps a place next to the best one from this share of the best score on.
pub const KEEP_OF_BEST: f64 = 0.35;
/// At most this many fields per record (19 §1).
pub const MAX_FIELDS: usize = 3;
/// A field has a centroid from this many sure records on.
pub const MIN_MEMBERS: usize = 20;
/// The kNN assigns a field from this confidence on.
pub const KNN_MIN: f64 = 0.6;
/// Records read per transaction.
pub const BATCH: usize = 2_000;
/// Records per model call.
pub const MODEL_BATCH: usize = 20;
/// Prompt and schema version of the model pass.
pub const PROMPT_VERSION: &str = "fields.v1";
/// Settings key of the last record number the job has looked at.
pub const CURSOR_KEY: &str = "range.fields_cursor";

/// The system prompt of the model pass.
pub const SYSTEM: &str = "{{PREAMBLE}}

Task: assign each record to the fields of knowledge it belongs to. A field is a broad domain (Software,
Finance, Medicine, Writing ...), not a project or a folder. Use only field names from the list in
<context>. Give one to three fields per record with weights between 0 and 1 that add up to 1; the
strongest field first. A record that belongs to no field of the list gets an empty list.";

const SCHEMA_JSON: &str = r#"{
  "type": "object",
  "required": ["items"],
  "additionalProperties": false,
  "properties": {
    "items": {
      "type": "array",
      "items": {
        "type": "object",
        "required": ["r", "fields"],
        "additionalProperties": false,
        "properties": {
          "r": { "type": "string" },
          "fields": {
            "type": "array",
            "maxItems": 3,
            "items": {
              "type": "object",
              "required": ["field", "weight"],
              "additionalProperties": false,
              "properties": {
                "field": { "type": "string" },
                "weight": { "type": "number", "minimum": 0, "maximum": 1 }
              }
            }
          }
        }
      }
    }
  }
}"#;

/// A field of the taxonomy.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FieldDef {
    /// `fields.id`.
    pub id: i64,
    /// Name.
    pub name: String,
    /// Parent field.
    pub parent_id: Option<i64>,
    /// Added by the person.
    pub custom: bool,
    /// Keywords and phrases (`subject_line`), lower case.
    pub keywords: Vec<String>,
}

/// Every field, by id.
pub fn load_fields(conn: &Connection) -> Result<Vec<FieldDef>> {
    let mut st =
        conn.prepare("SELECT id, name, parent_id, custom, keywords FROM fields ORDER BY id")?;
    let rows = st.query_map([], |r| {
        let name: String = r.get(1)?;
        let kw: Option<String> = r.get(4)?;
        let words = kw.unwrap_or_else(|| name.to_lowercase().replace(' ', "_"));
        Ok(FieldDef {
            id: r.get(0)?,
            parent_id: r.get(2)?,
            custom: r.get(3)?,
            keywords: words.split_whitespace().map(str::to_lowercase).collect(),
            name,
        })
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// What the classification says about one record.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FieldGuess {
    /// Fields with weights (sum 1), strongest first.
    pub fields: Vec<(i64, f64)>,
    /// Confidence of the strongest field, 0 … 1.
    pub conf: f64,
    /// `keywords`, `centroid`, `conversation` or `model`.
    pub by: &'static str,
}

/// Words, word pairs and word triples of a text (`subject_line`), lower case, each once.
fn terms(text: &str) -> BTreeSet<String> {
    let words: Vec<String> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    let mut out = BTreeSet::new();
    for (i, w) in words.iter().enumerate() {
        if w.chars().count() >= 2 {
            out.insert(w.clone());
        }
        if let Some(n) = words.get(i + 1) {
            out.insert(format!("{w}_{n}"));
            if let Some(m) = words.get(i + 2) {
                out.insert(format!("{w}_{n}_{m}"));
            }
        }
    }
    out
}

/// The keywords of every field with the weight of each keyword (its inverse field frequency).
#[derive(Debug, Clone)]
pub struct KeywordIndex {
    /// keyword → fields that list it
    by_word: HashMap<String, Vec<i64>>,
    /// keyword → `ln(1 + N / df)`
    idf: HashMap<String, f64>,
}

impl KeywordIndex {
    /// Build the index of a taxonomy.
    #[must_use]
    pub fn new(fields: &[FieldDef]) -> Self {
        let mut by_word: HashMap<String, Vec<i64>> = HashMap::new();
        for f in fields {
            let mut seen = BTreeSet::new();
            for k in &f.keywords {
                if seen.insert(k.clone()) {
                    by_word.entry(k.clone()).or_default().push(f.id);
                }
            }
        }
        #[allow(clippy::cast_precision_loss, reason = "a few dozen fields")]
        let n = fields.len().max(1) as f64;
        let idf = by_word
            .iter()
            .map(|(w, fs)| {
                #[allow(clippy::cast_precision_loss, reason = "a few dozen fields")]
                let df = fs.len() as f64;
                (w.clone(), (1.0 + n / df).ln())
            })
            .collect();
        Self { by_word, idf }
    }

    /// Score and number of different matched keywords of every field that matched, best first (ties:
    /// lower id first).
    #[must_use]
    pub fn scores(&self, text: &str) -> Vec<(i64, f64, u32)> {
        let mut acc: BTreeMap<i64, (f64, u32)> = BTreeMap::new();
        for t in terms(text) {
            let Some(fs) = self.by_word.get(&t) else {
                continue;
            };
            let w = self.idf.get(&t).copied().unwrap_or(0.0);
            for f in fs {
                let e = acc.entry(*f).or_insert((0.0, 0));
                e.0 += w;
                e.1 += 1;
            }
        }
        let mut out: Vec<(i64, f64, u32)> = acc.into_iter().map(|(f, (s, h))| (f, s, h)).collect();
        out.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        out
    }

    /// The fields of a text by its keywords; `None` without any keyword.
    #[must_use]
    pub fn guess(&self, text: &str) -> Option<FieldGuess> {
        let scores = self.scores(text);
        let (_, best, hits) = *scores.first()?;
        let total: f64 = scores.iter().map(|s| s.1).sum();
        let kept: Vec<(i64, f64)> = scores
            .iter()
            .filter(|s| s.1 >= best * KEEP_OF_BEST)
            .take(MAX_FIELDS)
            .map(|s| (s.0, s.1))
            .collect();
        let sum: f64 = kept.iter().map(|k| k.1).sum();
        let fields = kept.into_iter().map(|(f, s)| (f, s / sum)).collect();
        let conf = (best / total) * (1.0 - 0.5f64.powi(i32::try_from(hits).unwrap_or(i32::MAX)));
        Some(FieldGuess {
            fields,
            conf,
            by: "keywords",
        })
    }
}

/// Running means of the sure records' vectors per field (the centroids of way 4).
#[derive(Debug, Default)]
struct Centroids {
    by_field: BTreeMap<i64, (usize, Vec<f64>)>,
}

impl Centroids {
    fn add(&mut self, field: i64, v: &[f32]) {
        let e = self
            .by_field
            .entry(field)
            .or_insert_with(|| (0, vec![0.0; v.len()]));
        if e.1.len() != v.len() {
            return;
        }
        e.0 += 1;
        #[allow(clippy::cast_precision_loss, reason = "a record count")]
        let n = e.0 as f64;
        for (m, x) in e.1.iter_mut().zip(v) {
            *m += (f64::from(*x) - *m) / n;
        }
    }

    fn knn(&self, v: &[f32]) -> Option<FieldGuess> {
        let mut sims: Vec<(i64, f64)> = Vec::new();
        for (f, (n, mean)) in &self.by_field {
            if *n < MIN_MEMBERS || mean.len() != v.len() {
                continue;
            }
            #[allow(
                clippy::cast_possible_truncation,
                reason = "a mean of unit vectors fits f32"
            )]
            let mut c: Vec<f32> = mean.iter().map(|m| *m as f32).collect();
            if !normalize(&mut c) {
                continue;
            }
            sims.push((*f, f64::from(cosine(v, &c))));
        }
        if sims.len() < 2 {
            return None;
        }
        let (best, probs) = softmax(&sims.iter().map(|s| s.1).collect::<Vec<_>>(), TEMPERATURE)?;
        (probs[best] >= KNN_MIN).then(|| FieldGuess {
            fields: vec![(sims[best].0, 1.0)],
            conf: probs[best],
            by: "centroid",
        })
    }
}

/// What the job gets from outside.
#[derive(Clone, Copy)]
pub struct Deps<'a> {
    /// Token counter (shortening of records, the call wrapper).
    pub tokens: &'a dyn Tokens,
    /// The model; `None`: the No-AI ways only.
    pub ai: Option<&'a ModelPass<'a>>,
}

impl std::fmt::Debug for Deps<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Deps")
            .field("ai", &self.ai.is_some())
            .finish_non_exhaustive()
    }
}

impl<'a> Deps<'a> {
    /// The No-AI way.
    #[must_use]
    pub fn no_ai(tokens: &'a dyn Tokens) -> Self {
        Self { tokens, ai: None }
    }
}

/// One run of the step.
#[derive(Debug, Clone, Copy)]
pub struct FieldsRun<'a> {
    /// What the run works with.
    pub deps: Deps<'a>,
    /// The job that drives the run.
    pub job_id: Option<&'a str>,
    /// Records per transaction.
    pub batch: usize,
}

/// Counters of one run.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct FieldsStats {
    /// The derivation run; `None` when nothing was looked at.
    pub run_id: Option<String>,
    /// `no_ai`, `local`, `api`.
    pub mode: String,
    /// Records looked at.
    pub seen: u64,
    /// Records that got fields, by way.
    pub by_keywords: u64,
    /// … by the model.
    pub by_model: u64,
    /// … by a centroid.
    pub by_centroid: u64,
    /// … by their conversation.
    pub by_conversation: u64,
    /// Records left without a field.
    pub unplaced: u64,
    /// Records a person set (skipped).
    pub human: u64,
    /// Model calls.
    pub model_calls: u64,
    /// Why the model pass did not run or stopped (`mode_no_ai`, `no_provider`, a refusal).
    pub model_note: Option<String>,
    /// Rows written.
    pub rows: u64,
    /// Tokens and cost of the model pass.
    pub tokens_in: u64,
    /// Tokens received.
    pub tokens_out: u64,
    /// Cost in US dollars.
    pub cost_usd: f64,
    /// The job was paused or cancelled meanwhile.
    pub stopped: bool,
}

/// A record the run looks at.
#[derive(Debug, Clone)]
struct Rec {
    num: i64,
    id: String,
    conversation: Option<String>,
    text: String,
}

const PENDING_SQL: &str = "SELECT r.num, r.id, r.conversation_id, r.text FROM records r \
    WHERE r.num > ?1 AND r.is_current = 1 AND r.hidden = 0 AND r.ai_excluded = 0 \
      AND NOT EXISTS (SELECT 1 FROM record_fields f WHERE f.record_id = r.id) \
    ORDER BY r.num LIMIT ?2";

fn human(conn: &Connection, record: &str) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM human_overrides WHERE object_type = 'record' AND object_id = ?1 AND field = ?2",
            params![record, OVERRIDE_FIELD],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

fn write_rows(
    conn: &Connection,
    record: &str,
    g: &FieldGuess,
    run_id: Option<&str>,
) -> Result<u64> {
    let mut st = conn.prepare_cached(
        "INSERT INTO record_fields(record_id, field_id, weight, run_id) VALUES (?1, ?2, ?3, ?4) \
         ON CONFLICT(record_id, field_id) DO UPDATE SET weight = excluded.weight, run_id = excluded.run_id",
    )?;
    let mut n = 0;
    for (f, w) in &g.fields {
        st.execute(params![record, f, w.clamp(1e-6, 1.0), run_id])?;
        n += 1;
    }
    Ok(n)
}

/// The field most of a conversation's records have (by summed weight; ties: lower id).
fn conversation_field(conn: &Connection, conversation: &str) -> Result<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT f.field_id FROM record_fields f JOIN records r ON r.id = f.record_id \
              WHERE r.conversation_id = ?1 GROUP BY f.field_id ORDER BY sum(f.weight) DESC, f.field_id LIMIT 1",
            [conversation],
            |r| r.get(0),
        )
        .optional()?)
}

fn int(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// The mode of the run and the model it may use.
fn model_of<'a>(
    conn: &Connection,
    deps: &Deps<'a>,
    stats: &mut FieldsStats,
) -> Result<Option<&'a ModelPass<'a>>> {
    let step_mode = MemorySettings::load(conn)?.step_mode(STEP);
    let model = match (step_mode, deps.ai) {
        (Mode::NoAi, _) => {
            stats.model_note = Some("mode_no_ai".into());
            None
        }
        (_, None) => {
            stats.model_note = Some("no_provider".into());
            None
        }
        (Mode::Local, Some(m)) if m.route.provider.is_remote() => {
            stats.model_note = Some(Refusal::ModeLocalOnly.to_string());
            None
        }
        (_, Some(m)) => Some(m),
    };
    stats.mode = match model {
        None => Mode::NoAi,
        Some(m) if m.route.provider.is_remote() => Mode::Api,
        Some(_) => Mode::Local,
    }
    .as_str()
    .to_string();
    Ok(model)
}

/// Ask the model for the fields of some records. Returns record id → guess; a record the model did not
/// answer (or named no field of the list for) is missing.
#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "one call: what it needs and what it reports"
)]
fn ask_model(
    conn: &Connection,
    clock: &dyn Clock,
    run: &FieldsRun<'_>,
    model: &ModelPass<'_>,
    run_id: &str,
    fields: &[FieldDef],
    recs: &[&Rec],
    stats: &mut FieldsStats,
) -> Result<(HashMap<String, FieldGuess>, bool)> {
    let ids: Vec<&str> = recs.iter().map(|r| r.id.as_str()).collect();
    let mut sources = SourceRecord::load(conn, &ids, AiAccess::LocalOnly)?;
    sources.retain(|s| s.visible().is_none());
    for s in &mut sources {
        s.text = crate::classify::prompt::shorten(&s.text, run.deps.tokens);
    }
    if sources.is_empty() {
        return Ok((HashMap::new(), true));
    }
    let names: BTreeMap<String, i64> = fields
        .iter()
        .map(|f| (f.name.to_lowercase(), f.id))
        .collect();
    let context = format!(
        "Fields: {}",
        fields
            .iter()
            .map(|f| f.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );
    let schema: Value = serde_json::from_str(SCHEMA_JSON)?;
    let semantic = |v: &Value| -> Vec<String> {
        let mut errors = Vec::new();
        for it in v
            .get("items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            for f in it
                .get("fields")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let n = f.get("field").and_then(Value::as_str).unwrap_or_default();
                if !names.contains_key(&n.trim().to_lowercase()) {
                    errors.push(format!("\"{n}\" is not a field of the list"));
                }
            }
        }
        errors
    };
    let mut spec = CallSpec::new(
        STEP,
        PROMPT_VERSION,
        PROMPT_VERSION,
        SYSTEM,
        &schema,
        &sources,
    );
    spec.context = Some(&context);
    spec.mixing = Mixing::Filter;
    spec.run_id = Some(run_id);
    spec.job_id = run.job_id;
    spec.semantic = Some(&semantic);
    let llm = Llm {
        conn,
        clock,
        tok: run.deps.tokens,
        sleeper: model.sleeper,
        jitter: model.jitter,
        tz: model.tz.clone(),
    };
    stats.model_calls += 1;
    let result = match llm.call(&spec, &model.route)? {
        Outcome::Refused(why) => {
            stats.model_note = Some(why.to_string());
            return Ok((HashMap::new(), false));
        }
        Outcome::Answered(r) => r,
    };
    stats.tokens_in += result.usage.tokens_in;
    stats.tokens_out += result.usage.tokens_out;
    stats.cost_usd += result.cost;
    let mut out = HashMap::new();
    for part in &result.parts {
        for it in part
            .value
            .get("items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(record) = it.get("record_id").and_then(Value::as_str) else {
                continue;
            };
            let mut fs: Vec<(i64, f64)> = Vec::new();
            for f in it
                .get("fields")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let (Some(n), Some(w)) = (
                    f.get("field").and_then(Value::as_str),
                    f.get("weight").and_then(Value::as_f64),
                ) else {
                    continue;
                };
                if let Some(id) = names.get(&n.trim().to_lowercase()) {
                    if w > 0.0 && !fs.iter().any(|x| x.0 == *id) {
                        fs.push((*id, w));
                    }
                }
            }
            fs.truncate(MAX_FIELDS);
            let sum: f64 = fs.iter().map(|x| x.1).sum();
            if fs.is_empty() || sum <= 0.0 {
                continue;
            }
            let lead_share = fs[0].1 / sum;
            out.insert(
                record.to_string(),
                FieldGuess {
                    fields: fs.into_iter().map(|(f, w)| (f, w / sum)).collect(),
                    conf: lead_share,
                    by: "model",
                },
            );
        }
    }
    Ok((out, true))
}

/// Run the step over every record it has not looked at yet. Safe to stop and to call again.
#[allow(
    clippy::too_many_lines,
    reason = "the two passes of one batch read best in one place"
)]
pub fn classify_pending(db: &Db, clock: &dyn Clock, run: &FieldsRun<'_>) -> Result<FieldsStats> {
    let mut stats = FieldsStats::default();
    let (fields, index, set, model, mut cursor) = {
        let w = db.writer();
        let fields = load_fields(&w)?;
        let index = KeywordIndex::new(&fields);
        let set = active_set(&w)?.map(|s| s.id);
        let model = model_of(&w, &run.deps, &mut stats)?;
        let cursor = crate::db::get_setting(&w, CURSOR_KEY)?
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        (fields, index, set, model, cursor)
    };
    if fields.is_empty() {
        return Err(Error::Invalid("no fields: the taxonomy is empty".into()));
    }
    let mut centroids = Centroids::default();
    let mut run_id: Option<String> = None;
    let mut model_on = model.is_some();
    loop {
        if let Some(job) = run.job_id {
            if jobs::status(&db.writer(), job)? != "running" {
                stats.stopped = true;
                break;
            }
        }
        let mut w = db.writer();
        let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let recs: Vec<Rec> = {
            let mut st = tx.prepare_cached(PENDING_SQL)?;
            let rows = st.query_map(params![cursor, int(run.batch.max(1))], |r| {
                Ok(Rec {
                    num: r.get(0)?,
                    id: r.get(1)?,
                    conversation: r.get(2)?,
                    text: r.get(3)?,
                })
            })?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        let Some(last) = recs.last().map(|r| r.num) else {
            break;
        };
        let now = clock.now_ms();
        let rid = if let Some(id) = &run_id {
            id.clone()
        } else {
            let id = derive::start(
                &tx,
                &RunSpec {
                    step: STEP,
                    agent: AGENT,
                    mode: Mode::parse(&stats.mode).unwrap_or(Mode::NoAi),
                    provider: model.map(|m| m.route.provider.name()),
                    model: model.map(|m| m.route.provider.model()),
                    prompt_version: Some(if model.is_some() {
                        PROMPT_VERSION
                    } else {
                        "fields.keywords.v1"
                    }),
                    schema_version: model.map(|_| PROMPT_VERSION),
                    scope: json!({}),
                    job_id: run.job_id,
                },
                now,
            )?;
            run_id = Some(id.clone());
            id
        };
        // pass 1: sure keywords (any keyword evidence in No AI); the rest waits for pass 2
        let mut open: Vec<(&Rec, Option<FieldGuess>)> = Vec::new();
        for rec in &recs {
            stats.seen += 1;
            if human(&tx, &rec.id)? {
                stats.human += 1;
                continue;
            }
            let g = index.guess(&rec.text);
            match g {
                Some(g) if g.conf >= SURE || !model_on => {
                    if g.conf >= SURE {
                        if let Some(set) = set {
                            if let Some(v) = record_vector(&tx, set, &rec.id)? {
                                centroids.add(g.fields[0].0, &v);
                            }
                        }
                    }
                    stats.rows += write_rows(&tx, &rec.id, &g, Some(&rid))?;
                    stats.by_keywords += 1;
                }
                other => open.push((rec, other)),
            }
        }
        // pass 2: the model for what is unsure, then weak keywords, centroids, the conversation
        let mut answered: HashMap<String, FieldGuess> = HashMap::new();
        if let (true, Some(m)) = (model_on, model) {
            let ask: Vec<&Rec> = open.iter().map(|o| o.0).collect();
            for chunk in ask.chunks(MODEL_BATCH) {
                let (got, go_on) = ask_model(&tx, clock, run, m, &rid, &fields, chunk, &mut stats)?;
                answered.extend(got);
                if !go_on {
                    model_on = false;
                    break;
                }
            }
        }
        for (rec, weak) in open {
            let g = if let Some(g) = answered.remove(&rec.id) {
                stats.by_model += 1;
                Some(g)
            } else if let Some(g) = weak {
                stats.by_keywords += 1;
                Some(g)
            } else if let Some(g) = match set {
                Some(set) => record_vector(&tx, set, &rec.id)?.and_then(|v| centroids.knn(&v)),
                None => None,
            } {
                stats.by_centroid += 1;
                Some(g)
            } else if let Some(f) = match &rec.conversation {
                Some(c) => conversation_field(&tx, c)?,
                None => None,
            } {
                stats.by_conversation += 1;
                Some(FieldGuess {
                    fields: vec![(f, 1.0)],
                    conf: crate::classify::CONVERSATION_CONF,
                    by: "conversation",
                })
            } else {
                None
            };
            match g {
                Some(g) => stats.rows += write_rows(&tx, &rec.id, &g, Some(&rid))?,
                None => stats.unplaced += 1,
            }
        }
        cursor = last;
        crate::db::set_setting(&tx, CURSOR_KEY, &json!(cursor), now)?;
        if let Some(job) = run.job_id {
            jobs::checkpoint(
                &tx,
                job,
                0.5,
                &json!({"done": stats.seen, "unit": "records"}),
                &json!({"cursor": cursor}),
                now,
            )?;
        }
        tx.commit()?;
    }
    if let Some(rid) = &run_id {
        let w = db.writer();
        let cancelled = match run.job_id {
            Some(id) => jobs::status(&w, id)? == "cancelled",
            None => false,
        };
        let outcome = if cancelled {
            RunStatus::Cancelled
        } else if stats.stopped {
            RunStatus::Partial
        } else {
            RunStatus::Ok
        };
        derive::finish(
            &w,
            rid,
            &RunTotals {
                input_count: stats.seen,
                output_count: stats.rows,
                tokens_in: stats.tokens_in,
                tokens_cached: 0,
                tokens_out: stats.tokens_out,
                cost_usd: stats.cost_usd,
            },
            outcome,
            clock.now_ms(),
        )?;
    }
    stats.run_id = run_id;
    Ok(stats)
}

/// Queue the job (one at a time).
pub fn enqueue(conn: &Connection, now: i64) -> Result<String> {
    jobs::enqueue(conn, STEP, &json!({}), PRIORITY, Some(STEP), now)
}

/// Run a claimed job `classify_fields` to its end and mark it done (a paused or cancelled job keeps
/// the state the person gave it). Returns the counters.
pub fn run_job(db: &Db, clock: &dyn Clock, job_id: &str, deps: &Deps<'_>) -> Result<Value> {
    let run = FieldsRun {
        deps: *deps,
        job_id: Some(job_id),
        batch: BATCH,
    };
    let stats = classify_pending(db, clock, &run)?;
    let detail = serde_json::to_value(&stats)?;
    if !stats.stopped {
        jobs::done(&db.writer(), job_id, &detail, clock.now_ms())?;
    }
    Ok(detail)
}

/// A person sets the fields of a record (1–3, weights are normalised to add up to 1). Rows of runs are
/// replaced; the record is marked in `human_overrides`, so no later run touches it. An empty list
/// removes the record's fields and keeps the mark ("no field").
pub fn set_fields(
    conn: &Connection,
    record_id: &str,
    fields: &[(i64, f64)],
    now: i64,
) -> Result<()> {
    if fields.len() > MAX_FIELDS {
        return Err(Error::Invalid(format!(
            "at most {MAX_FIELDS} fields per entry"
        )));
    }
    let exists: Option<i64> = conn
        .query_row("SELECT num FROM records WHERE id = ?1", [record_id], |r| {
            r.get(0)
        })
        .optional()?;
    if exists.is_none() {
        return Err(Error::NotFound(record_id.into()));
    }
    let mut seen = BTreeSet::new();
    for (f, w) in fields {
        let known: Option<i64> = conn
            .query_row("SELECT id FROM fields WHERE id = ?1", [f], |r| r.get(0))
            .optional()?;
        if known.is_none() {
            return Err(Error::Invalid(format!("unknown field {f}")));
        }
        if *w <= 0.0 || !w.is_finite() || !seen.insert(*f) {
            return Err(Error::Invalid(
                "weights must be above 0, each field once".into(),
            ));
        }
    }
    let sum: f64 = fields.iter().map(|x| x.1).sum();
    conn.execute(
        "DELETE FROM record_fields WHERE record_id = ?1",
        [record_id],
    )?;
    let g = FieldGuess {
        fields: fields.iter().map(|(f, w)| (*f, w / sum)).collect(),
        conf: 1.0,
        by: "user",
    };
    write_rows(conn, record_id, &g, None)?;
    conn.execute(
        "INSERT OR IGNORE INTO human_overrides(object_type, object_id, field, value, created_at) \
         VALUES ('record', ?1, ?2, 'user', ?3)",
        params![record_id, OVERRIDE_FIELD, now],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]
    use super::*;

    fn defs() -> Vec<FieldDef> {
        let f = |id: i64, name: &str, kw: &str| FieldDef {
            id,
            name: name.into(),
            parent_id: None,
            custom: false,
            keywords: kw.split_whitespace().map(str::to_string).collect(),
        };
        vec![
            f(1, "Software", "code bug sqlite schema merge_queue test"),
            f(5, "Writing", "novel chapter ending flashback point_of_view"),
            f(9, "Finance", "tax vat budget pricing"),
            f(8, "Marketing", "newsletter subject_line subscriber"),
        ]
    }

    #[test]
    fn phrases_words_and_shares() {
        let ix = KeywordIndex::new(&defs());
        let g = ix
            .guess("There are two parts: the merge queue and the SQLite schema.")
            .unwrap();
        assert_eq!(g.fields, vec![(1, 1.0)]);
        // three different keywords, no rival: 1 · (1 − 0.5³)
        assert!((g.conf - 0.875).abs() < 1e-9);
        let g = ix
            .guess("Write the point of view part of the novel, then the VAT")
            .unwrap();
        assert_eq!(g.fields.len(), 2);
        assert_eq!(g.fields[0].0, 5);
        assert!((g.fields.iter().map(|f| f.1).sum::<f64>() - 1.0).abs() < 1e-9);
        // the subject line is a phrase: "subject" alone says nothing
        assert!(ix.guess("the subject of the talk").is_none());
        assert_eq!(ix.guess("Fix the subject line").unwrap().fields[0].0, 8);
        assert!(ix.guess("ok, go on").is_none());
    }

    #[test]
    fn prompt_and_schema_are_valid() {
        assert!(SYSTEM.starts_with("{{PREAMBLE}}"));
        let s: Value = serde_json::from_str(SCHEMA_JSON).unwrap();
        assert_eq!(
            crate::llm::validate::unsupported_keywords(&s),
            Vec::<String>::new()
        );
    }
}
