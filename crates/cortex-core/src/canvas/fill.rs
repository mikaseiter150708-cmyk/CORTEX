//! "Fill from question" (02 §3.3): "Lay out everything about project X as cards, by phase".
//!
//! 1. The question names a project (or a selection is given, 02 §2.1); otherwise its words are a
//!    search. The selection resolves to notes, decisions, lessons, directions, dead ends and the most
//!    central entries — at most [`MAX_CARDS`] cards.
//! 2. Phases come from the project's life line: more than 14 days without anything new starts a new
//!    phase. When the person has chosen a model (D-081), the model **names** the phases from the
//!    cards' titles and excerpts, through `llm::call` and all its gates; each name must carry a quote
//!    that stands in a card of its own phase, else the rules' name stays. Without a model the proposal
//!    says so: "Laid out by rules — no model ran".
//! 3. The preview is stored, not drawn into the file: the app shows ghost cards with `Keep all` /
//!    `Keep selected` / `Discard`.
//! 4. Kept cards, frames and arrows carry `created_by = ai` and the fill's id; the banner says
//!    `Your AI laid out 48 cards in 4 phases · Undo` when a model named the phases, else
//!    `Laid out by rules: 48 cards in 4 phases · Undo`, and `Undo` removes exactly them.

use super::format::{self, Edge, Node};
use super::{free_spot, info, load_doc, store, CARD_W};
use crate::error::{Error, Result};
use crate::ids::new_id;
use crate::superset::{self, ObjectRef, Selection};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Most cards one fill lays out (02 §3.3).
pub const MAX_CARDS: usize = 60;
/// A pause longer than this starts a new phase (02 §3.3).
pub const PHASE_GAP_MS: i64 = 14 * 86_400_000;

const STOP: [&str; 40] = [
    "lay",
    "out",
    "everything",
    "all",
    "about",
    "the",
    "a",
    "an",
    "as",
    "cards",
    "card",
    "by",
    "phase",
    "phases",
    "sorted",
    "sort",
    "of",
    "and",
    "on",
    "to",
    "in",
    "for",
    "from",
    "with",
    "board",
    "show",
    "me",
    "my",
    "what",
    "is",
    "lege",
    "alles",
    "zu",
    "als",
    "karten",
    "nach",
    "sortiert",
    "und",
    "project",
    "projekt",
];

/// Split dated items into phases: `(label, items)`; a gap over 14 days starts the next phase.
#[must_use]
pub fn phases(items: &[(usize, Option<i64>)]) -> Vec<(String, Vec<usize>)> {
    let mut dated: Vec<(usize, i64)> = items
        .iter()
        .filter_map(|(k, a)| a.map(|a| (*k, a)))
        .collect();
    dated.sort_by_key(|x| (x.1, x.0));
    let mut out: Vec<(i64, i64, Vec<usize>)> = Vec::new();
    for (k, at) in dated {
        match out.last_mut() {
            Some((_, last, ks)) if at - *last <= PHASE_GAP_MS => {
                ks.push(k);
                *last = at;
            }
            _ => out.push((at, at, vec![k])),
        }
    }
    let month = |ms: i64| {
        jiff::Timestamp::from_millisecond(ms)
            .map(|t| t.strftime("%b %Y").to_string())
            .unwrap_or_default()
    };
    let mut v: Vec<(String, Vec<usize>)> = out
        .into_iter()
        .enumerate()
        .map(|(i, (a, b, ks))| {
            let span = if month(a) == month(b) {
                month(a)
            } else {
                format!("{} – {}", month(a), month(b))
            };
            (format!("Phase {} · {span}", i + 1), ks)
        })
        .collect();
    let undated: Vec<usize> = items
        .iter()
        .filter(|(_, a)| a.is_none())
        .map(|(k, _)| *k)
        .collect();
    if !undated.is_empty() {
        v.push(("No date".into(), undated));
    }
    v
}

