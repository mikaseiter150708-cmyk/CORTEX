//! Anki-compatible card templates (15 A2): `{{Field}}`, `{{#Field}}…{{/Field}}`,
//! `{{^Field}}…{{/Field}}`, `{{FrontSide}}`, `{{cloze:Text}}`, `{{type:Field}}`, `{{text:Field}}`,
//! `{{hint:Field}}`, `{{Tags}}`, `{{Deck}}`, `{{Subdeck}}`, `{{Card}}`, `{{Type}}`; cloze deletions
//! `{{c1::answer::hint}}` including nested ones (c1 around c2 on one note), and Image Occlusion masks
//! (`{{c1::image-occlusion:rect:left=…:top=…:width=…:height=…:oi=1}}`, "hide one" / "hide all").
//!
//! Rendering never runs anything: imported HTML is cleaned of scripts, frames, event handlers and
//! `javascript:` links by [`sanitize`].

use std::collections::{BTreeMap, BTreeSet};

/// Everything a template can name besides the fields.
#[derive(Debug, Clone, Default)]
pub struct Ctx<'a> {
    /// Field name → HTML.
    pub fields: BTreeMap<String, String>,
    /// Space separated tags.
    pub tags: &'a str,
    /// Full deck name (`Uni::Bio`).
    pub deck: &'a str,
    /// Template name.
    pub card: &'a str,
    /// Note type name.
    pub note_type: &'a str,
    /// Card ordinal (template index, or cloze number − 1).
    pub ord: usize,
    /// Rendering the answer side.
    pub answer: bool,
    /// The rendered question (for `{{FrontSide}}`).
    pub front: Option<String>,
}

// ---------------------------------------------------------------- cloze

/// One piece of cloze text.
#[derive(Debug, Clone, PartialEq)]
pub enum Cloze {
    /// Plain text.
    Text(String),
    /// A deletion with its number (1-based), content and hint.
    Del {
        /// c1 → 1.
        n: usize,
        /// The hidden content (may hold further deletions).
        body: Vec<Cloze>,
        /// `::hint`.
        hint: Option<String>,
    },
}

/// Parse cloze text into pieces. Unclosed openers stay text.
#[must_use]
pub fn parse_cloze(s: &str) -> Vec<Cloze> {
    let (nodes, _) = parse_until(s.as_bytes(), 0, false);
    nodes
}

/// The opener `{{c<digits>::` at `i`: (number, length).
fn opener(b: &[u8], i: usize) -> Option<(usize, usize)> {
    if b.get(i..i + 3)? != b"{{c" {
        return None;
    }
    let mut j = i + 3;
    let mut n = 0usize;
    while let Some(d) = b.get(j).filter(|d| d.is_ascii_digit()) {
        n = n.saturating_mul(10).saturating_add(usize::from(d - b'0'));
        j += 1;
    }
    (j > i + 3 && b.get(j..j + 2)? == b"::").then_some((n, j + 2 - i))
}

/// Parse from `i`; inside a deletion stop at its `}}` (returns the index after it).
fn parse_until(b: &[u8], mut i: usize, inner: bool) -> (Vec<Cloze>, usize) {
    let mut out = Vec::new();
    let mut text = Vec::new();
    let flush = |text: &mut Vec<u8>, out: &mut Vec<Cloze>| {
        if !text.is_empty() {
            out.push(Cloze::Text(String::from_utf8_lossy(text).into_owned()));
            text.clear();
        }
    };
    while i < b.len() {
        if let Some((n, len)) = opener(b, i) {
            // find its end; if there is none, the opener is text
            let (body, end) = parse_until(b, i + len, true);
            if end == usize::MAX {
                text.extend_from_slice(&b[i..i + len]);
                i += len;
                continue;
            }
            flush(&mut text, &mut out);
            let (body, hint) = split_hint(body);
            out.push(Cloze::Del { n, body, hint });
            i = end;
            continue;
        }
        if inner && b.get(i..i + 2) == Some(b"}}") {
            flush(&mut text, &mut out);
            return (out, i + 2);
        }
        text.push(b[i]);
        i += 1;
    }
    flush(&mut text, &mut out);
    (out, if inner { usize::MAX } else { i })
}

