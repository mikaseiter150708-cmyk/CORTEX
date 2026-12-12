//! Encrypted backup and restore (06 §6 "Backup", §3.4 R1, 07 §4.3 `cortex backup`, phase 7).
//!
//! A backup is one file `cortex-backup-<time>.cortexbackup`:
//!
//! ```text
//! header  = "CXB1" ‖ u8 version=1 ‖ u8 kdf=1 (Argon2id v1.3) ‖ u32be m_kib ‖ u32be t ‖ u32be p
//!           ‖ salt[16] ‖ nonce_prefix[19]                                   (53 bytes)
//! chunks  = XChaCha20-Poly1305 over 64 KiB pieces of the payload, STREAM construction:
//!           nonce = nonce_prefix ‖ u32be(counter) ‖ u8(last), AAD = header.
//!           The last chunk (possibly empty) carries last = 1: cutting the file is detected.
//! payload = entries `u16be(name_len) ‖ name ‖ u64be(size) ‖ bytes`, ended by `u16be(0)`:
//!           `cortex.db` (a `VACUUM INTO` copy, still encrypted with the record's database key),
//!           the folders `vault/` and `attachments/` if present, and last `manifest.json`
//!           (format, version, time, ledger head, schema, the database key, SHA-256 per file).
//! ```
//!
//! The key comes from a passphrase (or the recovery key's words) through Argon2id with the
//! parameters of the sign-in password (spec 21 §5: t = 3, p = 4, m = 64 MiB). The database never
//! exists as plain text on disk, neither in the backup nor while it is made (06 §6: "DB-Export über
//! Zwischen-Schlüssel, nie Klartext auf Platte").
//!
//! Spec 06 §0.4 names `age` (scrypt recipient) for this. The `age` and `scrypt` crates are not in
//! this build and no new crate could be fetched (no network); this format uses the primitives that
//! are already in the record (Argon2id, XChaCha20-Poly1305), no own cryptography. Decision D-070.
//!
//! Restore (06 §3.4 R1) writes into an empty record folder: decrypt, check every file against the
//! manifest, re-encrypt the database under a NEW master key, open it (migrations), run the full
//! verify, and append the `system` entry `restored_from_backup` with the backup's ledger head.

#![allow(
    clippy::format_push_string,
    clippy::type_complexity,
    clippy::format_collect,
    clippy::too_many_lines,
    clippy::map_unwrap_or,
    clippy::similar_names,
    clippy::many_single_char_names,
    clippy::assigning_clones,
    reason = "style lints in a file writer that follows the spec's layout; logic lints stay on"
)]

use crate::clock::Clock;
use crate::error::{Error, Result};
use crate::keys::{self, KeySource};
use crate::ledger::{AppendRequest, Ledger};
use crate::paths::Home;
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use rand::RngCore;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use zeroize::Zeroizing;

/// File magic.
pub const MAGIC: &[u8; 4] = b"CXB1";
/// File ending of a backup.
pub const EXTENSION: &str = "cortexbackup";
const HEADER_LEN: usize = 53;
const CHUNK: usize = 64 * 1024;
const TAG: usize = 16;

/// Argon2id parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kdf {
    /// Memory in KiB.
    pub m_kib: u32,
    /// Passes.
    pub t: u32,
    /// Lanes.
    pub p: u32,
}

impl Default for Kdf {
    /// Spec 21 §5: Argon2id t = 3, p = 4, m = 64 MiB.
    fn default() -> Self {
        Self {
            m_kib: 64 * 1024,
            t: 3,
            p: 4,
        }
    }
}

impl Kdf {
    /// Small parameters for tests only.
    #[must_use]
    pub fn for_tests() -> Self {
        Self {
            m_kib: 1024,
            t: 1,
            p: 1,
        }
    }
}

fn derive(pass: &[u8], salt: &[u8; 16], kdf: Kdf) -> Result<Zeroizing<[u8; 32]>> {
    // the passphrase of a person is checked here too: an empty one protects nothing
    if pass.iter().all(u8::is_ascii_whitespace) {
        return Err(Error::Invalid("the passphrase is empty".into()));
    }
    let params = argon2::Params::new(kdf.m_kib, kdf.t, kdf.p, Some(32))
        .map_err(|e| Error::Invalid(format!("argon2 parameters: {e}")))?;
    let a = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut key = Zeroizing::new([0u8; 32]);
    a.hash_password_into(pass, salt, key.as_mut())
        .map_err(|e| Error::Invalid(format!("argon2: {e}")))?;
    Ok(key)
}

