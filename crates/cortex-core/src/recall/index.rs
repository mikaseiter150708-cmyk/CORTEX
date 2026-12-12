//! The mandatory share (05 §18.7) and what recall keeps in memory for it (§18.11, 20 §3.2):
//! active lessons, preferences, active decisions, dead ends and the entity name table, loaded
//! together and kept in the byte-limited `memory` cache under the memory version. A write to any of
//! them changes the version, so the next recall builds the index again; memory pressure empties it.

use super::mask::{Evidence, Mask};
use super::query::{contains_phrase, Understood};
use super::{channels::Found, Env, Tuning};
use crate::error::Result;
use rusqlite::{params_from_iter, Connection};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Lower edge of the strength curve (§16.1).
pub const S_FLOOR: f64 = 0.05;
/// Most dead ends in an answer (§18.7).
pub const MAX_DEAD_ENDS: usize = 5;

/// A lesson as recall needs it.
#[derive(Debug, Clone)]
pub struct LessonIx {
    /// `les_…`
    pub id: String,
    /// `avoid` | `keep_doing`.
    pub kind: String,
    /// The rule.
    pub rule: String,
    /// When it applies.
    pub applies_when: String,
    /// When not.
    pub never_when: String,
    /// `low` … `critical`.
    pub severity: String,
    /// Confidence.
    pub confidence: f64,
    /// Corrections.
    pub times_corrected: i64,
    /// Last correction (else creation), ms.
    pub last_corrected: i64,
    /// `global` | `space` | `project`.
    pub scope: String,
    /// Space.
    pub space_id: Option<String>,
    /// Project.
    pub project_id: Option<String>,
    /// Stored strength `s` and the moment of its last event.
    pub s: f64,
    /// Last event (update, trigger), ms.
    pub last_event: i64,
    /// Created, ms.
    pub created_at: i64,
    /// Trigger keywords (lower case).
    pub keywords: Vec<String>,
    /// Trigger commands (lower case).
    pub commands: Vec<String>,
    /// Trigger file globs.
    pub file_globs: Vec<String>,
    /// Trigger tools (lower case).
    pub tools: Vec<String>,
    /// Content tokens of `never_when`.
    pub never_tokens: Vec<String>,
    /// Stemmed content tokens of rule and `applies_when` (lexical similarity without vectors).
    pub bag: HashSet<String>,
    /// Embedding of `rule | applies_when`, unit length.
    pub vec: Option<Vec<f32>>,
    /// Evidence records.
    pub evidence: Vec<Evidence>,
    /// A sealed marker on the lesson itself.
    pub sealed: bool,
}

/// A preference.
#[derive(Debug, Clone)]
pub struct PrefIx {
    /// `pref_…`
    pub id: String,
    /// Statement.
    pub statement: String,
    /// `global` | `space` | `project`.
    pub scope: String,
    /// Space or project id.
    pub scope_id: Option<String>,
    /// The space it lives in (a project's space for project scope).
    pub space: Option<String>,
    /// Stored strength.
    pub strength: f64,
    /// Last update, ms.
    pub updated_at: i64,
    /// Created, ms.
    pub created_at: i64,
    /// Bag of stemmed tokens.
    pub bag: HashSet<String>,
    /// Embedding.
    pub vec: Option<Vec<f32>>,
    /// Evidence.
    pub evidence: Vec<Evidence>,
    /// Lessons it relates to (`links.relates_to`).
    pub lessons: Vec<String>,
    /// Sealed marker.
    pub sealed: bool,
}

/// A decision.
#[derive(Debug, Clone)]
pub struct DecisionIx {
    /// `dec_…`
    pub id: String,
    /// Title.
    pub title: String,
    /// What was decided.
    pub decision: String,
    /// Why.
    pub reasoning: String,
    /// Rejected alternatives.
    pub alternatives: Vec<String>,
    /// Decided, ms.
    pub decided_at: i64,
    /// `global` | `space` | `project`.
    pub scope: String,
    /// Space or project id.
    pub scope_id: Option<String>,
    /// The space it lives in.
    pub space: Option<String>,
    /// Created, ms.
    pub created_at: i64,
    /// Last update, ms.
    pub updated_at: i64,
    /// Bag.
    pub bag: HashSet<String>,
    /// Embedding.
    pub vec: Option<Vec<f32>>,
    /// Evidence.
    pub evidence: Vec<Evidence>,
    /// Sealed marker.
    pub sealed: bool,
}

/// A dead end.
#[derive(Debug, Clone)]
pub struct DeadEndIx {
    /// `dead_…`
    pub id: String,
    /// What was tried.
    pub statement: String,
    /// Why it failed.
    pub reason: String,
    /// Space.
    pub space_id: Option<String>,
    /// Project.
    pub project_id: Option<String>,
    /// Date shown: the first evidence record, else creation, ms.
    pub date: i64,
    /// Created, ms.
    pub created_at: i64,
    /// Bag.
    pub bag: HashSet<String>,
    /// Embedding.
    pub vec: Option<Vec<f32>>,
    /// Evidence.
    pub evidence: Vec<Evidence>,
    /// Sealed marker.
    pub sealed: bool,
}

