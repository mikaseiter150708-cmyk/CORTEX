//! What the five Range views read (spec 19 §1–§2), computed in the service so every number the page
//! shows has one source.
//!
//! An entry counts **once, in its strongest field** (the highest weight; on a tie the lower field id):
//! the views place every entry's particle in one place, and the counts must add up to the entries
//! shown. The weights of the other fields are kept in `record_fields` and returned where a view needs
//! them. The entries are those the canvas shows (current, not hidden, not in a conversation marked
//! "Not mine").
//!
//! * [`summary`] — fields with their counts, the active ones (≥ 1 % of a period's fielded entries), the
//!   normalised Shannon entropy, the widest month.
//! * [`records_bin`] — the field column of the canvas, 8 bytes per fielded entry.
//! * [`field_time`] — the matrix fields × months (or weeks) and the bridge markers.
//! * [`bridges`] / [`bridge`] — bridges whose two pieces of evidence lie in two different fields, with
//!   the evidence verbatim.
//! * [`transfers`] — transfers with both ends and the gap in calendar months.
//! * [`lineage`] — the tree of an idea's predecessors across fields.
use super::ACTIVE_SHARE;
use crate::Result;
use rusqlite::{params, Connection, OptionalExtension as _};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

const DAY_MS: i64 = 86_400_000;

/// The entries the canvas shows (`r`: records, `c`: their conversation, left-joined).
const VISIBLE: &str = "r.is_current = 1 AND r.hidden = 0 AND COALESCE(c.not_mine, 0) = 0";

/// Calendar date (UTC) of a time in ms: year, month 1–12, day 1–31.
#[must_use]
pub fn ymd(ms: i64) -> (i64, u32, u32) {
    // days to civil (H. Hinnant)
    let z = ms.div_euclid(DAY_MS) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (
        y,
        u32::try_from(m).unwrap_or(1),
        u32::try_from(d).unwrap_or(1),
    )
}

/// Start of a calendar month (UTC) in ms.
#[must_use]
pub fn month_start(y: i64, m: u32) -> i64 {
    // civil to days (H. Hinnant)
    let (y, m) = (if m <= 2 { y - 1 } else { y }, i64::from(m));
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe - 719_468) * DAY_MS
}

/// Whole calendar months from `a` to `b` (UTC): 15 January → 15 May is 4, → 14 May is 3.
#[must_use]
pub fn months_between(a: i64, b: i64) -> i64 {
    let (y1, m1, d1) = ymd(a);
    let (y2, m2, d2) = ymd(b);
    (y2 * 12 + i64::from(m2)) - (y1 * 12 + i64::from(m1)) - i64::from(d2 < d1)
}

/// Shannon entropy of counts, normalised by the logarithm of the number of non-empty classes (0 … 1;
/// 0 for fewer than two).
#[must_use]
pub fn entropy(counts: &[u64]) -> f64 {
    let nz: Vec<f64> = counts
        .iter()
        .filter(|c| **c > 0)
        .map(|c| {
            #[allow(clippy::cast_precision_loss, reason = "entry counts")]
            let x = *c as f64;
            x
        })
        .collect();
    if nz.len() < 2 {
        return 0.0;
    }
    let total: f64 = nz.iter().sum();
    let h: f64 = nz
        .iter()
        .map(|c| {
            let p = c / total;
            -p * p.ln()
        })
        .sum();
    #[allow(clippy::cast_precision_loss, reason = "a few dozen fields")]
    let k = nz.len() as f64;
    h / k.ln()
}

/// One entry with its strongest field.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Primary {
    num: i64,
    at: i64,
    field: i64,
    weight: f64,
    second: Option<(i64, f64)>,
}

