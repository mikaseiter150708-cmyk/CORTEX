//! Plugins (02 §10, 07 §8.8; D-079): a folder with `cortex-plugin.json` and a bundled `main.js`.
//! This module is everything about a plugin that is not running it: the manifest and its rights,
//! the life cycle (`installed` → `enabled` ↔ `disabled` → removed), the private storage and the
//! host side of the plugin API — every call a plugin makes is checked here against what the person
//! granted (`CX-PLUGIN-003 permission denied: <right>`) and every write is a ledger entry of
//! `author = machine`, actor `plugin:<id>@<version>`. Running the code (a sandboxed process with
//! `JavaScriptCore`) is the service's (`crates/cortex/src/plugins_api.rs`).

pub mod api;
pub mod host;
#[path = "../ffi/jsc_sys.rs"]
pub mod jsc_sys;
pub mod runtime;

use crate::error::{Error, Result};
use crate::ids::new_id;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// The rights of `@cortex/plugin-api` v1 (02 §10.2).
pub const PERMISSIONS: [&str; 14] = [
    "read:records",
    "read:notes",
    "read:memory",
    "read:graph",
    "write:records",
    "write:notes",
    "write:fields",
    "commands",
    "views",
    "importer",
    "mcp",
    "schedule",
    "ai",
    "network",
];

/// What a right allows, in plain words (the install dialog, 02 §10.1 step 2).
#[must_use]
pub fn explain(right: &str) -> &'static str {
    match right {
        "read:records" => "Read your entries (only the allowed spaces, never sealed ones)",
        "read:notes" => "Read your notes",
        "read:memory" => "Read lessons, preferences, decisions, directions and dead ends",
        "read:graph" => "Read people, things and facts",
        "write:records" => "Add entries (marked as written by this plugin)",
        "write:notes" => "Create and change notes (as new versions)",
        "write:fields" => "Suggest field values",
        "commands" => "Add commands to the command palette and the launcher",
        "views" => "Show its own view (in a sandbox without network)",
        "importer" => "Read files you import with it",
        "mcp" => "Offer tools to your AI agents",
        "schedule" => "Run on its own, at most every 15 minutes",
        "ai" => "Ask your AI provider through CORTEX (budget and space rules apply)",
        "network" => "Send requests to the listed domains (listed in What can leave this Mac)",
        _ => "Unknown right",
    }
}

/// The error of a call without the right for it (02 §10.4 rule 1).
#[must_use]
pub fn denied(right: &str) -> Error {
    Error::Invalid(format!("CX-PLUGIN-003 permission denied: {right}"))
}

/// `cortex-plugin.json` (02 §10.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    /// Reverse-DNS id (`com.example.weekly-digest`).
    pub id: String,
    /// Shown name.
    pub name: String,
    /// Semantic version.
    pub version: String,
    /// Always `"1"` in phase 8.
    pub api_version: String,
    /// As the plugin says (not checked).
    #[serde(default)]
    pub author: Option<String>,
    /// One sentence.
    #[serde(default)]
    pub description: Option<String>,
    /// The bundled ES module, relative to the folder.
    pub main: String,
    /// Rights asked for.
    #[serde(default)]
    pub permissions: Vec<String>,
    /// Domains for `net.fetch` (exact or `*.domain.tld`).
    #[serde(default)]
    pub network: Vec<String>,
    /// Space names reads and writes are limited to; empty = `Unsorted` and its own objects.
    #[serde(default)]
    pub spaces: Vec<String>,
    /// Oldest CORTEX it runs on.
    #[serde(default)]
    pub min_cortex_version: Option<String>,
}

