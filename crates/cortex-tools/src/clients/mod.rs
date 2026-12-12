//! Who is the client (07 §2.2): known clients, the process chain of a stdio bridge, the
//! fingerprint an approval is bound to, the profile row in `agent_clients`, and the per-client
//! tokens of HTTP clients (§2.2.3).

pub mod config;

use crate::error::{ToolError, ToolResult};
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};

const KNOWN: &str = include_str!("known_clients.toml");

/// A known client from `known_clients.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    /// Slug.
    pub slug: String,
    /// Display name.
    pub display_name: String,
    /// Where passages go.
    pub vendor: String,
    /// `clientInfo.name` values.
    pub names: Vec<String>,
    /// Program names.
    pub exe: Vec<String>,
    /// Path markers: a program path or one of its first arguments containing one of them is this
    /// client (installs whose program has no telling name, `node` clients; spec 23 §2).
    pub paths: Vec<String>,
    /// `cloud` | `local` | `unknown`.
    pub locality: String,
    /// May control the window by default.
    pub ui_control: bool,
    /// A good first question ("Copy a Question", §2.3).
    pub question: String,
}

/// Every known client.
#[must_use]
pub fn known() -> Vec<Known> {
    let Ok(doc) = KNOWN.parse::<toml_edit::DocumentMut>() else {
        return Vec::new();
    };
    let Some(arr) = doc.get("client").and_then(|c| c.as_array_of_tables()) else {
        return Vec::new();
    };
    let s =
        |t: &toml_edit::Table, k: &str| t.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let list = |t: &toml_edit::Table, k: &str| -> Vec<String> {
        t.get(k)
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    arr.iter()
        .map(|t| Known {
            slug: s(t, "slug"),
            display_name: s(t, "display_name"),
            vendor: s(t, "vendor"),
            names: list(t, "names"),
            exe: list(t, "exe"),
            paths: list(t, "paths"),
            locality: s(t, "locality"),
            ui_control: t
                .get("ui_control")
                .and_then(toml_edit::Item::as_bool)
                .unwrap_or(false),
            question: s(t, "question"),
        })
        .collect()
}

/// A known client by slug.
#[must_use]
pub fn known_by_slug(slug: &str) -> Option<Known> {
    let base = slug.split('#').next().unwrap_or(slug);
    known().into_iter().find(|k| k.slug == base)
}

/// Looks at the processes of this Mac (behind a trait: tests use a fake).
pub trait Inspector: Send + Sync {
    /// Program path of a process.
    fn exe(&self, pid: i32) -> Option<String>;
    /// Parent process.
    fn parent(&self, pid: i32) -> Option<i32>;
    /// Code signature of a program: (team id, signing identifier).
    fn signature(&self, path: &str) -> Option<(String, String)>;
}

/// What the door knows about a connecting client.
#[derive(Debug, Clone, Default)]
pub struct Hello {
    /// `clientInfo.name`.
    pub name: Option<String>,
    /// `clientInfo.version`.
    pub version: Option<String>,
    /// `--client <slug>` of the bridge.
    pub hint: Option<String>,
    /// Pid of the bridge's parent (stdio only).
    pub peer_pid: Option<i32>,
    /// Client bound by an HTTP token (overrides every other sign).
    pub token_client: Option<String>,
    /// `stdio` | `http`.
    pub transport: String,
    /// The client the service itself found in the bridge's process tree (spec 23 §2, §3 rule 7):
    /// a known agent or "Scripts". It beats every sign the client gives about itself.
    pub detected: Option<Identity>,
}

/// Program found in the process chain.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Program {
    /// Normalised path.
    pub path: String,
    /// Team id.
    pub team_id: String,
    /// Signing identifier.
    pub signing_id: String,
}

fn base_name(p: &str) -> &str {
    let name = p.rsplit('/').next().unwrap_or(p);
    name.strip_suffix(".app").unwrap_or(name)
}

