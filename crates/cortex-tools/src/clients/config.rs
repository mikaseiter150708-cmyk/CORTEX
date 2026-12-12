//! One-click set-up and Copy Config (07 §2.12): writers for the MCP configuration of each known
//! client. The target path is always a parameter (the Set-Up screen passes the real one; tests use
//! invented homes). Per file: read (or start empty) → back up → change only the key `cortex` in
//! memory → show a unified diff → write atomically (temp file + rename, the original's mode kept)
//! → read back and parse; a failed check puts the backup back. JSON files are merged with key order
//! kept; the Codex TOML goes through `toml_edit` and VS Code's JSONC is edited as text, so comments
//! stay in both. Remove takes out exactly the `cortex` block, and only when it is still the block
//! CORTEX wrote (compared by hash); otherwise it asks.

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// Errors of the writers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    /// Unknown client slug.
    UnknownClient(String),
    /// The client takes no HTTP entry in its file.
    NoHttp(String),
    /// The file is not valid JSON / JSONC / TOML; nothing was changed.
    Unreadable(String),
    /// The `cortex` block was changed by the person since CORTEX wrote it.
    Changed,
    /// No `cortex` block in the file.
    Absent,
    /// File system.
    Io(String),
    /// The written file did not parse; the backup was restored.
    Restored(String),
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownClient(s) => write!(f, "unknown client {s}"),
            Self::NoHttp(s) => write!(f, "{s} takes no HTTP server in its config; use stdio"),
            Self::Unreadable(e) => write!(f, "the file cannot be read as config: {e}"),
            Self::Changed => write!(
                f,
                "the cortex entry was changed by hand; remove it yourself or confirm"
            ),
            Self::Absent => write!(f, "there is no cortex entry in this file"),
            Self::Io(e) => write!(f, "file error: {e}"),
            Self::Restored(e) => write!(
                f,
                "the written file did not parse, the backup was put back: {e}"
            ),
        }
    }
}

impl std::error::Error for ConfigError {}

fn io(e: &std::io::Error) -> ConfigError {
    ConfigError::Io(e.to_string())
}

/// File format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Plain JSON.
    Json,
    /// JSON with comments (VS Code).
    Jsonc,
    /// TOML (Codex).
    Toml,
}

/// How the client reaches CORTEX.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Transport {
    /// `cortex mcp --client <slug>` over stdio.
    Stdio,
    /// Streamable HTTP with a client token.
    Http {
        /// API port.
        port: u16,
        /// `ctx_…` token.
        token: String,
    },
}

/// One client's config target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// Client slug.
    pub slug: &'static str,
    /// Path relative to the home folder (07 §2.12 table).
    pub rel_path: &'static str,
    /// Format.
    pub format: Format,
    /// Key that holds the servers (`mcpServers`, `servers`, `mcp_servers`).
    pub key: &'static str,
    stdio: &'static str,
    http: Option<&'static str>,
}

const STDIO: &str = include_str!("templates/stdio.json");
const STDIO_GEMINI: &str = include_str!("templates/stdio_gemini.json");
const STDIO_VSCODE: &str = include_str!("templates/stdio_vscode.json");
const HTTP_URL: &str = include_str!("templates/http_url.json");
const HTTP_TYPED: &str = include_str!("templates/http_typed.json");
const HTTP_GEMINI: &str = include_str!("templates/http_gemini.json");
const HTTP_WINDSURF: &str = include_str!("templates/http_windsurf.json");
const STDIO_CODEX: &str = include_str!("templates/stdio_codex.toml");
const HTTP_CODEX: &str = include_str!("templates/http_codex.toml");

