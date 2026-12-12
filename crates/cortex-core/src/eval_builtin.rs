//! The quality eval of the built-in AI (spec 22 §6): the fixed cases of
//! `crates/cortex-core/tests/eval/builtin/` run through the real call wrapper (`llm::call` — the gate,
//! the handles, the schema check, the quote check, the retry ladder) with the steps' own prompts and
//! schemas, and the answers are scored against the gold labels written next to each case.
//!
//! The built-in model is measured against the gold labels only (owner's decision, D-075): there is
//! no reference run of an API model in the gate, and none is needed for a decision. The same harness
//! would take any [`Provider`], so an owner who wants a comparison can run it with his own key; that
//! is optional and never part of the gate. Nothing here touches a person's record: every run works
//! in its own temporary record that is deleted afterwards.
//!
//! Measured per task: F1 against the gold labels, JSON validity (share of the model's answers that
//! are JSON of the schema), quote fidelity (share of quotes found in their record, §3.3 rules) and
//! seconds per case. [`decide`] applies the thresholds: a fixed absolute F1 per task
//! ([`F1_MIN`], instead of §6's "85 % of the reference", D-075), JSON ≥ 99 %, quotes 100 %.

use crate::clock::Clock;
use crate::db::{set_setting, Db};
use crate::error::{Error, Result};
use crate::ingest::chunk::Tokens;
use crate::llm::budget::{Account, Billing};
use crate::llm::call::{CallSpec, Jitter, Llm, Outcome, Route, Sleeper};
use crate::llm::mode::AiAccess;
use crate::llm::payload::SourceRecord;
use crate::llm::pricing::Price;
use crate::llm::provider::{Caps, LlmRequest, LlmResponse, Provider, ProviderError};
use crate::llm::validate;
use crate::models::{TaskQuality, TaskScore};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The absolute F1 a task needs against the gold labels (D-075: replaces §6's "≥ 85 % of the
/// reference F1" by the owner's decision — there is no paid reference run). Fixed before the first
/// measurement: about 85 % of what a strong API model reaches on cases this clear (0.90–0.95 for
/// sorting, lessons and Ask, about 0.85 for facts and preferences). Notes have no F1; a critic
/// decides them.
pub const F1_MIN: [(&str, f64); 5] = [
    ("classify", 0.80),
    ("facts", 0.70),
    ("lessons", 0.80),
    ("prefs", 0.75),
    ("ask", 0.80),
];

/// The F1 threshold of `task` (`None`: the task has none, notes).
#[must_use]
pub fn f1_min(task: &str) -> Option<f64> {
    F1_MIN.iter().find(|(t, _)| *t == task).map(|(_, v)| *v)
}

/// JSON validity.
pub const JSON_MIN: f64 = 0.99;
/// Quote fidelity.
pub const QUOTES_MIN: f64 = 1.0;
/// Notes may run as draft from this critic score on.
pub const NOTES_DRAFT_CRITIC: f64 = 6.0;

/// One record of a case.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseRecord {
    /// Handle as the gold labels name it (`r1`).
    pub h: String,
    /// `user`, `assistant`, `machine`.
    pub speaker: String,
    /// Text.
    pub text: String,
}

/// One case.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Case {
    /// Id.
    pub id: String,
    /// `classify`, `facts`, `lessons`, `prefs`, `notes`, `ask`.
    pub task: String,
    /// `de` / `en`.
    pub lang: String,
    /// Project name, if the case has one.
    #[serde(default)]
    pub project: Option<String>,
    /// Records.
    pub records: Vec<CaseRecord>,
    /// Ask only.
    #[serde(default)]
    pub question: Option<String>,
    /// Expected output.
    pub gold: Value,
}

/// The cases of `tasks` from `dir` (every task when empty), at most `limit` per task.
pub fn load(dir: &Path, tasks: &[String], limit: Option<usize>) -> Result<Vec<Case>> {
    let mut out = Vec::new();
    for task in crate::models::TASKS {
        if !tasks.is_empty() && !tasks.iter().any(|t| t == task) {
            continue;
        }
        let p = dir.join(format!("{task}.jsonl"));
        let text = std::fs::read_to_string(&p)
            .map_err(|e| Error::Invalid(format!("{}: {e}", p.display())))?;
        for (n, line) in text.lines().filter(|l| !l.trim().is_empty()).enumerate() {
            if limit.is_some_and(|l| n >= l) {
                break;
            }
            let c: Case = serde_json::from_str(line)?;
            out.push(c);
        }
    }
    Ok(out)
}

/// Where the eval set lies in the source tree.
#[must_use]
pub fn default_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/eval/builtin")
}

/// What one case gave.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaseOutcome {
    /// Case id.
    pub id: String,
    /// Task.
    pub task: String,
    /// Wall time of the case.
    pub ms: u64,
    /// Answers the model gave (repairs included).
    pub answers: u32,
    /// Of those, JSON at all (what the grammar promises; spec 22 test 5).
    #[serde(default)]
    pub parsed: u32,
    /// Of those, JSON of the schema.
    pub valid: u32,
    /// Quotes in the validated answer (what the steps would store).
    pub quotes: u32,
    /// Of those, found in their record (§3.3 rules). The threshold of 100 % applies here: the
    /// quote check of the call wrapper must never let an invented quote through (D-075).
    pub quotes_ok: u32,
    /// Quotes in every raw answer the model wrote (before the checks).
    #[serde(default)]
    pub raw_quotes: u32,
    /// Of those, found in their record: how often the model itself quoted right.
    #[serde(default)]
    pub raw_quotes_ok: u32,
    /// True positives against the gold labels.
    pub tp: f64,
    /// False positives.
    pub fp: f64,
    /// False negatives.
    pub fn_: f64,
    /// Why no answer came (a refusal, a fallback), if so.
    pub fallback: Option<String>,
    /// Schema errors of the answers that were not valid (first two each).
    #[serde(default)]
    pub errors: Vec<String>,
    /// The validated answer (what the steps would store).
    pub output: Value,
}

