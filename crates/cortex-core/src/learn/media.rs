//! Images and sounds of cards (15 A5, A7), kept in `card_media` by the file name the card's HTML
//! uses. For the review screen a card's media are put inline as `data:` URLs (the window loads
//! nothing by itself), one file at a time and at most [`INLINE_MAX`] bytes each.

use crate::Result;
use base64::Engine as _;
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};

/// Largest file put inline (bigger ones show their name).
pub const INLINE_MAX: usize = 8 * 1024 * 1024;

/// MIME type from the file extension.
#[must_use]
pub fn mime_of(name: &str) -> &'static str {
    let ext = name
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "mp3" => "audio/mpeg",
        "ogg" | "oga" => "audio/ogg",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        _ => "application/octet-stream",
    }
}

/// A safe media name: no folders, no control characters.
#[must_use]
pub fn clean_name(name: &str) -> Option<String> {
    let n = name.rsplit(['/', '\\']).next().unwrap_or_default().trim();
    (!n.is_empty() && n.len() <= 255 && !n.chars().any(char::is_control) && n != "." && n != "..")
        .then(|| n.to_string())
}

/// Store a file (an existing name with the same bytes is kept; other bytes replace it).
pub fn put(conn: &Connection, name: &str, data: &[u8], now: i64) -> Result<String> {
    let name = clean_name(name).ok_or_else(|| super::invalid("a media file needs a name"))?;
    let sha = Sha256::digest(data).to_vec();
    conn.execute(
        "INSERT INTO card_media(name, sha256, mime, size, data, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(name) DO UPDATE SET sha256 = excluded.sha256, mime = excluded.mime,
           size = excluded.size, data = excluded.data WHERE card_media.sha256 <> excluded.sha256",
        params![name, sha, mime_of(&name), super::int(data.len()), data, now],
    )?;
    Ok(name)
}

/// One file's bytes.
pub fn get(conn: &Connection, name: &str) -> Result<Option<Vec<u8>>> {
    Ok(conn
        .query_row("SELECT data FROM card_media WHERE name = ?1", [name], |r| {
            r.get(0)
        })
        .optional()?)
}

/// Number of media files.
pub fn count(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("SELECT count(*) FROM card_media", [], |r| r.get(0))?)
}

/// The media names an HTML text uses (`src="…"` and `[sound:…]`).
#[must_use]
pub fn names_in(html: &str) -> Vec<String> {
    static RE: std::sync::OnceLock<Option<regex::Regex>> = std::sync::OnceLock::new();
    let Some(re) = RE
        .get_or_init(|| {
            regex::Regex::new(r#"(?i)src\s*=\s*["']?([^"'>\s]+)|\[sound:([^\]]+)\]"#).ok()
        })
        .as_ref()
    else {
        return Vec::new();
    };
    let mut out: Vec<String> = re
        .captures_iter(html)
        .filter_map(|c| c.get(1).or_else(|| c.get(2)))
        .map(|m| m.as_str().to_string())
        .filter(|n| !n.contains(':') && !n.starts_with("//"))
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Put a card's media inline: `src="cell.png"` → `src="data:image/png;base64,…"`, `[sound:x.mp3]`
/// → an audio player.
pub fn inline(conn: &Connection, html: &str) -> Result<String> {
    let mut out = html.to_string();
    for name in names_in(html) {
        let row: Option<(String, Vec<u8>)> = conn
            .query_row(
                "SELECT mime, data FROM card_media WHERE name = ?1 AND size <= ?2",
                params![name, super::int(INLINE_MAX)],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let url = row.map(|(mime, data)| {
            format!(
                "data:{mime};base64,{}",
                base64::engine::general_purpose::STANDARD.encode(data)
            )
        });
        let sound = format!("[sound:{name}]");
        if out.contains(&sound) {
            let player = url.as_ref().map_or_else(
                || {
                    format!(
                        "<span class=\"missing-media\">{}</span>",
                        super::template::escape(&name)
                    )
                },
                |u| format!("<audio class=\"card-audio\" controls src=\"{u}\"></audio>"),
            );
            out = out.replace(&sound, &player);
        }
        if let Some(u) = url {
            for q in ['"', '\''] {
                out = out.replace(&format!("src={q}{name}{q}"), &format!("src={q}{u}{q}"));
            }
            out = out.replace(&format!("src={name}"), &format!("src=\"{u}\""));
        }
    }
    Ok(out)
}
