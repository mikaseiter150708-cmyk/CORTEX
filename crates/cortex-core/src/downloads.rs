//! "Request an export" and the Downloads watcher (04 §14).
//!
//! A request is a row in `export_requests` and a source in state `export_requested`; the page the
//! person has to open and the steps to take there come from [`SERVICES`]. CORTEX itself opens no
//! page and makes no network call here.
//!
//! The watcher looks at the Downloads folder of [`Roots`] (and nowhere else) while a request is open
//! or `watch_downloads` is switched on. A file counts once its size stood still for three seconds.
//! Only files that can be an export by their ending and first bytes are opened; of a ZIP only the
//! list of entries is read. Every file that was looked at is remembered in `seen_downloads` by a
//! fingerprint of its first and last mebibyte and its size, so the same file is never reported
//! twice, also after a rename. A recognised export with an open request is brought in (the request
//! was the yes); without a request it is only offered in the hub.

use crate::clock::Clock;
use crate::db::Db;
use crate::discover::Roots;
use crate::error::{Error, Result};
use crate::hub;
use crate::ids::new_id;
use crate::ingest::{registry, Sniff};
use crate::jobs;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// A request without a fitting file expires after 14 days (04 §14.1).
pub const EXPIRES_MS: i64 = 14 * 86_400_000;
/// A download is finished when its size did not change for this long (04 §14.3).
pub const SETTLE_MS: i64 = 3_000;
/// Larger files are ignored (04 §14.3).
pub const MAX_BYTES: u64 = 50 * 1024 * 1024 * 1024;
const MIB: u64 = 1024 * 1024;

/// A service an export can be requested from (04 §14.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Service {
    /// `export_requests.service`.
    pub service: &'static str,
    /// Name in the hub.
    pub label: &'static str,
    /// The kind its export is imported as.
    pub kind: &'static str,
    /// The page to open.
    pub url: &'static str,
    /// The steps shown next to it.
    pub steps: &'static [&'static str],
    /// How long it usually takes.
    pub typical_wait: &'static str,
    /// What the file looks like.
    pub file: &'static str,
}

/// The services of 04 §14.2 that phase 3 has an importer for.
pub const SERVICES: [Service; 3] = [
    Service {
        service: "chatgpt",
        label: "ChatGPT",
        kind: "chatgpt_export",
        url: "https://chatgpt.com/#settings/DataControls",
        steps: &[
            "Open Settings, then Data controls.",
            "Choose Export data and confirm.",
            "Open the link in the e-mail from OpenAI (it works for 24 hours) and download the ZIP.",
        ],
        typical_wait: "minutes to hours",
        file: "A ZIP with conversations.json and chat.html or user.json.",
    },
    Service {
        service: "claude",
        label: "Claude",
        kind: "claude_export",
        url: "https://claude.ai/settings/data-privacy-controls",
        steps: &[
            "Open Settings, then Privacy.",
            "Choose Export data.",
            "Open the link in the e-mail from Anthropic and download the ZIP.",
        ],
        typical_wait: "minutes to 24 hours",
        file:
            "A ZIP with conversations.json, sometimes projects.json, users.json and memories.json.",
    },
    Service {
        service: "gemini",
        label: "Gemini",
        kind: "gemini_takeout",
        url: "https://takeout.google.com/",
        steps: &[
            "Choose Deselect all.",
            "Tick My Activity only, open \"All activity data included\" and keep only Gemini Apps.",
            "Set the format of My Activity to JSON.",
            "Create the export and download the ZIP when Google sends the link.",
        ],
        typical_wait: "minutes to days",
        file: "A ZIP or folder with Takeout/My Activity/Gemini Apps/MyActivity.json.",
    },
];

/// The service by its name.
pub fn service(name: &str) -> Result<&'static Service> {
    SERVICES
        .iter()
        .find(|s| s.service == name)
        .ok_or_else(|| Error::Invalid(format!("unknown export service {name}")))
}

