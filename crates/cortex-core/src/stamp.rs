//! Public time stamps (06 §4): off by default. When on, a sealed block's `stamped_digest` goes to
//! RFC 3161 services and `OpenTimestamps` calendars; responses are checked before they are stored.
//! All network access goes through [`Net`], so "off" can be proven to send nothing (06 test 42).

use crate::clock::Clock;
use crate::db;
use crate::error::{Error, Result};
use crate::ids::new_id;
use cortex_verify::hash::{self, Hash};
use cortex_verify::ots::{self, Attestation, DetachedFile, Op, Timestamp};
use cortex_verify::tsa;
use rusqlite::{params, Connection, OptionalExtension};

/// Default `OpenTimestamps` calendars (06 §4.2).
pub const CALENDARS: &[&str] = &[
    "https://a.pool.opentimestamps.org",
    "https://b.pool.opentimestamps.org",
    "https://a.pool.eternitywall.com",
    "https://ots.btc.catallaxy.com",
];

/// Outgoing HTTP used for stamping.
pub trait Net: Send + Sync {
    /// POST bytes, return status and body.
    fn post(
        &self,
        url: &str,
        content_type: &str,
        accept: &str,
        body: &[u8],
    ) -> std::result::Result<(u16, Vec<u8>), String>;
    /// GET, return status and body.
    fn get(&self, url: &str, accept: &str) -> std::result::Result<(u16, Vec<u8>), String>;
}

/// Real network (ureq, 30 s timeout, 64 KiB cap, generic user agent).
#[derive(Debug, Default)]
pub struct HttpNet;

fn read_capped(resp: ureq::Response) -> std::result::Result<(u16, Vec<u8>), String> {
    use std::io::Read;
    let status = resp.status();
    let mut b = Vec::new();
    resp.into_reader()
        .take(64 * 1024 + 1)
        .read_to_end(&mut b)
        .map_err(|e| e.to_string())?;
    if b.len() > 64 * 1024 {
        return Err("response larger than 64 KiB".into());
    }
    Ok((status, b))
}

