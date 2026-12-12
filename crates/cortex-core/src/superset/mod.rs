//! Building blocks shared by the phase-8 superset functions (spec 02 §2): the selection every function
//! takes as input (§2.1), live references to objects of the record (§2.3) and the one way a superset
//! function writes text — as a sealed record (02 §0.2 rules 1–2).
//!
//! * [`Selection`] / [`resolve`]: folder, space, project, period, search, explicit ids, collection or
//!   canvas → at most [`MAX_REFS`] [`ObjectRef`]s with a hash, so a result can show what it came from.
//! * [`live`]: the current title and words of an object, or a designed tombstone (`Forgotten on 3 Dec
//!   2026`) when it was forgotten — never an error.
//! * [`seal`]: a text of the person (or, through a door, of an agent) becomes a record with its
//!   ledger entry: `add` the first time, `amend` with `refers_to_seq` afterwards, nothing when the
//!   text did not change.
//! * [`for_model`]: what a superset function may hand to a model (02 §0.3): only what the mask of a
//!   cloud destination lets through (spaces `all`, no sealed category), excerpts capped, sensitive
//!   fields never.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    reason = "ids, counts and offsets are small"
)]
#![allow(
    clippy::too_many_lines,
    clippy::many_single_char_names,
    clippy::similar_names,
    clippy::format_push_string,
    clippy::type_complexity,
    clippy::struct_excessive_bools,
    clippy::single_match_else,
    clippy::map_unwrap_or,
    clippy::redundant_closure_for_method_calls,
    clippy::implicit_hasher,
    reason = "SQL rows read into tuples, geometry in x/y/w/h, text built from parts, one operation per function as in notebooks"
)]

use crate::error::{Error, Result};
use crate::ingest::{store_batch, Capture, NormConversation, NormMessage};
use crate::ledger::Ledger;
use crate::recall::Destination;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// Most objects a selection resolves to (02 §2.1).
pub const MAX_REFS: usize = 5_000;
/// Longest excerpt of a live reference (characters).
pub const EXCERPT: usize = 280;

/// Object types a selection and a card can point to (02 §2.1 `ObjectRef`).
pub const REF_TYPES: [&str; 7] = [
    "record",
    "note",
    "entity",
    "lesson",
    "decision",
    "direction",
    "dead_end",
];

/// A pointer to one object of the record.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ObjectRef {
    /// `record`, `note`, `entity`, `lesson`, `decision`, `direction` or `dead_end`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Its id.
    pub id: String,
}

impl ObjectRef {
    /// A reference, checked against [`REF_TYPES`].
    ///
    /// ```
    /// use cortex_core::superset::ObjectRef;
    /// assert!(ObjectRef::new("note", "note_01").is_ok());
    /// assert!(ObjectRef::new("folder", "fld_01").is_err());
    /// ```
    pub fn new(kind: &str, id: &str) -> Result<Self> {
        if !REF_TYPES.contains(&kind) {
            return Err(Error::Invalid(format!("unknown object type {kind}")));
        }
        if id.is_empty() || id.len() > 64 {
            return Err(Error::Invalid("an object id is 1 to 64 characters".into()));
        }
        Ok(Self {
            kind: kind.to_string(),
            id: id.to_string(),
        })
    }

    /// The type from an id's prefix (`rec_` → record, `note_` → note, …).
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        let kind = match id.split('_').next()? {
            "rec" => "record",
            "note" => "note",
            "ent" => "entity",
            "les" => "lesson",
            "dec" => "decision",
            "dir" => "direction",
            "dead" => "dead_end",
            _ => return None,
        };
        Some(Self {
            kind: kind.into(),
            id: id.into(),
        })
    }
}

/// What a superset function works on (02 §2.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Selection {
    /// One folder.
    Folder {
        /// `fld_…`
        #[serde(rename = "folderId")]
        folder_id: String,
    },
    /// One space.
    Space {
        /// `spc_…`
        #[serde(rename = "spaceId")]
        space_id: String,
    },
    /// One project (id or name).
    Project {
        /// `prj_…` or the project's name.
        #[serde(rename = "projectId")]
        project_id: String,
    },
    /// A period, RFC 3339, `from` inclusive, `to` exclusive.
    Period {
        /// Start.
        from: String,
        /// End.
        to: String,
    },
    /// A full-text search.
    Search {
        /// Words.
        query: String,
    },
    /// Explicit objects.
    Ids {
        /// The objects.
        ids: Vec<ObjectRef>,
    },
    /// The entities of a collection.
    Collection {
        /// `col_…`
        #[serde(rename = "collectionId")]
        collection_id: String,
    },
    /// The cards of a canvas board.
    Canvas {
        /// `cnv_…`
        #[serde(rename = "canvasId")]
        canvas_id: String,
    },
}