/// An entity for the name table.
#[derive(Debug, Clone)]
pub struct EntityIx {
    /// `ent_…`
    pub id: String,
    /// Name.
    pub name: String,
    /// Type.
    pub kind: String,
    /// Hub score.
    pub hub: f64,
}

/// Everything recall keeps in memory.
#[derive(Debug, Default)]
pub struct Index {
    /// Active lessons.
    pub lessons: Vec<LessonIx>,
    /// Active preferences.
    pub prefs: Vec<PrefIx>,
    /// Active decisions.
    pub decisions: Vec<DecisionIx>,
    /// Dead ends.
    pub dead_ends: Vec<DeadEndIx>,
    /// Active entities.
    pub entities: Vec<EntityIx>,
    /// Normalised name or alias (words joined by one space) → entities.
    pub entity_names: HashMap<String, Vec<usize>>,
    /// File name (lower case) → entities of type `file`.
    pub file_entities: HashMap<String, Vec<usize>>,
    /// Longest name in words (at most 6).
    pub entity_max_words: usize,
    /// Every lesson command (lower case), for `command_hits`.
    pub commands: Vec<String>,
    /// Names of other people (entities of type person, not the owner), for pseudonyms.
    pub persons: Vec<String>,
    /// Bytes this index takes, roughly.
    pub bytes: usize,
}

/// A light stemmer for the lexical similarity (English and German endings).
#[must_use]
pub fn stem(w: &str) -> String {
    let n = w.chars().count();
    if n <= 4 {
        return w.to_string();
    }
    for suf in ["ings", "ing", "ed", "es", "en", "s", "e", "n"] {
        if let Some(base) = w.strip_suffix(suf) {
            if base.chars().count() >= 4 {
                return base.to_string();
            }
        }
    }
    w.to_string()
}

/// Stemmed content tokens of a text.
#[must_use]
pub fn bag(text: &str) -> HashSet<String> {
    super::query::content_tokens(text)
        .iter()
        .map(|w| stem(w))
        .collect()
}

/// Cosine of two token sets (binary bag of words): the stand-in for the embedding cosine when the
/// record has no vectors.
#[must_use]
pub fn bow_cos(a: &HashSet<String>, b: &HashSet<String>) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let shared = a.intersection(b).count() as f64;
    shared / ((a.len() as f64) * (b.len() as f64)).sqrt()
}

/// Cosine of two unit vectors.
#[must_use]
pub fn cos(a: &[f32], b: &[f32]) -> f64 {
    if a.len() != b.len() {
        return 0.0;
    }
    a.iter()
        .zip(b)
        .map(|(x, y)| f64::from(*x) * f64::from(*y))
        .sum()
}

/// τ0 of §16.1 in days; `None` = no decay.
#[must_use]
pub fn tau0(kind: &str, severity: Option<&str>) -> Option<f64> {
    match kind {
        "fact" => Some(120.0),
        "note" | "note_statement" | "entity" => Some(180.0),
        "preference" | "decision" => Some(365.0),
        "direction" => Some(240.0),
        "lesson" => match severity {
            Some("critical") => None,
            Some("high") => Some(480.0),
            _ => Some(240.0),
        },
        _ => None, // dead ends never decay
    }
}

/// `S(t)` of §16.1 from the stored `s` and the last event.
#[must_use]
pub fn strength_now(kind: &str, severity: Option<&str>, s: f64, last_event: i64, now: i64) -> f64 {
    let s = s.clamp(0.0, 1.0);
    let Some(tau) = tau0(kind, severity) else {
        return s;
    };
    let days = ((now - last_event).max(0) as f64) / 86_400_000.0;
    S_FLOOR + (s - S_FLOOR) * (-days / tau).exp()
}

/// `m_strength = 0.6 + 0.4 · S(t)` (§16.3).
#[must_use]
pub fn m_strength(s_now: f64) -> f64 {
    0.6 + 0.4 * s_now
}

fn strings(v: &Value, key: &str, lower: bool) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            if lower {
                s.to_lowercase()
            } else {
                s.to_string()
            }
        })
        .collect()
}

fn evidence_of(
    conn: &Connection,
    object_type: &str,
) -> Result<HashMap<String, Vec<(Evidence, i64)>>> {
    let mut st = conn.prepare_cached(
        "SELECT p.object_id, r.is_current, r.hidden, r.ai_excluded, r.space_id, \
                coalesce(r.sealed_category, (SELECT m.category FROM sealed_markers m WHERE m.object_type = 'record' AND m.object_id = r.id LIMIT 1)), \
                r.sealed_at, r.created_at \
           FROM provenance p JOIN records r ON r.id = p.record_id WHERE p.object_type = ?1",
    )?;
    let rows = st.query_map([object_type], |r| {
        Ok((
            r.get::<_, String>(0)?,
            Evidence {
                present: r.get::<_, i64>(1)? == 1,
                hidden: r.get::<_, i64>(2)? == 1,
                ai_excluded: r.get::<_, i64>(3)? == 1,
                space: r.get(4)?,
                sealed: r.get(5)?,
                sealed_at: r.get(6)?,
            },
            r.get::<_, i64>(7)?,
        ))
    })?;
    let mut out: HashMap<String, Vec<(Evidence, i64)>> = HashMap::new();
    for row in rows {
        let (id, e, at) = row?;
        out.entry(id).or_default().push((e, at));
    }
    Ok(out)
}