/// Walk up to four levels from `pid` until a signed app bundle or a known CLI program is found
/// (07 §2.2.1 point 2). Node-based clients start the bridge from `node`.
pub fn program(insp: &dyn Inspector, pid: i32) -> Option<Program> {
    let known = known();
    let mut cur = pid;
    let mut first: Option<Program> = None;
    for _ in 0..5 {
        let path = insp.exe(cur)?;
        let name = base_name(&path).to_string();
        let sig = insp.signature(&path);
        let p = Program {
            path: path.clone(),
            team_id: sig.as_ref().map(|s| s.0.clone()).unwrap_or_default(),
            signing_id: sig.map(|s| s.1).unwrap_or_default(),
        };
        let bundle = path.contains(".app/Contents/MacOS/") && !p.team_id.is_empty();
        let cli = known.iter().any(|k| k.exe.iter().any(|e| e == &name));
        if bundle || cli {
            return Some(p);
        }
        if first.is_none() {
            first = Some(p);
        }
        match insp.parent(cur) {
            Some(pp) if pp > 1 && pp != cur => cur = pp,
            _ => break,
        }
    }
    first
}

/// The identity a door hands to the profile store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    /// Slug.
    pub slug: String,
    /// Display name.
    pub display_name: String,
    /// Vendor.
    pub vendor: Option<String>,
    /// Locality.
    pub locality: String,
    /// `SHA-256(slug ‖ team_id ‖ signing_id ‖ exe_path)`, hex.
    pub fingerprint: String,
    /// Default for `ui_control`.
    pub ui_control: bool,
}

/// The client of a script or an unknown program (D-069, spec 23 finding 9): one client per program
/// — "Script backup.sh", its path in the approval panel — never one shared bucket, and never a
/// catalogued agent's slug. `label` is what names it: the program's path, or the shell and the
/// script it runs.
#[must_use]
pub fn script_identity(label: &str) -> Identity {
    let hash = hex::encode(Sha256::digest(label.as_bytes()));
    let short = label
        .split_whitespace()
        .last()
        .map_or(label, |w| w.rsplit('/').next().unwrap_or(w));
    Identity {
        slug: format!("script-{}", &hash[..12]),
        display_name: format!("Script {}", short.chars().take(48).collect::<String>()),
        vendor: Some(format!(
            "the program {} on this Mac",
            label.chars().take(160).collect::<String>()
        )),
        locality: "unknown".into(),
        fingerprint: format!("local:script:{hash}"),
        ui_control: false,
    }
}

/// A script's MCP bridge: the client it says it is (`clientInfo.name`) is part of its name, so two
/// MCP clients started by the same program are two clients — still never a catalogued agent.
#[must_use]
pub fn script_for_client(script: &Identity, client_name: &str) -> Identity {
    let label = format!("{} · {}", script.fingerprint, client_name.trim());
    let mut id = script_identity(&label);
    id.display_name = format!(
        "{} ({})",
        client_name.trim().chars().take(40).collect::<String>(),
        script.display_name
    );
    id.vendor.clone_from(&script.vendor);
    id
}

fn sanitize(name: &str) -> String {
    let s: String = name
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let s = s.trim_matches('-').to_string();
    if s.is_empty() {
        "unknown".into()
    } else {
        s.chars().take(40).collect()
    }
}

