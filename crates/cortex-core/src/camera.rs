//! Camera bookmarks (spec 16 §1, test 22): a named camera per view, restored exactly (target, distance,
//! angles, roll, field of view, screen pan). Stored in `camera_bookmarks` (V0012).
use crate::error::{Error, Result};
use crate::ids::new_id;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

/// All bookmarks of a view, oldest first.
pub fn list(conn: &Connection, view: &str) -> Result<Vec<Value>> {
    let mut st = conn.prepare(
        "SELECT id, name, camera_json, created_at FROM camera_bookmarks WHERE view = ?1 ORDER BY created_at, id",
    )?;
    let rows = st.query_map([view], |r| {
        let cam: String = r.get(2)?;
        Ok(json!({
            "id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?,
            "camera": serde_json::from_str::<Value>(&cam).unwrap_or(Value::Null),
            "created_at": r.get::<_, i64>(3)?,
        }))
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Save (or overwrite by name) a bookmark. The camera must be an object with finite numbers.
pub fn save(conn: &Connection, view: &str, name: &str, camera: &Value, now: i64) -> Result<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 || view.is_empty() || view.len() > 40 {
        return Err(Error::Invalid(
            "bookmark needs a view and a name of 1–80 characters".into(),
        ));
    }
    let ok = camera.as_object().is_some_and(|o| {
        ["distance", "yaw", "pitch", "fovY"].iter().all(|k| {
            o.get(*k)
                .and_then(Value::as_f64)
                .is_some_and(f64::is_finite)
        }) && o.get("target").and_then(Value::as_array).is_some_and(|a| {
            a.len() == 3 && a.iter().all(|x| x.as_f64().is_some_and(f64::is_finite))
        })
    });
    if !ok || camera.to_string().len() > 4096 {
        return Err(Error::Invalid(
            "camera must carry target[3], distance, yaw, pitch and fovY".into(),
        ));
    }
    let existing: Option<String> = conn
        .query_row(
            "SELECT id FROM camera_bookmarks WHERE view = ?1 AND name = ?2",
            [view, name],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        conn.execute(
            "UPDATE camera_bookmarks SET camera_json = ?1 WHERE id = ?2",
            params![camera.to_string(), id],
        )?;
        return Ok(id);
    }
    let id = new_id("cbm");
    conn.execute(
        "INSERT INTO camera_bookmarks(id, view, name, camera_json, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, view, name, camera.to_string(), now],
    )?;
    Ok(id)
}

/// Delete a bookmark; true when one was removed.
pub fn delete(conn: &Connection, id: &str) -> Result<bool> {
    Ok(conn.execute("DELETE FROM camera_bookmarks WHERE id = ?1", [id])? > 0)
}