/// Every shown entry that has a field, in record order, with its strongest (and second) field.
fn primaries(conn: &Connection, from: Option<i64>, to: Option<i64>) -> Result<Vec<Primary>> {
    let mut st = conn.prepare(&format!(
        "SELECT r.num, r.created_at, f.field_id, f.weight FROM records r \
           JOIN record_fields f ON f.record_id = r.id \
           LEFT JOIN conversations c ON c.id = r.conversation_id \
          WHERE {VISIBLE} AND r.created_at >= ?1 AND r.created_at < ?2 \
          ORDER BY r.num, f.weight DESC, f.field_id"
    ))?;
    let mut rows = st.query(params![from.unwrap_or(i64::MIN), to.unwrap_or(i64::MAX)])?;
    let mut out: Vec<Primary> = Vec::new();
    while let Some(r) = rows.next()? {
        let num: i64 = r.get(0)?;
        let field: i64 = r.get(2)?;
        let weight: f64 = r.get(3)?;
        match out.last_mut() {
            Some(p) if p.num == num => {
                if p.second.is_none() {
                    p.second = Some((field, weight));
                }
            }
            _ => out.push(Primary {
                num,
                at: r.get(1)?,
                field,
                weight,
                second: None,
            }),
        }
    }
    Ok(out)
}

fn names(conn: &Connection) -> Result<BTreeMap<i64, String>> {
    let mut st = conn.prepare("SELECT id, name FROM fields")?;
    let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// A field with its entries in a period.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FieldCount {
    /// `fields.id`.
    pub id: i64,
    /// Name.
    pub name: String,
    /// Entries whose strongest field it is.
    pub count: u64,
    /// Its share of the fielded entries.
    pub share: f64,
    /// At least 1 % of the period's fielded entries (19 §1).
    pub active: bool,
}

/// The widest month: the most active fields.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Widest {
    /// `2026-03`.
    pub month: String,
    /// Start of the month (UTC ms).
    pub start: i64,
    /// Active fields in it.
    pub fields: usize,
}

/// `GET /api/range`: the numbers of the Range view and of the metric `RANGE`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Summary {
    /// Shown entries in the period.
    pub entries: u64,
    /// Of those, with a field.
    pub fielded: u64,
    /// Fields with entries, most entries first.
    pub fields: Vec<FieldCount>,
    /// Active fields (19 §1: "Range").
    pub range: usize,
    /// Normalised Shannon entropy of the distribution over the fields with entries.
    pub entropy: f64,
    /// Month with the most active fields.
    pub widest_month: Option<Widest>,
    /// Every field of the taxonomy (for names and colours), by id.
    pub taxonomy: Vec<(i64, String)>,
}

fn active_of(counts: &BTreeMap<i64, u64>) -> usize {
    let total: u64 = counts.values().sum();
    #[allow(clippy::cast_precision_loss, reason = "entry counts")]
    let min = total as f64 * ACTIVE_SHARE;
    counts
        .values()
        .filter(|c| {
            #[allow(clippy::cast_precision_loss, reason = "entry counts")]
            let x = **c as f64;
            **c > 0 && x >= min
        })
        .count()
}

/// The fields of the shown entries created in `[from, to)` (UTC ms; `None`: open).
pub fn summary(conn: &Connection, from: Option<i64>, to: Option<i64>) -> Result<Summary> {
    let entries: i64 = conn.query_row(
        &format!(
            "SELECT count(*) FROM records r LEFT JOIN conversations c ON c.id = r.conversation_id \
              WHERE {VISIBLE} AND r.created_at >= ?1 AND r.created_at < ?2"
        ),
        params![from.unwrap_or(i64::MIN), to.unwrap_or(i64::MAX)],
        |r| r.get(0),
    )?;
    let ps = primaries(conn, from, to)?;
    let mut counts: BTreeMap<i64, u64> = BTreeMap::new();
    let mut by_month: BTreeMap<(i64, u32), BTreeMap<i64, u64>> = BTreeMap::new();
    for p in &ps {
        *counts.entry(p.field).or_insert(0) += 1;
        let (y, m, _) = ymd(p.at);
        *by_month
            .entry((y, m))
            .or_default()
            .entry(p.field)
            .or_insert(0) += 1;
    }
    let total: u64 = counts.values().sum();
    let nm = names(conn)?;
    #[allow(clippy::cast_precision_loss, reason = "entry counts")]
    let min = total as f64 * ACTIVE_SHARE;
    let mut fields: Vec<FieldCount> = counts
        .iter()
        .map(|(f, c)| {
            #[allow(clippy::cast_precision_loss, reason = "entry counts")]
            let (x, t) = (*c as f64, total.max(1) as f64);
            FieldCount {
                id: *f,
                name: nm.get(f).cloned().unwrap_or_default(),
                count: *c,
                share: x / t,
                active: x >= min,
            }
        })
        .collect();
    fields.sort_by(|a, b| b.count.cmp(&a.count).then(a.id.cmp(&b.id)));
    let mut widest: Option<Widest> = None;
    for ((y, m), c) in &by_month {
        let k = active_of(c);
        if widest.as_ref().is_none_or(|w| k > w.fields) {
            widest = Some(Widest {
                month: format!("{y:04}-{m:02}"),
                start: month_start(*y, *m),
                fields: k,
            });
        }
    }
    Ok(Summary {
        entries: u64::try_from(entries).unwrap_or(0),
        fielded: total,
        range: fields.iter().filter(|f| f.active).count(),
        entropy: entropy(&counts.values().copied().collect::<Vec<_>>()),
        fields,
        widest_month: widest,
        taxonomy: nm.into_iter().collect(),
    })
}