impl Net for HttpNet {
    fn post(
        &self,
        url: &str,
        content_type: &str,
        accept: &str,
        body: &[u8],
    ) -> std::result::Result<(u16, Vec<u8>), String> {
        let r = ureq::post(url)
            .timeout(std::time::Duration::from_secs(30))
            .set("Content-Type", content_type)
            .set("Accept", accept)
            .set(
                "User-Agent",
                concat!("cortex-tsp/", env!("CARGO_PKG_VERSION")),
            )
            .send_bytes(body);
        match r {
            Ok(resp) | Err(ureq::Error::Status(_, resp)) => read_capped(resp),
            Err(e) => Err(e.to_string()),
        }
    }
    fn get(&self, url: &str, accept: &str) -> std::result::Result<(u16, Vec<u8>), String> {
        let r = ureq::get(url)
            .timeout(std::time::Duration::from_secs(30))
            .set("Accept", accept)
            .set(
                "User-Agent",
                concat!("cortex-ots/", env!("CARGO_PKG_VERSION")),
            )
            .call();
        match r {
            Ok(resp) | Err(ureq::Error::Status(_, resp)) => read_capped(resp),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// Stamping settings (`stamping.enabled`, `stamping.services`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Off by default.
    pub enabled: bool,
    /// RFC 3161 service ids (`digicert`, `freetsa`, `sectigo`).
    pub rfc3161: Vec<String>,
    /// `OpenTimestamps` on.
    pub ots: bool,
}

/// Current settings; default off, services `digicert` + `OpenTimestamps`.
pub fn settings(conn: &Connection) -> Result<Settings> {
    let enabled = db::get_setting(conn, "stamping.enabled")?
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let services = db::get_setting(conn, "stamping.services")?;
    let list: Vec<String> = services.as_ref().and_then(|v| v.as_array()).map_or_else(
        || vec!["opentimestamps".into(), "digicert".into()],
        |a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        },
    );
    Ok(Settings {
        enabled,
        ots: list.iter().any(|s| s == "opentimestamps"),
        rfc3161: list
            .into_iter()
            .filter(|s| s != "opentimestamps")
            .take(2)
            .collect(),
    })
}

/// Turn stamping on or off. `services` must keep at least one service when on.
pub fn set_enabled(
    conn: &Connection,
    on: bool,
    services: Option<&[String]>,
    now_ms: i64,
) -> Result<()> {
    if let Some(s) = services {
        if on && s.is_empty() {
            return Err(Error::Invalid(
                "at least one stamping service must stay on".into(),
            ));
        }
        let known: Vec<&str> = tsa::SERVICES
            .iter()
            .map(|x| x.0)
            .chain(["opentimestamps", "custom"])
            .collect();
        if let Some(bad) = s.iter().find(|x| !known.contains(&x.as_str())) {
            return Err(Error::Invalid(format!("unknown stamping service {bad}")));
        }
        db::set_setting(conn, "stamping.services", &serde_json::json!(s), now_ms)?;
    }
    db::set_setting(
        conn,
        "stamping.enabled",
        &serde_json::Value::Bool(on),
        now_ms,
    )?;
    conn.execute(
        "INSERT INTO egress_routes(route, enabled, enabled_at) VALUES ('timestamp', ?1, ?2)
         ON CONFLICT(route) DO UPDATE SET enabled = excluded.enabled, enabled_at = excluded.enabled_at",
        params![i64::from(on), now_ms],
    )?;
    Ok(())
}

fn block_digest(conn: &Connection, day: &str) -> Result<(Hash, i64)> {
    let (fp, status, last): (Option<Vec<u8>>, String, Option<i64>) = conn.query_row(
        "SELECT b.fingerprint, b.status, (SELECT sealed_at FROM ledger_entries WHERE seq = b.last_seq) FROM blocks b WHERE b.day = ?1",
        [day],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    if status == "open" {
        return Err(Error::Invalid(format!("block {day} is not sealed yet")));
    }
    let fp: Hash = fp
        .and_then(|f| f.try_into().ok())
        .ok_or_else(|| Error::Invalid("block has no fingerprint".into()))?;
    Ok((hash::stamped_digest(&fp), last.unwrap_or(0)))
}

/// Outcome of a stamping run for one block.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct StampRun {
    /// Services confirmed now.
    pub confirmed: Vec<String>,
    /// Services pending (`OpenTimestamps`).
    pub pending: Vec<String>,
    /// Service → error.
    pub failed: Vec<(String, String)>,
    /// The block became `stamped`.
    pub block_stamped: bool,
}

fn random_nonce() -> u64 {
    use rand::RngCore;
    rand::rngs::OsRng.next_u64() & 0x7fff_ffff_ffff_ffff
}

/// Stamp one sealed block with every enabled service (06 §4.3–4.4). Does nothing when off.
#[allow(
    clippy::too_many_lines,
    reason = "RFC 3161 and OpenTimestamps in one pass per block"
)]
pub fn stamp_block(
    conn: &Connection,
    net: &dyn Net,
    clock: &dyn Clock,
    day: &str,
    force: bool,
) -> Result<StampRun> {
    let s = settings(conn)?;
    let mut run = StampRun::default();
    if !s.enabled && !force {
        return Ok(run);
    }
    let (digest, last_sealed) = block_digest(conn, day)?;
    let mut anchors = tsa::pinned_anchors();
    let custom = db::get_setting(conn, "stamping.custom")?;
    let custom_url = custom
        .as_ref()
        .and_then(|c| c.get("url"))
        .and_then(|u| u.as_str())
        .map(str::to_string);
    if let Some(pem) = custom
        .as_ref()
        .and_then(|c| c.get("anchor_pem"))
        .and_then(|u| u.as_str())
    {
        anchors.extend(
            tsa::anchors_from_pem(pem, "custom").map_err(|e| Error::Invalid(e.to_string()))?,
        );
    }
    for svc in &s.rfc3161 {
        let have: Option<String> = conn
            .query_row("SELECT id FROM block_timestamps WHERE day = ?1 AND provider = ?2 AND status = 'confirmed'", params![day, svc], |r| r.get(0))
            .optional()?;
        if have.is_some() {
            continue;
        }
        let url = if svc == "custom" {
            match &custom_url {
                Some(u) => u.clone(),
                None => continue,
            }
        } else {
            match tsa::SERVICES.iter().find(|(id, _)| id == svc) {
                Some((_, u)) => (*u).to_string(),
                None => continue,
            }
        };
        let nonce = random_nonce();
        let req =
            tsa::build_request(&digest, Some(nonce)).map_err(|e| Error::Invalid(e.to_string()))?;
        let now = clock.now_ms();
        let res = net
            .post(
                &url,
                "application/timestamp-query",
                "application/timestamp-reply",
                &req,
            )
            .and_then(|(code, body)| {
                if code == 200 {
                    Ok(body)
                } else {
                    Err(format!("HTTP {code}"))
                }
            })
            .and_then(|body| {
                tsa::verify_response(&body, &digest, Some(nonce), &anchors)
                    .map(|v| (body, v))
                    .map_err(|e| e.to_string())
            });
        match res {
            Ok((body, v)) => {
                let gen_ms = v.gen_time * 1000;
                if last_sealed - gen_ms > 600_000 {
                    tracing::warn!(event = "stamp.clock_ahead", day);
                }
                conn.execute(
                    "INSERT INTO block_timestamps(id, day, service, provider, status, token, requested_at, confirmed_at, attested_time,
                       attempts, kind, request_digest, nonce, tsa_chain_pem)
                     VALUES (?1, ?2, 'rfc3161', ?3, 'confirmed', ?4, ?5, ?6, ?7, 1, 'initial', ?8, ?9, ?10)",
                    params![new_id("tsp"), day, svc, body, now, clock.now_ms(), gen_ms, digest.as_slice(), tsa::nonce_bytes(nonce), v.chain_pem],
                )?;
                run.confirmed.push(svc.clone());
                run.block_stamped |= mark_stamped(conn, day, "rfc3161", &body, gen_ms)?;
            }
            Err(e) => {
                conn.execute(
                    "INSERT INTO block_timestamps(id, day, service, provider, status, requested_at, attempts, error, request_digest)
                     VALUES (?1, ?2, 'rfc3161', ?3, 'failed', ?4, 1, ?5, ?6)",
                    params![new_id("tsp"), day, svc, now, e, digest.as_slice()],
                )?;
                run.failed.push((svc.clone(), e));
            }
        }
    }
    if s.ots {
        let have: i64 = conn.query_row(
            "SELECT count(*) FROM block_timestamps WHERE day = ?1 AND service = 'opentimestamps' AND status IN ('pending','confirmed')",
            [day],
            |r| r.get(0),
        )?;
        if have == 0 {
            match submit_ots(net, &digest) {
                Ok(file) => {
                    conn.execute(
                        "INSERT INTO block_timestamps(id, day, service, provider, status, token, requested_at, attempts, kind, request_digest)
                         VALUES (?1, ?2, 'opentimestamps', 'calendar-pool', 'pending', ?3, ?4, 1, 'initial', ?5)",
                        params![new_id("tsp"), day, file.serialize(), clock.now_ms(), digest.as_slice()],
                    )?;
                    run.pending.push("opentimestamps".into());
                }
                Err(e) => run.failed.push(("opentimestamps".into(), e)),
            }
        }
    }
    Ok(run)
}