/// A row of `export_requests`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Request {
    /// Row id.
    pub id: i64,
    /// `chatgpt`, `claude` or `gemini`.
    pub service: String,
    /// When it was asked for, ms.
    pub requested_at: i64,
    /// When it expires, ms.
    pub expires_at: i64,
    /// `waiting`, `matched`, `expired` or `cancelled`.
    pub status: String,
    /// The file that arrived.
    pub matched_path: Option<String>,
    /// When, ms.
    pub matched_at: Option<i64>,
    /// The import job.
    pub job_id: Option<String>,
}

fn request_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Request> {
    let requested_at: i64 = r.get(2)?;
    Ok(Request {
        id: r.get(0)?,
        service: r.get(1)?,
        requested_at,
        expires_at: requested_at + EXPIRES_MS,
        status: r.get(3)?,
        matched_path: r.get(4)?,
        matched_at: r.get(5)?,
        job_id: r.get(6)?,
    })
}

const REQUEST_COLS: &str = "id, service, requested_at, status, matched_path, matched_at, job_id";

/// All requests, newest first.
pub fn requests(conn: &Connection) -> Result<Vec<Request>> {
    let mut st = conn.prepare(&format!(
        "SELECT {REQUEST_COLS} FROM export_requests ORDER BY id DESC LIMIT 200"
    ))?;
    let rows = st.query_map([], request_row)?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// One request.
pub fn get_request(conn: &Connection, id: i64) -> Result<Request> {
    conn.query_row(
        &format!("SELECT {REQUEST_COLS} FROM export_requests WHERE id = ?1"),
        [id],
        request_row,
    )
    .optional()?
    .ok_or_else(|| Error::NotFound(format!("export request {id}")))
}

fn waiting(conn: &Connection, service: &str) -> Result<Option<Request>> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT {REQUEST_COLS} FROM export_requests WHERE service = ?1 AND status = 'waiting' ORDER BY id DESC LIMIT 1"
            ),
            [service],
            request_row,
        )
        .optional()?)
}

/// The source row that stands for a request: no path yet.
fn request_source(conn: &Connection, s: &Service) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT id FROM sources WHERE kind = ?1 AND path_or_url IS NULL AND status IN ('export_requested','request_expired')
              ORDER BY created_at DESC LIMIT 1",
            [s.kind],
            |r| r.get(0),
        )
        .optional()?)
}

/// What [`request`] answers: the request, its source and what the person has to do.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Requested {
    /// The request.
    pub request: Request,
    /// The source in state `export_requested`.
    pub source_id: String,
    /// Page and steps.
    pub service: Service,
    /// It was already waiting; nothing new was written.
    pub already: bool,
}

/// "Request an export" (04 §14.1 step 2): a row in `export_requests` (`waiting`) and a source in
/// state `export_requested`. Asking again while one waits changes nothing. From now on the
/// Downloads watcher is armed for this service. Must run in a write transaction.
pub fn request(conn: &Connection, name: &str, now: i64) -> Result<Requested> {
    let s = service(name)?;
    let source_id = if let Some(id) = request_source(conn, s)? {
        conn.execute(
            "UPDATE sources SET status = 'export_requested' WHERE id = ?1",
            [&id],
        )?;
        id
    } else {
        let id = new_id("src");
        conn.execute(
            "INSERT INTO sources(id, kind, label, status, discovered_at, created_at) VALUES (?1, ?2, ?3, 'export_requested', ?4, ?4)",
            params![id, s.kind, format!("{} export", s.label), now],
        )?;
        id
    };
    if let Some(r) = waiting(conn, s.service)? {
        return Ok(Requested {
            request: r,
            source_id,
            service: *s,
            already: true,
        });
    }
    conn.execute(
        "INSERT INTO export_requests(service, requested_at, status) VALUES (?1, ?2, 'waiting')",
        params![s.service, now],
    )?;
    Ok(Requested {
        request: get_request(conn, conn.last_insert_rowid())?,
        source_id,
        service: *s,
        already: false,
    })
}

