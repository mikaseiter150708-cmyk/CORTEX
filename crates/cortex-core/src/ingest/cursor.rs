//! Cursor (04 §15.5): the `SQLite` key-value stores `state.vscdb` under
//! `…/Cursor/User/globalStorage/` and `…/User/workspaceStorage/<hash>/` (with `workspace.json`,
//! which names the project folder).
//!
//! - Composer / agent chats: table `cursorDiskKV`, key `composerData:<composerId>` with either the
//!   bubbles inline (`conversation`) or only their headers (`fullConversationHeadersOnly`) plus one
//!   key `bubbleId:<composerId>:<bubbleId>` per bubble.
//! - The old chat: table `ItemTable`, key `workbench.panel.aichat.view.aichat.chatdata` with tabs.
//!
//! The database of a running app is never opened in place: it is copied (with `-wal` and `-shm`)
//! into a private working folder and the copy is opened read-only (04 §S1). Cursor changes its keys
//! often, so everything that looks like a chat but has an unknown shape is counted as
//! `W_FORMAT_VARIANT` instead of being guessed at.

use super::antigravity::common::{
    best_of, clean_title, epoch_ms, files_under, json_or_text, name_of, sha8, sort_oldest_first,
    title_from, tool_line, Tally, MAX_LINE,
};
pub use super::antigravity::{Part, Scan};
use super::{NormConversation, NormMessage, Parsed, Sniff};
use crate::error::{Error, Result};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

/// `sources.kind` (04 §15.0).
pub const KIND: &str = "cursor";
/// Dedupe family of `source_kinds`.
pub const FAMILY: &str = "cursor";
/// Parser version (`records.meta.pv`).
pub const PARSER_VERSION: u32 = 1;

const OLD_CHAT_KEY: &str = "workbench.panel.aichat.view.aichat.chatdata";
const COMPOSER_LIST_KEY: &str = "composer.composerData";
const SQLITE_MAGIC: &[u8] = b"SQLite format 3\0";

/// Recognise a Cursor state database (or a folder that holds one) by content: an `SQLite` file whose
/// schema has the table `cursorDiskKV`. A database with only `ItemTable` is the store of any
/// VS-Code-like editor; that is a weak sign and needs a question.
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    if s.head.is_empty() && !s.dir_entries.is_empty() {
        let mut dbs: Vec<&String> = s
            .dir_entries
            .iter()
            .filter(|e| e.rsplit('/').next() == Some("state.vscdb"))
            .collect();
        dbs.sort();
        let workspace = s.dir_entries.iter().any(|e| e == "workspace.json");
        let files: Vec<PathBuf> = dbs.iter().take(8).map(|e| s.path.join(e)).collect();
        return best_of(&files, &sniff_head).map(|c| if workspace { c.max(0.5) } else { c });
    }
    sniff_head(&s.head)
}

fn sniff_head(head: &[u8]) -> Option<f32> {
    if !head.starts_with(SQLITE_MAGIC) {
        return None;
    }
    let has = |needle: &[u8]| head.windows(needle.len()).any(|w| w == needle);
    if has(b"cursorDiskKV") {
        Some(0.9)
    } else if has(b"ItemTable") {
        Some(0.4)
    } else {
        None
    }
}

/// Parse a `state.vscdb` or a folder with such databases (a workspace folder, `User/`, or the
/// Cursor folder). The databases are copied into a private temporary folder that is removed again.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    Ok(scan(path)?.parsed)
}

/// Like [`parse`], with the warning counters of the whole scan.
pub fn scan(path: &Path) -> Result<Scan> {
    let work = WorkDir::new()?;
    scan_in(path, &work.0)
}