/// Bytes per entry of [`records_bin`].
pub const BIN_STRIDE: usize = 8;

/// The field column of the canvas: for every shown entry with a field, in record order (`num`
/// ascending), 8 bytes: `num` (u32 LE), strongest field id, its weight · 255, second field id (0: none),
/// its weight · 255. Field ids above 255 are written as 255 ("other").
pub fn records_bin(conn: &Connection) -> Result<Vec<u8>> {
    let ps = primaries(conn, None, None)?;
    let mut out = Vec::with_capacity(ps.len() * BIN_STRIDE);
    let id8 = |f: i64| u8::try_from(f).unwrap_or(255);
    let w8 = |w: f64| {
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped to 0…255"
        )]
        let b = (w.clamp(0.0, 1.0) * 255.0).round() as u8;
        b
    };
    for p in ps {
        out.extend_from_slice(&u32::try_from(p.num).unwrap_or(u32::MAX).to_le_bytes());
        out.push(id8(p.field));
        out.push(w8(p.weight));
        let (f2, w2) = p.second.unwrap_or((0, 0.0));
        out.push(id8(f2));
        out.push(w8(w2));
    }
    Ok(out)
}

/// Bucket of the matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    /// Calendar months (UTC).
    Month,
    /// Weeks from Monday (UTC).
    Week,
}

fn bucket(unit: Unit, at: i64) -> i64 {
    match unit {
        Unit::Month => {
            let (y, m, _) = ymd(at);
            y * 12 + i64::from(m) - 1
        }
        // 1970-01-01 was a Thursday: day + 3 counts from a Monday
        Unit::Week => (at.div_euclid(DAY_MS) + 3).div_euclid(7),
    }
}

fn bucket_start(unit: Unit, b: i64) -> i64 {
    match unit {
        Unit::Month => month_start(
            b.div_euclid(12),
            u32::try_from(b.rem_euclid(12) + 1).unwrap_or(1),
        ),
        Unit::Week => (b * 7 - 3) * DAY_MS,
    }
}

fn bucket_label(unit: Unit, b: i64) -> String {
    let (y, m, d) = ymd(bucket_start(unit, b));
    match unit {
        Unit::Month => format!("{y:04}-{m:02}"),
        Unit::Week => format!("{y:04}-{m:02}-{d:02}"),
    }
}

/// A row of the matrix.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FieldRow {
    /// `fields.id`.
    pub field: i64,
    /// Name.
    pub name: String,
    /// Entries per bucket.
    pub counts: Vec<u64>,
    /// All of them.
    pub total: u64,
}

/// A bridge marker in the matrix: the bucket of its first date and the fields it joins.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Marker {
    /// `bridges.id`.
    pub id: String,
    /// Index of the bucket.
    pub bucket: usize,
    /// The two fields.
    pub fields: [i64; 2],
}