/// Decide who the client is (07 §2.2.1): token, `clientInfo.name`, process chain, hint.
#[must_use]
pub fn identify(hello: &Hello, prog: Option<&Program>) -> Identity {
    let all = known();
    let by_slug = |s: &str| all.iter().find(|k| k.slug == s).cloned();
    let by_name = |n: &str| {
        let n = n.trim().to_lowercase();
        all.iter().find(|k| k.names.contains(&n)).cloned()
    };
    let by_exe = |p: &Program| {
        let name = base_name(&p.path).to_string();
        all.iter().find(|k| k.exe.contains(&name)).cloned()
    };
    let k = hello
        .token_client
        .as_deref()
        .and_then(by_slug)
        .or_else(|| hello.name.as_deref().and_then(by_name))
        .or_else(|| prog.and_then(by_exe))
        .or_else(|| hello.hint.as_deref().and_then(by_slug));
    let (slug, display, vendor, locality, ui) = match k {
        Some(k) => (
            k.slug,
            k.display_name,
            Some(k.vendor),
            k.locality,
            k.ui_control,
        ),
        None => {
            let raw = hello
                .token_client
                .clone()
                .or_else(|| hello.name.clone())
                .or_else(|| hello.hint.clone())
                .unwrap_or_else(|| "unknown".into());
            (
                sanitize(&raw),
                raw.trim().chars().take(60).collect(),
                None,
                "unknown".into(),
                false,
            )
        }
    };
    let p = prog.cloned().unwrap_or_default();
    let mut h = Sha256::new();
    for part in [
        slug.as_str(),
        p.team_id.as_str(),
        p.signing_id.as_str(),
        p.path.trim_end_matches('/'),
    ] {
        h.update(part.as_bytes());
        h.update([0u8]);
    }
    Identity {
        slug,
        display_name: display,
        vendor,
        locality,
        fingerprint: hex::encode(h.finalize()),
        ui_control: ui,
    }
}

/// A client profile (`agent_clients`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Client {
    /// `agt_…`
    pub id: String,
    /// Slug (`claude-code`, `claude-code#1a2b3c4d` for a new signature).
    pub slug: String,
    /// Display name.
    pub display_name: String,
    /// Vendor.
    pub vendor: Option<String>,
    /// `cloud` | `local` | `unknown`.
    pub locality: String,
    /// `unknown` | `pending` | `approved` | `denied` | `revoked`.
    pub approval: String,
    /// Fingerprint.
    pub fingerprint: Option<String>,
    /// May control the window.
    pub ui_control: bool,
    /// May use admin tools.
    pub admin: bool,
    /// May use outbound tools.
    pub outbound: bool,
    /// `compact` | `json`.
    pub text_mode: String,
}

impl Client {
    /// May this client see `local_only` spaces (spec 23 §3 rule 4)? Only the person's own
    /// profiles (`app`, `cli`, whose rights the service gives from the caller's class) and agents
    /// whose locality is `local` **in the catalog** — a row set to `local` by hand is not enough.
    #[must_use]
    pub fn verified_local(&self) -> bool {
        if self.locality != "local" {
            return false;
        }
        if matches!(self.slug.as_str(), "app" | "cli") {
            return true;
        }
        known_by_slug(&self.slug).is_some_and(|k| k.locality == "local")
    }

    /// Actor string for ledger entries and `created_by` (`agent:claude-code`).
    #[must_use]
    pub fn actor(&self) -> String {
        format!("agent:{}", self.slug)
    }
}

const COLS: &str = "id, slug, display_name, vendor, locality, approval, fingerprint, ui_control, admin, outbound, text_mode";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Client> {
    Ok(Client {
        id: r.get(0)?,
        slug: r.get(1)?,
        display_name: r.get(2)?,
        vendor: r.get(3)?,
        locality: r.get(4)?,
        approval: r.get(5)?,
        fingerprint: r.get(6)?,
        ui_control: r.get::<_, i64>(7)? == 1,
        admin: r.get::<_, i64>(8)? == 1,
        outbound: r.get::<_, i64>(9)? == 1,
        text_mode: r.get(10)?,
    })
}

/// A profile by id.
pub fn get(conn: &Connection, id: &str) -> ToolResult<Option<Client>> {
    Ok(conn
        .query_row(
            &format!("SELECT {COLS} FROM agent_clients WHERE id = ?1"),
            [id],
            row,
        )
        .optional()?)
}

/// A profile by slug.
pub fn by_slug(conn: &Connection, slug: &str) -> ToolResult<Option<Client>> {
    Ok(conn
        .query_row(
            &format!("SELECT {COLS} FROM agent_clients WHERE slug = ?1"),
            [slug],
            row,
        )
        .optional()?)
}

