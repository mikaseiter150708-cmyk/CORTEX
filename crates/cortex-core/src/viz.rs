//! Columns for the particle canvas (spec/09 §1.3). The snapshot is a sequence of CXV1 blocks with up
//! to 65,536 rows each; every column is a little-endian array aligned to 8 bytes. No text is in the
//! snapshot: names of groups come in the JSON dictionary, excerpts per object through [`text`].

use crate::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::HashMap;

/// Magic of a column block.
pub const MAGIC: &[u8; 4] = b"CXV1";
/// Block format version.
pub const VERSION: u32 = 1;
/// Rows per block (progressive first paint).
pub const BLOCK_ROWS: usize = 65_536;

/// Layer of a record (09 §1.3).
pub const LAYER_RECORD: u8 = 0;
/// Layer of a conversation point in the proto-crown (09 §5.1.6).
pub const LAYER_CONVERSATION: u8 = 10;

/// "No group" in a 16-bit index column.
pub const NONE16: u16 = 0xFFFF;

/// Column ids, in the order they follow the header. The column mask has bit `id` set.
pub const COLUMNS: &[(&str, usize)] = &[
    ("oid", 4),
    ("ref", 8),
    ("layer", 1),
    ("t", 4),
    ("hour", 1),
    ("weekday", 1),
    ("space", 2),
    ("project", 2),
    ("folder", 2),
    ("conversation", 4),
    ("source", 1),
    ("speaker", 1),
    ("kind", 1),
    ("author", 1),
    ("reaction", 1),
    ("seal", 1),
    ("tokens", 2),
    ("hub", 2),
    ("strength", 2),
    ("lens", 12),
    ("cluster", 2),
];

/// Speaker codes of the `speaker` column.
pub const SPEAKERS: &[&str] = &["user", "assistant", "machine", "other"];
/// Author codes of the `author` column.
pub const AUTHORS: &[&str] = &["human", "machine", "quoted"];
/// Reaction codes of the `reaction` column.
pub const REACTIONS: &[&str] = &["none", "kept", "rejected", "revised", "followed"];
/// Kind codes of the `kind` column (0 = none).
pub const KINDS: &[&str] = &[
    "none",
    "question",
    "answer",
    "code",
    "error",
    "decision",
    "idea",
    "fact",
    "plan",
    "correction",
    "praise",
    "file",
    "log",
];

/// One object row before encoding.
#[derive(Clone, Debug, Default)]
pub struct Row {
    /// database reference (records.num or conversations.rowid)
    pub reference: u64,
    /// layer code
    pub layer: u8,
    /// days since the corpus start
    pub t_days: f32,
    /// local hour
    pub hour: u8,
    /// local weekday 1–7
    pub weekday: u8,
    /// space index
    pub space: u16,
    /// project index
    pub project: u16,
    /// folder index
    pub folder: u16,
    /// conversation index
    pub conversation: u32,
    /// source index
    pub source: u8,
    /// speaker code
    pub speaker: u8,
    /// kind code
    pub kind: u8,
    /// author code
    pub author: u8,
    /// reaction code
    pub reaction: u8,
    /// 0 open, 1 sealed, 2 stamped-pending, 3 stamped-confirmed, 4 broken; bit 7 = verified (live)
    pub seal: u8,
    /// token count, capped
    pub tokens: u16,
}

fn idx(list: &[&str], v: Option<&str>) -> u8 {
    v.and_then(|v| list.iter().position(|x| *x == v))
        .and_then(|i| u8::try_from(i).ok())
        .unwrap_or(0)
}

/// A text column read in place (no string is allocated); `None` for NULL.
fn col<'a>(r: &'a rusqlite::Row<'_>, i: usize) -> Result<Option<&'a str>> {
    let v = r.get_ref(i)?;
    v.as_str_or_null().map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(i, v.data_type(), Box::new(e)).into()
    })
}

struct Dict {
    keys: Vec<String>,
    map: HashMap<String, u16>,
}