/// `GET /api/range/time`: the matrix fields × buckets.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FieldTime {
    /// Month or week.
    pub unit: Unit,
    /// Labels of the buckets (`2026-03`, or the Monday `2026-03-02`), oldest first, without gaps.
    pub buckets: Vec<String>,
    /// Start of every bucket (UTC ms).
    pub starts: Vec<i64>,
    /// One row per field with entries, most entries first.
    pub rows: Vec<FieldRow>,
    /// Bridges inside the span.
    pub markers: Vec<Marker>,
}

/// The matrix over all shown entries with a field.
pub fn field_time(conn: &Connection, unit: Unit) -> Result<FieldTime> {
    let ps = primaries(conn, None, None)?;
    let nm = names(conn)?;
    let (Some(lo), Some(hi)) = (
        ps.iter().map(|p| bucket(unit, p.at)).min(),
        ps.iter().map(|p| bucket(unit, p.at)).max(),
    ) else {
        return Ok(FieldTime {
            unit,
            buckets: vec![],
            starts: vec![],
            rows: vec![],
            markers: vec![],
        });
    };
    let width = usize::try_from(hi - lo + 1).unwrap_or(0);
    let mut rows: BTreeMap<i64, Vec<u64>> = BTreeMap::new();
    for p in &ps {
        let k = usize::try_from(bucket(unit, p.at) - lo).unwrap_or(0);
        rows.entry(p.field).or_insert_with(|| vec![0; width])[k] += 1;
    }
    let mut rows: Vec<FieldRow> = rows
        .into_iter()
        .map(|(f, counts)| FieldRow {
            field: f,
            name: nm.get(&f).cloned().unwrap_or_default(),
            total: counts.iter().sum(),
            counts,
        })
        .collect();
    rows.sort_by(|a, b| b.total.cmp(&a.total).then(a.field.cmp(&b.field)));
    let markers = bridges(conn, usize::MAX)?
        .into_iter()
        .filter_map(|b| {
            let k = bucket(unit, b.first_at);
            (lo..=hi).contains(&k).then(|| Marker {
                bucket: usize::try_from(k - lo).unwrap_or(0),
                fields: [b.fields[0], b.fields[1]],
                id: b.id,
            })
        })
        .collect();
    Ok(FieldTime {
        unit,
        buckets: (lo..=hi).map(|b| bucket_label(unit, b)).collect(),
        starts: (lo..=hi).map(|b| bucket_start(unit, b)).collect(),
        rows,
        markers,
    })
}

/// A piece of evidence: an entry, its strongest field and its text exactly as stored.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Evidence {
    /// `rec_…`
    pub record_id: String,
    /// `records.num` (the canvas reference).
    pub num: i64,
    /// Strongest field (`None`: none yet).
    pub field: Option<i64>,
    /// Its name.
    pub field_name: Option<String>,
    /// The text, verbatim.
    pub text: String,
    /// `created_at` (UTC ms).
    pub at: i64,
}

fn evidence_by(
    conn: &Connection,
    filter: &str,
    key: &dyn rusqlite::ToSql,
) -> Result<Option<Evidence>> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT r.id, r.num, r.text, r.created_at, \
                    (SELECT f.field_id FROM record_fields f WHERE f.record_id = r.id \
                      ORDER BY f.weight DESC, f.field_id LIMIT 1) AS field, \
                    (SELECT x.name FROM record_fields f JOIN fields x ON x.id = f.field_id \
                      WHERE f.record_id = r.id ORDER BY f.weight DESC, f.field_id LIMIT 1) \
                   FROM records r WHERE {filter}"
            ),
            [key],
            |r| {
                Ok(Evidence {
                    record_id: r.get(0)?,
                    num: r.get(1)?,
                    text: r.get(2)?,
                    at: r.get(3)?,
                    field: r.get(4)?,
                    field_name: r.get(5)?,
                })
            },
        )
        .optional()?)
}

fn evidence(conn: &Connection, record_id: &str) -> Result<Option<Evidence>> {
    evidence_by(conn, "r.id = ?1", &record_id)
}

