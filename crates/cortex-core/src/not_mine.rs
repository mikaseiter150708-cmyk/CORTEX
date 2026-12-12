//! "Not mine" (04 §11, 03 §20.6): a conversation — or one message, a whole source or a project — is
//! marked as not the person's own. Its records are hidden with reason `not_mine` (out of search,
//! canvas, counters and everything a later stage reads), their chunks and vectors are removed, and
//! what was derived only from them is retracted. The text stays in the encrypted database (anything
//! else would be Forget) and can be brought back with [`undo`].
//!
//! The ledger entries of the records are never touched. The ledger gets one system entry per mark
//! (`reason = not_mine`, text `event=not_mine`, the SHA-256 of the conversation's external id and the
//! number of records) and one per undo (`reason = tombstone_revoked`, text `event=not_mine_undone`):
//! `add` entries with payload `system`, as 06 has no `note` op (D-017).

use crate::clock::Clock;
use crate::db::Db;
use crate::error::{Error, Result};
use crate::ids::new_id;
use crate::jobs;
use crate::ledger::{AppendRequest, Ledger};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// What is marked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// One conversation (`conv_…`): "This isn't mine".
    Conversation(String),
    /// One message (`rec_…`): "This message isn't mine".
    Record(String),
    /// Everything of one source (`src_…`), also what arrives later.
    Source(String),
    /// Everything of one project (`prj_…`), also what arrives later.
    Project(String),
}

impl Scope {
    /// From an id, by its prefix.
    pub fn parse(id: &str) -> Result<Self> {
        match id.split_once('_').map(|(p, _)| p) {
            Some("conv") => Ok(Scope::Conversation(id.into())),
            Some("rec") => Ok(Scope::Record(id.into())),
            Some("src") => Ok(Scope::Source(id.into())),
            Some("prj") => Ok(Scope::Project(id.into())),
            _ => Err(Error::Invalid(format!(
                "{id} is not a conversation, record, source or project"
            ))),
        }
    }

    /// `conversation`, `record`, `source` or `project`.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Scope::Conversation(_) => "conversation",
            Scope::Record(_) => "record",
            Scope::Source(_) => "source",
            Scope::Project(_) => "project",
        }
    }

    /// The id.
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            Scope::Conversation(i) | Scope::Record(i) | Scope::Source(i) | Scope::Project(i) => i,
        }
    }

    /// Condition on `records` (plain column names, the id is `?1`).
    fn records_sql(&self) -> &'static str {
        match self {
            Scope::Conversation(_) => "conversation_id = ?1",
            // the message in all its versions
            Scope::Record(_) => {
                "(id = ?1 OR (external_id IS NOT NULL AND conversation_id IS NOT NULL
                   AND (conversation_id, external_id) = (SELECT conversation_id, external_id FROM records WHERE id = ?1)))"
            }
            Scope::Source(_) => {
                "(source_id = ?1 OR conversation_id IN (SELECT id FROM conversations WHERE source_id = ?1))"
            }
            Scope::Project(_) => {
                "(project_id = ?1 OR conversation_id IN (SELECT id FROM conversations WHERE project_id = ?1))"
            }
        }
    }

    /// Condition on `conversations` (the id is `?1`).
    fn conversations_sql(&self) -> &'static str {
        match self {
            Scope::Conversation(_) => "id = ?1",
            Scope::Record(_) => "0 = length(?1)",
            Scope::Source(_) => "source_id = ?1",
            Scope::Project(_) => "project_id = ?1",
        }
    }
}

/// A row of `not_mine_marks`.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Mark {
    /// `nmm_…`
    pub id: String,
    /// `conversation`, `record`, `source` or `project`.
    pub scope: String,
    /// The marked id.
    pub scope_id: String,
    /// Records hidden by the mark.
    pub records: u64,
    /// When it was marked ("Marked as not yours on …"), ms.
    pub marked_at: i64,
    /// When it was undone, ms.
    pub undone_at: Option<i64>,
    /// Ledger entry of the mark.
    pub ledger_seq: Option<i64>,
    /// Ledger entry of the undo.
    pub undo_seq: Option<i64>,
    /// `user`, `ai` or `system`.
    pub created_by: String,
}

