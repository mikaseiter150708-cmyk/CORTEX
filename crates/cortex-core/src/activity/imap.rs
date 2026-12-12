//! IMAP as a way into the e-mail source (17 A): read only. The client opens the mailbox with
//! `EXAMINE` (the server keeps it read-only), fetches with `BODY.PEEK[]` (no `\Seen` flag is set)
//! and sends nothing that changes the mailbox — no `STORE`, `COPY`, `MOVE`, `EXPUNGE` or `APPEND`.
//! The password lives in the macOS keychain (service `app.cortex.imap`, account `user@host`); the
//! record keeps only host, port, user and mailbox. What arrives goes through the same import as
//! Apple Mail and mbox files (`mail::import_raw`): sent = human, received = quoted.
//!
//! The connection is TLS (port 993) with the Mozilla roots of `webpki-roots`. A plain connection
//! is allowed only to the loopback address — the fake server of the tests; there is no `STARTTLS`
//! downgrade path. Each run fetches the messages with a UID above the last one it saw (per mailbox
//! and `UIDVALIDITY`), at most `max` of them, newest last.
#![allow(
    clippy::doc_markdown,
    reason = "protocol words (EXAMINE, UIDVALIDITY) written as the RFC writes them"
)]

use crate::error::{Error, Result};
use crate::ledger::Ledger;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::io::{BufRead, BufReader, Read, Write};
use std::time::Duration;

/// Keychain service of IMAP passwords.
pub const KEYCHAIN_SERVICE: &str = "app.cortex.imap";

/// The commands this client ever sends (the read-only promise, checked by the tests).
pub const COMMANDS: [&str; 5] = ["LOGIN", "EXAMINE", "UID SEARCH", "UID FETCH", "LOGOUT"];

/// An IMAP account as the record keeps it (never the password).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// Server name.
    pub host: String,
    /// Port (993 for TLS).
    #[serde(default = "default_port")]
    pub port: u16,
    /// Login name.
    pub user: String,
    /// Mailbox to read (`INBOX`, `Sent`, …).
    #[serde(default = "default_mailbox")]
    pub mailbox: String,
}

fn default_port() -> u16 {
    993
}

fn default_mailbox() -> String {
    "INBOX".into()
}

impl Account {
    /// `user@host/mailbox`: the e-mail source's path in the record and the key of the UID mark.
    #[must_use]
    pub fn label(&self) -> String {
        format!("imap://{}@{}/{}", self.user, self.host, self.mailbox)
    }

    /// Loopback only: the fake server of the tests. Every other host needs TLS.
    #[must_use]
    pub fn loopback(&self) -> bool {
        matches!(self.host.as_str(), "127.0.0.1" | "localhost" | "::1")
    }
}

/// What one fetch brought.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Fetched {
    /// `UIDVALIDITY` of the mailbox.
    pub uidvalidity: u64,
    /// The messages' exact bytes, in UID order.
    pub messages: Vec<Vec<u8>>,
    /// The highest UID fetched (or the mark it started from).
    pub last_uid: u64,
    /// Messages above the mark that were left for the next run (`max` reached).
    pub left: usize,
}

fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        if c == '"' || c == '\\' {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

struct Session<S: Read + Write> {
    io: BufReader<S>,
    tag: u32,
}

impl<S: Read + Write> Session<S> {
    fn line(&mut self) -> Result<Vec<u8>> {
        let mut buf = Vec::new();
        let n = self.io.read_until(b'\n', &mut buf)?;
        if n == 0 {
            return Err(Error::Invalid(
                "the IMAP server closed the connection".into(),
            ));
        }
        Ok(buf)
    }

    /// Send one tagged command; return the untagged lines (with their literals attached) until
    /// the tagged answer, or the server's own words when it says NO / BAD.
    fn run(&mut self, cmd: &str) -> Result<Vec<(String, Vec<u8>)>> {
        debug_assert!(COMMANDS.iter().any(|c| cmd.starts_with(c)));
        self.tag += 1;
        let tag = format!("a{}", self.tag);
        self.io
            .get_mut()
            .write_all(format!("{tag} {cmd}\r\n").as_bytes())?;
        self.io.get_mut().flush()?;
        let mut out = Vec::new();
        loop {
            let raw = self.line()?;
            let text = String::from_utf8_lossy(&raw).trim_end().to_string();
            // a literal `{n}` at the end of the line: n bytes follow, then the rest of the line
            let mut literal = Vec::new();
            if let Some(n) = text
                .strip_suffix('}')
                .and_then(|t| t.rsplit_once('{'))
                .and_then(|(_, n)| n.parse::<usize>().ok())
            {
                if n > 64 * 1024 * 1024 {
                    return Err(Error::Invalid("an IMAP message larger than 64 MB".into()));
                }
                literal.resize(n, 0);
                self.io.read_exact(&mut literal)?;
                let _rest = self.line()?;
            }
            if let Some(rest) = text.strip_prefix(&format!("{tag} ")) {
                if rest.starts_with("OK") {
                    return Ok(out);
                }
                let said = rest
                    .trim_start_matches("NO")
                    .trim_start_matches("BAD")
                    .trim();
                return Err(Error::Invalid(format!("the IMAP server said: {said}")));
            }
            out.push((text, literal));
        }
    }
}

/// Read a mailbox over an open stream: log in, `EXAMINE`, the UIDs above `after`, fetch at most
/// `max` of them with `BODY.PEEK[]`, log out. `after` holds only within the same `UIDVALIDITY`.
pub fn fetch<S: Read + Write>(
    stream: S,
    account: &Account,
    password: &str,
    after: Option<(u64, u64)>,
    max: usize,
) -> Result<Fetched> {
    let mut s = Session {
        io: BufReader::new(stream),
        tag: 0,
    };
    let hello = String::from_utf8_lossy(&s.line()?).to_string();
    if !hello.starts_with("* OK") && !hello.starts_with("* PREAUTH") {
        return Err(Error::Invalid("the IMAP server did not greet".into()));
    }
    s.run(&format!(
        "LOGIN {} {}",
        quote(&account.user),
        quote(password)
    ))
    .map_err(|_| Error::Invalid("the IMAP server refused the login".into()))?;
    let mut uidvalidity = 0;
    for (l, _) in s.run(&format!("EXAMINE {}", quote(&account.mailbox)))? {
        if let Some(v) = l
            .split("[UIDVALIDITY ")
            .nth(1)
            .and_then(|r| r.split(']').next())
            .and_then(|n| n.trim().parse().ok())
        {
            uidvalidity = v;
        }
    }
    let from = match after {
        Some((v, last)) if v == uidvalidity => last,
        _ => 0,
    };
    let mut uids: Vec<u64> = Vec::new();
    for (l, _) in s.run(&format!("UID SEARCH UID {}:*", from + 1))? {
        if let Some(rest) = l.strip_prefix("* SEARCH") {
            uids.extend(
                rest.split_whitespace()
                    .filter_map(|n| n.parse::<u64>().ok()),
            );
        }
    }
    // `n:*` always names the highest UID, even when it is below n (RFC 3501 §6.4.8)
    uids.retain(|u| *u > from);
    uids.sort_unstable();
    uids.dedup();
    let left = uids.len().saturating_sub(max);
    uids.truncate(max);
    let mut out = Fetched {
        uidvalidity,
        messages: Vec::new(),
        last_uid: from,
        left,
    };
    for uid in uids {
        for (l, body) in s.run(&format!("UID FETCH {uid} (UID BODY.PEEK[])"))? {
            if l.contains("FETCH") && !body.is_empty() {
                out.messages.push(body);
            }
        }
        out.last_uid = out.last_uid.max(uid);
    }
    let _ = s.run("LOGOUT");
    Ok(out)
}

/// Open the connection: TLS with the Mozilla roots, or plain TCP to the loopback address.
pub fn connect_and_fetch(
    account: &Account,
    password: &str,
    after: Option<(u64, u64)>,
    max: usize,
) -> Result<Fetched> {
    use std::net::ToSocketAddrs;
    let addr = (account.host.as_str(), account.port)
        .to_socket_addrs()?
        .next()
        .ok_or_else(|| Error::Invalid(format!("unknown IMAP host {}", account.host)))?;
    let tcp = std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(15))?;
    tcp.set_read_timeout(Some(Duration::from_secs(60)))?;
    tcp.set_write_timeout(Some(Duration::from_secs(30)))?;
    if account.loopback() {
        return fetch(tcp, account, password, after, max);
    }
    let roots = rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    let config = rustls::ClientConfig::builder_with_provider(std::sync::Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|e| Error::Invalid(format!("TLS: {e}")))?
    .with_root_certificates(roots)
    .with_no_client_auth();
    let name = rustls::pki_types::ServerName::try_from(account.host.clone())
        .map_err(|e| Error::Invalid(format!("IMAP host {}: {e}", account.host)))?;
    let conn = rustls::ClientConnection::new(std::sync::Arc::new(config), name)
        .map_err(|e| Error::Invalid(format!("TLS: {e}")))?;
    fetch(
        rustls::StreamOwned::new(conn, tcp),
        account,
        password,
        after,
        max,
    )
}

/// The setting that keeps the account (no password).
pub const SETTING: &str = "activity.imap.account";

fn mark_key(account: &Account) -> String {
    format!("activity.imap.mark.{}", account.label())
}

/// The account the person set up, if any.
pub fn account(conn: &Connection) -> Result<Option<Account>> {
    Ok(crate::db::get_setting(conn, SETTING)?.and_then(|v| serde_json::from_value(v).ok()))
}