fn mark_stamped(
    conn: &Connection,
    day: &str,
    service: &str,
    token: &[u8],
    at_ms: i64,
) -> Result<bool> {
    let n = conn.execute(
        "UPDATE blocks SET status = 'stamped', timestamp_token = ?2, timestamp_service = ?3, timestamped_at = ?4
          WHERE day = ?1 AND status = 'sealed'",
        params![day, token, service, at_ms],
    )?;
    Ok(n == 1)
}

/// Submit to calendars (06 §4.3 step 1): append a 16-byte nonce, SHA-256, POST to up to four
/// calendars; at least two must answer with a timestamp that leads to a pending attestation of
/// that calendar.
pub fn submit_ots(net: &dyn Net, digest: &Hash) -> std::result::Result<DetachedFile, String> {
    use rand::RngCore;
    let mut nonce = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut nonce);
    let append = Op::Append(nonce.to_vec());
    let m1 = append.apply(digest);
    let commitment = Op::Sha256.apply(&m1);
    let mut branches = Vec::new();
    let mut errors = Vec::new();
    for cal in CALENDARS {
        match net.post(
            &format!("{cal}/digest"),
            "application/octet-stream",
            "application/vnd.opentimestamps.v1",
            &commitment,
        ) {
            Ok((200, body)) => match parse_calendar_reply(&commitment, &body, cal) {
                Ok(t) => branches.push(t),
                Err(e) => errors.push(format!("{cal}: {e}")),
            },
            Ok((code, _)) => errors.push(format!("{cal}: HTTP {code}")),
            Err(e) => errors.push(format!("{cal}: {e}")),
        }
    }
    if branches.len() < 2 {
        return Err(format!(
            "fewer than two calendars answered ({})",
            errors.join("; ")
        ));
    }
    let commit_node = Timestamp {
        msg: commitment.clone(),
        attestations: vec![],
        ops: branches.into_iter().flat_map(|t| t.ops).collect(),
    };
    // merge branches that start with the same op (identical prefix): keep them as a fork
    let mid = Timestamp {
        msg: m1,
        attestations: vec![],
        ops: vec![(Op::Sha256, commit_node)],
    };
    Ok(DetachedFile {
        digest: *digest,
        timestamp: Timestamp {
            msg: digest.to_vec(),
            attestations: vec![],
            ops: vec![(append, mid)],
        },
    })
}

