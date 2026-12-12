//! The studio of a notebook (15 B2, 02 §6): source guide, study guide, FAQ, timeline, briefing,
//! comparison of two sources, "What is missing?", mind map, slide outline, audio overview script,
//! quiz with grading, and card suggestions for Learn.
//!
//! All of it is extractive in this build (No AI): every statement is a sentence of an activated
//! source, quoted verbatim, with a footnote ([`super::text::Footnote`]). Structure (topics, order,
//! pairs) comes from the notebook's own words: [`super::text::terms`], sentence centrality, dates.
//! The audio overview is a **script**: no voice is called; the script says where a local voice or
//! the owner's own `ElevenLabs` key would read it.

use super::chat::{self, ChatAnswer};
use super::model::Made;
use super::text::{self, Footnote, Index, Notes, Term};
use super::Passage;
use crate::error::{Error, Result};
use crate::recall::ask::{long_date, AskModel};
use crate::recall::Destination;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};

/// The output kinds that are saved (`notebook_outputs.kind`) and how the API names them.
pub const KINDS: [(&str, &str); 10] = [
    ("study_guide", "guide"),
    ("faq", "faq"),
    ("timeline", "timeline"),
    ("briefing", "briefing"),
    ("compare", "compare"),
    ("gaps", "gaps"),
    ("mindmap", "mindmap"),
    ("slides", "slides"),
    ("audio", "audio"),
    ("quiz", "quiz"),
];

/// A line of a studio document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// A term, a question, a date.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The text (a verbatim quote when `refs` is not empty).
    pub text: String,
    /// Footnotes.
    pub refs: Vec<usize>,
}

/// A section of a studio document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Section {
    /// Heading.
    pub heading: String,
    /// Lines.
    pub items: Vec<Item>,
}

/// A web research the "What is missing?" output offers: never started without the person's yes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Research {
    /// The open question.
    pub question: String,
    /// Always true: research leaves the Mac, so it waits for consent (15 test 21).
    pub needs_consent: bool,
}

/// A text output: study guide, FAQ, timeline, briefing, comparison, gaps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Doc {
    /// The API kind (`study_guide`, `faq`, …).
    pub kind: String,
    /// Title.
    pub title: String,
    /// One line on top.
    pub intro: String,
    /// Sections.
    pub sections: Vec<Section>,
    /// Footnotes.
    pub footnotes: Vec<Footnote>,
    /// Offers of web research (gaps only).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub research: Vec<Research>,
    /// `extractive`.
    pub mode: String,
}

pub(crate) fn item(label: Option<String>, text: impl Into<String>, refs: Vec<usize>) -> Item {
    Item {
        label,
        text: text.into(),
        refs,
    }
}

/// What a studio run reads: the index of the activated sources and the notebook's facts.
pub struct Ctx {
    /// The sentences.
    pub ix: Index,
    /// The owner's time zone.
    pub tz: jiff::tz::TimeZone,
    /// Notebook title.
    pub title: String,
    /// Sources switched off (not read).
    pub off: u32,
}

impl Ctx {
    /// Load the activated sources of a notebook as the person sees them.
    pub fn load(conn: &Connection, notebook: &str) -> Result<Self> {
        let nb = super::get(conn, notebook)?;
        let mask = super::mask(conn, Destination::Ui)?;
        let ix = Index::new(super::passages(conn, notebook, &mask)?);
        Ok(Self {
            ix,
            tz: crate::recall::owner_tz(conn),
            title: nb.title,
            off: nb.sources.iter().filter(|s| !s.enabled).count() as u32,
        })
    }

    /// A context over passages that are not a notebook's (Studio's resolved selection, 02 §6).
    #[must_use]
    pub fn from_passages(passages: Vec<Passage>, tz: jiff::tz::TimeZone, title: String) -> Self {
        Self {
            ix: Index::new(passages),
            tz,
            title,
            off: 0,
        }
    }

    /// Footnote numbering over this context's index.
    #[must_use]
    pub fn notes(&self) -> Notes<'_> {
        Notes::new(&self.ix, self.tz.clone())
    }

    /// `3 March 2026` in the owner's zone.
    #[must_use]
    pub fn date(&self, ms: i64) -> String {
        long_date(ms, &self.tz, false)
    }

    /// Sentences by centrality, best first, within `scope`.
    #[must_use]
    pub fn central(&self, scope: &[usize]) -> Vec<usize> {
        let mut v: Vec<(usize, f64)> = scope
            .iter()
            .filter(|s| !text::is_question(self.ix.text(**s)))
            .map(|s| (*s, self.ix.centrality(*s)))
            .collect();
        // sentences that make sense on their own first: a summary never opens with "Then …"
        let alone: HashSet<usize> = v
            .iter()
            .filter(|(s, _)| text::stands_alone(self.ix.text(*s)))
            .map(|x| x.0)
            .collect();
        v.sort_by(|a, b| {
            alone
                .contains(&b.0)
                .cmp(&alone.contains(&a.0))
                .then(b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal))
                .then(a.0.cmp(&b.0))
        });
        // the same words said twice (a reply repeated in another conversation) count once
        let mut seen = HashSet::new();
        v.into_iter()
            .map(|x| x.0)
            .filter(|s| seen.insert(self.ix.text(*s).to_lowercase()))
            .collect()
    }

    /// The `k` most central sentences of `scope`, one per passage at most, in reading order.
    #[must_use]
    pub fn summary(&self, scope: &[usize], k: usize) -> Vec<usize> {
        let mut used_p = HashSet::new();
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for s in self.central(scope) {
            let p = self.ix.sents[s].p;
            if scope.len() > k * 2 && !used_p.insert(p) {
                continue;
            }
            if !seen.insert(self.ix.text(s).to_lowercase()) {
                continue;
            }
            out.push(s);
            if out.len() >= k {
                break;
            }
        }
        out.sort_unstable();
        out
    }

    /// Every sentence.
    #[must_use]
    pub fn all(&self) -> Vec<usize> {
        (0..self.ix.sents.len()).collect()
    }

    /// Sentences of the passages of one source.
    pub(crate) fn of_source(&self, st: &str, sid: &str) -> Vec<usize> {
        (0..self.ix.sents.len())
            .filter(|s| {
                let p = self.ix.passage(*s);
                p.source_type == st && p.source_id == sid
            })
            .collect()
    }

    /// The best sentence to explain a term: "X is …" first, else the most central one holding it.
    fn defining(&self, t: &Term) -> Option<usize> {
        let lower = t.label.to_lowercase();
        let def = t.sents.iter().copied().find(|s| {
            let x = self.ix.text(*s).to_lowercase();
            [" is ", " are ", " means ", " ist ", " sind "]
                .iter()
                .any(|v| x.contains(&format!("{lower}{v}")))
        });
        def.or_else(|| self.central(&t.sents).first().copied())
    }

    /// First and last moment of the passages.
    #[must_use]
    pub fn range(&self) -> Option<(i64, i64)> {
        let a = self.ix.passages.iter().map(|p| p.at).min()?;
        let b = self.ix.passages.iter().map(|p| p.at).max()?;
        Some((a, b))
    }

    /// One line on what was read.
    #[must_use]
    pub fn intro(&self) -> String {
        let sources: HashSet<(&str, &str)> = self
            .ix
            .passages
            .iter()
            .map(|p| (p.source_type.as_str(), p.source_id.as_str()))
            .collect();
        let mut s = format!(
            "From {} activated source{} ({} entr{}, notes and lessons)",
            sources.len(),
            if sources.len() == 1 { "" } else { "s" },
            self.ix.passages.len(),
            if self.ix.passages.len() == 1 {
                "y"
            } else {
                "ies"
            }
        );
        if let Some((a, b)) = self.range() {
            let (da, db) = (self.date(a), self.date(b));
            if da == db {
                s.push_str(&format!(", {da}"));
            } else {
                s.push_str(&format!(", {da} to {db}"));
            }
        }
        s.push('.');
        if self.off > 0 {
            s.push_str(&format!(
                " {} source{} switched off and not read.",
                self.off,
                if self.off == 1 { " is" } else { "s are" }
            ));
        }
        s
    }

    fn doc(&self, kind: &str, title: String, sections: Vec<Section>, notes: Notes<'_>) -> Doc {
        Doc {
            kind: kind.into(),
            title,
            intro: self.intro(),
            sections: sections
                .into_iter()
                .filter(|s| !s.items.is_empty())
                .collect(),
            footnotes: notes.list,
            research: Vec::new(),
            mode: "extractive".into(),
        }
    }
}

pub(crate) fn cap_first(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

// ------------------------------------------------------------------------------------------------
// source guide
// ------------------------------------------------------------------------------------------------

/// The guide of one source: summary, key topics, suggested questions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceGuide {
    /// The source.
    #[serde(rename = "type")]
    pub source_type: String,
    /// The source.
    pub id: String,
    /// Label.
    pub label: String,
    /// Switched on.
    pub enabled: bool,
    /// Entries, notes or lessons read.
    pub units: u32,
    /// Its most central sentences, in reading order, quoted.
    pub summary: Vec<Item>,
    /// Key topics.
    pub topics: Vec<String>,
    /// Questions this source can answer.
    pub questions: Vec<String>,
}