/// Split `answer::hint` at the last top-level `::` of the deletion's own text.
fn split_hint(mut body: Vec<Cloze>) -> (Vec<Cloze>, Option<String>) {
    if let Some(Cloze::Text(t)) = body.last_mut() {
        if let Some(p) = t.rfind("::") {
            let hint = t[p + 2..].to_string();
            t.truncate(p);
            if t.is_empty() {
                body.pop();
            }
            return (body, Some(hint));
        }
    }
    (body, None)
}

/// The deletion numbers used in a text (c1, c2 … → {1, 2}).
#[must_use]
pub fn cloze_numbers(s: &str) -> BTreeSet<usize> {
    fn walk(nodes: &[Cloze], out: &mut BTreeSet<usize>) {
        for c in nodes {
            if let Cloze::Del { n, body, .. } = c {
                out.insert(*n);
                walk(body, out);
            }
        }
    }
    let mut out = BTreeSet::new();
    walk(&parse_cloze(s), &mut out);
    out
}

/// Plain text of pieces (all deletions open).
fn plain(nodes: &[Cloze]) -> String {
    nodes
        .iter()
        .map(|c| match c {
            Cloze::Text(t) => t.clone(),
            Cloze::Del { body, .. } => plain(body),
        })
        .collect()
}

/// Render cloze text for deletion `n` (1-based): the active deletion hidden on the question
/// (`[...]` or `[hint]`) and shown on the answer; every other deletion shows its text, with any
/// deletion inside it rendered by the same rule.
#[must_use]
pub fn render_cloze(s: &str, n: usize, answer: bool) -> String {
    fn go(nodes: &[Cloze], n: usize, answer: bool, out: &mut String) {
        for c in nodes {
            match c {
                Cloze::Text(t) => out.push_str(t),
                Cloze::Del { n: m, body, hint } if *m == n => {
                    if answer {
                        out.push_str("<span class=\"cloze\">");
                        go(body, n, answer, out);
                        out.push_str("</span>");
                    } else {
                        out.push_str("<span class=\"cloze\">[");
                        out.push_str(hint.as_deref().unwrap_or("..."));
                        out.push_str("]</span>");
                    }
                }
                Cloze::Del { body, .. } => go(body, n, answer, out),
            }
        }
    }
    let mut out = String::new();
    go(&parse_cloze(s), n, answer, &mut out);
    out
}

/// The answers of deletion `n`, joined by ", " (for `{{type:cloze:Text}}`).
#[must_use]
pub fn cloze_answers(s: &str, n: usize) -> String {
    fn go(nodes: &[Cloze], n: usize, out: &mut Vec<String>) {
        for c in nodes {
            if let Cloze::Del { n: m, body, .. } = c {
                if *m == n {
                    out.push(plain(body));
                } else {
                    go(body, n, out);
                }
            }
        }
    }
    let mut out = Vec::new();
    go(&parse_cloze(s), n, &mut out);
    out.join(", ")
}

// ---------------------------------------------------------------- image occlusion

/// One Image Occlusion mask.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Mask {
    /// Deletion number (1-based): one card per number.
    pub n: usize,
    /// `rect`, `ellipse` or `polygon`.
    pub shape: String,
    /// The shape's properties (`left`, `top`, `width`, `height`, `rx`, `ry`, `points`), 0..1.
    pub props: BTreeMap<String, String>,
    /// "Hide all, guess one" (`oi=1`): inactive masks stay covered.
    pub hide_all: bool,
}