/// A resolved selection.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Resolved {
    /// The objects, most relevant first, at most [`MAX_REFS`].
    pub refs: Vec<ObjectRef>,
    /// How many there were before the cap.
    pub total: usize,
    /// SHA-256 over the sorted references (hex).
    pub hash: String,
    /// `Selection is large (12,480 entries). …` when the cap cut it.
    pub notice: Option<String>,
}

fn ms_of(rfc: &str) -> Result<i64> {
    if let Ok(ts) = rfc.parse::<jiff::Timestamp>() {
        return Ok(ts.as_millisecond());
    }
    let d: jiff::civil::Date = rfc
        .parse()
        .map_err(|_| Error::Invalid(format!("not a date: {rfc}")))?;
    Ok(d.to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .map_err(|e| Error::Invalid(e.to_string()))?
        .timestamp()
        .as_millisecond())
}

fn strings(conn: &Connection, sql: &str, p: &[&dyn rusqlite::ToSql]) -> Result<Vec<String>> {
    let mut st = conn.prepare(sql)?;
    let rows = st.query_map(p, |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Group a number with thousands separators (`12,480`).
#[must_use]
pub fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The project of a selection by id or by name (case-insensitive).
pub fn project_id(conn: &Connection, id_or_name: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT id FROM projects WHERE id = ?1 OR name = ?1 COLLATE NOCASE OR slug = lower(?1) LIMIT 1",
            [id_or_name],
            |r| r.get(0),
        )
        .optional()?)
}

/// Everything of a project (02 §3.3 step 2): notes, decisions, lessons, directions, dead ends and
/// the most central records — in that order.
pub fn project_refs(conn: &Connection, prj: &str, max_records: usize) -> Result<Vec<ObjectRef>> {
    let mut out = Vec::new();
    let push = |out: &mut Vec<ObjectRef>, kind: &str, ids: Vec<String>| {
        out.extend(ids.into_iter().map(|id| ObjectRef {
            kind: kind.into(),
            id,
        }));
    };
    push(
        &mut out,
        "note",
        strings(
            conn,
            "SELECT id FROM notes WHERE project_id = ?1 ORDER BY hub_score DESC, updated_at DESC",
            &[&prj],
        )?,
    );
    push(&mut out, "decision", strings(conn, "SELECT id FROM decisions WHERE scope = 'project' AND scope_id = ?1 AND status <> 'archived' ORDER BY decided_at", &[&prj])?);
    push(&mut out, "lesson", strings(conn, "SELECT id FROM lessons WHERE project_id = ?1 AND status = 'active' ORDER BY created_at", &[&prj])?);
    push(
        &mut out,
        "direction",
        strings(
            conn,
            "SELECT id FROM directions WHERE project_id = ?1 ORDER BY first_seq",
            &[&prj],
        )?,
    );
    push(
        &mut out,
        "dead_end",
        strings(
            conn,
            "SELECT id FROM dead_ends WHERE project_id = ?1 ORDER BY first_seq",
            &[&prj],
        )?,
    );
    let lim = i64::try_from(max_records).unwrap_or(0);
    push(&mut out, "record", strings(conn,
        "SELECT id FROM records WHERE project_id = ?1 AND is_current = 1 AND hidden = 0 AND speaker = 'user' \
          ORDER BY coalesce(importance, 0) DESC, char_count DESC LIMIT ?2", &[&prj, &lim])?);
    Ok(out)
}

