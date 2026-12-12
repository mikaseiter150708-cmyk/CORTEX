//! Taking over a v1 record (spec/06 §3.5, D-014). The v1 folder is never opened in place: the bridge
//! works on a copy, verifies it with the frozen v1 rules (ported unchanged from the prototype's
//! `ledger::verify`), keeps the v1 ledger as `ledger-v1.db` (re-encrypted with a key derived from the
//! v2 master key), binds the v2 genesis to the v1 head (`v1_bridge`) and takes the v1 records over
//! as a derived layer without new ledger entries (`meta.sealed_on = "cortex-v1"`).

use crate::clock::Clock;
use crate::ids::new_id;
use crate::{db, keys, paths, Error, Record, Result};
use cortex_verify::{merkle, tsa, v1};
use rusqlite::{params, Connection, OpenFlags};
use serde::Serialize;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Kinds a v2 record accepts (03 `records.kind`); other v1 kinds become NULL.
const KINDS: &[&str] = &[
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

/// Files of a v1 record folder.
const V1_FILES: &[&str] = &["cortex.db", "cortex.db-wal", "cortex.db-shm", "db.key"];

/// v1 block row: id, first seq, last seq, root, salt, fingerprint.
type BlockRow = (i64, i64, i64, Vec<u8>, Vec<u8>, Vec<u8>);
/// v1 conversation row: id, source, external id, title, started, ended, model, record count.
type ConvRow = (
    i64,
    i64,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    i64,
);

/// Result of verifying a v1 ledger with the v1 rules.
#[derive(Debug, Serialize)]
pub struct V1Report {
    /// Every entry, block and stamp checked out.
    pub ok: bool,
    /// Ledger entries.
    pub entries: u64,
    /// Entries whose words were forgotten with a tombstone.
    pub forgotten: u64,
    /// Entries with a problem.
    pub bad: u64,
    /// Sealed blocks.
    pub blocks: u64,
    /// RFC 3161 tokens checked.
    pub stamps_checked: u64,
    /// RFC 3161 tokens that verified.
    pub stamps_ok: u64,
    /// Head sequence number.
    pub head_seq: u64,
    /// Head entry hash (hex).
    pub head_hash: String,
    /// Records in the v1 database.
    pub records: u64,
    /// Up to 50 problems, in ledger order.
    pub problems: Vec<String>,
    /// Duration in milliseconds.
    pub millis: u128,
}

fn key_hex(dir: &Path) -> Result<String> {
    let k = std::fs::read_to_string(dir.join("db.key"))?;
    let k = k.trim().to_string();
    if k.len() != 64 || !k.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(Error::Invalid("v1 db.key is not 64 hex characters".into()));
    }
    Ok(k)
}

/// Copy a v1 folder's files into `dst` (never touching the source).
pub fn copy_v1(src: &Path, dst: &Path) -> Result<()> {
    std::fs::create_dir_all(dst)?;
    for f in V1_FILES {
        let p = src.join(f);
        if p.exists() {
            let to = dst.join(f);
            std::fs::copy(&p, &to)?;
            // the source may be a read-only backup; the working copy belongs to us (owner only)
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&to, std::fs::Permissions::from_mode(0o600))?;
            }
        }
    }
    Ok(())
}

/// Open a v1 database copy: `SQLCipher` with the raw key of `db.key`, as the prototype did.
pub fn open_v1(dir: &Path, read_only: bool) -> Result<Connection> {
    let key = key_hex(dir)?;
    let flags = if read_only {
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX
    } else {
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
    };
    let c = Connection::open_with_flags(dir.join("cortex.db"), flags)?;
    c.execute_batch(&format!("PRAGMA key = \"x'{key}'\";"))?;
    c.query_row("SELECT count(*) FROM sqlite_master", [], |r| {
        r.get::<_, i64>(0)
    })
    .map_err(|_| Error::Invalid("cannot unlock the v1 record (wrong key?)".into()))?;
    Ok(c)
}

fn h32(v: &[u8]) -> [u8; 32] {
    v.try_into().unwrap_or([0; 32])
}