/// "Cancel request": the request is `cancelled`, its source leaves the list (it never had a file).
pub fn cancel(conn: &Connection, id: i64) -> Result<Request> {
    let r = get_request(conn, id)?;
    if r.status != "waiting" {
        return Err(Error::Invalid(format!(
            "{}: the request is {}",
            hub::NOT_ALLOWED,
            r.status
        )));
    }
    conn.execute(
        "UPDATE export_requests SET status = 'cancelled' WHERE id = ?1",
        [id],
    )?;
    if let Some(src) = request_source(conn, service(&r.service)?)? {
        conn.execute("UPDATE sources SET status = 'removed' WHERE id = ?1", [src])?;
    }
    get_request(conn, id)
}

/// Requests that waited 14 days without a fitting file expire; their source becomes
/// `request_expired`. Returns the expired request ids. Must run in a write transaction.
pub fn expire(conn: &Connection, now: i64) -> Result<Vec<i64>> {
    let due: Vec<(i64, String)> = {
        let mut st = conn.prepare(
            "SELECT id, service FROM export_requests WHERE status = 'waiting' AND requested_at <= ?1",
        )?;
        let rows = st.query_map([now - EXPIRES_MS], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    for (id, name) in &due {
        conn.execute(
            "UPDATE export_requests SET status = 'expired' WHERE id = ?1",
            [id],
        )?;
        if let Some(src) = request_source(conn, service(name)?)? {
            conn.execute(
                "UPDATE sources SET status = 'request_expired' WHERE id = ?1 AND status = 'export_requested'",
                [src],
            )?;
        }
    }
    Ok(due.into_iter().map(|(id, _)| id).collect())
}

/// "Request again" on an expired request: a new waiting request for the same service.
pub fn again(conn: &Connection, id: i64, now: i64) -> Result<Requested> {
    let r = get_request(conn, id)?;
    if r.status == "waiting" {
        return Err(Error::Invalid(format!(
            "{}: the request is still waiting",
            hub::NOT_ALLOWED
        )));
    }
    request(conn, &r.service, now)
}

/// A request found its file: the source gets the path and is queued for import, the request is
/// `matched` with the job. Returns `(source, job)`.
fn matched(conn: &Connection, r: &Request, path: &Path, now: i64) -> Result<(String, String)> {
    let s = service(&r.service)?;
    let place = path.to_string_lossy();
    let known: Option<String> = conn
        .query_row(
            "SELECT id FROM sources WHERE kind = ?1 AND path_or_url = ?2",
            params![s.kind, place],
            |x| x.get(0),
        )
        .optional()?;
    let pending = request_source(conn, s)?;
    let source_id = match (known, pending) {
        // the file was offered before the request: its row carries on, the request's row goes
        (Some(id), pending) => {
            if let Some(p) = pending {
                conn.execute("UPDATE sources SET status = 'removed' WHERE id = ?1", [p])?;
            }
            id
        }
        (None, Some(id)) => {
            conn.execute(
                "UPDATE sources SET path_or_url = ?2 WHERE id = ?1",
                params![id, place],
            )?;
            id
        }
        (None, None) => {
            let id = new_id("src");
            conn.execute(
                "INSERT INTO sources(id, kind, label, path_or_url, status, discovered_at, created_at) VALUES (?1, ?2, ?3, ?4, 'found', ?5, ?5)",
                params![id, s.kind, format!("{} export", s.label), place, now],
            )?;
            id
        }
    };
    conn.execute(
        "UPDATE sources SET status = 'found' WHERE id = ?1",
        [&source_id],
    )?;
    let job = hub::queue_import(
        conn,
        &hub::get(conn, &source_id)?,
        jobs::prio::USER_IMPORT,
        now,
    )?;
    conn.execute(
        "UPDATE export_requests SET status = 'matched', matched_path = ?2, matched_at = ?3, job_id = ?4 WHERE id = ?1",
        params![r.id, place, now, job],
    )?;
    Ok((source_id, job))
}

fn export_importers() -> impl Iterator<Item = &'static registry::Importer> {
    registry::importers()
        .iter()
        .filter(|i| SERVICES.iter().any(|s| s.kind == i.kind))
}

/// The export kind a file or folder is recognised as with at least [`registry::AUTO`], clearly
/// ahead of the other export kinds.
fn export_kind(sniff: &Sniff) -> Option<&'static str> {
    let mut found: Vec<(&'static str, f32)> = export_importers()
        .filter_map(|i| (i.sniff)(sniff).map(|c| (i.kind, c)))
        .collect();
    found.sort_by(|a, b| b.1.total_cmp(&a.1));
    match found.as_slice() {
        [(kind, c), rest @ ..]
            if *c >= registry::AUTO && rest.iter().all(|(_, o)| *o < registry::AUTO) =>
        {
            Some(kind)
        }
        _ => None,
    }
}

/// "I have the file" (04 §13.2 `export_requested`): the person points at the export. It must look
/// like an export of the requested service to its importer (at least [`registry::ASK`], because the
/// person said what it is). Must run in a write transaction.
pub fn have_file(conn: &Connection, id: i64, path: &Path, now: i64) -> Result<(String, String)> {
    let r = get_request(conn, id)?;
    if r.status != "waiting" {
        return Err(Error::Invalid(format!(
            "{}: the request is {}",
            hub::NOT_ALLOWED,
            r.status
        )));
    }
    if !path.exists() {
        return Err(Error::NotFound(path.to_string_lossy().into_owned()));
    }
    let s = service(&r.service)?;
    let sniff = Sniff::of(path)?;
    let fits = export_importers()
        .find(|i| i.kind == s.kind)
        .and_then(|i| (i.sniff)(&sniff))
        .is_some_and(|c| c >= registry::ASK);
    if !fits {
        return Err(Error::Invalid(format!(
            "E_FORMAT_UNKNOWN: this does not look like a {} export",
            s.label
        )));
    }
    matched(conn, &r, path, now)
}

/// Is the Downloads watcher to run (04 §14.3): a request is open, or `watch_downloads` is on?
pub fn armed(conn: &Connection) -> Result<bool> {
    if watch_setting(conn)? {
        return Ok(true);
    }
    let open: i64 = conn.query_row(
        "SELECT count(*) FROM export_requests WHERE status = 'waiting'",
        [],
        |r| r.get(0),
    )?;
    Ok(open > 0)
}

/// The setting `watch_downloads` (default off).
pub fn watch_setting(conn: &Connection) -> Result<bool> {
    Ok(crate::db::get_setting(conn, "watch_downloads")?
        .and_then(|v| v.as_bool())
        .unwrap_or(false))
}

/// Switch `watch_downloads`.
pub fn set_watch(conn: &Connection, on: bool, now: i64) -> Result<()> {
    crate::db::set_setting(conn, "watch_downloads", &json!(on), now)
}

/// What the watcher did with one new file.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum Arrival {
    /// An export with an open request: its import is queued ("Your `ChatGPT` export arrived.
    /// Bringing it in.").
    Imported {
        /// The request.
        request: i64,
        /// Service label.
        service: &'static str,
        /// The source.
        source_id: String,
        /// The import job.
        job: String,
        /// The file.
        path: String,
    },
    /// An export nobody asked for: offered in the hub as `discovered`; nothing happens without a
    /// click.
    Offered {
        /// Kind it was recognised as.
        kind: &'static str,
        /// The source.
        source_id: String,
        /// The file.
        path: String,
    },
    /// The file needs the person (04 §18 `E_ARCHIVE_PASSWORD`).
    NeedsUser {
        /// Code.
        code: &'static str,
        /// Text for the hub.
        message: &'static str,
        /// The file.
        path: String,
    },
}