/// Resolve a selection into object references (02 §2.1).
pub fn resolve(conn: &Connection, sel: &Selection) -> Result<Resolved> {
    let cap = i64::try_from(MAX_REFS * 4).unwrap_or(i64::MAX);
    let refs: Vec<ObjectRef> = match sel {
        Selection::Ids { ids } => {
            for r in ids {
                ObjectRef::new(&r.kind, &r.id)?;
            }
            ids.clone()
        }
        Selection::Project { project_id: p } => {
            let prj = project_id(conn, p)?.ok_or_else(|| Error::NotFound(p.clone()))?;
            project_refs(conn, &prj, MAX_REFS)?
        }
        Selection::Space { space_id } => {
            let mut v: Vec<ObjectRef> = strings(conn, "SELECT id FROM notes WHERE space_id = ?1 ORDER BY updated_at DESC", &[space_id])?
                .into_iter().map(|id| ObjectRef { kind: "note".into(), id }).collect();
            v.extend(strings(conn, "SELECT id FROM records WHERE space_id = ?1 AND is_current = 1 AND hidden = 0 ORDER BY created_at DESC LIMIT ?2", &[space_id, &cap])?
                .into_iter().map(|id| ObjectRef { kind: "record".into(), id }));
            v
        }
        Selection::Folder { folder_id } => strings(
            conn,
            "SELECT object_type || ':' || object_id FROM folder_membership WHERE folder_id = ?1 ORDER BY created_at DESC LIMIT ?2",
            &[folder_id, &cap],
        )?
        .into_iter()
        .filter_map(|s| {
            let (k, id) = s.split_once(':')?;
            ObjectRef::new(k, id).ok()
        })
        .collect(),
        Selection::Period { from, to } => {
            let (a, b) = (ms_of(from)?, ms_of(to)?);
            if b <= a {
                return Err(Error::Invalid("a period ends after it starts".into()));
            }
            strings(conn, "SELECT id FROM records WHERE created_at >= ?1 AND created_at < ?2 AND is_current = 1 AND hidden = 0 ORDER BY created_at LIMIT ?3", &[&a, &b, &cap])?
                .into_iter().map(|id| ObjectRef { kind: "record".into(), id }).collect()
        }
        Selection::Search { query } => {
            let q = crate::search::fts_query(query);
            if q.is_empty() {
                return Err(Error::Invalid("a search needs a word".into()));
            }
            let mut v: Vec<ObjectRef> = strings(conn, "SELECT n.id FROM fts_notes f JOIN notes n ON n.num = f.rowid WHERE fts_notes MATCH ?1 ORDER BY rank LIMIT 200", &[&q])?
                .into_iter().map(|id| ObjectRef { kind: "note".into(), id }).collect();
            v.extend(strings(conn, "SELECT r.id FROM fts_records f JOIN records r ON r.num = f.rowid WHERE fts_records MATCH ?1 ORDER BY rank LIMIT ?2", &[&q, &cap])?
                .into_iter().map(|id| ObjectRef { kind: "record".into(), id }));
            v
        }
        Selection::Collection { collection_id } => {
            let rows = crate::collections::query::run_saved(conn, collection_id, MAX_REFS * 4)?;
            rows.into_iter()
                .map(|id| ObjectRef {
                    kind: "entity".into(),
                    id,
                })
                .collect()
        }
        Selection::Canvas { canvas_id } => strings(
            conn,
            "SELECT object_type || ':' || object_id FROM canvas_cards WHERE canvas_id = ?1 AND object_id IS NOT NULL ORDER BY card_key",
            &[canvas_id],
        )?
        .into_iter()
        .filter_map(|s| {
            let (k, id) = s.split_once(':')?;
            ObjectRef::new(k, id).ok()
        })
        .collect(),
    };
    let mut seen = std::collections::HashSet::new();
    let refs: Vec<ObjectRef> = refs
        .into_iter()
        .filter(|r| seen.insert(r.clone()))
        .collect();
    let total = refs.len();
    let notice = (total > MAX_REFS).then(|| {
        format!(
            "Selection is large ({} entries). Narrow it or let CORTEX pick the {} most relevant.",
            thousands(total),
            thousands(MAX_REFS)
        )
    });
    let refs: Vec<ObjectRef> = refs.into_iter().take(MAX_REFS).collect();
    Ok(Resolved {
        hash: hash_refs(&refs),
        refs,
        total,
        notice,
    })
}

/// SHA-256 (hex) over the sorted references: the same set always has the same hash.
#[must_use]
pub fn hash_refs(refs: &[ObjectRef]) -> String {
    let mut v: Vec<String> = refs
        .iter()
        .map(|r| format!("{}:{}", r.kind, r.id))
        .collect();
    v.sort();
    hex::encode(Sha256::digest(v.join("\n").as_bytes()))
}