fn valid_domain(d: &str) -> bool {
    let host = d.strip_prefix("*.").unwrap_or(d);
    host.contains('.')
        && host.len() <= 253
        && host
            .split('.')
            .all(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
}

impl Manifest {
    /// Check the manifest: id, version, API level, main file name, known rights, domain forms,
    /// and `network` only together with the right `network`.
    pub fn validate(&self) -> Result<()> {
        let bad = |m: String| Err(Error::Invalid(format!("CX-PLUGIN-001 manifest: {m}")));
        let id_ok = self.id.len() <= 100
            && self.id.contains('.')
            && self
                .id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-');
        if !id_ok {
            return bad(format!("id {:?} is not a reverse-DNS name", self.id));
        }
        if self.name.trim().is_empty() || self.name.len() > 80 {
            return bad("name is empty or too long".into());
        }
        if self.version.split('.').count() != 3
            || !self.version.split('.').all(|p| p.parse::<u32>().is_ok())
        {
            return bad(format!("version {:?} is not x.y.z", self.version));
        }
        if self.api_version != "1" {
            return bad(format!(
                "apiVersion {:?} is not supported (1)",
                self.api_version
            ));
        }
        if self.main.contains("..")
            || self.main.starts_with('/')
            || !Path::new(&self.main)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("js"))
        {
            return bad(format!(
                "main {:?} must be a .js file inside the folder",
                self.main
            ));
        }
        if let Some(p) = self
            .permissions
            .iter()
            .find(|p| !PERMISSIONS.contains(&p.as_str()))
        {
            return bad(format!("unknown right {p:?}"));
        }
        if let Some(d) = self.network.iter().find(|d| !valid_domain(d)) {
            return bad(format!("domain {d:?} is not a host name"));
        }
        if !self.network.is_empty() && !self.has("network") {
            return bad("domains without the right network".into());
        }
        Ok(())
    }

    /// Whether the manifest asks for a right.
    #[must_use]
    pub fn has(&self, right: &str) -> bool {
        self.permissions.iter().any(|p| p == right)
    }

    /// The ledger actor of everything this plugin writes (02 §10.4 rule 2).
    #[must_use]
    pub fn actor(&self) -> String {
        format!("plugin:{}@{}", self.id, self.version)
    }

    /// The install dialog's lines: name, version, author, each right in plain words, domains.
    #[must_use]
    pub fn rights_text(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .permissions
            .iter()
            .map(|p| format!("{p}: {}", explain(p)))
            .collect();
        if !self.network.is_empty() {
            out.push(format!("Domains: {}", self.network.join(", ")));
        }
        if !self.spaces.is_empty() {
            out.push(format!("Spaces: {}", self.spaces.join(", ")));
        }
        out
    }
}

/// Whether `url` is an `https` address on one of the declared domains (exact, or a subdomain of a
/// `*.domain.tld` entry). Everything else is refused (02 §10.3).
#[must_use]
pub fn net_allowed(network: &[String], url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return false;
    }
    let host = authority
        .rsplit_once(':')
        .map_or(authority, |(h, port)| {
            if port.chars().all(|c| c.is_ascii_digit()) {
                h
            } else {
                authority
            }
        })
        .to_ascii_lowercase();
    network.iter().any(|d| match d.strip_prefix("*.") {
        Some(base) => host.ends_with(&format!(".{base}")),
        None => host == d.to_ascii_lowercase(),
    })
}

/// Read and check `cortex-plugin.json` of a folder.
pub fn read_manifest(dir: &Path) -> Result<Manifest> {
    let raw = std::fs::read(dir.join("cortex-plugin.json"))
        .map_err(|_| Error::Invalid("CX-PLUGIN-001 manifest: no cortex-plugin.json".into()))?;
    let m: Manifest = serde_json::from_slice(&raw)
        .map_err(|e| Error::Invalid(format!("CX-PLUGIN-001 manifest: {e}")))?;
    m.validate()?;
    if !dir.join(&m.main).is_file() {
        return Err(Error::Invalid(format!(
            "CX-PLUGIN-001 manifest: {} is missing",
            m.main
        )));
    }
    Ok(m)
}