/// Source guides of all sources (switched-off ones without content) and the shared footnotes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceGuides {
    /// One per source.
    pub guides: Vec<SourceGuide>,
    /// Footnotes.
    pub footnotes: Vec<Footnote>,
}

/// The source guide (15 B2 "Quellen-Leitfaden").
pub fn source_guides(conn: &Connection, notebook: &str) -> Result<SourceGuides> {
    let nb = super::get(conn, notebook)?;
    let ctx = Ctx::load(conn, notebook)?;
    let mut notes = ctx.notes();
    let mut guides = Vec::new();
    for s in &nb.sources {
        let scope = if s.enabled {
            ctx.of_source(&s.source_type, &s.id)
        } else {
            Vec::new()
        };
        let units = scope
            .iter()
            .map(|x| ctx.ix.sents[*x].p)
            .collect::<HashSet<_>>()
            .len() as u32;
        let summary = ctx
            .summary(&scope, 3)
            .into_iter()
            .map(|x| item(None, ctx.ix.text(x), vec![notes.of(x)]))
            .collect();
        let topics: Vec<String> = text::terms(&ctx.ix, Some(&scope), 6)
            .into_iter()
            .map(|t| t.label)
            .collect();
        let questions = topics
            .iter()
            .take(3)
            .map(|t| format!("What does this source say about {t}?"))
            .collect();
        guides.push(SourceGuide {
            source_type: s.source_type.clone(),
            id: s.id.clone(),
            label: s.label.clone(),
            enabled: s.enabled,
            units,
            summary,
            topics,
            questions,
        });
    }
    Ok(SourceGuides {
        guides,
        footnotes: notes.list,
    })
}

// ------------------------------------------------------------------------------------------------
// study guide, FAQ, timeline, briefing
// ------------------------------------------------------------------------------------------------

/// Study guide: key terms with the sentence that explains them, questions with answers, main points.
#[must_use]
pub fn study_guide(ctx: &Ctx) -> Doc {
    let mut notes = ctx.notes();
    let terms = text::terms(&ctx.ix, None, 10);
    let mut key = Vec::new();
    let mut qa = Vec::new();
    for t in &terms {
        if let Some(s) = ctx.defining(t) {
            key.push(item(
                Some(t.label.clone()),
                ctx.ix.text(s),
                vec![notes.of(s)],
            ));
        }
    }
    for t in terms.iter().take(6) {
        let alt = ctx.central(&t.sents);
        if let Some(s) = alt
            .iter()
            .copied()
            .find(|s| Some(*s) != ctx.defining(t))
            .or_else(|| alt.first().copied())
        {
            qa.push(item(
                Some(format!("What do your sources say about {}?", t.label)),
                ctx.ix.text(s),
                vec![notes.of(s)],
            ));
        }
    }
    let main = ctx
        .summary(&ctx.all(), 6)
        .into_iter()
        .map(|s| item(None, ctx.ix.text(s), vec![notes.of(s)]))
        .collect();
    ctx.doc(
        "study_guide",
        format!("Study guide: {}", ctx.title),
        vec![
            Section {
                heading: "Main points".into(),
                items: main,
            },
            Section {
                heading: "Key terms".into(),
                items: key,
            },
            Section {
                heading: "Questions to check yourself".into(),
                items: qa,
            },
        ],
        notes,
    )
}

/// The sentence that answers a question sentence: the next statement in the same passage, else
/// the first statement of the next passage of the same source (a reply in the conversation).
fn reply_to(ix: &Index, q: usize) -> Option<usize> {
    let p = ix.sents[q].p;
    let qtoks = &ix.sents[q].toks;
    if let Some(s) = (q + 1..ix.sents.len())
        .take_while(|s| ix.sents[*s].p == p)
        .find(|s| !text::is_question(ix.text(*s)))
    {
        if text::overlap(qtoks, &ix.sents[s].toks).1 > 0 {
            return Some(s);
        }
    }
    let src = (&ix.passages[p].source_type, &ix.passages[p].source_id);
    let next_p = (p + 1..ix.passages.len())
        .find(|n| (&ix.passages[*n].source_type, &ix.passages[*n].source_id) == src)?;
    if ix.passages[next_p].speaker == ix.passages[p].speaker {
        return None;
    }
    ix.of_passage(next_p)
        .find(|s| !text::is_question(ix.text(*s)))
}

/// FAQ: the questions asked in the sources with the answer that followed, then one question per
/// topic answered by its best sentence.
#[must_use]
pub fn faq(ctx: &Ctx) -> Doc {
    let mut notes = ctx.notes();
    let mut asked = Vec::new();
    let mut seen = HashSet::new();
    for q in 0..ctx.ix.sents.len() {
        let qt = ctx.ix.text(q);
        if !text::is_question(qt)
            || qt.split_whitespace().count() < 4
            || !seen.insert(qt.to_lowercase())
        {
            continue;
        }
        if let Some(a) = reply_to(&ctx.ix, q) {
            let (nq, na) = (notes.of(q), notes.of(a));
            asked.push(item(Some(format!("{qt} [{nq}]")), ctx.ix.text(a), vec![na]));
        }
        if asked.len() >= 12 {
            break;
        }
    }
    let mut topical = Vec::new();
    for t in text::terms(&ctx.ix, None, 8) {
        if let Some(s) = ctx.defining(&t) {
            topical.push(item(
                Some(format!("What about {}?", t.label)),
                ctx.ix.text(s),
                vec![notes.of(s)],
            ));
        }
    }
    ctx.doc(
        "faq",
        format!("FAQ: {}", ctx.title),
        vec![
            Section {
                heading: "Asked in your sources".into(),
                items: asked,
            },
            Section {
                heading: "About the topics".into(),
                items: topical,
            },
        ],
        notes,
    )
}

/// Timeline: every passage once, by date, with its most central sentence; one section per month.
#[must_use]
pub fn timeline(ctx: &Ctx) -> Doc {
    let mut notes = ctx.notes();
    let mut order: Vec<usize> = (0..ctx.ix.passages.len()).collect();
    order.sort_by_key(|p| (ctx.ix.passages[*p].at, *p));
    let mut months: BTreeMap<String, Section> = BTreeMap::new();
    let mut n = 0;
    for p in order {
        let sents: Vec<usize> = ctx.ix.of_passage(p).collect();
        let Some(best) = ctx
            .central(&sents)
            .first()
            .copied()
            .or_else(|| sents.first().copied())
        else {
            continue;
        };
        let pass = &ctx.ix.passages[p];
        let ts = jiff::Timestamp::from_millisecond(pass.at).unwrap_or(jiff::Timestamp::UNIX_EPOCH);
        let z = ts.to_zoned_datetime(ctx.tz.clone());
        let key = format!("{:04}-{:02}", z.year(), z.month());
        let head = z.strftime("%B %Y").to_string();
        let label = format!(
            "{}{}",
            ctx.date(pass.at),
            if pass.claimed {
                " (date not proven)"
            } else {
                ""
            }
        );
        months
            .entry(key)
            .or_insert_with(|| Section {
                heading: head,
                items: Vec::new(),
            })
            .items
            .push(item(Some(label), ctx.ix.text(best), vec![notes.of(best)]));
        n += 1;
        if n >= 120 {
            break;
        }
    }
    ctx.doc(
        "timeline",
        format!("Timeline: {}", ctx.title),
        months.into_values().collect(),
        notes,
    )
}

pub(crate) const DECIDE: [&str; 12] = [
    "decided",
    "decide",
    "decision",
    "chose",
    "choose",
    "we will",
    "we'll",
    "going with",
    "settled",
    "entschieden",
    "entscheidung",
    "nehmen wir",
];

/// A sentence for the briefing's Decisions: it states a decision ("Decision: batch the replay …",
/// "We decided on …"), it is not a request to the assistant ("Summarise what we decided today …") and
/// not a question; each wording once (agent S, round 3: the demo briefing listed requests and the same
/// decision twice).
pub(crate) fn is_decision_line(t: &str) -> bool {
    const ASKS: [&str; 10] = [
        "summarise",
        "summarize",
        "write ",
        "tell me",
        "list ",
        "remind me",
        "explain",
        "the next step is to",
        "can you",
        "please",
    ];
    let l = t.trim().to_lowercase();
    !text::is_question(&l)
        && !ASKS.iter().any(|a| l.starts_with(a))
        && (crate::research::states_decision(&l)
            || l.starts_with("decided")
            || l.contains("decision:")
            || l.contains("entschieden"))
}