/// Every client CORTEX can set up (07 §2.12). [prüfen] field names per client.
#[must_use]
pub fn targets() -> Vec<Target> {
    vec![
        Target {
            slug: "claude-code",
            rel_path: ".claude.json",
            format: Format::Json,
            key: "mcpServers",
            stdio: STDIO,
            http: Some(HTTP_TYPED),
        },
        Target {
            slug: "claude-desktop",
            rel_path: "Library/Application Support/Claude/claude_desktop_config.json",
            format: Format::Json,
            key: "mcpServers",
            stdio: STDIO,
            http: None,
        },
        Target {
            slug: "codex",
            rel_path: ".codex/config.toml",
            format: Format::Toml,
            key: "mcp_servers",
            stdio: STDIO_CODEX,
            http: Some(HTTP_CODEX),
        },
        Target {
            slug: "gemini-cli",
            rel_path: ".gemini/settings.json",
            format: Format::Json,
            key: "mcpServers",
            stdio: STDIO_GEMINI,
            http: Some(HTTP_GEMINI),
        },
        Target {
            slug: "antigravity",
            rel_path: ".gemini/antigravity/mcp_config.json",
            format: Format::Json,
            key: "mcpServers",
            stdio: STDIO_GEMINI,
            http: Some(HTTP_GEMINI),
        },
        Target {
            slug: "cursor",
            rel_path: ".cursor/mcp.json",
            format: Format::Json,
            key: "mcpServers",
            stdio: STDIO,
            http: Some(HTTP_URL),
        },
        Target {
            slug: "windsurf",
            rel_path: ".codeium/windsurf/mcp_config.json",
            format: Format::Json,
            key: "mcpServers",
            stdio: STDIO,
            http: Some(HTTP_WINDSURF),
        },
        Target {
            slug: "vscode",
            rel_path: "Library/Application Support/Code/User/mcp.json",
            format: Format::Jsonc,
            key: "servers",
            stdio: STDIO_VSCODE,
            http: Some(HTTP_TYPED),
        },
    ]
}

/// The target of a client.
pub fn target(slug: &str) -> Result<Target, ConfigError> {
    targets()
        .into_iter()
        .find(|t| t.slug == slug)
        .ok_or_else(|| ConfigError::UnknownClient(slug.into()))
}

fn fill(template: &str, slug: &str, bin: &str, tr: &Transport) -> String {
    let (port, token) = match tr {
        Transport::Http { port, token } => (port.to_string(), token.clone()),
        Transport::Stdio => (String::new(), String::new()),
    };
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    template
        .replace("<BIN>", &esc(bin))
        .replace("<SLUG>", &esc(slug))
        .replace("<PORT>", &port)
        .replace("<TOKEN>", &esc(&token))
}

fn template(t: &Target, tr: &Transport) -> Result<&'static str, ConfigError> {
    match tr {
        Transport::Stdio => Ok(t.stdio),
        Transport::Http { .. } => t.http.ok_or_else(|| ConfigError::NoHttp(t.slug.into())),
    }
}

/// The `cortex` server block of a JSON client.
pub fn block(t: &Target, bin: &str, tr: &Transport) -> Result<Value, ConfigError> {
    let text = fill(template(t, tr)?, t.slug, bin, tr);
    if t.format == Format::Toml {
        let tbl: toml_edit::DocumentMut = text
            .parse()
            .map_err(|e: toml_edit::TomlError| ConfigError::Unreadable(e.to_string()))?;
        return Ok(toml_to_json(tbl.as_item()));
    }
    serde_json::from_str(&text).map_err(|e| ConfigError::Unreadable(e.to_string()))
}

fn toml_to_json(i: &toml_edit::Item) -> Value {
    match i {
        toml_edit::Item::Value(v) => toml_value(v),
        toml_edit::Item::Table(t) => Value::Object(
            t.iter()
                .map(|(k, v)| (k.to_string(), toml_to_json(v)))
                .collect(),
        ),
        toml_edit::Item::ArrayOfTables(a) => Value::Array(
            a.iter()
                .map(|t| {
                    Value::Object(
                        t.iter()
                            .map(|(k, v)| (k.to_string(), toml_to_json(v)))
                            .collect(),
                    )
                })
                .collect(),
        ),
        toml_edit::Item::None => Value::Null,
    }
}

fn toml_value(v: &toml_edit::Value) -> Value {
    match v {
        toml_edit::Value::String(s) => json!(s.value()),
        toml_edit::Value::Integer(n) => json!(n.value()),
        toml_edit::Value::Float(f) => json!(f.value()),
        toml_edit::Value::Boolean(b) => json!(b.value()),
        toml_edit::Value::Datetime(d) => json!(d.value().to_string()),
        toml_edit::Value::Array(a) => Value::Array(a.iter().map(toml_value).collect()),
        toml_edit::Value::InlineTable(t) => Value::Object(
            t.iter()
                .map(|(k, v)| (k.to_string(), toml_value(v)))
                .collect(),
        ),
    }
}