const MARK_COLS: &str =
    "id, scope, scope_id, records, marked_at, undone_at, ledger_seq, undo_seq, created_by";

fn mark_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Mark> {
    Ok(Mark {
        id: r.get(0)?,
        scope: r.get(1)?,
        scope_id: r.get(2)?,
        records: u64::try_from(r.get::<_, i64>(3)?).unwrap_or(0),
        marked_at: r.get(4)?,
        undone_at: r.get(5)?,
        ledger_seq: r.get(6)?,
        undo_seq: r.get(7)?,
        created_by: r.get(8)?,
    })
}

/// The active mark of a scope, if it is marked.
pub fn status(conn: &Connection, scope: &Scope) -> Result<Option<Mark>> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT {MARK_COLS} FROM not_mine_marks WHERE scope = ?1 AND scope_id = ?2 AND undone_at IS NULL"
            ),
            params![scope.kind(), scope.id()],
            mark_row,
        )
        .optional()?)
}

/// All marks, newest first; `with_undone` includes those taken back.
pub fn list(conn: &Connection, with_undone: bool) -> Result<Vec<Mark>> {
    let filter = if with_undone {
        ""
    } else {
        "WHERE undone_at IS NULL"
    };
    let mut st = conn.prepare(&format!(
        "SELECT {MARK_COLS} FROM not_mine_marks {filter} ORDER BY marked_at DESC, id DESC"
    ))?;
    let rows = st.query_map([], mark_row)?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// For pipeline step S4: is the source or the project of an arriving conversation marked (its records
/// then arrive hidden), and is any single message marked (a newer version then inherits the mark)?
pub fn arriving(
    conn: &Connection,
    source_id: &str,
    project_path: Option<&str>,
) -> Result<(bool, bool)> {
    let (scope, record): (i64, i64) = conn.query_row(
        "SELECT (SELECT count(*) FROM not_mine_marks WHERE undone_at IS NULL AND
                   ((scope = 'source' AND scope_id = ?1) OR
                    (scope = 'project' AND scope_id = (SELECT id FROM projects WHERE path = ?2)))),
                (SELECT count(*) FROM not_mine_marks WHERE undone_at IS NULL AND scope = 'record')",
        params![source_id, project_path],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok((scope > 0, record > 0))
}

fn sha(text: &str) -> String {
    hex::encode(Sha256::digest(text.as_bytes()))
}

/// What the ledger says about the scope: never a title, a path or a name in clear.
fn ledger_pairs(conn: &Connection, scope: &Scope) -> Result<Vec<(&'static str, String)>> {
    let missing = || Error::NotFound(scope.id().to_string());
    let mut pairs = vec![("scope", scope.kind().to_string())];
    match scope {
        Scope::Conversation(id) => {
            let ext: Option<String> = conn
                .query_row(
                    "SELECT external_id FROM conversations WHERE id = ?1",
                    [id],
                    |r| r.get(0),
                )
                .optional()?
                .ok_or_else(missing)?;
            pairs.push(("conversation", sha(ext.as_deref().unwrap_or(id))));
        }
        Scope::Record(id) => {
            let seq: Option<i64> = conn
                .query_row("SELECT ledger_seq FROM records WHERE id = ?1", [id], |r| {
                    r.get(0)
                })
                .optional()?
                .ok_or_else(missing)?;
            pairs.push(("record_seq", seq.unwrap_or(0).to_string()));
        }
        Scope::Source(id) => {
            let kind: String = conn
                .query_row("SELECT kind FROM sources WHERE id = ?1", [id], |r| r.get(0))
                .optional()?
                .ok_or_else(missing)?;
            pairs.push(("source", kind));
        }
        Scope::Project(id) => {
            let name: String = conn
                .query_row("SELECT name FROM projects WHERE id = ?1", [id], |r| {
                    r.get(0)
                })
                .optional()?
                .ok_or_else(missing)?;
            pairs.push(("project", sha(&name)));
        }
    }
    Ok(pairs)
}

/// What [`mark`] did.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Marked {
    /// The mark.
    pub mark: Mark,
    /// It was marked before; nothing changed and no ledger entry was written.
    pub already: bool,
    /// Conversations flagged `not_mine`.
    pub conversations: u64,
    /// Records in the scope (the count in the ledger entry).
    pub records: u64,
    /// Records that were visible until now.
    pub hidden_records: u64,
    /// Chunk rows (with their vectors) removed.
    pub chunks_removed: u64,
    /// Facts retracted and lessons, preferences, decisions archived: this was their only evidence.
    pub retracted: u64,
    /// Notes marked stale (to be written again without these records).
    pub notes_affected: u64,
    /// Other derived objects citing these records that need a new look by the memory stages.
    pub rederive: u64,
    /// Seq of the ledger entry.
    pub ledger_seq: i64,
}

