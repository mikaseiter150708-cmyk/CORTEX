//! Entity resolution (05 §6.1): which entity a newly read name is.
//!
//! Blocking finds up to fifteen candidates without comparing everything (same normal form, trigram
//! overlap, alias hit); each pair gets the score of §6.1; the table of §6.1 decides: merge on its own,
//! ask (a model, or the person through the Inbox), or a new entity. A merge is a row in
//! `entity_merges` with every moved row noted in `entity_merge_moves`, so [`undo_merge`] puts each one
//! back exactly.

use super::norm::{jaro_winkler, norm_name, trigram_jaccard, words};
use super::store::{self, Gazetteer, Known};
use crate::embed::{cosine, normalize, Embedder};
use crate::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// From this score on two entities of the same type are merged without asking.
pub const AUTO: f64 = 0.92;
/// From this score on someone is asked.
pub const ASK: f64 = 0.75;
/// Most candidates blocking hands to the score.
pub const MAX_CANDIDATES: usize = 15;
/// Trigram overlap from which a name is a candidate.
pub const TRIGRAM_MIN: f64 = 0.5;
/// A model's "same" or "different" counts from this confidence on (§6.3).
pub const VERDICT_MIN: f64 = 0.8;
/// How long a model's "different" keeps the same question from being asked again.
pub const DISTINCT_MS: i64 = 90 * 86_400_000;

/// The parts of a score.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scores {
    /// Jaro-Winkler of the normal forms, the best over names and aliases.
    pub name: f64,
    /// Cosine of the context embeddings; `None` when no embedding provider on this Mac exists.
    pub emb: Option<f64>,
    /// 1 same type, 0.5 related types, else 0.
    pub kind: f64,
    /// Jaccard of the projects both are named in.
    pub cooc: f64,
}

impl Scores {
    /// `0.40·s_name + 0.35·s_emb + 0.15·s_type + 0.10·s_cooc`. Without an embedding the other three
    /// parts keep their proportions (the sum is divided by 0.65), so that names can be told apart
    /// without a vector provider at all.
    #[must_use]
    pub fn score(&self) -> f64 {
        let rest = 0.40 * self.name + 0.15 * self.kind + 0.10 * self.cooc;
        match self.emb {
            Some(e) => rest + 0.35 * e,
            None => rest / 0.65,
        }
    }
}

/// `s_type` of §6.1.
#[must_use]
pub fn type_score(a: &str, b: &str) -> f64 {
    let related = |x: &str, y: &str| {
        matches!(
            (x, y),
            ("product", "tool")
                | ("tool", "product")
                | ("company", "project")
                | ("project", "company")
        )
    };
    if a == b {
        1.0
    } else if related(a, b) {
        0.5
    } else {
        0.0
    }
}

/// What the table of §6.1 says about a pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Merge without asking.
    Auto,
    /// Ask a model, or the person.
    Ask,
    /// A new entity.
    New,
}

/// Two people of whom at least one is known by a single name that the other shares: never merged
/// without asking (§6.1).
#[must_use]
pub fn single_name_person(kind_a: &str, kind_b: &str, norm_a: &str, norm_b: &str) -> bool {
    if kind_a != "person" || kind_b != "person" {
        return false;
    }
    let (a, b) = (words(norm_a), words(norm_b));
    (a.len() == 1 || b.len() == 1) && a.iter().any(|w| b.contains(w))
}

/// The table of §6.1.
#[must_use]
pub fn decide(s: &Scores, single_name: bool) -> Decision {
    let score = s.score();
    if single_name {
        return Decision::Ask;
    }
    if score >= AUTO && (s.kind - 1.0).abs() < f64::EPSILON {
        Decision::Auto
    } else if score >= ASK {
        Decision::Ask
    } else {
        Decision::New
    }
}

/// A name to resolve.
#[derive(Debug, Clone, PartialEq)]
pub struct NewName<'a> {
    /// Name.
    pub name: &'a str,
    /// Type.
    pub kind: &'a str,
    /// Other names.
    pub aliases: &'a [String],
    /// Its projects.
    pub projects: &'a [String],
    /// `name + description + two evidence sentences` (the context that is embedded).
    pub context: &'a str,
}

