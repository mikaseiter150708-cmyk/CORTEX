//! Fusion (05 §18.5) and the rule-based re-ranking of §18.6.
//!
//! RRF over the channels, then the multipliers (time, project, strength §16.3, layer, author, a
//! time phrase of the query). The optional cross-encoder of §18.6 step 1 is not in this build; the
//! final score is the fused score and the answer carries `degraded: ["rerank"]`. MMR (λ = 0.7)
//! works on the embedding cosine when both units have vectors, else on the overlap of their words;
//! neighbouring records of one conversation become one excerpt (at most two); a record that is the
//! evidence of a note statement or fact in the list is folded into it as a source.

use super::channels::{Found, Key, Kind};
use super::index::{bag, bow_cos, m_strength, strength_now};
use super::mask::Mask;
use super::query::Understood;
use crate::error::Result;
use rusqlite::{params_from_iter, Connection};
use std::collections::{HashMap, HashSet};

/// `k_rrf` (§18.5).
pub const K_RRF: f64 = 60.0;
/// Units hydrated after fusion.
pub const HYDRATE: usize = 80;
/// Units re-ranked (§18.6).
pub const TOP: usize = 30;
/// λ of MMR (§18.6).
pub const LAMBDA: f64 = 0.7;

/// A unit with what the packer and Ask need.
#[derive(Debug, Clone, PartialEq)]
pub struct Scored {
    /// Kind and id.
    pub key: Key,
    /// RRF sum.
    pub rrf: f64,
    /// After the multipliers.
    pub score: f64,
    /// After re-ranking (MMR order keeps it).
    pub final_score: f64,
    /// Embedding cosine to the query, if known.
    pub cos: Option<f64>,
    /// Share of the query's content tokens in the unit (0…1).
    pub coverage: f64,
    /// Text: a record's full text, a statement, `subject predicate object (since …)`, a note's
    /// summary or start.
    pub text: String,
    /// Label: note title and section, fact subject.
    pub label: String,
    /// `user`, `assistant`, … (records).
    pub speaker: Option<String>,
    /// `human`, `machine`, `quoted` (records).
    pub author: Option<String>,
    /// Claimed date of the source, ms.
    pub claimed_at: Option<i64>,
    /// `claimed_at ?? created_at`, ms.
    pub at: i64,
    /// Conversation and position (records).
    pub conversation: Option<(String, i64)>,
    /// Conversation title.
    pub conversation_title: Option<String>,
    /// Project.
    pub project_id: Option<String>,
    /// Evidence records (`rec_…`); a record lists itself.
    pub sources: Vec<String>,
    /// A neighbouring record folded into this excerpt (§18.6 step 2).
    pub joined: Option<String>,
    /// Text of the joined record.
    pub joined_text: Option<String>,
    /// "From another field" (19 §4).
    pub other_field: Option<String>,
}

/// RRF, hydration, visibility of derived units, multipliers. Best first.
pub fn fuse(
    conn: &Connection,
    found: &Found,
    q: &Understood,
    mask: &Mask,
    now: i64,
) -> Result<Vec<Scored>> {
    let mut rrf: HashMap<Key, f64> = HashMap::new();
    for (ch, list) in &found.lists {
        for (rank, key) in list.iter().enumerate() {
            *rrf.entry(key.clone()).or_default() += ch.weight() / (K_RRF + (rank + 1) as f64);
        }
    }
    let mut keys: Vec<(Key, f64)> = rrf.into_iter().collect();
    keys.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    keys.truncate(HYDRATE);
    let mut units = hydrate(conn, &keys, mask, now)?;
    let qbag: HashSet<String> = q.tokens.iter().map(|w| super::index::stem(w)).collect();
    for u in &mut units {
        u.cos = found.cos.get(&u.key).copied();
        let ubag = bag(&u.text.chars().take(8_000).collect::<String>());
        u.coverage = if qbag.is_empty() {
            0.0
        } else {
            qbag.intersection(&ubag).count() as f64 / qbag.len() as f64
        };
        let age_days = ((now - u.at).max(0) as f64) / 86_400_000.0;
        let m_time = 1.0 + 0.15 * 2f64.powf(-age_days / 90.0);
        let m_project = if q
            .project
            .as_ref()
            .is_some_and(|p| u.project_id.as_ref() == Some(&p.id))
        {
            1.25
        } else {
            1.0
        };
        let m_layer = match u.key.0 {
            Kind::NoteStatement | Kind::Note => 1.2,
            Kind::Fact => 1.15,
            Kind::Record => {
                if u.speaker.as_deref() == Some("machine") {
                    0.8
                } else {
                    1.0
                }
            }
        };
        let m_author = match u.author.as_deref() {
            Some("human") => 1.1,
            Some("quoted") => 0.9,
            _ => 1.0,
        };
        let m_str = u.strength.map_or(1.0, m_strength);
        let m_range = q
            .time_range
            .is_some_and(|(from, to)| u.at >= from && u.at < to);
        u.score = u.rrf
            * m_time
            * m_project
            * m_str
            * m_layer
            * m_author
            * if m_range { 1.5 } else { 1.0 };
        u.final_score = u.score;
    }
    units.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.key.cmp(&b.key)));
    Ok(units.into_iter().map(Unit::into_scored).collect())
}

