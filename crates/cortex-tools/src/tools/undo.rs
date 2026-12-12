//! Undo (07 §2.8.6): every action of an agent is a row in `action_log` with its way back. Undo of
//! an entry never deletes: `remember` / `correct` / `decide` / `record_outcome` are retracted
//! within 24 h (status and a dated ledger note, the words stay until the person forgets them);
//! `edit_entry` is undone by one more `amend` with the earlier text. `prove`, `backup`,
//! `timestamp`, `import` and `run_schema` cannot be undone.

use crate::ctx::{Args, Ctx, Out};
use crate::error::{ToolError, ToolResult};
use cortex_core::ledger::Ledger;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

/// 24 h for retracting entries.
pub const RETRACT_MS: i64 = 24 * 3600 * 1000;

/// Write an action with its way back; returns `act_…`.
#[allow(clippy::too_many_arguments, reason = "one row of action_log")]
pub fn log(
    cx: &Ctx<'_>,
    tx: &Connection,
    command: &str,
    params_json: &Value,
    inverse: &Value,
    banner: Option<&str>,
    ledger_seq: Option<i64>,
    undoable_ms: Option<i64>,
) -> ToolResult<String> {
    let id = cortex_core::ids::new_id("act");
    let now = cx.now();
    tx.execute(
        "INSERT INTO action_log(id, actor, client_id, command, params_json, inverse_json, banner_text, ledger_seq, created_at, undoable_until)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            id,
            cx.client.actor(),
            cx.client.id,
            command,
            params_json.to_string(),
            inverse.to_string(),
            banner,
            ledger_seq,
            now,
            undoable_ms.map(|m| now + m)
        ],
    )?;
    Ok(id)
}

