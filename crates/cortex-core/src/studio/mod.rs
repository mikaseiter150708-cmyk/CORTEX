//! Studio (02 §6, phase 8): one door from a **selection** (02 §2.1) to seven formats — report and
//! presentation outline (built here), audio briefing, mind map, cards, quiz and timeline (handed to
//! the Notebooks studio and to Learn of spec 15, which wins where 02 and 15 overlap, D-028).
//!
//! The flow is the spec's for every format (§6.1): resolve the selection → read its passages through
//! the person's visibility mask → make the output → keep it as `studio_outputs` with the selection,
//! the hash of its resolved refs and a version (a new run over the same selection is a new version;
//! the old one stays). Every statement of every output carries footnotes on verbatim words of the
//! record; the model path keeps only statements with a valid source and counts the rest
//! (`dropped_statements`). Before a run, [`estimate`] gives the line of 02 §2.2.
//!
//! **No AI** (the default and the only path the service has today): report as a structured extract,
//! outline, mind map, timeline, quiz (from the selection's own sentences, every wrong option checked
//! against the record, 02 test 26) and cards (Learn proposals from the selection's entries and
//! highlights). The audio briefing needs a model ([`audio::NEEDS_MODEL`], 02 test 27).
//!
//! What may leave the Mac (02 §0.3): excerpts of the selection to a model only through `llm::call`
//! (space rights, sealed categories); the script to an external voice only through
//! [`audio::check_external`]. Nothing here opens a network connection.
#![allow(
    clippy::format_push_string,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::type_complexity,
    clippy::format_collect,
    reason = "texts built up from parts, steps of the spec kept in one function, SQL rows as tuples"
)]

pub mod audio;
pub mod model;
pub mod report;
pub mod voice;

use crate::error::{Error, Result};
use crate::ids::new_id;
use crate::ledger::Ledger;
use crate::notebooks::studio::{self as nbs, Ctx, Quiz};
use crate::notebooks::text::{self, Footnote};
use crate::notebooks::{self, Passage};
use crate::recall::ask::AskModel;
use crate::recall::Destination;
use crate::selection::{self, ObjectRef, Resolved, Selection};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::Path;

/// The formats: (key, name on the tile, needs a model).
pub const FORMATS: [(&str, &str, bool); 7] = [
    ("report", "Report", false),
    ("outline", "Outline", false),
    ("audio", "Audio briefing", true),
    ("mindmap", "Mind map", false),
    ("cards", "Cards", false),
    ("quiz", "Quiz", false),
    ("timeline", "Timeline", false),
];

/// A Studio run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    /// One of [`FORMATS`].
    pub format: String,
    /// What it is made from.
    pub selection: Selection,
    /// Format options (report `length`, `attach_proof`; outline `slides`; audio [`audio::AudioOptions`];
    /// quiz `count`; cards `count`, `deck`).
    #[serde(default)]
    pub options: Value,
}

/// What a run needs besides the record.
#[derive(Default)]
pub struct Deps<'a> {
    /// A model, when one is set up (the service has none wired; tests use the fake provider).
    pub model: Option<AskModel<'a>>,
    /// The voice for the audio briefing.
    pub voice: Option<&'a dyn voice::Voice>,
    /// The TTS way out is on (an external voice may be used).
    pub tts_way_on: bool,
    /// The record's folder (audio files go to `Studio/`).
    pub home: Option<&'a Path>,
    /// The ledger, for `Attach proof`.
    pub ledger: Option<&'a Ledger<'a>>,
    /// An AI agent's slug when it asked (MCP): the selection is read with its rights, not the
    /// person's. `None`: the person.
    pub viewer: Option<&'a str>,
}

/// The selection read for a run.
pub struct Material {
    /// The resolved selection.
    pub resolved: Resolved,
    /// Its sentences.
    pub ctx: Ctx,
}

/// Lessons whose evidence lies in the selection join it as passages (the report's Lessons section).
fn related_lessons(conn: &Connection, refs: &[ObjectRef]) -> Result<Vec<(String, String)>> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut st = conn.prepare_cached(
        "SELECT DISTINCT p.object_id FROM provenance p JOIN lessons l ON l.id = p.object_id \
          WHERE p.object_type = 'lesson' AND p.record_id = ?1 AND l.status = 'active'",
    )?;
    for r in refs.iter().filter(|r| r.kind == "record").take(2_000) {
        let ids: Vec<String> = st
            .query_map([&r.id], |row| row.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        for id in ids {
            if seen.insert(id.clone()) {
                out.push(("lesson".to_string(), id));
            }
        }
    }
    Ok(out)
}

/// The visibility of `viewer` (an agent's slug), or the person's.
pub fn mask_for(conn: &Connection, viewer: Option<&str>) -> Result<crate::recall::mask::Mask> {
    match viewer {
        None => notebooks::mask(conn, Destination::Ui),
        Some(c) => crate::recall::mask::Mask::load(
            conn,
            &crate::recall::RecallRequest {
                client: c.to_string(),
                destination: None,
                channel: "mcp".into(),
                tool: "studio".into(),
                ..crate::recall::RecallRequest::default()
            },
        ),
    }
}

