//! Full-text search over records (FTS5, 03 §0.4). Hidden and old versions are not indexed.

use crate::error::Result;
use rusqlite::{params_from_iter, Connection};

/// One hit.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Hit {
    /// `rec_…`
    pub id: String,
    /// Short reference `rec_<num>`.
    pub short: String,
    /// `records.num`, the canvas reference of this record (09 §1.3).
    pub num: i64,
    /// Excerpt; matches are wrapped in U+E000 … U+E001 (never in the text itself).
    pub excerpt: String,
    /// `human` | `machine` | `quoted`.
    pub author: String,
    /// Speaker.
    pub speaker: String,
    /// Kind.
    pub kind: Option<String>,
    /// `created_at`, ms.
    pub created_at: i64,
    /// Sealed, ms.
    pub sealed_at: i64,
    /// Claimed, ms.
    pub claimed_at: Option<i64>,
    /// Live and on time.
    pub verified: bool,
    /// Ledger seq.
    pub seq: Option<i64>,
    /// Conversation title.
    pub conversation: Option<String>,
    /// Project name.
    pub project: Option<String>,
    /// Source kind.
    pub source: String,
    /// The conversation's id (`conv_…`): "Carry over…" in the list's context menu (spec 25 §5).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
}

/// Filters.
#[derive(Debug, Clone, Default)]
pub struct Query {
    /// Text; empty = newest records.
    pub text: String,
    /// Max hits (≤ 500).
    pub limit: usize,
    /// Only this author.
    pub author: Option<String>,
    /// `created_at` from (ms).
    pub from: Option<i64>,
    /// `created_at` to (ms).
    pub to: Option<i64>,
    /// Rows to skip (endless loading).
    pub offset: usize,
}