fn sealed_objects(conn: &Connection) -> Result<HashSet<(String, String)>> {
    let mut st = conn.prepare_cached(
        "SELECT object_type, object_id FROM sealed_markers WHERE object_type <> 'record'",
    )?;
    let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

fn vectors(conn: &Connection) -> Result<HashMap<(String, String), Vec<f32>>> {
    let mut out: HashMap<(String, String), Vec<f32>> = HashMap::new();
    let Some(set) = crate::embed::active_set(conn)? else {
        return Ok(out);
    };
    let mut st = conn.prepare_cached(
        "SELECT c.owner_type, c.owner_id, v.v_f32, v.v_i8 FROM chunks c JOIN chunk_vectors v ON v.chunk_num = c.num \
          WHERE v.set_id = ?1 AND c.owner_type IN ('lesson','preference','decision','dead_end') ORDER BY c.idx",
    )?;
    let mut rows = st.query([set.id])?;
    while let Some(r) = rows.next()? {
        let key = (r.get::<_, String>(0)?, r.get::<_, String>(1)?);
        if out.contains_key(&key) {
            continue; // the first chunk stands for the object
        }
        let f = r.get_ref(2)?.as_blob_or_null().unwrap_or(None);
        let mut v: Vec<f32> = if let Some(bytes) = f {
            bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b))
                .collect()
        } else {
            r.get_ref(3)?
                .as_blob()
                .unwrap_or_default()
                .iter()
                .map(|b| f32::from(i8::from_le_bytes([*b])))
                .collect()
        };
        if crate::embed::normalize(&mut v) {
            out.insert(key, v);
        }
    }
    Ok(out)
}