/// A calendar reply is a timestamp starting at the commitment; it must only end in a pending
/// attestation of the asked calendar (or Bitcoin).
fn parse_calendar_reply(
    commitment: &[u8],
    body: &[u8],
    cal: &str,
) -> std::result::Result<Timestamp, String> {
    let t = ots::parse_timestamp(commitment, body).map_err(|e| e.to_string())?;
    let host = cal.trim_start_matches("https://");
    let atts = t.all_attestations();
    if atts.is_empty() {
        return Err("no attestation".into());
    }
    for (_, a) in &atts {
        match a {
            Attestation::Pending { uri }
                if uri.contains(host) || host.contains(uri.trim_start_matches("https://")) => {}
            Attestation::Bitcoin { .. } => {}
            _ => return Err("attestation does not belong to this calendar".into()),
        }
    }
    Ok(t)
}

/// Bitcoin header sources for upgrades (06 §4.3 step 3).
pub trait Headers {
    /// 80-byte header of a block height, agreed by two sources; and the current tip.
    fn header(&self, height: u64) -> std::result::Result<(Vec<u8>, u64), String>;
}

/// Upgrade pending `OpenTimestamps` stamps (06 §4.3 step 2–3).
pub fn upgrade_ots(
    conn: &Connection,
    net: &dyn Net,
    headers: &dyn Headers,
    clock: &dyn Clock,
) -> Result<Vec<String>> {
    let rows: Vec<(String, String, Vec<u8>)> = {
        let mut st = conn.prepare("SELECT id, day, token FROM block_timestamps WHERE service = 'opentimestamps' AND status = 'pending'")?;
        let r = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        r.collect::<std::result::Result<_, _>>()?
    };
    let mut done = Vec::new();
    for (id, day, token) in rows {
        let Ok(mut f) = DetachedFile::parse(&token) else {
            continue;
        };
        let changed = upgrade_tree(&mut f.timestamp, net);
        let bitcoin = f
            .timestamp
            .all_attestations()
            .into_iter()
            .find_map(|(m, a)| match a {
                Attestation::Bitcoin { height } => Some((m, height)),
                _ => None,
            });
        if let Some((msg, height)) = bitcoin {
            let Ok((hdr, tip)) = headers.header(height) else {
                continue;
            };
            let Ok(h) = ots::parse_header(&hdr) else {
                continue;
            };
            if h.merkle_root.as_slice() != msg.as_slice() || !h.pow_ok || tip < height + 5 {
                continue;
            }
            let attested = (i64::from(h.time) + 7200) * 1000;
            let bytes = f.serialize();
            conn.execute(
                "UPDATE block_timestamps SET status = 'confirmed', token = ?2, confirmed_at = ?3, attested_time = ?4,
                   bitcoin_height = ?5, bitcoin_block_hash = ?6, bitcoin_header = ?7 WHERE id = ?1",
                params![id, bytes, clock.now_ms(), attested, i64::try_from(height).unwrap_or(0), h.hash_hex, hdr],
            )?;
            mark_stamped(conn, &day, "opentimestamps", &bytes, attested)?;
            done.push(day);
        } else if changed {
            conn.execute(
                "UPDATE block_timestamps SET token = ?2, attempts = attempts + 1 WHERE id = ?1",
                params![id, f.serialize()],
            )?;
        }
    }
    Ok(done)
}

fn upgrade_tree(t: &mut Timestamp, net: &dyn Net) -> bool {
    let mut changed = false;
    let pending: Vec<String> = t
        .attestations
        .iter()
        .filter_map(|a| match a {
            Attestation::Pending { uri } => Some(uri.clone()),
            _ => None,
        })
        .collect();
    for uri in pending {
        let url = format!(
            "{}/timestamp/{}",
            uri.trim_end_matches('/'),
            hex::encode(&t.msg)
        );
        if let Ok((200, body)) = net.get(&url, "application/vnd.opentimestamps.v1") {
            if let Ok(up) = parse_calendar_reply(&t.msg, &body, &uri) {
                t.ops.extend(up.ops);
                t.attestations.extend(
                    up.attestations
                        .into_iter()
                        .filter(|a| !matches!(a, Attestation::Pending { .. })),
                );
                changed = true;
            }
        }
    }
    for (_, c) in &mut t.ops {
        changed |= upgrade_tree(c, net);
    }
    changed
}
