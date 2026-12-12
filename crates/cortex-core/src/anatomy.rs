//! Group → anatomical region (spec 16 §2.3, test 13): every space, project or source keeps its region
//! across restarts; the layout fills in new groups; a region the human pinned is never moved.
use crate::error::{Error, Result};
use rusqlite::{params, Connection};
use serde_json::{json, Value};

const KINDS: [&str; 4] = ["space", "folder", "project", "source"];

/// All stored assignments.
pub fn list(conn: &Connection) -> Result<Vec<Value>> {
    let mut st = conn.prepare(
        "SELECT a.group_kind, a.group_id, a.region_id, a.pinned, r.display_name FROM anatomy_assignment a
           JOIN anatomy_regions r ON r.region_id = a.region_id ORDER BY a.group_kind, a.group_id",
    )?;
    let rows = st.query_map([], |r| {
        Ok(json!({
            "group_kind": r.get::<_, String>(0)?, "group_id": r.get::<_, String>(1)?,
            "region_id": r.get::<_, String>(2)?, "pinned": r.get::<_, i64>(3)? == 1,
            "region": r.get::<_, String>(4)?,
        }))
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

fn region_key(name: &str) -> String {
    let mut k = String::new();
    for ch in name.to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            k.push(ch);
        } else if !k.ends_with('_') {
            k.push('_');
        }
    }
    k.trim_matches('_').chars().take(80).collect()
}

fn ensure_region(conn: &Connection, name: &str) -> Result<String> {
    let key = region_key(name);
    if key.is_empty() || !key.starts_with(|c: char| c.is_ascii_lowercase()) {
        return Err(Error::Invalid(format!("bad region name {name}")));
    }
    let kind = if name.to_lowercase().contains("lobe")
        || name.to_lowercase().contains("gyr")
        || name.to_lowercase().contains("insula")
    {
        "cortex_region"
    } else {
        "deep_structure"
    };
    conn.execute(
        "INSERT INTO anatomy_regions(region_id, kind, display_name, mesh_ref) VALUES (?1, ?2, ?3, ?3)
         ON CONFLICT(region_id) DO NOTHING",
        params![key, kind, name],
    )?;
    Ok(key)
}

/// Store the layout's assignments: new groups are added, moved groups updated — pinned ones never.
pub fn save_auto(conn: &Connection, items: &[(String, String, String)], now: i64) -> Result<usize> {
    let mut n = 0;
    for (kind, id, region) in items {
        if !KINDS.contains(&kind.as_str()) || id.is_empty() || id.len() > 64 {
            continue;
        }
        let key = ensure_region(conn, region)?;
        n += conn.execute(
            "INSERT INTO anatomy_assignment(group_kind, group_id, region_id, pinned, assigned_at)
             VALUES (?1, ?2, ?3, 0, ?4)
             ON CONFLICT(group_kind, group_id) DO UPDATE SET region_id = excluded.region_id,
               assigned_at = excluded.assigned_at
             WHERE anatomy_assignment.pinned = 0 AND anatomy_assignment.region_id <> excluded.region_id",
            params![kind, id, key, now],
        )?;
    }
    Ok(n)
}

/// The human pins a group to a region (or releases it with `pinned = false`).
pub fn pin(
    conn: &Connection,
    kind: &str,
    id: &str,
    region: &str,
    pinned: bool,
    now: i64,
) -> Result<()> {
    if !KINDS.contains(&kind) || id.is_empty() {
        return Err(Error::Invalid(
            "group_kind must be space, folder, project or source".into(),
        ));
    }
    let key = ensure_region(conn, region)?;
    conn.execute(
        "INSERT INTO anatomy_assignment(group_kind, group_id, region_id, pinned, assigned_at) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(group_kind, group_id) DO UPDATE SET region_id = excluded.region_id, pinned = excluded.pinned,
           assigned_at = excluded.assigned_at",
        params![kind, id, key, i64::from(pinned), now],
    )?;
    Ok(())
}