/// Briefing: key points, decisions, open questions, one line per source.
#[must_use]
pub fn briefing(ctx: &Ctx) -> Doc {
    let mut notes = ctx.notes();
    let all = ctx.all();
    let key: Vec<Item> = ctx
        .summary(&all, 6)
        .into_iter()
        .map(|s| item(None, ctx.ix.text(s), vec![notes.of(s)]))
        .collect();
    let mut said = HashSet::new();
    let decisions: Vec<Item> = all
        .iter()
        .copied()
        .filter(|s| {
            let t = ctx.ix.text(*s);
            is_decision_line(t) && said.insert(t.trim().to_lowercase())
        })
        .take(8)
        .map(|s| {
            item(
                Some(ctx.date(ctx.ix.passage(s).at)),
                ctx.ix.text(s),
                vec![notes.of(s)],
            )
        })
        .collect();
    let open: Vec<Item> = unanswered(&ctx.ix)
        .into_iter()
        .take(6)
        .map(|s| item(None, ctx.ix.text(s), vec![notes.of(s)]))
        .collect();
    let mut by_source = Vec::new();
    let mut seen = HashSet::new();
    for p in &ctx.ix.passages {
        if !seen.insert((p.source_type.clone(), p.source_id.clone())) {
            continue;
        }
        let scope = ctx.of_source(&p.source_type, &p.source_id);
        if let Some(s) = ctx.summary(&scope, 1).first() {
            by_source.push(item(
                Some(p.label.clone()),
                ctx.ix.text(*s),
                vec![notes.of(*s)],
            ));
        }
    }
    ctx.doc(
        "briefing",
        format!("Briefing: {}", ctx.title),
        vec![
            Section {
                heading: "Key points".into(),
                items: key,
            },
            Section {
                heading: "Decisions".into(),
                items: decisions,
            },
            Section {
                heading: "Open questions".into(),
                items: open,
            },
            Section {
                heading: "Source by source".into(),
                items: by_source,
            },
        ],
        notes,
    )
}

// ------------------------------------------------------------------------------------------------
// comparison and gaps
// ------------------------------------------------------------------------------------------------

fn conflict(a: &str, b: &str) -> Option<&'static str> {
    if text::negates(a) != text::negates(b) {
        return Some("one says no");
    }
    let (na, nb) = (text::numbers(a), text::numbers(b));
    if !na.is_empty() && !nb.is_empty() && na != nb {
        return Some("different numbers");
    }
    let wa: HashSet<String> = crate::recall::query::words(a).into_iter().collect();
    let wb: HashSet<String> = crate::recall::query::words(b).into_iter().collect();
    for (x, y) in text::OPPOSITES {
        if (wa.contains(x) && wb.contains(y) && !wa.contains(y))
            || (wa.contains(y) && wb.contains(x) && !wa.contains(x))
        {
            return Some("opposite words");
        }
    }
    None
}

/// The short labels of the two compared sources.
fn compare_labels(ctx: &Ctx, a: (&str, &str), b: (&str, &str)) -> (String, String) {
    let first = |x: (&str, &str)| {
        ctx.of_source(x.0, x.1)
            .first()
            .map(|s| short_label(&ctx.ix.passage(*s).label))
            .unwrap_or_default()
    };
    (first(a), first(b))
}

fn short_label(l: &str) -> String {
    if l.chars().count() <= 40 {
        l.to_string()
    } else {
        format!(
            "{}\u{2026}",
            l.chars().take(39).collect::<String>().trim_end()
        )
    }
}

/// Compare two sources of the notebook (each must be activated): agreements, contradictions with
/// verbatim quotes from both, and what only one of them covers.
pub fn compare(ctx: &Ctx, a: (&str, &str), b: (&str, &str)) -> Result<Doc> {
    let sa = ctx.of_source(a.0, a.1);
    let sb = ctx.of_source(b.0, b.1);
    if sa.is_empty() || sb.is_empty() {
        return Err(Error::Invalid(
            "compare needs two activated sources of this notebook".into(),
        ));
    }
    let label = |s: usize| {
        let l = &ctx.ix.passage(s).label;
        if l.chars().count() <= 40 {
            l.clone()
        } else {
            format!(
                "{}\u{2026}",
                l.chars().take(39).collect::<String>().trim_end()
            )
        }
    };
    let la = label(sa[0]);
    let lb = label(sb[0]);
    let mut notes = ctx.notes();
    let mut agree = Vec::new();
    let mut contra = Vec::new();
    let mut used_a = HashSet::new();
    let mut used_b = HashSet::new();
    let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
    for &x in &sa {
        for &y in &sb {
            let (j, inter) = text::overlap(&ctx.ix.sents[x].toks, &ctx.ix.sents[y].toks);
            if inter >= 2 && j >= 0.3 {
                pairs.push((j, x, y));
            }
        }
    }
    pairs.sort_by(|p, q| {
        q.0.partial_cmp(&p.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then((p.1, p.2).cmp(&(q.1, q.2)))
    });
    for (j, x, y) in pairs {
        if used_a.contains(&x) || used_b.contains(&y) {
            continue;
        }
        let (tx, ty) = (ctx.ix.text(x), ctx.ix.text(y));
        if let Some(why) = conflict(tx, ty) {
            used_a.insert(x);
            used_b.insert(y);
            let (nx, ny) = (notes.of(x), notes.of(y));
            contra.push(item(
                Some(why.into()),
                format!(
                    "{la}: \u{201c}{tx}\u{201d} [{nx}] \u{b7} {lb}: \u{201c}{ty}\u{201d} [{ny}]"
                ),
                vec![nx, ny],
            ));
        } else if j >= 0.45 && agree.len() < 8 {
            used_a.insert(x);
            used_b.insert(y);
            let (nx, ny) = (notes.of(x), notes.of(y));
            agree.push(item(
                None,
                format!(
                    "{la}: \u{201c}{tx}\u{201d} [{nx}] \u{b7} {lb}: \u{201c}{ty}\u{201d} [{ny}]"
                ),
                vec![nx, ny],
            ));
        }
        // agreements stop at eight; the search for contradictions goes on (two conversations that
        // repeat the same dialogue would otherwise fill the list before the one changed view)
        if contra.len() >= 12 {
            break;
        }
    }
    let only = |mine: &[usize], other: &[usize], notes: &mut Notes<'_>| -> Vec<Item> {
        let theirs: HashSet<&String> = other
            .iter()
            .flat_map(|s| ctx.ix.sents[*s].toks.iter())
            .collect();
        let mut v: Vec<usize> = ctx
            .summary(mine, 8)
            .into_iter()
            .filter(|s| {
                let t = &ctx.ix.sents[*s].toks;
                let shared = t.iter().filter(|w| theirs.contains(w)).count();
                (shared as f64) < 0.34 * t.len() as f64
            })
            .collect();
        v.truncate(4);
        v.into_iter()
            .map(|s| item(None, ctx.ix.text(s), vec![notes.of(s)]))
            .collect()
    };
    let oa = only(&sa, &sb, &mut notes);
    let ob = only(&sb, &sa, &mut notes);
    let mut d = ctx.doc(
        "compare",
        format!("{la} \u{2194} {lb}"),
        vec![
            Section {
                heading: "Contradictions".into(),
                items: contra,
            },
            Section {
                heading: "Agreements".into(),
                items: agree,
            },
            Section {
                heading: format!("Only in {la}"),
                items: oa,
            },
            Section {
                heading: format!("Only in {lb}"),
                items: ob,
            },
        ],
        notes,
    );
    if d.sections.is_empty() {
        d.intro
            .push_str(" The two sources share too little to compare.");
    }
    Ok(d)
}

/// Question sentences of the sources that no statement answers.
pub(crate) fn unanswered(ix: &Index) -> Vec<usize> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for q in 0..ix.sents.len() {
        let qt = ix.text(q);
        // the person's own questions: an assistant's offer ("Want me to…?") is no open question
        if !text::is_question(qt)
            || qt.split_whitespace().count() < 4
            || ix.passage(q).speaker.as_deref() == Some("assistant")
            || super::model::is_offer(qt)
            || !seen.insert(qt.to_lowercase())
        {
            continue;
        }
        let qs: Vec<String> = ix.sents[q].toks.clone();
        let answered = (0..ix.sents.len()).any(|s| {
            s != q && !text::is_question(ix.text(s)) && {
                let have: HashSet<&String> = ix.sents[s].toks.iter().collect();
                let hit = qs.iter().filter(|t| have.contains(t)).count();
                hit as f64 >= 0.6 * qs.len() as f64
            }
        });
        if !answered {
            out.push(q);
        }
    }
    out
}