/// Verify a v1 ledger with the v1 rules: every content hash, the chain, every block root and
/// fingerprint, every confirmed RFC 3161 token (against the v1 fingerprint itself).
#[allow(
    clippy::too_many_lines,
    reason = "frozen port of the prototype's verify, kept in one piece"
)]
pub fn verify_v1(conn: &Connection) -> Result<V1Report> {
    let t0 = std::time::Instant::now();
    let mut problems = Vec::new();
    let mut note = |p: String| {
        if problems.len() < 50 {
            problems.push(p);
        }
    };
    let mut tomb = HashSet::new();
    {
        let mut s = conn.prepare(
            "SELECT refers_to_seq FROM ledger_entries WHERE op = 'tombstone' AND refers_to_seq IS NOT NULL",
        )?;
        for r in s.query_map([], |r| r.get::<_, i64>(0))? {
            tomb.insert(u64::try_from(r?).unwrap_or(0));
        }
    }
    let mut prev = [0u8; 32];
    let mut expect = 1u64;
    let mut hashes: Vec<[u8; 32]> = Vec::new();
    let (mut total, mut bad, mut forgotten) = (0u64, 0u64, 0u64);
    let mut st = conn.prepare(
        "SELECT l.seq, l.entry_id, l.record_id, l.op, l.refers_to_seq, l.author, l.reaction, l.content_hash, l.salt,
                l.sealed_at, l.prev_hash, l.entry_hash, s.kind, c.external_id, r.speaker, r.author, r.created_at, r.text, r.id
           FROM ledger_entries l
           LEFT JOIN records r ON r.id = l.record_id
           LEFT JOIN sources s ON s.id = r.source_id
           LEFT JOIN conversations c ON c.id = r.conversation_id
          ORDER BY l.seq",
    )?;
    let mut rows = st.query([])?;
    while let Some(r) = rows.next()? {
        total += 1;
        let seq = u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0);
        let mut wrong = false;
        if seq != expect {
            note(format!("#{seq}: sequence gap, expected #{expect}"));
            wrong = true;
        }
        expect = seq + 1;
        let prev_stored: Vec<u8> = r.get(10)?;
        if prev_stored != prev {
            note(format!("#{seq}: chain broken (previous hash differs)"));
            wrong = true;
        }
        let ch = h32(&r.get::<_, Vec<u8>>(7)?);
        let fields = v1::EntryFields {
            seq,
            entry_id: r.get(1)?,
            sealed_at: r.get(9)?,
            op: r.get(3)?,
            author: r.get(5)?,
            reaction: r.get(6)?,
            refers_to_seq: r
                .get::<_, Option<i64>>(4)?
                .and_then(|x| u64::try_from(x).ok()),
        };
        let eh_stored: Vec<u8> = r.get(11)?;
        if eh_stored != v1::entry_hash(&h32(&prev_stored), &fields, &ch) {
            note(format!(
                "#{seq}: entry was altered (hash does not recompute)"
            ));
            wrong = true;
        }
        if r.get::<_, Option<i64>>(2)?.is_some() {
            if let Some(rid) = r.get::<_, Option<i64>>(18)? {
                let content = json!({
                    "v": 1,
                    "source": r.get::<_, String>(12)?,
                    "thread": r.get::<_, Option<String>>(13)?,
                    "speaker": r.get::<_, String>(14)?,
                    "author": r.get::<_, String>(15)?,
                    "claimed_at": r.get::<_, String>(16)?,
                    "text": r.get::<_, String>(17)?,
                });
                let salt = r.get::<_, Option<Vec<u8>>>(8)?.map_or([0; 32], |s| h32(&s));
                if v1::content_hash(&salt, &content) != ch {
                    note(format!(
                        "#{seq}: words of record {rid} were changed after sealing"
                    ));
                    wrong = true;
                }
            } else if tomb.contains(&seq) {
                forgotten += 1;
            } else {
                note(format!("#{seq}: words removed without a tombstone"));
                wrong = true;
            }
        }
        if wrong {
            bad += 1;
        }
        prev = h32(&eh_stored);
        hashes.push(prev);
    }
    drop(rows);
    drop(st);

    let anchors = tsa::pinned_anchors();
    let mut bs = conn.prepare("SELECT id, first_seq, last_seq, merkle_root, block_salt, fingerprint FROM blocks ORDER BY id")?;
    let blocks: Vec<BlockRow> = bs
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })?
        .collect::<std::result::Result<_, _>>()?;
    let (mut checked, mut stamps_ok) = (0u64, 0u64);
    for (id, first, last, root, bsalt, fp) in &blocks {
        let (Ok(f), Ok(l)) = (usize::try_from(*first), usize::try_from(*last)) else {
            continue;
        };
        if f == 0 || l > hashes.len() || f > l {
            note(format!(
                "block {id}: range #{first}–#{last} does not exist in the ledger"
            ));
            bad += 1;
            continue;
        }
        let leaves: Vec<&[u8]> = hashes[f - 1..l].iter().map(<[u8; 32]>::as_slice).collect();
        if merkle::mth(&leaves).as_slice() != root.as_slice() {
            note(format!(
                "block {id}: Merkle root does not match its entries"
            ));
            bad += 1;
        }
        if v1::fingerprint(&h32(bsalt), &h32(root)).as_slice() != fp.as_slice() {
            note(format!("block {id}: fingerprint does not match"));
            bad += 1;
        }
        let mut s2 = conn.prepare(
            "SELECT token FROM block_stamps WHERE block_id = ?1 AND status = 'confirmed' AND service = 'rfc3161'",
        )?;
        let toks: Vec<Vec<u8>> = s2
            .query_map([id], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        for t in toks {
            checked += 1;
            match tsa::verify_token(&t, &h32(fp), None, &anchors) {
                Ok(_) => stamps_ok += 1,
                Err(e) => {
                    note(format!("block {id}: time stamp invalid: {e}"));
                    bad += 1;
                }
            }
        }
    }
    let records: i64 = conn.query_row("SELECT count(*) FROM records", [], |r| r.get(0))?;
    Ok(V1Report {
        ok: bad == 0,
        entries: total,
        forgotten,
        bad,
        blocks: u64::try_from(blocks.len()).unwrap_or(0),
        stamps_checked: checked,
        stamps_ok,
        head_seq: hashes.len() as u64,
        head_hash: hex::encode(prev),
        records: u64::try_from(records).unwrap_or(0),
        problems,
        millis: t0.elapsed().as_millis(),
    })
}