/// A candidate with its score.
#[derive(Debug, Clone, PartialEq)]
pub struct Match {
    /// The existing entity.
    pub entity: Known,
    /// Score parts.
    pub scores: Scores,
    /// What the table says.
    pub decision: Decision,
}

fn name_score(n: &NewName<'_>, c: &Known) -> f64 {
    let mine: Vec<String> = std::iter::once(n.name)
        .chain(n.aliases.iter().map(String::as_str))
        .map(norm_name)
        .collect();
    let theirs: Vec<String> = std::iter::once(&c.name)
        .chain(&c.aliases)
        .map(|s| norm_name(s))
        .collect();
    let mut best: f64 = 0.0;
    for a in &mine {
        for b in &theirs {
            best = best.max(jaro_winkler(a, b));
        }
    }
    best
}

/// Blocking of §6.1 step 1 over the known entities: same normal form, trigram overlap ≥ 0.5, an
/// alias hit, or — for people — a shared name. At most fifteen, the closest names first.
#[must_use]
pub fn block<'g>(gaz: &'g Gazetteer, n: &NewName<'_>) -> Vec<&'g Known> {
    let mine: BTreeSet<String> = std::iter::once(n.name)
        .chain(n.aliases.iter().map(String::as_str))
        .map(norm_name)
        .collect();
    let own = norm_name(n.name);
    let mut found: Vec<(f64, &Known)> = Vec::new();
    for c in gaz.all() {
        let theirs: Vec<String> = std::iter::once(&c.name)
            .chain(&c.aliases)
            .map(|s| norm_name(s))
            .collect();
        // two people who share a name (the first name alone, §6.1) are looked at even when the rest
        // of the names is far apart
        let shared_name = n.kind == "person"
            && c.kind == "person"
            && words(&own).iter().any(|w| words(&theirs[0]).contains(w));
        let hit = shared_name
            || theirs.iter().any(|t| mine.contains(t))
            || trigram_jaccard(&own, &theirs[0]) >= TRIGRAM_MIN;
        if hit {
            found.push((name_score(n, c), c));
        }
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.id.cmp(&b.1.id)));
    found
        .into_iter()
        .take(MAX_CANDIDATES)
        .map(|(_, c)| c)
        .collect()
}

fn jaccard(a: &[String], b: &[String]) -> f64 {
    let (x, y): (BTreeSet<&String>, BTreeSet<&String>) = (a.iter().collect(), b.iter().collect());
    super::norm::ratio(x.intersection(&y).count(), x.union(&y).count())
}

/// The context of an existing entity as it is embedded.
pub fn entity_context(conn: &Connection, k: &Known) -> Result<String> {
    let ev = store::entity_evidence(conn, &k.id, 2)?;
    let mut s = k.name.clone();
    if let Some(d) = &k.description {
        s.push_str(". ");
        s.push_str(d);
    }
    for c in store::context_sentences(conn, &ev, 2)? {
        s.push_str(". ");
        s.push_str(&c);
    }
    Ok(s)
}

fn embed(e: &dyn Embedder, texts: &[String]) -> Option<Vec<Vec<f32>>> {
    let prefix = e.doc_prefix().unwrap_or_default();
    let inputs: Vec<String> = texts.iter().map(|t| format!("{prefix}{t}")).collect();
    match e.embed(&inputs) {
        Ok(mut vs) if vs.len() == inputs.len() => {
            for v in &mut vs {
                normalize(v);
            }
            Some(vs)
        }
        Ok(_) => None,
        Err(err) => {
            tracing::warn!(event = "facts.embed_failed", error = %err);
            None
        }
    }
}

