//! The channels of the hybrid search (05 §18.3). Every channel filters through the mask in SQL and
//! gives a ranked list of units; a unit is a record, a note statement, a note (when it has no
//! statements) or a fact. Decisions, dead ends and lessons a channel reaches are handed to the
//! mandatory share instead (§18.7).

use super::mask::Mask;
use super::query::Understood;
use super::{Env, Hidden, RecallRequest, Tuning};
use crate::embed::{self, SearchOpts};
use crate::error::Result;
use rusqlite::types::Value as Sql;
use rusqlite::{params_from_iter, Connection};
use std::collections::HashMap;

/// k of each channel (§18.3).
pub const K_BM25: usize = 50;
/// k of the vector channel.
pub const K_VECTOR: usize = 50;
/// k of the graph channel.
pub const K_GRAPH: usize = 40;
/// k of the project channel.
pub const K_PROJECT: usize = 15;
/// k of the recency channel.
pub const K_RECENCY: usize = 20;
/// k of the "first mention" channel of Ask (§19.1).
pub const K_FIRST: usize = 10;
/// Neighbours per node in the graph (§18.3).
pub const FAN_OUT: usize = 25;
/// The recency window (§18.3).
pub const RECENCY_MS: i64 = 14 * 86_400_000;

/// Kind of a unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// `records`.
    Record,
    /// `note_statements`.
    NoteStatement,
    /// A note without statements.
    Note,
    /// `facts`.
    Fact,
}

impl Kind {
    /// Name as in `recall_items.object_type`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Record => "record",
            Self::NoteStatement => "note_statement",
            Self::Note => "note",
            Self::Fact => "fact",
        }
    }
}

/// A unit: kind and id.
pub type Key = (Kind, String);

/// A channel (§18.3, §19.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Channel {
    /// Full text.
    Bm25,
    /// Embeddings.
    Vector,
    /// Entities, facts, links.
    Graph,
    /// The active project.
    Project,
    /// The last 14 days.
    Recency,
    /// The oldest hits (Ask, "when first").
    First,
}

impl Channel {
    /// `w_c` of §18.5.
    #[must_use]
    pub fn weight(self) -> f64 {
        match self {
            Self::Bm25 | Self::Vector | Self::First => 1.0,
            Self::Graph => 0.8,
            Self::Project => 0.7,
            Self::Recency => 0.3,
        }
    }

    /// Name for logs.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bm25 => "bm25",
            Self::Vector => "vector",
            Self::Graph => "graph",
            Self::Project => "project",
            Self::Recency => "recency",
            Self::First => "first",
        }
    }
}