/// An object as a card, a row or a source shows it now (02 §2.3).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Live {
    /// Type.
    #[serde(rename = "type")]
    pub kind: String,
    /// Id.
    pub id: String,
    /// Title (a note's title, an entity's name, the first words of an entry).
    pub title: String,
    /// The current words, cut at [`EXCERPT`] characters.
    pub excerpt: String,
    /// When it was written or last changed (UTC ms).
    pub at: Option<i64>,
    /// `human`, `machine`, `quoted` for entries; `None` otherwise.
    pub author: Option<String>,
    /// Sealed and verified (entries).
    pub verified: bool,
    /// `Forgotten on 3 Dec 2026` / `Not in the record any more`: the object is gone.
    pub tombstone: Option<String>,
    /// Version number of a note or entry (live: always the newest).
    pub version: i64,
}

fn clip(text: &str, n: usize) -> String {
    let t = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() <= n {
        t
    } else {
        let cut: String = t.chars().take(n).collect();
        format!("{}\u{2026}", cut.trim_end())
    }
}

fn day_text(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms).map_or_else(
        |_| String::new(),
        |t| {
            t.to_zoned_datetime(jiff::tz::TimeZone::system())
                .strftime("%-d %b %Y")
                .to_string()
        },
    )
}

/// The tombstone line of a forgotten entry whose seal was `seq` (02 §2.3).
pub fn tombstone(conn: &Connection, seq: Option<i64>) -> Result<String> {
    let at: Option<i64> = match seq {
        Some(s) => conn
            .query_row(
                "SELECT forgotten_at FROM ledger_entries WHERE seq = ?1",
                [s],
                |r| r.get(0),
            )
            .optional()?
            .flatten(),
        None => None,
    };
    Ok(at.map_or_else(
        || "Not in the record any more".to_string(),
        |ms| format!("Forgotten on {}", day_text(ms)),
    ))
}

/// The current state of an object (02 §2.3). `seq` is the seal remembered with the reference, used
/// to date the tombstone of a forgotten entry.
pub fn live(conn: &Connection, r: &ObjectRef, seq: Option<i64>) -> Result<Live> {
    let mut out = Live {
        kind: r.kind.clone(),
        id: r.id.clone(),
        title: String::new(),
        excerpt: String::new(),
        at: None,
        author: None,
        verified: false,
        tombstone: None,
        version: 1,
    };
    let row: Option<(String, String, Option<i64>, i64)> = match r.kind.as_str() {
        "record" => {
            // the newest version of the entry (an amended entry keeps its place on every board)
            let cur: Option<(String, i64, String, i64, i64)> = conn
                .query_row(
                    "WITH RECURSIVE v(id) AS (SELECT ?1 UNION SELECT r.id FROM records r JOIN v ON r.version_of = v.id) \
                     SELECT r.text, r.created_at, r.author, r.verified, r.version_no FROM records r JOIN v ON v.id = r.id \
                      WHERE r.is_current = 1 LIMIT 1",
                    [&r.id],
                    |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?)),
                )
                .optional()?;
            cur.map(|(text, at, author, verified, v)| {
                out.author = Some(author);
                out.verified = verified == 1;
                (clip(&text, 80), text, Some(at), v)
            })
        }
        "note" => conn
            .query_row(
                "SELECT title, body_md, updated_at, current_version FROM notes WHERE id = ?1",
                [&r.id],
                |x| Ok((x.get(0)?, x.get(1)?, Some(x.get(2)?), x.get(3)?)),
            )
            .optional()?,
        "entity" => conn
            .query_row(
                "SELECT e.name, coalesce(e.summary, t.label), e.updated_at, 1 FROM entities e JOIN entity_types t ON t.key = e.type WHERE e.id = ?1",
                [&r.id],
                |x| Ok((x.get(0)?, x.get(1)?, Some(x.get(2)?), x.get(3)?)),
            )
            .optional()?,
        "lesson" => conn
            .query_row(
                "SELECT title, rule, updated_at, 1 FROM lessons WHERE id = ?1",
                [&r.id],
                |x| Ok((x.get(0)?, x.get(1)?, Some(x.get(2)?), x.get(3)?)),
            )
            .optional()?,
        "decision" => conn
            .query_row(
                "SELECT title, decision, decided_at, 1 FROM decisions WHERE id = ?1",
                [&r.id],
                |x| Ok((x.get(0)?, x.get(1)?, Some(x.get(2)?), x.get(3)?)),
            )
            .optional()?,
        "direction" => conn
            .query_row(
                "SELECT statement, kind || ' · ' || status, updated_at, 1 FROM directions WHERE id = ?1",
                [&r.id],
                |x| Ok((x.get(0)?, x.get(1)?, Some(x.get(2)?), x.get(3)?)),
            )
            .optional()?,
        "dead_end" => conn
            .query_row(
                "SELECT statement, reason, updated_at, 1 FROM dead_ends WHERE id = ?1",
                [&r.id],
                |x| Ok((x.get(0)?, x.get(1)?, Some(x.get(2)?), x.get(3)?)),
            )
            .optional()?,
        _ => return Err(Error::Invalid(format!("unknown object type {}", r.kind))),
    };
    match row {
        Some((title, body, at, v)) => {
            out.title = title;
            out.excerpt = clip(&body, EXCERPT);
            out.at = at;
            out.version = v;
        }
        None => {
            out.tombstone = Some(tombstone(conn, seq)?);
        }
    }
    Ok(out)
}