fn project_spaces(conn: &Connection) -> Result<HashMap<String, Option<String>>> {
    let mut st = conn.prepare_cached("SELECT id, space_id FROM projects")?;
    let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

fn space_of(
    scope: &str,
    scope_id: Option<&String>,
    projects: &HashMap<String, Option<String>>,
) -> Option<String> {
    match scope {
        "space" => scope_id.cloned(),
        "project" => scope_id.and_then(|p| projects.get(p).cloned().flatten()),
        _ => None,
    }
}

fn strip(ev: Vec<(Evidence, i64)>) -> Vec<Evidence> {
    ev.into_iter().map(|(e, _)| e).collect()
}

/// Build the index from the store.
#[allow(
    clippy::too_many_lines,
    reason = "one query per kind of object, in order"
)]
pub fn build(conn: &Connection) -> Result<Index> {
    let sealed = sealed_objects(conn)?;
    let mut vecs = vectors(conn)?;
    let projects = project_spaces(conn)?;
    let mut ix = Index::default();
    // lessons
    {
        let mut ev = evidence_of(conn, "lesson")?;
        let mut st = conn.prepare_cached(
            "SELECT id, kind, rule, applies_when, never_when, severity, confidence, times_corrected, \
                    coalesce(last_corrected_at, created_at), scope, space_id, project_id, strength, \
                    max(updated_at, coalesce(last_triggered_at, 0)), created_at, triggers, tool_patterns \
               FROM lessons WHERE status = 'active' ORDER BY id",
        )?;
        let rows = st.query_map([], |r| {
            Ok((
                (
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, f64>(6)?,
                    r.get::<_, i64>(7)?,
                ),
                (
                    r.get::<_, i64>(8)?,
                    r.get::<_, String>(9)?,
                    r.get::<_, Option<String>>(10)?,
                    r.get::<_, Option<String>>(11)?,
                    r.get::<_, f64>(12)?,
                    r.get::<_, i64>(13)?,
                    r.get::<_, i64>(14)?,
                    r.get::<_, String>(15)?,
                    r.get::<_, String>(16)?,
                ),
            ))
        })?;
        for row in rows {
            let ((id, kind, rule, applies, never, severity, confidence, corrected), rest) = row?;
            let (
                last_corr,
                scope,
                space_id,
                project_id,
                s,
                last_event,
                created_at,
                triggers,
                tool_patterns,
            ) = rest;
            let t: Value = serde_json::from_str(&triggers).unwrap_or(Value::Null);
            let mut commands = strings(&t, "commands", true);
            // `Bash:rm -rf *` patterns name commands too
            let patterns: Value = serde_json::from_str(&tool_patterns).unwrap_or(Value::Null);
            for p in patterns
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                if let Some((_, cmd)) = p.split_once(':') {
                    let c = cmd.trim().trim_end_matches('*').trim().to_lowercase();
                    if !c.is_empty() && !commands.contains(&c) {
                        commands.push(c);
                    }
                }
            }
            let vec = vecs.remove(&("lesson".to_string(), id.clone()));
            ix.lessons.push(LessonIx {
                keywords: strings(&t, "keywords", true),
                file_globs: strings(&t, "file_globs", false),
                tools: strings(&t, "tools", true),
                commands,
                never_tokens: super::query::content_tokens(&never),
                bag: bag(&format!("{rule} {applies}")),
                sealed: sealed.contains(&("lesson".to_string(), id.clone())),
                evidence: strip(ev.remove(&id).unwrap_or_default()),
                id,
                kind,
                rule,
                applies_when: applies,
                never_when: never,
                severity,
                confidence,
                times_corrected: corrected,
                last_corrected: last_corr,
                scope,
                space_id,
                project_id,
                s,
                last_event,
                created_at,
                vec,
            });
        }
    }
    // preferences
    {
        let mut ev = evidence_of(conn, "preference")?;
        let mut related: HashMap<String, Vec<String>> = HashMap::new();
        {
            let mut st = conn.prepare_cached(
                "SELECT from_id, to_id FROM links WHERE rel = 'relates_to' AND from_type = 'preference' AND to_type = 'lesson' \
                 UNION SELECT to_id, from_id FROM links WHERE rel = 'relates_to' AND to_type = 'preference' AND from_type = 'lesson'",
            )?;
            let rows =
                st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            for row in rows {
                let (p, l) = row?;
                related.entry(p).or_default().push(l);
            }
        }
        let mut st = conn.prepare_cached(
            "SELECT id, statement, scope, scope_id, strength, updated_at, created_at FROM preferences \
              WHERE status = 'active' AND superseded_by IS NULL ORDER BY id",
        )?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, f64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
            ))
        })?;
        for row in rows {
            let (id, statement, scope, scope_id, strength, updated_at, created_at) = row?;
            ix.prefs.push(PrefIx {
                space: space_of(&scope, scope_id.as_ref(), &projects),
                bag: bag(&statement),
                vec: vecs.remove(&("preference".to_string(), id.clone())),
                evidence: strip(ev.remove(&id).unwrap_or_default()),
                lessons: related.remove(&id).unwrap_or_default(),
                sealed: sealed.contains(&("preference".to_string(), id.clone())),
                id,
                statement,
                scope,
                scope_id,
                strength,
                updated_at,
                created_at,
            });
        }
    }
    // decisions
    {
        let mut ev = evidence_of(conn, "decision")?;
        let mut st = conn.prepare_cached(
            "SELECT id, title, decision, reasoning, alternatives, decided_at, scope, scope_id, created_at, updated_at \
               FROM decisions WHERE status = 'active' ORDER BY id",
        )?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, Option<String>>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, i64>(9)?,
            ))
        })?;
        for row in rows {
            let (
                id,
                title,
                decision,
                reasoning,
                alts,
                decided_at,
                scope,
                scope_id,
                created_at,
                updated_at,
            ) = row?;
            let a: Value = serde_json::from_str(&alts).unwrap_or(Value::Null);
            let alternatives: Vec<String> = a
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| {
                    x.get("name")
                        .or_else(|| x.get("option"))
                        .and_then(Value::as_str)
                        .or_else(|| x.as_str())
                })
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            ix.decisions.push(DecisionIx {
                space: space_of(&scope, scope_id.as_ref(), &projects),
                bag: bag(&format!("{title} {decision}")),
                vec: vecs.remove(&("decision".to_string(), id.clone())),
                evidence: strip(ev.remove(&id).unwrap_or_default()),
                sealed: sealed.contains(&("decision".to_string(), id.clone())),
                id,
                title,
                decision,
                reasoning,
                alternatives,
                decided_at,
                scope,
                scope_id,
                created_at,
                updated_at,
            });
        }
    }
    // dead ends
    {
        let mut ev = evidence_of(conn, "dead_end")?;
        let mut st = conn.prepare_cached(
            "SELECT id, statement, reason, space_id, project_id, created_at FROM dead_ends ORDER BY id",
        )?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, i64>(5)?,
            ))
        })?;
        for row in rows {
            let (id, statement, reason, space_id, project_id, created_at) = row?;
            let e = ev.remove(&id).unwrap_or_default();
            let date = e.iter().map(|x| x.1).min().unwrap_or(created_at);
            ix.dead_ends.push(DeadEndIx {
                bag: bag(&statement),
                vec: vecs.remove(&("dead_end".to_string(), id.clone())),
                evidence: strip(e),
                sealed: sealed.contains(&("dead_end".to_string(), id.clone())),
                id,
                statement,
                reason,
                space_id,
                project_id,
                date,
                created_at,
            });
        }
    }
    // entities and their names
    {
        let mut st = conn.prepare_cached(
            "SELECT e.id, e.name, e.type, e.hub_score, e.is_self, \
                    (SELECT group_concat(a.alias, char(31)) FROM entity_aliases a WHERE a.entity_id = e.id) \
               FROM entities e WHERE e.status = 'active' ORDER BY e.num",
        )?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, f64>(3)?,
                r.get::<_, i64>(4)? == 1,
                r.get::<_, Option<String>>(5)?,
            ))
        })?;
        for row in rows {
            let (id, name, kind, hub, is_self, aliases) = row?;
            let i = ix.entities.len();
            let mut names = vec![name.clone()];
            names.extend(
                aliases
                    .unwrap_or_default()
                    .split('\u{1f}')
                    .filter(|a| !a.is_empty())
                    .map(str::to_string),
            );
            for n in &names {
                let w = super::query::words(n);
                if w.is_empty() || w.len() > 6 {
                    continue;
                }
                let key = w.join(" ");
                // one short common word is no entity name to look for
                if w.len() == 1 && (key.chars().count() < 3 || super::query::is_stop(&key)) {
                    continue;
                }
                ix.entity_max_words = ix.entity_max_words.max(w.len());
                let list = ix.entity_names.entry(key).or_default();
                if !list.contains(&i) {
                    list.push(i);
                }
            }
            if kind == "file" {
                let base = name.rsplit('/').next().unwrap_or(&name).to_lowercase();
                ix.file_entities.entry(base).or_default().push(i);
            }
            if kind == "person" && !is_self {
                ix.persons.push(name.clone());
            }
            ix.entities.push(EntityIx {
                id,
                name,
                kind,
                hub,
            });
        }
    }
    let mut commands: Vec<String> = ix
        .lessons
        .iter()
        .flat_map(|l| l.commands.iter().cloned())
        .collect();
    commands.sort();
    commands.dedup();
    ix.commands = commands;
    ix.bytes = size_of(&ix);
    Ok(ix)
}