/// A hydrated unit before scoring.
struct Unit {
    key: Key,
    rrf: f64,
    score: f64,
    final_score: f64,
    cos: Option<f64>,
    coverage: f64,
    text: String,
    label: String,
    speaker: Option<String>,
    author: Option<String>,
    claimed_at: Option<i64>,
    at: i64,
    conversation: Option<(String, i64)>,
    conversation_title: Option<String>,
    project_id: Option<String>,
    sources: Vec<String>,
    strength: Option<f64>,
}

impl Unit {
    fn into_scored(self) -> Scored {
        Scored {
            key: self.key,
            rrf: self.rrf,
            score: self.score,
            final_score: self.final_score,
            cos: self.cos,
            coverage: self.coverage,
            text: self.text,
            label: self.label,
            speaker: self.speaker,
            author: self.author,
            claimed_at: self.claimed_at,
            at: self.at,
            conversation: self.conversation,
            conversation_title: self.conversation_title,
            project_id: self.project_id,
            sources: self.sources,
            joined: None,
            joined_text: None,
            other_field: None,
        }
    }

    fn blank(key: Key, rrf: f64) -> Self {
        Self {
            key,
            rrf,
            score: 0.0,
            final_score: 0.0,
            cos: None,
            coverage: 0.0,
            text: String::new(),
            label: String::new(),
            speaker: None,
            author: None,
            claimed_at: None,
            at: 0,
            conversation: None,
            conversation_title: None,
            project_id: None,
            sources: Vec::new(),
            strength: None,
        }
    }
}

fn marks(n: usize) -> String {
    vec!["?"; n].join(", ")
}