/// "What is missing?": questions the sources ask and do not answer, gaps in time, topics mentioned
/// once, sources switched off; plus offers of web research that wait for consent.
#[must_use]
pub fn gaps(ctx: &Ctx) -> Doc {
    let mut notes = ctx.notes();
    let open_q = unanswered(&ctx.ix);
    let questions: Vec<Item> = open_q
        .iter()
        .take(10)
        .map(|s| item(None, ctx.ix.text(*s), vec![notes.of(*s)]))
        .collect();
    // time: a gap longer than 30 days and three times the usual distance
    let mut times: Vec<i64> = ctx.ix.passages.iter().map(|p| p.at).collect();
    times.sort_unstable();
    times.dedup();
    let mut diffs: Vec<i64> = times.windows(2).map(|w| w[1] - w[0]).collect();
    let mut sorted = diffs.clone();
    sorted.sort_unstable();
    let median = sorted.get(sorted.len() / 2).copied().unwrap_or(0);
    let limit = (30 * 86_400_000_i64).max(3 * median);
    let mut time_items = Vec::new();
    for (i, d) in diffs.drain(..).enumerate() {
        if d > limit {
            let days = d / 86_400_000;
            time_items.push(item(
                Some(format!("{days} days")),
                format!(
                    "Nothing between {} and {}.",
                    ctx.date(times[i]),
                    ctx.date(times[i + 1])
                ),
                Vec::new(),
            ));
        }
    }
    // coverage: topics that appear in a single sentence only
    let thin: Vec<Item> = text::terms(&ctx.ix, None, 40)
        .into_iter()
        .filter(|t| t.sents.len() == 1 && t.stems.len() == 1)
        .take(6)
        .map(|t| {
            let s = t.sents[0];
            item(Some(t.label.clone()), ctx.ix.text(s), vec![notes.of(s)])
        })
        .collect();
    let mut cover = Vec::new();
    if ctx.off > 0 {
        cover.push(item(
            None,
            format!(
                "{} source{} switched off; what {} was not read.",
                ctx.off,
                if ctx.off == 1 { " is" } else { "s are" },
                if ctx.off == 1 {
                    "it holds"
                } else {
                    "they hold"
                }
            ),
            Vec::new(),
        ));
    }
    let research: Vec<Research> = open_q
        .iter()
        .take(5)
        .map(|s| Research {
            question: ctx.ix.text(*s).to_string(),
            needs_consent: true,
        })
        .collect();
    let mut d = ctx.doc(
        "gaps",
        format!("What is missing: {}", ctx.title),
        vec![
            Section {
                heading: "Questions your sources leave open".into(),
                items: questions,
            },
            Section {
                heading: "Gaps in time".into(),
                items: time_items,
            },
            Section {
                heading: "Mentioned only once".into(),
                items: thin,
            },
            Section {
                heading: "Coverage".into(),
                items: cover,
            },
        ],
        notes,
    );
    d.research = research;
    d
}

/// What happens when the person answers an offer of web research. Without a yes nothing happens;
/// with a yes this build still sends nothing: web research (02 §7) is not built, and the way out
/// (`Research web` in "What can leave this Mac") stays off.
pub fn research(consent: bool, question: &str) -> Result<Value> {
    if !consent {
        return Err(Error::Invalid(
            "web research leaves this Mac: it starts only after you say yes".into(),
        ));
    }
    Ok(json!({
        "question": question,
        "started": false,
        "sent": 0,
        "reason": "Research with the web is not built in this version. Nothing left this Mac.",
    }))
}

// ------------------------------------------------------------------------------------------------
// mind map
// ------------------------------------------------------------------------------------------------

/// A node of the mind map.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MindNode {
    /// `m0`, `m1`, …
    pub id: String,
    /// Label, at most 60 characters.
    pub label: String,
    /// How much the sources say (sentences).
    pub weight: u32,
    /// Footnotes.
    pub refs: Vec<usize>,
    /// The question a click asks in the notebook chat (15 test 22).
    pub question: String,
    /// Children.
    pub children: Vec<MindNode>,
}

/// The mind map: a radial tree of the notebook's topics.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MindMap {
    /// Title.
    pub title: String,
    /// The root (the notebook).
    pub root: MindNode,
    /// Nodes in all.
    pub nodes: u32,
    /// Footnotes.
    pub footnotes: Vec<Footnote>,
}

fn short(s: &str) -> String {
    if s.chars().count() <= 60 {
        s.to_string()
    } else {
        format!(
            "{}\u{2026}",
            s.chars().take(59).collect::<String>().trim_end()
        )
    }
}

/// Root → 3–9 topics → up to 4 sub-topics each (from the topic's own sentences); every node with
/// footnotes and a question.
#[must_use]
pub fn mindmap(ctx: &Ctx) -> MindMap {
    let mut notes = ctx.notes();
    let mut next = 0u32;
    let mut id = || {
        let s = format!("m{next}");
        next += 1;
        s
    };
    let root_id = id();
    // the topics first, so that a topic is never taken as another topic's sub-topic
    let mut used: HashSet<String> = HashSet::new();
    let tops: Vec<Term> = text::terms(&ctx.ix, None, 9)
        .into_iter()
        .filter(|t| used.insert(t.label.to_lowercase()))
        .collect();
    let mut branches = Vec::new();
    for t in tops {
        let mut kids = Vec::new();
        for c in text::terms(&ctx.ix, Some(&t.sents), 8) {
            if c.stems.iter().any(|s| t.stems.contains(s)) || !used.insert(c.label.to_lowercase()) {
                continue;
            }
            let refs = c.sents.iter().take(3).map(|s| notes.of(*s)).collect();
            kids.push(MindNode {
                id: id(),
                label: short(&c.label),
                weight: c.sents.len() as u32,
                refs,
                question: format!("What do my sources say about {} and {}?", t.label, c.label),
                children: Vec::new(),
            });
            if kids.len() >= 4 {
                break;
            }
        }
        let refs = ctx
            .central(&t.sents)
            .into_iter()
            .take(3)
            .map(|s| notes.of(s))
            .collect();
        branches.push(MindNode {
            id: id(),
            label: short(&t.label),
            weight: t.sents.len() as u32,
            refs,
            question: format!("What do my sources say about {}?", t.label),
            children: kids,
        });
    }
    let count = 1 + branches.iter().map(|b| 1 + b.children.len()).sum::<usize>();
    MindMap {
        title: ctx.title.clone(),
        root: MindNode {
            id: root_id,
            label: short(&ctx.title),
            weight: ctx.ix.sents.len() as u32,
            refs: Vec::new(),
            question: format!("What are the main points of {}?", ctx.title),
            children: branches,
        },
        nodes: count as u32,
        footnotes: notes.list,
    }
}

// ------------------------------------------------------------------------------------------------
// slides
// ------------------------------------------------------------------------------------------------

/// A bar chart drawn from the record (no AI pictures).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Chart {
    /// What the bars count.
    pub title: String,
    /// Label and value.
    pub bars: Vec<(String, u32)>,
}

/// A slide.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Slide {
    /// Title.
    pub title: String,
    /// Bullets (quotes with footnotes, or plain lines).
    pub bullets: Vec<Item>,
    /// A chart from the data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chart: Option<Chart>,
}

/// The slide outline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Deck {
    /// Title.
    pub title: String,
    /// Slides.
    pub slides: Vec<Slide>,
    /// Footnotes.
    pub footnotes: Vec<Footnote>,
}

/// Most words of bullet text on one slide (D-090): two short bullets, or one long one.
pub const SLIDE_WORDS: usize = 32;
/// Most bullets on one slide.
pub const SLIDE_BULLETS: usize = 2;

