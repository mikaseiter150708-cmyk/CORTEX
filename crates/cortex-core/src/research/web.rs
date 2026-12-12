//! The web side of Research (02 §7.1 step 4) behind one seam, [`WebSearch`]: search a query, load a
//! page. Which provider runs is the person's choice (`research.web.provider`), and only when the way
//! out `research.web` is on ([`from_settings`]); with it off there is no provider at all and nothing
//! can leave the Mac.
//!
//! * [`SearxNg`] — a `SearXNG` instance the person names (their own, or one they trust); JSON API,
//!   no key. Pages are loaded with [`crate::ingest::web::fetch`] (http(s) only, 20 s, 10 MiB, no
//!   cookies, no script, never a private address). Never called by tests.
//! * [`FixtureWeb`] — invented pages from memory or a folder, for tests and the demo record; it logs
//!   every request it receives, so a test can read exactly what would have left (02 test 28).
//! * [`Offline`] — the provider when the Mac is offline: every request fails as offline.
#![allow(
    clippy::format_push_string,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::type_complexity,
    clippy::format_collect,
    reason = "texts built up from parts, steps of the spec kept in one function, SQL rows as tuples"
)]

use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;

/// A search hit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebHit {
    /// Address.
    pub url: String,
    /// Title as the search service gave it.
    pub title: String,
    /// The service's snippet (not used for answers).
    #[serde(default)]
    pub snippet: String,
}

/// A loaded page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebPage {
    /// Final address.
    pub url: String,
    /// The HTML.
    pub html: String,
    /// When it was loaded, ms.
    pub fetched_at: i64,
}

/// Why the web part failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebError {
    /// No connection.
    Offline,
    /// The service answered with an error.
    Failed(String),
}

/// A web search provider.
pub trait WebSearch: Send + Sync {
    /// Shown in the preview (`SearXNG at search.example.org`).
    fn name(&self) -> String;
    /// Search one query (the query is all that leaves).
    fn search(&self, query: &str, max: usize) -> std::result::Result<Vec<WebHit>, WebError>;
    /// Load one page of a hit.
    fn fetch(&self, url: &str, now: i64) -> std::result::Result<WebPage, WebError>;
}

/// Always offline.
#[derive(Debug, Default, Clone, Copy)]
pub struct Offline;

impl WebSearch for Offline {
    fn name(&self) -> String {
        "offline".into()
    }
    fn search(&self, _q: &str, _max: usize) -> std::result::Result<Vec<WebHit>, WebError> {
        Err(WebError::Offline)
    }
    fn fetch(&self, _url: &str, _now: i64) -> std::result::Result<WebPage, WebError> {
        Err(WebError::Offline)
    }
}

/// One invented page of a [`FixtureWeb`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixturePage {
    /// Address.
    pub url: String,
    /// Title.
    pub title: String,
    /// Words that make a query find it.
    pub keywords: Vec<String>,
    /// The page.
    #[serde(default)]
    pub html: String,
    /// Or a file (relative to the fixture folder) that holds it.
    #[serde(default)]
    pub file: Option<String>,
}

/// Invented web pages; every request is logged.
#[derive(Debug, Default)]
pub struct FixtureWeb {
    pages: Vec<FixturePage>,
    /// Requests as they arrived: `search <query>` or `fetch <url>`.
    log: Mutex<Vec<String>>,
    /// Behave like a failing service.
    pub failing: bool,
}

impl FixtureWeb {
    /// From pages in memory.
    #[must_use]
    pub fn new(pages: Vec<FixturePage>) -> Self {
        Self {
            pages,
            ..Self::default()
        }
    }

    /// From `<dir>/web.json` (`{"pages": [FixturePage…]}`); `file` paths are read from `dir`.
    pub fn from_dir(dir: &Path) -> Result<Self> {
        #[derive(Deserialize)]
        struct File {
            pages: Vec<FixturePage>,
        }
        let f: File = serde_json::from_slice(&std::fs::read(dir.join("web.json"))?)?;
        let mut pages = f.pages;
        for p in &mut pages {
            if let Some(file) = &p.file {
                if file.contains("..") || file.starts_with('/') {
                    return Err(Error::Invalid(
                        "fixture files stay inside their folder".into(),
                    ));
                }
                p.html = std::fs::read_to_string(dir.join(file))?;
            }
        }
        Ok(Self::new(pages))
    }

    /// Everything that was asked of this provider.
    #[must_use]
    pub fn requests(&self) -> Vec<String> {
        self.log.lock().map(|l| l.clone()).unwrap_or_default()
    }
}

impl WebSearch for FixtureWeb {
    fn name(&self) -> String {
        "invented web pages (fixtures)".into()
    }

    fn search(&self, query: &str, max: usize) -> std::result::Result<Vec<WebHit>, WebError> {
        if let Ok(mut l) = self.log.lock() {
            l.push(format!("search {query}"));
        }
        if self.failing {
            return Err(WebError::Failed("HTTP 503".into()));
        }
        let words: Vec<String> = query
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect();
        let mut scored: Vec<(usize, usize)> = self
            .pages
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let hit = p
                    .keywords
                    .iter()
                    .filter(|k| words.contains(&k.to_lowercase()))
                    .count();
                (i, hit)
            })
            .filter(|(_, h)| *h > 0)
            .collect();
        scored.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        Ok(scored
            .into_iter()
            .take(max)
            .map(|(i, _)| WebHit {
                url: self.pages[i].url.clone(),
                title: self.pages[i].title.clone(),
                snippet: String::new(),
            })
            .collect())
    }

    fn fetch(&self, url: &str, now: i64) -> std::result::Result<WebPage, WebError> {
        if let Ok(mut l) = self.log.lock() {
            l.push(format!("fetch {url}"));
        }
        if self.failing {
            return Err(WebError::Failed("HTTP 503".into()));
        }
        self.pages
            .iter()
            .find(|p| p.url == url)
            .map(|p| WebPage {
                url: p.url.clone(),
                html: p.html.clone(),
                fetched_at: now,
            })
            .ok_or_else(|| WebError::Failed(format!("HTTP 404 for {url}")))
    }
}