/// Resolve and read a selection as the person sees it.
pub fn load(conn: &Connection, sel: &Selection) -> Result<Material> {
    load_as(conn, sel, None)
}

/// Resolve and read a selection as `viewer` (an agent) or the person sees it.
pub fn load_as(conn: &Connection, sel: &Selection, viewer: Option<&str>) -> Result<Material> {
    let mask = mask_for(conn, viewer)?;
    let resolved = selection::resolve(conn, sel, &mask)?;
    let mut units: Vec<(String, String)> = resolved
        .refs
        .iter()
        .map(|r| (r.kind.clone(), r.id.clone()))
        .collect();
    let have: HashSet<(String, String)> = units.iter().cloned().collect();
    for l in related_lessons(conn, &resolved.refs)? {
        if !have.contains(&l) {
            units.push(l);
        }
    }
    let passages = notebooks::passages_for(conn, &units, &mask)?;
    let ctx = Ctx::from_passages(
        passages,
        crate::recall::owner_tz(conn),
        resolved.label.clone(),
    );
    Ok(Material { resolved, ctx })
}

/// The estimate of 02 §2.2.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Estimate {
    /// The format.
    pub format: String,
    /// What the selection is.
    pub label: String,
    /// Resolved objects.
    pub entries: usize,
    /// Passages that will be read.
    pub passages: usize,
    /// Tokens sent to a model (0 without one).
    pub input_tokens: u64,
    /// Tokens a model writes (0 without one).
    pub output_tokens: u64,
    /// Seconds, roughly.
    pub seconds: u64,
    /// `No AI · on this Mac` or the provider.
    pub target: String,
    /// Entries a model would not get (sealed categories, closed spaces).
    pub held_back: u32,
    /// The spec's sentence for a selection above 5,000 entries.
    pub large: Option<String>,
    /// The format cannot run without a model ([`audio::NEEDS_MODEL`]).
    pub needs_model: Option<String>,
    /// The one line the dialog shows.
    pub line: String,
}

fn needs_model(format: &str) -> bool {
    FORMATS.iter().any(|(k, _, m)| *k == format && *m)
}

fn check_format(format: &str) -> Result<()> {
    if FORMATS.iter().any(|(k, _, _)| *k == format) {
        Ok(())
    } else {
        Err(Error::Invalid(format!(
            "unknown format `{format}`; one of report, outline, audio, mindmap, cards, quiz, timeline"
        )))
    }
}

/// Entries the gate would hold back from a model: sealed categories, hidden, closed spaces.
fn held_back(conn: &Connection, ps: &[Passage]) -> Result<u32> {
    let mut n = 0;
    let mut st = conn.prepare_cached(
        "SELECT (r.sealed_category IS NOT NULL) OR coalesce(s.sealed, 0) = 1 \
              OR coalesce(s.ai_access, 'local_only') <> 'all' \
           FROM records r LEFT JOIN spaces s ON s.id = r.space_id WHERE r.id = ?1",
    )?;
    for p in ps.iter().filter(|p| p.unit_type == "record") {
        let held: Option<bool> = st.query_row([&p.unit_id], |r| r.get(0)).optional()?;
        if held == Some(true) {
            n += 1;
        }
    }
    Ok(n)
}

/// Estimate a run. `model` is the provider's name when a model is set up.
pub fn estimate(conn: &Connection, req: &Request, model: Option<&str>) -> Result<Estimate> {
    check_format(&req.format)?;
    let m = load(conn, &req.selection)?;
    let passages = m.ctx.ix.passages.len();
    let chars: usize = m
        .ctx
        .ix
        .passages
        .iter()
        .take(model::MAX_MATERIAL)
        .map(|p| p.text.len().min(1_500))
        .sum();
    let minutes = req
        .options
        .get("minutes")
        .and_then(Value::as_u64)
        .unwrap_or(8);
    let (input, output) = if model.is_some() {
        let out = match req.format.as_str() {
            "audio" => minutes * 150 * 2,
            "report" => 2_500,
            "outline" => 2_000,
            _ => 0,
        };
        ((chars / 4) as u64 + 800, out)
    } else {
        (0, 0)
    };
    let held = if model.is_some() {
        held_back(conn, &m.ctx.ix.passages)?
    } else {
        0
    };
    let mut seconds = 1 + (passages as u64) / 400;
    if model.is_some() {
        seconds += output / 60;
    }
    if req.format == "audio" {
        // the local voice renders about three times faster than it speaks
        seconds += minutes * 20;
    }
    let target = model.map_or_else(|| "No AI \u{b7} on this Mac".to_string(), str::to_string);
    let need =
        (needs_model(&req.format) && model.is_none()).then(|| audio::NEEDS_MODEL.to_string());
    let mut line = if model.is_some() {
        format!(
            "Uses ~{} tokens \u{b7} ~{} s \u{b7} {target}",
            short_k(input + output),
            seconds
        )
    } else {
        format!(
            "{target} \u{b7} ~{seconds} s \u{b7} {} entr{}",
            selection::thousands(m.resolved.refs.len()),
            if m.resolved.refs.len() == 1 {
                "y"
            } else {
                "ies"
            }
        )
    };
    if held > 0 {
        line.push_str(&format!(" \u{b7} {held} entries held back (sealed)"));
    }
    Ok(Estimate {
        format: req.format.clone(),
        label: m.resolved.label.clone(),
        entries: m.resolved.refs.len(),
        passages,
        input_tokens: input,
        output_tokens: output,
        seconds,
        target,
        held_back: held,
        large: m.resolved.large.clone(),
        needs_model: need,
        line,
    })
}