/// Bullets split over slides of at most [`SLIDE_BULLETS`] bullets and [`SLIDE_WORDS`] words; a
/// single longer bullet gets a slide of its own.
#[must_use]
pub fn split_bullets(bullets: Vec<Item>) -> Vec<Vec<Item>> {
    let mut out: Vec<Vec<Item>> = Vec::new();
    let mut cur: Vec<Item> = Vec::new();
    let mut words = 0;
    for b in bullets {
        let n = b.text.split_whitespace().count();
        if !cur.is_empty() && (cur.len() >= SLIDE_BULLETS || words + n > SLIDE_WORDS) {
            out.push(std::mem::take(&mut cur));
            words = 0;
        }
        words += n;
        cur.push(b);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Title, agenda, one slide per topic (three quoted bullets), sources and time as charts.
#[must_use]
pub fn slides(ctx: &Ctx) -> Deck {
    let mut notes = ctx.notes();
    let terms = text::terms(&ctx.ix, None, 6);
    let mut out = vec![Slide {
        title: ctx.title.clone(),
        bullets: vec![item(None, ctx.intro(), Vec::new())],
        chart: None,
    }];
    if !terms.is_empty() {
        out.push(Slide {
            title: "What the sources cover".into(),
            bullets: terms
                .iter()
                .map(|t| item(None, cap_first(&t.label), Vec::new()))
                .collect(),
            chart: None,
        });
    }
    for t in &terms {
        let mut seen = HashSet::new();
        let bullets: Vec<Item> = ctx
            .central(&t.sents)
            .into_iter()
            .filter(|s| seen.insert(ctx.ix.text(*s).to_lowercase()))
            .take(3)
            .map(|s| item(None, ctx.ix.text(s), vec![notes.of(s)]))
            .collect();
        // text stays inside the slide box (critic round 2 G3/N10): at most two bullets and about
        // 32 words per slide; the rest goes on a second slide of the same topic
        for (k, part) in split_bullets(bullets).into_iter().enumerate() {
            out.push(Slide {
                title: if k == 0 {
                    cap_first(&t.label)
                } else {
                    format!("{} (continued)", cap_first(&t.label))
                },
                bullets: part,
                chart: None,
            });
        }
    }
    // charts from the data: entries per source, entries per month
    let mut per_source: Vec<(String, u32)> = Vec::new();
    for p in &ctx.ix.passages {
        match per_source.iter_mut().find(|(l, _)| *l == p.label) {
            Some(e) => e.1 += 1,
            None => per_source.push((p.label.clone(), 1)),
        }
    }
    let mut months: BTreeMap<String, u32> = BTreeMap::new();
    for p in &ctx.ix.passages {
        let ts = jiff::Timestamp::from_millisecond(p.at).unwrap_or(jiff::Timestamp::UNIX_EPOCH);
        *months
            .entry(
                ts.to_zoned_datetime(ctx.tz.clone())
                    .strftime("%Y-%m")
                    .to_string(),
            )
            .or_default() += 1;
    }
    // the charts come right after the title slide, so the deck opens on the data (critic N10)
    let mut charts = Vec::new();
    if months.len() > 1 {
        // at most six bars fit a slide: the last six months
        let all = months.len();
        let bars: Vec<(String, u32)> = months.into_iter().skip(all.saturating_sub(6)).collect();
        charts.push(Slide {
            title: "Over time".into(),
            bullets: Vec::new(),
            chart: Some(Chart {
                title: if all > 6 {
                    "Entries per month · the last six months".into()
                } else {
                    "Entries per month".into()
                },
                bars,
            }),
        });
    }
    // a chart on a slide holds at most five bars: the four largest sources and the rest together
    if per_source.len() > 5 {
        per_source.sort_by_key(|x| std::cmp::Reverse(x.1));
        let rest: u32 = per_source[4..].iter().map(|x| x.1).sum();
        let n = per_source.len() - 4;
        per_source.truncate(4);
        per_source.push((format!("{n} other sources"), rest));
    }
    if !per_source.is_empty() {
        charts.push(Slide {
            title: "Sources".into(),
            bullets: Vec::new(),
            chart: Some(Chart {
                title: "Entries, notes and lessons per source".into(),
                bars: per_source,
            }),
        });
    }
    let at = 1.min(out.len());
    out.splice(at..at, charts);
    Deck {
        title: ctx.title.clone(),
        slides: out,
        footnotes: notes.list,
    }
}

// ------------------------------------------------------------------------------------------------
// audio overview script
// ------------------------------------------------------------------------------------------------

/// Options of the audio overview (15 B2, 02 §6.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioOptions {
    /// 3, 8 or 15.
    pub minutes: u32,
    /// `casual`, `factual`, `critical`.
    pub tone: String,
    /// `en` or `de`.
    pub language: String,
}

impl Default for AudioOptions {
    fn default() -> Self {
        Self {
            minutes: 8,
            tone: "factual".into(),
            language: "en".into(),
        }
    }
}

/// A line of the script.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScriptLine {
    /// Position.
    pub i: usize,
    /// `VOICE_A` or `VOICE_B`.
    pub voice: String,
    /// Chapter index.
    pub chapter: usize,
    /// What is said.
    pub text: String,
    /// Footnotes (every statement has one).
    pub refs: Vec<usize>,
    /// A statement from the sources (true) or moderation (false: questions, links, greetings).
    pub statement: bool,
    /// Where the line starts in the spoken file, ms (once a voice has read it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_ms: Option<i64>,
    /// Where it ends, ms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_ms: Option<i64>,
}

/// Who reads the script: nothing is called in this build.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoicePlan {
    /// `none`: the script is text only.
    pub engine: String,
    /// The ways it can be read.
    pub options: Vec<String>,
    /// Calls to a voice service made (always 0).
    pub calls_made: u32,
    /// Plain words.
    pub note: String,
}

/// The audio overview as a script with sources.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Script {
    /// Title.
    pub title: String,
    /// Options.
    pub options: AudioOptions,
    /// About 150 words a minute.
    pub target_words: u32,
    /// Words written.
    pub words: u32,
    /// Chapters.
    pub chapters: Vec<String>,
    /// Lines.
    pub lines: Vec<ScriptLine>,
    /// Footnotes.
    pub footnotes: Vec<Footnote>,
    /// The voice.
    pub voice: VoicePlan,
    /// The sources hold less than the chosen length (honest: no padding).
    pub short: bool,
    /// The spoken file under the record's folder (`Notebooks/<slug>.m4a`), once a voice read it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Its length, ms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<i64>,
}