/// A `SearXNG` instance chosen by the person (`{"kind": "searxng", "url": "https://…"}`).
#[derive(Debug, Clone)]
pub struct SearxNg {
    base: String,
}

impl SearxNg {
    /// For a base address (`https://search.example.org`).
    pub fn new(base: &str) -> Result<Self> {
        let b = base.trim().trim_end_matches('/');
        if !(b.starts_with("https://") || b.starts_with("http://")) {
            return Err(Error::Invalid(
                "the search service is an http(s) address".into(),
            ));
        }
        Ok(Self {
            base: b.to_string(),
        })
    }
}

fn percent(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else if b == b' ' {
            out.push('+');
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

impl WebSearch for SearxNg {
    fn name(&self) -> String {
        format!(
            "SearXNG at {}",
            self.base
                .trim_start_matches("https://")
                .trim_start_matches("http://")
        )
    }

    fn search(&self, query: &str, max: usize) -> std::result::Result<Vec<WebHit>, WebError> {
        #[derive(Deserialize)]
        struct R {
            #[serde(default)]
            results: Vec<WebHit>,
        }
        let url = format!("{}/search?q={}&format=json", self.base, percent(query));
        let agent = ureq::AgentBuilder::new()
            .timeout(std::time::Duration::from_secs(20))
            .redirects(2)
            .user_agent(&format!("CORTEX/{} (+local)", crate::VERSION))
            .build();
        let resp = agent.get(&url).call().map_err(|e| match e {
            ureq::Error::Transport(t) => {
                if t.kind() == ureq::ErrorKind::Dns || t.kind() == ureq::ErrorKind::ConnectionFailed
                {
                    WebError::Offline
                } else {
                    WebError::Failed(t.to_string())
                }
            }
            ureq::Error::Status(code, _) => WebError::Failed(format!("HTTP {code}")),
        })?;
        let mut body = String::new();
        std::io::Read::read_to_string(
            &mut std::io::Read::take(resp.into_reader(), 4 * 1024 * 1024),
            &mut body,
        )
        .map_err(|e| WebError::Failed(e.to_string()))?;
        let r: R = serde_json::from_str(&body)
            .map_err(|e| WebError::Failed(format!("not the SearXNG JSON format: {e}")))?;
        Ok(r.results.into_iter().take(max).collect())
    }

    fn fetch(&self, url: &str, _now: i64) -> std::result::Result<WebPage, WebError> {
        let page = crate::ingest::web::fetch(url, false, &crate::clock::SystemClock)
            .map_err(|e| WebError::Failed(e.to_string()))?;
        Ok(WebPage {
            url: page.url,
            html: String::from_utf8_lossy(&page.body).to_string(),
            fetched_at: page.fetched_at_ms,
        })
    }
}

/// The settings keys of the way out.
pub const SETTING_ON: &str = "research.web";
/// `{"kind": "searxng", "url": "…"}` or null.
pub const SETTING_PROVIDER: &str = "research.web.provider";

/// The provider the person chose, only when the way out is on. `None`: the web part cannot run.
pub fn from_settings(conn: &rusqlite::Connection) -> Result<Option<Box<dyn WebSearch>>> {
    let on = crate::db::get_setting(conn, SETTING_ON)?
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !on {
        return Ok(None);
    }
    let p = crate::db::get_setting(conn, SETTING_PROVIDER)?.unwrap_or(serde_json::Value::Null);
    match p.get("kind").and_then(serde_json::Value::as_str) {
        Some("searxng") => {
            let url = p
                .get("url")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            Ok(Some(Box::new(SearxNg::new(url)?)))
        }
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixtures_find_by_keyword_and_log_everything() {
        let w = FixtureWeb::new(vec![FixturePage {
            url: "https://example.org/a".into(),
            title: "A".into(),
            keywords: vec!["sync".into()],
            html: "<p>x</p>".into(),
            file: None,
        }]);
        assert_eq!(w.search("sync server", 5).unwrap().len(), 1);
        assert_eq!(w.search("nothing", 5).unwrap(), Vec::<WebHit>::new());
        assert!(w.fetch("https://example.org/a", 1).is_ok());
        assert_eq!(
            w.requests(),
            vec![
                "search sync server",
                "search nothing",
                "fetch https://example.org/a"
            ]
        );
        assert_eq!(Offline.search("x", 1), Err(WebError::Offline));
    }

    #[test]
    fn searxng_needs_http_and_encodes() {
        assert!(SearxNg::new("ftp://x").is_err());
        assert_eq!(
            SearxNg::new("https://s.example/").unwrap().name(),
            "SearXNG at s.example"
        );
        assert_eq!(percent("sync server ä"), "sync+server+%C3%A4");
    }
}