fn size_of(ix: &Index) -> usize {
    let s = |x: &str| x.len() + 24;
    let v = |x: &Option<Vec<f32>>| x.as_ref().map_or(0, |v| v.len() * 4 + 24);
    let bag = |b: &HashSet<String>| b.iter().map(|w| w.len() + 40).sum::<usize>();
    let ev = |e: &[Evidence]| e.len() * 96;
    let mut n = 256;
    for l in &ix.lessons {
        n += 200
            + s(&l.rule)
            + s(&l.applies_when)
            + s(&l.never_when)
            + v(&l.vec)
            + bag(&l.bag)
            + ev(&l.evidence);
        n += l
            .keywords
            .iter()
            .chain(&l.commands)
            .chain(&l.file_globs)
            .chain(&l.tools)
            .map(|x| s(x))
            .sum::<usize>();
    }
    for p in &ix.prefs {
        n += 160 + s(&p.statement) + v(&p.vec) + bag(&p.bag) + ev(&p.evidence);
    }
    for d in &ix.decisions {
        n += 200
            + s(&d.title)
            + s(&d.decision)
            + s(&d.reasoning)
            + v(&d.vec)
            + bag(&d.bag)
            + ev(&d.evidence);
    }
    for d in &ix.dead_ends {
        n += 160 + s(&d.statement) + s(&d.reason) + v(&d.vec) + bag(&d.bag) + ev(&d.evidence);
    }
    for e in &ix.entities {
        n += 96 + s(&e.id) + s(&e.name) + s(&e.kind);
    }
    n += ix.entity_names.keys().map(|k| k.len() + 64).sum::<usize>();
    n
}

/// The index for this request: from the cache when the memory has not changed, else built (and
/// kept, when there is a cache).
pub fn load(conn: &Connection, env: &Env<'_>) -> Result<Arc<Index>> {
    let Some(c) = env.caches else {
        return Ok(Arc::new(build(conn)?));
    };
    let version = super::cache_version(conn)?;
    // the records part of the version does not concern the index
    let key = format!(
        "recall.index:{}",
        version.split_once('/').map_or(version.as_str(), |v| v.1)
    );
    if let Some(any) = c.memory.get(&key) {
        if let Ok(ix) = any.downcast::<Index>() {
            return Ok(ix);
        }
    }
    let ix = Arc::new(build(conn)?);
    let bytes = ix.bytes;
    c.memory.insert(&key, ix.clone(), bytes);
    Ok(ix)
}

/// One chosen object of a mandatory section.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pick {
    /// Position in its list of the index.
    pub i: usize,
    /// Rank score.
    pub score: f64,
    /// Never left out (critical lessons).
    pub must: bool,
}

/// A statement of the project note for the brief.
#[derive(Debug, Clone, PartialEq)]
pub struct BriefStatement {
    /// `note_statement` id.
    pub id: String,
    /// Text.
    pub text: String,
    /// `WHERE IT STANDS` or `OPEN`.
    pub section: String,
    /// Evidence records.
    pub sources: Vec<String>,
}

/// The mandatory share of one answer.
#[derive(Debug, Clone, Default)]
pub struct Mandatory {
    /// The index the picks point into.
    pub ix: Arc<Index>,
    /// Lessons, best first.
    pub lessons: Vec<Pick>,
    /// Preferences.
    pub prefs: Vec<Pick>,
    /// Decisions.
    pub decisions: Vec<Pick>,
    /// Dead ends.
    pub dead_ends: Vec<Pick>,
    /// Project note statements (brief only).
    pub brief: Vec<BriefStatement>,
}

/// Similarity of the query to an object: the embedding cosine when both have vectors, else the
/// cosine of their token sets.
fn sim(
    qbag: &HashSet<String>,
    qvec: Option<&[f32]>,
    vec: Option<&Vec<f32>>,
    bag: &HashSet<String>,
) -> f64 {
    if let (Some(a), Some(b)) = (qvec, vec) {
        cos(a, b)
    } else {
        bow_cos(qbag, bag)
    }
}