/// A bridge between two fields (19 §1) with its evidence.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Bridge {
    /// `bridges.id`.
    pub id: String,
    /// `note`, `direction`, `conversation`.
    pub object_type: String,
    /// The connecting object.
    pub object_id: String,
    /// Its title (note, conversation) or statement (direction); the bridge's idea otherwise.
    pub label: String,
    /// The two fields of the evidence.
    pub fields: [i64; 2],
    /// Their names.
    pub field_names: [String; 2],
    /// Strength 0 … 1.
    pub strength: f64,
    /// First date (UTC ms).
    pub first_at: i64,
    /// The evidence from both fields, verbatim.
    pub evidence: [Evidence; 2],
}

const BRIDGE_COLS: &str = "b.id, b.a_type, b.a_id, b.c_type, b.c_id, b.object_type, b.object_id, \
    coalesce(b.strength, b.score, 0), b.first_at, b.idea, \
    CASE b.object_type \
      WHEN 'note' THEN (SELECT n.title FROM notes n WHERE n.id = b.object_id) \
      WHEN 'direction' THEN (SELECT d.statement FROM directions d WHERE d.id = b.object_id) \
      WHEN 'conversation' THEN (SELECT v.title FROM conversations v WHERE v.id = b.object_id) END";

type BridgeRow = (
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    f64,
    Option<i64>,
    Option<String>,
    Option<String>,
);

fn bridge_of(conn: &Connection, row: BridgeRow) -> Result<Option<Bridge>> {
    let (id, a_type, a_id, c_type, c_id, object_type, object_id, strength, first_at, idea, label) =
        row;
    if a_type != "record" || c_type != "record" {
        return Ok(None);
    }
    let (Some(a), Some(c)) = (evidence(conn, &a_id)?, evidence(conn, &c_id)?) else {
        return Ok(None);
    };
    // evidence from two fields, or it is no bridge between fields (19 test 3)
    let (Some(fa), Some(fc)) = (a.field, c.field) else {
        return Ok(None);
    };
    if fa == fc {
        return Ok(None);
    }
    Ok(Some(Bridge {
        label: label.or(idea).unwrap_or_else(|| "Bridge".to_string()),
        fields: [fa, fc],
        field_names: [
            a.field_name.clone().unwrap_or_default(),
            c.field_name.clone().unwrap_or_default(),
        ],
        strength,
        first_at: first_at.unwrap_or(a.at.min(c.at)),
        evidence: [a, c],
        id,
        object_type,
        object_id,
    }))
}

fn bridge_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<BridgeRow> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
        r.get(6)?,
        r.get(7)?,
        r.get(8)?,
        r.get(9)?,
        r.get(10)?,
    ))
}

/// The bridges between fields, strongest first, at most `limit`.
pub fn bridges(conn: &Connection, limit: usize) -> Result<Vec<Bridge>> {
    let mut st = conn.prepare(&format!(
        "SELECT {BRIDGE_COLS} FROM bridges b WHERE b.object_id IS NOT NULL AND b.object_type IS NOT NULL \
          ORDER BY coalesce(b.strength, b.score, 0) DESC, b.id"
    ))?;
    let rows: Vec<BridgeRow> = st
        .query_map([], bridge_row)?
        .collect::<std::result::Result<_, _>>()?;
    let mut out = Vec::new();
    for row in rows {
        if out.len() >= limit {
            break;
        }
        if let Some(b) = bridge_of(conn, row)? {
            out.push(b);
        }
    }
    Ok(out)
}

/// One bridge (`None`: unknown, or its evidence is not from two fields).
pub fn bridge(conn: &Connection, id: &str) -> Result<Option<Bridge>> {
    let row = conn
        .query_row(
            &format!("SELECT {BRIDGE_COLS} FROM bridges b WHERE b.id = ?1 AND b.object_id IS NOT NULL AND b.object_type IS NOT NULL"),
            [id],
            bridge_row,
        )
        .optional()?;
    match row {
        Some(r) => bridge_of(conn, r),
        None => Ok(None),
    }
}

