//! Things 3 (02 §1.6: "Things-Export via Datenbank-Kopie (nur lesen)"): a copy of its
//! `main.sqlite`, opened read-only. Projects (`TMTask.type = 1`) are conversations with their
//! tasks; tasks without a project gather in their area or in `Inbox`. A task is a record of the
//! person (`kind = plan`): title and notes, `claimed_at` = `creationDate`; done/cancelled and tags
//! go to `meta`; trashed tasks are left out. The live database under `~/Library/Group Containers`
//! is never opened by CORTEX itself: the person picks a copy.

use super::text::{self, FileOptions};
use super::tools_common as tc;
use super::{NormConversation, Parsed, Sniff};
use crate::error::Result;
use rusqlite::OpenFlags;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::Path;

/// `sources.kind`.
pub const KIND: &str = "things";
/// Dedupe family of the kind.
pub const FAMILY: &str = "tasks";
/// Goes to `records.meta.pv`.
pub const PARSER_VERSION: u32 = 1;

fn open(path: &Path) -> Option<rusqlite::Connection> {
    let c = rusqlite::Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    let n: i64 = c
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name IN ('TMTask','TMArea')",
            [],
            |r| r.get(0),
        )
        .ok()?;
    (n == 2).then_some(c)
}

/// Recognise a copy of the database: SQLite with Things' tables.
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    if !s.head.starts_with(b"SQLite format 3\0") {
        return None;
    }
    open(&s.path).map(|_| 0.97)
}

/// Parse with the defaults.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    parse_with(path, &FileOptions::default())
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "seconds since 1970 as ms fit"
)]
fn ms(secs: Option<f64>) -> Option<i64> {
    secs.filter(|s| s.is_finite() && *s > 0.0)
        .map(|s| (s * 1000.0).round() as i64)
}

/// Parse a copy of the database.
pub fn parse_with(path: &Path, _opts: &FileOptions<'_>) -> Result<Vec<Parsed>> {
    let c = open(path).ok_or_else(|| text::not_a("a copy of the Things database"))?;
    let titles: BTreeMap<String, (String, i64)> = {
        let mut st = c.prepare("SELECT uuid, coalesce(title,''), type FROM TMTask WHERE type = 1 AND coalesce(trashed,0) = 0")?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                (r.get::<_, String>(1)?, r.get::<_, i64>(2)?),
            ))
        })?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let areas: BTreeMap<String, String> = {
        let mut st = c.prepare("SELECT uuid, coalesce(title,'') FROM TMArea")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let mut st = c.prepare(
        "SELECT t.uuid, coalesce(t.title,''), coalesce(t.notes,''), coalesce(t.status,0), t.creationDate, t.stopDate,
                t.project, t.area,
                (SELECT group_concat(g.title, ',') FROM TMTaskTag x JOIN TMTag g ON g.uuid = x.tags WHERE x.tasks = t.uuid)
           FROM TMTask t WHERE t.type = 0 AND coalesce(t.trashed,0) = 0 ORDER BY t.creationDate, t.uuid",
    )?;
    let mut convs: BTreeMap<String, Parsed> = BTreeMap::new();
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, Option<f64>>(4)?,
            r.get::<_, Option<f64>>(5)?,
            r.get::<_, Option<String>>(6)?,
            r.get::<_, Option<String>>(7)?,
            r.get::<_, Option<String>>(8)?,
        ))
    })?;
    for row in rows {
        let (id, title, notes, status, created, stopped, project, area, tags) = row?;
        if title.trim().is_empty() && notes.trim().is_empty() {
            continue;
        }
        let (key, name) = match (&project, &area) {
            (Some(p), _) => (
                format!("project:{p}"),
                titles
                    .get(p)
                    .map_or_else(|| "Project".into(), |t| t.0.clone()),
            ),
            (None, Some(a)) => (
                format!("area:{a}"),
                areas.get(a).cloned().unwrap_or_else(|| "Area".into()),
            ),
            _ => ("inbox".to_string(), "Inbox".to_string()),
        };
        let p = convs.entry(key.clone()).or_insert_with(|| Parsed {
            conv: NormConversation {
                external_id: key,
                title: Some(name),
                meta: json!({"things": true}),
                ..NormConversation::default()
            },
            messages: Vec::new(),
        });
        let text = if notes.trim().is_empty() {
            title
        } else {
            format!("{title}\n\n{notes}")
        };
        let at = ms(created).map(|m| tc::at_ms(m, "creationDate"));
        let state = match status {
            3 => "done",
            2 => "cancelled",
            _ => "open",
        };
        let tags: Vec<&str> = tags
            .as_deref()
            .map(|t| t.split(',').collect())
            .unwrap_or_default();
        let mut m = tc::item(
            format!("task:{id}"),
            tc::MINE,
            text,
            at.as_ref(),
            json!({"task": true, "state": state, "stopped_at": ms(stopped), "tags": tags}),
        );
        m.kind_hint = Some("plan".into());
        p.messages.push(m);
    }
    Ok(tc::versioned(convs.into_values().collect(), PARSER_VERSION))
}