/// A provider that keeps every answer text, for the JSON and quote measurements.
struct Recording<'a> {
    inner: &'a dyn Provider,
    texts: Mutex<Vec<String>>,
}

impl Provider for Recording<'_> {
    fn name(&self) -> &str {
        self.inner.name()
    }
    fn model(&self) -> &str {
        self.inner.model()
    }
    fn is_remote(&self) -> bool {
        self.inner.is_remote()
    }
    fn host(&self) -> String {
        self.inner.host()
    }
    fn price(&self) -> Option<Price> {
        self.inner.price()
    }
    fn caps(&self) -> Caps {
        self.inner.caps()
    }
    fn complete(&self, req: &LlmRequest) -> std::result::Result<LlmResponse, ProviderError> {
        let r = self.inner.complete(req);
        if let Ok(resp) = &r {
            self.texts
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(resp.text.clone());
        }
        r
    }
}

struct NoSleep;
impl Sleeper for NoSleep {
    fn sleep_ms(&self, ms: u64) {
        // a busy provider still gets its wait; nothing else sleeps in the eval
        std::thread::sleep(std::time::Duration::from_millis(ms.min(30_000)));
    }
}
struct Half;
impl Jitter for Half {
    fn unit(&self) -> f64 {
        0.5
    }
}

struct WallClock;
impl Clock for WallClock {
    fn now_ms(&self) -> i64 {
        jiff::Timestamp::now().as_millisecond()
    }
}

/// A temporary record for one eval run (deleted on drop).
pub struct Scratch {
    dir: PathBuf,
    db: Db,
}

