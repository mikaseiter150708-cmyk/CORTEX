//! Sharing (15 B2 "Teilen"): a notebook as a self-contained folder in the record's `exports/`:
//! `index.html` (one page, inline CSS in the CORTEX look, no script, no outside link), the same as
//! `notebook.json`, and the audio scripts as plain text. Nothing is uploaded: the person decides
//! where the folder goes.

use super::text::Footnote;
use crate::error::{Error, Result};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// What was written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exported {
    /// Folder name under `exports/` (`cortex-notebook-<slug>-<stamp>`).
    pub folder: String,
    /// Full path of the folder.
    pub path: String,
    /// Files in it.
    pub files: Vec<String>,
    /// Bytes in all.
    pub bytes: usize,
}

/// True for a folder name this module could have made.
#[must_use]
pub fn is_export_folder(name: &str) -> bool {
    name.starts_with("cortex-notebook-")
        && name.len() <= 120
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn stamp(now_ms: i64) -> String {
    let ts = jiff::Timestamp::from_millisecond(now_ms).unwrap_or(jiff::Timestamp::UNIX_EPOCH);
    jiff::tz::TimeZone::system()
        .to_datetime(ts)
        .strftime("%Y%m%d-%H%M%S")
        .to_string()
}

/// HTML-escape.
#[must_use]
pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            _ => o.push(c),
        }
    }
    o
}

const CSS: &str = "
:root{--bg:#000;--panel:#0b0b0d;--text:#f2f2f2;--text-2:#a8a8ad;--text-3:#6d6d73;--line:#26262b;--accent:#7b5cff}
@media (prefers-color-scheme: light){:root{--bg:#fafafa;--panel:#fff;--text:#111;--text-2:#555;--text-3:#888;--line:#e2e2e6}}
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--text);font:14px/1.55 -apple-system,'Inter',system-ui,sans-serif}
main{max-width:760px;margin:0 auto;padding:40px 20px 80px}
h1{font-size:26px;font-weight:600;margin:0 0 4px}h2{font-size:12px;letter-spacing:.08em;text-transform:uppercase;color:var(--text-2);margin:36px 0 10px;font-weight:500}
h3{font-size:15px;margin:22px 0 6px}p,li{color:var(--text)}.dim{color:var(--text-3)}.mono{font-family:'JetBrains Mono',ui-monospace,monospace;font-size:12px}
section{border-top:1px solid var(--line);padding-top:6px}ul{padding-left:18px}li{margin:4px 0}
sup a{color:var(--accent);text-decoration:none;font-size:11px}.lbl{color:var(--text-2);font-weight:500}
.fn{font-size:12px;color:var(--text-2)}.fn li{margin:3px 0}.voice{display:inline-block;width:76px;color:var(--text-3)}
.bar{height:8px;background:var(--accent);display:inline-block;vertical-align:middle;margin-right:8px}
.off{text-decoration:line-through;color:var(--text-3)}
";

fn marks(refs: &[u64], prefix: &str) -> String {
    refs.iter()
        .map(|n| format!("<sup><a href=\"#{prefix}-fn{n}\">[{n}]</a></sup>"))
        .collect()
}

fn refs_of(v: &Value) -> Vec<u64> {
    v.get("refs")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_u64).collect())
        .unwrap_or_default()
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or_default()
}

fn footnotes_html(v: &Value, prefix: &str, out: &mut String) {
    let Some(list) = v.get("footnotes").and_then(Value::as_array) else {
        return;
    };
    if list.is_empty() {
        return;
    }
    out.push_str("<ol class=\"fn\">");
    for f in list {
        let Ok(f) = serde_json::from_value::<Footnote>(f.clone()) else {
            continue;
        };
        let mut at = String::new();
        if let Some(p) = f.page {
            let _ = write!(at, ", page {p}");
        }
        if let Some(t) = f.time_ms {
            let _ = write!(at, ", {}:{:02}", t / 60_000, (t / 1000) % 60);
        }
        let _ = write!(
            out,
            "<li id=\"{prefix}-fn{}\" value=\"{}\">\u{201c}{}\u{201d} <span class=\"dim\">\u{2014} {}{} \u{b7} {} \u{b7} <span class=\"mono\">{}</span></span></li>",
            f.n,
            f.n,
            esc(&f.quote),
            esc(&f.label),
            esc(&at),
            esc(f.date.as_deref().unwrap_or("")),
            esc(&f.unit_id)
        );
    }
    out.push_str("</ol>");
}

