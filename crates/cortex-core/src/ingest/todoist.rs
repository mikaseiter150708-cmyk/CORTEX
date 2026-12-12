//! Todoist CSV export of a project (02 §1.6): `TYPE,CONTENT,DESCRIPTION,PRIORITY,INDENT,AUTHOR,
//! RESPONSIBLE,DATE,DATE_LANG,TIMEZONE,…`. The project (the file) is one conversation; a `task` is
//! a record of the person (`kind = plan`) with its description, a `note` (comment) is a record
//! linked to its task, a `section` names the tasks under it (`meta.section`). Todoist's CSV holds
//! no creation time, so the date stays unknown (honest, 04 §8); the due text stays in `meta.due`
//! for Tasks (phase 9).

use super::text::{self, FileOptions};
use super::tools_common as tc;
use super::{NormConversation, Parsed, Sniff};
use crate::error::Result;
use serde_json::json;
use std::path::Path;

/// `sources.kind`.
pub const KIND: &str = "todoist";
/// Dedupe family of the kind.
pub const FAMILY: &str = "tasks";
/// Goes to `records.meta.pv`.
pub const PARSER_VERSION: u32 = 1;

/// Recognise the CSV by its header.
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    let l = tc::first_line(&s.head)?;
    l.starts_with("type,content,description,priority,indent")
        .then_some(0.97)
}

/// Parse with the defaults.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    parse_with(path, &FileOptions::default())
}

/// `Lena Hart (40001)` → `Lena Hart`.
fn person(s: &str) -> String {
    s.rsplit_once(" (").map_or(s, |(n, _)| n).trim().to_string()
}

/// Parse one project file (or every `.csv` of a folder).
pub fn parse_with(path: &Path, _opts: &FileOptions<'_>) -> Result<Vec<Parsed>> {
    let mut out = Vec::new();
    for file in text::collect_files(path, &["csv"]) {
        let content = tc::read_text(&file)?;
        let (header, rows) = tc::table(&content);
        if header.first().map(String::as_str) != Some("TYPE") {
            continue;
        }
        let project = text::stem(&file);
        let (mut section, mut last_task): (Option<String>, Option<String>) = (None, None);
        let mut messages = Vec::new();
        for (i, r) in rows.iter().enumerate() {
            let g = |k: &str| {
                r.get(k)
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty())
            };
            let Some(content) = g("CONTENT") else {
                continue;
            };
            match g("TYPE").as_deref() {
                Some("section") => section = Some(content),
                Some("task") => {
                    let ext = format!("{project}#task#{}", text::sha8(&content));
                    let text = match g("DESCRIPTION") {
                        Some(d) => format!("{content}\n\n{d}"),
                        None => content,
                    };
                    let mut m = tc::item(
                        ext.clone(),
                        tc::MINE,
                        text,
                        None,
                        json!({
                        "task": true, "section": section, "priority": g("PRIORITY"), "indent": g("INDENT"),
                        "due": g("DATE"), "timezone": g("TIMEZONE"), "author_name": g("AUTHOR").map(|a| person(&a)),
                        "responsible": g("RESPONSIBLE").map(|a| person(&a)), "row": i + 2}),
                    );
                    m.kind_hint = Some("plan".into());
                    messages.push(m);
                    last_task = Some(ext);
                }
                Some("note") => {
                    let mut meta =
                        json!({"comment": true, "author_name": g("AUTHOR").map(|a| person(&a))});
                    if let Some(t) = &last_task {
                        meta["relates_to_ext"] = json!(t);
                    }
                    messages.push(tc::item(
                        format!("{project}#note#{}", text::sha8(&content)),
                        tc::MINE,
                        content,
                        None,
                        meta,
                    ));
                }
                _ => {}
            }
        }
        out.push(Parsed {
            conv: NormConversation {
                external_id: format!("project:{}", text::doc_id(&file)),
                title: Some(project),
                meta: json!({"path": file.to_string_lossy()}),
                ..NormConversation::default()
            },
            messages,
        });
    }
    if out.is_empty() {
        return Err(text::not_a("a Todoist export"));
    }
    Ok(tc::versioned(out, PARSER_VERSION))
}
