//! Pocket export (02 §1.5; Pocket closed in 2025, its exports remain): `ril_export.html`
//! (`<h1>Unread</h1>`/`<h1>Read Archive</h1>` lists of `<a href time_added tags>`) or the later
//! CSV (`title,url,time_added,cursor,tags,status`). A saved link is one record of the export's
//! conversation: other people's words (`quoted`), the address normalised (tracking parameters
//! gone), `claimed_at` = `time_added`. The page itself is not loaded (no network); it can be
//! saved into the Reader later.

use super::text::{self, FileOptions};
use super::tools_common as tc;
use super::{NormConversation, NormMessage, Parsed, Sniff};
use crate::error::Result;
use serde_json::json;
use std::path::Path;

/// `sources.kind`.
pub const KIND: &str = "pocket";
/// Dedupe family of the kind.
pub const FAMILY: &str = "reading";
/// Goes to `records.meta.pv`.
pub const PARSER_VERSION: u32 = 1;

/// Recognise the HTML export by its title, the CSV by its header.
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    let t = tc::head_text(&s.head)?;
    if t.contains("<title>Pocket Export</title>") {
        return Some(0.97);
    }
    tc::first_line(&s.head)
        .filter(|l| l.starts_with("title,url,time_added"))
        .map(|_| 0.95)
}

/// Parse with the defaults.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    parse_with(path, &FileOptions::default())
}

fn link(url: &str, title: &str, added: Option<i64>, tags: &[String], status: &str) -> NormMessage {
    let url = super::web::normalize_url(url);
    let title = if title.trim().is_empty() {
        url.clone()
    } else {
        title.trim().to_string()
    };
    let at = added.map(|s| tc::at_ms(s * 1000, "time_added"));
    tc::item(
        format!("url:{url}"),
        tc::QUOTED,
        format!("{title}\n{url}"),
        at.as_ref(),
        json!({"url": url, "status": status, "tags": tags, "saved_link": true}),
    )
}

fn unescape(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

/// Parse an export.
pub fn parse_with(path: &Path, _opts: &FileOptions<'_>) -> Result<Vec<Parsed>> {
    static A: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#"(?s)<h1>(.*?)</h1>|<a\s+href="([^"]+)"([^>]*)>(.*?)</a>"#).ok()
    });
    static ATTR: std::sync::LazyLock<Option<regex::Regex>> =
        std::sync::LazyLock::new(|| regex::Regex::new(r#"(\w+)="([^"]*)""#).ok());
    let raw = tc::read_entry(path, |n| tc::has_ext(n, &["html", "csv"]))?;
    let (content, _) = text::decode(&raw);
    let mut messages = Vec::new();
    if content.contains("<title>Pocket Export</title>") {
        let (Some(re), Some(attr)) = (A.as_ref(), ATTR.as_ref()) else {
            return Ok(Vec::new());
        };
        let mut status = "unread".to_string();
        for c in re.captures_iter(&content) {
            if let Some(h) = c.get(1) {
                status = if h.as_str().to_lowercase().contains("archive") {
                    "archive"
                } else {
                    "unread"
                }
                .into();
                continue;
            }
            let attrs: std::collections::HashMap<String, String> = attr
                .captures_iter(c.get(3).map_or("", |m| m.as_str()))
                .map(|a| (a[1].to_string(), unescape(&a[2])))
                .collect();
            let tags: Vec<String> = attrs
                .get("tags")
                .map(|t| {
                    t.split(',')
                        .filter(|x| !x.is_empty())
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            messages.push(link(
                &unescape(&c[2]),
                &unescape(c.get(4).map_or("", |m| m.as_str())),
                attrs.get("time_added").and_then(|t| t.parse().ok()),
                &tags,
                &status,
            ));
        }
    } else {
        let (header, rows) = tc::table(&content);
        if !header.iter().any(|h| h == "url") {
            return Err(text::not_a("a Pocket export"));
        }
        for r in rows {
            let g = |k: &str| r.get(k).map_or("", String::as_str);
            if g("url").is_empty() {
                continue;
            }
            let tags: Vec<String> = g("tags")
                .split('|')
                .filter(|x| !x.is_empty())
                .map(str::to_string)
                .collect();
            messages.push(link(
                g("url"),
                g("title"),
                g("time_added").parse().ok(),
                &tags,
                g("status"),
            ));
        }
    }
    Ok(tc::versioned(
        vec![Parsed {
            conv: NormConversation {
                external_id: "pocket".into(),
                title: Some("Pocket".into()),
                meta: json!({"saved_links": messages.len()}),
                ..NormConversation::default()
            },
            messages,
        }],
        PARSER_VERSION,
    ))
}