/// What the bridge did.
#[derive(Debug, Serialize)]
pub struct BridgeReport {
    /// v1 verification.
    pub v1: V1Report,
    /// Path of the re-encrypted v1 ledger copy.
    pub ledger_v1: String,
    /// v1 records taken over.
    pub records: u64,
    /// Conversations taken over.
    pub conversations: u64,
    /// v1 records skipped, all reasons.
    pub skipped: u64,
    /// … because their conversation is marked "Not mine" in v1.
    pub skipped_not_mine: u64,
    /// … because the same words are already in (same v1 dedupe hash, a constraint hit).
    pub skipped_duplicate: u64,
    /// … because their source row is missing.
    pub skipped_no_source: u64,
    /// The first constraint messages, to tell UNIQUE from CHECK failures.
    pub skip_examples: Vec<String>,
    /// Taken-over records that count as captured live under the v1 rule (15 minutes).
    pub verified: u64,
    /// Duration in milliseconds.
    pub millis: u128,
}

/// `K_v1 = HKDF-SHA256(MK, info = "cortex/v1/1")` for the re-encrypted v1 ledger copy.
fn v1_key(mk: &[u8; 32]) -> [u8; 32] {
    let hk = hkdf::Hkdf::<sha2::Sha256>::new(None, mk);
    let mut out = [0u8; 32];
    let _ = hk.expand(b"cortex/v1/1", &mut out);
    out
}

fn ms_of(rfc3339: &str) -> Option<i64> {
    rfc3339
        .parse::<jiff::Timestamp>()
        .ok()
        .map(jiff::Timestamp::as_millisecond)
}

