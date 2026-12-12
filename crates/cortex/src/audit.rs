//! The one-time look back of spec 23 §4 (`cortex security audit-cli-reads`, wrapped by
//! `scripts/audit_cli_reads.mjs`): how much the person's own profiles read before the CLI gap was
//! closed (D-066), and how many `human` entries came in through the socket's quick capture.
//!
//! Strictly read-only: the database is opened with `SQLITE_OPEN_READ_ONLY` and `query_only`, no
//! migration runs, no key is created. Only counts leave this function — no query text, no entry
//! text, no titles. Space names are labels the person chose, not content; they are counted by.

use cortex_core::keys::{existing_master_key, KeySource};
use cortex_core::paths::Home;
use rusqlite::Connection;
use serde_json::{json, Value};

/// Profiles that read as "the person" before spec 23 (07 §7: socket = `cli`, token = `app`).
const OWN: &str = "('cli','app','cortex-ui','ui','person')";

fn rows(conn: &Connection, sql: &str) -> rusqlite::Result<Vec<Value>> {
    let mut st = conn.prepare(sql)?;
    let n = st.column_count();
    let names: Vec<String> = (0..n)
        .map(|i| st.column_name(i).map(str::to_string).unwrap_or_default())
        .collect();
    let it = st.query_map([], |r| {
        let mut o = serde_json::Map::new();
        for (i, k) in names.iter().enumerate() {
            let v: rusqlite::types::Value = r.get(i)?;
            o.insert(
                k.clone(),
                match v {
                    rusqlite::types::Value::Integer(x) => json!(x),
                    rusqlite::types::Value::Real(x) => json!(x),
                    rusqlite::types::Value::Text(t) => json!(t),
                    _ => Value::Null,
                },
            );
        }
        Ok(Value::Object(o))
    })?;
    it.collect()
}

/// The counts of one record (`home`), from a read-only connection.
pub fn counts(conn: &Connection) -> rusqlite::Result<Value> {
    let who = format!("(client IN {OWN} OR client LIKE 'cli:%')");
    let by_client = rows(
        conn,
        &format!("SELECT client, channel, count(*) AS reads FROM recall_log WHERE {who} GROUP BY client, channel ORDER BY reads DESC"),
    )?;
    let by_time = rows(
        conn,
        &format!(
            "SELECT CASE WHEN h < 6 THEN 'night 00-06' WHEN h < 12 THEN 'morning 06-12' WHEN h < 18 THEN 'afternoon 12-18' ELSE 'evening 18-24' END AS time_of_day, \
             count(*) AS reads FROM (SELECT CAST(strftime('%H', created_at / 1000, 'unixepoch', 'localtime') AS INTEGER) AS h FROM recall_log WHERE {who}) \
             GROUP BY time_of_day ORDER BY time_of_day"
        ),
    )?;
    let by_space = rows(
        conn,
        &format!(
            "SELECT COALESCE(sp.name, '(Unsorted)') AS space, COALESCE(sp.ai_access, '') AS ai_access, count(DISTINCT l.id) AS reads, count(*) AS items \
             FROM recall_log l JOIN recall_items i ON i.recall_id = l.id JOIN records r ON r.id = i.object_id \
             LEFT JOIN spaces sp ON sp.id = r.space_id WHERE (l.client IN {OWN} OR l.client LIKE 'cli:%') \
             GROUP BY space, ai_access ORDER BY reads DESC"
        ),
    )?;
    let first_last = rows(
        conn,
        &format!("SELECT count(*) AS reads, min(created_at) AS first_ms, max(created_at) AS last_ms FROM recall_log WHERE {who}"),
    )?;
    let egress = rows(
        conn,
        &format!(
            "SELECT route, outcome, count(*) AS n FROM egress_log WHERE client_id IS NULL OR client_id IN \
             (SELECT id FROM agent_clients WHERE slug IN {OWN}) GROUP BY route, outcome ORDER BY n DESC"
        ),
    )?;
    let human_quick = rows(
        conn,
        "SELECT count(*) AS human_quick_captures FROM records r JOIN sources s ON s.id = r.source_id \
         WHERE r.author = 'human' AND s.kind = 'quick_capture'",
    )?;
    let own_profiles = rows(
        conn,
        &format!("SELECT slug, approval, admin, outbound FROM agent_clients WHERE slug IN {OWN} OR slug = 'scripts'"),
    )?;
    Ok(json!({
        "reads_total": first_last.first().cloned().unwrap_or(Value::Null),
        "reads_by_client": by_client,
        "reads_by_time_of_day": by_time,
        "reads_by_space": by_space,
        "egress_by_route": egress,
        "human_entries_via_quick_capture": human_quick.first().cloned().unwrap_or(Value::Null),
        "own_profiles": own_profiles,
        "note": "counts only; quick captures of the window and of a terminal cannot be told apart in rows written before D-066",
    }))
}

/// `cortex security audit-cli-reads`: open `home` read-only and count.
pub fn run(home: &Home, source: &KeySource) -> Result<Value, String> {
    let mk = existing_master_key(home, source).map_err(|e| e.to_string())?;
    let key = cortex_core::keys::db_key(&mk, cortex_core::keys::DB_EPOCH);
    let conn = cortex_core::db::open_read_only(&home.db(), &key).map_err(|e| e.to_string())?;
    counts(&conn).map_err(|e| e.to_string())
}