impl Dict {
    fn new() -> Self {
        Self {
            keys: Vec::new(),
            map: HashMap::new(),
        }
    }
    /// The index of a key; a string is only allocated the first time a key is seen.
    fn get(&mut self, key: Option<&str>) -> u16 {
        let Some(k) = key else { return NONE16 };
        if let Some(i) = self.map.get(k) {
            return *i;
        }
        let i = u16::try_from(self.keys.len())
            .unwrap_or(NONE16 - 1)
            .min(NONE16 - 1);
        self.keys.push(k.to_string());
        self.map.insert(k.to_string(), i);
        i
    }
}

/// Encodes rows into blocks as they arrive: at most one block of rows is held (20 §3.2), never
/// the whole record as a list.
struct Blocks {
    bytes: Vec<u8>,
    rows: Vec<Row>,
    offset: usize,
}

impl Blocks {
    /// `expected` rows are reserved up front, so the buffer does not grow by doubling.
    fn new(expected: usize) -> Self {
        let per_row: usize = COLUMNS.iter().map(|c| c.1).sum();
        let per_block = 32 + COLUMNS.len() * 8;
        Self {
            bytes: Vec::with_capacity(expected * per_row + (expected / BLOCK_ROWS + 1) * per_block),
            rows: Vec::with_capacity(expected.min(BLOCK_ROWS)),
            offset: 0,
        }
    }
    fn len(&self) -> usize {
        self.offset + self.rows.len()
    }
    fn push(&mut self, row: Row) {
        self.rows.push(row);
        if self.rows.len() == BLOCK_ROWS {
            self.flush();
        }
    }
    fn flush(&mut self) {
        if !self.rows.is_empty() {
            encode_block(&mut self.bytes, &self.rows, self.offset);
            self.offset += self.rows.len();
            self.rows.clear();
        }
    }
    fn finish(mut self) -> Vec<u8> {
        self.flush();
        self.bytes
    }
}

/// Everything the canvas needs to start: encoded blocks and the JSON dictionary.
pub struct Snapshot {
    /// encoded blocks
    pub bytes: Vec<u8>,
    /// JSON dictionary
    pub meta: Value,
}