/// Bridge a v1 folder into a new v2 record at `home`. The v1 folder is only read (copied first).
#[allow(
    clippy::too_many_lines,
    reason = "one ordered procedure: copy, verify, keep, bind, take over"
)]
pub fn bridge(
    v1_dir: &Path,
    home: Option<&Path>,
    source: &keys::KeySource,
    clock: &dyn Clock,
) -> Result<BridgeReport> {
    let t0 = std::time::Instant::now();
    let target = paths::Home::resolve(home)?;
    if target.db().exists() {
        return Err(Error::Invalid(
            "the target record already exists; the bridge needs a new folder".into(),
        ));
    }
    target.prepare()?;
    // 1. work on a copy of the v1 files inside the new record folder, never on the original
    let work: PathBuf = target.root().join("v1-import-tmp");
    copy_v1(v1_dir, &work)?;
    let v1c = open_v1(&work, false)?;
    v1c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
    let report = verify_v1(&v1c)?;
    // 2. keep the v1 ledger unchanged, re-encrypted under a key derived from the v2 master key
    let mk = keys::master_key(&target, source)?;
    let ledger_path = target.root().join("ledger-v1.db");
    let keep_key = hex::encode(v1_key(&mk));
    v1c.execute(
        &format!("ATTACH DATABASE ?1 AS keep KEY \"x'{keep_key}'\""),
        params![ledger_path.to_string_lossy()],
    )?;
    v1c.query_row("SELECT sqlcipher_export('keep')", [], |_| Ok(()))?;
    v1c.execute_batch("DETACH DATABASE keep;")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&ledger_path, std::fs::Permissions::from_mode(0o600))?;
    }

    // 3. open the v2 record with a genesis bound to the v1 head
    let bridge_lines = vec![
        ("v1_head_hash", report.head_hash.clone()),
        ("v1_head_seq", report.head_seq.to_string()),
        (
            "v1_verify",
            if report.ok {
                "ok".to_string()
            } else {
                "broken".to_string()
            },
        ),
    ];
    let rec = Record::open_bridged(Some(target.root()), source, clock, Some(&bridge_lines))?;

    // 4. take the v1 records over as a derived layer, without new ledger entries
    let mut writer = rec.db.writer();
    let tx = writer.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let kinds: HashSet<String> = {
        let mut s = tx.prepare("SELECT kind FROM source_kinds")?;
        let v = s
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<std::result::Result<_, _>>()?;
        v
    };
    let now = clock.now_ms();
    let mut source_map: HashMap<i64, (String, String)> = HashMap::new();
    {
        let mut s = v1c.prepare("SELECT id, kind, label FROM sources")?;
        let rows: Vec<(i64, String, String)> = s
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<std::result::Result<_, _>>()?;
        for (id, kind, label) in rows {
            let v2kind = if kinds.contains(&kind) {
                kind.clone()
            } else if kinds.contains("quick_capture") {
                "quick_capture".to_string()
            } else {
                "file_txt".to_string()
            };
            let sid = crate::record::ensure_source(
                &tx,
                &v2kind,
                &format!("{label} (CORTEX v1)"),
                Some(&format!("cortex-v1:{id}")),
                now,
            )?;
            source_map.insert(id, (sid, kind));
        }
    }
    let mut conv_map: HashMap<i64, String> = HashMap::new();
    {
        let mut s = v1c.prepare(
            "SELECT c.id, c.source_id, c.external_id, c.title, c.started_at, c.ended_at, c.model,
                    (SELECT count(*) FROM records r WHERE r.conversation_id = c.id)
               FROM conversations c WHERE c.not_mine = 0",
        )?;
        let rows: Vec<ConvRow> = s
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                ))
            })?
            .collect::<std::result::Result<_, _>>()?;
        for (id, src, ext, title, started, ended, model, count) in rows {
            let Some((sid, _)) = source_map.get(&src) else {
                continue;
            };
            let st = started.as_deref().and_then(ms_of).unwrap_or(now);
            let en = ended.as_deref().and_then(ms_of).unwrap_or(st).max(st);
            let cid = new_id("conv");
            tx.execute(
                "INSERT INTO conversations(id, source_id, external_id, conv_key, title, started_at, started_tz_min, ended_at,
                   model, message_count, meta)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?8, ?9, ?10)",
                params![cid, sid, ext, format!("cortex-v1:{id}"), title, st, en, model, count,
                    json!({"sealed_on": "cortex-v1", "v1_id": id}).to_string()],
            )?;
            conv_map.insert(id, cid);
        }
    }
    let (mut taken, mut not_mine, mut dup, mut no_src, mut live) = (0u64, 0u64, 0u64, 0u64, 0u64);
    let mut examples: Vec<String> = Vec::new();
    {
        let mut s = v1c.prepare(
            "SELECT r.id, r.conversation_id, r.source_id, r.external_id, r.speaker, r.author, r.reaction, r.kind, r.text,
                    r.created_at, r.token_count, r.hash, r.redacted, r.ledger_seq, l.sealed_at
               FROM records r LEFT JOIN ledger_entries l ON l.seq = r.ledger_seq ORDER BY r.id",
        )?;
        let mut q = s.query([])?;
        let mut pos: HashMap<i64, i64> = HashMap::new();
        while let Some(r) = q.next()? {
            let id: i64 = r.get(0)?;
            let conv: Option<i64> = r.get(1)?;
            let Some((sid, v1kind)) = source_map.get(&r.get::<_, i64>(2)?) else {
                no_src += 1;
                continue;
            };
            let conv_id = conv.and_then(|c| conv_map.get(&c).cloned());
            if conv.is_some() && conv_id.is_none() {
                not_mine += 1; // conversation marked "Not mine" in v1
                continue;
            }
            let text: String = r.get(8)?;
            let claimed = ms_of(&r.get::<_, String>(9)?);
            let sealed = r
                .get::<_, Option<String>>(14)?
                .as_deref()
                .and_then(ms_of)
                .or(claimed)
                .unwrap_or(now);
            let claimed = claimed.unwrap_or(sealed);
            // v1 rule: a claimed time within 15 minutes of sealing counts as live (verified)
            let verified = (sealed - claimed).abs() <= 15 * 60 * 1000;
            let author = match r.get::<_, String>(5)?.as_str() {
                "human" => "human",
                "quoted" => "quoted",
                _ => "machine",
            };
            let kind: Option<String> = r
                .get::<_, Option<String>>(7)?
                .filter(|k| KINDS.contains(&k.as_str()));
            // live (verified): no claimed date, the record was created when it was sealed (03 §3.1)
            let created = if verified { sealed } else { claimed };
            let (tz, day, hour, weekday) = crate::record::local_facts(created);
            let position = conv.map_or(0, |c| {
                let p = pos.entry(c).or_insert(0);
                *p += 1;
                *p - 1
            });
            let hash =
                crate::record::record_hash(v1kind, &format!("v1:{}", r.get::<_, String>(11)?));
            let chars = i64::try_from(text.chars().count()).unwrap_or(i64::MAX);
            let rid = new_id("rec");
            let speaker: String = r.get(4)?;
            let res = tx.execute(
                "INSERT INTO records(id, conversation_id, source_id, external_id, position, speaker, author, kind, text,
                   claimed_at, sealed_at, created_at, created_tz_min, tz_source, local_day, hour, weekday, verified,
                   token_count, char_count, hash, text_fp, redacted, reaction, reaction_by, ledger_seq, meta)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,'device',?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,NULL,?25)",
                params![
                    rid, conv_id, sid, r.get::<_, Option<String>>(3)?, position, speaker, author, kind,
                    text, if verified { None } else { Some(claimed) }, sealed, created, tz, day, hour, weekday,
                    i64::from(verified), r.get::<_, i64>(10)?, chars, hash.as_slice(),
                    crate::record::text_fp(&text).as_slice(), r.get::<_, i64>(12)?,
                    r.get::<_, Option<String>>(6)?, r.get::<_, Option<String>>(6)?.map(|_| "source"),
                    json!({"sealed_on": "cortex-v1", "v1_id": id, "v1_seq": r.get::<_, Option<i64>>(13)?}).to_string(),
                ],
            );
            match res {
                Ok(_) => {
                    if speaker == "user" {
                        crate::echo::store_spans(&tx, &rid, &text)?;
                    }
                    taken += 1;
                    if verified {
                        live += 1;
                    }
                }
                Err(rusqlite::Error::SqliteFailure(e, msg))
                    if e.code == rusqlite::ErrorCode::ConstraintViolation =>
                {
                    dup += 1;
                    if examples.len() < 5 {
                        examples.push(format!("v1 record {id}: {}", msg.unwrap_or_default()));
                    }
                }
                Err(e) => return Err(e.into()),
            }
        }
    }
    db::set_setting(
        &tx,
        "v1_bridge",
        &json!({"head_seq": report.head_seq, "head_hash": report.head_hash, "verify": report.ok, "records": taken, "at": now}),
        now,
    )?;
    tx.commit()?;
    drop(writer);
    drop(v1c);
    let _ = std::fs::remove_dir_all(&work);
    let conversations = conv_map.len() as u64;
    Ok(BridgeReport {
        v1: report,
        ledger_v1: ledger_path.to_string_lossy().into_owned(),
        records: taken,
        conversations,
        skipped: not_mine + dup + no_src,
        skipped_not_mine: not_mine,
        skipped_duplicate: dup,
        skipped_no_source: no_src,
        verified: live,
        skip_examples: examples,
        millis: t0.elapsed().as_millis(),
    })
}

/// Verify a v1 folder without changing it: copy to a temporary folder, verify the copy, remove it.
pub fn verify_folder(v1_dir: &Path, scratch: &Path) -> Result<V1Report> {
    copy_v1(v1_dir, scratch)?;
    let r = (|| {
        let c = open_v1(scratch, false)?;
        c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
        verify_v1(&c)
    })();
    let _ = std::fs::remove_dir_all(scratch);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v1_key_is_separate_from_the_db_key() {
        let mk = [7u8; 32];
        assert_ne!(v1_key(&mk), keys::db_key(&mk, 1));
    }

    #[test]
    fn missing_folder_has_no_key() {
        assert!(key_hex(Path::new("/nonexistent-cortex-v1")).is_err());
    }

    #[test]
    fn rfc3339_to_ms() {
        assert_eq!(ms_of("2026-12-02T10:00:00Z"), Some(1_796_205_600_000));
    }
}