/// What [`undo`] did.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Undone {
    /// The mark, now undone.
    pub mark: Mark,
    /// Records visible again.
    pub restored_records: u64,
    /// Records that stay hidden: a `hide` rule or another mark still holds them.
    pub still_hidden: u64,
    /// Conversations no longer flagged.
    pub conversations: u64,
    /// Facts, lessons, preferences and decisions put back.
    pub restored_derived: u64,
    /// Notes marked stale (to be written again with these records).
    pub notes_affected: u64,
    /// Seq of the ledger entry.
    pub ledger_seq: i64,
}

/// "Another active mark covers this record" — for `UPDATE records`, plain column names.
const COVERED: &str = "EXISTS (SELECT 1 FROM not_mine_marks m WHERE m.undone_at IS NULL AND (
     (m.scope = 'record' AND (m.scope_id = records.id OR m.scope_id = records.version_of))
  OR (m.scope = 'conversation' AND m.scope_id = records.conversation_id)
  OR (m.scope = 'source' AND (m.scope_id = records.source_id
        OR m.scope_id = (SELECT source_id FROM conversations WHERE id = records.conversation_id)))
  OR (m.scope = 'project' AND (m.scope_id = records.project_id
        OR m.scope_id = (SELECT project_id FROM conversations WHERE id = records.conversation_id)))))";

/// Tables whose rows have a state for "no longer believed": (object type, table, that state).
const RETRACTABLE: [(&str, &str, &str); 4] = [
    ("fact", "facts", "retracted"),
    ("lesson", "lessons", "archived"),
    ("preference", "preferences", "archived"),
    ("decision", "decisions", "archived"),
];