/// Names the watcher never looks at (04 §14.3).
#[must_use]
pub fn ignored(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower == ".ds_store"
        || [".crdownload", ".download", ".part", ".partial", ".tmp"]
            .iter()
            .any(|e| lower.ends_with(e))
}

/// Can a file with this name and these first bytes be an export (04 §14.3 "Datenschutz")? ZIP by
/// its magic bytes, JSON by its first sign. Everything else is not opened further.
#[must_use]
pub fn may_be_export(name: &str, first: &[u8]) -> bool {
    let ext = Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "zip" => first.starts_with(b"PK\x03\x04"),
        "json" => first
            .iter()
            .find(|b| !b.is_ascii_whitespace())
            .is_some_and(|b| *b == b'{' || *b == b'['),
        _ => false,
    }
}

fn fingerprint_file(path: &Path, size: u64) -> std::io::Result<[u8; 32]> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = Vec::new();
    f.by_ref().take(MIB).read_to_end(&mut buf)?;
    h.update(&buf);
    buf.clear();
    f.seek(SeekFrom::Start(size.saturating_sub(MIB)))?;
    f.by_ref().take(MIB).read_to_end(&mut buf)?;
    h.update(&buf);
    h.update(size.to_le_bytes());
    Ok(h.finalize().into())
}