struct Phr {
    welcome: &'static str,
    go: &'static str,
    ask: [&'static str; 3],
    more: &'static str,
    push: &'static str,
    no_push: &'static str,
    bye: &'static str,
    intro: &'static str,
    outro: &'static str,
}

fn phrases(lang: &str, tone: &str) -> Phr {
    let de = lang == "de";
    let ask = match (de, tone) {
        (false, "casual") => [
            "So, what about {t}?",
            "Okay, and {t}?",
            "Tell me about {t}.",
        ],
        (false, "critical") => [
            "What do the sources really show about {t}?",
            "Is {t} as solid as it sounds?",
            "Where does {t} come from?",
        ],
        (false, _) => [
            "Next: {t}.",
            "What do the sources say about {t}?",
            "On to {t}.",
        ],
        (true, "casual") => [
            "Und, was ist mit {t}?",
            "Okay, und {t}?",
            "Erzähl mal von {t}.",
        ],
        (true, "critical") => [
            "Was zeigen die Quellen wirklich über {t}?",
            "Ist {t} so sicher, wie es klingt?",
            "Woher kommt {t}?",
        ],
        (true, _) => ["Weiter: {t}.", "Was sagen die Quellen zu {t}?", "Zu {t}."],
    };
    if de {
        Phr {
            welcome: "Willkommen. Heute geht es um {title}, aus {n} deiner Quellen.",
            go: "Gehen wir durch, was sie sagen.",
            ask,
            more: "Dazu:",
            push: "Aber nicht alles passt zusammen:",
            no_push: "Die Quellen widersprechen sich hier nicht.",
            bye: "Das war der Überblick. Alles Gesagte steht so in deinen Quellen.",
            intro: "Einleitung",
            outro: "Schluss",
        }
    } else {
        Phr {
            welcome: "Welcome. Today: {title}, from {n} of your sources.",
            go: "Let's go through what they say.",
            ask,
            more: "Also:",
            push: "But not everything fits together:",
            no_push: "The sources don't contradict each other here.",
            bye: "That was the overview. Everything said here is in your sources, word for word.",
            intro: "Intro",
            outro: "Outro",
        }
    }
}

fn words_of(s: &str) -> u32 {
    s.split_whitespace().count() as u32
}

fn say(
    lines: &mut Vec<ScriptLine>,
    words: &mut u32,
    voice: &str,
    chapter: usize,
    text: String,
    refs: Vec<usize>,
) {
    *words += words_of(&text);
    let i = lines.len();
    lines.push(ScriptLine {
        i,
        voice: voice.into(),
        chapter,
        statement: !refs.is_empty(),
        text,
        refs,
        start_ms: None,
        end_ms: None,
    });
}

/// The audio overview script: two voices, chapters by topic, every statement a quoted sentence
/// with its footnote. Length about `minutes × 150` words, never padded.
pub fn audio(ctx: &Ctx, opts: &AudioOptions) -> Result<Script> {
    if ![3, 8, 15].contains(&opts.minutes) {
        return Err(Error::Invalid("length is 3, 8 or 15 minutes".into()));
    }
    if !["casual", "factual", "critical"].contains(&opts.tone.as_str()) {
        return Err(Error::Invalid("tone is casual, factual or critical".into()));
    }
    if !["en", "de"].contains(&opts.language.as_str()) {
        return Err(Error::Invalid("language is en or de".into()));
    }
    let de = opts.language == "de";
    let ph = phrases(&opts.language, &opts.tone);
    let target = opts.minutes * 150;
    let mut notes = ctx.notes();
    let mut lines: Vec<ScriptLine> = Vec::new();
    let mut words = 0u32;
    let sources: HashSet<(&str, &str)> = ctx
        .ix
        .passages
        .iter()
        .map(|p| (p.source_type.as_str(), p.source_id.as_str()))
        .collect();
    let mut chapters = vec![ph.intro.to_string()];
    say(
        &mut lines,
        &mut words,
        "VOICE_A",
        0,
        ph.welcome
            .replace("{title}", &ctx.title)
            .replace("{n}", &sources.len().to_string()),
        Vec::new(),
    );
    say(
        &mut lines,
        &mut words,
        "VOICE_B",
        0,
        ph.go.into(),
        Vec::new(),
    );
    let terms = text::terms(&ctx.ix, None, 9);
    let per_topic = if terms.is_empty() {
        target
    } else {
        target / terms.len() as u32
    };
    let mut used: HashSet<usize> = HashSet::new();
    for (ti, t) in terms.iter().enumerate() {
        let budget_end = words + per_topic.max(60);
        let ch = chapters.len();
        chapters.push(cap_first(&t.label));
        say(
            &mut lines,
            &mut words,
            "VOICE_A",
            ch,
            ph.ask[ti % 3].replace("{t}", &t.label),
            Vec::new(),
        );
        let mut said = 0;
        let mut last_who = String::new();
        for s in ctx.central(&t.sents) {
            if used.contains(&s) || words >= budget_end || words >= target {
                continue;
            }
            let p = ctx.ix.passage(s);
            let who = chat::who(p, de);
            // who said it, once per speaker in a topic; the date only on the first line
            let lead = if said == 0 {
                format!("{who}, {}: ", long_date(p.at, &ctx.tz, de))
            } else if who != last_who {
                format!("{who}: ")
            } else if said == 2 {
                format!("{} ", ph.more)
            } else {
                String::new()
            };
            let line = format!("{lead}\u{201c}{}\u{201d}", ctx.ix.text(s));
            // never past the chosen length (the script is short rather than long)
            if words + words_of(&line) > target {
                continue;
            }
            used.insert(s);
            let n = notes.of(s);
            let voice = if said % 2 == 0 { "VOICE_B" } else { "VOICE_A" };
            say(&mut lines, &mut words, voice, ch, line, vec![n]);
            last_who = who;
            said += 1;
        }
        if opts.tone == "critical" {
            // a counterpoint: a sentence of the topic that negates another one
            let neg = t
                .sents
                .iter()
                .copied()
                .find(|s| !used.contains(s) && text::negates(ctx.ix.text(*s)));
            match neg {
                Some(s) => {
                    used.insert(s);
                    let n = notes.of(s);
                    say(
                        &mut lines,
                        &mut words,
                        "VOICE_A",
                        ch,
                        format!("{} \u{201c}{}\u{201d}", ph.push, ctx.ix.text(s)),
                        vec![n],
                    );
                }
                None => say(
                    &mut lines,
                    &mut words,
                    "VOICE_A",
                    ch,
                    ph.no_push.into(),
                    Vec::new(),
                ),
            }
        }
        if words >= target {
            break;
        }
    }
    let ch = chapters.len();
    chapters.push(ph.outro.into());
    say(
        &mut lines,
        &mut words,
        "VOICE_B",
        ch,
        ph.bye.into(),
        Vec::new(),
    );
    let short = words * 100 < target * 85;
    Ok(Script {
        title: ctx.title.clone(),
        options: opts.clone(),
        target_words: target,
        words,
        chapters,
        lines,
        footnotes: notes.list,
        voice: VoicePlan {
            engine: "none".into(),
            options: vec![
                "A local voice on this Mac (macOS speech or a local model)".into(),
                "Your own ElevenLabs key (only when the TTS way out is on in What can leave this Mac)".into(),
            ],
            calls_made: 0,
            note: "This is the script. CORTEX did not call any voice service; VOICE_A and VOICE_B mark who reads each line.".into(),
        },
        short,
        file: None,
        duration_ms: None,
    })
}

/// Pause between two lines and between two chapters of the spoken overview, ms.
const PAUSE_LINE_MS: i64 = 350;
const PAUSE_CHAPTER_MS: i64 = 900;

/// Read the script aloud with a local voice (15 B2: "lokale Stimme"): every line rendered on its
/// own, joined with short pauses into `<home>/Notebooks/<slug>.m4a`, each line's start and end
/// kept so the player shows the line being read and "Interrupt and ask" knows where it stopped.
/// The voice is on this Mac (`say`): nothing leaves it.
pub fn voice_over(
    script: &mut Script,
    v: &dyn crate::studio::voice::Voice,
    home: &std::path::Path,
    slug: &str,
) -> Result<()> {
    use crate::studio::voice::{self, Pcm};
    if v.is_external() {
        return Err(Error::Invalid(
            "a notebook overview is read by a voice on this Mac only".into(),
        ));
    }
    let dir = home.join("Notebooks");
    std::fs::create_dir_all(&dir)?;
    let tmp = dir.join(format!(".{slug}.parts"));
    std::fs::create_dir_all(&tmp)?;
    let mut all: Option<Pcm> = None;
    let mut last_chapter = usize::MAX;
    for line in &mut script.lines {
        let f = tmp.join(format!("line-{}.aiff", line.i));
        v.render(&line.text, &line.voice, 165, &f)?;
        let pcm = voice::read_aiff(&std::fs::read(&f)?)?;
        let _ = std::fs::remove_file(&f);
        let acc = all.get_or_insert_with(|| Pcm {
            channels: pcm.channels,
            rate: pcm.rate,
            data: Vec::new(),
        });
        if pcm.channels != acc.channels || pcm.rate != acc.rate {
            return Err(Error::Invalid("the voice changed its audio format".into()));
        }
        if last_chapter != usize::MAX {
            let gap = if line.chapter == last_chapter {
                PAUSE_LINE_MS
            } else {
                PAUSE_CHAPTER_MS
            };
            acc.data
                .extend(Pcm::silence(acc.channels, acc.rate, gap).data);
        }
        last_chapter = line.chapter;
        line.start_ms = Some(acc.millis());
        acc.data.extend(pcm.data);
        line.end_ms = Some(acc.millis());
    }
    let Some(pcm) = all else {
        return Err(Error::Invalid("the script has no lines".into()));
    };
    let aiff = tmp.join("all.aiff");
    std::fs::write(&aiff, voice::write_aiff(&pcm))?;
    let m4a = dir.join(format!("{slug}.m4a"));
    voice::to_m4a(&aiff, &m4a)?;
    let _ = std::fs::remove_dir_all(&tmp);
    script.duration_ms = Some(voice::duration_ms(&m4a).unwrap_or_else(|_| pcm.millis()));
    script.file = Some(format!("Notebooks/{slug}.m4a"));
    script.voice = VoicePlan {
        engine: v.engine(),
        options: Vec::new(),
        calls_made: 0,
        note: "Read by this Mac's own voice. Nothing left this Mac.".into(),
    };
    Ok(())
}

/// "Interrupt and ask" (15 B2): a chat turn during the audio overview. The lines around `line`
/// lead (their sources count more); the answer still comes only from the activated sources.
pub fn interrupt(
    conn: &Connection,
    notebook: &str,
    output_id: &str,
    line: usize,
    question: &str,
    model: Option<AskModel<'_>>,
) -> Result<(ChatAnswer, usize)> {
    let out = super::output(conn, notebook, output_id)?;
    if out.kind != "audio" {
        return Err(Error::Invalid(
            "interrupting works on an audio overview".into(),
        ));
    }
    let script: Script = serde_json::from_value(out.body)?;
    if line >= script.lines.len() {
        return Err(Error::Invalid("no such line in the script".into()));
    }
    let around = line.saturating_sub(1)..=(line + 1).min(script.lines.len() - 1);
    let mut focus: Vec<String> = Vec::new();
    for l in &script.lines[around] {
        for r in &l.refs {
            if let Some(f) = script.footnotes.iter().find(|f| f.n == *r) {
                focus.push(f.unit_id.clone());
            }
        }
    }
    let answer = chat::chat(conn, notebook, question, &focus, model)?;
    Ok((answer, line))
}

// ------------------------------------------------------------------------------------------------
// cards and quiz
// ------------------------------------------------------------------------------------------------

/// A card suggestion for Learn (15 A4 "Notebook → Lernstapel"): plain data, nothing is stored.
/// Learn turns an accepted one into a `card_notes` row: `note_type` `basic` (fields `Front`,
/// `Back`) or `cloze` (fields `Text` = `front`, `Back Extra` = empty), `source_type` = this
/// `source_type` (`record`, `conversation`, `note`, `lesson`, `file`, `folder` — or `notebook` with
/// the notebook id), `source_id`, `quote`, `created_by = 'ai'` only when a model wrote it (these
/// are extracted: `user` after the person accepts).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardSuggestion {
    /// `basic` or `cloze`.
    pub note_type: String,
    /// Question, or the cloze text with `{{c1::…}}`.
    pub front: String,
    /// The answer (at most 25 words).
    pub back: String,
    /// The evidence, verbatim in the source.
    pub quote: String,
    /// The notebook it came from.
    pub notebook_id: String,
    /// The notebook source.
    pub source_type: String,
    /// The notebook source.
    pub source_id: String,
    /// `record`, `note`, `lesson`.
    pub unit_type: String,
    /// The entry (`rec_…`), note or lesson the quote is in.
    pub unit_id: String,
    /// Where the quote starts in the unit's text (characters).
    pub start_char: usize,
    /// Where it ends (characters, exclusive).
    pub end_char: usize,
}

const YES_NO: [&str; 16] = [
    "is", "are", "do", "does", "did", "can", "could", "will", "would", "should", "has", "have",
    "was", "were", "ist", "sind",
];

/// The quality rules of 15 A4 a suggestion must pass: one answer of at most 25 words, no yes/no
/// question, the question does not give the answer away.
#[must_use]
pub fn card_ok(c: &CardSuggestion) -> bool {
    let back_words = c.back.split_whitespace().count();
    if back_words == 0 || back_words > 25 {
        return false;
    }
    let first = c
        .front
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_lowercase();
    if c.note_type == "basic"
        && c.front.trim_end().ends_with('?')
        && YES_NO.contains(&first.as_str())
    {
        return false;
    }
    if c.note_type == "basic" && c.front.to_lowercase().contains(&c.back.to_lowercase()) {
        return false;
    }
    if c.note_type == "cloze" && !c.front.contains("{{c1::") {
        return false;
    }
    true
}