fn items_html(items: &Value, prefix: &str, out: &mut String) {
    out.push_str("<ul>");
    for it in items.as_array().into_iter().flatten() {
        out.push_str("<li>");
        if let Some(l) = it.get("label").and_then(Value::as_str) {
            let _ = write!(out, "<span class=\"lbl\">{}</span> \u{2014} ", esc(l));
        }
        out.push_str(&esc(s(it, "text")));
        out.push_str(&marks(&refs_of(it), prefix));
        out.push_str("</li>");
    }
    out.push_str("</ul>");
}

fn node_html(n: &Value, prefix: &str, out: &mut String) {
    let _ = write!(
        out,
        "<li>{}{}",
        esc(s(n, "label")),
        marks(&refs_of(n), prefix)
    );
    if let Some(kids) = n.get("children").and_then(Value::as_array) {
        if !kids.is_empty() {
            out.push_str("<ul>");
            for k in kids {
                node_html(k, prefix, out);
            }
            out.push_str("</ul>");
        }
    }
    out.push_str("</li>");
}

/// One saved output as HTML.
#[must_use]
pub fn output_html(kind: &str, title: &str, body: &Value, prefix: &str) -> String {
    let mut o = String::new();
    let _ = write!(o, "<section><h2>{}</h2>", esc(title));
    match kind {
        "mindmap" => {
            o.push_str("<ul>");
            if let Some(root) = body.get("root") {
                node_html(root, prefix, &mut o);
            }
            o.push_str("</ul>");
        }
        "slides" => {
            for (i, sl) in body
                .get("slides")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .enumerate()
            {
                let _ = write!(o, "<h3>{}. {}</h3>", i + 1, esc(s(sl, "title")));
                if let Some(b) = sl.get("bullets") {
                    items_html(b, prefix, &mut o);
                }
                if let Some(ch) = sl.get("chart").filter(|c| !c.is_null()) {
                    let bars: Vec<(String, u64)> = ch
                        .get("bars")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(|b| {
                            Some((b.get(0)?.as_str()?.to_string(), b.get(1)?.as_u64()?))
                        })
                        .collect();
                    let max = bars.iter().map(|b| b.1).max().unwrap_or(1).max(1);
                    let _ = write!(o, "<p class=\"dim\">{}</p><ul>", esc(s(ch, "title")));
                    for (l, v) in bars {
                        let _ = write!(
                            o,
                            "<li><span class=\"bar\" style=\"width:{}px\"></span>{} <span class=\"mono\">{v}</span></li>",
                            v * 240 / max,
                            esc(&l)
                        );
                    }
                    o.push_str("</ul>");
                }
            }
        }
        "audio" => {
            let _ = write!(
                o,
                "<p class=\"dim\">{}</p><ul>",
                esc(body.get("voice").map_or("", |v| s(v, "note")))
            );
            for l in body
                .get("lines")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let _ = write!(
                    o,
                    "<li><span class=\"voice mono\">{}</span>{}{}</li>",
                    esc(s(l, "voice")),
                    esc(s(l, "text")),
                    marks(&refs_of(l), prefix)
                );
            }
            o.push_str("</ul>");
        }
        "quiz" => {
            o.push_str("<ol>");
            for q in body
                .get("questions")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let _ = write!(o, "<li>{}", esc(s(q, "prompt")));
                let opts: Vec<&str> = q
                    .get("options")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect();
                if !opts.is_empty() {
                    let _ = write!(
                        o,
                        "<br><span class=\"dim\">{}</span>",
                        esc(&opts.join(" \u{b7} "))
                    );
                }
                let _ = write!(
                    o,
                    "<br>Answer: {}{}</li>",
                    esc(s(q, "answer")),
                    marks(&refs_of(q), prefix)
                );
            }
            o.push_str("</ol>");
        }
        _ => {
            if let Some(i) = body.get("intro").and_then(Value::as_str) {
                let _ = write!(o, "<p class=\"dim\">{}</p>", esc(i));
            }
            for sec in body
                .get("sections")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let _ = write!(o, "<h3>{}</h3>", esc(s(sec, "heading")));
                if let Some(items) = sec.get("items") {
                    items_html(items, prefix, &mut o);
                }
            }
        }
    }
    footnotes_html(body, prefix, &mut o);
    o.push_str("</section>");
    o
}