fn sev_w(sev: &str) -> f64 {
    match sev {
        "critical" => 1.6,
        "high" => 1.3,
        "low" => 0.8,
        _ => 1.0,
    }
}

/// A glob (`*`, `**`, `?`) against a path or its file name.
#[must_use]
pub fn glob_match(glob: &str, path: &str) -> bool {
    fn m(p: &[char], s: &[char]) -> bool {
        match (p.first(), s.first()) {
            (None, None) => true,
            (Some('*'), _) => {
                let deep = p.get(1) == Some(&'*');
                let rest = if deep { &p[2..] } else { &p[1..] };
                let rest = if deep && rest.first() == Some(&'/') {
                    &rest[1..]
                } else {
                    rest
                };
                (0..=s.len()).any(|k| (deep || !s[..k].contains(&'/')) && m(rest, &s[k..]))
            }
            (Some('?'), Some(c)) => *c != '/' && m(&p[1..], &s[1..]),
            (Some(a), Some(b)) => a == b && m(&p[1..], &s[1..]),
            _ => false,
        }
    }
    let p: Vec<char> = glob.trim().chars().collect();
    let full: Vec<char> = path.trim_start_matches("./").chars().collect();
    let base: Vec<char> = path.rsplit('/').next().unwrap_or(path).chars().collect();
    m(&p, &full) || (!glob.contains('/') && m(&p, &base))
}

fn in_scope(scope: &str, space: Option<&String>, project: Option<&String>, q: &Understood) -> bool {
    match scope {
        "project" => q.project.as_ref().is_some_and(|p| Some(&p.id) == project),
        "space" => q
            .project
            .as_ref()
            .is_some_and(|p| p.space_id.is_some() && p.space_id.as_ref() == space),
        _ => true,
    }
}