/// The masks of an Occlusion field.
#[must_use]
pub fn parse_masks(s: &str) -> Vec<Mask> {
    fn walk(nodes: &[Cloze], out: &mut Vec<Mask>) {
        for c in nodes {
            if let Cloze::Del { n, body, .. } = c {
                let t = plain(body);
                if let Some(rest) = t.trim().strip_prefix("image-occlusion:") {
                    let mut parts = rest.split(':');
                    let shape = parts.next().unwrap_or("rect").to_string();
                    let props: BTreeMap<String, String> = parts
                        .filter_map(|p| p.split_once('='))
                        .map(|(k, v)| (k.to_string(), v.to_string()))
                        .collect();
                    let hide_all = props.get("oi").is_some_and(|v| v == "1");
                    out.push(Mask {
                        n: *n,
                        shape,
                        props,
                        hide_all,
                    });
                }
                walk(body, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(&parse_cloze(s), &mut out);
    out
}

/// How a mask is drawn on one side of one card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Cover {
    /// The card's own mask, covered (question).
    Active,
    /// Another mask, covered ("hide all").
    Covered,
    /// Not drawn (revealed, or "hide one").
    Open,
}

/// The cover of every mask on card `n`: the question covers the card's masks (and in "hide all"
/// mode every other one); the answer opens the card's masks only.
#[must_use]
pub fn occlusion_covers(masks: &[Mask], n: usize, answer: bool) -> Vec<Cover> {
    masks
        .iter()
        .map(|m| {
            if m.n == n {
                if answer {
                    Cover::Open
                } else {
                    Cover::Active
                }
            } else if m.hide_all {
                Cover::Covered
            } else {
                Cover::Open
            }
        })
        .collect()
}

fn num(p: &BTreeMap<String, String>, k: &str) -> f64 {
    p.get(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0)
}

/// SVG overlay (viewBox 0 0 1 1) of the masks of card `n`.
#[must_use]
pub fn occlusion_svg(masks: &[Mask], n: usize, answer: bool) -> String {
    let mut out = String::from(
        "<svg class=\"io-masks\" viewBox=\"0 0 1 1\" preserveAspectRatio=\"none\" aria-hidden=\"true\">",
    );
    for (m, c) in masks.iter().zip(occlusion_covers(masks, n, answer)) {
        let class = match c {
            Cover::Active => "io-active",
            Cover::Covered => "io-covered",
            Cover::Open => continue,
        };
        let p = &m.props;
        let shape = match m.shape.as_str() {
            "ellipse" => {
                let (rx, ry) = (num(p, "rx"), num(p, "ry"));
                format!(
                    "<ellipse class=\"{class}\" data-n=\"{}\" cx=\"{}\" cy=\"{}\" rx=\"{rx}\" ry=\"{ry}\"/>",
                    m.n,
                    num(p, "left") + rx,
                    num(p, "top") + ry
                )
            }
            "polygon" => format!(
                "<polygon class=\"{class}\" data-n=\"{}\" points=\"{}\"/>",
                m.n,
                escape(p.get("points").map_or("", String::as_str))
            ),
            _ => format!(
                "<rect class=\"{class}\" data-n=\"{}\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/>",
                m.n,
                num(p, "left"),
                num(p, "top"),
                num(p, "width"),
                num(p, "height")
            ),
        };
        out.push_str(&shape);
    }
    out.push_str("</svg>");
    out
}

// ---------------------------------------------------------------- templates

/// Escape text for HTML.
#[must_use]
pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Strip HTML tags and decode the common entities.
#[must_use]
pub fn strip_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    let lower = s.to_ascii_lowercase();
    let mut skip_until: Option<&str> = None;
    let mut i = 0;
    let b = s.as_bytes();
    while i < b.len() {
        if let Some(end) = skip_until {
            if lower[i..].starts_with(end) {
                i += end.len();
                skip_until = None;
            } else {
                i += 1;
            }
            continue;
        }
        if !in_tag && lower[i..].starts_with("<style") {
            skip_until = Some("</style>");
            continue;
        }
        if !in_tag && lower[i..].starts_with("<script") {
            skip_until = Some("</script>");
            continue;
        }
        let c = b[i];
        if c == b'<' {
            in_tag = true;
            if lower[i..].starts_with("<br") || lower[i..].starts_with("<div") {
                out.push(' ');
            }
        } else if c == b'>' && in_tag {
            in_tag = false;
        } else if !in_tag {
            // copy one UTF-8 character
            let ch_len = s[i..].chars().next().map_or(1, char::len_utf8);
            out.push_str(&s[i..i + ch_len]);
            i += ch_len;
            continue;
        }
        i += 1;
    }
    out.replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Remove what could run: `<script>`, `<iframe>`, `<object>`, `<embed>`, `on…=` handlers and
/// `javascript:` URLs. Everything else stays (cards are the person's own HTML).
#[must_use]
pub fn sanitize(html: &str) -> String {
    static RE: std::sync::OnceLock<[regex::Regex; 4]> = std::sync::OnceLock::new();
    let res = RE.get_or_init(|| {
        let r = |p: &str| regex::Regex::new(p).unwrap_or_else(|_| never());
        [
            r(r"(?is)<(script|iframe|object|embed)\b.*?(</\s*(script|iframe|object|embed)\s*>|$)"),
            r(r"(?is)<(script|iframe|object|embed)\b[^>]*>"),
            r(r#"(?i)\s+on[a-z]+\s*=\s*("[^"]*"|'[^']*'|[^\s>]+)"#),
            r(r"(?i)javascript\s*:"),
        ]
    });
    let s = res[0].replace_all(html, "");
    let s = res[1].replace_all(&s, "");
    let s = res[2].replace_all(&s, "");
    res[3].replace_all(&s, "blocked:").into_owned()
}

/// A regex that never matches (only used if a constant pattern failed to compile).
fn never() -> regex::Regex {
    regex::Regex::new(r"[^\s\S]").unwrap_or_else(|_| never())
}

/// Is a field non-empty (after stripping HTML)?
fn filled(v: Option<&String>) -> bool {
    v.is_some_and(|v| !strip_html(v).trim().is_empty())
}

/// Apply one tag `{{filters:name}}`.
fn tag(name: &str, cx: &Ctx<'_>) -> String {
    let mut parts: Vec<&str> = name.split(':').map(str::trim).collect();
    let field = parts.pop().unwrap_or_default();
    let value = match field {
        "FrontSide" => return cx.front.clone().unwrap_or_default(),
        "Tags" => escape(cx.tags.trim()),
        "Deck" => escape(cx.deck),
        "Subdeck" => escape(cx.deck.rsplit("::").next().unwrap_or(cx.deck)),
        "Card" => escape(cx.card),
        "Type" => escape(cx.note_type),
        _ => cx.fields.get(field).cloned().unwrap_or_default(),
    };
    let mut v = value;
    let filters: Vec<&str> = parts.into_iter().rev().collect();
    // `type:` and `type:cloze:` act on the whole chain
    if filters.last() == Some(&"type") || filters.contains(&"type") {
        let expected = if filters.contains(&"cloze") {
            cloze_answers(&v, cx.ord + 1)
        } else {
            strip_html(&v)
        };
        return if cx.answer {
            format!(
                "<div class=\"type-answer\" data-expected=\"{}\"></div>",
                escape(&strip_html(&expected))
            )
        } else {
            "<input class=\"type-in\" type=\"text\" aria-label=\"Type the answer\">".into()
        };
    }
    for f in filters {
        v = match f {
            "cloze" => render_cloze(&v, cx.ord + 1, cx.answer),
            "text" => escape(&strip_html(&v)),
            "hint" if !filled(Some(&v)) => String::new(),
            "hint" => format!("<details class=\"hint\"><summary>Show hint</summary>{v}</details>"),
            _ => v,
        };
    }
    v
}

/// Render a template.
#[must_use]
pub fn render(tpl: &str, cx: &Ctx<'_>) -> String {
    let mut out = String::new();
    render_into(tpl, cx, &mut out);
    out
}

fn render_into(tpl: &str, cx: &Ctx<'_>, out: &mut String) {
    let mut rest = tpl;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            out.push_str(&rest[start..]);
            return;
        };
        let inner = after[..end].trim();
        rest = &after[end + 2..];
        if let Some(name) = inner
            .strip_prefix('#')
            .map(|n| (n, true))
            .or_else(|| inner.strip_prefix('^').map(|n| (n, false)))
        {
            let (field, positive) = (name.0.trim(), name.1);
            let close = format!("{{{{/{field}}}}}");
            let (body, after_close) = match rest.find(&close) {
                Some(p) => (&rest[..p], &rest[p + close.len()..]),
                None => (rest, ""),
            };
            let shown = filled(cx.fields.get(field.rsplit(':').next().unwrap_or(field)))
                || (field == "Tags" && !cx.tags.trim().is_empty());
            if shown == positive {
                render_into(body, cx, out);
            }
            rest = after_close;
        } else if inner.starts_with('/') {
            // a stray closing tag: drop it
        } else {
            out.push_str(&tag(inner, cx));
        }
    }
    out.push_str(rest);
}

/// Would the question of template `qfmt` be non-empty for these fields? (Anki makes a card only
/// then.)
#[must_use]
pub fn question_nonempty(qfmt: &str, cx: &Ctx<'_>) -> bool {
    let q = render(qfmt, cx);
    let t = strip_html(&q);
    !t.trim().is_empty() || q.contains("<img") || q.contains("[sound:")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cx(fields: &[(&str, &str)], ord: usize, answer: bool) -> Ctx<'static> {
        Ctx {
            fields: fields
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                .collect(),
            ord,
            answer,
            ..Ctx::default()
        }
    }

    #[test]
    fn fields_sections_and_front_side() {
        let c = cx(
            &[("Front", "ATP"), ("Back", "energy"), ("Extra", "")],
            0,
            false,
        );
        assert_eq!(render("{{Front}}", &c), "ATP");
        assert_eq!(
            render("{{#Extra}}x{{/Extra}}{{^Extra}}none{{/Extra}}", &c),
            "none"
        );
        let mut a = cx(&[("Front", "ATP"), ("Back", "energy")], 0, true);
        a.front = Some("ATP".into());
        assert_eq!(
            render("{{FrontSide}}<hr id=answer>{{Back}}", &a),
            "ATP<hr id=answer>energy"
        );
        assert_eq!(
            render("{{text:Front}}", &cx(&[("Front", "<b>A</b>")], 0, false)),
            "A"
        );
    }

    #[test]
    fn nested_cloze() {
        let t = "{{c1::Mitochondria {{c2::make ATP}}}} in cells";
        assert_eq!(cloze_numbers(t).into_iter().collect::<Vec<_>>(), vec![1, 2]);
        assert_eq!(
            render_cloze(t, 1, false),
            "<span class=\"cloze\">[...]</span> in cells"
        );
        assert_eq!(
            render_cloze(t, 2, false),
            "Mitochondria <span class=\"cloze\">[...]</span> in cells"
        );
        assert_eq!(
            render_cloze(t, 1, true),
            "<span class=\"cloze\">Mitochondria make ATP</span> in cells"
        );
        assert_eq!(cloze_answers(t, 2), "make ATP");
        assert_eq!(
            render_cloze("{{c1::Bern::capital}} is", 1, false),
            "<span class=\"cloze\">[capital]</span> is"
        );
        // an unclosed opener stays text
        assert_eq!(render_cloze("{{c1::open", 1, false), "{{c1::open");
    }

    #[test]
    fn sanitize_removes_scripts() {
        let s = sanitize(
            "<b onclick=\"x()\">a</b><script>alert(1)</script><a href=\"javascript:x\">l</a>",
        );
        assert_eq!(s, "<b>a</b><a href=\"blocked:x\">l</a>");
    }

    #[test]
    fn occlusion_hide_one_and_hide_all() {
        let f = "{{c1::image-occlusion:rect:left=.1:top=.1:width=.2:height=.2:oi=0}}\
                 {{c2::image-occlusion:ellipse:left=.5:top=.5:rx=.1:ry=.1:oi=0}}";
        let m = parse_masks(f);
        assert_eq!(m.len(), 2);
        assert_eq!(
            occlusion_covers(&m, 1, false),
            vec![Cover::Active, Cover::Open]
        );
        assert_eq!(
            occlusion_covers(&m, 1, true),
            vec![Cover::Open, Cover::Open]
        );
        let all = parse_masks(&f.replace("oi=0", "oi=1"));
        assert_eq!(
            occlusion_covers(&all, 2, true),
            vec![Cover::Covered, Cover::Open]
        );
    }
}
