//! Pieces every handler shares: records as citations (07 §2.7.3) and the full-text query inside a
//! client's rights.

use crate::access::{guard_text, Access};
use crate::ctx::{cut, time, Args, Ctx};
use crate::error::{ToolError, ToolResult};
use rusqlite::{params_from_iter, Connection};
use serde_json::{json, Value};

/// One record row.
#[derive(Debug, Clone)]
pub struct Rec {
    /// `rec_…`
    pub id: String,
    /// `records.num`.
    pub num: i64,
    /// Author.
    pub author: String,
    /// Speaker.
    pub speaker: String,
    /// Model, tool or person.
    pub speaker_name: Option<String>,
    /// Kind.
    pub kind: Option<String>,
    /// Text (or excerpt).
    pub text: String,
    /// `created_at`.
    pub created_at: i64,
    /// `sealed_at`.
    pub sealed_at: i64,
    /// `claimed_at`.
    pub claimed_at: Option<i64>,
    /// Ledger seq.
    pub seq: Option<i64>,
    /// Conversation.
    pub conversation: Option<String>,
    /// Space.
    pub space: Option<String>,
    /// Project.
    pub project: Option<String>,
    /// Sealed category.
    pub sealed_category: Option<String>,
    /// Reaction.
    pub reaction: Option<String>,
    /// Source kind.
    pub source: String,
    /// `verified` | `claimed` | `stamped`.
    pub seal: String,
    /// Score (rank).
    pub score: f64,
}

/// Columns for [`rec`]; alias `r` for records, `s` for sources.
pub const REC_COLS: &str = "r.id, r.num, r.author, r.speaker, r.speaker_name, r.kind, r.text, r.created_at, r.sealed_at,
  r.claimed_at, r.ledger_seq, r.conversation_id, r.space_id, r.project_id, r.sealed_category, r.reaction, s.kind,
  r.verified, (SELECT b.status FROM blocks b WHERE r.ledger_seq >= b.first_seq AND (b.last_seq IS NULL OR r.ledger_seq <= b.last_seq) ORDER BY b.first_seq DESC LIMIT 1)";

/// A record from a row selected with [`REC_COLS`].
pub fn rec(r: &rusqlite::Row<'_>) -> rusqlite::Result<Rec> {
    let verified: i64 = r.get(17)?;
    let block: Option<String> = r.get(18)?;
    Ok(Rec {
        id: r.get(0)?,
        num: r.get(1)?,
        author: r.get(2)?,
        speaker: r.get(3)?,
        speaker_name: r.get(4)?,
        kind: r.get(5)?,
        text: r.get(6)?,
        created_at: r.get(7)?,
        sealed_at: r.get(8)?,
        claimed_at: r.get(9)?,
        seq: r.get(10)?,
        conversation: r.get(11)?,
        space: r.get(12)?,
        project: r.get(13)?,
        sealed_category: r.get(14)?,
        reaction: r.get(15)?,
        source: r.get(16)?,
        seal: if block.as_deref() == Some("stamped") {
            "stamped".into()
        } else if verified == 1 {
            "verified".into()
        } else {
            "claimed".into()
        },
        score: 0.0,
    })
}

impl Rec {
    /// As a `Citation`, with the sealed-category check applied.
    #[must_use]
    pub fn citation(&self, access: &Access, excerpt_len: usize, withheld: &mut u64) -> Value {
        let text = guard_text(
            &cut(&self.text, excerpt_len),
            self.sealed_category.as_deref(),
            withheld,
        );
        json!({
            "ref": self.id, "conversation": self.conversation, "author": self.author,
            "reaction": self.reaction, "excerpt": text, "created_at": time(self.created_at),
            "seal": self.seal, "space": access.name(self.space.as_deref()), "score": self.score,
        })
    }
    /// One text line `[you 2026-03-04] … [src: rec_…]`.
    #[must_use]
    pub fn line(&self, excerpt_len: usize, withheld: &mut u64) -> String {
        let text = guard_text(
            &cut(&self.text, excerpt_len),
            self.sealed_category.as_deref(),
            withheld,
        );
        let who = crate::ctx::who(&self.author, self.speaker_name.as_deref());
        format!(
            "{} {}] {} [src: {}]",
            who.trim_end_matches(']'),
            crate::ctx::day(self.created_at),
            text.replace('\n', " "),
            self.id
        )
    }
}

/// Load one record by id (any visibility; callers check rights).
pub fn load(conn: &Connection, id: &str) -> ToolResult<Option<Rec>> {
    use rusqlite::OptionalExtension;
    Ok(conn
        .query_row(
            &format!("SELECT {REC_COLS} FROM records r JOIN sources s ON s.id = r.source_id WHERE r.id = ?1"),
            [id],
            rec,
        )
        .optional()?)
}

