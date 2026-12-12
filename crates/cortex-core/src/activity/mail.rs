//! E-mail as an activity source (17 A): Apple Mail's local `.emlx` files and mbox exports (Gmail,
//! Outlook). Mail the person sent is theirs (`human`, in full); received mail is `quoted` and keeps
//! only subject, sender and time unless the switch for received bodies is on. Mails of one subject
//! form one thread. A mail with a DKIM signature is kept as it came (its exact bytes) in the
//! record's witness folder and becomes a `dkim` witness, checked against the key archived for its
//! domain and selector (17 B1).
#![allow(
    clippy::format_push_string,
    clippy::type_complexity,
    clippy::too_many_lines,
    clippy::case_sensitive_file_extension_comparisons,
    clippy::doc_markdown,
    reason = "SQL rows read into tuples, texts built up from parts, file names compared as written"
)]

use crate::error::{Error, Result};
use crate::ingest::{store_batch, Capture, NormConversation, NormMessage};
use crate::ledger::Ledger;
use base64::Engine as _;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// One mail.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Mail {
    /// `Message-ID` (or a hash of the bytes).
    pub id: String,
    /// Sender address, lower case.
    pub from: String,
    /// Sender name.
    pub from_name: String,
    /// Recipients' addresses.
    pub to: Vec<String>,
    /// Subject, decoded.
    pub subject: String,
    /// Date, ms.
    pub at: Option<i64>,
    /// The plain text body.
    pub body: String,
    /// Carries a DKIM signature.
    pub dkim: bool,
    /// The exact bytes.
    #[serde(skip)]
    pub raw: Vec<u8>,
}