/// Hash of a block (canonical JSON), stored in `config_installs.block_hash`.
#[must_use]
pub fn block_hash(v: &Value) -> Vec<u8> {
    fn canon(v: &Value) -> Value {
        match v {
            Value::Object(m) => {
                let mut keys: Vec<&String> = m.keys().collect();
                keys.sort();
                Value::Object(
                    keys.into_iter()
                        .map(|k| (k.clone(), canon(&m[k])))
                        .collect(),
                )
            }
            Value::Array(a) => Value::Array(a.iter().map(canon).collect()),
            o => o.clone(),
        }
    }
    Sha256::digest(canon(v).to_string().as_bytes()).to_vec()
}

/// The Copy Config snippet (07 §2.12).
pub fn snippet(slug: &str, bin: &str, tr: &Transport) -> Result<String, ConfigError> {
    if slug == "claude-code" {
        return Ok(match tr {
            Transport::Stdio => format!("claude mcp add --scope user --transport stdio cortex -- \"{bin}\" mcp --client claude-code"),
            Transport::Http { port, token } => format!(
                "claude mcp add --scope user --transport http cortex http://127.0.0.1:{port}/mcp --header \"Authorization: Bearer {token}\""
            ),
        });
    }
    let t = target(slug)?;
    if t.format == Format::Toml {
        return Ok(format!(
            "[mcp_servers.cortex]\n{}",
            fill(template(&t, tr)?, slug, bin, tr)
        ));
    }
    let b = block(&t, bin, tr)?;
    let mut servers = serde_json::Map::new();
    servers.insert("cortex".into(), b);
    let mut root = serde_json::Map::new();
    root.insert(t.key.into(), Value::Object(servers));
    serde_json::to_string_pretty(&Value::Object(root))
        .map_err(|e| ConfigError::Unreadable(e.to_string()))
}

/// A change waiting for Apply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// Client.
    pub slug: String,
    /// File.
    pub path: PathBuf,
    /// Content now (empty when the file does not exist).
    pub before: String,
    /// Content after.
    pub after: String,
    /// Unified diff.
    pub diff: String,
    /// Hash of the inserted block (empty for a removal).
    pub block_hash: Vec<u8>,
    /// The file existed.
    pub existed: bool,
}

/// What Apply did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    /// Backup of the earlier file (`None` when there was none).
    pub backup: Option<PathBuf>,
}

/// Plan adding (or replacing) the `cortex` entry in `path`.
pub fn plan_add(slug: &str, path: &Path, bin: &str, tr: &Transport) -> Result<Plan, ConfigError> {
    let t = target(slug)?;
    let existed = path.exists();
    let before = if existed {
        std::fs::read_to_string(path).map_err(|e| io(&e))?
    } else {
        String::new()
    };
    let b = block(&t, bin, tr)?;
    let after = match t.format {
        Format::Json => json_set(&before, t.key, Some(&b))?,
        Format::Jsonc => jsonc::set(
            &before,
            t.key,
            Some(
                &serde_json::to_string_pretty(&b)
                    .map_err(|e| ConfigError::Unreadable(e.to_string()))?,
            ),
        )?,
        Format::Toml => toml_set(&before, &fill(template(&t, tr)?, slug, bin, tr), true)?,
    };
    Ok(Plan {
        slug: slug.into(),
        path: path.to_path_buf(),
        diff: unified_diff(&before, &after, path),
        before,
        after,
        block_hash: block_hash(&b),
        existed,
    })
}