impl Scratch {
    /// A fresh record with the mode set for `provider` and an account for it.
    pub fn new(provider: &dyn Provider) -> Result<Self> {
        let dir = std::env::temp_dir().join(format!("cortex-eval-{}", crate::ids::new_id("tmp")));
        std::fs::create_dir_all(&dir)?;
        let key: [u8; 32] = rand::random();
        let db = Db::open(&dir.join("cortex.db"), &key)?;
        let now = WallClock.now_ms();
        {
            let w = db.writer();
            let remote = provider.is_remote();
            set_setting(
                &w,
                "memory.mode",
                &json!(if remote { "api" } else { "local" }),
                now,
            )?;
            if remote {
                Account::create(&w, provider.name(), Billing::Metered, Some(25.0), now)?;
            } else {
                crate::llm::builtin::ensure_account(&w, now)?;
            }
        }
        Ok(Self { dir, db })
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const SPACES: [(&str, &str); 5] = [
    ("Building", "code, apps, Atlas sync engine, Tidepool app"),
    ("Writing", "essays, thesis, fieldnotes, the drift film"),
    ("Business", "client work, offers, invoices, Vela"),
    ("Home", "flat, family, kitchen"),
    ("Medical", "doctor, clinic, knee"),
];

fn sources(case: &Case) -> Vec<SourceRecord> {
    case.records
        .iter()
        .enumerate()
        .map(|(i, r)| SourceRecord {
            id: format!("rec_{}_{}", case.id, r.h),
            speaker: r.speaker.clone(),
            author: if r.speaker == "user" {
                "human".into()
            } else {
                "machine".into()
            },
            created_at: 1_796_288_400_000 + i64::try_from(i).unwrap_or(0) * 60_000,
            tz_min: 60,
            text: r.text.clone(),
            space_id: None,
            access: AiAccess::All,
            space_sealed: false,
            sealed_category: None,
            hidden: false,
            current: true,
            not_mine: false,
        })
        .collect()
}

fn classify_context(case: &Case) -> String {
    use crate::classify::prompt::{context, ConvContext, ProjectInfo};
    use crate::classify::space::SpaceInfo;
    let spaces: Vec<SpaceInfo> = SPACES
        .iter()
        .enumerate()
        .map(|(i, (n, d))| SpaceInfo {
            id: format!("spc_{i}"),
            name: (*n).to_string(),
            description: Some((*d).to_string()),
            ai_access: "all".into(),
            sealed: false,
        })
        .collect();
    let projects: Vec<ProjectInfo> = case
        .project
        .iter()
        .map(|p| ProjectInfo {
            id: "prj_1".into(),
            name: p.clone(),
            space_id: None,
            description: None,
        })
        .collect();
    context(
        &spaces,
        &projects,
        &[ConvContext {
            first: 0,
            end: case.records.len(),
            title: None,
            path: None,
            space: None,
        }],
    )
}

/// The handle of the last assistant record before `trigger`.
fn mistake_of(case: &Case, trigger: &str) -> Option<String> {
    let at = case.records.iter().position(|r| r.h == trigger)?;
    case.records[..at]
        .iter()
        .rev()
        .find(|r| r.speaker == "assistant" || r.speaker == "machine")
        .map(|r| r.h.clone())
}

/// Run one case. `Err` only for store errors.
#[allow(
    clippy::too_many_lines,
    reason = "one arm per task: the step's own prompt, schema and context, as the steps build them"
)]
pub fn run_case(
    scratch: &Scratch,
    provider: &dyn Provider,
    tok: &dyn Tokens,
    case: &Case,
) -> Result<CaseOutcome> {
    let rec = Recording {
        inner: provider,
        texts: Mutex::new(Vec::new()),
    };
    let route = Route {
        provider: &rec,
        escalate: None,
        local_available: !provider.is_remote(),
    };
    let records = sources(case);
    let conn = scratch.db.writer();
    let llm = Llm {
        conn: &conn,
        clock: &WallClock,
        tok,
        sleeper: &NoSleep,
        jitter: &Half,
        tz: jiff::tz::TimeZone::UTC,
    };
    let task_text;
    let context;
    let ask_system;
    let schema: Value;
    let known_facts = crate::facts::prompt::KnownList::default();
    let facts_semantic = |v: &Value| crate::facts::prompt::extract_checks(v, &known_facts);
    let lesson_semantic = |v: &Value| crate::lessons::extract::repair_checks(v);
    let mut spec = match case.task.as_str() {
        "classify" => {
            schema = crate::classify::prompt::schema()?;
            context = classify_context(case);
            let mut s = CallSpec::new(
                crate::classify::STEP,
                crate::classify::prompt::PROMPT_VERSION,
                crate::classify::prompt::SCHEMA_VERSION,
                crate::classify::prompt::SYSTEM_PROMPT,
                &schema,
                &records,
            );
            s.context = Some(&context);
            s
        }
        "facts" => {
            schema = crate::facts::prompt::schema(crate::facts::prompt::EXTRACT_SCHEMA);
            context = format!(
                "{}dates: 2026-12-01 to 2026-12-01\n<known_entities>\n</known_entities>",
                case.project
                    .as_ref()
                    .map(|p| format!("project: {p}\n"))
                    .unwrap_or_default()
            );
            let mut s = CallSpec::new(
                crate::facts::STEP_EXTRACT,
                crate::facts::prompt::EXTRACT_VERSION,
                crate::facts::prompt::EXTRACT_VERSION,
                crate::facts::prompt::EXTRACT_SYSTEM,
                &schema,
                &records,
            );
            s.context = Some(&context);
            s.semantic = Some(&facts_semantic);
            s
        }
        "lessons" => {
            schema = crate::lessons::extract::schema();
            let trigger = case.gold["trigger"].as_str().unwrap_or("r1").to_string();
            let mut c = format!(
                "project: {}\nspace: (unsorted)\nsignals: correction\n",
                case.project.as_deref().unwrap_or("(none)")
            );
            if let Some(m) = mistake_of(case, &trigger) {
                let _ = writeln!(c, "suspected mistake: {m}");
            }
            let _ = write!(c, "trigger: {trigger}");
            context = c;
            let mut s = CallSpec::new(
                crate::lessons::STEP_DETECT,
                crate::lessons::extract::PROMPT_VERSION,
                crate::lessons::extract::SCHEMA_VERSION,
                crate::lessons::extract::SYSTEM,
                &schema,
                &records,
            );
            s.context = Some(&context);
            s.semantic = Some(&lesson_semantic);
            s
        }
        "prefs" => {
            schema = crate::prefs::extract::schema();
            context =
                crate::prefs::extract::Known::default().context(case.project.as_deref(), None);
            let mut s = CallSpec::new(
                crate::prefs::STEP,
                crate::prefs::extract::PROMPT_VERSION,
                crate::prefs::extract::SCHEMA_VERSION,
                crate::prefs::extract::SYSTEM,
                &schema,
                &records,
            );
            s.context = Some(&context);
            s
        }
        "notes" => {
            schema = crate::notes::model::schema();
            context = format!(
                "note: {} (project)\nkind: project\nexisting statements: (none)\nlabels: (none)\nwrite at most {} words.",
                case.project.as_deref().unwrap_or("(none)"),
                crate::notes::model::MAX_WORDS_LOCAL
            );
            let mut s = CallSpec::new(
                crate::notes::STEP,
                crate::notes::model::PROMPT_VERSION,
                crate::notes::model::SCHEMA_VERSION,
                crate::notes::model::SYSTEM,
                &schema,
                &records,
            );
            s.context = Some(&context);
            s.temperature = crate::notes::model::TEMPERATURE;
            s
        }
        "ask" => {
            // the product's own call shape (recall::ask::generative builds it the same way)
            let shape =
                crate::recall::ask::call_shape(case.question.as_deref().unwrap_or(""), rec.name());
            schema = shape.schema.clone();
            ask_system = crate::recall::ask::system_prompt(false);
            context = crate::recall::ask::CONTEXT.to_string();
            task_text = shape.task;
            let mut s = CallSpec::new(
                "ask",
                crate::recall::ask::PROMPT_VERSION,
                crate::recall::ask::SCHEMA_VERSION,
                &ask_system,
                &schema,
                &records,
            );
            s.context = Some(&context);
            s.task = &task_text;
            s.temperature = shape.temperature;
            s.max_tokens = shape.max_tokens;
            s
        }
        other => return Err(Error::Invalid(format!("unknown eval task {other}"))),
    };
    if case.task != "notes" && case.task != "ask" {
        spec.temperature = 0.0;
    }
    let t0 = std::time::Instant::now();
    let outcome = llm.call(&spec, &route)?;
    let ms = u64::try_from(t0.elapsed().as_millis()).unwrap_or(u64::MAX);
    // which handle the gate gave which record, back to the case's handles
    let by_id: BTreeMap<String, String> = records
        .iter()
        .zip(&case.records)
        .map(|(s, c)| (s.id.clone(), c.h.clone()))
        .collect();
    let (output, fallback) = match &outcome {
        Outcome::Refused(r) => (Value::Null, Some(r.to_string())),
        Outcome::Answered(res) => {
            let fb = (!res.fallback.is_empty()).then(|| format!("{:?}", res.fallback[0].kind));
            let parts: Vec<Value> = res
                .parts
                .iter()
                .map(|p| rehandle(&p.value, &p.handles, &by_id))
                .collect();
            let out = match parts.len() {
                0 => Value::Null,
                1 => parts.into_iter().next().unwrap_or(Value::Null),
                _ => merge_parts(parts),
            };
            (out, fb)
        }
    };
    // JSON validity and quotes, over every answer text the model wrote
    let texts = rec
        .texts
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    let (mut valid, mut parsed, mut raw_quotes, mut raw_quotes_ok) = (0u32, 0u32, 0u32, 0u32);
    let mut errors = Vec::new();
    let text_of: BTreeMap<String, &str> = case
        .records
        .iter()
        .map(|r| (r.h.clone(), r.text.as_str()))
        .collect();
    for t in &texts {
        if let Ok(v) = validate::extract_json(t) {
            parsed += 1;
            let errs = validate::check_schema(&schema, &v);
            if errs.is_empty() {
                valid += 1;
            } else {
                errors.extend(errs.into_iter().take(2));
            }
            walk_quotes(&v, &mut |h, q| {
                raw_quotes += 1;
                if text_of
                    .get(h)
                    .is_some_and(|txt| validate::find_quote(q, txt).is_some())
                {
                    raw_quotes_ok += 1;
                }
            });
        }
    }
    // the raw answers name the gate's handles; the validated one was turned back into the case's
    let (mut quotes, mut quotes_ok) = (0u32, 0u32);
    walk_quotes(&output, &mut |h, q| {
        quotes += 1;
        if text_of
            .get(h)
            .is_some_and(|txt| validate::find_quote(q, txt).is_some())
        {
            quotes_ok += 1;
        }
    });
    let (tp, fp, fn_) = score(case, &output);
    Ok(CaseOutcome {
        id: case.id.clone(),
        task: case.task.clone(),
        ms,
        answers: u32::try_from(texts.len()).unwrap_or(u32::MAX),
        parsed,
        valid,
        quotes,
        quotes_ok,
        raw_quotes,
        raw_quotes_ok,
        tp,
        fp,
        fn_,
        fallback,
        errors,
        output,
    })
}