/// What the channels found.
#[derive(Debug, Clone, Default)]
pub struct Found {
    /// Ranked lists, best first.
    pub lists: Vec<(Channel, Vec<Key>)>,
    /// Embedding cosine of a unit to the query (vector channel).
    pub cos: HashMap<Key, f64>,
    /// Decisions, dead ends and lessons the graph or the project reached: (type, id, weight).
    pub objects: Vec<(String, String, f64)>,
    /// Milliseconds per channel.
    pub timings: Vec<(&'static str, u32)>,
}

/// The query's embedding (cached), or `None` with `vector` in `degraded`: no provider, no active
/// set of this provider, a remote provider (a query never leaves the Mac for recall), or no answer.
pub fn query_vector(
    conn: &Connection,
    env: &Env<'_>,
    q: &Understood,
    degraded: &mut Vec<String>,
) -> Result<Option<Vec<f32>>> {
    let Some(embedder) = env.embedder else {
        degraded.push("vector".into());
        return Ok(None);
    };
    let Some(set) = embed::active_set(conn)? else {
        degraded.push("vector".into());
        return Ok(None);
    };
    if embedder.is_remote() || !set.matches(embedder) {
        degraded.push("vector".into());
        return Ok(None);
    }
    let key = super::sha_hex(&format!("{}\u{0}{}", embedder.model(), q.normalized));
    if let Some(v) = env.caches.and_then(|c| c.query_embeddings.get(&key)) {
        return Ok(Some(v.to_vec()));
    }
    match embedder.embed_query(&q.normalized) {
        Ok(v) if v.len() == set.dim => {
            let mut v = v;
            if !embed::normalize(&mut v) {
                degraded.push("vector".into());
                return Ok(None);
            }
            if let Some(c) = env.caches {
                c.query_embeddings
                    .insert(&key, std::sync::Arc::from(v.clone()), v.len() * 4);
            }
            Ok(Some(v))
        }
        _ => {
            degraded.push("vector".into());
            Ok(None)
        }
    }
}

fn push_unique(list: &mut Vec<Key>, k: Key) {
    if !list.contains(&k) {
        list.push(k);
    }
}

/// Run every channel (§18.3). The spec runs them concurrently; on one read connection they run one
/// after the other, each well inside its budget (measured, see the report in `docs`).
pub fn all(
    conn: &Connection,
    env: &Env<'_>,
    req: &RecallRequest,
    q: &Understood,
    mask: &Mask,
    qvec: Option<&[f32]>,
    tuning: Tuning,
) -> Result<Found> {
    let mut f = Found::default();
    if req.mode == super::RecallMode::LessonsOnly {
        return Ok(f);
    }
    let want_records = req.includes("evidence");
    let want_notes = req.includes("notes");
    if !(want_records || want_notes) {
        return Ok(f);
    }
    let mut t = std::time::Instant::now();
    let mut lap = |f: &mut Found, name: &'static str| {
        f.timings.push((name, super::elapsed_ms(t)));
        t = std::time::Instant::now();
    };
    f.lists.push((
        Channel::Bm25,
        bm25(conn, q, mask, want_records, want_notes)?,
    ));
    lap(&mut f, "bm25");
    if let Some(v) = qvec {
        let (list, cos) = vector(conn, v, mask, env)?;
        f.lists.push((Channel::Vector, list));
        f.cos = cos;
        lap(&mut f, "vector");
    }
    let (graph, objects) = graph(conn, q, mask, env.now_ms)?;
    f.lists.push((Channel::Graph, graph));
    f.objects = objects;
    lap(&mut f, "graph");
    if let Some(p) = &q.project {
        f.lists
            .push((Channel::Project, project(conn, &p.id, mask)?));
        lap(&mut f, "project");
    }
    f.lists
        .push((Channel::Recency, recency(conn, q, mask, env.now_ms)?));
    lap(&mut f, "recency");
    if tuning.first_mention && q.asks_first {
        f.lists
            .push((Channel::First, first_mention(conn, q, mask)?));
        lap(&mut f, "first");
    }
    if !want_records {
        for (_, l) in &mut f.lists {
            l.retain(|k| k.0 != Kind::Record);
        }
    }
    if !want_notes {
        for (_, l) in &mut f.lists {
            l.retain(|k| k.0 == Kind::Record);
        }
    }
    Ok(f)
}

/// BM25 over records and notes; user records × 1.2, notes × 1.3 (§18.3).
pub fn bm25(
    conn: &Connection,
    q: &Understood,
    mask: &Mask,
    records: bool,
    notes: bool,
) -> Result<Vec<Key>> {
    if q.fts.is_empty() {
        return Ok(Vec::new());
    }
    let mut scored: Vec<(f64, Key)> = Vec::new();
    if records {
        let (cond, args) = mask.record_sql("r");
        let mut all: Vec<Sql> = vec![Sql::Text(q.fts.clone())];
        all.extend(args);
        let mut st = conn.prepare_cached(&format!(
            "SELECT r.id, bm25(fts_records) AS s, r.author FROM fts_records f JOIN records r ON r.num = f.rowid \
              WHERE fts_records MATCH ? AND {cond} ORDER BY s LIMIT {}",
            K_BM25 * 2
        ))?;
        let rows = st.query_map(params_from_iter(all.iter()), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, f64>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (id, s, author) = row?;
            let w = if author == "human" { 1.2 } else { 1.0 };
            scored.push((-s * w, (Kind::Record, id)));
        }
    }
    if notes {
        for (s, k) in note_hits(conn, q, mask, K_BM25)? {
            scored.push((s * 1.3, k));
        }
    }
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let mut out = Vec::new();
    for (_, k) in scored {
        push_unique(&mut out, k);
        if out.len() >= K_BM25 {
            break;
        }
    }
    Ok(out)
}