fn header(kdf: Kdf, salt: &[u8; 16], prefix: &[u8; 19]) -> [u8; HEADER_LEN] {
    let mut h = [0u8; HEADER_LEN];
    h[..4].copy_from_slice(MAGIC);
    h[4] = 1;
    h[5] = 1;
    h[6..10].copy_from_slice(&kdf.m_kib.to_be_bytes());
    h[10..14].copy_from_slice(&kdf.t.to_be_bytes());
    h[14..18].copy_from_slice(&kdf.p.to_be_bytes());
    h[18..34].copy_from_slice(salt);
    h[34..53].copy_from_slice(prefix);
    h
}

fn nonce(prefix: &[u8; 19], counter: u32, last: bool) -> XNonce {
    let mut n = [0u8; 24];
    n[..19].copy_from_slice(prefix);
    n[19..23].copy_from_slice(&counter.to_be_bytes());
    n[23] = u8::from(last);
    XNonce::from(n)
}

/// Encrypting writer (STREAM over 64 KiB chunks).
struct Sealer<W: Write> {
    out: W,
    aead: XChaCha20Poly1305,
    prefix: [u8; 19],
    header: [u8; HEADER_LEN],
    buf: Vec<u8>,
    counter: u32,
    written: u64,
}

impl<W: Write> Sealer<W> {
    fn new(mut out: W, pass: &[u8], kdf: Kdf) -> Result<Self> {
        let mut salt = [0u8; 16];
        let mut prefix = [0u8; 19];
        rand::rngs::OsRng.fill_bytes(&mut salt);
        rand::rngs::OsRng.fill_bytes(&mut prefix);
        let key = derive(pass, &salt, kdf)?;
        let aead = XChaCha20Poly1305::new_from_slice(key.as_ref())
            .map_err(|_| Error::Invalid("key length".into()))?;
        let header = header(kdf, &salt, &prefix);
        out.write_all(&header)?;
        Ok(Self {
            out,
            aead,
            prefix,
            header,
            buf: Vec::with_capacity(CHUNK),
            counter: 0,
            written: HEADER_LEN as u64,
        })
    }

    fn seal(&mut self, last: bool) -> Result<()> {
        let n = nonce(&self.prefix, self.counter, last);
        let ct = self
            .aead
            .encrypt(
                &n,
                Payload {
                    msg: &self.buf,
                    aad: &self.header,
                },
            )
            .map_err(|_| Error::Invalid("encryption failed".into()))?;
        self.out.write_all(&ct)?;
        self.written += ct.len() as u64;
        self.buf.clear();
        self.counter = self
            .counter
            .checked_add(1)
            .ok_or_else(|| Error::Invalid("backup too large".into()))?;
        Ok(())
    }

    fn put(&mut self, mut data: &[u8]) -> Result<()> {
        while !data.is_empty() {
            let room = CHUNK - self.buf.len();
            let take = room.min(data.len());
            self.buf.extend_from_slice(&data[..take]);
            data = &data[take..];
            if self.buf.len() == CHUNK {
                self.seal(false)?;
            }
        }
        Ok(())
    }

    fn finish(mut self) -> Result<u64> {
        self.seal(true)?;
        self.out.flush()?;
        Ok(self.written)
    }
}

/// Decrypting reader: hands out the payload, chunk by chunk, only after each chunk's tag holds.
struct Opener<R: Read> {
    src: R,
    aead: XChaCha20Poly1305,
    prefix: [u8; 19],
    header: [u8; HEADER_LEN],
    counter: u32,
    next: Option<Vec<u8>>,
    plain: Vec<u8>,
    pos: usize,
    done: bool,
}

fn read_full<R: Read>(r: &mut R, n: usize) -> std::io::Result<Vec<u8>> {
    let mut v = vec![0u8; n];
    let mut got = 0;
    while got < n {
        let k = r.read(&mut v[got..])?;
        if k == 0 {
            break;
        }
        got += k;
    }
    v.truncate(got);
    Ok(v)
}