/// The files of a plugin folder (no hidden files, no symlinks), relative and sorted.
fn files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d)?.flatten() {
            let ft = e.file_type()?;
            let name = e.file_name().to_string_lossy().into_owned();
            if ft.is_symlink() || name.starts_with('.') {
                continue;
            }
            if ft.is_dir() {
                stack.push(e.path());
            } else if let Ok(rel) = e.path().strip_prefix(dir) {
                out.push(rel.to_path_buf());
            }
        }
    }
    out.sort();
    if out.len() > 500 {
        return Err(Error::Invalid(
            "CX-PLUGIN-001 a plugin has at most 500 files".into(),
        ));
    }
    Ok(out)
}

/// SHA-256 over the names and contents of every file: any change gives another hash (07 §8.8).
pub fn files_hash(dir: &Path) -> Result<String> {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    let mut total = 0_u64;
    for rel in files(dir)? {
        let bytes = std::fs::read(dir.join(&rel))?;
        total += bytes.len() as u64;
        h.update(rel.to_string_lossy().as_bytes());
        h.update([0]);
        h.update((bytes.len() as u64).to_le_bytes());
        h.update(&bytes);
    }
    if total > 20 * 1024 * 1024 {
        return Err(Error::Invalid(
            "CX-PLUGIN-001 a plugin is at most 20 MB".into(),
        ));
    }
    Ok(hex::encode(h.finalize()))
}

/// A plugin as the record knows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Plugin {
    /// `plg_…`
    pub id: String,
    /// The manifest's id.
    pub key: String,
    /// The manifest as installed now.
    pub manifest: Manifest,
    /// `installed` (waits for the person's yes), `enabled`, `disabled`.
    pub state: String,
    /// What the person granted (rights, domains, spaces, files hash); `null` before the first yes.
    pub granted: Option<Value>,
    /// Why it was switched off (`memory`, `cpu`, `rate`, `crashed`, `by_you`, `changed`).
    pub disabled_reason: Option<String>,
    /// Hash of the installed files.
    pub files_hash: String,
    /// Folder under the home.
    pub path: String,
    /// ms
    pub installed_at: i64,
    /// ms of the last yes.
    pub granted_at: Option<i64>,
    /// The install dialog's lines.
    pub rights: Vec<String>,
}