/// A folder is known by the names below it (the list a sniff sees), not by its own name.
fn fingerprint_dir(sniff: &Sniff) -> [u8; 32] {
    let mut names = sniff.dir_entries.clone();
    names.sort();
    let mut h = Sha256::new();
    h.update(b"dir\n");
    for n in names {
        h.update(n.as_bytes());
        h.update(b"\n");
    }
    h.finalize().into()
}

fn zip_is_locked(path: &Path) -> bool {
    let Ok(f) = std::fs::File::open(path) else {
        return false;
    };
    let Ok(mut z) = zip::ZipArchive::new(f) else {
        return false;
    };
    (0..z.len()).any(|i| z.by_index_raw(i).is_ok_and(|e| e.encrypted()))
}

/// The Downloads watcher. It keeps, per file still growing, the size it last saw and since when.
#[derive(Debug, Default)]
pub struct Watcher {
    pending: HashMap<PathBuf, (u64, i64)>,
}

impl Watcher {
    /// A watcher that has seen nothing yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Look at the Downloads folder once. Call it every few seconds while [`armed`]; a file is
    /// handled on the first look after its size stood still for [`SETTLE_MS`].
    pub fn poll(&mut self, db: &Db, clock: &dyn Clock, roots: &Roots) -> Result<Vec<Arrival>> {
        let Some(dir) = roots.downloads.as_deref().filter(|d| roots.allows(d)) else {
            return Ok(Vec::new());
        };
        let now = clock.now_ms();
        let mut present = Vec::new();
        let mut ready = Vec::new();
        let Ok(rd) = std::fs::read_dir(dir) else {
            return Ok(Vec::new());
        };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() || ignored(&name) || name.starts_with('.') {
                continue;
            }
            let path = e.path();
            // a folder is "one level more for unpacked exports": its size is its number of entries
            let size = if ft.is_dir() {
                std::fs::read_dir(&path).map_or(0, |d| d.count() as u64)
            } else if ft.is_file() {
                let len = e.metadata().map_or(0, |m| m.len());
                let by_name = matches!(
                    Path::new(&name)
                        .extension()
                        .map(|x| x.to_string_lossy().to_lowercase())
                        .as_deref(),
                    Some("zip" | "json")
                );
                if !by_name || len == 0 || len > MAX_BYTES {
                    continue;
                }
                len
            } else {
                continue;
            };
            present.push(path.clone());
            match self.pending.get(&path) {
                Some((s, since)) if *s == size => {
                    if now - since >= SETTLE_MS {
                        ready.push((path, ft.is_dir(), size));
                    }
                }
                _ => {
                    self.pending.insert(path, (size, now));
                }
            }
        }
        self.pending.retain(|p, _| present.contains(p));
        let mut out = Vec::new();
        for (path, is_dir, size) in ready {
            if let Some(a) = Self::look(db, &path, is_dir, size, now)? {
                out.push(a);
            }
            // looked at, or not ours to look at: either way not again while it stays as it is
            self.pending.insert(path, (size, i64::MAX));
        }
        Ok(out)
    }

    /// One finished file or folder: fingerprint, recognise, remember, and match or offer.
    fn look(db: &Db, path: &Path, is_dir: bool, size: u64, now: i64) -> Result<Option<Arrival>> {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !is_dir {
            // only what can be an export by its ending and first bytes is opened further
            let mut first = [0u8; 16];
            let Ok(n) = std::fs::File::open(path).and_then(|mut f| f.read(&mut first)) else {
                return Ok(None); // still held by the browser: next time
            };
            if !may_be_export(&name, &first[..n]) {
                return Ok(None);
            }
        }
        let Ok(sniff) = Sniff::of(path) else {
            return Ok(None);
        };
        let print = if is_dir {
            fingerprint_dir(&sniff)
        } else {
            match fingerprint_file(path, size) {
                Ok(p) => p,
                Err(_) => return Ok(None),
            }
        };
        let place = path.to_string_lossy().into_owned();
        let mut w = db.writer();
        let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let seen: Option<i64> = tx
            .query_row(
                "SELECT seen_at FROM seen_downloads WHERE fingerprint = ?1",
                [print.as_slice()],
                |r| r.get(0),
            )
            .optional()?;
        if seen.is_some() {
            return Ok(None);
        }
        let locked = !is_dir && zip_is_locked(path);
        let kind = if locked { None } else { export_kind(&sniff) };
        tx.execute(
            "INSERT INTO seen_downloads(fingerprint, path, kind, seen_at) VALUES (?1, ?2, ?3, ?4)",
            params![print.as_slice(), place, kind, now],
        )?;
        let arrival = if locked {
            Some(Arrival::NeedsUser {
                code: "E_ARCHIVE_PASSWORD",
                message: "This archive is password-protected. Open it in Finder first, then drop the folder here.",
                path: place,
            })
        } else if let Some(kind) = kind {
            let svc = SERVICES.iter().find(|s| s.kind == kind);
            let open = match svc {
                Some(s) => waiting(&tx, s.service)?,
                None => None,
            };
            if let (Some(r), Some(s)) = (open, svc) {
                let (source_id, job) = matched(&tx, &r, path, now)?;
                Some(Arrival::Imported {
                    request: r.id,
                    service: s.label,
                    source_id,
                    job,
                    path: place,
                })
            } else {
                let src = hub::add_path(&tx, path, Some(kind), now)?;
                Some(Arrival::Offered {
                    kind,
                    source_id: src.id,
                    path: place,
                })
            }
        } else {
            None
        };
        tx.commit()?;
        Ok(arrival)
    }
}