/// Step 4 of 04 §11 after the records are hidden: derived objects whose only evidence is hidden are
/// retracted (facts) or archived (lessons, preferences, decisions); notes are marked stale; everything
/// else that cites a hidden record is listed for the memory stages. Returns the effects for undo.
fn settle_derived(conn: &Connection, scope: &Scope, now: i64) -> Result<Value> {
    let objects: Vec<(String, String)> = {
        let mut st = conn.prepare(&format!(
            "SELECT DISTINCT object_type, object_id FROM provenance
              WHERE record_id IN (SELECT id FROM records WHERE {})",
            scope.records_sql()
        ))?;
        let rows = st.query_map([scope.id()], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let (mut retracted, mut stale, mut rederive) = (Vec::new(), Vec::new(), Vec::new());
    for (kind, id) in objects {
        if kind == "note" {
            conn.execute("UPDATE notes SET stale = 1 WHERE id = ?1", [&id])?;
            stale.push(json!(id));
            continue;
        }
        let supported: i64 = conn.query_row(
            "SELECT count(*) FROM provenance p JOIN records r ON r.id = p.record_id
              WHERE p.object_type = ?1 AND p.object_id = ?2 AND r.hidden = 0",
            params![kind, id],
            |r| r.get(0),
        )?;
        let table = RETRACTABLE.iter().find(|t| t.0 == kind);
        let (Some((_, table, gone)), 0) = (table, supported) else {
            rederive.push(json!([kind, id]));
            continue;
        };
        let before: Option<String> = conn
            .query_row(
                &format!("SELECT status FROM {table} WHERE id = ?1"),
                [&id],
                |r| r.get(0),
            )
            .optional()?;
        let live = matches!(
            (kind.as_str(), before.as_deref()),
            ("fact", Some("active" | "disputed")) | (_, Some("active"))
        );
        if !live {
            continue;
        }
        if kind == "fact" {
            conn.execute(
                "UPDATE facts SET status = 'retracted', invalidated_at = ?2, updated_at = ?2 WHERE id = ?1",
                params![id, now],
            )?;
        } else {
            conn.execute(
                &format!("UPDATE {table} SET status = '{gone}', updated_at = ?2 WHERE id = ?1"),
                params![id, now],
            )?;
        }
        retracted.push(json!([kind, id, before]));
    }
    Ok(json!({"retracted": retracted, "stale": stale, "rederive": rederive}))
}

/// Undo of [`settle_derived`]: what the mark retracted or archived gets its state back, and the
/// notes are marked stale again so they are written with the records.
fn restore_derived(conn: &Connection, effects: &Value, now: i64) -> Result<(u64, u64)> {
    let mut restored = 0u64;
    for e in effects
        .get("retracted")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let (Some(kind), Some(id)) = (
            e.get(0).and_then(Value::as_str),
            e.get(1).and_then(Value::as_str),
        ) else {
            continue;
        };
        let before = e.get(2).and_then(Value::as_str).unwrap_or("active");
        let Some((_, table, state)) = RETRACTABLE.iter().find(|t| t.0 == kind) else {
            continue;
        };
        let n = if kind == "fact" {
            conn.execute(
                "UPDATE facts SET status = ?2, invalidated_at = NULL, updated_at = ?3 WHERE id = ?1 AND status = 'retracted'",
                params![id, before, now],
            )?
        } else {
            conn.execute(
                &format!(
                    "UPDATE {table} SET status = 'active', updated_at = ?2 WHERE id = ?1 AND status = '{state}'"
                ),
                params![id, now],
            )?
        };
        restored += u64::try_from(n).unwrap_or(0);
    }
    let mut notes = 0u64;
    for id in effects
        .get("stale")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        notes += u64::try_from(conn.execute("UPDATE notes SET stale = 1 WHERE id = ?1", [id])?)
            .unwrap_or(0);
    }
    Ok((restored, notes))
}

fn count(conn: &Connection, sql: &str, id: &str) -> Result<u64> {
    let n: i64 = conn.query_row(sql, [id], |r| r.get(0))?;
    Ok(u64::try_from(n).unwrap_or(0))
}

fn len(v: &Value, key: &str) -> u64 {
    v.get(key)
        .and_then(Value::as_array)
        .map_or(0, |a| u64::try_from(a.len()).unwrap_or(0))
}