fn suggestion(
    ctx: &Ctx,
    notebook: &str,
    s: usize,
    note_type: &str,
    front: String,
    back: String,
) -> CardSuggestion {
    let x = &ctx.ix.sents[s];
    let p: &Passage = &ctx.ix.passages[x.p];
    CardSuggestion {
        note_type: note_type.into(),
        front,
        back,
        quote: ctx.ix.text(s).to_string(),
        notebook_id: notebook.into(),
        source_type: p.source_type.clone(),
        source_id: p.source_id.clone(),
        unit_type: p.unit_type.clone(),
        unit_id: p.unit_id.clone(),
        start_char: p.text[..x.start].chars().count(),
        end_char: p.text[..x.end].chars().count(),
    }
}

fn add(
    c: CardSuggestion,
    s: usize,
    out: &mut Vec<CardSuggestion>,
    used: &mut HashSet<usize>,
    fronts: &mut HashSet<String>,
    max: usize,
) -> bool {
    if out.len() >= max
        || used.contains(&s)
        || !card_ok(&c)
        || !fronts.insert(c.front.to_lowercase())
    {
        return false;
    }
    used.insert(s);
    out.push(c);
    true
}

/// Card suggestions from an index, made by the content-phrase rules of [`crate::learn::phrase`]
/// (D-090): a definition ("X is a Y" → "What is X?") when the subject is a content phrase, else a
/// gap card over one number with its unit, named thing or noun phrase of the sentence. Each passes
/// [`card_ok`], one per sentence, no duplicate fronts. A sentence with no good phrase makes nothing.
#[must_use]
pub fn cards_from(ctx: &Ctx, notebook: &str, max: usize) -> Vec<CardSuggestion> {
    use crate::learn::phrase;
    let mut out: Vec<CardSuggestion> = Vec::new();
    let mut fronts: HashSet<String> = HashSet::new();
    let mut used: HashSet<usize> = HashSet::new();
    let central = ctx.central(&ctx.all());
    // definitions first: they are the clearest cards
    for &s in &central {
        let t = ctx.ix.text(s);
        if let Some((q, a)) = phrase::definition(t) {
            let c = suggestion(ctx, notebook, s, "basic", q, a);
            add(c, s, &mut out, &mut used, &mut fronts, max);
        }
    }
    for &s in &central {
        if out.len() >= max {
            break;
        }
        if used.contains(&s) {
            continue;
        }
        let t = ctx.ix.text(s);
        let Some(p) = phrase::best_gap(t) else {
            continue;
        };
        let c = suggestion(
            ctx,
            notebook,
            s,
            "cloze",
            phrase::cloze(t, &p),
            p.text.clone(),
        );
        add(c, s, &mut out, &mut used, &mut fronts, max);
    }
    out
}

/// Card suggestions for Learn from a notebook's activated sources (at most `max`, 1–200).
/// Nothing is written: Learn shows them as proposals in Review and stores only what the person
/// accepts (15 A4, test 13).
pub fn card_suggestions(
    conn: &Connection,
    notebook: &str,
    max: usize,
) -> Result<Vec<CardSuggestion>> {
    if !(1..=200).contains(&max) {
        return Err(Error::Invalid("max is 1 to 200".into()));
    }
    let ctx = Ctx::load(conn, notebook)?;
    Ok(cards_from(&ctx, notebook, max))
}

/// A quiz question.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuizQuestion {
    /// Position.
    pub i: usize,
    /// `multiple_choice` or `short_answer`.
    pub kind: String,
    /// The question.
    pub prompt: String,
    /// Four options (multiple choice).
    pub options: Vec<String>,
    /// The right option, or the expected answer.
    pub answer: String,
    /// Footnotes: where the answer is.
    pub refs: Vec<usize>,
}

/// A quiz.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Quiz {
    /// Title.
    pub title: String,
    /// Questions.
    pub questions: Vec<QuizQuestion>,
    /// Footnotes.
    pub footnotes: Vec<Footnote>,
}

fn order_key(s: &str) -> u64 {
    // a fixed shuffle: FNV-1a of the text
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// A quiz from the card suggestions: a gap card becomes multiple choice when three wrong options of
/// the same kind exist in the notebook (numbers with the same unit, named things, noun phrases;
/// [`crate::learn::phrase::distractors`]), else a short answer; definitions are short answers.
/// The prompt is the source sentence with a blank, so it reads as a full sentence.
#[must_use]
pub fn quiz(ctx: &Ctx, notebook: &str, count: usize) -> Quiz {
    use crate::learn::phrase;
    let mut notes = ctx.notes();
    let cards = cards_from(ctx, notebook, count.max(5) * 2);
    let pool = phrase::pool((0..ctx.ix.sents.len()).map(|s| ctx.ix.text(s)));
    let mut questions = Vec::new();
    for c in cards {
        if questions.len() >= count {
            break;
        }
        // the footnote of the card's sentence
        let Some(s) = (0..ctx.ix.sents.len()).find(|s| {
            let x = &ctx.ix.sents[*s];
            ctx.ix.passages[x.p].unit_id == c.unit_id && ctx.ix.text(*s) == c.quote
        }) else {
            continue;
        };
        let n = notes.of(s);
        let i = questions.len();
        if c.note_type == "cloze" {
            let Some(p) = phrase::best_gap(&c.quote).filter(|p| p.text == c.back) else {
                continue;
            };
            let prompt = phrase::with_blank(&c.quote, &p);
            let mut options =
                phrase::distractors(&p, &c.quote, &pool, |o| order_key(&format!("{prompt}{o}")));
            if options.len() == 3 {
                options.push(c.back.clone());
                options.sort_by_key(|o| order_key(&format!("{prompt}{o}")));
                questions.push(QuizQuestion {
                    i,
                    kind: "multiple_choice".into(),
                    prompt,
                    options,
                    answer: c.back.clone(),
                    refs: vec![n],
                });
            } else {
                questions.push(QuizQuestion {
                    i,
                    kind: "short_answer".into(),
                    prompt,
                    options: Vec::new(),
                    answer: c.back.clone(),
                    refs: vec![n],
                });
            }
            continue;
        }
        if c.note_type == "basic" {
            questions.push(QuizQuestion {
                i,
                kind: "short_answer".into(),
                prompt: c.front.clone(),
                options: Vec::new(),
                answer: c.back.clone(),
                refs: vec![n],
            });
        }
    }
    Quiz {
        title: format!("Quiz: {}", ctx.title),
        questions,
        footnotes: notes.list,
    }
}

/// The grade of one answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Graded {
    /// Position.
    pub i: usize,
    /// What the person answered.
    pub given: String,
    /// The person gave an answer (an empty one is not graded).
    #[serde(default = "yes")]
    pub answered: bool,
    /// Right?
    pub correct: bool,
    /// The right answer.
    pub expected: String,
    /// `choice` or `words` (short answers: at least 60 % of the expected words).
    pub graded_by: String,
    /// Where the answer is (15 test 23).
    pub source: Option<Footnote>,
}

fn yes() -> bool {
    true
}

/// The result of a quiz attempt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuizResult {
    /// `qza_…`
    pub attempt_id: String,
    /// Right answers.
    pub score: u32,
    /// Questions.
    pub total: u32,
    /// `14 / 20 · 70 %`.
    pub summary: String,
    /// Per question.
    pub results: Vec<Graded>,
}

/// Grade an attempt and keep it (`quiz_attempts`).
pub fn grade(
    conn: &Connection,
    notebook: &str,
    output_id: &str,
    answers: &[String],
    now: i64,
) -> Result<QuizResult> {
    let out = super::output(conn, notebook, output_id)?;
    if out.kind != "quiz" {
        return Err(Error::Invalid("this output is not a quiz".into()));
    }
    let q: Quiz = serde_json::from_value(out.body)?;
    if answers.len() != q.questions.len() {
        return Err(Error::Invalid(format!(
            "the quiz has {} questions",
            q.questions.len()
        )));
    }
    let mut results = Vec::new();
    let mut score = 0u32;
    for (qq, given) in q.questions.iter().zip(answers) {
        // an empty answer is "not answered": never graded right (phase-8 critic P3)
        let answered = !given.trim().is_empty();
        let (correct, by) = if !answered {
            (false, "none")
        } else if qq.kind == "multiple_choice" {
            (
                given.trim().eq_ignore_ascii_case(qq.answer.trim()),
                "choice",
            )
        } else {
            let want: HashSet<String> = text::stems(&qq.answer).into_iter().collect();
            let have: HashSet<String> = text::stems(given).into_iter().collect();
            let hit = want.iter().filter(|w| have.contains(*w)).count();
            (
                !want.is_empty() && hit as f64 >= 0.6 * want.len() as f64,
                "words",
            )
        };
        score += u32::from(correct);
        results.push(Graded {
            i: qq.i,
            given: given.clone(),
            answered,
            correct,
            expected: qq.answer.clone(),
            graded_by: by.into(),
            source: qq
                .refs
                .first()
                .and_then(|r| q.footnotes.iter().find(|f| f.n == *r))
                .cloned(),
        });
    }
    let total = q.questions.len() as u32;
    let id = crate::ids::new_id("qza");
    conn.execute(
        "INSERT INTO quiz_attempts(id, notebook_output_id, answers, score, total, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![id, output_id, serde_json::to_string(answers)?, score, total, now],
    )?;
    let pct = (score * 100 + total / 2).checked_div(total).unwrap_or(0);
    Ok(QuizResult {
        attempt_id: id,
        score,
        total,
        summary: format!("{score} / {total} \u{b7} {pct} %"),
        results,
    })
}