/// Turn free text into a safe FTS5 query: every word quoted, last word as prefix.
#[must_use]
pub fn fts_query(text: &str) -> String {
    let words: Vec<String> = text
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .map(|w| format!("\"{}\"", w.replace('"', "")))
        .collect();
    let n = words.len();
    words
        .into_iter()
        .enumerate()
        .map(|(i, w)| {
            if i + 1 == n && n > 0 {
                format!("{w}*")
            } else {
                w
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

const SELECT: &str = "r.id, r.num, r.author, r.speaker, r.kind, r.created_at, r.sealed_at, r.claimed_at, r.verified, r.ledger_seq,
  c.title, p.name, s.kind, r.conversation_id";

/// A narrow column shows only the start of an excerpt, so the first hit must sit near its start:
/// cut the lead so that at most `LEAD` characters (from a word start) come before the first mark, and
/// begin with an ellipsis when something was cut. FTS5's `snippet` centres the hit in its window.
fn lead_to_hit(ex: &str) -> String {
    const LEAD: usize = 18;
    const OPEN: char = '\u{E000}';
    let Some(at) = ex.find(OPEN) else {
        return ex.to_string();
    };
    let before: Vec<(usize, char)> = ex[..at].char_indices().collect();
    if before.len() <= LEAD {
        return ex.to_string();
    }
    // the first word start inside the last LEAD characters, else exactly LEAD characters back
    let tail = &before[before.len() - LEAD..];
    let start = tail
        .windows(2)
        .find(|w| w[0].1.is_whitespace() && !w[1].1.is_whitespace())
        .map_or(tail[0].0, |w| w[1].0);
    format!("\u{2026}{}", &ex[start..])
}

fn hit(r: &rusqlite::Row<'_>, excerpt: String) -> rusqlite::Result<Hit> {
    Ok(Hit {
        id: r.get(0)?,
        short: format!("rec_{}", r.get::<_, i64>(1)?),
        num: r.get(1)?,
        excerpt,
        author: r.get(2)?,
        speaker: r.get(3)?,
        kind: r.get(4)?,
        created_at: r.get(5)?,
        sealed_at: r.get(6)?,
        claimed_at: r.get(7)?,
        verified: r.get::<_, i64>(8)? == 1,
        seq: r.get(9)?,
        conversation: r.get(10)?,
        project: r.get(11)?,
        source: r.get(12)?,
        conversation_id: r.get(13)?,
    })
}

/// Search (or list the newest when the text is empty).
pub fn search(conn: &Connection, q: &Query) -> Result<Vec<Hit>> {
    let limit = i64::try_from(q.limit.clamp(1, 500)).unwrap_or(50);
    let offset = i64::try_from(q.offset).unwrap_or(0);
    let mut filters = String::new();
    let mut args: Vec<rusqlite::types::Value> = Vec::new();
    if let Some(a) = &q.author {
        filters.push_str(" AND r.author = ?");
        args.push(a.clone().into());
    }
    if let Some(f) = q.from {
        filters.push_str(" AND r.created_at >= ?");
        args.push(f.into());
    }
    if let Some(t) = q.to {
        filters.push_str(" AND r.created_at < ?");
        args.push(t.into());
    }
    let fq = fts_query(&q.text);
    if fq.is_empty() {
        let sql = format!(
            "SELECT {SELECT}, substr(r.text, 1, 240) FROM records r LEFT JOIN conversations c ON c.id = r.conversation_id
               LEFT JOIN projects p ON p.id = r.project_id JOIN sources s ON s.id = r.source_id
              WHERE r.is_current = 1 AND r.hidden = 0 {filters} ORDER BY r.created_at DESC, r.num DESC LIMIT {limit} OFFSET {offset}"
        );
        let mut st = conn.prepare(&sql)?;
        let rows = st.query_map(params_from_iter(args.iter()), |r| {
            let ex: String = r.get(14)?;
            hit(r, ex)
        })?;
        return Ok(rows.collect::<std::result::Result<_, _>>()?);
    }
    let sql = format!(
        "SELECT {SELECT}, snippet(fts_records, 0, char(57344), char(57345), '\u{2026}', 24) FROM fts_records f
           JOIN records r ON r.num = f.rowid LEFT JOIN conversations c ON c.id = r.conversation_id
           LEFT JOIN projects p ON p.id = r.project_id JOIN sources s ON s.id = r.source_id
          WHERE fts_records MATCH ? AND r.is_current = 1 AND r.hidden = 0 {filters}
          ORDER BY bm25(fts_records) LIMIT {limit} OFFSET {offset}"
    );
    let mut all: Vec<rusqlite::types::Value> = vec![fq.into()];
    all.extend(args);
    let mut st = conn.prepare(&sql)?;
    let rows = st.query_map(params_from_iter(all.iter()), |r| {
        let ex: String = r.get(14)?;
        hit(r, lead_to_hit(&ex))
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Every matching record's `num` (the canvas reference), for the search highlight of the canvas
/// (09 §9.9): the list shows a page, the particles show all hits. At most `max`.
pub fn nums(conn: &Connection, text: &str, max: usize) -> Result<Vec<u32>> {
    let fq = fts_query(text);
    if fq.is_empty() {
        return Ok(Vec::new());
    }
    let limit = i64::try_from(max.clamp(1, 1_000_000)).unwrap_or(200_000);
    // The index alone answers this: it holds exactly the current, visible records (its content is
    // the view `records_fts_src`, kept by the triggers `records_fts_a*`) and its rowid is `num`.
    // Looking every hit up in `records` again cost up to 125 ms per keystroke on 100,000 entries;
    // without it the same hits come in the same order in at most 17 ms (20 §3.3, docs/RAM.md).
    let mut st = conn.prepare_cached(&format!(
        "SELECT rowid FROM fts_records WHERE fts_records MATCH ? LIMIT {limit}"
    ))?;
    let rows = st.query_map([fq], |r| r.get::<_, i64>(0))?;
    let mut out = Vec::new();
    for n in rows {
        if let Ok(v) = u32::try_from(n?) {
            out.push(v);
        }
    }
    Ok(out)
}

/// Counts for the status line. Records in a conversation marked "Not mine" are not the person's and
/// are left out, exactly as the canvas snapshot (`viz::snapshot`) leaves them out, so the counter and
/// every ANSWERS view count the same entries.
pub fn counts(conn: &Connection) -> Result<serde_json::Value> {
    let (records, conversations, sealed, head): (i64, i64, i64, Option<i64>) = conn.query_row(
        "SELECT (SELECT count(*) FROM records r LEFT JOIN conversations c ON c.id = r.conversation_id
                   WHERE r.is_current = 1 AND r.hidden = 0 AND COALESCE(c.not_mine, 0) = 0), (SELECT count(*) FROM conversations c WHERE c.not_mine = 0
                   AND EXISTS (SELECT 1 FROM records r WHERE r.conversation_id = c.id AND r.is_current = 1 AND r.hidden = 0)),
                (SELECT count(*) FROM blocks WHERE status <> 'open'), (SELECT max(seq) FROM ledger_entries)",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    Ok(
        serde_json::json!({"records": records, "conversations": conversations, "sealed_blocks": sealed, "head_seq": head}),
    )
}

#[cfg(test)]
mod tests {

    #[test]
    fn excerpt_starts_just_before_the_first_hit() {
        let o = '\u{E000}';
        let c = '\u{E001}';
        // short lead: unchanged
        let short = format!("fix the {o}merge{c} queue");
        assert_eq!(super::lead_to_hit(&short), short);
        // long lead: cut to a word start within 18 characters before the mark
        let long = format!(
            "We talked for a long while about ordering and then the {o}merge{c} queue came up"
        );
        let cut = super::lead_to_hit(&long);
        assert!(cut.starts_with('\u{2026}'));
        let lead: String = cut.chars().skip(1).take_while(|ch| *ch != o).collect();
        assert!(lead.chars().count() <= 18, "lead was {lead:?}");
        assert!(
            lead.starts_with("and then the ") || lead.starts_with("then the "),
            "lead was {lead:?}"
        );
        assert!(cut.ends_with("queue came up"));
        // no mark: unchanged
        assert_eq!(super::lead_to_hit("plain text"), "plain text");
    }
    #[test]
    fn query_escaping() {
        assert_eq!(super::fts_query("merge loop"), "\"merge\" \"loop\"*");
        assert_eq!(
            super::fts_query("a\" OR 1=1 --"),
            "\"a\" \"OR\" \"1\" \"1\"*"
        );
        assert_eq!(super::fts_query("  "), "");
    }
}