/// Build the snapshot of all visible objects: current, not hidden records (no "Not mine"
/// conversations) ordered by time, then one proto-crown point per conversation (09 §5.1.6).
#[allow(
    clippy::too_many_lines,
    reason = "one pass that reads, maps and encodes"
)]
pub fn snapshot(c: &Connection) -> Result<Snapshot> {
    // block status per ledger range, for the seal column
    let pending: std::collections::HashSet<String> = {
        let mut st =
            c.prepare("SELECT DISTINCT day FROM block_timestamps WHERE status = 'pending'")?;
        let rows = st.query_map([], |r| r.get::<_, String>(0))?;
        rows.filter_map(std::result::Result::ok).collect()
    };
    // (first_seq, status code) per block in ledger order
    let mut blocks: Vec<(i64, u8)> = Vec::new();
    {
        let mut st = c.prepare("SELECT first_seq, status, day FROM blocks ORDER BY first_seq")?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (first, status, day) = row?;
            let code = match status.as_str() {
                "stamped" => 3,
                "sealed" if pending.contains(&day) => 2,
                "sealed" => 1,
                _ => 0,
            };
            blocks.push((first, code));
        }
    }
    let block_state = |seq: Option<i64>| -> u8 {
        let Some(seq) = seq else { return 0 };
        let i = blocks.partition_point(|b| b.0 <= seq);
        if i == 0 {
            return 0;
        }
        blocks[i - 1].1
    };

    let t0: i64 = c
        .query_row(
            "SELECT MIN(created_at) FROM records WHERE is_current = 1 AND hidden = 0",
            [],
            |r| r.get::<_, Option<i64>>(0),
        )?
        .unwrap_or(0);
    let days = |ms: i64| -> f32 {
        #[allow(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            reason = "f32 days over years: ≈10 s resolution (09 §1.3)"
        )]
        let d = ((ms - t0) as f64 / 86_400_000.0) as f32;
        d
    };

    let mut sources = Dict::new();
    let mut source_kind: Vec<String> = Vec::new();
    let mut spaces = Dict::new();
    let mut projects = Dict::new();
    let mut convs: HashMap<String, u32> = HashMap::new();
    let mut conv_list: Vec<String> = Vec::new();
    // an upper bound of the rows that follow, to size the buffer once; read from the ends of the
    // two trees (counting the visible records would walk the whole table a second time)
    let expected: i64 = c.query_row(
        "SELECT coalesce((SELECT max(num) FROM records), 0)
              + coalesce((SELECT max(rowid) FROM conversations), 0)",
        [],
        |r| r.get(0),
    )?;
    let mut rows = Blocks::new(usize::try_from(expected).unwrap_or(0));
    // the folder each record is filed in (its primary folder; a merged folder's entries are in the
    // folder it went into), sorted by record number for a lookup per row (09 §5.8 Folders)
    let mut folders = Dict::new();
    let filed: Vec<(i64, u16)> = {
        let mut st = c.prepare(
            "SELECT r.num, m.folder_id FROM folder_membership m
               JOIN folders f ON f.id = m.folder_id AND f.merged_into IS NULL
               JOIN records r ON r.id = m.object_id
              WHERE m.object_type = 'record' AND m.is_primary = 1
              ORDER BY f.created_at, f.id, r.num",
        )?;
        let mut q = st.query([])?;
        let mut v = Vec::new();
        while let Some(r) = q.next()? {
            v.push((r.get::<_, i64>(0)?, folders.get(col(r, 1)?)));
        }
        v.sort_unstable_by_key(|x| x.0);
        v
    };
    let folder_of = |num: i64| -> u16 {
        filed
            .binary_search_by_key(&num, |x| x.0)
            .map_or(NONE16, |i| filed[i].1)
    };

    let mut st = c.prepare(
        "SELECT r.num, r.created_at, r.hour, r.weekday, r.space_id, r.project_id, r.conversation_id,
                r.source_id, s.kind, r.speaker, r.kind, r.author, r.reaction, r.verified, r.token_count,
                r.ledger_seq
           FROM records r JOIN sources s ON s.id = r.source_id
           LEFT JOIN conversations c ON c.id = r.conversation_id
          WHERE r.is_current = 1 AND r.hidden = 0 AND COALESCE(c.not_mine, 0) = 0
          ORDER BY r.created_at, r.num",
    )?;
    let mut q = st.query([])?;
    // text columns are read in place: no string is allocated per row
    while let Some(r) = q.next()? {
        let sidx = sources.get(col(r, 7)?);
        if usize::from(sidx) == source_kind.len() {
            source_kind.push(r.get(8)?);
        }
        let conv_idx = match col(r, 6)? {
            Some(id) => {
                if let Some(i) = convs.get(id) {
                    *i
                } else {
                    let n = u32::try_from(conv_list.len()).unwrap_or(u32::MAX);
                    conv_list.push(id.to_string());
                    convs.insert(id.to_string(), n);
                    n
                }
            }
            None => u32::MAX,
        };
        let verified: i64 = r.get(13)?;
        let tokens: i64 = r.get(14)?;
        rows.push(Row {
            reference: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
            layer: LAYER_RECORD,
            t_days: days(r.get(1)?),
            hour: u8::try_from(r.get::<_, i64>(2)?).unwrap_or(0),
            weekday: u8::try_from(r.get::<_, i64>(3)?).unwrap_or(0),
            space: spaces.get(col(r, 4)?),
            project: projects.get(col(r, 5)?),
            folder: folder_of(r.get(0)?),
            conversation: conv_idx,
            source: u8::try_from(sidx).unwrap_or(u8::MAX),
            speaker: idx(SPEAKERS, col(r, 9)?),
            kind: idx(KINDS, col(r, 10)?),
            author: idx(AUTHORS, col(r, 11)?),
            reaction: idx(REACTIONS, col(r, 12)?),
            seal: block_state(r.get(15)?) | if verified == 1 { 0x80 } else { 0 },
            tokens: u16::try_from(tokens.clamp(0, 65_535)).unwrap_or(u16::MAX),
        });
    }
    drop(q);
    drop(st);
    let records = rows.len();

    // proto-crown: one point per conversation that has records here (09 §5.1.6)
    let mut conv_meta: Vec<Value> = Vec::with_capacity(conv_list.len());
    {
        let mut st = c.prepare(
            "SELECT c.rowid, c.started_at, c.source_id, c.project_id, c.space_id, c.message_count, c.title
               FROM conversations c WHERE c.id = ?1",
        )?;
        for (i, id) in conv_list.iter().enumerate() {
            let row = st
                .query_row(params![id], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, i64>(5)?,
                    ))
                })
                .optional()?;
            let Some((rowid, started, source_id, project, space, count)) = row else {
                continue;
            };
            let sidx = sources.get(Some(&source_id));
            if usize::from(sidx) == source_kind.len() {
                let kind: String = c.query_row(
                    "SELECT kind FROM sources WHERE id = ?1",
                    params![source_id],
                    |r| r.get(0),
                )?;
                source_kind.push(kind);
            }
            conv_meta.push(json!(count));
            rows.push(Row {
                reference: u64::try_from(rowid).unwrap_or(0),
                layer: LAYER_CONVERSATION,
                t_days: days(started),
                space: spaces.get(space.as_deref()),
                project: projects.get(project.as_deref()),
                folder: NONE16,
                conversation: u32::try_from(i).unwrap_or(u32::MAX),
                source: u8::try_from(sidx).unwrap_or(u8::MAX),
                tokens: u16::try_from(count.clamp(0, 65_535)).unwrap_or(u16::MAX),
                ..Row::default()
            });
        }
    }

    let count = rows.len();
    let bytes = rows.finish();

    // dictionaries: names of groups (labels), never record text
    let mut source_out = Vec::new();
    for (i, id) in sources.keys.iter().enumerate() {
        let label: String = c
            .query_row(
                "SELECT label FROM sources WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .unwrap_or_default();
        source_out.push(json!({"id": id, "kind": source_kind.get(i), "label": label}));
    }
    let mut space_out = Vec::new();
    for id in &spaces.keys {
        let (name, color): (String, String) = c
            .query_row(
                "SELECT name, color FROM spaces WHERE id = ?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap_or_default();
        space_out.push(json!({"id": id, "name": name, "color": color}));
    }
    let mut folder_out = Vec::new();
    for id in &folders.keys {
        let name: String = c
            .query_row("SELECT name FROM folders WHERE id = ?1", params![id], |r| {
                r.get(0)
            })
            .unwrap_or_default();
        folder_out.push(json!({"id": id, "name": name}));
    }
    let mut project_out = Vec::new();
    for id in &projects.keys {
        let name: String = c
            .query_row(
                "SELECT name FROM projects WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .unwrap_or_default();
        project_out.push(json!({"id": id, "name": name}));
    }
    let meta = json!({
        "version": VERSION,
        "t0": t0,
        "count": count,
        "records": records,
        "conversations": conv_list.len(),
        "block_rows": BLOCK_ROWS,
        "columns": COLUMNS.iter().map(|(n, w)| json!({"name": n, "bytes": w})).collect::<Vec<_>>(),
        "sources": source_out,
        "spaces": space_out,
        "projects": project_out,
        "folders": folder_out,
        "speakers": SPEAKERS,
        "authors": AUTHORS,
        "kinds": KINDS,
        "reactions": REACTIONS,
        "conversation_sizes": conv_meta,
    });
    Ok(Snapshot { bytes, meta })
}

fn pad8(out: &mut Vec<u8>) {
    while !out.len().is_multiple_of(8) {
        out.push(0);
    }
}

/// Header (32 bytes): magic, version, rows, offset, column mask, 12 bytes reserved; then columns.
pub fn encode_block(out: &mut Vec<u8>, rows: &[Row], offset: usize) {
    let n = u32::try_from(rows.len()).unwrap_or(u32::MAX);
    let mask: u32 = (1u32 << COLUMNS.len()) - 1;
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&n.to_le_bytes());
    out.extend_from_slice(&u32::try_from(offset).unwrap_or(u32::MAX).to_le_bytes());
    out.extend_from_slice(&mask.to_le_bytes());
    out.extend_from_slice(&[0u8; 12]);
    let half_zero = 0u16;
    for (ci, _) in COLUMNS.iter().enumerate() {
        for (i, r) in rows.iter().enumerate() {
            match ci {
                0 => out.extend_from_slice(
                    &u32::try_from(offset + i).unwrap_or(u32::MAX).to_le_bytes(),
                ),
                1 => out.extend_from_slice(&r.reference.to_le_bytes()),
                2 => out.push(r.layer),
                3 => out.extend_from_slice(&r.t_days.to_le_bytes()),
                4 => out.push(r.hour),
                5 => out.push(r.weekday),
                6 => out.extend_from_slice(&r.space.to_le_bytes()),
                7 => out.extend_from_slice(&r.project.to_le_bytes()),
                8 => out.extend_from_slice(&r.folder.to_le_bytes()),
                9 => out.extend_from_slice(&r.conversation.to_le_bytes()),
                10 => out.push(r.source),
                11 => out.push(r.speaker),
                12 => out.push(r.kind),
                13 => out.push(r.author),
                14 => out.push(r.reaction),
                15 => out.push(r.seal),
                16 => out.extend_from_slice(&r.tokens.to_le_bytes()),
                17 | 18 => out.extend_from_slice(&half_zero.to_le_bytes()),
                19 => {
                    for _ in 0..3 {
                        out.extend_from_slice(&f32::NAN.to_le_bytes());
                    }
                }
                _ => out.extend_from_slice(&NONE16.to_le_bytes()),
            }
        }
        pad8(out);
    }
}

/// Excerpts for tooltips and labels (09 §1.3 `viz_text`): at most 200 objects per call.
pub fn text(c: &Connection, refs: &[(u8, u64)]) -> Result<Value> {
    let mut out = Vec::new();
    let mut rec = c.prepare(
        "SELECT r.id, substr(r.text, 1, 240), r.created_at, r.verified, s.kind, r.author
           FROM records r JOIN sources s ON s.id = r.source_id WHERE r.num = ?1 AND r.hidden = 0",
    )?;
    let mut conv = c.prepare(
        "SELECT id, COALESCE(title, ''), started_at, message_count FROM conversations
          WHERE rowid = ?1 AND not_mine = 0
            AND EXISTS (SELECT 1 FROM records r WHERE r.conversation_id = conversations.id AND r.hidden = 0)",
    )?;
    for (layer, reference) in refs.iter().take(200) {
        let Ok(r) = i64::try_from(*reference) else {
            continue;
        };
        if *layer == LAYER_CONVERSATION {
            let v = conv
                .query_row(params![r], |x| {
                    Ok(json!({"layer": layer, "ref": reference, "id": x.get::<_, String>(0)?,
                        "text": x.get::<_, String>(1)?, "at": x.get::<_, i64>(2)?, "count": x.get::<_, i64>(3)?}))
                })
                .optional()?;
            if let Some(v) = v {
                out.push(v);
            }
        } else {
            let v = rec
                .query_row(params![r], |x| {
                    Ok(
                        json!({"layer": layer, "ref": reference, "id": x.get::<_, String>(0)?,
                        "text": x.get::<_, String>(1)?, "at": x.get::<_, i64>(2)?,
                        "verified": x.get::<_, i64>(3)? == 1, "source": x.get::<_, String>(4)?,
                        "author": x.get::<_, String>(5)?}),
                    )
                })
                .optional()?;
            if let Some(v) = v {
                out.push(v);
            }
        }
    }
    Ok(json!({ "items": out }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_layout_is_aligned_and_sized() {
        let rows = vec![
            Row {
                reference: 7,
                t_days: 1.5,
                ..Row::default()
            };
            3
        ];
        let mut out = Vec::new();
        encode_block(&mut out, &rows, 10);
        assert_eq!(&out[..4], MAGIC);
        assert_eq!(u32::from_le_bytes([out[8], out[9], out[10], out[11]]), 3);
        assert_eq!(u32::from_le_bytes([out[12], out[13], out[14], out[15]]), 10);
        let mut expect = 32;
        for (_, w) in COLUMNS {
            expect += (w * 3).div_ceil(8) * 8;
        }
        assert_eq!(out.len(), expect);
        // oid column starts right after the header and counts from the offset
        assert_eq!(u32::from_le_bytes([out[32], out[33], out[34], out[35]]), 10);
    }
}