/// Plan removing the `cortex` entry. `expected` is the stored hash of the block CORTEX wrote;
/// `force` removes it even when the person changed it.
pub fn plan_remove(
    slug: &str,
    path: &Path,
    expected: Option<&[u8]>,
    force: bool,
) -> Result<Plan, ConfigError> {
    let t = target(slug)?;
    let before = std::fs::read_to_string(path).map_err(|e| io(&e))?;
    let current = current_block(&t, &before)?.ok_or(ConfigError::Absent)?;
    if let Some(h) = expected {
        if block_hash(&current) != h && !force {
            return Err(ConfigError::Changed);
        }
    }
    let after = match t.format {
        Format::Json => json_set(&before, t.key, None)?,
        Format::Jsonc => jsonc::set(&before, t.key, None)?,
        Format::Toml => toml_set(&before, "", false)?,
    };
    Ok(Plan {
        slug: slug.into(),
        path: path.to_path_buf(),
        diff: unified_diff(&before, &after, path),
        before,
        after,
        block_hash: Vec::new(),
        existed: true,
    })
}

/// The `cortex` block as it is in a file now.
pub fn current_block(t: &Target, text: &str) -> Result<Option<Value>, ConfigError> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    let v = parse(t.format, text)?;
    Ok(v.get(t.key).and_then(|s| s.get("cortex")).cloned())
}

/// Parse a config file of a format into JSON.
pub fn parse(f: Format, text: &str) -> Result<Value, ConfigError> {
    match f {
        Format::Json => {
            if text.trim().is_empty() {
                return Ok(json!({}));
            }
            serde_json::from_str(text).map_err(|e| ConfigError::Unreadable(e.to_string()))
        }
        Format::Jsonc => {
            if text.trim().is_empty() {
                return Ok(json!({}));
            }
            serde_json::from_str(&jsonc::strip(text))
                .map_err(|e| ConfigError::Unreadable(e.to_string()))
        }
        Format::Toml => {
            let d: toml_edit::DocumentMut = text
                .parse()
                .map_err(|e: toml_edit::TomlError| ConfigError::Unreadable(e.to_string()))?;
            Ok(toml_to_json(d.as_item()))
        }
    }
}

fn json_set(before: &str, key: &str, block: Option<&Value>) -> Result<String, ConfigError> {
    let mut root: Value = if before.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(before).map_err(|e| ConfigError::Unreadable(e.to_string()))?
    };
    let obj = root
        .as_object_mut()
        .ok_or_else(|| ConfigError::Unreadable("the top level is not an object".into()))?;
    match block {
        Some(b) => {
            let servers = obj.entry(key.to_string()).or_insert_with(|| json!({}));
            let s = servers
                .as_object_mut()
                .ok_or_else(|| ConfigError::Unreadable(format!("{key} is not an object")))?;
            s.insert("cortex".into(), b.clone());
        }
        None => {
            if let Some(s) = obj.get_mut(key).and_then(Value::as_object_mut) {
                s.shift_remove("cortex");
            }
        }
    }
    let mut out =
        serde_json::to_string_pretty(&root).map_err(|e| ConfigError::Unreadable(e.to_string()))?;
    out.push('\n');
    Ok(out)
}

fn toml_set(before: &str, block: &str, add: bool) -> Result<String, ConfigError> {
    let mut doc: toml_edit::DocumentMut = before
        .parse()
        .map_err(|e: toml_edit::TomlError| ConfigError::Unreadable(e.to_string()))?;
    if add {
        let new: toml_edit::DocumentMut = block
            .parse()
            .map_err(|e: toml_edit::TomlError| ConfigError::Unreadable(e.to_string()))?;
        let servers = doc.entry("mcp_servers").or_insert_with(|| {
            let mut t = toml_edit::Table::new();
            t.set_implicit(true);
            toml_edit::Item::Table(t)
        });
        let s = servers
            .as_table_mut()
            .ok_or_else(|| ConfigError::Unreadable("mcp_servers is not a table".into()))?;
        s.insert("cortex", toml_edit::Item::Table(new.as_table().clone()));
    } else if let Some(s) = doc
        .get_mut("mcp_servers")
        .and_then(toml_edit::Item::as_table_mut)
    {
        s.remove("cortex");
    }
    Ok(doc.to_string())
}