/// Notes matching the query, as their best statements (or the note itself when it has none).
fn note_hits(conn: &Connection, q: &Understood, mask: &Mask, k: usize) -> Result<Vec<(f64, Key)>> {
    let mut st = conn.prepare_cached(&format!(
        "SELECT n.id, bm25(fts_notes, 5.0, 1.0) AS s, n.space_id, n.created_at FROM fts_notes f JOIN notes n ON n.num = f.rowid \
          WHERE fts_notes MATCH ?1 ORDER BY s LIMIT {k}"
    ))?;
    let rows = st.query_map([&q.fts], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, f64>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, i64>(3)?,
        ))
    })?;
    let mut notes = Vec::new();
    for row in rows {
        notes.push(row?);
    }
    let mut out = Vec::new();
    for (id, s, space, created) in notes {
        if mask.as_of.is_some_and(|a| created > a)
            || !mask.object_visible(conn, "note", &id, space.as_deref())?
        {
            continue;
        }
        let mut st = conn.prepare_cached(
            "SELECT id, text FROM note_statements WHERE note_id = ?1 AND retired_at IS NULL ORDER BY section, ord",
        )?;
        let stmts: Vec<(String, String)> = st
            .query_map([&id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<std::result::Result<_, _>>()?;
        if stmts.is_empty() {
            out.push((-s, (Kind::Note, id)));
            continue;
        }
        let mut best: Vec<(usize, String)> = stmts
            .into_iter()
            .map(|(sid, text)| {
                let lower = text.to_lowercase();
                let hits = q
                    .tokens
                    .iter()
                    .filter(|t| lower.contains(t.as_str()))
                    .count();
                (hits, sid)
            })
            .filter(|x| x.0 > 0)
            .collect();
        best.sort_by_key(|a| std::cmp::Reverse(a.0));
        for (i, (_, sid)) in best.into_iter().take(3).enumerate() {
            out.push((-s / (1.0 + i as f64), (Kind::NoteStatement, sid)));
        }
    }
    Ok(out)
}

/// Embeddings: chunks of records and notes, over-fetched twice and then filtered by the mask;
/// `min_sim` 0.30 (0.35 for bge-m3).
fn vector(
    conn: &Connection,
    v: &[f32],
    mask: &Mask,
    env: &Env<'_>,
) -> Result<(Vec<Key>, HashMap<Key, f64>)> {
    let Some(set) = embed::active_set(conn)? else {
        return Ok((Vec::new(), HashMap::new()));
    };
    let min = if env.embedder.is_some_and(|e| e.model().contains("bge")) {
        0.35
    } else {
        0.30
    };
    let hits = embed::search(
        conn,
        &set,
        v,
        &SearchOpts {
            k: K_VECTOR * 2,
            spaces: None,
            owner_type: None,
            min_sim: Some(min),
        },
    )?;
    let mut list = Vec::new();
    let mut cos = HashMap::new();
    for h in hits {
        let key = match h.owner_type.as_str() {
            "record" => {
                if !mask.record_visible(conn, &h.owner_id)? {
                    continue;
                }
                (Kind::Record, h.owner_id)
            }
            "note" => {
                let space: Option<String> = conn
                    .query_row(
                        "SELECT space_id FROM notes WHERE id = ?1",
                        [&h.owner_id],
                        |r| r.get(0),
                    )
                    .unwrap_or(None);
                if !mask.object_visible(conn, "note", &h.owner_id, space.as_deref())? {
                    continue;
                }
                (Kind::Note, h.owner_id)
            }
            _ => continue,
        };
        let c = f64::from(h.score);
        cos.entry(key.clone())
            .and_modify(|x: &mut f64| *x = x.max(c))
            .or_insert(c);
        push_unique(&mut list, key);
        if list.len() >= K_VECTOR {
            break;
        }
    }
    Ok((list, cos))
}

/// Graph (§18.3): from the seed entities one hop (facts, mentions, links) with the weight of the
/// edge, two hops at `0.5 · w1 · w2`; at most 25 neighbours per node.
#[allow(clippy::too_many_lines, reason = "one query per kind of edge")]
pub fn graph(
    conn: &Connection,
    q: &Understood,
    mask: &Mask,
    _now: i64,
) -> Result<(Vec<Key>, Vec<(String, String, f64)>)> {
    let mut score: HashMap<Key, f64> = HashMap::new();
    let mut objects: HashMap<(String, String), f64> = HashMap::new();
    if q.seeds.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let fact_cond = if let Some(t) = mask.as_of {
        format!(
            "f.recorded_at <= {t} AND (f.invalidated_at IS NULL OR f.invalidated_at > {t}) \
               AND (f.superseded_at IS NULL OR f.superseded_at > {t})"
        )
    } else {
        "f.status = 'active'".to_string()
    };
    let (rcond, rargs) = mask.record_sql("r");
    let mut frontier: Vec<(String, f64)> = q.seeds.iter().map(|s| (s.id.clone(), 1.0)).collect();
    let mut visited: std::collections::HashSet<String> =
        frontier.iter().map(|x| x.0.clone()).collect();
    for hop in 0..2 {
        let mut next: Vec<(String, f64)> = Vec::new();
        for (ent, w0) in &frontier {
            let w0 = *w0;
            // facts with this entity as subject or object
            let mut st = conn.prepare_cached(&format!(
                "SELECT f.id, f.confidence, CASE WHEN f.subject_entity_id = ?1 THEN f.object_entity_id ELSE f.subject_entity_id END \
                   FROM facts f WHERE (f.subject_entity_id = ?1 OR f.object_entity_id = ?1) AND {fact_cond} \
                  ORDER BY f.confidence * f.strength DESC LIMIT {FAN_OUT}"
            ))?;
            let facts: Vec<(String, f64, Option<String>)> = st
                .query_map([ent], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<std::result::Result<_, _>>()?;
            for (fid, conf, other) in facts {
                let w = if hop == 0 { w0 * conf } else { 0.5 * w0 * conf };
                *score.entry((Kind::Fact, fid)).or_default() += w;
                if let Some(o) = other {
                    if visited.insert(o.clone()) {
                        next.push((o, conf));
                    }
                }
            }
            // records that mention it
            let mut args: Vec<Sql> = vec![Sql::Text(ent.clone())];
            args.extend(rargs.iter().cloned());
            let mut st = conn.prepare_cached(&format!(
                "SELECT r.id, m.confidence FROM entity_mentions m JOIN records r ON r.id = m.record_id \
                  WHERE m.entity_id = ? AND {rcond} ORDER BY m.created_at DESC LIMIT {FAN_OUT}"
            ))?;
            let recs: Vec<(String, f64)> = st
                .query_map(params_from_iter(args.iter()), |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?
                .collect::<std::result::Result<_, _>>()?;
            for (rid, conf) in recs {
                let w = if hop == 0 { w0 * conf } else { 0.5 * w0 * conf };
                *score.entry((Kind::Record, rid)).or_default() += w;
            }
            // links of any kind
            let mut st = conn.prepare_cached(&format!(
                "SELECT to_type, to_id, weight FROM links WHERE from_type = 'entity' AND from_id = ?1 \
                 UNION ALL SELECT from_type, from_id, weight FROM links WHERE to_type = 'entity' AND to_id = ?1 \
                 ORDER BY 3 DESC LIMIT {FAN_OUT}"
            ))?;
            let links: Vec<(String, String, f64)> = st
                .query_map([ent], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<std::result::Result<_, _>>()?;
            for (ty, id, lw) in links {
                let lw = lw.min(1.0);
                let w = if hop == 0 { w0 * lw } else { 0.5 * w0 * lw };
                match ty.as_str() {
                    "entity" => {
                        if visited.insert(id.clone()) {
                            next.push((id, lw));
                        }
                    }
                    "record" => {
                        if mask.record_visible(conn, &id)? {
                            *score.entry((Kind::Record, id)).or_default() += w;
                        }
                    }
                    "note" => *score.entry((Kind::Note, id)).or_default() += w,
                    "fact" => *score.entry((Kind::Fact, id)).or_default() += w,
                    "decision" | "dead_end" | "lesson" => {
                        *objects.entry((ty, id)).or_default() += w;
                    }
                    _ => {}
                }
            }
        }
        next.sort_by(|a, b| b.1.total_cmp(&a.1));
        next.truncate(FAN_OUT);
        frontier = next;
        if frontier.is_empty() {
            break;
        }
    }
    let mut list: Vec<(Key, f64)> = score.into_iter().collect();
    list.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    list.truncate(K_GRAPH);
    let mut objects: Vec<(String, String, f64)> =
        objects.into_iter().map(|((t, i), w)| (t, i, w)).collect();
    objects.sort_by(|a, b| b.2.total_cmp(&a.2));
    Ok((list.into_iter().map(|x| x.0).collect(), objects))
}

/// The active project (§18.3): its note's WHERE IT STANDS statements and the last five user records
/// of its last session.
pub fn project(conn: &Connection, project_id: &str, mask: &Mask) -> Result<Vec<Key>> {
    let mut out = Vec::new();
    let mut st = conn.prepare_cached(
        "SELECT s.id FROM note_statements s JOIN notes n ON n.id = s.note_id \
          WHERE n.project_id = ?1 AND s.retired_at IS NULL AND upper(s.section) = 'WHERE IT STANDS' \
          ORDER BY s.ord LIMIT 10",
    )?;
    let ids: Vec<String> = st
        .query_map([project_id], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    for id in ids {
        push_unique(&mut out, (Kind::NoteStatement, id));
    }
    let conv: Option<String> = conn
        .query_row(
            "SELECT id FROM conversations WHERE project_id = ?1 AND not_mine = 0 ORDER BY ended_at DESC LIMIT 1",
            [project_id],
            |r| r.get(0),
        )
        .ok();
    if let Some(conv) = conv {
        let (cond, args) = mask.record_sql("r");
        let mut all: Vec<Sql> = vec![Sql::Text(conv)];
        all.extend(args);
        let mut st = conn.prepare_cached(&format!(
            "SELECT r.id FROM records r WHERE r.conversation_id = ? AND r.speaker = 'user' AND {cond} \
              ORDER BY r.position DESC, r.num DESC LIMIT 5"
        ))?;
        let rows: Vec<String> = st
            .query_map(params_from_iter(all.iter()), |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        for id in rows {
            push_unique(&mut out, (Kind::Record, id));
        }
    }
    out.truncate(K_PROJECT);
    Ok(out)
}

/// Recency (§18.3): records and notes of the last 14 days (in the project, else everywhere) that
/// hold a query token or mention a seed entity, newest first.
pub fn recency(conn: &Connection, q: &Understood, mask: &Mask, now: i64) -> Result<Vec<Key>> {
    let end = mask.as_of.unwrap_or(now);
    let from = end - RECENCY_MS;
    let mut scored: Vec<(i64, Key)> = Vec::new();
    let (cond, args) = mask.record_sql("r");
    let project = q.project.as_ref().map(|p| p.id.clone());
    if !q.fts.is_empty() {
        let mut all: Vec<Sql> = vec![Sql::Text(q.fts.clone()), Sql::Integer(from)];
        all.extend(args.iter().cloned());
        let pcond = if let Some(p) = &project {
            all.push(Sql::Text(p.clone()));
            " AND r.project_id = ?"
        } else {
            ""
        };
        let mut st = conn.prepare_cached(&format!(
            "SELECT r.id, r.created_at FROM fts_records f JOIN records r ON r.num = f.rowid \
              WHERE fts_records MATCH ? AND r.created_at >= ? AND {cond}{pcond} ORDER BY r.created_at DESC LIMIT {K_RECENCY}"
        ))?;
        let rows = st.query_map(params_from_iter(all.iter()), |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })?;
        for row in rows {
            let (id, at) = row?;
            scored.push((at, (Kind::Record, id)));
        }
    }
    if !q.seeds.is_empty() {
        let ids: Vec<String> = q.seeds.iter().map(|s| s.id.clone()).collect();
        let marks = vec!["?"; ids.len()].join(", ");
        let mut all: Vec<Sql> = ids.into_iter().map(Sql::Text).collect();
        all.push(Sql::Integer(from));
        all.extend(args.iter().cloned());
        let mut st = conn.prepare(&format!(
            "SELECT DISTINCT r.id, r.created_at FROM entity_mentions m JOIN records r ON r.id = m.record_id \
              WHERE m.entity_id IN ({marks}) AND m.created_at >= ? AND {cond} ORDER BY r.created_at DESC LIMIT {K_RECENCY}"
        ))?;
        let rows = st.query_map(params_from_iter(all.iter()), |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })?;
        for row in rows {
            let (id, at) = row?;
            scored.push((at, (Kind::Record, id)));
        }
    }
    if !q.fts.is_empty() {
        let mut st = conn.prepare_cached(&format!(
            "SELECT n.id, n.updated_at, n.space_id FROM fts_notes f JOIN notes n ON n.num = f.rowid \
              WHERE fts_notes MATCH ?1 AND n.updated_at >= ?2 AND n.updated_at <= ?3 ORDER BY n.updated_at DESC LIMIT {K_RECENCY}"
        ))?;
        let rows: Vec<(String, i64, Option<String>)> = st
            .query_map(rusqlite::params![q.fts, from, end], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?
            .collect::<std::result::Result<_, _>>()?;
        for (id, at, space) in rows {
            if mask.object_visible(conn, "note", &id, space.as_deref())? {
                scored.push((at, (Kind::Note, id)));
            }
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let mut out = Vec::new();
    for (_, k) in scored {
        push_unique(&mut out, k);
        if out.len() >= K_RECENCY {
            break;
        }
    }
    Ok(out)
}

/// The oldest records that match well (§19.1 "when first"): FTS hits holding at least 60 % of the
/// question's topic words, oldest first by `claimed_at ?? created_at`, the person's own words before
/// the assistant's ("when did *I* first …").
pub fn first_mention(conn: &Connection, q: &Understood, mask: &Mask) -> Result<Vec<Key>> {
    Ok(first_mentions(conn, q, mask, K_FIRST)?
        .into_iter()
        .map(|m| (Kind::Record, m.id))
        .collect())
}

/// A record that mentions the topic of a "when first" question.
#[derive(Debug, Clone, PartialEq)]
pub struct Mention {
    /// Record id.
    pub id: String,
    /// `claimed_at ?? created_at`, ms.
    pub at: i64,
    /// The date is claimed by an imported export.
    pub claimed: bool,
    /// `human`, `machine`, `quoted`.
    pub author: String,
    /// `user`, `assistant`, …
    pub speaker: String,
    /// The record's text (the first 4,000 characters).
    pub text: String,
}

/// The mentions of a question's topic in date order (`claimed_at ?? created_at`, then `num`): the
/// person's own (`author = 'human'`) first, then the others, at most `k` in all. A record counts when
/// it holds at least 60 % of the topic words. Deterministic: the same record gives the same list.
pub fn first_mentions(
    conn: &Connection,
    q: &Understood,
    mask: &Mask,
    k: usize,
) -> Result<Vec<Mention>> {
    let topic = super::query::topic_tokens(q);
    if topic.is_empty() || k == 0 {
        return Ok(Vec::new());
    }
    let (cond, args) = mask.record_sql("r");
    let need = ((topic.len() as f64 * 0.6).ceil() as usize).max(1);
    let mut human: Vec<Mention> = Vec::new();
    let mut other: Vec<Mention> = Vec::new();
    for author_human in [true, false] {
        let mut all: Vec<Sql> = vec![Sql::Text(super::query::fts_query(&topic, &[]))];
        all.extend(args.iter().cloned());
        let mut st = conn.prepare_cached(&format!(
            "SELECT r.id, coalesce(r.claimed_at, r.created_at), r.claimed_at IS NOT NULL, r.author, \
               coalesce(r.speaker, ''), substr(r.text, 1, 4000) \
             FROM fts_records f JOIN records r ON r.num = f.rowid \
             WHERE fts_records MATCH ? AND {cond} AND (r.author = 'human') = {} \
             ORDER BY coalesce(r.claimed_at, r.created_at) ASC, r.num ASC LIMIT 400",
            i32::from(author_human)
        ))?;
        let rows = st.query_map(params_from_iter(all.iter()), |r| {
            Ok(Mention {
                id: r.get(0)?,
                at: r.get(1)?,
                claimed: r.get(2)?,
                author: r.get(3)?,
                speaker: r.get(4)?,
                text: r.get(5)?,
            })
        })?;
        let into = if author_human { &mut human } else { &mut other };
        for row in rows {
            let m = row?;
            let lower = m.text.to_lowercase();
            if topic.iter().filter(|t| lower.contains(t.as_str())).count() >= need {
                into.push(m);
                if into.len() >= k {
                    break;
                }
            }
        }
    }
    human.extend(other);
    human.truncate(k);
    Ok(human)
}

/// Full-text hits the client may not read for their space (07 §2.4): a count, never more.
pub fn hidden(conn: &Connection, q: &Understood, mask: &Mask) -> Result<Option<Hidden>> {
    let Some((cond, args)) = mask.denied_sql("r") else {
        return Ok(None);
    };
    if q.fts.is_empty() {
        return Ok(None);
    }
    let mut all: Vec<Sql> = vec![Sql::Text(q.fts.clone())];
    all.extend(args);
    let n: i64 = conn.query_row(
        &format!(
            "SELECT count(*) FROM (SELECT 1 FROM fts_records f JOIN records r ON r.num = f.rowid \
               WHERE fts_records MATCH ? AND {cond} LIMIT 1000)"
        ),
        params_from_iter(all.iter()),
        |r| r.get(0),
    )?;
    Ok((n > 0).then(|| Hidden {
        count: u64::try_from(n).unwrap_or(0),
        reason: "space_not_allowed".into(),
    }))
}
