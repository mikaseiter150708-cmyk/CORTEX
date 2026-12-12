//! The fixed structure of 05 §12.3 as Markdown: title, status line, the notice, the sections in
//! their order, under every statement its evidence lines. `notes.body_md` and the vault file are this
//! text; the tables are the truth.

use super::store::{EvidenceView, NoteView};
use super::NOTICE;
use std::fmt::Write as _;

fn quote_line(e: &EvidenceView) -> Option<String> {
    let record = e.record_id.as_deref()?;
    let quote = e
        .quote
        .as_deref()?
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    Some(format!(
        "  - {}: \"{}\" \u{b7} {} [^{record}]",
        e.speaker_label.as_deref().unwrap_or("Quoted"),
        quote,
        e.date_long.as_deref().unwrap_or_default(),
    ))
}

/// The link a statement carries when it rests on an object with a page of its own.
fn object_link(e: &EvidenceView) -> Option<String> {
    let title = e.object_title.as_deref().filter(|t| !t.is_empty())?;
    let kind = match e.object_type.as_deref()? {
        "lesson" => "Lesson",
        "decision" => "Decision",
        "dead_end" => "Dead end",
        _ => return None,
    };
    Some(format!(
        "[[{kind}: {}]]",
        title.replace(['[', ']', '|'], " ")
    ))
}

/// The body of a note (without frontmatter), ending without a line break.
#[must_use]
pub fn body(view: &NoteView) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# {}\n", view.title);
    let _ = writeln!(out, "{}", view.status_line);
    let _ = writeln!(out, "*{NOTICE}*");
    let mut cited: Vec<&str> = Vec::new();
    for section in &view.sections {
        if section.statements.is_empty() {
            continue;
        }
        let _ = writeln!(out, "\n## {}", section.name);
        for st in &section.statements {
            let severity = st
                .evidence
                .iter()
                .find(|e| e.object_type.as_deref() == Some("lesson"))
                .and_then(|e| e.severity.as_deref())
                .filter(|s| !s.is_empty());
            let link = st.evidence.iter().find_map(object_link);
            out.push_str("- ");
            if let Some(s) = severity {
                let _ = write!(out, "[{s}] ");
            }
            out.push_str(&st.text);
            if let Some(l) = link {
                let _ = write!(out, " \u{2192} {l}");
            }
            out.push('\n');
            for e in &st.evidence {
                if let Some(line) = quote_line(e) {
                    out.push_str(&line);
                    out.push('\n');
                    if let Some(r) = e.record_id.as_deref() {
                        if !cited.contains(&r) {
                            cited.push(r);
                        }
                    }
                }
            }
        }
    }
    if !cited.is_empty() {
        out.push('\n');
        for r in cited {
            let _ = writeln!(out, "[^{r}]: [[{r}]]");
        }
    }
    super::text::norm_body(&out)
}

/// Words of a rendered body (the length limit of 05 §12.7: 1 200, local 600).
#[must_use]
pub fn word_count(body: &str) -> usize {
    body.split_whitespace().count()
}