fn short_k(n: u64) -> String {
    if n >= 1_000 {
        format!("{}k", n.div_ceil(1_000))
    } else {
        n.to_string()
    }
}

/// A stored output.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Output {
    /// `std_…`
    pub id: String,
    /// The format.
    pub format: String,
    /// Title.
    pub title: String,
    /// The selection as given.
    pub selection: Value,
    /// Hex SHA-256 of the resolved refs.
    pub selection_hash: String,
    /// Objects it was made from.
    pub refs_count: u32,
    /// Options.
    pub options: Value,
    /// The output (shape per format).
    pub body: Value,
    /// `extractive` or `generative`.
    pub mode: String,
    /// Model that wrote it.
    pub model: Option<String>,
    /// Statements removed for lack of a source.
    pub dropped_statements: u32,
    /// 1, 2, … per selection and format.
    pub version: u32,
    /// The notebook it was handed to.
    pub notebook_id: Option<String>,
    /// The sealed entry of `Attach proof`.
    pub record_id: Option<String>,
    /// Fingerprint of that entry (short form of the ledger entry hash).
    pub fingerprint: Option<String>,
    /// The audio file, relative to the record's folder.
    pub file_path: Option<String>,
    /// `human` (the app) or `machine` (MCP, 02 §6.9).
    pub created_by: String,
    /// When.
    pub created_at: i64,
    /// Live references (02 §2.3): one per footnote, its state now.
    pub live: Vec<LiveRef>,
}

/// The state of a footnote's source now (02 §2.3).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LiveRef {
    /// Footnote number.
    pub n: usize,
    /// `live`, `amended` (a newer version exists) or `forgotten`.
    pub state: String,
    /// The tombstone line (`Forgotten on 3 Dec 2026`), or `Edited later` for an amended entry.
    pub note: Option<String>,
}

/// A row of the list.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Summary {
    /// `std_…`
    pub id: String,
    /// The format.
    pub format: String,
    /// Title.
    pub title: String,
    /// What it was made from.
    pub label: String,
    /// Objects it was made from.
    pub refs_count: u32,
    /// Version.
    pub version: u32,
    /// `extractive` or `generative`.
    pub mode: String,
    /// Statements removed.
    pub dropped_statements: u32,
    /// Footnotes.
    pub sources: u32,
    /// When.
    pub created_at: i64,
}

fn slug(title: &str, id: &str) -> String {
    let base = crate::notes::text::slug(title);
    let tail: String = id
        .chars()
        .rev()
        .take(6)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    format!(
        "{}-{}",
        if base.is_empty() { "studio" } else { &base },
        tail.to_lowercase()
    )
}