/// The ledger seq of an entry (to date its tombstone later).
pub fn seq_of(conn: &Connection, r: &ObjectRef) -> Result<Option<i64>> {
    if r.kind != "record" {
        return Ok(None);
    }
    Ok(conn
        .query_row(
            "SELECT ledger_seq FROM records WHERE id = ?1",
            [&r.id],
            |x| x.get(0),
        )
        .optional()?
        .flatten())
}

/// Where a sealed superset text comes from.
#[derive(Debug, Clone)]
pub struct SealAs<'a> {
    /// `cortex_canvas`, `cortex_collections` or `cortex_outline`.
    pub source_kind: &'a str,
    /// The source's label.
    pub source_label: &'a str,
    /// Stable key of the object the text belongs to (a board, an entity, a note): one conversation.
    pub thread: &'a str,
    /// Title of that conversation.
    pub thread_title: &'a str,
    /// Stable key of the text inside it (a card, a field, a block): its versions are amends.
    pub key: &'a str,
    /// `human` (the person) or `machine` (an agent through a door).
    pub author: &'a str,
    /// The agent for machine entries (`meta.client`).
    pub client: Option<&'a str>,
    /// Extra `records.meta`.
    pub meta: Value,
}

/// What [`seal`] did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Sealed {
    /// The entry holding the text now.
    pub record_id: String,
    /// Its seal.
    pub seq: u64,
    /// Version number (1 = `add`, more = `amend`).
    pub version: i64,
    /// A new entry was written (`false`: the text was the same, nothing sealed).
    pub changed: bool,
}