// ------------------------------------------------------------------------------------------------
// one door for the saved outputs
// ------------------------------------------------------------------------------------------------

/// Make an output of `kind` (API name, see [`KINDS`]) and save it. `options`: `audio` takes
/// [`AudioOptions`]; `compare` takes `{"a": "<source id>", "b": "<source id>"}`; `quiz` takes
/// `{"count": 5..50}`.
pub fn generate(
    conn: &Connection,
    notebook: &str,
    kind: &str,
    options: &Value,
    now: i64,
) -> Result<super::Output> {
    let b = build(conn, notebook, kind, options, None, None)?;
    save(conn, notebook, &b, options, now)
}

/// An output made but not kept yet.
#[derive(Debug, Clone)]
pub struct Built {
    /// The stored kind.
    pub stored: &'static str,
    /// Title.
    pub title: String,
    /// The body, with `made` (how it was made).
    pub body: Value,
    /// The model that wrote it.
    pub model: Option<String>,
}

/// Keep a made output.
pub fn save(
    conn: &Connection,
    notebook: &str,
    b: &Built,
    options: &Value,
    now: i64,
) -> Result<super::Output> {
    let id = super::save_output(
        conn,
        notebook,
        b.stored,
        &b.title,
        options,
        &b.body,
        b.model.as_deref(),
        now,
    )?;
    super::output(conn, notebook, &id)
}

/// The model's version when there is a model and it gave a usable answer, else the rules' version
/// with the reason no model ran.
fn by_model<T>(
    model: Option<AskModel<'_>>,
    why_none: Option<&str>,
    with: impl FnOnce(AskModel<'_>) -> Result<std::result::Result<(T, Made), String>>,
    rules: impl FnOnce() -> Result<T>,
) -> Result<(T, Made)> {
    let why = match model {
        Some(m) => match with(m)? {
            Ok(x) => return Ok(x),
            Err(why) => Some(why),
        },
        None => why_none.map(str::to_string),
    };
    Ok((rules()?, Made::rules(why.as_deref())))
}

/// Make an output (read only): written by `model` for the quiz, the mind map, "What is missing?",
/// Compare and the audio script when one is given and answers usably, laid out by rules otherwise
/// (`why_none`: why no model was offered, shown to the person).
#[allow(clippy::too_many_lines, reason = "one arm per kind")]
pub fn build(
    conn: &Connection,
    notebook: &str,
    kind: &str,
    options: &Value,
    model: Option<AskModel<'_>>,
    why_none: Option<&str>,
) -> Result<Built> {
    let Some((api, stored)) = KINDS.iter().find(|(a, _)| *a == kind) else {
        return Err(Error::Invalid(format!("unknown output `{kind}`")));
    };
    let ctx = Ctx::load(conn, notebook)?;
    if ctx.ix.sents.is_empty() {
        return Err(Error::Invalid(
            "switch on at least one source with text to make this".into(),
        ));
    }
    let rules_only = || Made::rules(None);
    let (title, mut body, made): (String, Value, Made) = match *api {
        "study_guide" => {
            let d = study_guide(&ctx);
            (d.title.clone(), serde_json::to_value(d)?, rules_only())
        }
        "faq" => {
            let d = faq(&ctx);
            (d.title.clone(), serde_json::to_value(d)?, rules_only())
        }
        "timeline" => {
            let d = timeline(&ctx);
            (d.title.clone(), serde_json::to_value(d)?, rules_only())
        }
        "briefing" => {
            let d = briefing(&ctx);
            (d.title.clone(), serde_json::to_value(d)?, rules_only())
        }
        "gaps" => {
            let (d, made) = by_model(
                model,
                why_none,
                |m| super::model::gaps_doc(conn, &ctx, m),
                || Ok(gaps(&ctx)),
            )?;
            (d.title.clone(), serde_json::to_value(d)?, made)
        }
        "compare" => {
            let a = options.get("a").and_then(Value::as_str).unwrap_or_default();
            let b = options.get("b").and_then(Value::as_str).unwrap_or_default();
            let ta = super::type_of(a).unwrap_or_default();
            let tb = super::type_of(b).unwrap_or_default();
            let nb = super::get(conn, notebook)?;
            let find = |id: &str, ty: &str| -> String {
                nb.sources
                    .iter()
                    .find(|s| s.id == id)
                    .map_or_else(|| ty.to_string(), |s| s.source_type.clone())
            };
            if a == b {
                return Err(Error::Invalid("compare needs two different sources".into()));
            }
            let (fa, fb) = (find(a, ta), find(b, tb));
            let rules = compare(&ctx, (&fa, a), (&fb, b))?;
            let (la, lb) = compare_labels(&ctx, (&fa, a), (&fb, b));
            let (d, made) = by_model(
                model,
                why_none,
                |m| super::model::compare(conn, &ctx, (&fa, a), (&fb, b), &la, &lb, m),
                || Ok(rules),
            )?;
            (d.title.clone(), serde_json::to_value(d)?, made)
        }
        "mindmap" => {
            let (m, made) = by_model(
                model,
                why_none,
                |mm| super::model::mindmap(conn, &ctx, mm),
                || Ok(mindmap(&ctx)),
            )?;
            (
                format!("Mind map: {}", m.title),
                serde_json::to_value(m)?,
                made,
            )
        }
        "slides" => {
            let d = slides(&ctx);
            (
                format!("Slides: {}", d.title),
                serde_json::to_value(d)?,
                rules_only(),
            )
        }
        "audio" => {
            let o: AudioOptions = if options.is_null() {
                AudioOptions::default()
            } else {
                serde_json::from_value(options.clone())?
            };
            let (s, made) = by_model(
                model,
                why_none,
                |m| super::model::audio(conn, &ctx, &o, m),
                || audio(&ctx, &o),
            )?;
            (
                format!(
                    "Audio overview ({} min, {}): {}",
                    o.minutes, o.tone, s.title
                ),
                serde_json::to_value(s)?,
                made,
            )
        }
        "quiz" => {
            let count = options.get("count").and_then(Value::as_u64).unwrap_or(10) as usize;
            if !(5..=50).contains(&count) {
                return Err(Error::Invalid("a quiz has 5 to 50 questions".into()));
            }
            let (q, made) = by_model(
                model,
                why_none,
                |m| super::model::quiz(conn, &ctx, count, m),
                || Ok(quiz(&ctx, notebook, count)),
            )?;
            if q.questions.is_empty() {
                return Err(Error::Invalid(
                    "the sources hold too little for a quiz".into(),
                ));
            }
            (q.title.clone(), serde_json::to_value(q)?, made)
        }
        _ => return Err(Error::Invalid(format!("unknown output `{kind}`"))),
    };
    let model_name = made.model.clone();
    body["made"] = serde_json::to_value(&made)?;
    Ok(Built {
        stored,
        title,
        body,
        model: model_name,
    })
}

/// The API name of a stored kind (`guide` → `study_guide`).
#[must_use]
pub fn api_kind(stored: &str) -> &str {
    KINDS
        .iter()
        .find(|(_, s)| *s == stored)
        .map_or(stored, |(a, _)| a)
}

/// Footnote numbers a value refers to (for checks): every `refs` array inside.
#[must_use]
pub fn all_refs(v: &Value) -> Vec<usize> {
    let mut out = Vec::new();
    let mut stack = vec![v];
    while let Some(x) = stack.pop() {
        match x {
            Value::Object(m) => {
                for (k, val) in m {
                    if k == "refs" {
                        if let Some(a) = val.as_array() {
                            out.extend(a.iter().filter_map(Value::as_u64).map(|n| n as usize));
                        }
                    } else if k != "footnotes" {
                        stack.push(val);
                    }
                }
            }
            Value::Array(a) => stack.extend(a.iter()),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod decision_line_tests {
    use super::is_decision_line;

    #[test]
    fn decisions_are_statements_not_requests() {
        assert!(is_decision_line(
            "Decision: batch the replay in steps of 500 and keep all three devices in the test."
        ));
        assert!(is_decision_line(
            "We decided on Tauri 2 for the desktop app."
        ));
        assert!(!is_decision_line(
            "Summarise what we decided today in three lines."
        ));
        assert!(!is_decision_line(
            "The next step is to write down the decision you made today, in one sentence."
        ));
        assert!(!is_decision_line(
            "Last time you chose the simpler option and said you would revisit it."
        ));
        assert!(!is_decision_line("Did we decide on the relay?"));
    }
}