/// Apply a plan: back up into `backup_dir/<slug>/<now>.bak` (mode 600), write atomically keeping
/// the original's mode, read back and parse; restore the backup when that fails.
pub fn apply(plan: &Plan, backup_dir: &Path, now_ms: i64) -> Result<Applied, ConfigError> {
    use std::os::unix::fs::PermissionsExt;
    let t = target(&plan.slug)?;
    let mut backup = None;
    let mode = if plan.existed {
        let dir = backup_dir.join(&plan.slug);
        std::fs::create_dir_all(&dir).map_err(|e| io(&e))?;
        let b = dir.join(format!("{now_ms}.bak"));
        std::fs::copy(&plan.path, &b).map_err(|e| io(&e))?;
        std::fs::set_permissions(&b, std::fs::Permissions::from_mode(0o600)).map_err(|e| io(&e))?;
        backup = Some(b);
        std::fs::metadata(&plan.path)
            .map(|m| m.permissions().mode() & 0o777)
            .unwrap_or(0o600)
    } else {
        0o600
    };
    if let Some(parent) = plan.path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| io(&e))?;
    }
    let tmp = plan.path.with_extension(format!("cortex-tmp-{now_ms}"));
    std::fs::write(&tmp, &plan.after).map_err(|e| io(&e))?;
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(mode)).map_err(|e| io(&e))?;
    std::fs::rename(&tmp, &plan.path).map_err(|e| io(&e))?;
    let back = std::fs::read_to_string(&plan.path).map_err(|e| io(&e))?;
    if let Err(e) = parse(t.format, &back) {
        match &backup {
            Some(b) => {
                std::fs::copy(b, &plan.path).map_err(|e| io(&e))?;
            }
            None => {
                let _ = std::fs::remove_file(&plan.path);
            }
        }
        return Err(ConfigError::Restored(e.to_string()));
    }
    Ok(Applied { backup })
}