/// Seal `text` as the newest version of `key` (02 §0.2 rule 2, §5.2): the first time an `add`, then
/// an `amend` that refers to the version before; the same text again writes nothing. Must run inside
/// `BEGIN IMMEDIATE`. Text goes through the normal store path (normalization, redaction of secrets).
pub fn seal(tx: &Connection, ledger: &Ledger<'_>, s: &SealAs<'_>, text: &str) -> Result<Sealed> {
    if text.trim().is_empty() {
        return Err(Error::Invalid("nothing to seal".into()));
    }
    let now = ledger.clock.now_ms();
    let src = crate::record::ensure_source(tx, s.source_kind, s.source_label, None, now)?;
    let (speaker, author) = if s.author == "human" {
        ("user", "human")
    } else {
        ("machine", "machine")
    };
    let mut meta = s.meta.clone();
    if !meta.is_object() {
        meta = json!({});
    }
    meta["client"] = json!(s.client.unwrap_or(s.source_kind));
    let msg = NormMessage {
        external_id: s.key.to_string(),
        speaker: speaker.into(),
        author: author.into(),
        display_name: s.client.map(str::to_string),
        text: text.to_string(),
        meta,
        // every version its own dedupe key: the same words after a change back are a new version
        dedupe_extra: Some(crate::ids::new_id("sv")),
        ..NormMessage::default()
    };
    let conv = NormConversation {
        external_id: s.thread.to_string(),
        title: Some(s.thread_title.to_string()),
        ..NormConversation::default()
    };
    let st = store_batch(
        tx,
        ledger,
        &src,
        s.source_kind,
        "capture",
        &conv,
        &[msg],
        Capture::Live,
    )?;
    let changed = !st.ids.is_empty();
    let id: Option<String> = if let Some(id) = st.ids.first() {
        Some(id.clone())
    } else {
        tx.query_row(
            "SELECT r.id FROM records r JOIN conversations c ON c.id = r.conversation_id \
              WHERE c.source_id = ?1 AND c.external_id = ?2 AND r.external_id = ?3 AND r.is_current = 1",
            params![src, s.thread, format!("{}#0", s.key)],
            |r| r.get(0),
        )
        .optional()?
    };
    let id =
        id.ok_or_else(|| Error::Invalid("the text was kept out by an exclusion rule".into()))?;
    let (seq, version): (Option<i64>, i64) = tx.query_row(
        "SELECT ledger_seq, version_no FROM records WHERE id = ?1",
        [&id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok(Sealed {
        record_id: id,
        seq: u64::try_from(seq.unwrap_or(0)).unwrap_or(0),
        version,
        changed,
    })
}

/// What a superset function may send to a model for these objects (02 §0.3): only objects visible
/// to a cloud destination (spaces with `ai_access = all`, no sealed category, no hidden entry), each
/// as title + excerpt of at most `chars` characters, at most `max` of them. The rest is counted in
/// `held_back` so the estimate line can say `3 entries held back (sealed)`.
pub fn for_model(
    conn: &Connection,
    refs: &[ObjectRef],
    max: usize,
    chars: usize,
) -> Result<ModelPayload> {
    let mask = crate::notebooks::mask(conn, Destination::Remote)?;
    let mut out = ModelPayload::default();
    for r in refs {
        let visible = match r.kind.as_str() {
            "record" => mask.record_visible(conn, &r.id)?,
            "entity" => {
                let space: Option<String> = conn
                    .query_row(
                        "SELECT space_id FROM entities WHERE id = ?1",
                        [&r.id],
                        |x| x.get(0),
                    )
                    .optional()?
                    .flatten();
                mask.space_ok(space.as_deref()) && !mask.sealed_out(None, space.as_deref())
            }
            other => {
                let table = match other {
                    "note" => "notes",
                    "lesson" => "lessons",
                    "decision" => "decisions",
                    "direction" => "directions",
                    _ => "dead_ends",
                };
                let space: Option<String> = if other == "decision" {
                    conn.query_row(
                        "SELECT CASE scope WHEN 'space' THEN scope_id END FROM decisions WHERE id = ?1",
                        [&r.id],
                        |x| x.get(0),
                    )
                    .optional()?
                    .flatten()
                } else {
                    conn.query_row(
                        &format!("SELECT space_id FROM {table} WHERE id = ?1"),
                        [&r.id],
                        |x| x.get(0),
                    )
                    .optional()?
                    .flatten()
                };
                mask.object_visible(conn, other, &r.id, space.as_deref())?
            }
        };
        if !visible {
            out.held_back += 1;
            continue;
        }
        if out.items.len() >= max {
            out.over_cap += 1;
            continue;
        }
        let l = live(conn, r, None)?;
        if l.tombstone.is_some() {
            continue;
        }
        out.items.push(json!({"type": r.kind, "id": r.id, "title": clip(&l.title, 120), "excerpt": clip(&l.excerpt, chars)}));
    }
    Ok(out)
}

/// The part of a selection a model may see (02 §0.3).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ModelPayload {
    /// `{type, id, title, excerpt}` per object.
    pub items: Vec<Value>,
    /// Objects kept back by the mask (sealed category, space not `all`, hidden).
    pub held_back: usize,
    /// Objects over the cap.
    pub over_cap: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_order_free_and_thousands_group() {
        let a = ObjectRef::new("note", "note_1").unwrap();
        let b = ObjectRef::new("record", "rec_1").unwrap();
        assert_eq!(hash_refs(&[a.clone(), b.clone()]), hash_refs(&[b, a]));
        assert_eq!(thousands(12_480), "12,480");
        assert_eq!(thousands(5_000), "5,000");
        assert_eq!(thousands(12), "12");
        assert_eq!(
            ObjectRef::from_id("dead_01").map(|r| r.kind),
            Some("dead_end".into())
        );
        assert!(ObjectRef::from_id("xyz").is_none());
    }

    #[test]
    fn selection_json_uses_the_spec_names() {
        let s: Selection =
            serde_json::from_value(json!({"kind": "project", "projectId": "prj_1"})).unwrap();
        assert_eq!(
            s,
            Selection::Project {
                project_id: "prj_1".into()
            }
        );
        let s: Selection = serde_json::from_value(
            json!({"kind": "ids", "ids": [{"type": "note", "id": "note_1"}]}),
        )
        .unwrap();
        assert!(matches!(s, Selection::Ids { ids } if ids.len() == 1));
    }
}