/// Mark a conversation, a message, a source or a project as not the person's own (04 §11 steps 1–5).
/// Marking twice changes nothing. Must run inside `BEGIN IMMEDIATE`.
pub fn mark(
    conn: &Connection,
    ledger: &Ledger<'_>,
    scope: &Scope,
    created_by: &str,
) -> Result<Marked> {
    if !["user", "ai", "system"].contains(&created_by) {
        return Err(Error::Invalid(format!("unknown creator {created_by}")));
    }
    let mut pairs = ledger_pairs(conn, scope)?;
    let id = scope.id();
    let records_sql = scope.records_sql();
    if let Some(m) = status(conn, scope)? {
        return Ok(Marked {
            conversations: 0,
            records: m.records,
            hidden_records: 0,
            chunks_removed: 0,
            retracted: 0,
            notes_affected: 0,
            rederive: 0,
            ledger_seq: m.ledger_seq.unwrap_or(0),
            already: true,
            mark: m,
        });
    }
    let now = ledger.clock.now_ms();
    let conversations = conn.execute(
        &format!(
            "UPDATE conversations SET not_mine = 1, not_mine_at = ?2 WHERE not_mine = 0 AND {}",
            scope.conversations_sql()
        ),
        params![id, now],
    )?;
    let records = count(
        conn,
        &format!("SELECT count(*) FROM records WHERE {records_sql}"),
        id,
    )?;
    let hidden_records = count(
        conn,
        &format!("SELECT count(*) FROM records WHERE hidden = 0 AND {records_sql}"),
        id,
    )?;
    // the full-text index and the counters follow by trigger (03 §10); a record the person hid by
    // hand keeps its own reason and is not brought back by an undo
    conn.execute(
        &format!(
            "UPDATE records SET hidden = 1, hidden_reason = 'not_mine'
              WHERE (hidden = 0 OR hidden_reason = 'exclusion') AND {records_sql}"
        ),
        [id],
    )?;
    let chunks = conn.execute(
        &format!(
            "DELETE FROM chunks WHERE record_id IN (SELECT id FROM records WHERE {records_sql})"
        ),
        [id],
    )?;
    let effects = settle_derived(conn, scope, now)?;
    pairs.push(("event", "not_mine".to_string()));
    pairs.push(("records", records.to_string()));
    if matches!(scope, Scope::Source(_) | Scope::Project(_)) {
        pairs.push(("conversations", conversations.to_string()));
    }
    let a = ledger.append(conn, &AppendRequest::system("not_mine", &pairs))?;
    let seq = i64::try_from(a.seq).unwrap_or(i64::MAX);
    let mark_id = new_id("nmm");
    conn.execute(
        "INSERT INTO not_mine_marks(id, scope, scope_id, records, effects, ledger_seq, marked_at, created_by)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
        params![
            mark_id,
            scope.kind(),
            id,
            i64::try_from(records).unwrap_or(i64::MAX),
            effects.to_string(),
            seq,
            now,
            created_by
        ],
    )?;
    let mark = status(conn, scope)?.ok_or_else(|| Error::NotFound(mark_id))?;
    Ok(Marked {
        mark,
        already: false,
        conversations: u64::try_from(conversations).unwrap_or(0),
        records,
        hidden_records,
        chunks_removed: u64::try_from(chunks).unwrap_or(0),
        retracted: len(&effects, "retracted"),
        notes_affected: len(&effects, "stale"),
        rederive: len(&effects, "rederive"),
        ledger_seq: seq,
    })
}