fn decode_qp(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'=' {
            if b.get(i + 1) == Some(&b'\r') && b.get(i + 2) == Some(&b'\n') {
                i += 3;
                continue;
            }
            if b.get(i + 1) == Some(&b'\n') {
                i += 2;
                continue;
            }
            if let Some(h) = s
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
            {
                out.push(h);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

/// RFC 2047 encoded words (`=?UTF-8?Q?…?=`, `=?utf-8?B?…?=`).
#[must_use]
pub fn decode_words(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("=?") {
        let (before, after) = rest.split_at(i);
        let parts: Vec<&str> = after[2..].splitn(3, '?').collect();
        let Some(end) = parts.get(2).and_then(|p| p.find("?=")) else {
            break;
        };
        if !before.trim().is_empty() || out.is_empty() {
            out.push_str(before);
        }
        let text = &parts[2][..end];
        let bytes = match parts[1].to_ascii_uppercase().as_str() {
            "B" => base64::engine::general_purpose::STANDARD
                .decode(text.trim())
                .unwrap_or_default(),
            _ => decode_qp(&text.replace('_', " ")),
        };
        out.push_str(&String::from_utf8_lossy(&bytes));
        rest = &parts[2][end + 2..];
    }
    out.push_str(rest);
    out
}

fn address(v: &str) -> (String, String) {
    let v = decode_words(v.trim());
    if let (Some(a), Some(b)) = (v.rfind('<'), v.rfind('>')) {
        if a < b {
            let name = v[..a].trim().trim_matches('"').to_string();
            return (v[a + 1..b].trim().to_lowercase(), name);
        }
    }
    (v.trim().to_lowercase(), String::new())
}

fn headers(head: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in head.lines() {
        if line.starts_with([' ', '\t']) {
            if let Some(l) = out.last_mut() {
                l.1.push(' ');
                l.1.push_str(line.trim());
            }
        } else if let Some((n, v)) = line.split_once(':') {
            out.push((n.trim().to_lowercase(), v.trim().to_string()));
        }
    }
    out
}

fn get<'a>(h: &'a [(String, String)], name: &str) -> Option<&'a str> {
    h.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
}

fn param(v: &str, name: &str) -> Option<String> {
    v.split(';').skip(1).find_map(|p| {
        let (k, val) = p.split_once('=')?;
        (k.trim().eq_ignore_ascii_case(name)).then(|| val.trim().trim_matches('"').to_string())
    })
}

/// The plain text of a (possibly multipart) body.
fn text_of(h: &[(String, String)], body: &str) -> String {
    let ct = get(h, "content-type").unwrap_or("text/plain");
    if ct.to_lowercase().starts_with("multipart/") {
        let Some(b) = param(ct, "boundary") else {
            return String::new();
        };
        let delim = format!("--{b}");
        let mut html = None;
        for part in body.split(&delim).skip(1) {
            if part.starts_with("--") {
                break;
            }
            let part = part.trim_start_matches(['\r', '\n']);
            let (ph, pb) = part
                .split_once("\r\n\r\n")
                .or_else(|| part.split_once("\n\n"))
                .unwrap_or((part, ""));
            let ph = headers(ph);
            let pct = get(&ph, "content-type")
                .unwrap_or("text/plain")
                .to_lowercase();
            if pct.starts_with("text/plain") || pct.starts_with("multipart/") {
                let t = text_of(&ph, pb);
                if !t.trim().is_empty() {
                    return t;
                }
            } else if pct.starts_with("text/html") && html.is_none() {
                html = Some(text_of(&ph, pb));
            }
        }
        return html.unwrap_or_default();
    }
    let enc = get(h, "content-transfer-encoding")
        .unwrap_or("")
        .to_lowercase();
    let bytes = match enc.as_str() {
        "quoted-printable" => decode_qp(body),
        "base64" => base64::engine::general_purpose::STANDARD
            .decode(body.split_whitespace().collect::<String>())
            .unwrap_or_default(),
        _ => body.as_bytes().to_vec(),
    };
    let t = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
    if ct.to_lowercase().starts_with("text/html") {
        // tags out, nothing else: a received HTML mail is rarely kept in full anyway
        let mut s = String::new();
        let mut inside = false;
        for c in t.chars() {
            match c {
                '<' => inside = true,
                '>' => inside = false,
                c if !inside => s.push(c),
                _ => {}
            }
        }
        return s.trim().to_string();
    }
    t.trim().to_string()
}

/// Read one RFC 5322 message.
#[must_use]
pub fn parse(raw: &[u8]) -> Mail {
    let text = String::from_utf8_lossy(raw);
    let (head, body) = text
        .split_once("\r\n\r\n")
        .or_else(|| text.split_once("\n\n"))
        .unwrap_or((&text, ""));
    let h = headers(head);
    let (from, from_name) = address(get(&h, "from").unwrap_or(""));
    let to = get(&h, "to")
        .unwrap_or("")
        .split(',')
        .map(|a| address(a).0)
        .filter(|a| !a.is_empty())
        .collect();
    let at = get(&h, "date").and_then(|d| {
        jiff::fmt::rfc2822::parse(d.trim())
            .ok()
            .map(|z| z.timestamp().as_millisecond())
    });
    let id = get(&h, "message-id").map_or_else(
        || hex::encode(Sha256::digest(raw)),
        |m| m.trim().trim_matches(['<', '>']).to_string(),
    );
    Mail {
        id,
        from,
        from_name,
        to,
        subject: decode_words(get(&h, "subject").unwrap_or("")),
        at,
        body: text_of(&h, body),
        dkim: h.iter().any(|(n, _)| n == "dkim-signature"),
        raw: raw.to_vec(),
    }
}

/// The message inside an Apple Mail `.emlx` file (a byte count, the message, a property list).
#[must_use]
pub fn emlx(file: &[u8]) -> Option<&[u8]> {
    let nl = file.iter().position(|b| *b == b'\n')?;
    let n: usize = std::str::from_utf8(&file[..nl]).ok()?.trim().parse().ok()?;
    file.get(nl + 1..nl + 1 + n)
}

/// The messages of an mbox file (`From ` lines between them; `>From ` unescaped).
#[must_use]
pub fn mbox(file: &[u8]) -> Vec<Vec<u8>> {
    let text = String::from_utf8_lossy(file);
    let mut out = Vec::new();
    let mut cur: Option<String> = None;
    let mut prev_blank = true;
    for line in text.split_inclusive('\n') {
        if line.starts_with("From ") && prev_blank {
            if let Some(m) = cur.take() {
                out.push(m.trim_end_matches('\n').to_string().into_bytes());
            }
            cur = Some(String::new());
        } else if let Some(m) = cur.as_mut() {
            let l = line
                .strip_prefix('>')
                .filter(|l| l.trim_start_matches('>').starts_with("From "))
                .unwrap_or(line);
            m.push_str(l);
        }
        prev_blank = line.trim().is_empty();
    }
    if let Some(m) = cur {
        out.push(m.trim_end_matches('\n').to_string().into_bytes());
    }
    out
}

/// Every message in a file: `.emlx`, `.eml` or mbox.
pub fn read_file(path: &Path) -> Result<Vec<Vec<u8>>> {
    let bytes = std::fs::read(path)?;
    let name = path.to_string_lossy().to_lowercase();
    if name.ends_with(".emlx") {
        return Ok(emlx(&bytes).map(|m| vec![m.to_vec()]).unwrap_or_default());
    }
    if name.ends_with(".eml") {
        return Ok(vec![bytes]);
    }
    Ok(mbox(&bytes))
}

fn thread_key(subject: &str) -> String {
    let mut s = subject.trim().to_lowercase();
    loop {
        let t = s
            .strip_prefix("re:")
            .or_else(|| s.strip_prefix("aw:"))
            .or_else(|| s.strip_prefix("fwd:"))
            .or_else(|| s.strip_prefix("fw:"))
            .or_else(|| s.strip_prefix("wg:"))
            .map(|x| x.trim().to_string());
        match t {
            Some(t) => s = t,
            None => break,
        }
    }
    s
}

/// What an import did.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct MailStats {
    /// Messages read.
    pub messages: usize,
    /// Sent by the person.
    pub sent: usize,
    /// Received.
    pub received: usize,
    /// New records.
    pub new: u64,
    /// DKIM witnesses written.
    pub dkim: usize,
}