/// Like [`scan`], with the working folder for the database copies given by the caller
/// (`<CORTEX_HOME>/imports/<job_id>/`, 04 §S1). The copies are removed again; the folder stays.
pub fn scan_in(path: &Path, workdir: &Path) -> Result<Scan> {
    let dbs = if std::fs::metadata(path)?.is_dir() {
        files_under(path, 4, &|p| name_of(p) == "state.vscdb")
    } else {
        vec![path.to_path_buf()]
    };
    let mut scan = Scan::default();
    let mut found: Vec<(Option<String>, Vec<Parsed>)> = Vec::new();
    let mut project_of: BTreeMap<String, String> = BTreeMap::new();
    for (i, db) in dbs.iter().enumerate() {
        let folder = workspace_folder(db);
        let dir = workdir.join(format!("db{i}"));
        let read = copy_db(db, &dir).and_then(|copy| read_db(&copy, &mut scan));
        // The copy holds the person's chats in the clear: it goes away whatever happened.
        let _ = std::fs::remove_dir_all(&dir);
        match read {
            Ok((listed, convs)) => {
                if let Some(f) = &folder {
                    for id in listed {
                        project_of.insert(id, f.clone());
                    }
                }
                found.push((folder, convs));
            }
            Err(e) if dbs.len() == 1 => return Err(e),
            Err(_) => scan.warn("W_PARSE_UNIT"),
        }
    }
    for (folder, convs) in found {
        for mut p in convs {
            p.conv.project_path = project_of
                .get(&p.conv.external_id)
                .cloned()
                .or_else(|| folder.clone());
            scan.parsed.push(p);
        }
    }
    sort_oldest_first(&mut scan.parsed);
    Ok(scan)
}

/// A private folder under the system's temporary folder, removed when dropped.
struct WorkDir(PathBuf);