/// Keep the account (host, port, user, mailbox). Must run in a write transaction.
pub fn set_account(conn: &Connection, a: &Account, now: i64) -> Result<()> {
    if a.host.trim().is_empty() || a.user.trim().is_empty() {
        return Err(Error::Invalid("host and user are needed".into()));
    }
    crate::db::set_setting(conn, SETTING, &json!(a), now)
}

/// The UID mark of an account: `(UIDVALIDITY, last UID)`.
pub fn mark(conn: &Connection, a: &Account) -> Result<Option<(u64, u64)>> {
    Ok(crate::db::get_setting(conn, &mark_key(a))?
        .and_then(|v| Some((v["uidvalidity"].as_u64()?, v["last_uid"].as_u64()?))))
}

/// What an IMAP import did.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ImapStats {
    /// The import's numbers (sent, received, new records, DKIM witnesses).
    pub mail: super::mail::MailStats,
    /// Messages above the mark left for the next run.
    pub left: usize,
    /// The highest UID read.
    pub last_uid: u64,
}

/// Store what a fetch brought and move the mark. Must run in a write transaction (the network
/// part, `connect_and_fetch`, runs before it, outside the transaction).
pub fn store(
    conn: &Connection,
    ledger: &Ledger<'_>,
    a: &Account,
    got: &Fetched,
    opt: &super::mail::MailImport<'_>,
) -> Result<ImapStats> {
    let mail = super::mail::import_raw(conn, ledger, &a.label(), &got.messages, opt)?;
    crate::db::set_setting(
        conn,
        &mark_key(a),
        &json!({"uidvalidity": got.uidvalidity, "last_uid": got.last_uid}),
        ledger.clock.now_ms(),
    )?;
    Ok(ImapStats {
        mail,
        left: got.left,
        last_uid: got.last_uid,
    })
}

/// Keychain account name of an IMAP account.
#[must_use]
pub fn keychain_account(a: &Account) -> String {
    format!("{}@{}", a.user, a.host)
}

/// Keep the password in the keychain (never in the record).
#[cfg(target_os = "macos")]
pub fn set_password(a: &Account, password: &str) -> Result<()> {
    security_framework::passwords::set_generic_password(
        KEYCHAIN_SERVICE,
        &keychain_account(a),
        password.as_bytes(),
    )
    .map_err(|e| Error::Invalid(format!("keychain: {e}")))
}

/// The password from the keychain.
#[cfg(target_os = "macos")]
pub fn password(a: &Account) -> Result<String> {
    let b =
        security_framework::passwords::get_generic_password(KEYCHAIN_SERVICE, &keychain_account(a))
            .map_err(|_| Error::Invalid("no IMAP password in the keychain yet".into()))?;
    String::from_utf8(b).map_err(|_| Error::Invalid("the IMAP password is not text".into()))
}

/// Windows (D-104): the password lives in Credential Manager (never in the record).
#[cfg(windows)]
pub fn set_password(a: &Account, password: &str) -> Result<()> {
    cortex_sys::win::cred_write(
        &format!("{KEYCHAIN_SERVICE}:{}", keychain_account(a)),
        cortex_sys::win::CRED_USER,
        password.as_bytes(),
    )
    .map_err(|e| Error::Invalid(format!("Credential Manager: {e}")))
}

/// Windows: the password from Credential Manager.
#[cfg(windows)]
pub fn password(a: &Account) -> Result<String> {
    let b = cortex_sys::win::cred_read(&format!("{KEYCHAIN_SERVICE}:{}", keychain_account(a)))
        .ok()
        .flatten()
        .ok_or_else(|| Error::Invalid("no IMAP password in Credential Manager yet".into()))?;
    String::from_utf8(b).map_err(|_| Error::Invalid("the IMAP password is not text".into()))
}

/// Keep the password in the keychain (never in the record).
#[cfg(not(any(target_os = "macos", windows)))]
pub fn set_password(_a: &Account, _password: &str) -> Result<()> {
    Err(Error::Invalid("the keychain exists on macOS only".into()))
}

/// The password from the keychain.
#[cfg(not(any(target_os = "macos", windows)))]
pub fn password(_a: &Account) -> Result<String> {
    Err(Error::Invalid("the keychain exists on macOS only".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_and_labels() {
        assert_eq!(quote(r#"a"b\c"#), r#""a\"b\\c""#);
        let a = Account {
            host: "127.0.0.1".into(),
            port: 1143,
            user: "lena".into(),
            mailbox: "INBOX".into(),
        };
        assert!(a.loopback());
        assert_eq!(a.label(), "imap://lena@127.0.0.1/INBOX");
        assert_eq!(keychain_account(&a), "lena@127.0.0.1");
    }
}