/// The audio script as plain text, one line per spoken line, with footnote numbers.
#[must_use]
pub fn script_text(body: &Value) -> String {
    let mut o = String::new();
    let _ = writeln!(o, "{}", s(body, "title"));
    let _ = writeln!(o, "{}\n", body.get("voice").map_or("", |v| s(v, "note")));
    for l in body
        .get("lines")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let refs: String = refs_of(l).iter().map(|n| format!(" [{n}]")).collect();
        let _ = writeln!(o, "{}: {}{refs}", s(l, "voice"), s(l, "text"));
    }
    o.push_str("\nSources\n");
    for f in body
        .get("footnotes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let _ = writeln!(
            o,
            "[{}] \"{}\" ({}, {})",
            f["n"],
            s(f, "quote"),
            s(f, "label"),
            s(f, "date")
        );
    }
    o
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    Ok(())
}

/// Export a notebook with its saved outputs into a new folder under `exports`.
pub fn export(conn: &Connection, notebook: &str, exports: &Path, now: i64) -> Result<Exported> {
    let nb = super::get(conn, notebook)?;
    let mut outputs: Vec<super::Output> = Vec::new();
    for o in nb.outputs.iter().rev() {
        outputs.push(super::output(conn, notebook, &o.id)?);
    }
    std::fs::create_dir_all(exports)?;
    let base = format!(
        "cortex-notebook-{}-{}",
        crate::tables::slug(&nb.title),
        stamp(now)
    );
    let mut folder = None;
    for i in 1..1000 {
        let name = if i == 1 {
            base.clone()
        } else {
            format!("{base}-{i}")
        };
        let p: PathBuf = exports.join(&name);
        match std::fs::create_dir(&p) {
            Ok(()) => {
                folder = Some((name, p));
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    let Some((name, dir)) = folder else {
        return Err(Error::Invalid(
            "too many exports of this notebook this second".into(),
        ));
    };
    let mut html = String::new();
    let _ = write!(
        html,
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <title>{}</title><style>{CSS}</style></head><body><main><h1>{}</h1>",
        esc(&nb.title),
        esc(&nb.title)
    );
    if let Some(d) = &nb.description {
        let _ = write!(html, "<p class=\"dim\">{}</p>", esc(d));
    }
    let _ = write!(
        html,
        "<p class=\"dim mono\">A CORTEX notebook \u{b7} exported {} \u{b7} every quote is verbatim from the owner's record</p><section><h2>Sources</h2><ul>",
        esc(&crate::recall::pack::day(now, &crate::recall::owner_tz(conn)))
    );
    for src in &nb.sources {
        let _ = write!(
            html,
            "<li class=\"{}\">{} <span class=\"dim mono\">{} \u{b7} {} \u{b7} {}</span></li>",
            if src.enabled { "" } else { "off" },
            esc(&src.label),
            esc(&src.source_type),
            src.units,
            if src.enabled { "on" } else { "off" }
        );
    }
    html.push_str("</ul></section>");
    if outputs.is_empty() {
        html.push_str("<p class=\"dim\">No studio outputs saved yet.</p>");
    }
    let mut files = vec!["index.html".to_string(), "notebook.json".to_string()];
    let mut bytes = 0usize;
    for (i, o) in outputs.iter().enumerate() {
        let prefix = format!("o{i}");
        html.push_str(&output_html(
            super::studio::api_kind(&o.kind),
            o.title.as_deref().unwrap_or(&o.kind),
            &o.body,
            &prefix,
        ));
        if o.kind == "audio" {
            let f = format!("audio-script-{}.txt", i + 1);
            let t = script_text(&o.body);
            bytes += t.len();
            write_new(&dir.join(&f), t.as_bytes())?;
            files.push(f);
        }
    }
    html.push_str("</main></body></html>\n");
    let json = serde_json::to_string_pretty(&json!({
        "format": "cortex-notebook.v1",
        "notebook": nb,
        "outputs": outputs,
    }))?;
    bytes += html.len() + json.len();
    write_new(&dir.join("index.html"), html.as_bytes())?;
    write_new(&dir.join("notebook.json"), json.as_bytes())?;
    Ok(Exported {
        folder: name,
        path: dir.to_string_lossy().into_owned(),
        files,
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_and_names() {
        assert_eq!(
            esc("<a href=\"x\">&'"),
            "&lt;a href=&quot;x&quot;&gt;&amp;&#39;"
        );
        assert!(is_export_folder("cortex-notebook-cells-20261204-101500"));
        assert!(!is_export_folder("../cortex.db"));
        assert!(!is_export_folder("cortex-table-1.csv"));
    }
}