/// Every profile.
pub fn list(conn: &Connection) -> ToolResult<Vec<Client>> {
    let mut st = conn.prepare(&format!(
        "SELECT {COLS} FROM agent_clients ORDER BY first_seen"
    ))?;
    let rows = st.query_map([], row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Find or create the profile of an identity. An approval is bound to the fingerprint: a client
/// with the same slug but another fingerprint is a new client (`<slug>#<fp8>`, "(new signature)")
/// and needs its own approval (07 §2.2.1).
pub fn upsert(conn: &Connection, id: &Identity, kind: &str, now: i64) -> ToolResult<Client> {
    let mut slug = id.slug.clone();
    let mut display = id.display_name.clone();
    if let Some(c) = by_slug(conn, &slug)? {
        match &c.fingerprint {
            Some(fp) if *fp != id.fingerprint => {
                slug = format!("{}#{}", id.slug, &id.fingerprint[..8]);
                display = format!("{} (new signature)", id.display_name);
            }
            _ => {
                conn.execute(
                    "UPDATE agent_clients SET last_seen = ?2, fingerprint = COALESCE(fingerprint, ?3) WHERE id = ?1",
                    params![c.id, now, id.fingerprint],
                )?;
                return get(conn, &c.id)?.ok_or_else(|| ToolError::not_found(&c.id));
            }
        }
    }
    if let Some(c) = by_slug(conn, &slug)? {
        conn.execute(
            "UPDATE agent_clients SET last_seen = ?2 WHERE id = ?1",
            params![c.id, now],
        )?;
        return Ok(c);
    }
    let new = cortex_core::ids::new_id("agt");
    let kind = if matches!(
        kind,
        "mcp" | "hook" | "proxy" | "plugin" | "cli" | "app" | "extension"
    ) {
        kind
    } else {
        "mcp"
    };
    conn.execute(
        "INSERT INTO agent_clients(id, slug, display_name, vendor, kind, locality, fingerprint, ui_control, first_seen, last_seen)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
        params![new, slug, display, id.vendor, kind, id.locality, id.fingerprint, i64::from(id.ui_control), now],
    )?;
    get(conn, &new)?.ok_or_else(|| ToolError::not_found(&new))
}

/// Change the switches of a profile (Settings → AI agents).
pub fn set_flags(
    conn: &Connection,
    id: &str,
    ui_control: Option<bool>,
    admin: Option<bool>,
    outbound: Option<bool>,
    locality: Option<&str>,
    text_mode: Option<&str>,
) -> ToolResult<()> {
    let n = conn.execute(
        "UPDATE agent_clients SET ui_control = COALESCE(?2, ui_control), admin = COALESCE(?3, admin),
           outbound = COALESCE(?4, outbound), locality = COALESCE(?5, locality), text_mode = COALESCE(?6, text_mode)
         WHERE id = ?1",
        params![
            id,
            ui_control.map(i64::from),
            admin.map(i64::from),
            outbound.map(i64::from),
            locality,
            text_mode
        ],
    )?;
    if n == 0 {
        return Err(ToolError::not_found(id));
    }
    Ok(())
}

const CROCKFORD: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

fn base32(bytes: &[u8]) -> String {
    let mut out = String::new();
    let mut buf: u32 = 0;
    let mut bits = 0;
    for &b in bytes {
        buf = (buf << 8) | u32::from(b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(char::from(CROCKFORD[((buf >> bits) & 31) as usize]));
        }
    }
    if bits > 0 {
        out.push(char::from(CROCKFORD[((buf << (5 - bits)) & 31) as usize]));
    }
    out
}

fn token_hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

/// A new token for an HTTP client (07 §2.2.3): `ctx_` + 32 random bytes, Crockford base32, lower
/// case. Only its SHA-256 is stored.
pub fn issue_token(
    conn: &Connection,
    client_id: &str,
    label: &str,
    now: i64,
) -> ToolResult<String> {
    use rand::RngCore;
    let mut b = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut b);
    let t = format!("ctx_{}", base32(&b));
    conn.execute(
        "INSERT INTO agent_tokens(client_id, client_kind, label, token_hash, created_at) VALUES (?1, 'mcp_http', ?2, ?3, ?4)",
        params![client_id, label, token_hash(&t), now],
    )?;
    Ok(t)
}

/// The client a token belongs to (not revoked, not expired); marks it used.
pub fn check_token(conn: &Connection, token: &str, now: i64) -> ToolResult<Option<Client>> {
    if !token.starts_with("ctx_") {
        return Ok(None);
    }
    let hit: Option<(i64, Option<String>)> = conn
        .query_row(
            "SELECT id, client_id FROM agent_tokens WHERE token_hash = ?1 AND revoked_at IS NULL
               AND (expires_at IS NULL OR expires_at > ?2) AND client_kind = 'mcp_http'",
            params![token_hash(token), now],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((tid, Some(cid))) = hit else {
        return Ok(None);
    };
    conn.execute(
        "UPDATE agent_tokens SET last_used_at = ?2 WHERE id = ?1",
        params![tid, now],
    )?;
    get(conn, &cid)
}

/// Revoke every token of a client (Settings → Revoke; the old config stops working).
pub fn revoke_tokens(conn: &Connection, client_id: &str, now: i64) -> ToolResult<usize> {
    Ok(conn.execute(
        "UPDATE agent_tokens SET revoked_at = ?2 WHERE client_id = ?1 AND revoked_at IS NULL",
        params![client_id, now],
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_are_one_client_per_program_and_never_an_agent() {
        let a = script_identity("/bin/bash /Users/x/bin/backup.sh");
        let b = script_identity("/bin/bash /Users/x/bin/mail-sync.sh");
        assert_ne!(a.slug, b.slug);
        assert!(a.slug.starts_with("script-") && a.locality == "unknown" && !a.ui_control);
        assert_eq!(a.display_name, "Script backup.sh");
        assert!(a
            .vendor
            .as_deref()
            .is_some_and(|v| v.contains("/Users/x/bin/backup.sh")));
        assert!(known().iter().all(|k| k.slug != a.slug));
        // a script's MCP bridge: one client per program and per name it gives
        let c1 = script_for_client(&a, "claude-code");
        let c2 = script_for_client(&a, "my-tool");
        assert_ne!(c1.slug, c2.slug);
        assert!(c1.slug.starts_with("script-") && c1.slug != a.slug);
        assert!(c1.display_name.starts_with("claude-code (Script backup.sh"));
    }

    struct Fake;
    impl Inspector for Fake {
        fn exe(&self, pid: i32) -> Option<String> {
            Some(match pid {
                10 => "/opt/homebrew/bin/node".into(),
                9 => "/Users/x/.local/bin/claude".into(),
                _ => return None,
            })
        }
        fn parent(&self, pid: i32) -> Option<i32> {
            (pid == 10).then_some(9)
        }
        fn signature(&self, _path: &str) -> Option<(String, String)> {
            None
        }
    }

    #[test]
    fn known_clients_parse_and_node_chains_are_followed() {
        let k = known();
        assert!(k.len() >= 8);
        assert!(k
            .iter()
            .all(|c| !c.vendor.is_empty() && !c.question.is_empty()));
        let p = program(&Fake, 10).unwrap();
        assert!(p.path.ends_with("/claude"));
        let id = identify(&Hello::default(), Some(&p));
        assert_eq!(id.slug, "claude-code");
        let named = identify(
            &Hello {
                name: Some("Visual Studio Code".into()),
                ..Hello::default()
            },
            None,
        );
        assert_eq!(named.slug, "vscode");
        let odd = identify(
            &Hello {
                name: Some("My Tool 2!".into()),
                ..Hello::default()
            },
            None,
        );
        assert_eq!(
            (odd.slug.as_str(), odd.locality.as_str()),
            ("my-tool-2", "unknown")
        );
        assert_eq!(base32(&[0xff; 5]).len(), 8);
    }
}