impl Plugin {
    /// The rights the person granted (empty before the yes).
    #[must_use]
    pub fn granted_rights(&self) -> Vec<String> {
        self.granted
            .as_ref()
            .and_then(|g| g.get("permissions"))
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The domains the person granted.
    #[must_use]
    pub fn granted_network(&self) -> Vec<String> {
        self.granted
            .as_ref()
            .and_then(|g| g.get("network"))
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The right, granted and asked for by the running manifest; else `CX-PLUGIN-003`.
    pub fn require(&self, right: &str) -> Result<()> {
        if self.state == "enabled"
            && self.manifest.has(right)
            && self.granted_rights().iter().any(|r| r == right)
        {
            Ok(())
        } else {
            Err(denied(right))
        }
    }
}

const SELECT: &str =
    "SELECT id, plugin_key, manifest_json, granted_json, enabled, files_hash, path, \
                      installed_at, granted_at, disabled_reason FROM plugins";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Plugin> {
    let manifest: Manifest = serde_json::from_str(&r.get::<_, String>(2)?).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let granted: Value = serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or(Value::Null);
    let granted_at: Option<i64> = r.get(8)?;
    let enabled: i64 = r.get(4)?;
    let hash: Vec<u8> = r.get(5)?;
    let state = match (granted_at, enabled) {
        (None, _) => "installed",
        (Some(_), 1) => "enabled",
        _ => "disabled",
    };
    Ok(Plugin {
        id: r.get(0)?,
        key: r.get(1)?,
        rights: manifest.rights_text(),
        manifest,
        state: state.into(),
        granted: granted_at.map(|_| granted),
        disabled_reason: r.get(9)?,
        files_hash: String::from_utf8_lossy(&hash).into_owned(),
        path: r.get(6)?,
        installed_at: r.get(7)?,
        granted_at,
    })
}

/// Every plugin, by name.
pub fn list(conn: &Connection) -> Result<Vec<Plugin>> {
    let mut st = conn.prepare(&format!(
        "{SELECT} ORDER BY name COLLATE NOCASE, plugin_key"
    ))?;
    let rows = st.query_map([], row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// One plugin by its manifest id or `plg_…` id.
pub fn get(conn: &Connection, key: &str) -> Result<Plugin> {
    conn.query_row(
        &format!("{SELECT} WHERE plugin_key = ?1 OR id = ?1"),
        [key],
        row,
    )
    .optional()?
    .ok_or_else(|| Error::NotFound(format!("plugin {key}")))
}

/// What an install did.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Installed {
    /// The plugin now.
    pub plugin: Plugin,
    /// It was there before (an update).
    pub update: bool,
    /// Rights or domains the new version asks for beyond what was granted.
    pub widened: Vec<String>,
}

fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    if to.exists() {
        std::fs::remove_dir_all(to)?;
    }
    for rel in files(from)? {
        let dst = to.join(&rel);
        if let Some(p) = dst.parent() {
            std::fs::create_dir_all(p)?;
        }
        std::fs::copy(from.join(&rel), dst)?;
    }
    Ok(())
}

/// Install (or update) a plugin from a folder into `<plugins_dir>/<id>/` (02 §10.1). A new
/// plugin waits in `installed` for the person's yes ([`grant`]). An update with changed files
/// goes back to `installed` as well — off until the person says yes again — and names the rights
/// and domains it adds (02 test 39; 07 §8.8: every change needs a new yes).
pub fn install(conn: &Connection, plugins_dir: &Path, src: &Path, now: i64) -> Result<Installed> {
    let m = read_manifest(src)?;
    let dir = plugins_dir.join(&m.id);
    let src_canon = src.canonicalize()?;
    if dir.exists() && dir.canonicalize()? == src_canon {
        return Err(Error::Invalid(
            "CX-PLUGIN-001 install from a copy outside the plugins folder".into(),
        ));
    }
    let hash = files_hash(src)?;
    let before = get(conn, &m.id).ok();
    copy_dir(src, &dir)?;
    let manifest_json = serde_json::to_string(&m)?;
    let widened: Vec<String> = before.as_ref().map_or_else(Vec::new, |b| {
        let rights = b.granted_rights();
        let nets = b.granted_network();
        m.permissions
            .iter()
            .filter(|p| !rights.contains(p))
            .cloned()
            .chain(
                m.network
                    .iter()
                    .filter(|d| !nets.contains(d))
                    .map(|d| format!("net:{d}")),
            )
            .collect()
    });
    match &before {
        Some(b) if b.files_hash == hash => {
            conn.execute(
                "UPDATE plugins SET manifest_json = ?2, name = ?3, version = ?4 WHERE id = ?1",
                params![b.id, manifest_json, m.name, m.version],
            )?;
        }
        Some(b) => {
            conn.execute(
                "UPDATE plugins SET manifest_json = ?2, name = ?3, version = ?4, files_hash = ?5, \
                   enabled = 0, granted_at = NULL, disabled_reason = 'changed' WHERE id = ?1",
                params![b.id, manifest_json, m.name, m.version, hash.as_bytes()],
            )?;
        }
        None => {
            conn.execute(
                "INSERT INTO plugins(id, plugin_key, name, version, manifest_json, granted_json, spaces, files_hash, \
                   path, enabled, installed_at, granted_at) VALUES (?1,?2,?3,?4,?5,'{}',?6,?7,?8,0,?9,NULL)",
                params![
                    new_id("plg"),
                    m.id,
                    m.name,
                    m.version,
                    manifest_json,
                    serde_json::to_string(&m.spaces)?,
                    hash.as_bytes(),
                    dir.to_string_lossy(),
                    now
                ],
            )?;
        }
    }
    Ok(Installed {
        plugin: get(conn, &m.id)?,
        update: before.is_some(),
        widened,
    })
}

/// The person's yes to exactly these files (the hash the dialog showed): the rights, domains and
/// spaces of the manifest are granted and the plugin is on.
pub fn grant(conn: &Connection, key: &str, files_hash: &str, now: i64) -> Result<Plugin> {
    let p = get(conn, key)?;
    if p.files_hash != files_hash {
        return Err(Error::Invalid(
            "CX-PLUGIN-002 the plugin changed since the dialog showed it; look again".into(),
        ));
    }
    let g = json!({"permissions": p.manifest.permissions, "network": p.manifest.network,
                   "spaces": p.manifest.spaces, "files_hash": p.files_hash});
    conn.execute(
        "UPDATE plugins SET granted_json = ?2, granted_at = ?3, enabled = 1, disabled_reason = NULL, spaces = ?4 WHERE id = ?1",
        params![p.id, g.to_string(), now, serde_json::to_string(&p.manifest.spaces)?],
    )?;
    get(conn, key)
}

/// Switch a granted plugin on or off; `reason` says why it went off.
pub fn set_enabled(conn: &Connection, key: &str, on: bool, reason: Option<&str>) -> Result<Plugin> {
    let p = get(conn, key)?;
    if p.granted_at.is_none() {
        return Err(Error::Invalid(
            "CX-PLUGIN-002 the plugin waits for your yes in Settings → Plugins".into(),
        ));
    }
    conn.execute(
        "UPDATE plugins SET enabled = ?2, disabled_reason = ?3 WHERE id = ?1",
        params![
            p.id,
            i64::from(on),
            if on { None } else { reason.or(Some("by_you")) }
        ],
    )?;
    get(conn, key)
}

/// Remove a plugin: its folder and its storage go; what it wrote stays (02 §10.1 step 4).
pub fn remove(conn: &Connection, key: &str) -> Result<()> {
    let p = get(conn, key)?;
    conn.execute("DELETE FROM plugins WHERE id = ?1", [&p.id])?;
    let dir = PathBuf::from(&p.path);
    if dir.is_dir() {
        std::fs::remove_dir_all(dir)?;
    }
    Ok(())
}

/// The plugin's bundled code as a classic script: its one `export default` becomes the value the
/// host activates. A bundle with other `import`/`export` statements is refused (it is not bundled).
pub fn script(p: &Plugin) -> Result<String> {
    let path = Path::new(&p.path).join(&p.manifest.main);
    let code = std::fs::read_to_string(&path)?;
    if code.len() > 5 * 1024 * 1024 {
        return Err(Error::Invalid(
            "CX-PLUGIN-001 main.js is larger than 5 MB".into(),
        ));
    }
    let mut out = String::with_capacity(code.len() + 64);
    let mut defaults = 0;
    for line in code.lines() {
        let t = line.trim_start();
        if let Some(rest) = t.strip_prefix("export default ") {
            defaults += 1;
            out.push_str("globalThis.__plugin = ");
            out.push_str(rest);
        } else if t.starts_with("import ") || t.starts_with("export ") {
            return Err(Error::Invalid(
                "CX-PLUGIN-001 main.js must be bundled: no import or export besides one export default".into(),
            ));
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    if defaults != 1 {
        return Err(Error::Invalid(
            "CX-PLUGIN-001 main.js needs exactly one export default".into(),
        ));
    }
    Ok(out)
}

/// The plugins folder of a home (`<home>/plugins`, 02 §10.1).
#[must_use]
pub fn dir_of(home_root: &Path) -> PathBuf {
    home_root.join("plugins")
}