/// SQL and arguments for the `Filters` of 07 §2.7.2 on records `r` (joined with sources `s`).
pub fn filter_sql(
    cx: &Ctx<'_>,
    f: Option<&Value>,
    now: i64,
    path: &str,
) -> ToolResult<(String, Vec<rusqlite::types::Value>)> {
    let mut sql = String::new();
    let mut args: Vec<rusqlite::types::Value> = Vec::new();
    let Some(f) = f else {
        return Ok((sql, args));
    };
    let any = |col: &str,
               vals: Option<Vec<String>>,
               sql: &mut String,
               args: &mut Vec<rusqlite::types::Value>| {
        if let Some(v) = vals.filter(|v| !v.is_empty()) {
            let q = vec!["?"; v.len()].join(",");
            sql.push_str(&format!(" AND {col} IN ({q})"));
            args.extend(v.into_iter().map(rusqlite::types::Value::from));
        }
    };
    any("r.speaker", f.list("speaker"), &mut sql, &mut args);
    any("r.author", f.list("author"), &mut sql, &mut args);
    any("r.kind", f.list("kind"), &mut sql, &mut args);
    any("s.kind", f.list("source"), &mut sql, &mut args);
    if let Some(spaces) = cx.access.narrowed(f.list("space").as_deref()) {
        let unsorted = f.b("include_unsorted", true) && cx.access.unsorted_read;
        if spaces.is_empty() && !unsorted {
            sql.push_str(" AND 0");
        } else {
            let q = vec!["?"; spaces.len()].join(",");
            let inside = if spaces.is_empty() {
                "0".into()
            } else {
                format!("r.space_id IN ({q})")
            };
            sql.push_str(&format!(
                " AND ({inside}{})",
                if unsorted {
                    " OR r.space_id IS NULL"
                } else {
                    ""
                }
            ));
            args.extend(spaces.into_iter().map(rusqlite::types::Value::from));
        }
    } else if !f.b("include_unsorted", true) {
        sql.push_str(" AND r.space_id IS NOT NULL");
    }
    if let Some(ps) = f.list("project").filter(|p| !p.is_empty()) {
        let q = vec!["?"; ps.len()].join(",");
        sql.push_str(&format!(
            " AND r.project_id IN (SELECT id FROM projects WHERE id IN ({q}) OR name IN ({q}) COLLATE NOCASE OR slug IN ({q}))"
        ));
        for _ in 0..3 {
            args.extend(ps.iter().cloned().map(rusqlite::types::Value::from));
        }
    }
    if let Some(fs) = f.list("folder").filter(|p| !p.is_empty()) {
        let q = vec!["?"; fs.len()].join(",");
        sql.push_str(&format!(
            " AND r.id IN (SELECT object_id FROM folder_membership m JOIN folders fo ON fo.id = m.folder_id
                 WHERE m.object_type = 'record' AND (fo.id IN ({q}) OR fo.name IN ({q}) COLLATE NOCASE))"
        ));
        for _ in 0..2 {
            args.extend(fs.iter().cloned().map(rusqlite::types::Value::from));
        }
    }
    if let Some(p) = f.get("period") {
        let basis = if p.s("basis") == Some("sealed") {
            "r.sealed_at"
        } else {
            "r.created_at"
        };
        let (a, b, _) = crate::ctx::period(p.s("from"), p.s("to"), now, &format!("{path}/period"))?;
        if let Some(a) = a {
            sql.push_str(&format!(" AND {basis} >= ?"));
            args.push(a.into());
        }
        if let Some(b) = b {
            sql.push_str(&format!(" AND {basis} < ?"));
            args.push(b.into());
        }
    }
    match f.s("seal") {
        Some("verified") => sql.push_str(" AND r.verified = 1"),
        Some("stamped") => sql.push_str(
            " AND EXISTS (SELECT 1 FROM blocks b WHERE b.status = 'stamped' AND r.ledger_seq BETWEEN b.first_seq AND b.last_seq)",
        ),
        _ => {}
    }
    Ok((sql, args))
}

/// A full-text search over the records this client may read.
pub struct Found {
    /// Hits.
    pub hits: Vec<Rec>,
    /// Matching readable records.
    pub total: i64,
    /// Matching records in spaces this client may not read (count only).
    pub hidden: i64,
}