/// Retract an object written by this client (status + ledger note; nothing deleted).
fn retract(cx: &Ctx<'_>, tx: &Connection, ty: &str, id: &str) -> ToolResult<Option<i64>> {
    let by = cx.client.actor();
    match ty {
        "record" => {
            // a dated `amend` says it was retracted; the earlier words stay in the record
            let (_, seq, _) = super::write::amend_own(
                cx,
                tx,
                id,
                &format!("Retracted by {} (undo).", cx.client.display_name),
                Some("retracted"),
            )?;
            return Ok(seq);
        }
        "lesson" => {
            tx.execute(
                "UPDATE lessons SET status = 'archived', updated_at = ?2 WHERE id = ?1",
                params![id, cx.now()],
            )?;
        }
        "decision" => {
            tx.execute(
                "UPDATE decisions SET status = 'archived', updated_at = ?2 WHERE id = ?1",
                params![id, cx.now()],
            )?;
            tx.execute(
                "UPDATE decisions SET status = 'active', superseded_by = NULL, updated_at = ?2 WHERE superseded_by = ?1",
                params![id, cx.now()],
            )?;
        }
        "outcome" => {
            let dir: Option<String> = tx
                .query_row(
                    "SELECT direction_id FROM outcomes WHERE id = ?1",
                    [id],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(d) = dir {
                tx.execute(
                    "UPDATE directions SET status = 'open', outcome_seq = NULL, updated_at = ?2 WHERE id = ?1",
                    params![d, cx.now()],
                )?;
            }
        }
        _ => {}
    }
    let _ = by;
    Ok(None)
}

/// `undo`.
pub fn undo(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let any = args.s("client_scope") == Some("any");
    if any && cx.surface != "app" {
        return Err(ToolError::new(
            "WRITE_FORBIDDEN",
            "only the app's own AI may undo other clients' actions",
        ));
    }
    let now = cx.now();
    cx.write(|tx| {
        let row: Option<(String, String, String, Option<i64>, Option<i64>, String)> = match args.s("action") {
            Some(a) => tx
                .query_row(
                    "SELECT id, command, inverse_json, undoable_until, undone_at, coalesce(client_id, '') FROM action_log WHERE id = ?1",
                    [a],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
                )
                .optional()?,
            None => tx
                .query_row(
                    "SELECT id, command, inverse_json, undoable_until, undone_at, coalesce(client_id, '') FROM action_log
                      WHERE client_id = ?1 AND undone_at IS NULL ORDER BY created_at DESC, rowid DESC LIMIT 1",
                    [&cx.client.id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
                )
                .optional()?,
        };
        let (id, command, inverse, until, undone, owner) =
            row.ok_or_else(|| ToolError::new("NOT_FOUND", "there is nothing to undo"))?;
        if owner != cx.client.id && !any {
            return Err(ToolError::new("NOT_FOUND", "there is nothing of yours to undo").details(json!({"ref": id})));
        }
        if undone.is_some() {
            return Err(ToolError::new("CONFLICT", "this action was already undone"));
        }
        let inv: Value = serde_json::from_str(&inverse).unwrap_or_else(|_| json!({"kind": "none"}));
        let kind = inv.s("kind").unwrap_or("none").to_string();
        if kind == "none" {
            return Err(ToolError::new("NOT_UNDOABLE", format!("{command} cannot be undone"))
                .details(json!({"action": id})));
        }
        if until.is_some_and(|u| u < now) {
            return Err(ToolError::new("NOT_UNDOABLE", "the time to undo this action has passed"));
        }
        let mut restored = json!({});
        let mut seq = None;
        match kind.as_str() {
            "ui" => {
                let prev = inv.get("previous").cloned().unwrap_or_else(|| json!({}));
                cortex_core::db::set_setting(tx, "ui.view", &prev, now)?;
                cx.env.emit("ui.command", json!({"command": "undo", "action": id, "restore": prev, "client": cx.client.slug}));
                restored = json!({"view": prev});
            }
            "retract" => {
                let ty = inv.s("object_type").unwrap_or("");
                let oid = inv.s("id").unwrap_or("");
                seq = retract(cx, tx, ty, oid)?;
                if let Some(rec) = inv.s("record") {
                    seq = retract(cx, tx, "record", rec)?;
                }
                restored = json!({"retracted": oid});
            }
            "amend" => {
                let rec = inv.s("record").unwrap_or("");
                let text = inv.s("text").unwrap_or("");
                // the person's correction is undone as hers (a version of her words again)
                let person = inv.get("person").and_then(Value::as_bool) == Some(true);
                let (new_id, new_seq, _) =
                    super::write::amend_record(cx, tx, rec, text, Some("undo"), person)?;
                seq = new_seq;
                restored = json!({"ref": new_id});
            }
            "folder_created" => {
                let f = inv.s("folder").unwrap_or("");
                tx.execute("DELETE FROM folder_membership WHERE folder_id = ?1", [f])?;
                tx.execute("DELETE FROM folders WHERE id = ?1", [f])?;
                restored = json!({"removed_folder": f});
            }
            "filed" => {
                let mut n = 0;
                for m in inv.get("moves").and_then(Value::as_array).cloned().unwrap_or_default() {
                    let oid = m.s("id").unwrap_or("");
                    let ty = m.s("type").unwrap_or("record");
                    tx.execute(
                        "DELETE FROM folder_membership WHERE folder_id = ?1 AND object_type = ?2 AND object_id = ?3",
                        params![m.s("to").unwrap_or(""), ty, oid],
                    )?;
                    for f in m.list("from").unwrap_or_default() {
                        tx.execute(
                            "INSERT OR IGNORE INTO folder_membership(folder_id, object_type, object_id, is_primary, created_by, created_at) VALUES (?1, ?2, ?3, CASE WHEN EXISTS (SELECT 1 FROM folder_membership x WHERE x.object_type = ?2 AND x.object_id = ?3 AND x.is_primary = 1) THEN 0 ELSE 1 END, ?4, ?5)",
                            params![f, ty, oid, cx.client.actor(), now],
                        )?;
                    }
                    n += 1;
                }
                super::notes::recount(tx)?;
                restored = json!({"entries": n});
            }
            "merged" => {
                let from = inv.s("from").unwrap_or("");
                let into = inv.s("into").unwrap_or("");
                let mut n = 0;
                for m in inv.get("moved").and_then(Value::as_array).cloned().unwrap_or_default() {
                    let (ty, oid) = (m.s("type").unwrap_or("record"), m.s("id").unwrap_or(""));
                    n += tx.execute(
                        "UPDATE folder_membership SET folder_id = ?1 WHERE folder_id = ?2 AND object_type = ?3 AND object_id = ?4",
                        params![from, into, ty, oid],
                    )?;
                }
                tx.execute("UPDATE folders SET merged_into = NULL, updated_at = ?2 WHERE id = ?1", params![from, now])?;
                if let Some(name) = inv.s("name") {
                    tx.execute("UPDATE folders SET name = ?2 WHERE id = ?1", params![into, name])?;
                }
                super::notes::recount(tx)?;
                restored = json!({"folder": from, "moved_back": n});
            }
            "notes_refreshed" => {
                // the note writer's run taken back: each note's version before comes back as a new
                // version (05 §12.8: the history keeps both), its file follows
                let vault = inv.s("vault").map(std::path::PathBuf::from);
                let mut back = Vec::new();
                for n in inv.get("notes").and_then(Value::as_array).cloned().unwrap_or_default() {
                    let note = n.s("note").unwrap_or("");
                    let version = n.get("version").and_then(Value::as_i64).unwrap_or(0);
                    let v = cortex_core::notes::store::revert(tx, note, version, &cx.client.actor(), now)
                        .map_err(|e| ToolError::new("CONFLICT", e.to_string()))?;
                    if let Some(dir) = &vault {
                        cortex_core::notes::vault::write(tx, dir, note)?;
                    }
                    back.push(json!({"ref": note, "version": v}));
                }
                restored = json!({"notes": back});
            }
            "not_mine" => {
                let ledger = Ledger::load(tx, cx.env.clock())?;
                let scope = cortex_core::not_mine::Scope::Conversation(inv.s("conversation").unwrap_or("").to_string());
                let u = cortex_core::not_mine::undo(tx, &ledger, &scope)?;
                restored = json!({"restored_records": u.restored_records});
            }
            "exclusion" => {
                let ledger = Ledger::load(tx, cx.env.clock())?;
                cortex_core::exclude::set_enabled(tx, &ledger, inv.s("rule").unwrap_or(""), false)?;
                restored = json!({"disabled_rule": inv.s("rule")});
            }
            other => {
                return Err(ToolError::new("NOT_UNDOABLE", format!("unknown way back {other}")));
            }
        }
        tx.execute("UPDATE action_log SET undone_at = ?2 WHERE id = ?1", params![id, now])?;
        let v = json!({"undone": id, "kind": command, "restored": restored, "ledger_seq": seq});
        Ok(Out::new(v, format!("Undone: {command} ({id}).")))
    })
}