/// The answer with every `r` handle turned back into the case's own handle.
fn rehandle(
    v: &Value,
    handles: &BTreeMap<String, String>,
    by_id: &BTreeMap<String, String>,
) -> Value {
    match v {
        Value::Object(m) => {
            let mut o = serde_json::Map::new();
            for (k, x) in m {
                if k == "r" {
                    if let Some(h) = x.as_str() {
                        let case_h = handles
                            .get(h)
                            .and_then(|id| by_id.get(id))
                            .cloned()
                            .unwrap_or_else(|| h.to_string());
                        o.insert(k.clone(), Value::String(case_h));
                        continue;
                    }
                }
                o.insert(k.clone(), rehandle(x, handles, by_id));
            }
            Value::Object(o)
        }
        Value::Array(a) => Value::Array(a.iter().map(|x| rehandle(x, handles, by_id)).collect()),
        other => other.clone(),
    }
}

/// Several answers of one case (a halved input): arrays of the same key are joined.
fn merge_parts(parts: Vec<Value>) -> Value {
    let mut out = serde_json::Map::new();
    for p in parts {
        if let Value::Object(m) = p {
            for (k, v) in m {
                match (out.get_mut(&k), v) {
                    (Some(Value::Array(a)), Value::Array(b)) => a.extend(b),
                    (None, v) => {
                        out.insert(k, v);
                    }
                    _ => {}
                }
            }
        }
    }
    Value::Object(out)
}

fn walk_quotes(v: &Value, f: &mut dyn FnMut(&str, &str)) {
    match v {
        Value::Object(m) => {
            if let (Some(Value::String(h)), Some(Value::String(q))) = (m.get("r"), m.get("quote")) {
                f(h, q);
            }
            for x in m.values() {
                walk_quotes(x, f);
            }
        }
        Value::Array(a) => {
            for x in a {
                walk_quotes(x, f);
            }
        }
        _ => {}
    }
}

/// Lower case letters and digits, words split.
fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 1)
        .map(String::from)
        .collect()
}

fn contains_word_start(hay: &str, needle: &str) -> bool {
    let n = needle.to_lowercase();
    words(hay)
        .iter()
        .any(|w| w.starts_with(&n) || n.starts_with(w.as_str()) && w.len() >= 4)
        || hay.to_lowercase().contains(&n)
}