/// The selection a question stands for: a project it names, else a search for its words.
pub fn selection_for(conn: &Connection, question: &str) -> Result<Selection> {
    let q = question.to_lowercase();
    let mut st = conn.prepare("SELECT id, name FROM projects ORDER BY length(name) DESC")?;
    let projects: Vec<(String, String)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<std::result::Result<_, _>>()?;
    for (id, name) in projects {
        let n = name.to_lowercase();
        if n.chars().count() >= 3 && q.contains(&n) {
            return Ok(Selection::Project { project_id: id });
        }
    }
    let words: Vec<String> = q
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() > 2 && !STOP.contains(w))
        .map(str::to_string)
        .collect();
    if words.is_empty() {
        return Err(Error::Invalid(
            "name a project or a topic, e.g. \"Lay out everything about Fog Atlas by phase\""
                .into(),
        ));
    }
    Ok(Selection::Search {
        query: words.join(" "),
    })
}

/// A card of a preview.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Ghost {
    /// Node id it gets when kept.
    pub key: String,
    /// The object.
    #[serde(rename = "ref")]
    pub object: ObjectRef,
    /// Its current state.
    pub live: superset::Live,
    /// Position.
    pub x: f64,
    /// Position.
    pub y: f64,
    /// Size.
    pub width: f64,
    /// Size.
    pub height: f64,
    /// The phase frame it sits in.
    pub group: String,
}

/// A preview of a fill.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Proposal {
    /// `cfl_…`
    pub fill_id: String,
    /// The question.
    pub question: String,
    /// What it resolved to (02 §2.1).
    pub selection: Selection,
    /// SHA-256 of the resolved references.
    pub selection_hash: String,
    /// Objects found before the cap.
    pub found: usize,
    /// The cards.
    pub cards: Vec<Ghost>,
    /// The phase frames `{key, label, x, y, width, height}`.
    pub groups: Vec<Value>,
    /// Arrows between cards whose objects are linked in the record `{key, from, to, rel}`.
    pub arrows: Vec<Value>,
    /// `48 cards in 4 phases`.
    pub text: String,
    /// What a model would be given, had one been chosen (02 §0.3): `{would_send, held_back}`.
    pub model: Value,
}

/// Make a preview (nothing is drawn into the board yet), laid out by rules.
pub fn preview(
    conn: &Connection,
    vault: &Path,
    canvas_id: &str,
    question: &str,
    selection: Option<Selection>,
    created_by: &str,
    now: i64,
) -> Result<Proposal> {
    preview_with(
        conn, vault, canvas_id, question, selection, created_by, now, None, None,
    )
}