/// An idea carried from one field to another (19 §1).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Transfer {
    /// `trf_…`
    pub id: String,
    /// Field it came from.
    pub from_field: i64,
    /// … its name.
    pub from_name: String,
    /// Field it went to.
    pub to_field: i64,
    /// … its name.
    pub to_name: String,
    /// The earlier entry.
    pub from: Evidence,
    /// The later entry.
    pub to: Evidence,
    /// Embedding similarity.
    pub similarity: f64,
    /// Days between them (as stored).
    pub gap_days: i64,
    /// Whole calendar months between them.
    pub months: i64,
}

/// Every transfer whose two entries exist, oldest first.
pub fn transfers(conn: &Connection) -> Result<Vec<Transfer>> {
    let rows: Vec<(String, i64, i64, i64, i64, f64, i64)> = {
        let mut st = conn.prepare(
            "SELECT id, from_field, to_field, from_seq, to_seq, similarity, gap_days FROM transfers ORDER BY from_seq, id",
        )?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        })?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let nm = names(conn)?;
    let mut out = Vec::new();
    for (id, ff, tf, fs, ts, similarity, gap_days) in rows {
        let (Some(from), Some(to)) = (
            evidence_by(conn, "r.ledger_seq = ?1", &fs)?,
            evidence_by(conn, "r.ledger_seq = ?1", &ts)?,
        ) else {
            continue;
        };
        out.push(Transfer {
            months: months_between(from.at, to.at),
            id,
            from_field: ff,
            from_name: nm.get(&ff).cloned().unwrap_or_default(),
            to_field: tf,
            to_name: nm.get(&tf).cloned().unwrap_or_default(),
            from,
            to,
            similarity,
            gap_days,
        });
    }
    Ok(out)
}

/// A box of the lineage tree.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Node {
    /// `record:rec_…`, `note:note_…`, `direction:dir_…`, `conversation:cnv_…`.
    pub key: String,
    /// `record`, `note`, `direction`, `conversation`.
    pub kind: String,
    /// Short label.
    pub label: String,
    /// Full text (entry verbatim, note body, direction statement).
    pub text: String,
    /// Field (strongest field of an entry; the first field of a bridge object).
    pub field: Option<i64>,
    /// Date (UTC ms).
    pub at: i64,
    /// `records.num` of an entry (the canvas reference).
    pub num: Option<i64>,
    /// Steps back from the chosen idea (0 = the idea).
    pub depth: u32,
    /// Keys of its predecessors.
    pub parents: Vec<String>,
}

/// `GET /api/range/lineage`: an idea and its predecessors.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Lineage {
    /// Key of the chosen idea.
    pub root: String,
    /// The boxes, breadth first from the idea.
    pub nodes: Vec<Node>,
    /// Deepest step back.
    pub depth: u32,
    /// Different fields in the tree.
    pub fields: usize,
}

/// Most boxes of one tree.
pub const MAX_NODES: usize = 64;
/// Deepest step back.
pub const MAX_DEPTH: u32 = 8;

fn clip(s: &str, n: usize) -> String {
    let line = s
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim();
    if line.chars().count() <= n {
        line.to_string()
    } else {
        // cut between words, never inside one (critic p5 item 9: "…about the SQLit")
        let head: String = line.chars().take(n).collect();
        let cut = head
            .rfind(char::is_whitespace)
            .filter(|&i| i >= head.len() / 2)
            .map_or(head.as_str(), |i| &head[..i]);
        format!(
            "{}…",
            cut.trim_end_matches(|c: char| c.is_whitespace() || ",;:-–".contains(c))
        )
    }
}