#[allow(clippy::too_many_lines, reason = "one query per kind of unit")]
fn hydrate(conn: &Connection, keys: &[(Key, f64)], mask: &Mask, now: i64) -> Result<Vec<Unit>> {
    let mut out: Vec<Unit> = Vec::new();
    let by = |k: Kind| -> Vec<(&String, f64)> {
        keys.iter()
            .filter(|x| x.0 .0 == k)
            .map(|x| (&x.0 .1, x.1))
            .collect()
    };
    // records: one query (the mask again: a unit a channel found stays behind the mask)
    let recs = by(Kind::Record);
    if !recs.is_empty() {
        let rrf: HashMap<&str, f64> = recs.iter().map(|(i, s)| (i.as_str(), *s)).collect();
        let (cond, margs) = mask.record_sql("r");
        let mut args: Vec<rusqlite::types::Value> = recs
            .iter()
            .map(|(i, _)| rusqlite::types::Value::Text((*i).clone()))
            .collect();
        args.extend(margs);
        let mut st = conn.prepare(&format!(
            "SELECT r.id, substr(r.text, 1, 50000), r.speaker, r.author, r.claimed_at, r.created_at, r.conversation_id, r.position, \
                    r.project_id, c.title \
               FROM records r LEFT JOIN conversations c ON c.id = r.conversation_id \
              WHERE r.id IN ({}) AND {cond}",
            marks(recs.len())
        ))?;
        let rows = st.query_map(params_from_iter(args.iter()), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<i64>>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, Option<String>>(8)?,
                r.get::<_, Option<String>>(9)?,
            ))
        })?;
        for row in rows {
            let (id, text, speaker, author, claimed, created, conv, pos, project, title) = row?;
            let mut u = Unit::blank(
                (Kind::Record, id.clone()),
                rrf.get(id.as_str()).copied().unwrap_or(0.0),
            );
            u.text = text;
            u.speaker = Some(speaker);
            u.author = Some(author);
            u.claimed_at = claimed;
            u.at = created;
            u.conversation = conv.map(|c| (c, pos));
            u.conversation_title = title;
            u.project_id = project;
            u.sources = vec![id];
            out.push(u);
        }
    }
    // note statements
    for (id, rrf) in by(Kind::NoteStatement) {
        let row: Option<(String, String, String, Option<String>, Option<String>, i64, f64, i64)> = conn
            .query_row(
                "SELECT s.text, n.title, s.section, n.space_id, n.project_id, s.created_at, n.strength, n.updated_at \
                   FROM note_statements s JOIN notes n ON n.id = s.note_id WHERE s.id = ?1 AND s.retired_at IS NULL",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)),
            )
            .ok();
        let Some((text, title, section, space, project, created, s, updated)) = row else {
            continue;
        };
        if mask.as_of.is_some_and(|a| created > a)
            || !mask.space_ok(space.as_deref())
            || mask.sealed_out(None, space.as_deref())
        {
            continue;
        }
        let ev = super::mask::evidence(conn, "note_statement", id)?;
        if !mask.evidence_ok(&ev) {
            continue;
        }
        let mut st = conn.prepare_cached(
            "SELECT record_id FROM note_statement_evidence WHERE statement_id = ?1 AND record_id IS NOT NULL ORDER BY ord",
        )?;
        let sources: Vec<String> = st
            .query_map([id], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        let mut u = Unit::blank((Kind::NoteStatement, id.clone()), rrf);
        u.text = text;
        u.label = format!("{title} / {section}");
        u.at = created;
        u.project_id = project;
        u.sources = sources;
        u.strength = Some(strength_now("note", None, s, updated, now));
        out.push(u);
    }
    // notes without statements
    for (id, rrf) in by(Kind::Note) {
        let row: Option<(String, Option<String>, String, Option<String>, Option<String>, i64, f64)> = conn
            .query_row(
                "SELECT title, summary, substr(body_md, 1, 2000), space_id, project_id, updated_at, strength FROM notes WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
            )
            .ok();
        let Some((title, summary, body, space, project, updated, s)) = row else {
            continue;
        };
        if mask.as_of.is_some_and(|a| updated > a)
            || !mask.object_visible(conn, "note", id, space.as_deref())?
        {
            continue;
        }
        let mut st = conn.prepare_cached("SELECT DISTINCT record_id FROM provenance WHERE object_type = 'note' AND object_id = ?1 LIMIT 5")?;
        let sources: Vec<String> = st
            .query_map([id], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        let mut u = Unit::blank((Kind::Note, id.clone()), rrf);
        u.text = summary.filter(|s| !s.trim().is_empty()).unwrap_or(body);
        u.label = title;
        u.at = updated;
        u.project_id = project;
        u.sources = sources;
        u.strength = Some(strength_now("note", None, s, updated, now));
        out.push(u);
    }
    // facts
    for (id, rrf) in by(Kind::Fact) {
        let row: Option<(String, String, String, Option<i64>, i64, f64, i64)> = conn
            .query_row(
                "SELECT e.name, f.predicate, f.object_text, f.valid_from, f.recorded_at, f.strength, f.updated_at \
                   FROM facts f JOIN entities e ON e.id = f.subject_entity_id WHERE f.id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
            )
            .ok();
        let Some((subject, predicate, object, valid_from, recorded, s, updated)) = row else {
            continue;
        };
        if mask.as_of.is_some_and(|a| recorded > a)
            || !mask.object_visible(conn, "fact", id, None)?
        {
            continue;
        }
        let mut st = conn.prepare_cached("SELECT DISTINCT record_id FROM provenance WHERE object_type = 'fact' AND object_id = ?1 LIMIT 5")?;
        let sources: Vec<String> = st
            .query_map([id], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        let mut u = Unit::blank((Kind::Fact, id.clone()), rrf);
        let since = valid_from
            .map(|t| format!(" (since {})", super::pack::day(t, &jiff::tz::TimeZone::UTC)))
            .unwrap_or_default();
        u.text = format!("{subject} {} {object}{since}", predicate.replace('_', " "));
        u.label = subject;
        u.at = valid_from.unwrap_or(recorded);
        u.sources = sources;
        u.strength = Some(strength_now("fact", None, s, updated, now));
        out.push(u);
    }
    Ok(out)
}

fn sim(a: &Scored, b: &Scored, bags: &HashMap<Key, HashSet<String>>) -> f64 {
    match (bags.get(&a.key), bags.get(&b.key)) {
        (Some(x), Some(y)) => bow_cos(x, y),
        _ => 0.0,
    }
}

/// §18.6 without the cross-encoder: MMR over the top 30, neighbouring records joined, records
/// covered by a higher layer folded into it.
pub fn rerank(_conn: &Connection, units: Vec<Scored>, _q: &Understood) -> Result<Vec<Scored>> {
    let mut top: Vec<Scored> = units.into_iter().take(TOP).collect();
    // step 3 first: a record that is evidence of a statement or fact in the list joins it as source
    let covered: HashSet<String> = top
        .iter()
        .filter(|u| matches!(u.key.0, Kind::NoteStatement | Kind::Fact | Kind::Note))
        .flat_map(|u| u.sources.iter().cloned())
        .collect();
    top.retain(|u| !(u.key.0 == Kind::Record && covered.contains(&u.key.1)));
    // step 2: neighbouring records of one conversation become one excerpt (at most two records)
    let mut i = 0;
    while i < top.len() {
        if top[i].key.0 == Kind::Record && top[i].joined.is_none() {
            if let Some((conv, pos)) = top[i].conversation.clone() {
                let j = (i + 1..top.len()).find(|&j| {
                    top[j].key.0 == Kind::Record
                        && top[j].joined.is_none()
                        && top[j]
                            .conversation
                            .as_ref()
                            .is_some_and(|(c, p)| *c == conv && (p - pos).abs() == 1)
                });
                if let Some(j) = j {
                    let other = top.remove(j);
                    let u = &mut top[i];
                    u.joined = Some(other.key.1.clone());
                    u.joined_text = Some(other.text.clone());
                    u.sources.push(other.key.1);
                    u.final_score = u.final_score.max(other.final_score);
                    u.coverage = u.coverage.max(other.coverage);
                    if pos > other.conversation.as_ref().map_or(pos, |c| c.1) {
                        // keep the excerpt in conversation order
                        let mine = std::mem::take(&mut u.text);
                        u.text = other.text;
                        u.joined_text = Some(mine);
                    }
                }
            }
        }
        i += 1;
    }
    // step 2: MMR (λ = 0.7) on normalised scores
    let max = top.iter().map(|u| u.final_score).fold(0.0f64, f64::max);
    let bags: HashMap<Key, HashSet<String>> = top
        .iter()
        .map(|u| {
            let t = match &u.joined_text {
                Some(j) => format!("{} {j}", u.text),
                None => u.text.clone(),
            };
            (
                u.key.clone(),
                bag(&t.chars().take(4_000).collect::<String>()),
            )
        })
        .collect();
    let mut rest = top;
    let mut chosen: Vec<Scored> = Vec::new();
    while !rest.is_empty() {
        let mut best = (0usize, f64::MIN);
        for (k, u) in rest.iter().enumerate() {
            let rel = if max > 0.0 { u.final_score / max } else { 0.0 };
            let red = chosen
                .iter()
                .map(|s| sim(u, s, &bags))
                .fold(0.0f64, f64::max);
            let m = LAMBDA * rel - (1.0 - LAMBDA) * red;
            if m > best.1 {
                best = (k, m);
            }
        }
        chosen.push(rest.remove(best.0));
    }
    Ok(chosen)
}