/// Search records: FTS when `query` has words, newest first otherwise.
#[allow(
    clippy::too_many_arguments,
    reason = "the search knobs of 07 §2.8.1 search"
)]
pub fn search(
    cx: &Ctx<'_>,
    conn: &Connection,
    query: &str,
    extra: &str,
    extra_args: &[rusqlite::types::Value],
    sort: &str,
    limit: i64,
    offset: i64,
) -> ToolResult<Found> {
    let fq = cortex_core::search::fts_query(query);
    let access = cx.access.records("r");
    let forbidden = cx.access.forbidden_records("r");
    let order = match sort {
        "newest" => "r.created_at DESC, r.num DESC",
        "oldest" => "r.created_at ASC, r.num ASC",
        _ if fq.is_empty() => "r.created_at DESC, r.num DESC",
        _ => "bm25(fts_records)",
    };
    let (from, mut base): (String, Vec<rusqlite::types::Value>) = if fq.is_empty() {
        (
            "FROM records r JOIN sources s ON s.id = r.source_id WHERE 1".into(),
            Vec::new(),
        )
    } else {
        (
            "FROM fts_records f JOIN records r ON r.num = f.rowid JOIN sources s ON s.id = r.source_id WHERE fts_records MATCH ?".into(),
            vec![fq.into()],
        )
    };
    base.extend(extra_args.iter().cloned());
    let total: i64 = conn.query_row(
        &format!("SELECT count(*) {from} AND {access}{extra}"),
        params_from_iter(base.iter()),
        |r| r.get(0),
    )?;
    let hidden: i64 = conn.query_row(
        &format!("SELECT count(*) {from} AND {forbidden}{extra}"),
        params_from_iter(base.iter()),
        |r| r.get(0),
    )?;
    let mut st = conn.prepare(&format!(
        "SELECT {REC_COLS} {from} AND {access}{extra} ORDER BY {order} LIMIT {limit} OFFSET {offset}"
    ))?;
    let rows = st.query_map(params_from_iter(base.iter()), rec)?;
    let mut hits: Vec<Rec> = rows.collect::<Result<_, _>>()?;
    let n = hits.len();
    for (i, h) in hits.iter_mut().enumerate() {
        #[allow(clippy::cast_precision_loss, reason = "rank score")]
        {
            h.score = 1.0 - (i as f64 / (n.max(1) as f64 + 1.0));
        }
    }
    Ok(Found {
        hits,
        total,
        hidden,
    })
}

/// Opaque cursor (offset), bound to the tool.
#[must_use]
pub fn cursor(tool: &str, offset: i64) -> String {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(format!("{tool}:{offset}"))
}

/// Read a cursor of this tool.
pub fn offset(tool: &str, c: Option<&str>) -> ToolResult<i64> {
    use base64::Engine;
    let Some(c) = c else {
        return Ok(0);
    };
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(c)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .ok_or_else(|| ToolError::invalid("/cursor", "unknown cursor"))?;
    raw.strip_prefix(&format!("{tool}:"))
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| ToolError::invalid("/cursor", "unknown cursor"))
}

/// `hidden` of an answer, or null.
#[must_use]
pub fn hidden(n: i64) -> Value {
    if n > 0 {
        json!({"count": n, "reason": "space_not_allowed"})
    } else {
        Value::Null
    }
}

/// Project id of a name, slug, id or path.
pub fn project(conn: &Connection, p: &str) -> ToolResult<Option<String>> {
    use rusqlite::OptionalExtension;
    Ok(conn
        .query_row(
            "SELECT id FROM projects WHERE id = ?1 OR slug = ?1 OR name = ?1 COLLATE NOCASE OR path = ?1
               OR (?1 LIKE path || '/%') ORDER BY length(path) DESC LIMIT 1",
            [p],
            |r| r.get(0),
        )
        .optional()?)
}

/// Words of a topic for LIKE matching (at most 6, at least 3 letters).
#[must_use]
pub fn words(t: &str) -> Vec<String> {
    t.split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3)
        .map(str::to_lowercase)
        .take(6)
        .collect()
}

/// `(col LIKE ? OR col LIKE ? …)` over the words, with arguments; `1` when there are none.
#[must_use]
pub fn like_any(cols: &[&str], ws: &[String]) -> (String, Vec<rusqlite::types::Value>) {
    if ws.is_empty() {
        return ("1".into(), Vec::new());
    }
    let mut parts = Vec::new();
    let mut args = Vec::new();
    for w in ws {
        for c in cols {
            parts.push(format!("lower({c}) LIKE ?"));
            args.push(rusqlite::types::Value::from(format!("%{w}%")));
        }
    }
    (format!("({})", parts.join(" OR ")), args)
}