impl WorkDir {
    fn new() -> Result<Self> {
        let dir = std::env::temp_dir().join(format!("cortex-{}", crate::ids::new_id("imp")));
        make_private_dir(&dir)?;
        Ok(WorkDir(dir))
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn make_private_dir(dir: &Path) -> std::io::Result<()> {
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        b.mode(0o700);
    }
    b.create(dir)
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(suffix);
    PathBuf::from(s)
}

/// Copy the database with its `-wal` and `-shm` files; if the main file grew or shrank while it was
/// copied, try again (up to three times, 04 §S1).
fn copy_db(src: &Path, dir: &Path) -> Result<PathBuf> {
    make_private_dir(dir)?;
    let dst = dir.join("state.vscdb");
    for _ in 0..3 {
        let before = std::fs::metadata(src)?.len();
        std::fs::copy(src, &dst)?;
        for suffix in ["-wal", "-shm"] {
            let (from, to) = (with_suffix(src, suffix), with_suffix(&dst, suffix));
            if from.is_file() {
                std::fs::copy(&from, &to)?;
            } else if to.exists() {
                std::fs::remove_file(&to)?;
            }
        }
        if std::fs::metadata(src)?.len() == before {
            return Ok(dst);
        }
    }
    Err(Error::Invalid(
        "E_DB_BUSY: the database kept changing while it was copied".into(),
    ))
}

/// The project folder of a workspace database: `workspace.json` next to it
/// (`{"folder": "file:///Users/lena/code/atlas"}`). Remote workspaces have no local folder.
fn workspace_folder(db: &Path) -> Option<String> {
    let raw = std::fs::read(db.parent()?.join("workspace.json")).ok()?;
    let v: Value = serde_json::from_slice(&raw).ok()?;
    let uri = v.get("folder").and_then(Value::as_str)?;
    let path = uri.strip_prefix("file://")?;
    let path = path.strip_prefix("localhost").unwrap_or(path);
    path.starts_with('/').then(|| percent_decode(path))
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%')
            .then(|| b.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        if let Some(byte) = hex {
            out.push(byte);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn json_value(row: &rusqlite::Row<'_>, idx: usize) -> Option<Value> {
    let bytes = row.get_ref(idx).ok()?.as_bytes().ok()?;
    if bytes.len() > MAX_LINE {
        return None;
    }
    serde_json::from_slice(bytes).ok()
}

fn item(conn: &Connection, key: &str) -> Result<Option<Value>> {
    Ok(conn
        .query_row("SELECT value FROM ItemTable WHERE key = ?1", [key], |r| {
            Ok(json_value(r, 0))
        })
        .optional()?
        .flatten())
}

/// Read one database copy: the composer ids its workspace lists, and its conversations.
fn read_db(copy: &Path, scan: &mut Scan) -> Result<(Vec<String>, Vec<Parsed>)> {
    let conn = Connection::open_with_flags(
        copy,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let tables: HashSet<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")?
        .query_map([], |r| r.get::<_, String>(0))?
        .filter_map(std::result::Result::ok)
        .collect();
    let mut listed = Vec::new();
    let mut convs = Vec::new();
    if tables.contains("ItemTable") {
        if let Some(v) = item(&conn, COMPOSER_LIST_KEY)? {
            listed.extend(
                v.get("allComposers")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|c| c.get("composerId").and_then(Value::as_str))
                    .map(str::to_string),
            );
        }
        if let Some(v) = item(&conn, OLD_CHAT_KEY)? {
            old_chat(&v, scan, &mut convs);
        }
        variants(&conn, "ItemTable", scan)?;
    }
    if tables.contains("cursorDiskKV") {
        let mut composers = conn.prepare(
            "SELECT key, value FROM cursorDiskKV WHERE key LIKE 'composerData:%' ORDER BY key",
        )?;
        let mut bubble = conn.prepare("SELECT value FROM cursorDiskKV WHERE key = ?1")?;
        let mut rows = composers.query([])?;
        while let Some(row) = rows.next()? {
            let key: String = row.get(0)?;
            let Some(v) = json_value(row, 1) else {
                scan.warn("W_PARSE_UNIT");
                continue;
            };
            let mut tally = Tally::default();
            let parsed = composer(&key, &v, &mut bubble, &mut tally)?;
            scan.absorb(&tally);
            if let Some(mut p) = parsed {
                tally.stamp(&mut p.conv.meta);
                convs.push(p);
            }
        }
        variants(&conn, "cursorDiskKV", scan)?;
    }
    Ok((listed, convs))
}

/// Count values under chat-like keys (`composer`, `bubble`, `aichat`) that are not one of the known
/// forms but carry `text` and `type` fields: a new format variant, shown instead of guessed (04 §15.5).
fn variants(conn: &Connection, table: &str, scan: &mut Scan) -> Result<()> {
    let sql = format!(
        "SELECT value FROM {table}
          WHERE (key LIKE '%composer%' OR key LIKE '%bubble%' OR key LIKE '%aichat%')
            AND key NOT LIKE 'composerData:%' AND key NOT LIKE 'bubbleId:%'
            AND key NOT IN ('{OLD_CHAT_KEY}', '{COMPOSER_LIST_KEY}')"
    );
    let mut st = conn.prepare(&sql)?;
    let mut rows = st.query([])?;
    while let Some(row) = rows.next()? {
        if json_value(row, 0).is_some_and(|v| has_text_and_type(&v, 0)) {
            scan.warn("W_FORMAT_VARIANT");
        }
    }
    Ok(())
}

fn has_text_and_type(v: &Value, depth: u8) -> bool {
    match v {
        Value::Object(o) => {
            (o.contains_key("text") && o.contains_key("type"))
                || (depth < 4 && o.values().any(|x| has_text_and_type(x, depth + 1)))
        }
        Value::Array(a) => depth < 4 && a.iter().take(50).any(|x| has_text_and_type(x, depth + 1)),
        _ => false,
    }
}

/// `true` = the person, `false` = the AI (`1` / `2`, or `user` / `ai`).
fn is_user(v: Option<&Value>) -> Option<bool> {
    match v {
        Some(Value::Number(n)) => match n.as_i64() {
            Some(1) => Some(true),
            Some(2) => Some(false),
            _ => None,
        },
        Some(Value::String(s)) => match s.as_str() {
            "user" | "human" | "1" => Some(true),
            "ai" | "assistant" | "2" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn bubble_text(b: &Value) -> String {
    ["text", "rawText"]
        .iter()
        .find_map(|k| {
            b.get(*k)
                .and_then(Value::as_str)
                .filter(|t| !t.trim().is_empty())
        })
        .unwrap_or("")
        .to_string()
}

/// The bubbles of one composer: inline (`conversation`) or looked up by header. `None`: the
/// composer has neither form (`W_FORMAT_VARIANT`).
fn composer_bubbles(
    id: &str,
    v: &Value,
    bubble: &mut rusqlite::Statement<'_>,
    tally: &mut Tally,
) -> Result<Option<Vec<(String, Value)>>> {
    let mut bubbles: Vec<(String, Value)> = Vec::new();
    let inline = v.get("conversation").and_then(Value::as_array);
    let headers = v
        .get("fullConversationHeadersOnly")
        .and_then(Value::as_array);
    if let Some(list) = inline.filter(|l| !l.is_empty()) {
        for (i, b) in list.iter().enumerate() {
            let bid = ["bubbleId", "id"]
                .iter()
                .find_map(|k| b.get(*k).and_then(Value::as_str))
                .map_or_else(|| format!("i{i}"), str::to_string);
            bubbles.push((bid, b.clone()));
        }
    } else if let Some(list) = headers {
        for h in list {
            let Some(bid) = h.get("bubbleId").and_then(Value::as_str) else {
                tally.warn("W_PARSE_UNIT");
                continue;
            };
            let found = bubble
                .query_row([format!("bubbleId:{id}:{bid}")], |r| Ok(json_value(r, 0)))
                .optional()?
                .flatten();
            let Some(mut b) = found else {
                tally.warn("W_PARSE_UNIT");
                continue;
            };
            if b.get("type").is_none() {
                if let (Some(o), Some(t)) = (b.as_object_mut(), h.get("type")) {
                    o.insert("type".into(), t.clone());
                }
            }
            bubbles.push((bid.to_string(), b));
        }
    } else if inline.is_none() {
        tally.warn("W_FORMAT_VARIANT");
        return Ok(None);
    }
    Ok(Some(bubbles))
}

/// One composer with its bubbles.
fn composer(
    key: &str,
    v: &Value,
    bubble: &mut rusqlite::Statement<'_>,
    tally: &mut Tally,
) -> Result<Option<Parsed>> {
    let id = v
        .get("composerId")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| key.strip_prefix("composerData:"))
        .unwrap_or(key)
        .to_string();
    let Some(bubbles) = composer_bubbles(&id, v, bubble, tally)? else {
        return Ok(None);
    };
    let created = v.get("createdAt").and_then(epoch_ms).map(|(ms, _)| ms);
    let mut conv = NormConversation {
        external_id: id.clone(),
        title: v
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(clean_title),
        meta: serde_json::json!({"cursor": "composer"}),
        ..NormConversation::default()
    };
    let mut out = Vec::new();
    for (i, (bid, b)) in bubbles.iter().enumerate() {
        let step = i64::try_from(i).unwrap_or(0);
        let fallback = created.map(|c| c + step);
        if !bubble_messages(&format!("{id}#{bid}"), b, fallback, &mut conv, &mut out) {
            tally.unknown_types += 1;
        }
    }
    if out.is_empty() {
        return Ok(None);
    }
    Ok(Some(Parsed {
        conv,
        messages: out,
    }))
}

/// Records of one bubble: its text (`user` / `human` or `assistant` / `machine`) and its tool call
/// with the result (`machine`). Time: the bubble's own, else `fallback` (composer time + position).
/// Returns `false` when the bubble type is unknown.
fn bubble_messages(
    ext: &str,
    b: &Value,
    fallback: Option<i64>,
    conv: &mut NormConversation,
    out: &mut Vec<NormMessage>,
) -> bool {
    let own = b
        .get("createdAt")
        .and_then(epoch_ms)
        .or_else(|| b.pointer("/timingInfo/clientStartTime").and_then(epoch_ms));
    let at = own.as_ref().map(|(ms, _)| *ms).or(fallback);
    let mut meta = serde_json::json!({});
    if own.is_none() && at.is_some() {
        meta["claimed_at_from"] = serde_json::json!("composer");
    }
    if let Some(tz) = own.and_then(|(_, tz)| tz) {
        meta["tz"] = serde_json::json!(tz);
    }
    // Cursor rewrites bubbles in place (streaming, edits): the text hash makes a changed bubble a
    // new version instead of an exact duplicate.
    let msg = |part: u16, speaker: &str, author: &str, text: String| NormMessage {
        external_id: ext.to_string(),
        part,
        speaker: speaker.into(),
        author: author.into(),
        claimed_at_ms: at,
        dedupe_extra: Some(sha8(&text)),
        text,
        meta: meta.clone(),
        ..NormMessage::default()
    };
    let Some(user) = is_user(b.get("type")) else {
        return false;
    };
    let text = bubble_text(b);
    if !text.is_empty() {
        if user {
            conv.derived_title.get_or_insert_with(|| title_from(&text));
            out.push(msg(0, "user", "human", text));
        } else {
            let model = b
                .pointer("/modelInfo/modelName")
                .or_else(|| b.get("modelType"))
                .and_then(Value::as_str)
                .map(str::to_string);
            if conv.model.is_none() {
                conv.model.clone_from(&model);
            }
            let mut m = msg(0, "assistant", "machine", text);
            m.display_name = model;
            out.push(m);
        }
    }
    if let Some(tool) = b.get("toolFormerData").filter(|t| t.is_object()) {
        let name = tool.get("name").and_then(Value::as_str).unwrap_or("tool");
        let args = json_or_text(tool.get("rawArgs").or_else(|| tool.get("params")));
        let status = tool.get("status").and_then(Value::as_str);
        let mut m = msg(1, "machine", "machine", tool_line(name, &args));
        m.display_name = Some(name.to_string());
        m.meta["tool"] = serde_json::json!(name);
        m.meta["status"] = serde_json::json!(status);
        let failed = matches!(status, Some("error" | "failed"));
        if failed {
            m.kind_hint = Some("error".into());
        }
        out.push(m);
        if let Some(result) = tool
            .get("result")
            .and_then(Value::as_str)
            .filter(|r| !r.trim().is_empty())
        {
            let mut r = msg(2, "machine", "machine", result.to_string());
            r.display_name = Some("tool_result".into());
            if failed {
                r.kind_hint = Some("error".into());
            }
            out.push(r);
        }
    }
    true
}

/// The old chat panel: `{"tabs": [{"tabId", "chatTitle", "bubbles": [{"type", "text", …}]}]}`.
/// Bubbles have no ids and no times: the id is the position in the tab, the date stays unknown
/// (`W_NO_TIMESTAMPS`) unless the tab itself carries a time.
fn old_chat(v: &Value, scan: &mut Scan, convs: &mut Vec<Parsed>) {
    let Some(tabs) = v.get("tabs").and_then(Value::as_array) else {
        if has_text_and_type(v, 0) {
            scan.warn("W_FORMAT_VARIANT");
        }
        return;
    };
    for (t, tab) in tabs.iter().enumerate() {
        let id = tab
            .get("tabId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map_or_else(|| format!("aichat-tab-{t}"), str::to_string);
        let tab_at = ["lastSendTime", "createdAt"]
            .iter()
            .find_map(|k| tab.get(*k).and_then(epoch_ms))
            .map(|(ms, _)| ms);
        let mut tally = Tally::default();
        let mut conv = NormConversation {
            external_id: id.clone(),
            title: tab
                .get("chatTitle")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .map(clean_title),
            meta: serde_json::json!({"cursor": "aichat"}),
            ..NormConversation::default()
        };
        let mut out = Vec::new();
        for (i, b) in tab
            .get("bubbles")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
        {
            let Some(user) = is_user(b.get("type")) else {
                tally.unknown_types += 1;
                continue;
            };
            let text = bubble_text(b);
            if text.is_empty() {
                continue;
            }
            let model = b.get("modelType").and_then(Value::as_str);
            if !user && conv.model.is_none() {
                conv.model = model.map(str::to_string);
            }
            if user {
                conv.derived_title.get_or_insert_with(|| title_from(&text));
            }
            out.push(NormMessage {
                external_id: format!("{id}#{i}"),
                part: 0,
                speaker: if user { "user" } else { "assistant" }.into(),
                author: if user { "human" } else { "machine" }.into(),
                display_name: model.filter(|_| !user).map(str::to_string),
                claimed_at_ms: tab_at,
                dedupe_extra: Some(sha8(&text)),
                text,
                meta: if tab_at.is_some() {
                    serde_json::json!({"claimed_at_from": "tab"})
                } else {
                    serde_json::json!({})
                },
                ..NormMessage::default()
            });
        }
        if out.is_empty() {
            continue;
        }
        if tab_at.is_none() {
            tally.warn("W_NO_TIMESTAMPS");
        }
        tally.stamp(&mut conv.meta);
        scan.absorb(&tally);
        convs.push(Parsed {
            conv,
            messages: out,
        });
    }
}