/// Options of a mail import.
#[derive(Debug, Clone)]
pub struct MailImport<'a> {
    /// The mailbox folder or file the person chose (the source's path).
    pub mailbox: &'a Path,
    /// Files to read in it.
    pub files: &'a [PathBuf],
    /// The person's own addresses.
    pub own: &'a [String],
    /// Keep the body of received mail.
    pub received_body: bool,
    /// Folder for the exact bytes of signed mails (the record's witness folder).
    pub archive: Option<&'a Path>,
}

/// Import mails. Must run in a write transaction.
pub fn import(conn: &Connection, ledger: &Ledger<'_>, opt: &MailImport<'_>) -> Result<MailStats> {
    let mut raws = Vec::new();
    for f in opt.files {
        raws.extend(read_file(f)?);
    }
    let mb = opt.mailbox.to_string_lossy().into_owned();
    import_raw(conn, ledger, &mb, &raws, opt)
}

/// Import mails already read (files or an IMAP mailbox): `mb` names the mailbox (the source's
/// path; never a password). Must run in a write transaction.
pub fn import_raw(
    conn: &Connection,
    ledger: &Ledger<'_>,
    mb: &str,
    raws: &[Vec<u8>],
    opt: &MailImport<'_>,
) -> Result<MailStats> {
    if !super::enabled(conn, "email")? {
        return Err(Error::Invalid("the e-mail source is off".into()));
    }
    let now = ledger.clock.now_ms();
    let source = crate::record::ensure_source(conn, "email", "E-mail", Some(mb), now)?;
    let mut stats = MailStats::default();
    let mut threads: BTreeMap<String, (String, Vec<(NormMessage, Mail)>)> = BTreeMap::new();
    for raw in raws {
        let m = parse(raw);
        stats.messages += 1;
        let sent = opt.own.iter().any(|o| o.eq_ignore_ascii_case(&m.from));
        let mut text = format!("Subject: {}\n", m.subject);
        let msg = if sent {
            stats.sent += 1;
            text.push_str(&format!("To: {}\n\n{}", m.to.join(", "), m.body));
            NormMessage {
                external_id: m.id.clone(),
                speaker: "user".into(),
                author: "human".into(),
                claimed_at_ms: m.at,
                text,
                meta: json!({"mail": {"direction": "sent", "to": m.to.len()}}),
                ..NormMessage::default()
            }
        } else {
            stats.received += 1;
            text.push_str(&format!("From: {} <{}>", m.from_name, m.from));
            if opt.received_body {
                text.push_str("\n\n");
                text.push_str(&m.body);
            }
            NormMessage {
                external_id: m.id.clone(),
                speaker: "other".into(),
                author: "quoted".into(),
                display_name: Some(if m.from_name.is_empty() {
                    m.from.clone()
                } else {
                    m.from_name.clone()
                }),
                claimed_at_ms: m.at,
                text,
                meta: json!({"mail": {"direction": "received", "body": opt.received_body}}),
                ..NormMessage::default()
            }
        };
        threads
            .entry(thread_key(&m.subject))
            .or_insert_with(|| (m.subject.clone(), Vec::new()))
            .1
            .push((msg, m));
    }
    for (key, (subject, items)) in &threads {
        let thread = NormConversation {
            external_id: format!(
                "thread:{}",
                hex::encode(&Sha256::digest(format!("{mb}\n{key}").as_bytes())[..12])
            ),
            title: Some(if subject.is_empty() {
                "(no subject)".into()
            } else {
                subject.clone()
            }),
            meta: json!({"mailbox": mb}),
            ..NormConversation::default()
        };
        let msgs: Vec<NormMessage> = items.iter().map(|(n, _)| n.clone()).collect();
        let s = store_batch(
            conn,
            ledger,
            &source,
            "email",
            "email",
            &thread,
            &msgs,
            Capture::Import,
        )?;
        stats.new += s.new;
        for (_, m) in items.iter().filter(|(_, m)| m.dkim) {
            let seq: Option<i64> = conn
                .query_row(
                    "SELECT ledger_seq FROM records WHERE source_id = ?1 AND external_id = ?2 AND ledger_seq IS NOT NULL",
                    params![source, format!("{}#0", m.id)],
                    |r| r.get(0),
                )
                .optional()?;
            let Some(seq) = seq else { continue };
            let sha = hex::encode(Sha256::digest(&m.raw));
            let evidence = if let Some(dir) = opt.archive {
                std::fs::create_dir_all(dir)?;
                let p = dir.join(format!("{sha}.eml"));
                if !p.exists() {
                    std::fs::write(&p, &m.raw)?;
                }
                p.to_string_lossy().into_owned()
            } else {
                format!("sha256:{sha}")
            };
            let (valid, details) = check_raw(conn, &m.raw)?;
            if super::super::witness::add(conn, seq, "dkim", &evidence, valid, &details, now)? {
                stats.dkim += 1;
            }
        }
    }
    conn.execute(
        "UPDATE sources SET last_import_at = ?2, imported_at = coalesce(imported_at, ?2) WHERE id = ?1",
        params![source, now],
    )?;
    Ok(stats)
}