/// The mandatory share of a full or lessons-only recall (§18.7).
#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the four kinds of §18.7 in order"
)]
pub fn select(
    conn: &Connection,
    ix: &Arc<Index>,
    q: &Understood,
    mask: &Mask,
    qvec: Option<&[f32]>,
    found: &Found,
    tuning: Tuning,
    now: i64,
) -> Result<Mandatory> {
    let as_of_ok = |t: i64| mask.as_of.is_none_or(|a| t <= a);
    let qbag: HashSet<String> = q.tokens.iter().map(|w| stem(w)).collect();
    let lower = q.normalized.to_lowercase();
    let mut out = Mandatory {
        ix: ix.clone(),
        ..Mandatory::default()
    };
    // lessons
    for (i, l) in ix.lessons.iter().enumerate() {
        if l.sealed && mask.seal != super::mask::SealRule::None {
            continue;
        }
        if !as_of_ok(l.created_at)
            || !mask.space_ok(l.space_id.as_deref())
            || !mask.evidence_ok(&l.evidence)
        {
            continue;
        }
        let scoped = in_scope(&l.scope, l.space_id.as_ref(), l.project_id.as_ref(), q);
        let mut m: f64 = 0.0;
        let mut must = false;
        if tuning.forced_critical && l.severity == "critical" && scoped {
            m = 1.0;
            must = true;
        }
        if l.commands.iter().any(|c| q.command_hits.contains(c)) {
            m = m.max(0.9);
        }
        if !l.file_globs.is_empty()
            && q.files
                .iter()
                .any(|f| l.file_globs.iter().any(|g| glob_match(g, f)))
        {
            m = m.max(0.85);
        }
        if l.tools.iter().any(|t| q.tools.contains(t)) {
            m = m.max(0.8);
        }
        let c = sim(&qbag, qvec, l.vec.as_ref(), &l.bag);
        if c >= 0.45 {
            m = m.max(c);
        }
        if !l.keywords.is_empty() {
            let hits = l
                .keywords
                .iter()
                .filter(|k| contains_phrase(&lower, k))
                .count();
            m = m.max(0.6 * hits as f64 / l.keywords.len() as f64);
        }
        if !scoped && l.scope != "global" && m < 0.8 {
            continue;
        }
        if m < tuning.lesson_min {
            continue;
        }
        // never_when: two of its words in the query (one when it has at most two), unless it must come
        if !must && !l.never_tokens.is_empty() {
            let hits = l
                .never_tokens
                .iter()
                .filter(|t| q.token_set.contains(*t))
                .count();
            let need = if l.never_tokens.len() <= 2 { 1 } else { 2 };
            if hits >= need {
                continue;
            }
        }
        let s = strength_now("lesson", Some(&l.severity), l.s, l.last_event, now);
        let score = m * sev_w(&l.severity) * (0.7 + 0.3 * l.confidence) * m_strength(s);
        out.lessons.push(Pick { i, score, must });
    }
    out.lessons
        .sort_by(|a, b| b.must.cmp(&a.must).then(b.score.total_cmp(&a.score)));
    // preferences
    let chosen_lessons: HashSet<&str> = out
        .lessons
        .iter()
        .map(|p| ix.lessons[p.i].id.as_str())
        .collect();
    for (i, p) in ix.prefs.iter().enumerate() {
        if p.sealed && mask.seal != super::mask::SealRule::None {
            continue;
        }
        if !as_of_ok(p.created_at)
            || !mask.space_ok(p.space.as_deref())
            || !mask.evidence_ok(&p.evidence)
        {
            continue;
        }
        let c = sim(&qbag, qvec, p.vec.as_ref(), &p.bag);
        let standing = tuning.standing_prefs
            && match p.scope.as_str() {
                "global" => p.strength >= 0.6,
                _ => in_scope(&p.scope, p.scope_id.as_ref(), p.scope_id.as_ref(), q),
            };
        if !(standing || c >= 0.5) {
            continue;
        }
        // dedupe against lessons (§18.7)
        if p.lessons
            .iter()
            .any(|l| chosen_lessons.contains(l.as_str()))
        {
            continue;
        }
        let dup = out.lessons.iter().any(|lp| {
            let l = &ix.lessons[lp.i];
            match (&p.vec, &l.vec) {
                (Some(a), Some(b)) => cos(a, b) >= 0.85,
                _ => bow_cos(&p.bag, &l.bag) >= 0.85,
            }
        });
        if dup {
            continue;
        }
        let s = strength_now("preference", None, p.strength, p.updated_at, now);
        let score = (if standing { p.strength } else { 0.0 }).max(c) * m_strength(s);
        out.prefs.push(Pick {
            i,
            score,
            must: false,
        });
    }
    out.prefs.sort_by(|a, b| b.score.total_cmp(&a.score));
    // decisions: the project's active ones (newest first), alternatives named in the query first,
    // similar ones, those the graph reached
    let graph_dec: HashMap<&str, f64> = found
        .objects
        .iter()
        .filter(|o| o.0 == "decision")
        .map(|o| (o.1.as_str(), o.2))
        .collect();
    for (i, d) in ix.decisions.iter().enumerate() {
        if d.sealed && mask.seal != super::mask::SealRule::None {
            continue;
        }
        if !as_of_ok(d.created_at)
            || !mask.space_ok(d.space.as_deref())
            || !mask.evidence_ok(&d.evidence)
        {
            continue;
        }
        let of_project = d.scope == "project"
            && q.project
                .as_ref()
                .is_some_and(|p| d.scope_id.as_ref() == Some(&p.id));
        let named = d
            .alternatives
            .iter()
            .any(|a| contains_phrase(&lower, &a.to_lowercase()));
        let c = sim(&qbag, qvec, d.vec.as_ref(), &d.bag);
        let g = graph_dec.get(d.id.as_str()).copied();
        if !(of_project || named || c >= 0.55 || g.is_some()) {
            continue;
        }
        let s = strength_now("decision", None, 0.6, d.updated_at, now).max(0.5);
        let mut score = c.max(g.unwrap_or(0.0) * 0.8);
        if of_project {
            // newest first among the project's decisions
            let age_days = ((now - d.decided_at).max(0) as f64) / 86_400_000.0;
            score = score.max(0.5 + 0.4 * (-age_days / 365.0).exp());
        }
        if named {
            score += 1.0; // §11.2: a named alternative takes precedence
        }
        out.decisions.push(Pick {
            i,
            score: score * m_strength(s),
            must: false,
        });
    }
    out.decisions.sort_by(|a, b| b.score.total_cmp(&a.score));
    // dead ends: similar, or sharing a seed entity; at most five
    let seeded = dead_ends_of_seeds(conn, q)?;
    let graph_dead: HashSet<&str> = found
        .objects
        .iter()
        .filter(|o| o.0 == "dead_end")
        .map(|o| o.1.as_str())
        .collect();
    for (i, d) in ix.dead_ends.iter().enumerate() {
        if d.sealed && mask.seal != super::mask::SealRule::None {
            continue;
        }
        if !as_of_ok(d.created_at)
            || !mask.space_ok(d.space_id.as_deref())
            || !mask.evidence_ok(&d.evidence)
        {
            continue;
        }
        let c = sim(&qbag, qvec, d.vec.as_ref(), &d.bag);
        let shares = seeded.contains(&d.id) || graph_dead.contains(d.id.as_str());
        if !(c >= 0.5 || shares) {
            continue;
        }
        let score = c.max(if shares { 0.5 } else { 0.0 });
        out.dead_ends.push(Pick {
            i,
            score,
            must: false,
        });
    }
    out.dead_ends.sort_by(|a, b| b.score.total_cmp(&a.score));
    out.dead_ends.truncate(MAX_DEAD_ENDS);
    Ok(out)
}