fn node_of(conn: &Connection, key: &str) -> Result<Option<Node>> {
    let Some((kind, id)) = key.split_once(':') else {
        return Ok(None);
    };
    let mk = |label: String, text: String, field: Option<i64>, at: i64, num: Option<i64>| Node {
        key: key.to_string(),
        kind: kind.to_string(),
        label,
        text,
        field,
        at,
        num,
        depth: 0,
        parents: vec![],
    };
    Ok(match kind {
        "record" => evidence(conn, id)?.map(|e| mk(clip(&e.text, 90), e.text.clone(), e.field, e.at, Some(e.num))),
        "note" => conn
            .query_row("SELECT title, body_md, created_at FROM notes WHERE id = ?1", [id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))
            })
            .optional()?
            .map(|(t, b, at)| mk(clip(&t, 90), b, object_field(conn, kind, id).ok().flatten(), at, None)),
        "direction" => conn
            .query_row("SELECT statement, created_at FROM directions WHERE id = ?1", [id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })
            .optional()?
            .map(|(s, at)| mk(clip(&s, 90), s, object_field(conn, kind, id).ok().flatten(), at, None)),
        "conversation" => conn
            .query_row(
                "SELECT coalesce(title, 'Conversation'), started_at FROM conversations WHERE id = ?1",
                [id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?)),
            )
            .optional()?
            .map(|(t, at)| mk(clip(&t, 90), t, object_field(conn, kind, id).ok().flatten(), at.unwrap_or(0), None)),
        _ => None,
    })
}