/// Score a name against the entities blocking found; the best first. `embedder` must run on this
/// Mac (the caller checks).
pub fn candidates(
    conn: &Connection,
    gaz: &Gazetteer,
    n: &NewName<'_>,
    embedder: Option<&dyn Embedder>,
) -> Result<Vec<Match>> {
    let blocked = block(gaz, n);
    if blocked.is_empty() {
        return Ok(Vec::new());
    }
    let vectors = match embedder {
        Some(e) => {
            let mut texts = vec![n.context.to_string()];
            for c in &blocked {
                texts.push(entity_context(conn, c)?);
            }
            embed(e, &texts)
        }
        None => None,
    };
    let own = norm_name(n.name);
    let mut out = Vec::with_capacity(blocked.len());
    for (i, c) in blocked.into_iter().enumerate() {
        let scores = Scores {
            name: name_score(n, c),
            emb: vectors
                .as_ref()
                .map(|v| f64::from(cosine(&v[0], &v[i + 1])).clamp(0.0, 1.0)),
            kind: type_score(n.kind, &c.kind),
            cooc: jaccard(n.projects, &store::projects_of(conn, &c.id)?),
        };
        let single = single_name_person(n.kind, &c.kind, &own, &norm_name(&c.name));
        out.push(Match {
            entity: c.clone(),
            decision: decide(&scores, single),
            scores,
        });
    }
    // a person known by one name is always asked about, whatever the score says
    out.sort_by(|a, b| {
        b.scores
            .score()
            .total_cmp(&a.scores.score())
            .then_with(|| a.entity.id.cmp(&b.entity.id))
    });
    Ok(out)
}

/// Did a person separate these two (an undone merge, or "different" in the Inbox)? Such a pair is
/// never proposed again.
pub fn separated(conn: &Connection, a: &str, b: &str) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM entity_merges WHERE undone_at IS NOT NULL \
                          AND ((kept_id = ?1 AND merged_id = ?2) OR (kept_id = ?2 AND merged_id = ?1))) \
             OR EXISTS (SELECT 1 FROM human_overrides WHERE object_type = 'entity' AND field = 'distinct_from' \
                          AND ((object_id = ?1 AND value = ?2) OR (object_id = ?2 AND value = ?1)))",
        params![a, b],
        |r| r.get(0),
    )?)
}

/// Did a model say "different" about these two within the last 90 days (§6.3)?
pub fn machine_distinct(conn: &Connection, a: &str, b: &str, now: i64) -> Result<bool> {
    let (x, y) = store::pair(a, b);
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM entity_pair_marks WHERE a_id = ?1 AND b_id = ?2 AND kind = 'er_distinct' \
                          AND created_at > ?3)",
        params![x, y, now - DISTINCT_MS],
        |r| r.get(0),
    )?)
}

/// Note a model's "different" (not binding for the person).
pub fn mark_machine_distinct(
    conn: &Connection,
    a: &str,
    b: &str,
    confidence: f64,
    reason: &str,
    run_id: Option<&str>,
    now: i64,
) -> Result<()> {
    let (x, y) = store::pair(a, b);
    conn.execute(
        "INSERT INTO entity_pair_marks(a_id, b_id, kind, confidence, reason, run_id, created_at) \
         VALUES (?1, ?2, 'er_distinct', ?3, ?4, ?5, ?6) \
         ON CONFLICT(a_id, b_id, kind) DO UPDATE SET confidence = excluded.confidence, reason = excluded.reason, \
           run_id = excluded.run_id, created_at = excluded.created_at",
        params![x, y, confidence, reason, run_id, now],
    )?;
    Ok(())
}

fn log_move(conn: &Connection, merge_id: i64, table: &str, key: &Value) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO entity_merge_moves(merge_id, table_name, row_key) VALUES (?1, ?2, ?3)",
        params![merge_id, table, key.to_string()],
    )?;
    Ok(())
}