/// Remember an applied change in `config_installs` (07 §2.12 step 7); returns the row id.
pub fn record_install(
    conn: &rusqlite::Connection,
    plan: &Plan,
    applied: &Applied,
    now_ms: i64,
) -> rusqlite::Result<i64> {
    conn.execute(
        "INSERT INTO config_installs(client_slug, kind, target_path, block_hash, backup_path, installed_at)
         VALUES (?1, 'mcp', ?2, ?3, ?4, ?5)",
        rusqlite::params![
            plan.slug,
            plan.path.to_string_lossy(),
            plan.block_hash,
            applied.backup.as_ref().map(|b| b.to_string_lossy().into_owned()),
            now_ms
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

/// The hash of the block CORTEX wrote into `path` last (for `plan_remove`), and mark it removed.
pub fn installed_hash(
    conn: &rusqlite::Connection,
    slug: &str,
    path: &Path,
) -> rusqlite::Result<Option<Vec<u8>>> {
    use rusqlite::OptionalExtension;
    conn.query_row(
        "SELECT block_hash FROM config_installs WHERE client_slug = ?1 AND target_path = ?2 AND kind = 'mcp'
           AND removed_at IS NULL ORDER BY installed_at DESC LIMIT 1",
        rusqlite::params![slug, path.to_string_lossy()],
        |r| r.get(0),
    )
    .optional()
}

/// Mark the installs of a client in `path` as removed.
pub fn record_removal(
    conn: &rusqlite::Connection,
    slug: &str,
    path: &Path,
    now_ms: i64,
) -> rusqlite::Result<usize> {
    conn.execute(
        "UPDATE config_installs SET removed_at = ?3 WHERE client_slug = ?1 AND target_path = ?2 AND removed_at IS NULL",
        rusqlite::params![slug, path.to_string_lossy(), now_ms],
    )
}

/// Unified diff of two texts (07 §2.12 step 4), three lines of context.
#[must_use]
pub fn unified_diff(a: &str, b: &str, path: &Path) -> String {
    let x: Vec<&str> = a.lines().collect();
    let y: Vec<&str> = b.lines().collect();
    let mut pre = 0;
    while pre < x.len() && pre < y.len() && x[pre] == y[pre] {
        pre += 1;
    }
    let mut suf = 0;
    while suf < x.len() - pre && suf < y.len() - pre && x[x.len() - 1 - suf] == y[y.len() - 1 - suf]
    {
        suf += 1;
    }
    let (xm, ym) = (&x[pre..x.len() - suf], &y[pre..y.len() - suf]);
    if xm.is_empty() && ym.is_empty() {
        return String::new();
    }
    // LCS on the changed middle (bounded), else the whole middle as removed + added
    let mut ops: Vec<(char, &str)> = Vec::new();
    if xm.len() * ym.len() <= 4_000_000 {
        let (n, m) = (xm.len(), ym.len());
        let mut l = vec![vec![0u32; m + 1]; n + 1];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                l[i][j] = if xm[i] == ym[j] {
                    l[i + 1][j + 1] + 1
                } else {
                    l[i + 1][j].max(l[i][j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n || j < m {
            if i < n && j < m && xm[i] == ym[j] {
                ops.push((' ', xm[i]));
                i += 1;
                j += 1;
            } else if j < m && (i == n || l[i][j + 1] >= l[i + 1][j]) {
                ops.push(('+', ym[j]));
                j += 1;
            } else {
                ops.push(('-', xm[i]));
                i += 1;
            }
        }
    } else {
        ops.extend(xm.iter().map(|l| ('-', *l)));
        ops.extend(ym.iter().map(|l| ('+', *l)));
    }
    let ctx_start = pre.saturating_sub(3);
    let tail = suf.min(3);
    let mut body = String::new();
    for l in &x[ctx_start..pre] {
        body.push_str(&format!(" {l}\n"));
    }
    for (c, l) in &ops {
        body.push_str(&format!("{c}{l}\n"));
    }
    for l in &x[x.len() - suf..x.len() - suf + tail] {
        body.push_str(&format!(" {l}\n"));
    }
    let old_n = (pre - ctx_start) + xm.len() + tail;
    let new_n = (pre - ctx_start) + ym.len() + tail;
    let p = path.to_string_lossy();
    format!(
        "--- {p}\n+++ {p}\n@@ -{},{old_n} +{},{new_n} @@\n{body}",
        ctx_start + 1,
        ctx_start + 1
    )
}

/// JSON with comments, edited as text so that comments and layout stay.
pub mod jsonc {
    use super::ConfigError;

    /// Remove comments and trailing commas (for parsing only).
    #[must_use]
    pub fn strip(s: &str) -> String {
        let b = s.as_bytes();
        let mut out = String::with_capacity(s.len());
        let mut i = 0;
        let mut in_str = false;
        while i < b.len() {
            let c = b[i];
            if in_str {
                out.push(char::from(c));
                if c == b'\\' && i + 1 < b.len() {
                    out.push(char::from(b[i + 1]));
                    i += 2;
                    continue;
                }
                if c == b'"' {
                    in_str = false;
                }
                i += 1;
                continue;
            }
            if c == b'"' {
                in_str = true;
                out.push('"');
                i += 1;
            } else if c == b'/' && b.get(i + 1) == Some(&b'/') {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            } else if c == b'/' && b.get(i + 1) == Some(&b'*') {
                i += 2;
                while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                    i += 1;
                }
                i += 2;
            } else {
                out.push(char::from(c));
                i += 1;
            }
        }
        // non-ASCII bytes were pushed one by one: rebuild from bytes
        let bytes: Vec<u8> = out
            .chars()
            .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
            .collect();
        let cleaned = String::from_utf8(bytes).unwrap_or_default();
        let re =
            regex::Regex::new(r",(\s*[}\]])").map(|r| r.replace_all(&cleaned, "$1").into_owned());
        re.unwrap_or(cleaned)
    }

    /// Byte spans of the members of the object that opens at `open` (`{`):
    /// (key, key start, value start, value end), and the index of its closing `}`.
    #[allow(clippy::type_complexity, reason = "spans of a small scanner")]
    fn members(
        b: &[u8],
        open: usize,
    ) -> Result<(Vec<(String, usize, usize, usize)>, usize), ConfigError> {
        let bad = || ConfigError::Unreadable("unbalanced JSONC".into());
        let mut i = open + 1;
        let mut out = Vec::new();
        loop {
            i = skip(b, i);
            match b.get(i) {
                Some(b'}') => return Ok((out, i)),
                Some(b',') => i += 1,
                Some(b'"') => {
                    let ks = i;
                    let ke = string_end(b, i).ok_or_else(bad)?;
                    let key = String::from_utf8_lossy(&b[ks + 1..ke - 1]).into_owned();
                    i = skip(b, ke);
                    if b.get(i) != Some(&b':') {
                        return Err(bad());
                    }
                    let vs = skip(b, i + 1);
                    let ve = value_end(b, vs).ok_or_else(bad)?;
                    out.push((key, ks, vs, ve));
                    i = ve;
                }
                _ => return Err(bad()),
            }
        }
    }

    fn skip(b: &[u8], mut i: usize) -> usize {
        loop {
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if b.get(i) == Some(&b'/') && b.get(i + 1) == Some(&b'/') {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            } else if b.get(i) == Some(&b'/') && b.get(i + 1) == Some(&b'*') {
                i += 2;
                while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                    i += 1;
                }
                i += 2;
            } else {
                return i;
            }
        }
    }

    fn string_end(b: &[u8], start: usize) -> Option<usize> {
        let mut i = start + 1;
        while i < b.len() {
            match b[i] {
                b'\\' => i += 2,
                b'"' => return Some(i + 1),
                _ => i += 1,
            }
        }
        None
    }

    fn value_end(b: &[u8], start: usize) -> Option<usize> {
        match b.get(start)? {
            b'"' => string_end(b, start),
            b'{' | b'[' => {
                let mut depth = 0i32;
                let mut i = start;
                while i < b.len() {
                    i = skip(b, i);
                    match b.get(i)? {
                        b'"' => {
                            i = string_end(b, i)?;
                            continue;
                        }
                        b'{' | b'[' => depth += 1,
                        b'}' | b']' => {
                            depth -= 1;
                            if depth == 0 {
                                return Some(i + 1);
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
                None
            }
            _ => {
                let mut i = start;
                while i < b.len()
                    && !matches!(b[i], b',' | b'}' | b']')
                    && !b[i].is_ascii_whitespace()
                {
                    i += 1;
                }
                Some(i)
            }
        }
    }

    fn indent(v: &str, pad: &str) -> String {
        v.lines()
            .enumerate()
            .map(|(i, l)| {
                if i == 0 {
                    l.to_string()
                } else {
                    format!("{pad}{l}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Insert `"name": value` as the last member of the object closing at `close`; `last_end` is
    /// the end of its last member's value (a comment after it stays on its line).
    fn insert(
        s: &str,
        last_end: Option<usize>,
        close: usize,
        name: &str,
        value: &str,
        pad: &str,
    ) -> String {
        let outer = &pad[..pad.len().saturating_sub(2)];
        let member = format!("{pad}\"{name}\": {}", indent(value, pad));
        match last_end {
            None => format!(
                "{}\n{member}\n{outer}{}",
                s[..close].trim_end(),
                &s[close..]
            ),
            Some(ve) => match s[ve..close].find('\n') {
                Some(off) => {
                    let eol = ve + off;
                    format!("{},{}\n{member}{}", &s[..ve], &s[ve..eol], &s[eol..])
                }
                None => format!("{},\n{member}\n{outer}{}", &s[..ve], &s[close..]),
            },
        }
    }

    /// Set (`Some`) or remove (`None`) `servers.cortex` in a JSONC text.
    pub fn set(s: &str, key: &str, value: Option<&str>) -> Result<String, ConfigError> {
        if s.trim().is_empty() {
            return match value {
                Some(v) => Ok(format!(
                    "{{\n  \"{key}\": {{\n    \"cortex\": {}\n  }}\n}}\n",
                    indent(v, "    ")
                )),
                None => Err(ConfigError::Absent),
            };
        }
        serde_json::from_str::<serde_json::Value>(&strip(s))
            .map_err(|e| ConfigError::Unreadable(e.to_string()))?;
        let b = s.as_bytes();
        let open = skip(b, 0);
        if b.get(open) != Some(&b'{') {
            return Err(ConfigError::Unreadable(
                "the top level is not an object".into(),
            ));
        }
        let (top, top_close) = members(b, open)?;
        let Some((_, _, vs, _)) = top.iter().find(|m| m.0 == key).cloned() else {
            return match value {
                Some(v) => {
                    let inner = format!("{{\n  \"cortex\": {}\n}}", indent(v, "  "));
                    Ok(insert(
                        s,
                        top.last().map(|m| m.3),
                        top_close,
                        key,
                        &inner,
                        "  ",
                    ))
                }
                None => Err(ConfigError::Absent),
            };
        };
        if b.get(vs) != Some(&b'{') {
            return Err(ConfigError::Unreadable(format!("{key} is not an object")));
        }
        let (inner, inner_close) = members(b, vs)?;
        match (inner.iter().find(|m| m.0 == "cortex").cloned(), value) {
            (Some((_, _, cvs, cve)), Some(v)) => {
                Ok(format!("{}{}{}", &s[..cvs], indent(v, "    "), &s[cve..]))
            }
            (None, Some(v)) => Ok(insert(
                s,
                inner.last().map(|m| m.3),
                inner_close,
                "cortex",
                v,
                "    ",
            )),
            (Some((_, ks, _, ve)), None) => {
                // take the member out with one comma: the one after it, else the one before it
                let after = skip(b, ve);
                if b.get(after) == Some(&b',') {
                    let mut start = ks;
                    while start > 0 && matches!(b[start - 1], b' ' | b'\t') {
                        start -= 1;
                    }
                    let mut end = after + 1;
                    while end < b.len() && matches!(b[end], b' ' | b'\t') {
                        end += 1;
                    }
                    if b.get(end) == Some(&b'\n') {
                        end += 1;
                    }
                    Ok(format!("{}{}", &s[..start], &s[end..]))
                } else {
                    let mut j = ks;
                    while j > 0 && b[j - 1].is_ascii_whitespace() {
                        j -= 1;
                    }
                    let start = if j > 0 && b[j - 1] == b',' { j - 1 } else { ks };
                    Ok(format!("{}{}", &s[..start], &s[ve..]))
                }
            }
            (None, None) => Err(ConfigError::Absent),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jsonc_keeps_comments_and_removes_only_cortex() {
        let src = "// my VS Code servers\n{\n  /* other */\n  \"servers\": {\n    \"github\": { \"type\": \"http\", \"url\": \"https://x\" } // keep\n  },\n  \"inputs\": []\n}\n";
        let t = target("vscode").unwrap();
        let b = serde_json::to_string_pretty(&block(&t, "/bin/cortex", &Transport::Stdio).unwrap())
            .unwrap();
        let added = jsonc::set(src, "servers", Some(&b)).unwrap();
        assert!(
            added.contains("// my VS Code servers")
                && added.contains("/* other */")
                && added.contains("// keep")
        );
        let v = parse(Format::Jsonc, &added).unwrap();
        assert_eq!(v["servers"]["cortex"]["args"][2], "vscode");
        assert!(v["servers"]["github"].is_object());
        let again = jsonc::set(&added, "servers", Some(&b)).unwrap();
        assert_eq!(
            parse(Format::Jsonc, &again).unwrap(),
            v,
            "replacing is idempotent"
        );
        let removed = jsonc::set(&added, "servers", None).unwrap();
        assert_eq!(
            parse(Format::Jsonc, &removed).unwrap(),
            parse(Format::Jsonc, src).unwrap()
        );
        assert!(removed.contains("// keep"));
    }

    #[test]
    fn snippets_parse_in_their_format() {
        let http = Transport::Http {
            port: 7788,
            token: "ctx_abc".into(),
        };
        for t in targets() {
            for tr in [Transport::Stdio, http.clone()] {
                let Ok(s) = snippet(
                    t.slug,
                    "/Users/x/Library/Application Support/CORTEX/bin/cortex",
                    &tr,
                ) else {
                    assert!(t.http.is_none() && tr != Transport::Stdio);
                    continue;
                };
                if t.slug == "claude-code" {
                    assert!(s.starts_with("claude mcp add --scope user"));
                    continue;
                }
                let v = parse(t.format, &s).unwrap_or_else(|e| panic!("{}: {e}\n{s}", t.slug));
                assert!(v[t.key]["cortex"].is_object(), "{}", t.slug);
            }
        }
    }
}