/// Same thing named, loosely: one contains the other, or half the words are shared.
fn similar(a: &str, b: &str) -> bool {
    let (la, lb) = (a.to_lowercase(), b.to_lowercase());
    if la.is_empty() || lb.is_empty() {
        return false;
    }
    if la.contains(&lb) || lb.contains(&la) {
        return true;
    }
    let wa: BTreeSet<String> = words(a).into_iter().collect();
    let wb: BTreeSet<String> = words(b).into_iter().collect();
    let common = wa.intersection(&wb).count();
    let least = wa.len().min(wb.len()).max(1);
    #[allow(clippy::cast_precision_loss, reason = "small counts")]
    let share = common as f64 / least as f64;
    share >= 0.5
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

/// (tp, fp, fn) of one case against its gold labels.
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "one arm per task, each its own small rule"
)]
pub fn score(case: &Case, out: &Value) -> (f64, f64, f64) {
    let g = &case.gold;
    match case.task.as_str() {
        "classify" => {
            let mut tp = 0.0;
            let mut fp = 0.0;
            let mut fn_ = 0.0;
            let gold = g["kinds"].as_object().cloned().unwrap_or_default();
            let mut seen = BTreeSet::new();
            for item in out["items"].as_array().into_iter().flatten() {
                let h = s(item, "r");
                if !seen.insert(h.to_string()) {
                    continue;
                }
                let Some(allowed) = gold.get(h).and_then(Value::as_array) else {
                    fp += 1.0;
                    continue;
                };
                if allowed.iter().any(|k| k.as_str() == Some(s(item, "kind"))) {
                    tp += 1.0;
                } else {
                    fp += 1.0;
                    fn_ += 1.0;
                }
            }
            for h in gold.keys() {
                if !seen.contains(h) {
                    fn_ += 1.0;
                }
            }
            (tp, fp, fn_)
        }
        // a fact counts when its predicate, its object (loosely) and its negation match a gold fact;
        // the subject is not compared — "we use Blender" is the person's or her company's (D-075)
        "facts" => {
            let gold: Vec<&Value> = g["facts"].as_array().into_iter().flatten().collect();
            let names: BTreeMap<&str, (&str, &str)> = out["entities"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|e| (s(e, "key"), (s(e, "name"), s(e, "type"))))
                .collect();
            let predicted: Vec<(String, String, String, bool)> = out["facts"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|f| {
                    let subj = s(f, "subject");
                    let subject = match names.get(subj) {
                        Some((_, "user")) => "user".to_string(),
                        Some((n, _)) => (*n).to_string(),
                        None => subj.to_string(),
                    };
                    let obj = f
                        .pointer("/object/text")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    (
                        subject,
                        s(f, "predicate").to_string(),
                        obj,
                        f.get("negated").and_then(Value::as_bool).unwrap_or(false),
                    )
                })
                .collect();
            let mut used = vec![false; predicted.len()];
            let mut tp = 0.0;
            for gf in &gold {
                let hit = predicted.iter().enumerate().position(|(i, p)| {
                    !used[i]
                        && p.1 == s(gf, "predicate")
                        && similar(&p.2, s(gf, "object"))
                        && p.3 == gf.get("negated").and_then(Value::as_bool).unwrap_or(false)
                });
                if let Some(i) = hit {
                    used[i] = true;
                    tp += 1.0;
                }
            }
            #[allow(clippy::cast_precision_loss, reason = "small counts")]
            let (np, ng) = (predicted.len() as f64, gold.len() as f64);
            (tp, np - tp, ng - tp)
        }
        "lessons" => {
            let want = g["is_lesson"].as_bool().unwrap_or(false);
            let got = out["is_lesson"].as_bool().unwrap_or(false) && out["lesson"].is_object();
            match (want, got) {
                (false, false) => (0.0, 0.0, 0.0),
                (false, true) => (0.0, 1.0, 0.0),
                (true, false) => (0.0, 0.0, 1.0),
                (true, true) => {
                    let l = &out["lesson"];
                    let pol_ok = s(l, "polarity") == g["polarity"].as_str().unwrap_or("avoid");
                    let text = format!(
                        "{} {} {} {}",
                        s(l, "rule"),
                        s(l, "title"),
                        s(l, "correction"),
                        l.pointer("/triggers/keywords")
                            .map(Value::to_string)
                            .unwrap_or_default()
                    );
                    let kws: Vec<&str> = g["keywords"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .collect();
                    let kw_ok = kws.is_empty() || kws.iter().any(|k| contains_word_start(&text, k));
                    if pol_ok && kw_ok {
                        (1.0, 0.0, 0.0)
                    } else {
                        (0.0, 1.0, 1.0)
                    }
                }
            }
        }
        "prefs" => {
            let mut tp = 0.0;
            let mut fp = 0.0;
            let mut fn_ = 0.0;
            for (key, text_keys) in [
                ("preferences", &["statement"][..]),
                ("decisions", &["title", "decision"][..]),
            ] {
                let pred: Vec<String> = out[key]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|p| {
                        text_keys
                            .iter()
                            .map(|k| s(p, k))
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .collect();
                let gold: Vec<&Value> = g[key].as_array().into_iter().flatten().collect();
                let mut used = vec![false; pred.len()];
                for gi in &gold {
                    let kws: Vec<&str> = gi["keywords"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .collect();
                    let gold_text = format!("{} {}", s(gi, "statement"), s(gi, "title"));
                    let hit = pred.iter().enumerate().position(|(i, p)| {
                        !used[i]
                            && if kws.is_empty() {
                                similar(p, &gold_text)
                                    || words(&gold_text)
                                        .iter()
                                        .filter(|w| w.len() > 3)
                                        .any(|w| contains_word_start(p, w))
                            } else {
                                kws.iter().any(|k| contains_word_start(p, k))
                            }
                    });
                    if let Some(i) = hit {
                        used[i] = true;
                        tp += 1.0;
                    } else {
                        fn_ += 1.0;
                    }
                }
                #[allow(clippy::cast_precision_loss, reason = "small counts")]
                let extra = used.iter().filter(|u| !**u).count() as f64;
                fp += extra;
            }
            (tp, fp, fn_)
        }
        "ask" => {
            let answer = s(out, "answer");
            // citations are [n] for record rn
            let mut cited = BTreeSet::new();
            let mut rest = answer;
            while let Some(i) = rest.find('[') {
                rest = &rest[i + 1..];
                let n: String = rest.chars().take_while(char::is_ascii_digit).collect();
                if !n.is_empty() && rest[n.len()..].starts_with(']') {
                    cited.insert(format!("r{n}"));
                }
            }
            let gold: BTreeSet<String> = g["cite"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect();
            let kws: Vec<&str> = g["keywords"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            let says = kws.iter().all(|k| contains_word_start(answer, k));
            #[allow(clippy::cast_precision_loss, reason = "small counts")]
            let tp = if says {
                cited.intersection(&gold).count() as f64
            } else {
                0.0
            };
            #[allow(clippy::cast_precision_loss, reason = "small counts")]
            let (nc, ng) = (cited.len() as f64, gold.len() as f64);
            (tp, (nc - tp).max(0.0), ng - tp)
        }
        // notes are judged by the critic (spec 22 §6); no F1
        _ => (0.0, 0.0, 0.0),
    }
}

fn f1(tp: f64, fp: f64, fn_: f64) -> Option<f64> {
    let d = 2.0 * tp + fp + fn_;
    if d == 0.0 {
        None
    } else {
        Some(2.0 * tp / d)
    }
}

/// The scores per task.
#[must_use]
pub fn summarize(outcomes: &[CaseOutcome]) -> BTreeMap<String, TaskScore> {
    let mut by: BTreeMap<String, Vec<&CaseOutcome>> = BTreeMap::new();
    for o in outcomes {
        by.entry(o.task.clone()).or_default().push(o);
    }
    by.into_iter()
        .map(|(task, os)| {
            let (tp, fp, fn_) = os.iter().fold((0.0, 0.0, 0.0), |a, o| {
                (a.0 + o.tp, a.1 + o.fp, a.2 + o.fn_)
            });
            let answers: u32 = os.iter().map(|o| o.answers).sum();
            let valid: u32 = os.iter().map(|o| o.valid).sum();
            let quotes: u32 = os.iter().map(|o| o.quotes).sum();
            let ok: u32 = os.iter().map(|o| o.quotes_ok).sum();
            let raw: u32 = os.iter().map(|o| o.raw_quotes).sum();
            let raw_ok: u32 = os.iter().map(|o| o.raw_quotes_ok).sum();
            let ms: u64 = os.iter().map(|o| o.ms).sum();
            #[allow(clippy::cast_precision_loss, reason = "counts and milliseconds")]
            let score = TaskScore {
                cases: u32::try_from(os.len()).unwrap_or(u32::MAX),
                f1: if task == "notes" {
                    None
                } else {
                    f1(tp, fp, fn_)
                },
                reference_f1: None,
                json_valid: (answers > 0).then(|| f64::from(valid) / f64::from(answers)),
                quote_fidelity: (quotes > 0).then(|| f64::from(ok) / f64::from(quotes)),
                raw_quote_share: (raw > 0).then(|| f64::from(raw_ok) / f64::from(raw)),
                s_per_case: Some(ms as f64 / 1000.0 / os.len().max(1) as f64),
                critic: None,
                quality: None,
                note: String::new(),
            };
            (task, score)
        })
        .collect()
}

/// The decision of §6 for one task: `full` when its F1 against the gold labels reaches [`f1_min`],
/// JSON ≥ 99 % and every quote faithful; notes `draft` from a critic score of 6/10; else `no_ai`.
/// `None` only for notes while the critic has not judged them — Settings then shows notes on the
/// No-AI method.
#[must_use]
pub fn decide(task: &str, s: &TaskScore) -> (Option<TaskQuality>, String) {
    let json_ok = s.json_valid.is_none_or(|j| j >= JSON_MIN);
    let quotes_ok = s.quote_fidelity.is_none_or(|q| q >= QUOTES_MIN);
    if !json_ok {
        return (
            Some(TaskQuality::NoAi),
            format!("JSON {:.1} % < 99 %", s.json_valid.unwrap_or(0.0) * 100.0),
        );
    }
    if !quotes_ok {
        return (
            Some(TaskQuality::NoAi),
            format!(
                "quote fidelity {:.1} % < 100 %",
                s.quote_fidelity.unwrap_or(0.0) * 100.0
            ),
        );
    }
    if task == "notes" {
        return match s.critic {
            Some(c) if c >= NOTES_DRAFT_CRITIC => {
                (Some(TaskQuality::Draft), format!("critic {c}/10"))
            }
            Some(c) => (Some(TaskQuality::NoAi), format!("critic {c}/10 < 6")),
            None => (None, "waiting for the critic".into()),
        };
    }
    let Some(min) = f1_min(task) else {
        return (Some(TaskQuality::NoAi), format!("no threshold for {task}"));
    };
    match s.f1 {
        Some(f) if f >= min => (Some(TaskQuality::Full), format!("F1 {f:.3} ≥ {min:.2}")),
        Some(f) => (Some(TaskQuality::NoAi), format!("F1 {f:.3} < {min:.2}")),
        None => (Some(TaskQuality::NoAi), "not measured".into()),
    }
}

/// Run `cases` with `provider` in one scratch record; `progress` sees each finished case.
pub fn run_all(
    provider: &dyn Provider,
    tok: &dyn Tokens,
    cases: &[Case],
    progress: &mut dyn FnMut(usize, usize, &CaseOutcome),
) -> Result<Vec<CaseOutcome>> {
    let scratch = Scratch::new(provider)?;
    let mut out = Vec::with_capacity(cases.len());
    for (i, c) in cases.iter().enumerate() {
        let o = run_case(&scratch, provider, tok, c)?;
        progress(i + 1, cases.len(), &o);
        out.push(o);
    }
    Ok(out)
}

/// The throughput benchmark of 05 §2.4 for the built-in model: a fixed prompt, 400 tokens out.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Bench {
    /// Load time of the helper with the model (s).
    pub load_s: f64,
    /// Prompt tokens per second.
    pub tokens_in_per_s: f64,
    /// Output tokens per second.
    pub tokens_out_per_s: f64,
    /// Output words per second (what Settings shows).
    pub words_per_s: f64,
}

/// The fixed prompt of the benchmark (about 900 tokens of a German and English work log).
pub const BENCH_PROMPT: &str = "Here is a work log, half in German, half in English. Read it, then write a long, detailed report about it (at least 500 words), with headings for each project.\n\n";

/// Run the benchmark (starts the helper if needed).
pub fn bench(p: &crate::llm::builtin::BuiltinProvider) -> std::result::Result<Bench, String> {
    use crate::llm::provider::{Message, Role};
    let loaded = p.helper().ensure().map_err(|e| e.to_string())?;
    let mut log = String::from(BENCH_PROMPT);
    for i in 0..18 {
        let _ = writeln!(
            log,
            "Tag {i}: Am Atlas sync engine die Merge-Queue für zwei Geräte gebaut, Vektoruhren geprüft, \
             drei Tests repariert. Day {i}: worked on the Tidepool onboarding screen, fixed the offline \
             mode, wrote the changelog and sent the Vela invoice."
        );
    }
    let mk = |max: u32| {
        LlmRequest::passed(
            "You write clear reports.".into(),
            vec![Message {
                role: Role::User,
                content: log.clone(),
            }],
            max,
            0.0,
            None,
            "bench",
        )
    };
    let t = std::time::Instant::now();
    let a = p.complete(&mk(1)).map_err(|e| e.to_string())?;
    let prompt_s = t.elapsed().as_secs_f64();
    let t = std::time::Instant::now();
    let b = p.complete(&mk(400)).map_err(|e| e.to_string())?;
    let all_s = t.elapsed().as_secs_f64();
    let gen_s = (all_s - prompt_s).max(0.001);
    #[allow(clippy::cast_precision_loss, reason = "token counts")]
    let bench = Bench {
        load_s: loaded.load_ms as f64 / 1000.0,
        tokens_in_per_s: a.usage.tokens_in as f64 / prompt_s.max(0.001),
        tokens_out_per_s: b.usage.tokens_out as f64 / gen_s,
        words_per_s: b.text.split_whitespace().count() as f64 / gen_s,
    };
    Ok(bench)
}

/// A whole run, as written to `eval/builtin/results/<name>.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunReport {
    /// `builtin:<model>` or `reference:<model>`.
    pub who: String,
    /// Throughput (built-in only).
    #[serde(default)]
    pub bench: Option<Bench>,
    /// Highest memory of the helper beyond the model file while it worked (MB), if sampled.
    #[serde(default)]
    pub extra_mb: Option<f64>,
    /// When.
    pub date: String,
    /// The Mac.
    pub device: String,
    /// Per task.
    pub tasks: BTreeMap<String, TaskScore>,
    /// Per case.
    pub cases: Vec<CaseOutcome>,
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]
    use super::*;

    fn case(task: &str, gold: Value) -> Case {
        Case {
            id: "x".into(),
            task: task.into(),
            lang: "en".into(),
            project: None,
            records: vec![
                CaseRecord {
                    h: "r1".into(),
                    speaker: "user".into(),
                    text: "we use Postgres".into(),
                },
                CaseRecord {
                    h: "r2".into(),
                    speaker: "assistant".into(),
                    text: "ok".into(),
                },
            ],
            question: None,
            gold,
        }
    }

    #[test]
    fn the_eval_set_has_the_counts_of_the_spec() {
        let all = load(&default_dir(), &[], None).unwrap();
        for (task, n) in [
            ("classify", 200),
            ("facts", 120),
            ("lessons", 80),
            ("prefs", 60),
            ("notes", 30),
            ("ask", 40),
        ] {
            assert_eq!(all.iter().filter(|c| c.task == task).count(), n, "{task}");
        }
        let ids: BTreeSet<&str> = all.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids.len(), all.len());
    }

    #[test]
    fn scores_follow_the_gold_labels() {
        let c = case(
            "classify",
            json!({"kinds": {"r1": ["decision"], "r2": ["answer", "fact"]}}),
        );
        let out = json!({"items": [{"r": "r1", "kind": "decision"}, {"r": "r2", "kind": "fact"}]});
        assert_eq!(score(&c, &out), (2.0, 0.0, 0.0));
        let out = json!({"items": [{"r": "r1", "kind": "plan"}]});
        assert_eq!(score(&c, &out), (0.0, 1.0, 2.0));
        let c = case(
            "facts",
            json!({"facts": [{"subject": "user", "predicate": "uses", "object": "Postgres", "negated": false}]}),
        );
        let out = json!({"entities": [{"key": "e1", "name": "Mika", "type": "user"}],
            "facts": [{"subject": "e1", "predicate": "uses", "object": {"text": "PostgreSQL / Postgres"}},
                      {"subject": "user", "predicate": "lives_in", "object": {"text": "Bern"}}]});
        assert_eq!(score(&c, &out), (1.0, 1.0, 0.0));
        let c = case(
            "lessons",
            json!({"is_lesson": true, "polarity": "avoid", "keywords": ["pnpm"]}),
        );
        let out = json!({"is_lesson": true, "lesson": {"polarity": "avoid", "rule": "Use pnpm, never npm."}});
        assert_eq!(score(&c, &out), (1.0, 0.0, 0.0));
        let c = case("lessons", json!({"is_lesson": false}));
        assert_eq!(
            score(&c, &json!({"is_lesson": false, "lesson": null})),
            (0.0, 0.0, 0.0)
        );
        let mut c = case("ask", json!({"cite": ["r1"], "keywords": ["Postgres"]}));
        c.question = Some("What do we use?".into());
        assert_eq!(
            score(&c, &json!({"answer": "You use Postgres [1]."})),
            (1.0, 0.0, 0.0)
        );
        assert_eq!(
            score(&c, &json!({"answer": "No idea [2]."})),
            (0.0, 1.0, 1.0)
        );
    }

    struct Words;
    impl Tokens for Words {
        fn count(&self, text: &str) -> usize {
            text.split_whitespace().count()
        }
    }

    #[test]
    fn ask_runs_with_the_products_call_shape() {
        use crate::llm::provider::FakeProvider;
        use crate::recall::ask;
        let mut c = case("ask", json!({"cite": ["r1"], "keywords": ["Postgres"]}));
        c.question = Some("What do we use?".into());
        for (name, builtin) in [(crate::llm::builtin::NAME, true), ("anthropic", false)] {
            let p = if builtin {
                FakeProvider::local(name, "m")
            } else {
                FakeProvider::remote(name, "m").with_price(Price::FREE)
            };
            p.push_text(r#"{"answer": "You use Postgres [1]."}"#, 10, 5);
            let scratch = Scratch::new(&p).unwrap();
            let o = run_case(&scratch, &p, &Words, &c).unwrap();
            assert_eq!((o.tp, o.fp, o.fn_), (1.0, 0.0, 0.0), "{name}");
            let seen = p.seen();
            let req = &seen[0].request;
            let shape = ask::call_shape("What do we use?", name);
            assert_eq!(req.schema.as_ref(), Some(&shape.schema), "{name}");
            assert_eq!(req.max_tokens, shape.max_tokens);
            assert!(req.outgoing_text().contains(&shape.task), "{name}");
            assert_eq!(
                req.outgoing_text().contains(ask::BUILTIN_RULE),
                builtin,
                "{name}"
            );
        }
    }

    #[test]
    fn decisions_follow_the_thresholds() {
        let mut s = TaskScore {
            f1: Some(0.8),
            json_valid: Some(1.0),
            quote_fidelity: Some(1.0),
            ..TaskScore::default()
        };
        // absolute thresholds against the gold labels (D-075): no reference run is waited for
        assert_eq!(decide("lessons", &s).0, Some(TaskQuality::Full));
        assert_eq!(decide("facts", &s).0, Some(TaskQuality::Full));
        s.f1 = Some(0.79);
        assert_eq!(decide("lessons", &s).0, Some(TaskQuality::NoAi));
        assert_eq!(decide("prefs", &s).0, Some(TaskQuality::Full));
        s.f1 = None;
        assert_eq!(
            decide("ask", &s).0,
            Some(TaskQuality::NoAi),
            "unmeasured is No AI"
        );
        s.f1 = Some(0.9);
        s.json_valid = Some(0.98);
        assert_eq!(decide("facts", &s).0, Some(TaskQuality::NoAi));
        s.json_valid = Some(1.0);
        s.quote_fidelity = Some(0.99);
        assert_eq!(decide("facts", &s).0, Some(TaskQuality::NoAi));
        let n = TaskScore {
            json_valid: Some(1.0),
            critic: Some(6.5),
            ..TaskScore::default()
        };
        assert_eq!(decide("notes", &n).0, Some(TaskQuality::Draft));
    }
}