/// What was looked at in Downloads, newest first (for the hub and for tests).
pub fn seen(conn: &Connection, limit: i64) -> Result<Vec<Value>> {
    let mut st = conn.prepare(
        "SELECT hex(fingerprint), path, kind, seen_at FROM seen_downloads ORDER BY seen_at DESC LIMIT ?1",
    )?;
    let rows = st.query_map([limit.clamp(1, 500)], |r| {
        Ok(json!({
            "fingerprint": r.get::<_, String>(0)?.to_lowercase(), "path": r.get::<_, String>(1)?,
            "kind": r.get::<_, Option<String>>(2)?, "seen_at": r.get::<_, i64>(3)?,
        }))
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_watcher_skips() {
        for n in [
            "export.zip.crdownload",
            "Unconfirmed 4411.CRDOWNLOAD",
            "chat.zip.download",
            "a.part",
            "a.partial",
            "x.tmp",
            ".DS_Store",
        ] {
            assert!(ignored(n), "{n}");
        }
        assert!(!ignored("chatgpt-export.zip"));
    }

    #[test]
    fn only_possible_exports_are_opened() {
        assert!(may_be_export("export.zip", b"PK\x03\x04rest"));
        assert!(may_be_export("Export.ZIP", b"PK\x03\x04"));
        assert!(!may_be_export("export.zip", b"%PDF-1.7"));
        assert!(may_be_export("MyActivity.json", b"  [{\"header\""));
        assert!(!may_be_export("notes.json", b"hello"));
        assert!(!may_be_export("holiday.pdf", b"%PDF-1.7"));
        assert!(!may_be_export("diary.md", b"# Diary"));
        assert!(!may_be_export("archive", b"PK\x03\x04"));
    }

    #[test]
    fn three_services_with_their_kinds() {
        let kinds: Vec<&str> = SERVICES.iter().map(|s| s.kind).collect();
        assert_eq!(kinds, ["chatgpt_export", "claude_export", "gemini_takeout"]);
        assert_eq!(export_importers().count(), 3);
        assert!(service("notion").is_err());
        for s in SERVICES {
            assert!(s.url.starts_with("https://") && s.steps.len() >= 3);
        }
    }
}