fn dead_ends_of_seeds(conn: &Connection, q: &Understood) -> Result<HashSet<String>> {
    if q.seeds.is_empty() {
        return Ok(HashSet::new());
    }
    let ids: Vec<&str> = q.seeds.iter().map(|s| s.id.as_str()).collect();
    let marks = vec!["?"; ids.len()].join(", ");
    let mut args: Vec<&str> = ids.clone();
    args.extend(ids.iter());
    let mut st = conn.prepare(&format!(
        "SELECT DISTINCT p.object_id FROM provenance p JOIN entity_mentions em ON em.record_id = p.record_id \
          WHERE p.object_type = 'dead_end' AND em.entity_id IN ({marks}) \
         UNION SELECT from_id FROM links WHERE from_type = 'dead_end' AND to_type = 'entity' AND to_id IN ({marks})"
    ))?;
    let rows = st.query_map(params_from_iter(args.iter()), |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// The mandatory share of the `SessionStart` brief (§18.8 `mode = Brief`): the project note's
/// WHERE IT STANDS and OPEN, the project's critical and high lessons (and every critical global
/// one), the project's active decisions.
pub fn brief(
    conn: &Connection,
    ix: &Arc<Index>,
    q: &Understood,
    mask: &Mask,
    now: i64,
    as_of: Option<i64>,
) -> Result<Mandatory> {
    let as_of_ok = |t: i64| as_of.is_none_or(|a| t <= a);
    let mut out = Mandatory {
        ix: ix.clone(),
        ..Mandatory::default()
    };
    for (i, l) in ix.lessons.iter().enumerate() {
        if (l.sealed && mask.seal != super::mask::SealRule::None)
            || !as_of_ok(l.created_at)
            || !mask.space_ok(l.space_id.as_deref())
            || !mask.evidence_ok(&l.evidence)
        {
            continue;
        }
        let scoped = in_scope(&l.scope, l.space_id.as_ref(), l.project_id.as_ref(), q);
        let wanted = (l.severity == "critical" && scoped)
            || (l.severity == "high" && l.scope != "global" && scoped);
        if wanted {
            let s = strength_now("lesson", Some(&l.severity), l.s, l.last_event, now);
            let score = sev_w(&l.severity) * (0.7 + 0.3 * l.confidence) * m_strength(s);
            out.lessons.push(Pick {
                i,
                score,
                must: l.severity == "critical",
            });
        }
    }
    out.lessons
        .sort_by(|a, b| b.must.cmp(&a.must).then(b.score.total_cmp(&a.score)));
    let Some(p) = &q.project else {
        return Ok(out);
    };
    for (i, d) in ix.decisions.iter().enumerate() {
        if d.scope == "project"
            && d.scope_id.as_ref() == Some(&p.id)
            && as_of_ok(d.created_at)
            && mask.space_ok(d.space.as_deref())
            && mask.evidence_ok(&d.evidence)
            && !(d.sealed && mask.seal != super::mask::SealRule::None)
        {
            out.decisions.push(Pick {
                i,
                score: d.decided_at as f64,
                must: false,
            });
        }
    }
    out.decisions.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut st = conn.prepare_cached(
        "SELECT s.id, s.text, s.section, n.space_id, \
                (SELECT group_concat(e.record_id) FROM note_statement_evidence e WHERE e.statement_id = s.id AND e.record_id IS NOT NULL) \
           FROM note_statements s JOIN notes n ON n.id = s.note_id \
          WHERE n.project_id = ?1 AND s.retired_at IS NULL AND upper(s.section) IN ('WHERE IT STANDS', 'OPEN') \
            AND (?2 IS NULL OR s.created_at <= ?2) \
          ORDER BY CASE upper(s.section) WHEN 'WHERE IT STANDS' THEN 0 ELSE 1 END, s.ord",
    )?;
    let rows = st.query_map(rusqlite::params![p.id, as_of], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, Option<String>>(4)?,
        ))
    })?;
    for row in rows {
        let (id, text, section, space, sources) = row?;
        if !mask.space_ok(space.as_deref()) {
            continue;
        }
        let ev = super::mask::evidence(conn, "note_statement", &id)?;
        if !mask.evidence_ok(&ev) {
            continue;
        }
        out.brief.push(BriefStatement {
            id,
            text,
            section: section.to_uppercase(),
            sources: sources
                .unwrap_or_default()
                .split(',')
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect(),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strength_decays_except_for_dead_ends_and_critical_lessons() {
        let day = 86_400_000;
        let s = strength_now("fact", None, 0.6, 0, 120 * day);
        assert!((s - (S_FLOOR + 0.55 * (-1f64).exp())).abs() < 1e-9);
        assert!((strength_now("dead_end", None, 0.6, 0, 9_999 * day) - 0.6).abs() < 1e-12);
        assert!(
            (strength_now("lesson", Some("critical"), 0.7, 0, 9_999 * day) - 0.7).abs() < 1e-12
        );
        // §16.3: the weakest keeps 62 % of its rank
        assert!((m_strength(0.05) - 0.62).abs() < 1e-12);
    }

    #[test]
    fn globs() {
        assert!(glob_match("*.rs", "crates/x/src/lib.rs"));
        assert!(glob_match("src/**/*.ts", "src/a/b/c.ts"));
        assert!(glob_match("src/**/*.ts", "src/c.ts"));
        assert!(!glob_match("src/*.ts", "src/a/c.ts"));
        assert!(glob_match("Cargo.tom?", "Cargo.toml"));
    }

    #[test]
    fn stems_and_bags() {
        assert_eq!(stem("renders"), "render");
        assert_eq!(stem("rendering"), "render");
        assert_eq!(stem("dateien"), "datei");
        let a = bag("Ask before long renders");
        let b = bag("render takes long");
        assert!(bow_cos(&a, &b) > 0.4);
    }
}