/// Take a mark back (04 §11 "Undo"): flags back, the full-text index follows by trigger, derived
/// objects get their state back, the ledger gets `not_mine_undone`. Records a `hide` rule or another
/// mark still holds stay hidden. Chunks come back with the next `chunk` job.
/// Must run inside `BEGIN IMMEDIATE`.
pub fn undo(conn: &Connection, ledger: &Ledger<'_>, scope: &Scope) -> Result<Undone> {
    let Some(m) = status(conn, scope)? else {
        return Err(Error::NotFound(format!(
            "{} is not marked as not yours",
            scope.id()
        )));
    };
    let mut pairs = ledger_pairs(conn, scope)?;
    let now = ledger.clock.now_ms();
    let id = scope.id();
    let records_sql = scope.records_sql();
    let effects: Value = conn
        .query_row(
            "SELECT effects FROM not_mine_marks WHERE id = ?1",
            [&m.id],
            |r| r.get::<_, String>(0),
        )
        .map(|s| serde_json::from_str(&s).unwrap_or(Value::Null))?;
    conn.execute(
        "UPDATE not_mine_marks SET undone_at = ?2 WHERE id = ?1",
        params![m.id, now.max(m.marked_at)],
    )?;
    let still = conn.execute(
        &format!(
            "UPDATE records SET hidden_reason = 'exclusion'
              WHERE hidden_reason = 'not_mine' AND {records_sql} AND NOT {COVERED}
                AND EXISTS (SELECT 1 FROM exclusion_matches x WHERE x.record_id = records.id AND x.effect = 'hide')"
        ),
        [id],
    )?;
    let restored = conn.execute(
        &format!(
            "UPDATE records SET hidden = 0, hidden_reason = NULL
              WHERE hidden_reason = 'not_mine' AND {records_sql} AND NOT {COVERED}"
        ),
        [id],
    )?;
    let covered = count(
        conn,
        &format!("SELECT count(*) FROM records WHERE hidden_reason = 'not_mine' AND {records_sql}"),
        id,
    )?;
    let conversations = conn.execute(
        &format!(
            "UPDATE conversations SET not_mine = 0, not_mine_at = NULL WHERE not_mine = 1 AND {}
               AND NOT EXISTS (SELECT 1 FROM not_mine_marks m WHERE m.undone_at IS NULL AND (
                     (m.scope = 'conversation' AND m.scope_id = conversations.id)
                  OR (m.scope = 'source' AND m.scope_id = conversations.source_id)
                  OR (m.scope = 'project' AND m.scope_id = conversations.project_id)))",
            scope.conversations_sql()
        ),
        [id],
    )?;
    let (restored_derived, notes) = restore_derived(conn, &effects, now)?;
    pairs.push(("event", "not_mine_undone".to_string()));
    pairs.push(("records", restored.to_string()));
    if let Some(s) = m.ledger_seq {
        pairs.push(("undoes_seq", s.to_string()));
    }
    let a = ledger.append(conn, &AppendRequest::system("tombstone_revoked", &pairs))?;
    let seq = i64::try_from(a.seq).unwrap_or(i64::MAX);
    conn.execute(
        "UPDATE not_mine_marks SET undo_seq = ?2 WHERE id = ?1",
        params![m.id, seq],
    )?;
    let mark = conn.query_row(
        &format!("SELECT {MARK_COLS} FROM not_mine_marks WHERE id = ?1"),
        [&m.id],
        mark_row,
    )?;
    Ok(Undone {
        mark,
        restored_records: u64::try_from(restored).unwrap_or(0),
        still_hidden: u64::try_from(still).unwrap_or(0) + covered,
        conversations: u64::try_from(conversations).unwrap_or(0),
        restored_derived,
        notes_affected: notes,
        ledger_seq: seq,
    })
}

/// Queue the job `not_mine` (priority 90): payload `{"id": "conv_…", "undo": false}`.
pub fn enqueue(conn: &Connection, scope: &Scope, undo: bool, now: i64) -> Result<String> {
    jobs::enqueue(
        conn,
        "not_mine",
        &json!({"id": scope.id(), "undo": undo}),
        jobs::prio::PRIVACY,
        Some(&format!(
            "not_mine:{}:{}",
            scope.id(),
            if undo { "undo" } else { "mark" }
        )),
        now,
    )
}

/// Run a `not_mine` job: the whole mark (or undo) is one transaction together with the job's end, so
/// a stop in the middle leaves nothing half done and the job simply runs again.
pub fn run_job(db: &Db, clock: &dyn Clock, job_id: &str) -> Result<Value> {
    let mut w = db.writer();
    let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let job = jobs::get(&tx, job_id)?;
    let scope = Scope::parse(
        job.payload
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default(),
    )?;
    let ledger = Ledger::load(&tx, clock)?;
    let out = if job.payload.get("undo").and_then(Value::as_bool) == Some(true) {
        serde_json::to_value(undo(&tx, &ledger, &scope)?)?
    } else {
        serde_json::to_value(mark(&tx, &ledger, &scope, "user")?)?
    };
    jobs::done(&tx, job_id, &out, clock.now_ms())?;
    tx.commit()?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_from_id() {
        assert_eq!(
            Scope::parse("conv_01JABCDEFGHJKMNPQRSTVWXYZ0")
                .unwrap()
                .kind(),
            "conversation"
        );
        assert_eq!(
            Scope::parse("rec_X").unwrap(),
            Scope::Record("rec_X".into())
        );
        assert_eq!(Scope::parse("src_X").unwrap().kind(), "source");
        assert_eq!(Scope::parse("prj_X").unwrap().id(), "prj_X");
        assert!(Scope::parse("note_X").is_err());
        assert!(Scope::parse("conv").is_err());
    }
}
