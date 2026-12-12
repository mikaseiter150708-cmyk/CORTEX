//! The rows of the entities-and-facts step: conversations to read, candidates, entities with their
//! aliases, mentions and provenance, facts, links, Inbox items.

use super::norm::{norm_name, norm_text};
use super::{EntityDraft, Evidence, FactDraft, Ref, Turn};
use crate::exclude::AI_READABLE_SQL;
use crate::ids::new_id;
use crate::llm::AiAccess;
use crate::Result;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde_json::{json, Value};
use std::collections::HashMap;
use unicode_normalization::UnicodeNormalization;

/// A conversation counts as resting when nothing was added for this long (05 §1.2).
pub const REST_MS: i64 = 10 * 60 * 1000;

fn int(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// `norm_fp_v1` of a name (03 §4.2) for `entities.name_norm`.
#[must_use]
pub fn fp_norm(name: &str) -> String {
    name.nfkc()
        .collect::<String>()
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// ------------------------------------------------------------------------------- conversations

/// What the step needs to know about a conversation.
#[derive(Debug, Clone, PartialEq)]
pub struct ConvInfo {
    /// `conv_…`
    pub id: String,
    /// Title.
    pub title: Option<String>,
    /// Name of its space.
    pub space: Option<String>,
    /// Its project.
    pub project_id: Option<String>,
    /// Name of the project.
    pub project: Option<String>,
    /// Folder of the project.
    pub project_path: Option<String>,
    /// The project's entity, if it has one.
    pub project_entity: Option<String>,
    /// First record (ms).
    pub started_at: i64,
    /// Last record (ms).
    pub ended_at: i64,
}

/// Read a conversation's frame.
pub fn conv(conn: &Connection, id: &str) -> Result<Option<ConvInfo>> {
    Ok(conn
        .query_row(
            "SELECT c.id, c.title, s.name, c.project_id, p.name, p.path, p.entity_id, c.started_at, c.ended_at \
               FROM conversations c LEFT JOIN spaces s ON s.id = c.space_id \
               LEFT JOIN projects p ON p.id = c.project_id WHERE c.id = ?1",
            [id],
            |r| {
                Ok(ConvInfo {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    space: r.get(2)?,
                    project_id: r.get(3)?,
                    project: r.get(4)?,
                    project_path: r.get(5)?,
                    project_entity: r.get(6)?,
                    started_at: r.get(7)?,
                    ended_at: r.get(8)?,
                })
            },
        )
        .optional()?)
}

/// The records of a conversation an AI may read, in their order.
pub fn turns(conn: &Connection, conversation_id: &str) -> Result<Vec<Turn>> {
    let mut st = conn.prepare_cached(&format!(
        "SELECT id, num, speaker, text, created_at, sealed_at, lang FROM records \
          WHERE conversation_id = ?1 AND branch = 'active' AND {AI_READABLE_SQL} ORDER BY created_at, num"
    ))?;
    let rows = st.query_map([conversation_id], |r| {
        Ok(Turn {
            id: r.get(0)?,
            num: r.get(1)?,
            speaker: r.get(2)?,
            // the echo rule (spec 25 §6)
            text: crate::echo::blanked(r.get(3)?),
            created_at: r.get(4)?,
            sealed_at: r.get(5)?,
            lang: r.get(6)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

const DUE: &str = "FROM conversations c \
    WHERE c.not_mine = 0 AND (?1 IS NULL OR c.id > ?1) AND (c.resting = 1 OR c.ended_at <= ?2) \
      AND EXISTS (SELECT 1 FROM records r WHERE r.conversation_id = c.id \
                    AND r.is_current = 1 AND r.hidden = 0 AND r.ai_excluded = 0) \
      AND coalesce((SELECT s.last_record_num FROM extract_scans s WHERE s.conversation_id = c.id), -1) \
          < (SELECT max(r.num) FROM records r WHERE r.conversation_id = c.id)";

/// Conversations job J2 has to read: resting, and grown since they were last read. In the order of
/// their ids, after `after`.
pub fn due(conn: &Connection, after: Option<&str>, now: i64, limit: usize) -> Result<Vec<String>> {
    let mut st = conn.prepare_cached(&format!("SELECT c.id {DUE} ORDER BY c.id LIMIT ?3"))?;
    let rows = st.query_map(params![after, now - REST_MS, int(limit)], |r| r.get(0))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// How many conversations are due.
pub fn due_count(conn: &Connection, after: Option<&str>, now: i64) -> Result<u64> {
    let n: i64 = conn.query_row(
        &format!("SELECT count(*) {DUE}"),
        params![after, now - REST_MS],
        |r| r.get(0),
    )?;
    Ok(u64::try_from(n).unwrap_or(0))
}

/// Note that a conversation was read, up to its newest record.
pub fn mark_scanned(
    conn: &Connection,
    conversation_id: &str,
    run_id: &str,
    now: i64,
) -> Result<()> {
    conn.execute(
        "INSERT INTO extract_scans(conversation_id, last_record_num, scanned_at, run_id) \
         SELECT ?1, coalesce(max(num), 0), ?2, ?3 FROM records WHERE conversation_id = ?1 \
         ON CONFLICT(conversation_id) DO UPDATE SET last_record_num = excluded.last_record_num, \
           scanned_at = excluded.scanned_at, run_id = excluded.run_id",
        params![conversation_id, now, run_id],
    )?;
    Ok(())
}

/// The strictest `ai_access` of the spaces these records are in; a record without a space counts as
/// `local_only` until it is classified (04 §5, D-047).
pub fn access_of(conn: &Connection, record_ids: &[String]) -> Result<AiAccess> {
    let mut worst = AiAccess::All;
    let mut st = conn.prepare_cached(
        "SELECT s.ai_access FROM records r LEFT JOIN spaces s ON s.id = r.space_id WHERE r.id = ?1",
    )?;
    for id in record_ids {
        let a: Option<Option<String>> = st.query_row([id], |r| r.get(0)).optional()?;
        let access = a
            .flatten()
            .map_or(AiAccess::LocalOnly, |s| AiAccess::parse(&s));
        if !access.allows(crate::llm::Target::Local) {
            return Ok(access);
        }
        if !access.allows(crate::llm::Target::Remote) {
            worst = access;
        }
    }
    Ok(worst)
}

// ------------------------------------------------------------------------------------ gazetteer

/// An entity that exists.
#[derive(Debug, Clone, PartialEq)]
pub struct Known {
    /// `ent_…`
    pub id: String,
    /// Name.
    pub name: String,
    /// Type (`entity_types.key`).
    pub kind: String,
    /// Other names.
    pub aliases: Vec<String>,
    /// Description or summary.
    pub description: Option<String>,
    /// Set by a person.
    pub by_user: bool,
}

/// The known names (05 §5.1): every active entity under its name and its aliases, looked up by whole
/// words. The person's own entity is not in it.
#[derive(Debug, Clone, Default)]
pub struct Gazetteer {
    /// The entities.
    pub entities: Vec<Known>,
    by_phrase: HashMap<String, usize>,
    by_id: HashMap<String, usize>,
    /// Most words a name has.
    pub max_words: usize,
}

impl Gazetteer {
    /// Read every active entity.
    pub fn load(conn: &Connection) -> Result<Self> {
        let mut g = Self::default();
        let mut st = conn.prepare(
            "SELECT id, name, type, aliases, coalesce(description, summary), created_by FROM entities \
              WHERE status = 'active' AND is_self = 0 ORDER BY num",
        )?;
        let rows = st.query_map([], |r| {
            let aliases: String = r.get(3)?;
            let by: String = r.get(5)?;
            Ok(Known {
                id: r.get(0)?,
                name: r.get(1)?,
                kind: r.get(2)?,
                aliases: serde_json::from_str(&aliases).unwrap_or_default(),
                description: r.get(4)?,
                by_user: by == "user",
            })
        })?;
        for k in rows {
            g.add(&k?);
        }
        Ok(g)
    }

    /// Add an entity, or its new names.
    pub fn add(&mut self, k: &Known) {
        let at = if let Some(i) = self.by_id.get(&k.id) {
            self.entities[*i] = k.clone();
            *i
        } else {
            self.entities.push(k.clone());
            self.by_id.insert(k.id.clone(), self.entities.len() - 1);
            self.entities.len() - 1
        };
        for name in std::iter::once(&k.name).chain(&k.aliases) {
            let phrase = norm_text(name);
            if phrase.chars().count() < 3 {
                continue;
            }
            self.max_words = self.max_words.max(phrase.split(' ').count());
            self.by_phrase.entry(phrase).or_insert(at);
        }
    }

    /// Forget an entity (it was merged away).
    pub fn remove(&mut self, id: &str) {
        if let Some(i) = self.by_id.remove(id) {
            self.by_phrase.retain(|_, at| *at != i);
        }
    }

    /// The entity known under these words (already in the form of [`norm_text`]).
    #[must_use]
    pub fn find(&self, phrase: &str) -> Option<&Known> {
        self.by_phrase.get(phrase).map(|i| &self.entities[*i])
    }

    /// The entity with this id.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Known> {
        self.by_id.get(id).map(|i| &self.entities[*i])
    }

    /// Every entity still in it.
    pub fn all(&self) -> impl Iterator<Item = &Known> {
        self.by_id.values().map(|i| &self.entities[*i])
    }
}

// ----------------------------------------------------------------------------------- candidates

/// An entity candidate as stored.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityCandidate {
    /// `ecd_…`
    pub id: String,
    /// Where it was read.
    pub conversation_id: Option<String>,
    /// The reading.
    pub draft: EntityDraft,
    /// `rule` or `llm`.
    pub extracted_by: String,
}

fn evidence_json(e: &[Evidence]) -> String {
    serde_json::to_string(e).unwrap_or_else(|_| "[]".to_string())
}

/// Store an entity candidate.
pub fn add_entity_candidate(
    conn: &Connection,
    conversation_id: &str,
    d: &EntityDraft,
    by: &str,
    run_id: &str,
    now: i64,
) -> Result<String> {
    let id = new_id("ecd");
    conn.execute(
        "INSERT INTO entity_candidates(id, conversation_id, name, type, known_id, aliases, description, \
           evidence_json, mentions, extracted_by, run_id, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            id,
            conversation_id,
            d.name,
            d.kind,
            d.known_id,
            serde_json::to_string(&d.aliases).unwrap_or_else(|_| "[]".to_string()),
            d.description,
            evidence_json(&d.evidence),
            i64::from(d.mentions.max(1)),
            by,
            run_id,
            now
        ],
    )?;
    Ok(id)
}

/// Ids of the entity candidates nobody decided yet, oldest first.
pub fn pending_entities(conn: &Connection) -> Result<Vec<String>> {
    let mut st = conn.prepare(
        "SELECT id FROM entity_candidates WHERE status = 'pending' ORDER BY created_at, id",
    )?;
    let rows = st.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// One entity candidate that is still pending.
pub fn entity_candidate(conn: &Connection, id: &str) -> Result<Option<EntityCandidate>> {
    Ok(conn
        .query_row(
            "SELECT id, conversation_id, name, type, known_id, aliases, description, evidence_json, mentions, \
                    extracted_by FROM entity_candidates WHERE id = ?1 AND status = 'pending'",
            [id],
            |r| {
                let aliases: String = r.get(5)?;
                let evidence: String = r.get(7)?;
                let mentions: i64 = r.get(8)?;
                Ok(EntityCandidate {
                    id: r.get(0)?,
                    conversation_id: r.get(1)?,
                    draft: EntityDraft {
                        name: r.get(2)?,
                        kind: r.get(3)?,
                        known_id: r.get(4)?,
                        aliases: serde_json::from_str(&aliases).unwrap_or_default(),
                        description: r.get(6)?,
                        evidence: serde_json::from_str(&evidence).unwrap_or_default(),
                        mentions: u32::try_from(mentions).unwrap_or(1),
                    },
                    extracted_by: r.get(9)?,
                })
            },
        )
        .optional()?)
}

/// Note what became of an entity candidate.
pub fn decide_entity(
    conn: &Connection,
    id: &str,
    status: &str,
    entity_id: Option<&str>,
    score: Option<f64>,
    run_id: &str,
    now: i64,
) -> Result<()> {
    conn.execute(
        "UPDATE entity_candidates SET status = ?2, entity_id = ?3, score = ?4, resolve_run_id = ?5, decided_at = ?6 \
          WHERE id = ?1",
        params![id, status, entity_id, score, run_id, now],
    )?;
    Ok(())
}

/// A fact candidate as stored.
#[derive(Debug, Clone, PartialEq)]
pub struct FactCandidate {
    /// `fcd_…`
    pub id: String,
    /// Where it was read.
    pub conversation_id: Option<String>,
    /// `ent_…` or `ecd_…`.
    pub subject_ref: String,
    /// `ent_…`, `ecd_…` or nothing.
    pub object_ref: Option<String>,
    /// The reading (its `subject` and `object` are not filled; the refs above hold them).
    pub draft: FactDraft,
    /// `sealed_at` of the youngest evidence record.
    pub recorded_at: i64,
    /// `records.num` of that record.
    pub evidence_num: i64,
    /// `rule` or `llm`.
    pub extracted_by: String,
}

/// Store a fact candidate. `refs` turns a reference of the reading into `ent_…` or `ecd_…`.
/// Returns `None` when no evidence record exists any more.
pub fn add_fact_candidate(
    conn: &Connection,
    conversation_id: &str,
    d: &FactDraft,
    refs: &dyn Fn(&Ref) -> Option<String>,
    by: &str,
    run_id: &str,
    now: i64,
) -> Result<Option<String>> {
    let Some(subject) = refs(&d.subject) else {
        return Ok(None);
    };
    let object = d.object.as_ref().and_then(refs);
    let mut youngest: Option<(i64, i64)> = None;
    for e in &d.evidence {
        let row: Option<(i64, i64)> = conn
            .query_row(
                "SELECT sealed_at, num FROM records WHERE id = ?1",
                [&e.record_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some(row) = row {
            youngest = Some(youngest.map_or(row, |y| if (row.1) > y.1 { row } else { y }));
        }
    }
    let Some((recorded_at, evidence_num)) = youngest else {
        return Ok(None);
    };
    let id = new_id("fcd");
    conn.execute(
        "INSERT INTO fact_candidates(id, conversation_id, subject_ref, predicate, object_text, object_ref, negated, \
           valid_from, valid_from_precision, valid_to, temporal_cue, confidence, asserted_by, evidence_json, \
           recorded_at, evidence_num, extracted_by, run_id, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)",
        params![
            id,
            conversation_id,
            subject,
            d.predicate,
            d.object_text,
            object,
            i64::from(d.negated),
            d.valid_from,
            d.precision,
            d.valid_to,
            d.cue,
            d.confidence,
            d.asserted_by,
            evidence_json(&d.evidence),
            recorded_at,
            evidence_num,
            by,
            run_id,
            now
        ],
    )?;
    Ok(Some(id))
}

/// Ids of the fact candidates nobody decided yet, in the order the record learned them.
pub fn pending_facts(conn: &Connection) -> Result<Vec<String>> {
    let mut st = conn.prepare(
        "SELECT id FROM fact_candidates WHERE status = 'pending' ORDER BY recorded_at, evidence_num, created_at, id",
    )?;
    let rows = st.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// One fact candidate that is still pending.
pub fn fact_candidate(conn: &Connection, id: &str) -> Result<Option<FactCandidate>> {
    Ok(conn
        .query_row(
            "SELECT id, conversation_id, subject_ref, object_ref, predicate, object_text, negated, valid_from, \
                    valid_from_precision, valid_to, temporal_cue, confidence, asserted_by, evidence_json, \
                    recorded_at, evidence_num, extracted_by \
               FROM fact_candidates WHERE id = ?1 AND status = 'pending'",
            [id],
            |r| {
                let evidence: String = r.get(13)?;
                let negated: i64 = r.get(6)?;
                Ok(FactCandidate {
                    id: r.get(0)?,
                    conversation_id: r.get(1)?,
                    subject_ref: r.get(2)?,
                    object_ref: r.get(3)?,
                    draft: FactDraft {
                        subject: Ref::User,
                        predicate: r.get(4)?,
                        object_text: r.get(5)?,
                        object: None,
                        negated: negated == 1,
                        valid_from: r.get(7)?,
                        precision: r.get(8)?,
                        valid_to: r.get(9)?,
                        cue: r.get(10)?,
                        confidence: r.get(11)?,
                        asserted_by: r.get(12)?,
                        evidence: serde_json::from_str(&evidence).unwrap_or_default(),
                    },
                    recorded_at: r.get(14)?,
                    evidence_num: r.get(15)?,
                    extracted_by: r.get(16)?,
                })
            },
        )
        .optional()?)
}

/// Note what became of a fact candidate.
pub fn decide_fact(
    conn: &Connection,
    id: &str,
    status: &str,
    outcome: &str,
    fact_id: Option<&str>,
    run_id: &str,
    now: i64,
) -> Result<()> {
    conn.execute(
        "UPDATE fact_candidates SET status = ?2, outcome = ?3, fact_id = ?4, reconcile_run_id = ?5, decided_at = ?6 \
          WHERE id = ?1",
        params![id, status, outcome, fact_id, run_id, now],
    )?;
    Ok(())
}

/// A conversation is read again: what the earlier reading left undecided is replaced by the new one.
pub fn drop_pending(conn: &Connection, conversation_id: &str, now: i64) -> Result<usize> {
    let a = conn.execute(
        "UPDATE fact_candidates SET status = 'dropped', outcome = 'read_again', decided_at = ?2 \
          WHERE conversation_id = ?1 AND status = 'pending'",
        params![conversation_id, now],
    )?;
    let b = conn.execute(
        "UPDATE entity_candidates SET status = 'dropped', decided_at = ?2 \
          WHERE conversation_id = ?1 AND status = 'pending' \
            AND NOT EXISTS (SELECT 1 FROM fact_candidates f WHERE f.status = 'pending' \
                              AND (f.subject_ref = entity_candidates.id OR f.object_ref = entity_candidates.id))",
        params![conversation_id, now],
    )?;
    Ok(a + b)
}

/// The entity a reference stands for now: `Ok(Some(id))`, `Ok(None)` while its candidate is not
/// decided, `Err(reason)` when it never will be.
pub fn resolve_ref(
    conn: &Connection,
    r: &str,
) -> Result<std::result::Result<Option<String>, &'static str>> {
    let mut id = if r.starts_with("ecd_") {
        let row: Option<(String, Option<String>)> = conn
            .query_row(
                "SELECT status, entity_id FROM entity_candidates WHERE id = ?1",
                [r],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        match row {
            None => return Ok(Err("entity_candidate_gone")),
            Some((status, None)) if status == "pending" => return Ok(Ok(None)),
            Some((_, None)) => return Ok(Err("entity_dropped")),
            Some((_, Some(id))) => id,
        }
    } else {
        r.to_string()
    };
    // follow merges to the entity that was kept
    for _ in 0..16 {
        let row: Option<Option<String>> = conn
            .query_row(
                "SELECT merged_into FROM entities WHERE id = ?1",
                [&id],
                |row| row.get(0),
            )
            .optional()?;
        match row {
            None => return Ok(Err("entity_gone")),
            Some(None) => return Ok(Ok(Some(id))),
            Some(Some(next)) => id = next,
        }
    }
    Ok(Err("merge_loop"))
}

// ------------------------------------------------------------------------------------- entities

/// The entity that is the person (`is_self = 1`); made on first use.
pub fn user_entity(conn: &Connection, now: i64) -> Result<String> {
    if let Some(id) = conn
        .query_row("SELECT id FROM entities WHERE is_self = 1", [], |r| {
            r.get(0)
        })
        .optional()?
    {
        return Ok(id);
    }
    let id = new_id("ent");
    conn.execute(
        "INSERT INTO entities(id, type, name, name_norm, is_self, created_by, created_at, updated_at) \
         VALUES (?1, 'person', 'You', 'you', 1, 'system', ?2, ?2)",
        params![id, now],
    )?;
    Ok(id)
}

/// A new entity.
pub fn create_entity(
    conn: &Connection,
    name: &str,
    kind: &str,
    description: Option<&str>,
    created_by: &str,
    run_id: Option<&str>,
    now: i64,
) -> Result<String> {
    let id = new_id("ent");
    conn.execute(
        "INSERT INTO entities(id, type, name, name_norm, description, created_by, run_id, created_at, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
        params![id, kind, name, fp_norm(name), description, created_by, run_id, now],
    )?;
    Ok(id)
}

/// Add another name to an entity (not its own name, not one it has). `true` when it is new.
pub fn add_alias(
    conn: &Connection,
    entity_id: &str,
    alias: &str,
    origin: &str,
    now: i64,
) -> Result<bool> {
    let alias = alias.trim();
    let norm = fp_norm(alias);
    if norm.is_empty() {
        return Ok(false);
    }
    let own: String = conn.query_row(
        "SELECT name_norm FROM entities WHERE id = ?1",
        [entity_id],
        |r| r.get(0),
    )?;
    if own == norm {
        return Ok(false);
    }
    let n = conn.execute(
        "INSERT OR IGNORE INTO entity_aliases(entity_id, alias, alias_norm, origin) VALUES (?1, ?2, ?3, ?4)",
        params![entity_id, alias, norm, origin],
    )?;
    if n > 0 {
        refresh_aliases(conn, entity_id, now)?;
    }
    Ok(n > 0)
}

/// Bring `entities.aliases` (the cache) in line with `entity_aliases`.
pub fn refresh_aliases(conn: &Connection, entity_id: &str, now: i64) -> Result<()> {
    conn.execute(
        "UPDATE entities SET aliases = (SELECT coalesce(json_group_array(alias), '[]') FROM \
           (SELECT alias FROM entity_aliases WHERE entity_id = ?1 ORDER BY alias_norm)), updated_at = ?2 \
          WHERE id = ?1",
        params![entity_id, now],
    )?;
    Ok(())
}

/// Write the places an entity was named: provenance (object type `entity`) and `entity_mentions`.
/// A place that is already there is left alone. Returns the new mentions.
pub fn add_entity_evidence(
    conn: &Connection,
    entity_id: &str,
    evidence: &[Evidence],
    now: i64,
) -> Result<usize> {
    let mut new = 0;
    for e in evidence {
        let created: Option<i64> = conn
            .query_row(
                "SELECT created_at FROM records WHERE id = ?1",
                [&e.record_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(created) = created else { continue };
        add_provenance(conn, "entity", entity_id, e, now)?;
        new += conn.execute(
            "INSERT OR IGNORE INTO entity_mentions(entity_id, record_id, start_char, end_char, confidence, created_at) \
             VALUES (?1, ?2, ?3, ?4, 1, ?5)",
            params![entity_id, e.record_id, e.quote_start.unwrap_or(0), e.quote_end, created],
        )?;
    }
    recount(conn, entity_id, now)?;
    Ok(new)
}

/// `mention_count`, `first_seen`, `last_seen` from the mentions (record times, §5.6).
pub fn recount(conn: &Connection, entity_id: &str, now: i64) -> Result<()> {
    conn.execute(
        "UPDATE entities SET mention_count = (SELECT count(*) FROM entity_mentions WHERE entity_id = ?1), \
           first_seen = (SELECT min(created_at) FROM entity_mentions WHERE entity_id = ?1), \
           last_seen = (SELECT max(created_at) FROM entity_mentions WHERE entity_id = ?1), updated_at = ?2 \
          WHERE id = ?1",
        params![entity_id, now],
    )?;
    Ok(())
}

/// One provenance row; `false` when the same place is already noted for the object.
pub fn add_provenance(
    conn: &Connection,
    object_type: &str,
    object_id: &str,
    e: &Evidence,
    now: i64,
) -> Result<bool> {
    let n = conn.execute(
        "INSERT INTO provenance(object_type, object_id, record_id, quote_start, quote_end, created_at) \
         SELECT ?1, ?2, ?3, ?4, ?5, ?6 WHERE NOT EXISTS (SELECT 1 FROM provenance \
           WHERE object_type = ?1 AND object_id = ?2 AND record_id = ?3 AND quote_start IS ?4)",
        params![object_type, object_id, e.record_id, e.quote_start, e.quote_end, now],
    )?;
    Ok(n > 0)
}

/// Up to `limit` sentences an entity (or a candidate's evidence) was named in.
pub fn context_sentences(
    conn: &Connection,
    evidence: &[Evidence],
    limit: usize,
) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for e in evidence.iter().take(limit) {
        let text: Option<String> = conn
            .query_row(
                "SELECT text FROM records WHERE id = ?1",
                [&e.record_id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(text) = text {
            out.push(sentence_around(&text, e.quote_start, e.quote_end));
        }
    }
    Ok(out)
}

/// The evidence noted for an entity.
pub fn entity_evidence(conn: &Connection, entity_id: &str, limit: usize) -> Result<Vec<Evidence>> {
    let mut st = conn.prepare_cached(
        "SELECT record_id, quote_start, quote_end FROM provenance WHERE object_type = 'entity' AND object_id = ?1 \
          ORDER BY id LIMIT ?2",
    )?;
    let rows = st.query_map(params![entity_id, int(limit)], |r| {
        Ok(Evidence {
            record_id: r.get(0)?,
            quote_start: r.get(1)?,
            quote_end: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// The sentence around a quote, at most 200 characters.
#[must_use]
pub fn sentence_around(text: &str, start: Option<i64>, end: Option<i64>) -> String {
    let chars: Vec<char> = text.chars().collect();
    let s = usize::try_from(start.unwrap_or(0))
        .unwrap_or(0)
        .min(chars.len());
    let e = usize::try_from(end.unwrap_or(0))
        .unwrap_or(0)
        .clamp(s, chars.len());
    let stop = |c: &char| matches!(c, '.' | '!' | '?' | '\n');
    let from = chars[..s].iter().rposition(stop).map_or(0, |i| i + 1);
    let to = chars[e..]
        .iter()
        .position(stop)
        .map_or(chars.len(), |i| e + i + 1);
    let sentence: String = chars[from..to].iter().collect();
    let sentence = sentence.split_whitespace().collect::<Vec<_>>().join(" ");
    if sentence.chars().count() <= 200 {
        sentence
    } else {
        let lo = s.saturating_sub(60).max(from);
        chars[lo..(lo + 200).min(to)].iter().collect::<String>()
    }
}

/// The projects an entity was named in.
pub fn projects_of(conn: &Connection, entity_id: &str) -> Result<Vec<String>> {
    let mut st = conn.prepare_cached(
        "SELECT DISTINCT coalesce(r.project_id, c.project_id) FROM entity_mentions m \
           JOIN records r ON r.id = m.record_id LEFT JOIN conversations c ON c.id = r.conversation_id \
          WHERE m.entity_id = ?1 AND coalesce(r.project_id, c.project_id) IS NOT NULL",
    )?;
    let rows = st.query_map([entity_id], |r| r.get(0))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

// ---------------------------------------------------------------------------------------- facts

/// A fact as stored.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct FactRow {
    /// `fact_…`
    pub id: String,
    /// Subject entity.
    pub subject: String,
    /// Predicate.
    pub predicate: String,
    /// Object text.
    pub object_text: String,
    /// Object entity.
    pub object_entity: Option<String>,
    /// Object in the form of [`norm_text`].
    pub object_norm: String,
    /// Negated.
    pub negated: bool,
    /// World time begin.
    pub valid_from: Option<i64>,
    /// Precision of it.
    pub precision: String,
    /// World time end (exclusive).
    pub valid_to: Option<i64>,
    /// Knowledge time.
    pub recorded_at: i64,
    /// 0..1
    pub confidence: f64,
    /// `active`, `superseded`, `disputed`, `retracted`.
    pub status: String,
    /// The fact that replaced it.
    pub superseded_by: Option<String>,
    /// Since when CORTEX knows it was replaced.
    pub superseded_at: Option<i64>,
    /// `user`, `assistant`, `other` (a tool), `document` (quoted).
    pub asserted_by: String,
    /// Temporal cue of the source.
    pub cue: Option<String>,
    /// `ai` or `user`.
    pub created_by: String,
}

const FACT_COLS: &str = "id, subject_entity_id, predicate, object_text, object_entity_id, object_norm, negated, \
    valid_from, valid_from_precision, valid_to, recorded_at, confidence, status, superseded_by, superseded_at, \
    asserted_by, temporal_cue, created_by";

fn fact_row(r: &Row<'_>) -> rusqlite::Result<FactRow> {
    let text: String = r.get(3)?;
    let norm: Option<String> = r.get(5)?;
    let negated: i64 = r.get(6)?;
    Ok(FactRow {
        id: r.get(0)?,
        subject: r.get(1)?,
        predicate: r.get(2)?,
        object_norm: norm.unwrap_or_else(|| norm_text(&text)),
        object_text: text,
        object_entity: r.get(4)?,
        negated: negated == 1,
        valid_from: r.get(7)?,
        precision: r.get(8)?,
        valid_to: r.get(9)?,
        recorded_at: r.get(10)?,
        confidence: r.get(11)?,
        status: r.get(12)?,
        superseded_by: r.get(13)?,
        superseded_at: r.get(14)?,
        asserted_by: r.get(15)?,
        cue: r.get(16)?,
        created_by: r.get(17)?,
    })
}

/// One fact.
pub fn fact(conn: &Connection, id: &str) -> Result<Option<FactRow>> {
    Ok(conn
        .query_row(
            &format!("SELECT {FACT_COLS} FROM facts WHERE id = ?1"),
            [id],
            fact_row,
        )
        .optional()?)
}

/// Every fact with this subject and predicate (§7.2), oldest knowledge first.
pub fn facts_of(conn: &Connection, subject: &str, predicate: &str) -> Result<Vec<FactRow>> {
    let mut st = conn.prepare_cached(&format!(
        "SELECT {FACT_COLS} FROM facts WHERE subject_entity_id = ?1 AND predicate = ?2 ORDER BY recorded_at, id"
    ))?;
    let rows = st.query_map(params![subject, predicate], fact_row)?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// What was true in the world on `d`, as CORTEX knew it at `k` (the query of §7.1).
pub fn as_of(conn: &Connection, d: i64, k: i64) -> Result<Vec<FactRow>> {
    let mut st = conn.prepare_cached(&format!(
        "SELECT {FACT_COLS} FROM facts \
          WHERE (valid_from IS NULL OR valid_from <= ?1) \
            AND (valid_to   IS NULL OR valid_to   >  ?1) \
            AND recorded_at <= ?2 \
            AND status IN ('active','superseded') \
            AND (superseded_at IS NULL OR superseded_at > ?2) \
          ORDER BY subject_entity_id, predicate, recorded_at, id"
    ))?;
    let rows = st.query_map(params![d, k], fact_row)?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// What a new fact row needs.
#[derive(Debug, Clone)]
pub struct NewFact<'a> {
    /// Subject entity.
    pub subject: &'a str,
    /// Object entity.
    pub object_entity: Option<&'a str>,
    /// The reading.
    pub draft: &'a FactDraft,
    /// Knowledge time.
    pub recorded_at: i64,
    /// `active` or `disputed`.
    pub status: &'a str,
    /// `ai` or `user`.
    pub created_by: &'a str,
    /// Run.
    pub run_id: Option<&'a str>,
}

/// `asserted_by` of §5.3 as 03 stores it.
#[must_use]
pub fn stored_asserted_by(spec: &str) -> &'static str {
    match spec {
        "assistant" => "assistant",
        "tool" => "other",
        "quoted" => "document",
        _ => "user",
    }
}

/// Insert a fact with its provenance.
pub fn insert_fact(conn: &Connection, f: &NewFact<'_>, now: i64) -> Result<String> {
    let id = new_id("fact");
    let d = f.draft;
    // the table wants valid_to >= valid_from
    let valid_to = match (d.valid_from, d.valid_to) {
        (Some(a), Some(b)) => Some(b.max(a)),
        (_, b) => b,
    };
    conn.execute(
        "INSERT INTO facts(id, subject_entity_id, predicate, object_text, object_entity_id, object_norm, negated, \
           valid_from, valid_from_precision, valid_to, valid_to_precision, recorded_at, confidence, status, \
           asserted_by, temporal_cue, created_by, run_id, created_at, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?19)",
        params![
            id,
            f.subject,
            d.predicate,
            d.object_text,
            f.object_entity,
            norm_text(&d.object_text),
            i64::from(d.negated),
            d.valid_from,
            if d.valid_from.is_some() { d.precision.as_str() } else { "unknown" },
            valid_to,
            if valid_to.is_some() { "day" } else { "unknown" },
            f.recorded_at,
            d.confidence.clamp(0.0, 1.0),
            f.status,
            stored_asserted_by(&d.asserted_by),
            d.cue,
            f.created_by,
            f.run_id,
            now
        ],
    )?;
    for e in &d.evidence {
        add_provenance(conn, "fact", &id, e, now)?;
    }
    Ok(id)
}

/// Did a person set, confirm, edit or reject this object (§0.6)?
pub fn human_touched(conn: &Connection, object_type: &str, id: &str) -> Result<bool> {
    let by_user: bool = match object_type {
        "fact" => conn
            .query_row(
                "SELECT created_by = 'user' FROM facts WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(false),
        "entity" => conn
            .query_row(
                "SELECT created_by = 'user' FROM entities WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(false),
        _ => false,
    };
    if by_user {
        return Ok(true);
    }
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM human_overrides WHERE object_type = ?1 AND object_id = ?2)",
        params![object_type, id],
        |r| r.get(0),
    )?)
}

/// Note a person's decision about an object.
pub fn human_override(
    conn: &Connection,
    object_type: &str,
    id: &str,
    field: &str,
    value: Option<&str>,
    now: i64,
) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO human_overrides(object_type, object_id, field, value, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![object_type, id, field, value, now],
    )?;
    Ok(())
}

/// A link between two objects; an existing one keeps its row.
#[allow(clippy::too_many_arguments, reason = "the columns of a link")]
pub fn link(
    conn: &Connection,
    from: (&str, &str),
    to: (&str, &str),
    rel: &str,
    weight: f64,
    run_id: Option<&str>,
    now: i64,
) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO links(id, from_type, from_id, to_type, to_id, rel, weight, origin, created_at, created_by, run_id) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'derived', ?8, 'ai', ?9)",
        params![new_id("link"), from.0, from.1, to.0, to.1, rel, weight, now, run_id],
    )?;
    Ok(())
}

/// An Inbox item, unless an open one of this kind for this object exists. Returns its id.
pub fn inbox(
    conn: &Connection,
    kind: &str,
    object: (&str, &str),
    payload: &Value,
    priority: i64,
    now: i64,
) -> Result<String> {
    if let Some(id) = conn
        .query_row(
            "SELECT id FROM inbox_items WHERE kind = ?1 AND object_type = ?2 AND object_id = ?3 AND status = 'open'",
            params![kind, object.0, object.1],
            |r| r.get(0),
        )
        .optional()?
    {
        return Ok(id);
    }
    let id = new_id("inb");
    conn.execute(
        "INSERT INTO inbox_items(id, kind, object_type, object_id, payload_json, priority, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![id, kind, object.0, object.1, payload.to_string(), priority, now],
    )?;
    Ok(id)
}

/// Close the open Inbox items of a kind about an object.
pub fn close_inbox(
    conn: &Connection,
    kind: &str,
    object: (&str, &str),
    resolution: &Value,
    now: i64,
) -> Result<usize> {
    Ok(conn.execute(
        "UPDATE inbox_items SET status = 'resolved', resolution = ?4, resolved_at = ?5 \
          WHERE kind = ?1 AND object_type = ?2 AND object_id = ?3 AND status = 'open'",
        params![kind, object.0, object.1, resolution.to_string(), now],
    )?)
}

/// The quoted words of a fact's (or entity's) evidence with the day of each record, for a judge.
pub fn quotes(
    conn: &Connection,
    object_type: &str,
    object_id: &str,
    limit: usize,
) -> Result<Vec<(String, String, String)>> {
    let mut st = conn.prepare_cached(
        "SELECT r.local_day, r.speaker, CASE WHEN p.quote_start IS NULL THEN substr(r.text, 1, 200) \
                  ELSE substr(r.text, p.quote_start + 1, p.quote_end - p.quote_start) END \
           FROM provenance p JOIN records r ON r.id = p.record_id \
          WHERE p.object_type = ?1 AND p.object_id = ?2 ORDER BY r.created_at, r.num LIMIT ?3",
    )?;
    let rows = st.query_map(params![object_type, object_id, int(limit)], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?))
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// The record ids of an object's evidence.
pub fn evidence_records(
    conn: &Connection,
    object_type: &str,
    object_id: &str,
) -> Result<Vec<String>> {
    let mut st = conn.prepare_cached(
        "SELECT DISTINCT record_id FROM provenance WHERE object_type = ?1 AND object_id = ?2",
    )?;
    let rows = st.query_map(params![object_type, object_id], |r| r.get(0))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// The key under which the same pair is found again, whichever way round.
#[must_use]
pub fn pair(a: &str, b: &str) -> (String, String) {
    if a < b {
        (a.to_string(), b.to_string())
    } else {
        (b.to_string(), a.to_string())
    }
}

/// Payload helper: an entity as an Inbox card shows it.
pub fn entity_card(conn: &Connection, id: &str) -> Result<Value> {
    let (name, kind): (String, String) =
        conn.query_row("SELECT name, type FROM entities WHERE id = ?1", [id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    let ev = entity_evidence(conn, id, 2)?;
    Ok(json!({"id": id, "name": name, "type": kind, "context": context_sentences(conn, &ev, 2)?}))
}

/// The normal form entities are blocked on.
#[must_use]
pub fn block_norm(name: &str) -> String {
    norm_name(name)
}