fn ids(conn: &Connection, sql: &str, id: &str) -> Result<Vec<String>> {
    let mut st = conn.prepare(sql)?;
    let rows = st.query_map([id], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Merge `merged` into `kept` (§6.1 step 4): facts, links, provenance and mentions move to `kept`,
/// its names become aliases of `kept`, and it stays as a row with `merged_into` for undo. Returns the
/// id of the `entity_merges` row.
pub fn merge(
    conn: &Connection,
    kept: &str,
    merged: &str,
    score: Option<f64>,
    method: &str,
    run_id: Option<&str>,
    now: i64,
) -> Result<i64> {
    conn.execute(
        "INSERT INTO entity_merges(kept_id, merged_id, score, method, run_id, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![kept, merged, score, method, run_id, now],
    )?;
    let merge_id = conn.last_insert_rowid();
    for (table, select, update) in [
        (
            "facts.subject",
            "SELECT id FROM facts WHERE subject_entity_id = ?1",
            "UPDATE facts SET subject_entity_id = ?2 WHERE id = ?1",
        ),
        (
            "facts.object",
            "SELECT id FROM facts WHERE object_entity_id = ?1",
            "UPDATE facts SET object_entity_id = ?2 WHERE id = ?1",
        ),
        (
            "links.from",
            "SELECT id FROM links WHERE from_type = 'entity' AND from_id = ?1",
            "UPDATE OR IGNORE links SET from_id = ?2 WHERE id = ?1 AND NOT (to_type = 'entity' AND to_id = ?2)",
        ),
        (
            "links.to",
            "SELECT id FROM links WHERE to_type = 'entity' AND to_id = ?1",
            "UPDATE OR IGNORE links SET to_id = ?2 WHERE id = ?1 AND NOT (from_type = 'entity' AND from_id = ?2)",
        ),
    ] {
        for id in ids(conn, select, merged)? {
            if conn.execute(update, params![id, kept])? > 0 {
                log_move(conn, merge_id, table, &json!({"id": id}))?;
            }
        }
    }
    {
        let mut st = conn
            .prepare("SELECT id FROM provenance WHERE object_type = 'entity' AND object_id = ?1")?;
        let rows: Vec<i64> = st
            .query_map([merged], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        for id in rows {
            if conn.execute(
                "UPDATE OR IGNORE provenance SET object_id = ?2 WHERE id = ?1",
                params![id, kept],
            )? > 0
            {
                log_move(conn, merge_id, "provenance", &json!({"id": id}))?;
            }
        }
    }
    {
        let mut st =
            conn.prepare("SELECT record_id, start_char FROM entity_mentions WHERE entity_id = ?1")?;
        let rows: Vec<(String, i64)> = st
            .query_map([merged], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<std::result::Result<_, _>>()?;
        for (record, start) in rows {
            let moved = conn.execute(
                "UPDATE OR IGNORE entity_mentions SET entity_id = ?4 WHERE entity_id = ?1 AND record_id = ?2 AND start_char = ?3",
                params![merged, record, start, kept],
            )?;
            if moved > 0 {
                log_move(
                    conn,
                    merge_id,
                    "entity_mentions",
                    &json!({"record_id": record, "start_char": start}),
                )?;
            }
        }
    }
    let mut names: Vec<String> =
        vec![
            conn.query_row("SELECT name FROM entities WHERE id = ?1", [merged], |r| {
                r.get(0)
            })?,
        ];
    names.extend(ids(
        conn,
        "SELECT alias FROM entity_aliases WHERE entity_id = ?1",
        merged,
    )?);
    for name in names {
        if store::add_alias(conn, kept, &name, "merge", now)? {
            log_move(
                conn,
                merge_id,
                "entity_aliases",
                &json!({"alias_norm": store::fp_norm(&name)}),
            )?;
        }
    }
    conn.execute(
        "UPDATE entities SET status = 'merged', merged_into = ?2, updated_at = ?3 WHERE id = ?1",
        params![merged, kept, now],
    )?;
    store::recount(conn, kept, now)?;
    store::recount(conn, merged, now)?;
    Ok(merge_id)
}

/// Take a merge back: every moved row returns to the entity it came from, the aliases the merge added
/// go, and the merged entity is active again. The pair is never proposed again ([`separated`]).
/// `false` when the merge is unknown or already undone.
pub fn undo_merge(conn: &Connection, merge_id: i64, now: i64) -> Result<bool> {
    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT kept_id, merged_id FROM entity_merges WHERE id = ?1 AND undone_at IS NULL",
            [merge_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((kept, merged)) = row else {
        return Ok(false);
    };
    let moves: Vec<(String, String)> = {
        let mut st =
            conn.prepare("SELECT table_name, row_key FROM entity_merge_moves WHERE merge_id = ?1")?;
        let rows = st.query_map([merge_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    // the row is active again before its aliases and mentions come back
    conn.execute(
        "UPDATE entities SET status = 'active', merged_into = NULL, updated_at = ?2 WHERE id = ?1",
        params![merged, now],
    )?;
    for (table, key) in moves {
        let key: Value = serde_json::from_str(&key).unwrap_or(Value::Null);
        let id = key.get("id").and_then(Value::as_str).unwrap_or_default();
        match table.as_str() {
            "facts.subject" => {
                conn.execute(
                    "UPDATE facts SET subject_entity_id = ?2 WHERE id = ?1 AND subject_entity_id = ?3",
                    params![id, merged, kept],
                )?;
            }
            "facts.object" => {
                conn.execute(
                    "UPDATE facts SET object_entity_id = ?2 WHERE id = ?1 AND object_entity_id = ?3",
                    params![id, merged, kept],
                )?;
            }
            "links.from" => {
                conn.execute(
                    "UPDATE OR IGNORE links SET from_id = ?2 WHERE id = ?1 AND from_id = ?3",
                    params![id, merged, kept],
                )?;
            }
            "links.to" => {
                conn.execute(
                    "UPDATE OR IGNORE links SET to_id = ?2 WHERE id = ?1 AND to_id = ?3",
                    params![id, merged, kept],
                )?;
            }
            "provenance" => {
                conn.execute(
                    "UPDATE OR IGNORE provenance SET object_id = ?2 WHERE id = ?1 AND object_id = ?3",
                    params![key.get("id").and_then(Value::as_i64), merged, kept],
                )?;
            }
            "entity_mentions" => {
                conn.execute(
                    "UPDATE OR IGNORE entity_mentions SET entity_id = ?4 WHERE entity_id = ?1 AND record_id = ?2 AND start_char = ?3",
                    params![
                        kept,
                        key.get("record_id").and_then(Value::as_str),
                        key.get("start_char").and_then(Value::as_i64),
                        merged
                    ],
                )?;
            }
            "entity_aliases" => {
                conn.execute(
                    "DELETE FROM entity_aliases WHERE entity_id = ?1 AND alias_norm = ?2 AND origin = 'merge'",
                    params![kept, key.get("alias_norm").and_then(Value::as_str)],
                )?;
            }
            _ => {}
        }
    }
    conn.execute(
        "UPDATE entity_merges SET undone_at = ?2 WHERE id = ?1",
        params![merge_id, now],
    )?;
    store::refresh_aliases(conn, &kept, now)?;
    store::recount(conn, &kept, now)?;
    store::recount(conn, &merged, now)?;
    Ok(true)
}

/// The person says two entities are the same thing: merge (method `user`), note the decision, close
/// the question.
pub fn user_same(conn: &Connection, kept: &str, merged: &str, now: i64) -> Result<i64> {
    let id = merge(conn, kept, merged, None, "user", None, now)?;
    store::human_override(conn, "entity", merged, "merged_into", Some(kept), now)?;
    for (a, b) in [(kept, merged), (merged, kept)] {
        conn.execute(
            "UPDATE inbox_items SET status = 'resolved', resolution = ?3, resolved_at = ?4 \
              WHERE kind = 'entity_merge' AND object_type = 'entity' AND object_id = ?1 AND status = 'open' \
                AND json_extract(payload_json, '$.candidate.id') = ?2",
            params![a, b, json!({"answer": "same"}).to_string(), now],
        )?;
    }
    Ok(id)
}

/// The person says two entities are different things: noted, never proposed again, question closed.
pub fn user_different(conn: &Connection, a: &str, b: &str, now: i64) -> Result<()> {
    store::human_override(conn, "entity", a, "distinct_from", Some(b), now)?;
    for (x, y) in [(a, b), (b, a)] {
        conn.execute(
            "UPDATE inbox_items SET status = 'resolved', resolution = ?3, resolved_at = ?4 \
              WHERE kind = 'entity_merge' AND object_type = 'entity' AND object_id = ?1 AND status = 'open' \
                AND json_extract(payload_json, '$.candidate.id') = ?2",
            params![x, y, json!({"answer": "different"}).to_string(), now],
        )?;
    }
    Ok(())
}

/// The Inbox card of §6.4: "Is *A* the same as *B*?" with two context sentences each.
pub fn ask_person(
    conn: &Connection,
    new_id: &str,
    existing: &str,
    score: f64,
    why: &str,
    now: i64,
) -> Result<String> {
    let a = store::entity_card(conn, new_id)?;
    let b = store::entity_card(conn, existing)?;
    let payload = json!({
        "question": format!("Is {} the same as {}?", a["name"].as_str().unwrap_or_default(), b["name"].as_str().unwrap_or_default()),
        "entity": a,
        "candidate": b,
        "score": score,
        "reason": why,
        "buttons": ["Same", "Different", "Skip"],
    });
    store::inbox(conn, "entity_merge", ("entity", new_id), &payload, 0, now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn score_and_table_of_6_1() {
        // the example of §6.4: tauri v2 against Tauri
        let s = Scores {
            name: 1.0,
            emb: Some(0.81),
            kind: 1.0,
            cooc: 0.6,
        };
        assert!(
            (s.score() - 0.8935).abs() < 1e-9,
            "0.40 + 0.2835 + 0.15 + 0.06 = {}",
            s.score()
        );
        assert_eq!(decide(&s, false), Decision::Ask);
        let auto = Scores {
            emb: Some(0.95),
            cooc: 1.0,
            ..s
        };
        assert!(auto.score() >= AUTO);
        assert_eq!(decide(&auto, false), Decision::Auto);
        // the same score with related types is never merged alone
        let related = Scores {
            name: 1.0,
            emb: Some(1.0),
            kind: 0.5,
            cooc: 1.0,
        };
        assert!(related.score() >= AUTO);
        assert_eq!(decide(&related, false), Decision::Ask);
        let far = Scores {
            name: 0.7,
            emb: Some(0.5),
            kind: 1.0,
            cooc: 0.0,
        };
        assert_eq!(decide(&far, false), Decision::New);
        // a person known by the first name alone: always asked
        assert!(single_name_person(
            "person",
            "person",
            "sara",
            "sara keller"
        ));
        assert!(single_name_person("person", "person", "sara", "sara"));
        assert!(!single_name_person(
            "person",
            "person",
            "sara keller",
            "sara keller"
        ));
        assert!(!single_name_person("tool", "tool", "tauri", "tauri"));
        assert_eq!(decide(&auto, true), Decision::Ask);
        assert_eq!(decide(&far, true), Decision::Ask);
        // without an embedding the other parts keep their proportions
        let none = Scores { emb: None, ..s };
        assert!((none.score() - (0.4 + 0.15 + 0.06) / 0.65).abs() < 1e-9);
        assert_eq!(type_score("tool", "tool"), 1.0);
        assert_eq!(type_score("product", "tool"), 0.5);
        assert_eq!(type_score("company", "project"), 0.5);
        assert_eq!(type_score("person", "tool"), 0.0);
    }

    #[test]
    fn blocking_finds_same_form_trigram_and_alias() {
        let mut gaz = Gazetteer::default();
        for (id, name, aliases) in [
            ("ent_A", "Tauri", vec!["tauri 2"]),
            ("ent_B", "Clx Visuals GmbH", vec![]),
            ("ent_C", "Blender", vec!["b3d"]),
            ("ent_D", "Houdini", vec![]),
        ] {
            gaz.add(&Known {
                id: id.into(),
                name: name.into(),
                kind: "tool".into(),
                aliases: aliases.into_iter().map(String::from).collect(),
                description: None,
                by_user: false,
            });
        }
        let name = |name: &'static str, aliases: &'static [String]| NewName {
            name,
            kind: "tool",
            aliases,
            projects: &[],
            context: "",
        };
        let ids = |n: &NewName<'_>| {
            block(&gaz, n)
                .into_iter()
                .map(|k| k.id.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ids(&name("tauri v2", &[])),
            vec!["ent_A"],
            "same normal form"
        );
        assert_eq!(
            ids(&name("Clx Visual", &[])),
            vec!["ent_B"],
            "trigram overlap"
        );
        assert_eq!(ids(&name("B3D", &[])), vec!["ent_C"], "alias hit");
        assert_eq!(ids(&name("Nuke", &[])), [] as [&str; 0]);
    }
}