/// Check a mail's DKIM signature with the newest archived key of its domain and selector:
/// `(Some(1), …)` valid, `(Some(0), …)` invalid, `(None, …)` no key archived yet.
pub fn check_raw(conn: &Connection, raw: &[u8]) -> Result<(Option<i64>, serde_json::Value)> {
    let Some((d, s)) = cortex_verify::witness::dkim::domain_selector(raw) else {
        return Ok((Some(0), json!({"error": "no readable DKIM-Signature"})));
    };
    let key: Option<String> = conn
        .query_row(
            "SELECT txt FROM dkim_keys WHERE domain = ?1 AND selector = ?2 ORDER BY fetched_at DESC LIMIT 1",
            params![d, s],
            |r| r.get(0),
        )
        .optional()?;
    let Some(key) = key else {
        return Ok((
            None,
            json!({"domain": d, "selector": s, "note": "key not archived yet"}),
        ));
    };
    Ok(match cortex_verify::witness::dkim::verify(raw, &key) {
        Ok(()) => (Some(1), json!({"domain": d, "selector": s})),
        Err(e) => (
            Some(0),
            json!({"domain": d, "selector": s, "error": e.to_string()}),
        ),
    })
}

/// Archive a DKIM key record (as fetched at import time).
pub fn archive_key(
    conn: &Connection,
    domain: &str,
    selector: &str,
    txt: &str,
    now: i64,
) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO dkim_keys(domain, selector, txt, fetched_at) VALUES (?1, ?2, ?3, ?4)",
        params![domain, selector, txt, now],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_words_multipart_and_containers() {
        assert_eq!(decode_words("=?UTF-8?Q?Gr=C3=BCezi_Lena?="), "Grüezi Lena");
        assert_eq!(decode_words("Re: =?utf-8?B?w5xiZXI=?= it"), "Re: Über it");
        let m = parse(b"From: \"Ann K\" <Ann@Other.example>\nTo: lena@test.example, b@c.d\nSubject: Re: Print\nDate: Tue, 1 Dec 2026 10:00:00 +0100\nMessage-ID: <abc@x>\nContent-Type: multipart/alternative; boundary=\"zz\"\n\n--zz\nContent-Type: text/plain; charset=utf-8\nContent-Transfer-Encoding: quoted-printable\n\nHello =E2=80=94 4000 copies\n--zz\nContent-Type: text/html\n\n<p>Hello</p>\n--zz--\n");
        assert_eq!(
            (m.from.as_str(), m.from_name.as_str()),
            ("ann@other.example", "Ann K")
        );
        assert_eq!(m.to, ["lena@test.example", "b@c.d"]);
        assert_eq!(m.body, "Hello — 4000 copies");
        assert_eq!(m.id, "abc@x");
        assert_eq!(m.at, Some(1_796_115_600_000));
        assert_eq!(thread_key("Re: AW: Print"), "print");
        let e = b"23\nSubject: x\n\nhello body\n<?xml version=\"1.0\"?><plist/>";
        assert_eq!(emlx(e), Some(&b"Subject: x\n\nhello body\n"[..]));
        let mb = b"From a@b Tue Dec  1 10:00:00 2026\nSubject: one\n\n>From here\n\nFrom c@d Tue Dec  1 11:00:00 2026\nSubject: two\n\nbody\n";
        let msgs = mbox(mb);
        assert_eq!(msgs.len(), 2);
        assert!(String::from_utf8_lossy(&msgs[0]).contains("\nFrom here"));
    }
}