fn damaged() -> Error {
    Error::Invalid(
        "the backup could not be opened: wrong passphrase, or the file was changed or cut".into(),
    )
}

impl<R: Read> Opener<R> {
    fn new(mut src: R, pass: &[u8]) -> Result<Self> {
        let h = read_full(&mut src, HEADER_LEN)?;
        if h.len() != HEADER_LEN || &h[..4] != MAGIC {
            return Err(Error::Invalid("this is not a CORTEX backup".into()));
        }
        if h[4] != 1 || h[5] != 1 {
            return Err(Error::Invalid(
                "this backup was written by a newer CORTEX".into(),
            ));
        }
        let be = |i: usize| u32::from_be_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]]);
        let kdf = Kdf {
            m_kib: be(6),
            t: be(10),
            p: be(14),
        };
        // a hostile header must not make this Mac allocate without end
        if kdf.m_kib > 4 * 1024 * 1024 || kdf.t > 64 || kdf.p > 64 {
            return Err(damaged());
        }
        let mut salt = [0u8; 16];
        salt.copy_from_slice(&h[18..34]);
        let mut prefix = [0u8; 19];
        prefix.copy_from_slice(&h[34..53]);
        let mut header = [0u8; HEADER_LEN];
        header.copy_from_slice(&h);
        let key = derive(pass, &salt, kdf)?;
        let aead = XChaCha20Poly1305::new_from_slice(key.as_ref())
            .map_err(|_| Error::Invalid("key length".into()))?;
        let first = read_full(&mut src, CHUNK + TAG)?;
        Ok(Self {
            src,
            aead,
            prefix,
            header,
            counter: 0,
            next: Some(first),
            plain: Vec::new(),
            pos: 0,
            done: false,
        })
    }

    fn refill(&mut self) -> Result<bool> {
        if self.done {
            return Ok(false);
        }
        let Some(cur) = self.next.take() else {
            return Ok(false);
        };
        let ahead = if cur.len() == CHUNK + TAG {
            read_full(&mut self.src, CHUNK + TAG)?
        } else {
            Vec::new()
        };
        let last = ahead.is_empty();
        let n = nonce(&self.prefix, self.counter, last);
        let pt = self
            .aead
            .decrypt(
                &n,
                Payload {
                    msg: &cur,
                    aad: &self.header,
                },
            )
            .map_err(|_| damaged())?;
        self.counter = self.counter.checked_add(1).ok_or_else(damaged)?;
        self.plain = pt;
        self.pos = 0;
        if last {
            self.done = true;
        } else {
            self.next = Some(ahead);
        }
        Ok(true)
    }

    fn take(&mut self, mut n: usize, mut sink: impl FnMut(&[u8]) -> Result<()>) -> Result<()> {
        while n > 0 {
            if self.pos == self.plain.len() && !self.refill()? {
                return Err(damaged());
            }
            let k = n.min(self.plain.len() - self.pos);
            sink(&self.plain[self.pos..self.pos + k])?;
            self.pos += k;
            n -= k;
        }
        Ok(())
    }

    fn bytes(&mut self, n: usize) -> Result<Vec<u8>> {
        let mut v = Vec::with_capacity(n);
        self.take(n, |b| {
            v.extend_from_slice(b);
            Ok(())
        })?;
        Ok(v)
    }

    /// Nothing may follow the end marker.
    fn at_end(&mut self) -> Result<bool> {
        if self.pos < self.plain.len() {
            return Ok(false);
        }
        while self.refill()? {
            if !self.plain.is_empty() {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// What a backup wrote.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Written {
    /// The backup file.
    pub path: PathBuf,
    /// Its size.
    pub bytes: u64,
    /// Files inside.
    pub files: u64,
    /// Ledger head at the time of the backup.
    pub head_seq: i64,
    /// Its entry hash (hex).
    pub head_hash: String,
}

fn entry<W: Write>(
    s: &mut Sealer<W>,
    name: &str,
    size: u64,
    mut src: impl Read,
    files: &mut Vec<Value>,
) -> Result<()> {
    let nb = name.as_bytes();
    let len =
        u16::try_from(nb.len()).map_err(|_| Error::Invalid(format!("name too long: {name}")))?;
    if len == 0 {
        return Err(Error::Invalid("empty name".into()));
    }
    s.put(&len.to_be_bytes())?;
    s.put(nb)?;
    s.put(&size.to_be_bytes())?;
    let mut h = Sha256::new();
    let mut left = size;
    let mut buf = vec![0u8; CHUNK];
    while left > 0 {
        let want = usize::try_from(left.min(CHUNK as u64)).unwrap_or(CHUNK);
        let k = src.read(&mut buf[..want])?;
        if k == 0 {
            return Err(Error::Invalid(format!("{name} shrank while it was copied")));
        }
        s.put(&buf[..k])?;
        h.update(&buf[..k]);
        left -= k as u64;
    }
    files.push(json!({"name": name, "size": size, "sha256": hex::encode(h.finalize())}));
    Ok(())
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<()> {
    let mut items: Vec<_> = std::fs::read_dir(dir)?.flatten().collect();
    items.sort_by_key(std::fs::DirEntry::file_name);
    for e in items {
        let t = e.file_type()?;
        let p = e.path();
        if t.is_symlink() {
            continue;
        }
        if t.is_dir() {
            walk(root, &p, out)?;
        } else if t.is_file() {
            let rel = p
                .strip_prefix(root)
                .map_err(|e| Error::Invalid(e.to_string()))?
                .to_string_lossy()
                .into_owned();
            out.push((rel, p));
        }
    }
    Ok(())
}

fn time_name(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms)
        .map(|t| t.strftime("%Y%m%d-%H%M%S").to_string())
        .unwrap_or_else(|_| ms.to_string())
}

/// Write a backup of the open record into the folder `to`.
pub fn write(
    db: &crate::db::Db,
    home: &Home,
    to: &Path,
    pass: &[u8],
    kdf: Kdf,
    now_ms: i64,
) -> Result<Written> {
    std::fs::create_dir_all(to)?;
    if to.starts_with(home.root()) {
        return Err(Error::Invalid(
            "a backup inside the record folder would be lost with it; choose another folder".into(),
        ));
    }
    let (head_seq, head_hash, schema): (i64, Vec<u8>, u32) = {
        let r = db.reader()?;
        let (s, h) = r.query_row(
            "SELECT seq, entry_hash FROM ledger_entries ORDER BY seq DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        (s, h, db.schema_version()?)
    };
    // the copy is encrypted with the record's own database key and lives next to the record
    // (same disk, same rights) only while this backup is written
    let tmp = home
        .run_dir()
        .join(format!("backup-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    db.copy_to(&tmp)?;
    let name = format!("cortex-backup-{}.{EXTENSION}", time_name(now_ms));
    let path = to.join(&name);
    let part = to.join(format!(".{name}.partial"));
    let result = (|| -> Result<Written> {
        let f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&part)?;
        std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o600))?;
        let mut s = Sealer::new(std::io::BufWriter::new(f), pass, kdf)?;
        let mut files = Vec::new();
        let size = std::fs::metadata(&tmp)?.len();
        entry(
            &mut s,
            "cortex.db",
            size,
            std::fs::File::open(&tmp)?,
            &mut files,
        )?;
        for dir in ["vault", "attachments"] {
            let d = home.root().join(dir);
            if d.is_dir() {
                let mut list = Vec::new();
                walk(home.root(), &d, &mut list)?;
                for (rel, p) in list {
                    let size = std::fs::metadata(&p)?.len();
                    entry(&mut s, &rel, size, std::fs::File::open(&p)?, &mut files)?;
                }
            }
        }
        let n_files = files.len() as u64;
        let manifest = Zeroizing::new(serde_json::to_vec(&json!({
            "format": "cortex-backup",
            "version": 1,
            "created_at": now_ms,
            "app_version": crate::VERSION,
            "schema_version": schema,
            "ledger_head": {"seq": head_seq, "entry_hash": hex::encode(&head_hash)},
            "db_key": hex::encode(db.key_for_backup()),
            "db_epoch": keys::DB_EPOCH,
            "files": files,
        }))?);
        entry(
            &mut s,
            "manifest.json",
            manifest.len() as u64,
            &manifest[..],
            &mut Vec::new(),
        )?;
        s.put(&0u16.to_be_bytes())?;
        let bytes = s.finish()?;
        std::fs::rename(&part, &path)?;
        Ok(Written {
            path: path.clone(),
            bytes,
            files: n_files,
            head_seq,
            head_hash: hex::encode(&head_hash),
        })
    })();
    let _ = std::fs::remove_file(&tmp);
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

/// What a restore did.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Restored {
    /// The record folder.
    pub home: PathBuf,
    /// Files restored (database included).
    pub files: u64,
    /// Ledger head of the backup.
    pub backup_head_seq: i64,
    /// Its entry hash.
    pub backup_head_hash: String,
    /// Sequence of the `restored_from_backup` entry.
    pub restored_seq: u64,
    /// Verify after the restore (`ok`, `warning`).
    pub verify: String,
    /// Backup time (ms).
    pub created_at: i64,
}

fn safe_rel(name: &str) -> Result<PathBuf> {
    let p = Path::new(name);
    let ok = !name.is_empty()
        && p.components().all(|c| matches!(c, Component::Normal(_)))
        && (name == "cortex.db" || name.starts_with("vault/") || name.starts_with("attachments/"));
    if ok {
        Ok(p.to_path_buf())
    } else {
        Err(Error::Invalid(format!(
            "the backup holds an unexpected path: {name}"
        )))
    }
}

/// Read only the manifest of a backup (checks the passphrase and every chunk on the way).
pub fn inspect(backup: &Path, pass: &[u8]) -> Result<Value> {
    let mut o = Opener::new(std::io::BufReader::new(std::fs::File::open(backup)?), pass)?;
    loop {
        let len = o.bytes(2)?;
        let len = usize::from(u16::from_be_bytes([len[0], len[1]]));
        if len == 0 {
            return Err(damaged());
        }
        let name = String::from_utf8(o.bytes(len)?).map_err(|_| damaged())?;
        let size = o.bytes(8)?;
        let size = u64::from_be_bytes(size.try_into().map_err(|_| damaged())?);
        if name == "manifest.json" {
            let m = o.bytes(usize::try_from(size).map_err(|_| damaged())?)?;
            let mut v: Value = serde_json::from_slice(&m).map_err(|_| damaged())?;
            if let Some(obj) = v.as_object_mut() {
                obj.remove("db_key");
            }
            return Ok(v);
        }
        o.take(usize::try_from(size).map_err(|_| damaged())?, |_| Ok(()))?;
    }
}

/// Restore a backup into `target` (a record folder without a database).
pub fn restore(
    backup: &Path,
    pass: &[u8],
    target: &Path,
    source: &KeySource,
    clock: &dyn Clock,
) -> Result<Restored> {
    let home = Home::resolve(Some(target))?;
    if home.db().exists() {
        return Err(Error::Invalid(format!(
            "{} already holds a record; restore into an empty folder",
            home.root().display()
        )));
    }
    home.prepare()?;
    let mut o = Opener::new(std::io::BufReader::new(std::fs::File::open(backup)?), pass)?;
    let mut got: Vec<(String, u64, String)> = Vec::new();
    let mut manifest: Option<Zeroizing<Vec<u8>>> = None;
    let mut written: Vec<PathBuf> = Vec::new();
    let result = (|| -> Result<()> {
        loop {
            let len = o.bytes(2)?;
            let len = usize::from(u16::from_be_bytes([len[0], len[1]]));
            if len == 0 {
                break;
            }
            let name = String::from_utf8(o.bytes(len)?).map_err(|_| damaged())?;
            let size = o.bytes(8)?;
            let size = u64::from_be_bytes(size.try_into().map_err(|_| damaged())?);
            let n = usize::try_from(size).map_err(|_| damaged())?;
            if name == "manifest.json" {
                manifest = Some(Zeroizing::new(o.bytes(n)?));
                continue;
            }
            let rel = safe_rel(&name)?;
            let dest = home.root().join(&rel);
            if let Some(d) = dest.parent() {
                std::fs::create_dir_all(d)?;
            }
            let f = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&dest)?;
            written.push(dest.clone());
            std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o600))?;
            let mut w = std::io::BufWriter::new(f);
            let mut h = Sha256::new();
            o.take(n, |b| {
                h.update(b);
                w.write_all(b)?;
                Ok(())
            })?;
            w.flush()?;
            got.push((name, size, hex::encode(h.finalize())));
        }
        if !o.at_end()? {
            return Err(damaged());
        }
        Ok(())
    })();
    let cleanup = |written: &[PathBuf]| {
        for p in written {
            let _ = std::fs::remove_file(p);
        }
    };
    if let Err(e) = result {
        cleanup(&written);
        return Err(e);
    }
    let Some(manifest) = manifest else {
        cleanup(&written);
        return Err(damaged());
    };
    let m: Value = serde_json::from_slice(&manifest).map_err(|_| damaged())?;
    let finish = (|| -> Result<Restored> {
        if m["format"] != "cortex-backup" || m["version"] != 1 {
            return Err(Error::Invalid("unknown backup format".into()));
        }
        let listed: Vec<(String, u64, String)> = m["files"]
            .as_array()
            .ok_or_else(damaged)?
            .iter()
            .map(|f| {
                (
                    f["name"].as_str().unwrap_or("").to_string(),
                    f["size"].as_u64().unwrap_or(u64::MAX),
                    f["sha256"].as_str().unwrap_or("").to_string(),
                )
            })
            .collect();
        if listed != got {
            return Err(Error::Invalid(
                "the backup's files do not match its manifest".into(),
            ));
        }
        let old_hex = Zeroizing::new(m["db_key"].as_str().unwrap_or("").to_string());
        let old = Zeroizing::new(
            <[u8; 32]>::try_from(hex::decode(old_hex.as_str()).map_err(|_| damaged())?)
                .map_err(|_| damaged())?,
        );
        // a new master key for the restored record (06 §6: "neuer MK")
        let mk = Zeroizing::new(keys::master_key(&home, source)?);
        let new_key = Zeroizing::new(keys::db_key(&mk, keys::DB_EPOCH));
        crate::db::rekey_file(&home.db(), &old, &new_key)?;
        let rec = crate::Record::open_with_key(home.root(), &mk, source, clock)?;
        let head_seq = m["ledger_head"]["seq"].as_i64().unwrap_or(0);
        let head_hash = m["ledger_head"]["entry_hash"]
            .as_str()
            .unwrap_or("")
            .to_string();
        let mut w = rec.db.writer();
        let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let ledger = Ledger::load(&tx, clock)?;
        let (seq_now, hash_now): (i64, Vec<u8>) = tx.query_row(
            "SELECT seq, entry_hash FROM ledger_entries ORDER BY seq DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if seq_now != head_seq || hex::encode(&hash_now) != head_hash {
            return Err(Error::Invalid(
                "the restored ledger head is not the one the backup names".into(),
            ));
        }
        let report = crate::verify::verify(&tx, &ledger, true)?;
        if report.result() == "broken" {
            return Err(Error::Invalid(format!(
                "the restored record does not verify: {}",
                report
                    .findings
                    .first()
                    .map(|f| f.message.clone())
                    .unwrap_or_default()
            )));
        }
        let req = AppendRequest::system(
            "restored_from_backup",
            &[
                ("backup_created_at", m["created_at"].to_string()),
                ("backup_head_hash", head_hash.clone()),
                ("backup_head_seq", head_seq.to_string()),
            ],
        );
        let appended = ledger.append(&tx, &req)?;
        tx.commit()?;
        Ok(Restored {
            home: home.root().to_path_buf(),
            files: got.len() as u64,
            backup_head_seq: head_seq,
            backup_head_hash: head_hash,
            restored_seq: appended.seq,
            verify: report.result().to_string(),
            created_at: m["created_at"].as_i64().unwrap_or(0),
        })
    })();
    match finish {
        Ok(r) => Ok(r),
        Err(e) => {
            cleanup(&written);
            for suffix in ["-wal", "-shm"] {
                let _ = std::fs::remove_file(format!("{}{suffix}", home.db().display()));
            }
            let _ = keys::remove_plain(&home, source);
            Err(e)
        }
    }
}