/// The first field a bridge gives an object.
fn object_field(conn: &Connection, kind: &str, id: &str) -> Result<Option<i64>> {
    let j: Option<String> = conn
        .query_row(
            "SELECT fields_json FROM bridges WHERE object_type = ?1 AND object_id = ?2 AND fields_json IS NOT NULL \
              ORDER BY created_at LIMIT 1",
            [kind, id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(j) = j else { return Ok(None) };
    // the Range demo stores field ids; phase-6 detection (`range_detect`) stores field names,
    // which the MCP tool `bridges` searches — both are read here
    if let Ok(ids) = serde_json::from_str::<Vec<i64>>(&j) {
        return Ok(ids.first().copied());
    }
    let Some(name) = serde_json::from_str::<Vec<String>>(&j)
        .ok()
        .and_then(|v| v.into_iter().next())
    else {
        return Ok(None);
    };
    Ok(conn
        .query_row("SELECT id FROM fields WHERE name = ?1", [name], |r| {
            r.get(0)
        })
        .optional()?)
}

/// The predecessors of a box: the earlier entry of a transfer into an entry; the evidence of a bridge
/// object; the first entry of a direction.
fn parents_of(conn: &Connection, key: &str) -> Result<Vec<String>> {
    let Some((kind, id)) = key.split_once(':') else {
        return Ok(vec![]);
    };
    let mut out: Vec<String> = Vec::new();
    if kind == "record" {
        let mut st = conn.prepare_cached(
            "SELECT p.id FROM records r JOIN transfers t ON t.to_seq = r.ledger_seq \
               JOIN records p ON p.ledger_seq = t.from_seq WHERE r.id = ?1 ORDER BY t.from_seq",
        )?;
        for p in st.query_map([id], |r| r.get::<_, String>(0))? {
            out.push(format!("record:{}", p?));
        }
    } else {
        let mut st = conn.prepare_cached(
            "SELECT a_type, a_id, c_type, c_id FROM bridges WHERE object_type = ?1 AND object_id = ?2 ORDER BY created_at, id",
        )?;
        let rows = st.query_map([kind, id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        for row in rows {
            let (at, a, ct, c) = row?;
            if at == "record" {
                out.push(format!("record:{a}"));
            }
            if ct == "record" {
                out.push(format!("record:{c}"));
            }
        }
        if kind == "direction" {
            let first: Option<String> = conn
                .query_row(
                    "SELECT first_record_id FROM directions WHERE id = ?1",
                    [id],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            if let Some(f) = first {
                out.push(format!("record:{f}"));
            }
        }
    }
    let mut seen = BTreeSet::new();
    out.retain(|k| seen.insert(k.clone()));
    Ok(out)
}

fn tree(conn: &Connection, root: &str) -> Result<Option<Lineage>> {
    let Some(mut first) = node_of(conn, root)? else {
        return Ok(None);
    };
    first.depth = 0;
    let mut nodes: Vec<Node> = vec![first];
    let mut index: HashMap<String, usize> = HashMap::from([(root.to_string(), 0)]);
    let mut queue: VecDeque<usize> = VecDeque::from([0]);
    while let Some(i) = queue.pop_front() {
        let (key, depth) = (nodes[i].key.clone(), nodes[i].depth);
        if depth >= MAX_DEPTH {
            continue;
        }
        for p in parents_of(conn, &key)? {
            if !index.contains_key(&p) {
                if nodes.len() >= MAX_NODES {
                    break;
                }
                let Some(mut n) = node_of(conn, &p)? else {
                    continue;
                };
                n.depth = depth + 1;
                index.insert(p.clone(), nodes.len());
                queue.push_back(nodes.len());
                nodes.push(n);
            }
            if !nodes[i].parents.contains(&p) {
                nodes[i].parents.push(p);
            }
        }
    }
    let depth = nodes.iter().map(|n| n.depth).max().unwrap_or(0);
    let fields = nodes
        .iter()
        .filter_map(|n| n.field)
        .collect::<BTreeSet<_>>()
        .len();
    Ok(Some(Lineage {
        root: root.to_string(),
        nodes,
        depth,
        fields,
    }))
}

/// The lineage of an idea (`record:…`, `note:…`, `direction:…`, `conversation:…`); without one, the
/// idea with the deepest lineage among the newest bridge objects and transfer targets.
pub fn lineage(conn: &Connection, start: Option<&str>) -> Result<Option<Lineage>> {
    if let Some(s) = start {
        return tree(conn, s);
    }
    let mut cands: Vec<String> = Vec::new();
    {
        let mut st = conn.prepare(
            "SELECT object_type || ':' || object_id FROM bridges WHERE object_id IS NOT NULL AND object_type IS NOT NULL \
             GROUP BY object_type, object_id ORDER BY max(created_at) DESC LIMIT 40",
        )?;
        for k in st.query_map([], |r| r.get::<_, String>(0))? {
            cands.push(k?);
        }
        let mut st = conn.prepare(
            "SELECT 'record:' || r.id FROM transfers t JOIN records r ON r.ledger_seq = t.to_seq \
              GROUP BY r.id ORDER BY max(t.to_seq) DESC LIMIT 40",
        )?;
        for k in st.query_map([], |r| r.get::<_, String>(0))? {
            cands.push(k?);
        }
    }
    let mut best: Option<Lineage> = None;
    for c in cands {
        let Some(t) = tree(conn, &c)? else { continue };
        let better = best.as_ref().is_none_or(|b| {
            (t.depth, t.nodes.len(), t.nodes[0].at) > (b.depth, b.nodes.len(), b.nodes[0].at)
        });
        if better {
            best = Some(t);
        }
    }
    Ok(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_arithmetic() {
        let jan15 = month_start(2026, 1) + 14 * DAY_MS;
        let may15 = month_start(2026, 5) + 14 * DAY_MS;
        assert_eq!(ymd(jan15), (2026, 1, 15));
        assert_eq!(ymd(may15), (2026, 5, 15));
        assert_eq!(months_between(jan15, may15), 4);
        assert_eq!(months_between(jan15, may15 - DAY_MS), 3);
        assert_eq!(ymd(month_start(2024, 3) - 1), (2024, 2, 29));
        assert_eq!(
            bucket_label(Unit::Week, bucket(Unit::Week, may15)),
            "2026-05-11"
        );
        assert_eq!(
            bucket_label(Unit::Month, bucket(Unit::Month, may15)),
            "2026-05"
        );
    }

    #[test]
    fn entropy_is_normalised() {
        assert!((entropy(&[5, 5, 5, 5]) - 1.0).abs() < 1e-12);
        assert!(entropy(&[9]).abs() < 1e-12);
        assert!(entropy(&[]).abs() < 1e-12);
        let e = entropy(&[90, 10]);
        assert!(e > 0.0 && e < 1.0);
    }

    #[test]
    fn a_clipped_label_ends_between_words() {
        let t = "What we learned about the SQLite write lock and the queue";
        assert_eq!(clip(t, 30), "What we learned about the…");
        assert_eq!(clip("short", 30), "short");
    }
}