/// How a fill was made, kept in the proposal (`made`): `{by: "model"|"rules", model?, note}`.
/// What makes two cards the same for Fill: their type, title and words, case and spacing aside
/// (two notes with the same body but their own titles stay two cards).
fn same_words(l: &superset::Live) -> String {
    let w = |s: &str| {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    format!("{}\u{1f}{}\u{1f}{}", l.kind, w(&l.title), w(&l.excerpt))
}

fn made(by_model: Option<(&str, usize)>, why: Option<&str>) -> Value {
    match by_model {
        Some((m, named)) => json!({"by": "model", "model": m,
            "note": format!("Cards placed by their dates; {named} phase name{} written by {m} from the cards.",
                if named == 1 { "" } else { "s" })}),
        None => json!({"by": "rules", "note": match why {
            Some(w) if !w.is_empty() => format!("Laid out by rules \u{2014} no model ran ({w})."),
            _ => "Laid out by rules \u{2014} no model ran.".into(),
        }}),
    }
}

/// Material items of one naming call (the built-in model reads 8,192 tokens).
const NAME_ITEMS: usize = 14;

/// Ask the model to name the phases (D-081): it sees each phase's first cards (title and excerpt),
/// and every name must quote a card of its own phase. `Ok(Err(reason))`: refused or nothing usable.
fn name_phases(
    conn: &Connection,
    objects: &[(ObjectRef, superset::Live)],
    groups_of: &[(String, Vec<usize>)],
    m: crate::recall::ask::AskModel<'_>,
) -> Result<std::result::Result<(Vec<Option<String>>, String), String>> {
    use crate::llm::call::{CallSpec, Mixing, Outcome};
    use crate::llm::mode::AiAccess;
    use crate::llm::payload::SourceRecord;
    let dated: Vec<usize> = (0..groups_of.len())
        .filter(|g| groups_of[*g].0 != "No date")
        .collect();
    if dated.is_empty() {
        return Ok(Err("no dated cards to name".into()));
    }
    let per = (NAME_ITEMS / dated.len()).clamp(1, 4);
    let mut records = Vec::new();
    let mut phase_of = Vec::new();
    for (pi, g) in dated.iter().enumerate() {
        for k in groups_of[*g].1.iter().take(per) {
            let (o, l) = &objects[*k];
            let line = format!(
                "[{}] Phase {} \u{b7} {} \u{2014} {}",
                records.len() + 1,
                pi + 1,
                l.title.replace('"', "'"),
                l.excerpt
                    .chars()
                    .take(240)
                    .collect::<String>()
                    .replace('"', "'")
            );
            let rec = if o.kind == "record" {
                SourceRecord::load(conn, &[o.id.as_str()], AiAccess::LocalOnly)?
                    .pop()
                    .map(|mut r| {
                        r.text.clone_from(&line);
                        r
                    })
            } else {
                None
            };
            records.push(rec.unwrap_or_else(|| {
                SourceRecord::derived(&o.id, "other", &line, AiAccess::LocalOnly)
            }));
            phase_of.push(pi);
        }
    }
    let schema = json!({"type": "object", "additionalProperties": false, "required": ["phases"],
    "properties": {"phases": {"type": "array", "maxItems": dated.len(), "items": {
        "type": "object", "additionalProperties": false, "required": ["phase", "name", "evidence"],
        "properties": {
            "phase": {"type": "integer", "minimum": 1, "maximum": dated.len()},
            "name": {"type": "string", "minLength": 3, "maxLength": 48},
            "evidence": crate::notebooks::model::evidence_schema(1, 2)
        }}}}});
    let system = "You name the phases of a project for a board of cards. Each phase is a stretch of time; \
        its cards are given below. Give every phase a short name of two to five plain words that says \
        what the work of that phase was about, taken from its cards. Never invent: every name quotes a \
        card of its own phase as evidence.";
    let task = format!(
        "Name each of the {} phases. Answer as JSON: {{\"phases\": [{{\"phase\": 1, \"name\": \"…\", \"evidence\": [{{\"r\": \"r1\", \"quote\": \"…\"}}]}}]}}.",
        dated.len()
    );
    let mut spec = CallSpec::new(
        "canvas_fill_phases",
        "canvas_fill.v1",
        "canvas_fill.v1",
        system,
        &schema,
        &records,
    );
    spec.context = Some("Material item [n] is the record with handle rn. Every evidence object names one record by its handle in `r` and copies a short quote (8 to 200 characters) verbatim from that record's text.");
    spec.task = &task;
    spec.temperature = 0.2;
    spec.max_tokens = 400;
    spec.max_input_tokens = 6_000;
    spec.mixing = Mixing::Filter;
    let res = match m.llm.call(&spec, &m.route)? {
        Outcome::Refused(r) => return Ok(Err(r.to_string())),
        Outcome::Answered(r) => r,
    };
    let Some(part) = res.parts.into_iter().next() else {
        return Ok(Err("the model gave no usable answer".into()));
    };
    let idx: HashMap<&str, usize> = records
        .iter()
        .enumerate()
        .map(|(i, r)| (r.id.as_str(), i))
        .collect();
    let handle_phase: HashMap<String, usize> = part
        .handles
        .iter()
        .filter_map(|(h, id)| Some((h.clone(), phase_of[*idx.get(id.as_str())?])))
        .collect();
    let mut names: Vec<Option<String>> = vec![None; groups_of.len()];
    for p in part.value["phases"].as_array().into_iter().flatten() {
        let Some(n) = p["phase"].as_u64().and_then(|n| usize::try_from(n).ok()) else {
            continue;
        };
        let name = p["name"].as_str().unwrap_or("").trim();
        // a name stands only with a kept quote from a card of its own phase
        let backed = p["evidence"].as_array().into_iter().flatten().any(|e| {
            e["r"]
                .as_str()
                .and_then(|r| handle_phase.get(r))
                .is_some_and(|ph| *ph + 1 == n)
        });
        if n >= 1 && n <= dated.len() && backed && !name.is_empty() {
            names[dated[n - 1]] = Some(name.to_string());
        }
    }
    if names.iter().all(Option::is_none) {
        return Ok(Err("no phase name had a matching quote".into()));
    }
    Ok(Ok((names, part.model)))
}

/// [`preview`] with the person's model (D-081): it names the phases; `why_not` is the reason a
/// model that exists did not run (it waits for memory, battery or calm).
#[allow(clippy::too_many_arguments, reason = "the parts of one request")]
pub fn preview_with(
    conn: &Connection,
    vault: &Path,
    canvas_id: &str,
    question: &str,
    selection: Option<Selection>,
    created_by: &str,
    now: i64,
    model: Option<crate::recall::ask::AskModel<'_>>,
    why_not: Option<&str>,
) -> Result<Proposal> {
    let (_, doc, _) = load_doc(conn, vault, canvas_id)?;
    let question = question.trim();
    if question.chars().count() > 2_000 {
        return Err(Error::Invalid(
            "a question is at most 2,000 characters".into(),
        ));
    }
    let selection = match selection {
        Some(s) => s,
        None => selection_for(conn, question)?,
    };
    let resolved = superset::resolve(conn, &selection)?;
    let on_board: HashSet<(String, String)> = {
        let mut st = conn.prepare("SELECT object_type, object_id FROM canvas_cards WHERE canvas_id = ?1 AND object_id IS NOT NULL")?;
        let r = st.query_map([canvas_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        r.collect::<std::result::Result<_, _>>()?
    };
    let mut objects = Vec::new();
    // the same words said again (a repeated dialogue, a pasted line) become one card, not five
    let mut words: HashSet<String> = HashSet::new();
    for r in &resolved.refs {
        if objects.len() >= MAX_CARDS {
            break;
        }
        if on_board.contains(&(r.kind.clone(), r.id.clone())) {
            continue;
        }
        let l = superset::live(conn, r, None)?;
        if l.tombstone.is_none() && words.insert(same_words(&l)) {
            objects.push((r.clone(), l));
        }
    }
    let dated: Vec<(usize, Option<i64>)> = objects
        .iter()
        .enumerate()
        .map(|(i, (_, l))| (i, l.at))
        .collect();
    let mut groups_of = phases(&dated);
    // the model names the phases; the dates still place the cards
    let mut made_v = made(None, why_not.or(Some("no model chosen")));
    if let Some(m) = model {
        match name_phases(conn, &objects, &groups_of, m)? {
            Ok((names, model_name)) => {
                let mut named = 0;
                for (g, n) in groups_of.iter_mut().zip(names) {
                    if let Some(n) = n {
                        // "Phase 2 · Mar – Apr 2026" → "Phase 2 · Clocks and conflicts · Mar – Apr 2026"
                        if let Some((head, span)) = g.0.split_once(" \u{b7} ") {
                            g.0 = format!("{head} \u{b7} {n} \u{b7} {span}");
                        }
                        named += 1;
                    }
                }
                made_v = made(Some((&model_name, named)), None);
            }
            Err(why) => made_v = made(None, Some(&why)),
        }
    }
    let (x0, y0) = free_spot(&doc);
    let mut x = x0 + 80.0;
    let mut cards = Vec::new();
    let mut groups = Vec::new();
    for (label, ks) in &groups_of {
        let cols = if ks.len() > 10 {
            3
        } else if ks.len() > 4 {
            2
        } else {
            1
        };
        let gkey = format::new_key();
        for (j, k) in ks.iter().enumerate() {
            let (o, l) = &objects[*k];
            cards.push(Ghost {
                key: format::new_key(),
                object: o.clone(),
                live: l.clone(),
                x: x + (j % cols) as f64 * (CARD_W + 30.0),
                y: y0 + (j / cols) as f64 * 170.0,
                width: CARD_W,
                height: 140.0,
                group: gkey.clone(),
            });
        }
        let rows = ks.len().div_ceil(cols);
        groups.push(json!({
            "key": gkey, "label": label, "x": x - 40.0, "y": y0 - 60.0,
            "width": cols as f64 * (CARD_W + 30.0) + 50.0, "height": rows as f64 * 170.0 + 70.0,
        }));
        x += cols as f64 * (CARD_W + 30.0) + 140.0;
    }
    let by_obj: HashMap<(String, String), String> = cards
        .iter()
        .map(|c| ((c.object.kind.clone(), c.object.id.clone()), c.key.clone()))
        .collect();
    let mut arrows = Vec::new();
    {
        let mut st = conn.prepare_cached(
            "SELECT to_type, to_id, rel FROM links WHERE from_type = ?1 AND from_id = ?2 LIMIT 50",
        )?;
        for c in &cards {
            let rows: Vec<(String, String, String)> = st
                .query_map(params![c.object.kind, c.object.id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })?
                .collect::<std::result::Result<_, _>>()?;
            for (tt, ti, rel) in rows {
                if let Some(to) = by_obj.get(&(tt, ti)) {
                    if *to != c.key {
                        arrows.push(
                            json!({"key": format::new_key(), "from": c.key, "to": to, "rel": rel}),
                        );
                    }
                }
            }
        }
    }
    let refs: Vec<ObjectRef> = cards.iter().map(|c| c.object.clone()).collect();
    let payload = superset::for_model(conn, &refs, MAX_CARDS, superset::EXCERPT)?;
    let n_phases = groups_of.iter().filter(|(l, _)| l != "No date").count();
    let text = format!(
        "{} card{} in {} phase{}",
        cards.len(),
        if cards.len() == 1 { "" } else { "s" },
        n_phases,
        if n_phases == 1 { "" } else { "s" }
    );
    let id = new_id("cfl");
    let proposal = Proposal {
        fill_id: id.clone(),
        question: question.to_string(),
        selection: selection.clone(),
        selection_hash: resolved.hash.clone(),
        found: resolved.total,
        cards,
        groups,
        arrows,
        text,
        model: json!({"would_send": payload.items.len(), "held_back": payload.held_back,
            "wired": true, "made": made_v}),
    };
    let h = hex::decode(&resolved.hash).unwrap_or_default();
    conn.execute(
        "INSERT INTO canvas_fills(id, canvas_id, question, selection_json, selection_hash, proposal_json, created_by, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![id, canvas_id, question, serde_json::to_string(&selection)?, h, serde_json::to_string(&proposal)?, created_by, now],
    )?;
    Ok(proposal)
}

fn proposal(conn: &Connection, canvas_id: &str, fill_id: &str) -> Result<(Proposal, String)> {
    let (p, status): (String, String) = conn
        .query_row(
            "SELECT proposal_json, status FROM canvas_fills WHERE id = ?1 AND canvas_id = ?2",
            params![fill_id, canvas_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| Error::NotFound(fill_id.to_string()))?;
    let v: Value = serde_json::from_str(&p)?;
    let selection: Selection = serde_json::from_value(v["selection"].clone())?;
    let cards: Vec<Ghost> = v["cards"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|c| {
                    Some(Ghost {
                        key: c["key"].as_str()?.to_string(),
                        object: serde_json::from_value(c["ref"].clone()).ok()?,
                        live: superset::Live {
                            kind: c["live"]["type"].as_str()?.to_string(),
                            id: c["live"]["id"].as_str()?.to_string(),
                            title: c["live"]["title"].as_str().unwrap_or("").to_string(),
                            excerpt: c["live"]["excerpt"].as_str().unwrap_or("").to_string(),
                            at: c["live"]["at"].as_i64(),
                            author: c["live"]["author"].as_str().map(str::to_string),
                            verified: c["live"]["verified"].as_bool().unwrap_or(false),
                            tombstone: None,
                            version: c["live"]["version"].as_i64().unwrap_or(1),
                        },
                        x: c["x"].as_f64()?,
                        y: c["y"].as_f64()?,
                        width: c["width"].as_f64()?,
                        height: c["height"].as_f64()?,
                        group: c["group"].as_str()?.to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok((
        Proposal {
            fill_id: fill_id.to_string(),
            question: v["question"].as_str().unwrap_or("").to_string(),
            selection,
            selection_hash: v["selection_hash"].as_str().unwrap_or("").to_string(),
            found: v["found"].as_u64().unwrap_or(0) as usize,
            cards,
            groups: v["groups"].as_array().cloned().unwrap_or_default(),
            arrows: v["arrows"].as_array().cloned().unwrap_or_default(),
            text: v["text"].as_str().unwrap_or("").to_string(),
            model: v["model"].clone(),
        },
        status,
    ))
}

/// `Keep all` (`keys = None`) or `Keep selected`: the cards go into the file with
/// `created_by = ai` and the fill's id, with their phase frames and the arrows between them.
pub fn keep(
    conn: &Connection,
    vault: &Path,
    canvas_id: &str,
    fill_id: &str,
    keys: Option<&[String]>,
    now: i64,
) -> Result<Value> {
    let (p, status) = proposal(conn, canvas_id, fill_id)?;
    if status != "preview" {
        return Err(Error::Invalid(format!("this fill was already {status}")));
    }
    let (i, mut doc, _) = load_doc(conn, vault, canvas_id)?;
    let kept: Vec<&Ghost> = p
        .cards
        .iter()
        .filter(|c| keys.is_none_or(|k| k.contains(&c.key)))
        .collect();
    if doc.nodes.len() + kept.len() + p.groups.len() > super::MAX_CARDS {
        return Err(Error::Invalid(
            "the board would hold more than 5,000 cards".into(),
        ));
    }
    let cortex = |extra: Value| {
        let mut m = json!({"created_by": "ai", "fill": fill_id});
        if let (Some(a), Some(b)) = (m.as_object_mut(), extra.as_object()) {
            for (k, v) in b {
                a.insert(k.clone(), v.clone());
            }
        }
        m
    };
    let mut groups_used = 0;
    for g in &p.groups {
        let gk = g["key"].as_str().unwrap_or("");
        let inside: Vec<&&Ghost> = kept.iter().filter(|c| c.group == gk).collect();
        if inside.is_empty() {
            continue;
        }
        groups_used += 1;
        let x0 = inside.iter().map(|c| c.x).fold(f64::INFINITY, f64::min) - 40.0;
        let y0 = inside.iter().map(|c| c.y).fold(f64::INFINITY, f64::min) - 60.0;
        let x1 = inside
            .iter()
            .map(|c| c.x + c.width)
            .fold(f64::NEG_INFINITY, f64::max)
            + 40.0;
        let y1 = inside
            .iter()
            .map(|c| c.y + c.height)
            .fold(f64::NEG_INFINITY, f64::max)
            + 40.0;
        let mut rest = Map::new();
        rest.insert("label".into(), g["label"].clone());
        rest.insert("cortex".into(), cortex(json!({})));
        doc.nodes.insert(
            0,
            Node {
                id: gk.to_string(),
                kind: "group".into(),
                x: x0,
                y: y0,
                width: x1 - x0,
                height: y1 - y0,
                rest,
            },
        );
    }
    for c in &kept {
        let mut rest = Map::new();
        let note_file: Option<String> = if c.object.kind == "note" {
            conn.query_row(
                "SELECT file_path FROM notes WHERE id = ?1",
                [&c.object.id],
                |r| r.get(0),
            )
            .optional()?
            .flatten()
        } else {
            None
        };
        let mut extra = json!({"ref": {"type": c.object.kind, "id": c.object.id}});
        if let Some(s) = superset::seq_of(conn, &c.object)? {
            extra["seq"] = json!(s);
        }
        let kind = if let Some(f) = note_file {
            rest.insert("file".into(), json!(f));
            "file"
        } else {
            let t = if c.live.title.is_empty() {
                c.live.excerpt.clone()
            } else {
                c.live.title.clone()
            };
            rest.insert(
                "text".into(),
                json!(format!("{t}\n\n(CORTEX {} {})", c.object.kind, c.object.id)),
            );
            "text"
        };
        rest.insert("cortex".into(), cortex(extra));
        doc.nodes.push(Node {
            id: c.key.clone(),
            kind: kind.into(),
            x: c.x,
            y: c.y,
            width: c.width,
            height: c.height,
            rest,
        });
    }
    let kept_keys: HashSet<&str> = kept.iter().map(|c| c.key.as_str()).collect();
    let mut arrows = 0;
    for a in &p.arrows {
        let (Some(f), Some(t)) = (a["from"].as_str(), a["to"].as_str()) else {
            continue;
        };
        if !kept_keys.contains(f) || !kept_keys.contains(t) {
            continue;
        }
        let mut rest = Map::new();
        rest.insert("label".into(), a["rel"].clone());
        rest.insert("cortex".into(), cortex(json!({})));
        doc.edges.push(Edge {
            id: a["key"].as_str().unwrap_or("").to_string(),
            from_node: f.to_string(),
            to_node: t.to_string(),
            rest,
        });
        arrows += 1;
    }
    store(conn, vault, &i, &doc, now)?;
    conn.execute(
        "UPDATE canvas_fills SET status = 'kept', kept = ?2, decided_at = ?3 WHERE id = ?1",
        params![fill_id, kept.len() as i64, now],
    )?;
    Ok(
        json!({"kept": kept.len(), "groups": groups_used, "arrows": arrows,
              "text": banner_text(kept.len(), groups_used, p.model["made"]["by"] == "model")}),
    )
}

fn banner_text(cards: usize, groups: usize, by_model: bool) -> String {
    // honest about what ran (critic 8A P4): the rules lay the cards out unless a model helped
    let c = format!(
        "{} {cards} card{}",
        if by_model {
            "Your AI laid out"
        } else {
            "Laid out by rules:"
        },
        if cards == 1 { "" } else { "s" }
    );
    // after Arrange → Grid the phase frames are gone; the cards are still the fill's
    if groups == 0 {
        c
    } else {
        format!(
            "{c} in {groups} phase{}",
            if groups == 1 { "" } else { "s" }
        )
    }
}

/// A model exists but waits (memory, battery, calm): the rules laid the fill out, and its note says
/// why, in the stored proposal too.
pub fn waited(conn: &Connection, p: &mut Proposal, why: &str) -> Result<()> {
    if p.model["made"]["by"] == "model" {
        return Ok(());
    }
    p.model["made"] = made(None, Some(why));
    conn.execute(
        "UPDATE canvas_fills SET proposal_json = ?2 WHERE id = ?1",
        params![p.fill_id, serde_json::to_string(&*p)?],
    )?;
    Ok(())
}

/// `Discard`: nothing is drawn.
pub fn discard(conn: &Connection, canvas_id: &str, fill_id: &str, now: i64) -> Result<()> {
    let (_, status) = proposal(conn, canvas_id, fill_id)?;
    if status != "preview" {
        return Err(Error::Invalid(format!("this fill was already {status}")));
    }
    conn.execute(
        "UPDATE canvas_fills SET status = 'discarded', decided_at = ?2 WHERE id = ?1",
        params![fill_id, now],
    )?;
    Ok(())
}

/// `Undo` on the banner: every card, frame and arrow of the fill leaves the board.
pub fn undo(
    conn: &Connection,
    vault: &Path,
    canvas_id: &str,
    fill_id: &str,
    now: i64,
) -> Result<usize> {
    let (_, status) = proposal(conn, canvas_id, fill_id)?;
    if status != "kept" {
        return Err(Error::Invalid("only a kept fill can be undone".into()));
    }
    let (i, mut doc, _) = load_doc(conn, vault, canvas_id)?;
    let of_fill = |c: Option<&Map<String, Value>>| {
        c.and_then(|c| c.get("fill")).and_then(Value::as_str) == Some(fill_id)
    };
    let gone: HashSet<String> = doc
        .nodes
        .iter()
        .filter(|n| of_fill(n.cortex()))
        .map(|n| n.id.clone())
        .collect();
    doc.nodes.retain(|n| !gone.contains(&n.id));
    // frames Arrange drew around the fill's cards go with them: an empty phase frame left behind
    // stood under the next fill's headings (critic 8A C3); the person's own groups stay
    let cards: Vec<(f64, f64)> = doc
        .nodes
        .iter()
        .filter(|n| n.kind != "group")
        .map(|n| (n.x + n.width / 2.0, n.y + n.height / 2.0))
        .collect();
    doc.nodes.retain(|n| {
        let arranged = n.kind == "group" && n.cortex().and_then(|c| c.get("arranged")).is_some();
        !arranged
            || cards
                .iter()
                .any(|(x, y)| *x >= n.x && *x <= n.x + n.width && *y >= n.y && *y <= n.y + n.height)
    });
    doc.edges.retain(|e| {
        !of_fill(e.cortex()) && !gone.contains(&e.from_node) && !gone.contains(&e.to_node)
    });
    store(conn, vault, &i, &doc, now)?;
    conn.execute(
        "UPDATE canvas_fills SET status = 'undone', decided_at = ?2 WHERE id = ?1",
        params![fill_id, now],
    )?;
    Ok(gone.len())
}

/// The banner of the newest kept fill whose cards are still on the board.
pub fn banner(conn: &Connection, canvas_id: &str) -> Result<Option<Value>> {
    info(conn, canvas_id)?;
    let row: Option<(String, i64)> = conn
        .query_row(
            "SELECT id, kept FROM canvas_fills WHERE canvas_id = ?1 AND status = 'kept' ORDER BY decided_at DESC LIMIT 1",
            [canvas_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((id, _)) = row else {
        return Ok(None);
    };
    let by_model = proposal(conn, canvas_id, &id)
        .map(|(p, _)| p.model["made"]["by"] == "model")
        .unwrap_or(false);
    let (cards, groups): (i64, i64) = conn.query_row(
        "SELECT count(*) FILTER (WHERE object_id IS NOT NULL), count(*) FILTER (WHERE object_id IS NULL) FROM canvas_cards WHERE canvas_id = ?1 AND fill_id = ?2",
        params![canvas_id, id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if cards == 0 {
        return Ok(None);
    }
    Ok(Some(
        json!({"fill_id": id, "cards": cards, "groups": groups,
                   "text": banner_text(cards as usize, groups as usize, by_model)}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_words_are_one_card() {
        let l = |kind: &str, id: &str, w: &str| superset::Live {
            kind: kind.into(),
            id: id.into(),
            title: w.chars().take(20).collect(),
            excerpt: w.into(),
            at: None,
            author: None,
            verified: false,
            tombstone: None,
            version: 1,
        };
        let a = l(
            "record",
            "rec_a",
            "Decision: batch the replay in steps of 500.",
        );
        let b = l(
            "record",
            "rec_b",
            "Decision:  batch the replay in steps of 500. ",
        );
        let c = l(
            "note",
            "note_c",
            "Decision: batch the replay in steps of 500.",
        );
        let d = l(
            "record",
            "rec_d",
            "Tried storing the change log as one JSON file.",
        );
        let mut e = l("note", "note_e", "Body");
        let mut f = e.clone();
        e.title = "Atlas note 1".into();
        f.title = "Atlas note 2".into();
        assert_ne!(same_words(&e), same_words(&f));
        assert_eq!(same_words(&a), same_words(&b));
        assert_ne!(same_words(&a), same_words(&c));
        assert_ne!(same_words(&a), same_words(&d));
    }

    #[test]
    fn a_pause_of_more_than_two_weeks_starts_a_phase() {
        let d = 86_400_000;
        let t0 = 1_767_268_800_000; // 1 Jan 2026
        let items = vec![
            (0, Some(t0)),
            (1, Some(t0 + 3 * d)),
            (2, Some(t0 + 40 * d)),
            (3, None),
            (4, Some(t0 + 50 * d)),
        ];
        let p = phases(&items);
        assert_eq!(p.len(), 3, "{p:?}");
        assert_eq!(p[0].1, vec![0, 1]);
        assert_eq!(p[1].1, vec![2, 4]);
        assert_eq!(p[2].0, "No date");
        assert!(p[0].0.starts_with("Phase 1 · Jan 2026"));
    }
}