/// Wrong options of a multiple-choice question that the record says are true are replaced
/// (02 §6.5, test 26): the option is put into the question and searched for in the selection and in
/// the whole record; a sentence that holds the filled-in question's words is a hit.
fn true_in_record(conn: &Connection, ctx: &Ctx, prompt: &str, option: &str) -> Result<bool> {
    let filled = prompt.replace("_____", option);
    let want: HashSet<String> = text::stems(&filled).into_iter().collect();
    let opt: HashSet<String> = text::stems(option).into_iter().collect();
    if want.is_empty() || opt.is_empty() {
        return Ok(false);
    }
    let holds = |s: &str| {
        let have: HashSet<String> = text::stems(s).into_iter().collect();
        opt.iter().all(|w| have.contains(w))
            && want.iter().filter(|w| have.contains(*w)).count() * 10 >= want.len() * 9
    };
    if (0..ctx.ix.sents.len()).any(|s| holds(ctx.ix.text(s))) {
        return Ok(true);
    }
    let hits = crate::search::search(
        conn,
        &crate::search::Query {
            text: option.to_string(),
            limit: 50,
            ..crate::search::Query::default()
        },
    )?;
    let mut st = conn.prepare_cached("SELECT text FROM records WHERE id = ?1")?;
    for h in hits {
        let t: Option<String> = st.query_row([&h.id], |r| r.get(0)).optional()?;
        if let Some(t) = t {
            if text::split(&t).into_iter().any(|(a, b)| holds(&t[a..b])) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Replace every wrong option of the multiple-choice questions that the record says is true
/// (02 §6.5, test 26) with a topic of the selection that is not; a question without such a
/// replacement is left out. Returns how many options were replaced.
pub fn replace_true_options(conn: &Connection, ctx: &Ctx, q: &mut Quiz) -> Result<u32> {
    use crate::learn::phrase;
    // replacements are content phrases of the same kind as the answer (D-090), never a stop word
    let phrases = phrase::pool((0..ctx.ix.sents.len()).map(|s| ctx.ix.text(s)));
    let mut replaced = 0u32;
    let mut keep = Vec::new();
    for mut qq in q.questions.drain(..) {
        if qq.kind == "multiple_choice" {
            let kind = phrase::kind_of(&qq.answer);
            let pool: Vec<String> = phrases
                .iter()
                .filter(|p| Some(p.kind) == kind)
                .map(|p| p.text.clone())
                .collect();
            let mut ok = true;
            for i in 0..qq.options.len() {
                if qq.options[i] == qq.answer
                    || !true_in_record(conn, ctx, &qq.prompt, &qq.options[i])?
                {
                    continue;
                }
                let mut found = None;
                for cand in &pool {
                    let lower = cand.to_lowercase();
                    if qq.options.iter().any(|o| o.to_lowercase() == lower)
                        || qq.prompt.to_lowercase().contains(&lower)
                    {
                        continue;
                    }
                    if !true_in_record(conn, ctx, &qq.prompt, cand)? {
                        found = Some(cand.clone());
                        break;
                    }
                }
                if let Some(c) = found {
                    qq.options[i] = c;
                    replaced += 1;
                } else {
                    ok = false;
                    break;
                }
            }
            if !ok {
                continue;
            }
        }
        qq.i = keep.len();
        keep.push(qq);
    }
    q.questions = keep;
    Ok(replaced)
}

fn checked_quiz(conn: &Connection, ctx: &Ctx, count: usize) -> Result<(Quiz, u32)> {
    let mut q = nbs::quiz(ctx, "studio", count);
    let replaced = replace_true_options(conn, ctx, &mut q)?;
    q.title = format!("Quiz: {}", ctx.title);
    Ok((q, replaced))
}

/// Cards for Learn (15 A4): proposals from the selection's entries and their highlights, waiting
/// in Review until the person accepts them.
fn cards(conn: &Connection, m: &Material, options: &Value, now: i64) -> Result<Value> {
    let count = options
        .get("count")
        .and_then(Value::as_u64)
        .map_or(20, |c| usize::try_from(c).unwrap_or(20));
    if !(10..=200).contains(&count) {
        return Err(Error::Invalid("a run makes 10 to 200 cards".into()));
    }
    let deck = options
        .get("deck")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .map_or_else(
            || {
                format!(
                    "Studio::{}",
                    m.resolved
                        .label
                        .replace("::", ":")
                        .replace(['\u{201c}', '\u{201d}'], "")
                )
            },
            str::to_string,
        );
    let env = crate::learn::Env::load(conn, now, &crate::recall::owner_tz(conn))?;
    // the most central entries first, and the highlights inside the selection
    let mut sources: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for s in m.ctx.central(&m.ctx.all()) {
        let p = m.ctx.ix.passage(s);
        if p.unit_type == "record" && seen.insert(p.unit_id.clone()) {
            let hl: Vec<String> = {
                let mut st = conn.prepare_cached(
                    "SELECT id FROM highlights WHERE json_extract(anchor_json, '$.record') = ?1 ORDER BY created_at",
                )?;
                let v: Vec<String> = st
                    .query_map([&p.unit_id], |r| r.get(0))?
                    .collect::<std::result::Result<_, _>>()?;
                v
            };
            for h in hl {
                sources.push(format!("highlight:{h}"));
            }
            sources.push(format!("record:{}", p.unit_id));
        }
        if sources.len() >= count * 2 {
            break;
        }
    }
    let mut proposals = Vec::new();
    let mut merges = Vec::new();
    let mut dropped = 0usize;
    let mut seen_before = 0usize;
    for src in sources {
        if proposals.len() >= count {
            break;
        }
        let left = count - proposals.len();
        let made =
            crate::learn::suggest::make_cards(conn, &env, &src, &deck, left.min(3), true, None)?;
        dropped += made.dropped.len();
        seen_before += made.seen_before;
        merges.extend(made.merges);
        proposals.extend(made.proposals);
    }
    let text = format!(
        "{} card proposal{} in deck {deck}, waiting in Review for you to accept.",
        proposals.len(),
        if proposals.len() == 1 { "" } else { "s" }
    );
    Ok(json!({
        "deck": deck,
        "proposals": proposals,
        "merges": merges,
        "dropped": dropped,
        "seen_before": seen_before,
        "accepted": false,
        "text": text,
    }))
}

fn footnotes_of(body: &Value) -> Vec<Footnote> {
    body.get("footnotes")
        .cloned()
        .and_then(|f| serde_json::from_value(f).ok())
        .unwrap_or_default()
}

/// The ledger seq of each footnote's entry at the time of the run (for the tombstone date later).
fn seqs(conn: &Connection, footnotes: &[Footnote]) -> Result<Value> {
    let mut m = serde_json::Map::new();
    let mut st = conn.prepare_cached("SELECT ledger_seq FROM records WHERE id = ?1")?;
    for f in footnotes.iter().filter(|f| f.unit_type == "record") {
        let seq: Option<Option<i64>> = st.query_row([&f.unit_id], |r| r.get(0)).optional()?;
        if let Some(Some(s)) = seq {
            m.insert(f.n.to_string(), json!(s));
        }
    }
    Ok(Value::Object(m))
}

/// Make an output and keep it. `created_by`: `human` (the app, the CLI of the person) or `machine`.
#[allow(clippy::too_many_lines, reason = "one arm per format")]
pub fn run(
    conn: &Connection,
    req: &Request,
    deps: &Deps<'_>,
    created_by: &str,
    now: i64,
) -> Result<Output> {
    check_format(&req.format)?;
    if !matches!(created_by, "human" | "machine") {
        return Err(Error::Invalid("created_by is human or machine".into()));
    }
    let m = load_as(conn, &req.selection, deps.viewer)?;
    if m.resolved.refs.is_empty() {
        return Err(Error::Invalid(
            "The selection is empty. Choose entries, a space, a folder or a search with hits."
                .into(),
        ));
    }
    if m.ctx.ix.sents.is_empty() && req.format != "cards" {
        return Err(Error::Invalid(
            "The selection holds no text to make this from.".into(),
        ));
    }
    let id = new_id("std");
    let opts = if req.options.is_null() {
        json!({})
    } else {
        req.options.clone()
    };
    let mut mode = "extractive".to_string();
    let mut model_name: Option<String> = None;
    let mut dropped = 0u32;
    let mut file_path: Option<String> = None;
    let (title, mut body): (String, Value) = match req.format.as_str() {
        "report" => {
            let o: report::ReportOptions = serde_json::from_value(opts.clone())?;
            let mut done = None;
            if let Some(mm) = deps.model {
                if let Ok((r, a)) = report::generative(conn, &m.ctx, o.length, mm)? {
                    dropped = a.dropped;
                    model_name = Some(a.model);
                    mode = "generative".into();
                    done = Some(r);
                }
            }
            let r = done.unwrap_or_else(|| report::extractive(conn, &m.ctx, o.length));
            (r.title.clone(), serde_json::to_value(r)?)
        }
        "outline" => {
            let max = opts
                .get("slides")
                .and_then(Value::as_u64)
                .map_or(12, |n| usize::try_from(n).unwrap_or(12));
            if !(5..=25).contains(&max) {
                return Err(Error::Invalid("an outline has 5 to 25 slides".into()));
            }
            let mut done = None;
            if let Some(mm) = deps.model {
                if let Ok((o, a)) = report::outline_generative(conn, &m.ctx, max, mm)? {
                    dropped = a.dropped;
                    model_name = Some(a.model);
                    mode = "generative".into();
                    done = Some(o);
                }
            }
            let o = done.unwrap_or_else(|| report::outline_extractive(conn, &m.ctx, max));
            (o.title.clone(), serde_json::to_value(o)?)
        }
        "mindmap" => {
            let mut done = None;
            if let Some(mm) = deps.model {
                if let Ok((map, made)) = crate::notebooks::model::mindmap(conn, &m.ctx, mm)? {
                    model_name.clone_from(&made.model);
                    mode = "generative".into();
                    done = Some(map);
                }
            }
            let map = done.unwrap_or_else(|| nbs::mindmap(&m.ctx));
            (
                format!("Mind map: {}", m.resolved.label),
                serde_json::to_value(map)?,
            )
        }
        "timeline" => {
            let d = nbs::timeline(&m.ctx);
            (d.title.clone(), serde_json::to_value(d)?)
        }
        "quiz" => {
            let count = opts
                .get("count")
                .and_then(Value::as_u64)
                .map_or(10, |n| usize::try_from(n).unwrap_or(10));
            if !(5..=50).contains(&count) {
                return Err(Error::Invalid("a quiz has 5 to 50 questions".into()));
            }
            let mut done = None;
            if let Some(mm) = deps.model {
                if let Ok((q, made)) = crate::notebooks::model::quiz(conn, &m.ctx, count, mm)? {
                    model_name.clone_from(&made.model);
                    mode = "generative".into();
                    done = Some((q, 0));
                }
            }
            let (q, replaced) = match done {
                Some(x) => x,
                None => checked_quiz(conn, &m.ctx, count)?,
            };
            if q.questions.is_empty() {
                return Err(Error::Invalid(
                    "The selection holds too little for a quiz.".into(),
                ));
            }
            let mut v = serde_json::to_value(&q)?;
            v["replaced_options"] = json!(replaced);
            v["attempts"] = json!([]);
            (q.title.clone(), v)
        }
        "cards" => {
            let v = cards(conn, &m, &opts, now)?;
            (format!("Cards: {}", m.resolved.label), v)
        }
        "audio" => {
            let o: audio::AudioOptions = serde_json::from_value(opts.clone())?;
            o.check()?;
            let Some(mm) = deps.model else {
                return Err(Error::Invalid(audio::NEEDS_MODEL.into()));
            };
            let voice = deps.voice;
            if let Some(v) = voice {
                if v.is_external() {
                    audio::check_external(conn, &m.ctx, deps.tts_way_on)?;
                }
            }
            let (mut b, a) = match audio::script(conn, &m.ctx, &o, mm)? {
                Ok(x) => x,
                Err(why) => {
                    return Err(Error::Invalid(format!(
                        "The model could not write the briefing: {why}"
                    )))
                }
            };
            dropped = a.dropped;
            model_name = Some(a.model);
            mode = "generative".into();
            if let (Some(v), Some(home)) = (voice, deps.home) {
                audio::render(&mut b, v, home, &slug(&m.resolved.label, &id))?;
                file_path.clone_from(&b.file);
            }
            (b.title.clone(), serde_json::to_value(b)?)
        }
        _ => unreachable!("checked above"),
    };
    let foot = footnotes_of(&body);
    body["seqs"] = seqs(conn, &foot)?;
    body["label"] = json!(m.resolved.label);
    if let Some(l) = &m.resolved.large {
        body["large"] = json!(l);
    }
    let version: u32 = conn.query_row(
        "SELECT coalesce(max(version), 0) + 1 FROM studio_outputs WHERE selection_hash = ?1 AND format = ?2",
        params![m.resolved.hash, req.format],
        |r| r.get(0),
    )?;
    conn.execute(
        "INSERT INTO studio_outputs(id, format, title, selection_json, selection_hash, refs_count, options_json, \
           body_json, mode, model, dropped_statements, version, file_path, created_by, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        params![
            id,
            req.format,
            title,
            serde_json::to_string(&req.selection)?,
            m.resolved.hash,
            i64::try_from(m.resolved.refs.len()).unwrap_or(0),
            opts.to_string(),
            body.to_string(),
            mode,
            model_name,
            dropped,
            version,
            file_path,
            created_by,
            now
        ],
    )?;
    if req.format == "report" && opts.get("attach_proof").and_then(Value::as_bool) == Some(true) {
        let Some(ledger) = deps.ledger else {
            return Err(Error::Invalid("Attach proof needs the ledger".into()));
        };
        attach_proof(conn, ledger, &id, now)?;
    }
    get(conn, &id)
}

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<(Output, String)> {
    let parse = |s: String| serde_json::from_str::<Value>(&s).unwrap_or(Value::Null);
    Ok((
        Output {
            id: r.get(0)?,
            format: r.get(1)?,
            title: r.get(2)?,
            selection: parse(r.get(3)?),
            selection_hash: r.get(4)?,
            refs_count: r.get(5)?,
            options: parse(r.get(6)?),
            body: parse(r.get(7)?),
            mode: r.get(8)?,
            model: r.get(9)?,
            dropped_statements: r.get(10)?,
            version: r.get(11)?,
            notebook_id: r.get(12)?,
            record_id: r.get(13)?,
            fingerprint: None,
            file_path: r.get(14)?,
            created_by: r.get(15)?,
            created_at: r.get(16)?,
            live: Vec::new(),
        },
        String::new(),
    ))
}

const COLS: &str = "id, format, title, selection_json, selection_hash, refs_count, options_json, body_json, mode, \
  model, dropped_statements, version, notebook_id, record_id, file_path, created_by, created_at";

fn day(conn: &Connection, ms: i64) -> String {
    crate::recall::ask::long_date(ms, &crate::recall::owner_tz(conn), false)
}

/// One output with its live references (02 §2.3).
pub fn get(conn: &Connection, id: &str) -> Result<Output> {
    let (mut o, _) = conn
        .query_row(
            &format!("SELECT {COLS} FROM studio_outputs WHERE id = ?1"),
            [id],
            row,
        )
        .optional()?
        .ok_or_else(|| Error::NotFound(format!("studio output {id}")))?;
    let seqs = o.body.get("seqs").cloned().unwrap_or(Value::Null);
    let mut cur = conn.prepare_cached("SELECT is_current FROM records WHERE id = ?1")?;
    for f in footnotes_of(&o.body) {
        let (state, note) = match f.unit_type.as_str() {
            "record" => match cur
                .query_row([&f.unit_id], |r| r.get::<_, i64>(0))
                .optional()?
            {
                Some(1) => ("live", None),
                Some(_) => ("amended", Some("Edited later".to_string())),
                None => {
                    let at: Option<i64> = seqs
                        .get(f.n.to_string())
                        .and_then(Value::as_i64)
                        .and_then(|s| {
                            conn.query_row(
                                "SELECT forgotten_at FROM ledger_entries WHERE seq = ?1",
                                [s],
                                |r| r.get(0),
                            )
                            .ok()
                            .flatten()
                        });
                    (
                        "forgotten",
                        Some(at.map_or_else(
                            || "Forgotten".to_string(),
                            |t| format!("Forgotten on {}", day(conn, t)),
                        )),
                    )
                }
            },
            "note" | "lesson" => {
                let table = if f.unit_type == "note" {
                    "notes"
                } else {
                    "lessons"
                };
                let ok = conn
                    .query_row(
                        &format!("SELECT 1 FROM {table} WHERE id = ?1"),
                        [&f.unit_id],
                        |_| Ok(()),
                    )
                    .optional()?
                    .is_some();
                if ok {
                    ("live", None)
                } else {
                    ("forgotten", Some("Forgotten".to_string()))
                }
            }
            _ => ("live", None),
        };
        o.live.push(LiveRef {
            n: f.n,
            state: state.into(),
            note,
        });
    }
    if let Some(rec) = &o.record_id {
        o.fingerprint = conn
            .query_row(
                "SELECT l.entry_hash FROM records r JOIN ledger_entries l ON l.seq = r.ledger_seq WHERE r.id = ?1",
                [rec],
                |r| r.get::<_, Vec<u8>>(0),
            )
            .optional()?
            .map(|h| fingerprint(&h));
    }
    Ok(o)
}

/// The short fingerprint of a ledger entry hash (`3f9a c02d 71b8 e44e`).
#[must_use]
pub fn fingerprint(hash: &[u8]) -> String {
    let h = hex::encode(hash);
    h.chars()
        .take(16)
        .collect::<Vec<_>>()
        .chunks(4)
        .map(|c| c.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The outputs, newest first.
pub fn list(conn: &Connection, limit: usize) -> Result<Vec<Summary>> {
    let mut st = conn.prepare(&format!(
        "SELECT {COLS} FROM studio_outputs ORDER BY created_at DESC, id DESC LIMIT ?1"
    ))?;
    let rows = st.query_map([i64::try_from(limit.clamp(1, 500)).unwrap_or(100)], row)?;
    let mut out = Vec::new();
    for r in rows {
        let (o, _) = r?;
        out.push(Summary {
            label: o.body["label"].as_str().unwrap_or_default().to_string(),
            sources: u32::try_from(footnotes_of(&o.body).len()).unwrap_or(0),
            id: o.id,
            format: o.format,
            title: o.title,
            refs_count: o.refs_count,
            version: o.version,
            mode: o.mode,
            dropped_statements: o.dropped_statements,
            created_at: o.created_at,
        });
    }
    Ok(out)
}

/// Delete an output (its audio file stays for the person to move or delete).
pub fn delete(conn: &Connection, id: &str) -> Result<()> {
    if conn.execute("DELETE FROM studio_outputs WHERE id = ?1", [id])? == 0 {
        return Err(Error::NotFound(format!("studio output {id}")));
    }
    Ok(())
}

/// Hand the selection to Notebooks (15 B): a notebook whose sources are the output's selection (at
/// most 500, the most relevant first), so chat, audio overview, mind-map questions and quiz grading
/// continue there.
pub fn to_notebook(conn: &Connection, id: &str, now: i64) -> Result<notebooks::Notebook> {
    let o = get(conn, id)?;
    if let Some(nb) = &o.notebook_id {
        if let Ok(n) = notebooks::get(conn, nb) {
            return Ok(n);
        }
    }
    let sel: Selection = serde_json::from_value(o.selection.clone())?;
    let mask = notebooks::mask(conn, Destination::Ui)?;
    let r = selection::resolve(conn, &sel, &mask)?;
    let title: String = r.label.chars().take(notebooks::MAX_TITLE).collect();
    let nb = notebooks::create(conn, &title, Some("Made in Studio from a selection."), now)?;
    for x in r.refs.iter().take(notebooks::MAX_SOURCES) {
        let ty = match x.kind.as_str() {
            "record" | "conversation" | "note" | "lesson" => x.kind.as_str(),
            _ => continue,
        };
        let _ = notebooks::add_source(conn, &nb.id, Some(ty), &x.id, now);
    }
    conn.execute(
        "UPDATE studio_outputs SET notebook_id = ?2 WHERE id = ?1",
        params![id, nb.id],
    )?;
    notebooks::get(conn, &nb.id)
}

/// `Attach proof` (02 §6.7): the report's Markdown is sealed as an entry of CORTEX itself
/// (`author = machine`, actor `cortex:studio`); its fingerprint goes into the footer. Must run inside
/// `BEGIN IMMEDIATE`.
pub fn attach_proof(conn: &Connection, ledger: &Ledger<'_>, id: &str, now: i64) -> Result<String> {
    let o = get(conn, id)?;
    if o.format != "report" {
        return Err(Error::Invalid("only a report can be sealed".into()));
    }
    if let Some(r) = o.record_id {
        return Ok(r);
    }
    let r: report::Report = serde_json::from_value(o.body.clone())?;
    let md = report::report_markdown(&r, &day(conn, now), None);
    let src = crate::record::ensure_source(conn, "cortex_note", "CORTEX", None, now)?;
    let msg = crate::ingest::NormMessage {
        external_id: id.to_string(),
        speaker: "machine".into(),
        author: "machine".into(),
        display_name: Some("CORTEX Studio".into()),
        text: md,
        meta: json!({"studio_output": id, "actor": "cortex:studio"}),
        is_file: true,
        ..crate::ingest::NormMessage::default()
    };
    let conv = crate::ingest::NormConversation {
        external_id: "studio-reports".into(),
        title: Some("Studio reports".into()),
        ..crate::ingest::NormConversation::default()
    };
    let st = crate::ingest::store_batch(
        conn,
        ledger,
        &src,
        "cortex_note",
        "capture",
        &conv,
        &[msg],
        crate::ingest::Capture::Import,
    )?;
    let rec = st
        .ids
        .first()
        .cloned()
        .ok_or_else(|| Error::Invalid("the report could not be sealed".into()))?;
    conn.execute(
        "UPDATE studio_outputs SET record_id = ?2 WHERE id = ?1",
        params![id, rec],
    )?;
    Ok(rec)
}

/// The output as Markdown (report, outline; the audio transcript; a timeline's lines).
pub fn markdown(conn: &Connection, id: &str) -> Result<String> {
    let o = get(conn, id)?;
    let date = day(conn, o.created_at);
    Ok(match o.format.as_str() {
        "report" => {
            let r: report::Report = serde_json::from_value(o.body)?;
            report::report_markdown(&r, &date, o.fingerprint.as_deref())
        }
        "outline" => {
            let x: report::Outline = serde_json::from_value(o.body)?;
            report::outline_markdown(&x)
        }
        "audio" => {
            let b: audio::Briefing = serde_json::from_value(o.body)?;
            audio::transcript(&b)
        }
        _ => {
            return Err(Error::Invalid(format!(
                "{} is shown in the app; Markdown is for reports, outlines and audio transcripts",
                o.format
            )))
        }
    })
}

/// Grade a quiz attempt (02 §6.5, 15 test 23): each answer with its source; the attempt is kept in
/// the output (`attempts`).
pub fn grade(conn: &Connection, id: &str, answers: &[String], now: i64) -> Result<Value> {
    let o = get(conn, id)?;
    if o.format != "quiz" {
        return Err(Error::Invalid("this output is not a quiz".into()));
    }
    let q: Quiz = serde_json::from_value(o.body.clone())?;
    if answers.len() != q.questions.len() {
        return Err(Error::Invalid(format!(
            "the quiz has {} questions",
            q.questions.len()
        )));
    }
    let mut results = Vec::new();
    let mut score = 0u32;
    for (qq, given) in q.questions.iter().zip(answers) {
        // an empty answer is not graded: it is "not answered", never right (phase-8 critic P3)
        let answered = !given.trim().is_empty();
        let correct = if !answered {
            false
        } else if qq.kind == "multiple_choice" {
            given.trim().eq_ignore_ascii_case(qq.answer.trim())
        } else {
            let want: HashSet<String> = text::stems(&qq.answer).into_iter().collect();
            let have: HashSet<String> = text::stems(given).into_iter().collect();
            let hit = want.iter().filter(|w| have.contains(*w)).count();
            !want.is_empty() && hit * 10 >= want.len() * 6
        };
        score += u32::from(correct);
        let source = qq
            .refs
            .first()
            .and_then(|r| q.footnotes.iter().find(|f| f.n == *r))
            .cloned();
        results.push(json!({
            "i": qq.i, "given": given, "answered": answered, "correct": correct, "expected": qq.answer,
            "graded_by": if qq.kind == "multiple_choice" { "choice" } else { "words" },
            "source": source,
        }));
    }
    let total = u32::try_from(q.questions.len()).unwrap_or(0);
    let pct = (score * 100 + total / 2).checked_div(total).unwrap_or(0);
    let attempt = json!({
        "id": new_id("qza"), "score": score, "total": total,
        "summary": format!("{score} / {total} \u{b7} {pct} %"),
        "results": results, "created_at": now,
    });
    let mut body = o.body;
    if let Some(a) = body.get_mut("attempts").and_then(Value::as_array_mut) {
        a.push(attempt.clone());
    } else {
        body["attempts"] = json!([attempt.clone()]);
    }
    conn.execute(
        "UPDATE studio_outputs SET body_json = ?2 WHERE id = ?1",
        params![id, body.to_string()],
    )?;
    Ok(attempt)
}
