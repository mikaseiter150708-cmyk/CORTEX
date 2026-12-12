//! The signal stage (05 §8.1 step 1): implicit signals from the course of a conversation (§8.3), the
//! dampers against false alarms (§8.5) and the forming of correction moments (§8.6).
//!
//! Everything here is a pure function over the records of one conversation in their order
//! ([`Turn`]); nothing reads or writes the database, nothing calls a model.

use super::lexicon::{self, noisy_or, Scan};
use super::text::{jaccard, words, Norm};
use super::Polarity;
use regex::Regex;
use std::collections::BTreeMap;
use std::sync::LazyLock;

/// Who speaks in a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speaker {
    /// The person.
    User,
    /// The AI's words.
    Assistant,
    /// Tool calls and tool output.
    Machine,
    /// Someone else.
    Other,
}

impl Speaker {
    /// Read `records.speaker`.
    #[must_use]
    pub fn parse(s: &str) -> Self {
        match s {
            "user" => Speaker::User,
            "assistant" => Speaker::Assistant,
            "machine" => Speaker::Machine,
            _ => Speaker::Other,
        }
    }
}

/// One record of a conversation, as the signal stage sees it.
#[derive(Debug, Clone)]
pub struct Turn {
    /// `rec_…`
    pub id: String,
    /// Who speaks.
    pub speaker: Speaker,
    /// The stored text.
    pub text: String,
    /// Moment of the record, UTC ms.
    pub at: i64,
    /// `records.kind`, if classified (`error`, `log`, …).
    pub kind: Option<String>,
    /// `records.reaction` of an assistant record (`rejected`, `revised`, …).
    pub reaction: Option<String>,
    /// Name of the tool of a machine record (`Bash`, `Edit`, `tool_result`).
    pub tool: Option<String>,
    /// Captured live (`records.verified`).
    pub verified: bool,
    /// A sealed category lies on the record: it never triggers a lesson.
    pub sealed: bool,
    /// Space of the record, if classified.
    pub space_id: Option<String>,
    /// Project of the record (or of its conversation).
    pub project_id: Option<String>,
}

impl Turn {
    /// A tool call of the assistant (not the tool's answer).
    #[must_use]
    pub fn is_action(&self) -> bool {
        self.speaker == Speaker::Machine
            && self
                .tool
                .as_deref()
                .is_some_and(|t| !t.is_empty() && t != "tool_result")
    }

    /// Machine output that reports an error (classification rule R1 of 05 §4.2).
    #[must_use]
    pub fn is_error(&self) -> bool {
        self.speaker == Speaker::Machine
            && !self.is_action()
            && (self.kind.as_deref() == Some("error")
                || ERROR.as_ref().is_some_and(|re| re.is_match(&self.text)))
    }

    /// Tool name and the first two words of what it was asked to do.
    fn action_key(&self) -> Option<(String, String)> {
        if !self.is_action() {
            return None;
        }
        let tool = self.tool.clone()?;
        let body = self
            .text
            .strip_prefix(&format!("{tool}:"))
            .unwrap_or(&self.text);
        let prefix: Vec<&str> = body.split_whitespace().take(2).collect();
        Some((tool, prefix.join(" ")))
    }
}

static ERROR: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(error|exception|traceback|panic|failed|fatal|ENOENT|EACCES|segmentation fault|exit code [1-9])\b",
    )
    .ok()
});
static ALTERNATIVE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i)\b(stattdessen|lieber|besser so|instead|rather)\b").ok());
static GIT_REVERT: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"\bgit\s+(checkout\s+--\s|restore\b|reset\s+--hard\b|revert\b)").ok()
});
static YES_NO: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i)^\s*(nein|nei|nee|no|nope)\b").ok());

/// Weight of `repeat_instruction`.
pub const W_REPEAT: f32 = 0.5;
/// … when it is the third time.
pub const W_REPEAT_THIRD: f32 = 0.6;
/// Weight of `rejected_solution`.
pub const W_REJECTED: f32 = 0.4;
/// Weight of `revised_solution`.
pub const W_REVISED: f32 = 0.25;
/// Weight of `tool_error_then_fix`.
pub const W_TOOL_FIX: f32 = 0.35;
/// Weight of `git_revert`.
pub const W_GIT_REVERT: f32 = 0.45;
/// Weight of `abandon`.
pub const W_ABANDON: f32 = 0.3;
/// Cosine from which two user records say the same (§8.3).
pub const REPEAT_COSINE: f32 = 0.85;
/// Token Jaccard from which two user records say the same.
pub const REPEAT_JACCARD: f32 = 0.6;
/// A repetition is looked for this many records back.
pub const REPEAT_REACH: usize = 12;
/// Damper "answer to a yes/no question".
pub const D_YES_NO: f32 = 0.4;
/// Damper "someone else's words".
pub const D_THIRD_PARTY: f32 = 0.3;
/// Damper "the person corrects themselves".
pub const D_SELF: f32 = 0.3;
/// A user record with at most this many characters can be a bare yes/no answer.
pub const YES_NO_MAX_CHARS: usize = 40;
/// Records looked back for an assistant or machine record (§8.5 "Nicht-Assistant-Kontext").
pub const CONTEXT_REACH: usize = 6;
/// Score from which a moment forms.
pub const MOMENT_MIN: f32 = 0.5;
/// Score from which a moment is `strong`.
pub const STRONG_MIN: f32 = 0.8;
/// Triggers within a span of this many user records are one moment.
pub const GROUP_SPAN: usize = 3;
/// Praise counts when the praised answer is at least this long (or used a tool).
pub const REPEATABLE_MIN_CHARS: usize = 200;
/// `abandon` needs at least this explicit score in the last user record.
pub const ABANDON_MIN_EXPLICIT: f32 = 0.3;
/// Reason of a moment without an AI in its context.
pub const NO_ASSISTANT_CONTEXT: &str = "not_assistant_context";

/// First words that make a message an instruction (the imperative heuristic of §8.3).
const IMPERATIVES: &[&str] = &[
    // English
    "add",
    "always",
    "ask",
    "build",
    "change",
    "check",
    "close",
    "commit",
    "convert",
    "create",
    "delete",
    "deploy",
    "do",
    "don't",
    "dont",
    "explain",
    "find",
    "fix",
    "format",
    "generate",
    "give",
    "implement",
    "install",
    "keep",
    "list",
    "move",
    "never",
    "open",
    "push",
    "put",
    "read",
    "refactor",
    "remove",
    "rename",
    "render",
    "replace",
    "revert",
    "run",
    "set",
    "show",
    "start",
    "stop",
    "summarize",
    "summarise",
    "tell",
    "test",
    "translate",
    "try",
    "undo",
    "update",
    "write",
    // German
    "antworte",
    "ändere",
    "baue",
    "bau",
    "benutze",
    "benutz",
    "entferne",
    "erkläre",
    "erstelle",
    "erstell",
    "fasse",
    "frag",
    "frage",
    "füge",
    "füg",
    "gib",
    "installiere",
    "lass",
    "lösche",
    "lösch",
    "nenne",
    "öffne",
    "prüfe",
    "rendere",
    "sag",
    "schreib",
    "schreibe",
    "setze",
    "setz",
    "starte",
    "teste",
    "übersetze",
    "verwende",
    "zeig",
    "zeige",
];
/// Words that make a message an instruction wherever they stand.
const INSTRUCTION_WORDS: &[&str] = &["bitte", "please", "mach", "make", "use", "nimm"];

/// Is this user message an instruction? It starts with a verb in the imperative, or contains
/// `bitte`, `please`, `mach`, `make`, `use`, `nimm`.
#[must_use]
pub fn is_instruction(text: &str) -> bool {
    let lower = text.to_lowercase();
    let first = lower
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .find(|w| !w.is_empty());
    first.is_some_and(|w| IMPERATIVES.contains(&w))
        || words(&lower)
            .iter()
            .any(|w| INSTRUCTION_WORDS.contains(&w.as_str()))
}

/// One signal, tied to the record that carries it.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// Index of the record in the conversation.
    pub at: usize,
    /// Name of the signal.
    pub signal: &'static str,
    /// Its weight.
    pub weight: f32,
    /// Correction or praise.
    pub polarity: Polarity,
    /// The record it points back to: the earlier instruction of a repetition, the rejected answer,
    /// the failed action.
    pub related: Option<usize>,
    /// For lexicon hits: where the words stand, as a character range of the stored text.
    pub span: Option<(usize, usize)>,
}

/// What the stage needs from outside the conversation.
#[derive(Clone, Copy, Default)]
pub struct Context<'a> {
    /// Cosine of the embeddings of two records (by index), when vectors are at hand.
    pub cosine: Option<&'a dyn Fn(usize, usize) -> Option<f32>>,
    /// Within 30 minutes of the end of this conversation another one started in the same project
    /// with nearly the same first request (cosine ≥ 0.7): the person began again.
    pub restarted: bool,
}

impl std::fmt::Debug for Context<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Context")
            .field("cosine", &self.cosine.is_some())
            .field("restarted", &self.restarted)
            .finish()
    }
}

/// A correction moment (or its positive twin), before it is stored.
#[derive(Debug, Clone, PartialEq)]
pub struct Moment {
    /// The trigger with the highest score.
    pub trigger: usize,
    /// All triggers of the moment, in order.
    pub triggers: Vec<usize>,
    /// The AI's record the person reacted to.
    pub mistake: Option<usize>,
    /// The earlier instruction, when this is a repetition.
    pub original: Option<usize>,
    /// `s_total` of §8.6.
    pub score: f32,
    /// Correction or praise.
    pub polarity: Polarity,
    /// `s_total ≥ 0.8`.
    pub strong: bool,
    /// Every signal of its triggers.
    pub signals: Vec<Found>,
    /// Set when the moment is dropped at once (no AI in its context).
    pub rejected: Option<&'static str>,
}

impl Moment {
    /// Names of its signals, each once, sorted.
    #[must_use]
    pub fn signal_names(&self) -> Vec<&'static str> {
        let mut n: Vec<&'static str> = self.signals.iter().map(|s| s.signal).collect();
        n.sort_unstable();
        n.dedup();
        n
    }

    /// Does it carry this signal?
    #[must_use]
    pub fn has(&self, signal: &str) -> bool {
        self.signals.iter().any(|s| s.signal == signal)
    }
}

/// The score of one user record, with its parts (kept for tests and for the benchmark).
#[derive(Debug, Clone, PartialEq)]
pub struct Scored {
    /// Index of the record.
    pub at: usize,
    /// Noisy-OR of the explicit signals.
    pub explicit: f32,
    /// Noisy-OR of the implicit signals tied to the record.
    pub implicit: f32,
    /// Dampers that applied, with what they take away.
    pub dampers: Vec<(&'static str, f32)>,
    /// `s_total` for a correction.
    pub avoid: f32,
    /// The same for praise.
    pub keep: f32,
}

/// Result of the signal stage for one conversation.
#[derive(Debug, Clone, Default)]
pub struct Analysis {
    /// Every signal found (rows of `lesson_signals`).
    pub signals: Vec<Found>,
    /// The score of every user record that carries a signal.
    pub scored: Vec<Scored>,
    /// The moments.
    pub moments: Vec<Moment>,
}

/// `s_total = clamp01(1 − (1 − s_explicit)·(1 − s_implicit) − Σ dampers)` (§8.6).
#[must_use]
pub fn total(explicit: f32, implicit: f32, dampers: f32) -> f32 {
    (1.0 - (1.0 - explicit) * (1.0 - implicit) - dampers).clamp(0.0, 1.0)
}

fn next_user(turns: &[Turn], after: usize, within: usize) -> Option<usize> {
    (after + 1..turns.len().min(after + 1 + within)).find(|i| turns[*i].speaker == Speaker::User)
}

/// The last assistant record before `at` with no user record in between.
fn answered(turns: &[Turn], at: usize) -> Option<usize> {
    for i in (0..at).rev() {
        match turns[i].speaker {
            Speaker::Assistant => return Some(i),
            Speaker::User => return None,
            _ => {}
        }
    }
    None
}

fn ends_with_question(text: &str) -> bool {
    let norm = Norm::new(text);
    norm.sentences()
        .last()
        .is_some_and(|(a, b)| norm.slice(*a, *b).contains('?'))
}

/// The user records that could be one side of a repetition at all: a record with an instruction
/// among the twelve records before it and an answer in between — and those instructions. Only these
/// need a vector for the cosine check.
#[must_use]
pub fn repeat_candidates(turns: &[Turn]) -> Vec<usize> {
    let mut out = std::collections::BTreeSet::new();
    for j in 0..turns.len() {
        if turns[j].speaker != Speaker::User || turns[j].sealed {
            continue;
        }
        for i in j.saturating_sub(REPEAT_REACH)..j {
            if turns[i].speaker == Speaker::User
                && !turns[i].sealed
                && is_instruction(&turns[i].text)
                && (i + 1..j)
                    .any(|k| turns[k].speaker == Speaker::Assistant || turns[k].is_action())
            {
                out.insert(i);
                out.insert(j);
            }
        }
    }
    out.into_iter().collect()
}

/// `repeat_instruction` (§8.3): for every user record, the earlier instruction it repeats.
fn repeats(turns: &[Turn], ctx: &Context<'_>, out: &mut Vec<Found>) {
    // for each user record: (root of the chain, how often said before)
    let mut chain: BTreeMap<usize, (usize, u32)> = BTreeMap::new();
    for j in 0..turns.len() {
        if turns[j].speaker != Speaker::User {
            continue;
        }
        let from = j.saturating_sub(REPEAT_REACH);
        let found = (from..j).rev().find(|i| {
            let i = *i;
            turns[i].speaker == Speaker::User
                && (i + 1..j)
                    .any(|k| turns[k].speaker == Speaker::Assistant || turns[k].is_action())
                && (jaccard(&turns[i].text, &turns[j].text) >= REPEAT_JACCARD
                    || ctx
                        .cosine
                        .and_then(|f| f(i, j))
                        .is_some_and(|c| c >= REPEAT_COSINE))
                && (is_instruction(&turns[i].text) || chain.contains_key(&i))
        });
        if let Some(i) = found {
            let (root, before) = chain.get(&i).copied().unwrap_or((i, 0));
            chain.insert(j, (root, before + 1));
            out.push(Found {
                at: j,
                signal: "repeat_instruction",
                weight: if before + 1 >= 2 {
                    W_REPEAT_THIRD
                } else {
                    W_REPEAT
                },
                polarity: Polarity::Avoid,
                related: Some(root),
                span: None,
            });
        }
    }
}

/// `rejected_solution` and `revised_solution` (§8.3).
fn reactions(turns: &[Turn], out: &mut Vec<Found>) {
    for (a, t) in turns.iter().enumerate() {
        if t.speaker != Speaker::Assistant {
            continue;
        }
        let Some(u) = next_user(turns, a, 3) else {
            continue;
        };
        match t.reaction.as_deref() {
            Some("rejected")
                if ALTERNATIVE
                    .as_ref()
                    .is_some_and(|re| re.is_match(&turns[u].text)) =>
            {
                out.push(Found {
                    at: u,
                    signal: "rejected_solution",
                    weight: W_REJECTED,
                    polarity: Polarity::Avoid,
                    related: Some(a),
                    span: None,
                });
            }
            Some("revised") => out.push(Found {
                at: u,
                signal: "revised_solution",
                weight: W_REVISED,
                polarity: Polarity::Avoid,
                related: Some(a),
                span: None,
            }),
            _ => {}
        }
    }
}

/// `tool_error_then_fix` (§8.3): a tool call fails, the changed call for the same tool and command
/// works. The signal is tied to the next user record (within four records), else to the error itself.
fn tool_fixes(turns: &[Turn], out: &mut Vec<Found>) {
    for e in 0..turns.len() {
        if !turns[e].is_error() {
            continue;
        }
        let Some(a) = (e.saturating_sub(2)..e)
            .rev()
            .find(|i| turns[*i].is_action())
        else {
            continue;
        };
        let Some(key) = turns[a].action_key() else {
            continue;
        };
        let end = turns.len().min(e + 5);
        let fixed = (e + 1..end).find(|i| {
            turns[*i].action_key().as_ref() == Some(&key) && turns[*i].text != turns[a].text
        });
        let Some(fix) = fixed else { continue };
        let works = (fix + 1..end)
            .find(|i| turns[*i].speaker == Speaker::Machine && !turns[*i].is_action())
            .is_some_and(|r| !turns[r].is_error());
        if !works {
            continue;
        }
        out.push(Found {
            at: next_user(turns, fix, 4).unwrap_or(e),
            signal: "tool_error_then_fix",
            weight: W_TOOL_FIX,
            polarity: Polarity::Avoid,
            related: Some(a),
            span: None,
        });
    }
}

/// `git_revert` (§8.3): the person's prompt makes the assistant take back a change it made at most
/// three records earlier.
fn git_reverts(turns: &[Turn], out: &mut Vec<Found>) {
    for (g, t) in turns.iter().enumerate() {
        if !t.is_action() || !GIT_REVERT.as_ref().is_some_and(|re| re.is_match(&t.text)) {
            continue;
        }
        let Some(u) = (0..g).rev().find(|i| turns[*i].speaker == Speaker::User) else {
            continue;
        };
        let change = (g.saturating_sub(3)..u)
            .rev()
            .find(|i| turns[*i].speaker == Speaker::Assistant || turns[*i].is_action());
        if let Some(change) = change {
            out.push(Found {
                at: u,
                signal: "git_revert",
                weight: W_GIT_REVERT,
                polarity: Polarity::Avoid,
                related: Some(change),
                span: None,
            });
        }
    }
}

/// `abandon` (§8.3): the conversation ends at most two records after an answer the person was
/// unhappy with, and they started again elsewhere.
fn abandon(turns: &[Turn], scans: &BTreeMap<usize, Scan>, ctx: &Context<'_>, out: &mut Vec<Found>) {
    if !ctx.restarted {
        return;
    }
    let n = turns.len();
    let Some(a) = (n.saturating_sub(3)..n)
        .rev()
        .find(|i| turns[*i].speaker == Speaker::Assistant)
    else {
        return;
    };
    let Some(u) = next_user(turns, a, 2) else {
        return;
    };
    if scans
        .get(&u)
        .is_some_and(|s| s.explicit() >= ABANDON_MIN_EXPLICIT)
    {
        out.push(Found {
            at: u,
            signal: "abandon",
            weight: W_ABANDON,
            polarity: Polarity::Avoid,
            related: Some(a),
            span: None,
        });
    }
}

/// Is there an assistant or machine record among the six before `at`?
fn has_ai_context(turns: &[Turn], at: usize) -> bool {
    (at.saturating_sub(CONTEXT_REACH)..at)
        .any(|i| matches!(turns[i].speaker, Speaker::Assistant | Speaker::Machine))
}

/// Does the praised answer hold something repeatable: at least 200 characters, or a tool action?
fn repeatable(turns: &[Turn], at: usize) -> bool {
    let prev_user = (0..at).rev().find(|i| turns[*i].speaker == Speaker::User);
    let from = prev_user.map_or(0, |p| p + 1);
    (from..at).any(|i| {
        turns[i].is_action()
            || (turns[i].speaker == Speaker::Assistant
                && turns[i].text.chars().count() >= REPEATABLE_MIN_CHARS)
    })
}

/// The AI's record a trigger reacts to: the last assistant record before it, else the last tool call.
fn mistake_of(turns: &[Turn], trigger: usize) -> Option<usize> {
    let from = trigger.saturating_sub(CONTEXT_REACH + 6);
    (from..trigger)
        .rev()
        .find(|i| turns[*i].speaker == Speaker::Assistant)
        .or_else(|| (from..trigger).rev().find(|i| turns[*i].is_action()))
}

/// Run the signal stage over one conversation.
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "the steps of §8.2 to §8.6 in their order"
)]
pub fn analyse(turns: &[Turn], ctx: &Context<'_>) -> Analysis {
    // §8.2 / §8.4: the lexicon over every user record
    let scans: BTreeMap<usize, Scan> = turns
        .iter()
        .enumerate()
        .filter(|(_, t)| t.speaker == Speaker::User && !t.sealed)
        .map(|(i, t)| (i, lexicon::scan(&t.text)))
        .collect();
    let mut signals: Vec<Found> = Vec::new();
    for (i, scan) in &scans {
        for h in &scan.hits {
            signals.push(Found {
                at: *i,
                signal: h.signal,
                weight: h.weight,
                polarity: h.polarity,
                related: None,
                span: Some(scan.norm.origin_range(h.start, h.end)),
            });
        }
    }
    // §8.3: the course of the conversation
    repeats(turns, ctx, &mut signals);
    reactions(turns, &mut signals);
    tool_fixes(turns, &mut signals);
    git_reverts(turns, &mut signals);
    abandon(turns, &scans, ctx, &mut signals);
    signals.retain(|s| !turns[s.at].sealed);
    signals.sort_by(|a, b| a.at.cmp(&b.at).then(a.signal.cmp(b.signal)));
    signals.dedup_by(|a, b| a.at == b.at && a.signal == b.signal);

    // §8.5 and §8.6: one score per user record
    let user_order: Vec<usize> = turns
        .iter()
        .enumerate()
        .filter(|(_, t)| t.speaker == Speaker::User)
        .map(|(i, _)| i)
        .collect();
    let ordinal = |i: usize| user_order.iter().position(|u| *u == i).unwrap_or(0);
    let mut scored = Vec::new();
    // (polarity, record, score)
    let mut triggers: Vec<(Polarity, usize, f32)> = Vec::new();
    for (i, scan) in &scans {
        let i = *i;
        let implicit = noisy_or(
            signals
                .iter()
                .filter(|s| s.at == i && s.span.is_none() && s.polarity == Polarity::Avoid)
                .map(|s| s.weight),
        );
        let explicit = scan.explicit();
        let praise = scan.praise();
        if explicit <= 0.0 && implicit <= 0.0 && praise <= 0.0 {
            continue;
        }
        let mut dampers: Vec<(&'static str, f32)> = Vec::new();
        let short = turns[i].text.trim().chars().count() <= YES_NO_MAX_CHARS;
        let says_no = YES_NO
            .as_ref()
            .is_some_and(|re| re.is_match(&turns[i].text));
        if short
            && says_no
            && answered(turns, i).is_some_and(|a| ends_with_question(&turns[a].text))
        {
            dampers.push(("yes_no_answer", D_YES_NO));
        }
        if scan.third_party(Polarity::Avoid) {
            dampers.push(("third_party", D_THIRD_PARTY));
        }
        if scan.self_correction() {
            dampers.push(("self_correction", D_SELF));
        }
        let avoid = total(explicit, implicit, dampers.iter().map(|d| d.1).sum());
        let keep = total(
            praise,
            0.0,
            if scan.third_party(Polarity::KeepDoing) {
                D_THIRD_PARTY
            } else {
                0.0
            },
        );
        if avoid >= MOMENT_MIN {
            triggers.push((Polarity::Avoid, i, avoid));
        } else if keep >= MOMENT_MIN && repeatable(turns, i) {
            triggers.push((Polarity::KeepDoing, i, keep));
        }
        scored.push(Scored {
            at: i,
            explicit,
            implicit,
            dampers,
            avoid,
            keep,
        });
    }

    // moments: triggers of one polarity within a span of three user records are one moment
    let mut moments: Vec<Moment> = Vec::new();
    for polarity in [Polarity::Avoid, Polarity::KeepDoing] {
        let mut group: Vec<(usize, f32)> = Vec::new();
        let flush = |group: &mut Vec<(usize, f32)>, moments: &mut Vec<Moment>| {
            let Some(first) = group.first().copied() else {
                return;
            };
            let best = group
                .iter()
                .copied()
                .fold(first, |b, t| if t.1 > b.1 { t } else { b });
            let ids: Vec<usize> = group.iter().map(|g| g.0).collect();
            let of_group: Vec<Found> = signals
                .iter()
                .filter(|s| ids.contains(&s.at) && s.polarity == polarity)
                .cloned()
                .collect();
            let original = of_group
                .iter()
                .find(|s| s.signal == "repeat_instruction")
                .and_then(|s| s.related);
            moments.push(Moment {
                trigger: best.0,
                triggers: ids,
                mistake: mistake_of(turns, first.0),
                original,
                score: best.1,
                polarity,
                strong: best.1 >= STRONG_MIN,
                signals: of_group,
                rejected: None,
            });
            group.clear();
        };
        for (_, i, score) in triggers.iter().filter(|t| t.0 == polarity) {
            if !has_ai_context(turns, *i) {
                // §8.5: no AI in the six records before — not a reaction to an assistant
                moments.push(Moment {
                    trigger: *i,
                    triggers: vec![*i],
                    mistake: None,
                    original: None,
                    score: *score,
                    polarity,
                    strong: false,
                    signals: signals
                        .iter()
                        .filter(|s| s.at == *i && s.polarity == polarity)
                        .cloned()
                        .collect(),
                    rejected: Some(NO_ASSISTANT_CONTEXT),
                });
                continue;
            }
            if group
                .first()
                .is_some_and(|f| ordinal(*i) - ordinal(f.0) >= GROUP_SPAN)
            {
                flush(&mut group, &mut moments);
            }
            group.push((*i, *score));
        }
        flush(&mut group, &mut moments);
    }
    moments.sort_by_key(|m| m.trigger);
    Analysis {
        signals,
        scored,
        moments,
    }
}

/// The records a model sees for one moment (§8.6): four records before the mistake, the mistake with
/// its tool output, the trigger records, three records after — and, for a repetition, the first
/// instruction with the record that followed it. Indexes, in order.
#[must_use]
pub fn window(turns: &[Turn], m: &Moment) -> Vec<usize> {
    let first = m.triggers.first().copied().unwrap_or(m.trigger);
    let last = m.triggers.last().copied().unwrap_or(m.trigger);
    let start = m.mistake.unwrap_or(first).min(first).saturating_sub(4);
    let end = (last + 3).min(turns.len().saturating_sub(1));
    let mut idx: Vec<usize> = (start..=end).collect();
    if let Some(o) = m.original {
        idx.push(o);
        if o + 1 < turns.len() {
            idx.push(o + 1);
        }
    }
    idx.sort_unstable();
    idx.dedup();
    idx
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(speaker: Speaker, text: &str) -> Turn {
        Turn {
            id: String::new(),
            speaker,
            text: text.to_string(),
            at: 0,
            kind: None,
            reaction: None,
            tool: None,
            verified: true,
            sealed: false,
            space_id: None,
            project_id: None,
        }
    }
    fn u(text: &str) -> Turn {
        turn(Speaker::User, text)
    }
    fn a(text: &str) -> Turn {
        turn(Speaker::Assistant, text)
    }
    fn tool(name: &str, text: &str) -> Turn {
        Turn {
            tool: Some(name.to_string()),
            ..turn(Speaker::Machine, &format!("{name}: {text}"))
        }
    }
    fn out(text: &str) -> Turn {
        Turn {
            tool: Some("tool_result".to_string()),
            ..turn(Speaker::Machine, text)
        }
    }
    fn number(mut turns: Vec<Turn>) -> Vec<Turn> {
        for (i, t) in turns.iter_mut().enumerate() {
            t.id = format!("rec_{i}");
            t.at = i64::try_from(i).unwrap() * 60_000;
        }
        turns
    }
    fn run(turns: Vec<Turn>) -> (Vec<Turn>, Analysis) {
        let turns = number(turns);
        let an = analyse(&turns, &Context::default());
        (turns, an)
    }
    const LONG_ANSWER: &str = "Hier ist der Entwurf der Kundenseite: oben das Foto aus dem Atelier, \
        darunter drei Linienzeichnungen für die Leistungen, eine einzige Schrift in zwei Schnitten, \
        keine generierten Illustrationen. Die Kontaktzeile steht ganz unten, schlicht gesetzt.";

    #[test]
    fn example_a_is_a_strong_moment_with_score_0_846() {
        // 05 §8.11 example A, test case 25
        let (turns, an) = run(vec![
            u("render mal die szene in 4k"),
            a("Starte jetzt: blender -b drift.blend -a (4096 samples, ca. 3 h 40 min)."),
            out("Fra:1 Mem:9812M | Time:00:04:12 | Remaining:03:38:02"),
            u("STOPP. frag bitte IMMER bevor du einen langen render startest, das blockiert mir den mac. ich hab das schon mal gesagt"),
            a("Verstanden, abgebrochen. Ab jetzt frage ich vor jedem Render, der länger als ein paar Minuten dauert."),
            u("ja"),
        ]);
        assert_eq!(an.moments.len(), 1);
        let m = &an.moments[0];
        assert!((m.score - 0.846).abs() < 0.001, "{}", m.score);
        assert!(m.strong);
        assert_eq!(
            (m.trigger, m.mistake, m.polarity),
            (3, Some(1), Polarity::Avoid)
        );
        assert_eq!(m.signal_names(), ["caps_shout", "neg_short", "reminder"]);
        // four before the mistake, the mistake with its output, the trigger, three after
        assert_eq!(window(&turns, m), [0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn example_b_a_repeated_instruction_is_a_moment_of_0_5() {
        let (turns, an) = run(vec![
            u("use pnpm for this repo"),
            a("Running npm install …"),
            out("added 812 packages in 41s"),
            u("use pnpm for this repo please"),
        ]);
        assert_eq!(an.moments.len(), 1);
        let m = &an.moments[0];
        assert!((m.score - 0.5).abs() < 1e-6);
        assert!(!m.strong);
        assert_eq!(m.signal_names(), ["repeat_instruction"]);
        assert_eq!((m.trigger, m.mistake, m.original), (3, Some(1), Some(0)));
        assert_eq!(window(&turns, m), [0, 1, 2, 3]);
    }

    #[test]
    fn the_third_repetition_weighs_0_6_and_needs_an_instruction_first() {
        let (_, an) = run(vec![
            u("please answer in short bullet points"),
            a("Here is a long paragraph about the topic."),
            u("please answer in short bullet points"),
            a("Here is another long paragraph."),
            u("answer in short bullet points please"),
        ]);
        let reps: Vec<(usize, f32)> = an
            .signals
            .iter()
            .filter(|s| s.signal == "repeat_instruction")
            .map(|s| (s.at, s.weight))
            .collect();
        assert_eq!(reps, [(2, 0.5), (4, 0.6)]);
        assert!(an.signals.iter().all(|s| s.related.is_none_or(|r| r == 0)));
        // the two repetitions lie within three user records: one moment, the highest score
        assert_eq!(an.moments.len(), 1);
        assert_eq!(an.moments[0].triggers, [2, 4]);
        assert!((an.moments[0].score - 0.6).abs() < 1e-6);
        // a repeated remark that is no instruction is nothing
        let (_, an) = run(vec![
            u("the weather is strange today"),
            a("Indeed."),
            u("the weather is strange today"),
        ]);
        assert!(an.signals.is_empty(), "nothing is expected here");
        // no answer in between: the person just sent it twice
        let (_, an) = run(vec![
            u("use pnpm for this repo"),
            u("use pnpm for this repo"),
        ]);
        assert!(an.signals.is_empty(), "nothing is expected here");
        // too far back
        let mut far = vec![u("use pnpm for this repo"), a("ok")];
        for _ in 0..6 {
            far.push(u("und was ist mit dem changelog eintrag?"));
            far.push(a("Der steht in der Datei."));
        }
        far.push(u("use pnpm for this repo"));
        let (_, an) = run(far);
        assert!(!an.signals.iter().any(|s| s.signal == "repeat_instruction"));
    }

    #[test]
    fn a_repetition_is_also_found_by_embedding_cosine() {
        let turns = number(vec![
            u("nimm bitte immer die kurze variante"),
            a("Hier die lange Variante."),
            u("kurz halten, wie besprochen"),
        ]);
        let none = analyse(&turns, &Context::default());
        assert!(none
            .signals
            .iter()
            .all(|s| s.signal != "repeat_instruction"));
        let close = |i: usize, j: usize| Some(if (i, j) == (0, 2) { 0.9 } else { 0.1 });
        let an = analyse(
            &turns,
            &Context {
                cosine: Some(&close),
                restarted: false,
            },
        );
        assert!(an
            .signals
            .iter()
            .any(|s| s.signal == "repeat_instruction" && s.at == 2));
        let far = |_: usize, _: usize| Some(0.84);
        let an = analyse(
            &turns,
            &Context {
                cosine: Some(&far),
                restarted: false,
            },
        );
        assert!(an.signals.iter().all(|s| s.signal != "repeat_instruction"));
    }

    #[test]
    fn example_c_a_no_to_a_question_is_a_decision_not_a_correction() {
        let (_, an) = run(vec![a("Soll ich die alte Version löschen?"), u("nein")]);
        assert!(an.moments.is_empty(), "nothing is expected here");
        let s = &an.scored[0];
        assert_eq!(s.dampers, [("yes_no_answer", 0.4)]);
        assert!((s.avoid - 0.05).abs() < 1e-6, "{}", s.avoid);
        // a long answer that starts with no is not a bare yes/no
        let (_, an) = run(vec![
            a("Soll ich die alte Version löschen?"),
            u("nein, das ist falsch, du hast schon wieder die falsche datei genommen"),
        ]);
        assert!(an.scored[0].dampers.is_empty(), "nothing is expected here");
        assert_eq!(an.moments.len(), 1);
        // no question before: no damper
        let (_, an) = run(vec![a("Ich lösche die alte Version."), u("nein")]);
        assert!(an.scored[0].dampers.is_empty(), "nothing is expected here");
        assert!((an.scored[0].avoid - 0.45).abs() < 1e-6);
    }

    #[test]
    fn dampers_take_their_amounts() {
        // someone else's words: 0.55 - 0.3
        let (_, an) = run(vec![
            a("Das Logo ist jetzt grün."),
            u("mein chef sagt das ist falsch, kannst du es blau machen"),
        ]);
        assert_eq!(an.scored[0].dampers, [("third_party", 0.3)]);
        assert!((an.scored[0].avoid - 0.25).abs() < 1e-6);
        assert!(an.moments.is_empty(), "nothing is expected here");
        // the person corrects themselves: 0.55 - 0.3
        let (_, an) = run(vec![
            a("Booked Tuesday."),
            u("that's wrong, sorry, I meant thursday"),
        ]);
        assert_eq!(an.scored[0].dampers, [("self_correction", 0.3)]);
        assert!(an.moments.is_empty(), "nothing is expected here");
        // the score never leaves 0..1
        assert!(total(0.2, 0.0, 0.7).abs() < f32::EPSILON);
        assert!((total(1.0, 1.0, 0.0) - 1.0).abs() < f32::EPSILON);
        assert!((total(0.45, 0.5, 0.0) - 0.725).abs() < 1e-6);
    }

    #[test]
    fn without_an_ai_in_the_six_records_before_the_moment_is_dropped() {
        // an imported note: nobody was corrected
        let (_, an) = run(vec![u("wtf, das ist falsch und zwar schon wieder")]);
        assert_eq!(an.moments.len(), 1);
        assert_eq!(an.moments[0].rejected, Some(NO_ASSISTANT_CONTEXT));
        // seven user records after the last answer
        let mut t = vec![a("Fertig.")];
        for _ in 0..6 {
            t.push(u("notiz für mich"));
        }
        t.push(u("das ist falsch, nie wieder so"));
        let (_, an) = run(t);
        assert_eq!(an.moments[0].rejected, Some(NO_ASSISTANT_CONTEXT));
    }

    #[test]
    fn example_d_praise_for_something_repeatable_is_a_keep_moment() {
        let (_, an) = run(vec![
            a(LONG_ANSWER),
            u("genau so. so will ich das ab jetzt bei allen kundenseiten"),
        ]);
        assert_eq!(an.moments.len(), 1);
        let m = &an.moments[0];
        assert_eq!(m.polarity, Polarity::KeepDoing);
        assert!((m.score - 0.88).abs() < 0.001);
        assert!(m.strong);
        assert_eq!(m.mistake, Some(0));
        // thanks for a short factual answer creates nothing
        let (_, an) = run(vec![a("Es ist Dienstag."), u("perfekt")]);
        assert!(an.moments.is_empty(), "nothing is expected here");
        // weak praise alone never triggers, however long the answer
        let (_, an) = run(vec![a(LONG_ANSWER), u("danke, passt")]);
        assert!(an.moments.is_empty(), "nothing is expected here");
        assert!(an.scored[0].keep < 0.5);
        // a tool action makes a short answer repeatable
        let (_, an) = run(vec![
            u("räum die imports auf"),
            tool("Edit", "src/main.rs"),
            out("ok"),
            a("Erledigt."),
            u("perfekt, mach das immer so"),
        ]);
        assert_eq!(an.moments.len(), 1);
        assert_eq!(an.moments[0].polarity, Polarity::KeepDoing);
    }

    #[test]
    fn a_rejected_answer_with_an_alternative_and_a_revised_answer() {
        let mut t = vec![
            u("schreib den text für die startseite"),
            a("Willkommen bei der innovativsten Lösung am Markt!"),
            u("nimm lieber einen ruhigen satz ohne superlative"),
        ];
        t[1].reaction = Some("rejected".into());
        let (_, an) = run(t.clone());
        let s: Vec<_> = an
            .signals
            .iter()
            .map(|s| (s.signal, s.at, s.related))
            .collect();
        assert_eq!(s, [("rejected_solution", 2, Some(1))]);
        assert!((an.scored[0].implicit - 0.4).abs() < 1e-6);
        assert!(an.moments.is_empty(), "0.4 alone is below the threshold");
        // together with an explicit signal it is a moment: 1 - 0.55 * 0.6 = 0.67
        t[2].text = "nein, nimm lieber einen ruhigen satz ohne superlative".into();
        let (_, an) = run(t.clone());
        assert_eq!(an.moments.len(), 1);
        assert!((an.moments[0].score - 0.67).abs() < 1e-6);
        // rejected without an alternative in the next message: no signal
        t[2].text = "hm".into();
        let (_, an) = run(t.clone());
        assert!(an.signals.is_empty(), "nothing is expected here");
        t[1].reaction = Some("revised".into());
        let (_, an) = run(t);
        assert_eq!(an.signals[0].signal, "revised_solution");
        assert!((an.signals[0].weight - 0.25).abs() < 1e-6);
    }

    #[test]
    fn a_failed_tool_call_followed_by_the_changed_call_that_works() {
        let (_, an) = run(vec![
            u("install the dependencies"),
            tool("Bash", "npm install --frozen"),
            out("npm ERR! code ENOENT: no package-lock.json"),
            tool("Bash", "npm install"),
            out("added 812 packages in 41s"),
            u("gut. weiter mit den tests"),
        ]);
        let s: Vec<_> = an
            .signals
            .iter()
            .filter(|s| s.signal == "tool_error_then_fix")
            .map(|s| (s.at, s.weight, s.related))
            .collect();
        assert_eq!(s, [(5, 0.35, Some(1))]);
        assert!(an.moments.is_empty(), "0.35 alone forms no moment");
        // the retry fails too: nothing was fixed
        let (_, an) = run(vec![
            tool("Bash", "npm install --frozen"),
            out("npm ERR! code ENOENT"),
            tool("Bash", "npm install"),
            out("fatal: registry unreachable"),
        ]);
        assert!(an.signals.is_empty(), "nothing is expected here");
        // another tool or another command is not the fix of this one
        let (_, an) = run(vec![
            tool("Bash", "npm install --frozen"),
            out("npm ERR! code ENOENT"),
            tool("Bash", "cargo build"),
            out("Finished dev profile"),
        ]);
        assert!(an.signals.is_empty(), "nothing is expected here");
        // without a user record after it, the signal stays with the error
        let (_, an) = run(vec![
            tool("Bash", "npm install --frozen"),
            out("Traceback (most recent call last): ValueError"),
            tool("Bash", "npm install"),
            out("added 3 packages"),
        ]);
        assert_eq!(an.signals[0].at, 1);
    }

    #[test]
    fn a_git_revert_the_person_asked_for() {
        let (_, an) = run(vec![
            u("räum die config auf"),
            tool("Edit", "config/app.toml"),
            a("Ich habe die Datei neu sortiert."),
            u("das wollte ich anders, mach das rückgängig"),
            tool("Bash", "git checkout -- config/app.toml"),
            out(""),
        ]);
        let g: Vec<_> = an
            .signals
            .iter()
            .filter(|s| s.signal == "git_revert")
            .map(|s| (s.at, s.related))
            .collect();
        assert_eq!(g, [(3, Some(2))]);
        // with the explicit "rückgängig" (0.55): 1 - 0.45 * 0.55 = 0.7525
        assert_eq!(an.moments.len(), 1);
        assert!((an.moments[0].score - 0.7525).abs() < 1e-6);
        for cmd in [
            "git restore src/a.rs",
            "git reset --hard HEAD~1",
            "git revert abc123",
        ] {
            let (_, an) = run(vec![a("Geändert."), u("zurück damit"), tool("Bash", cmd)]);
            assert!(an.signals.iter().any(|s| s.signal == "git_revert"), "{cmd}");
        }
        // a checkout of a branch is no revert; a revert long after the change is not tied to it
        let (_, an) = run(vec![
            a("Geändert."),
            u("wechsle den branch"),
            tool("Bash", "git checkout main"),
        ]);
        assert!(an.signals.iter().all(|s| s.signal != "git_revert"));
    }

    #[test]
    fn abandon_needs_an_unhappy_last_word_and_a_new_start() {
        let turns = number(vec![
            u("bau mir die tabelle"),
            a("Hier ist eine Liste statt einer Tabelle."),
            u("nein"),
        ]);
        let stay = analyse(&turns, &Context::default());
        assert!(stay.signals.iter().all(|s| s.signal != "abandon"));
        let an = analyse(
            &turns,
            &Context {
                cosine: None,
                restarted: true,
            },
        );
        assert!(an
            .signals
            .iter()
            .any(|s| s.signal == "abandon" && s.at == 2));
        // 1 - 0.55 * 0.7 = 0.615
        assert_eq!(an.moments.len(), 1);
        assert!((an.moments[0].score - 0.615).abs() < 1e-6);
        // the conversation went on for a while after the answer: not abandoned
        let mut long = turns.clone();
        long.extend([a("Entschuldige."), u("ok"), a("Gut."), u("weiter")]);
        let an = analyse(
            &number(long),
            &Context {
                cosine: None,
                restarted: true,
            },
        );
        assert!(an.signals.iter().all(|s| s.signal != "abandon"));
    }

    #[test]
    fn triggers_close_together_are_one_moment_far_apart_two() {
        let (_, an) = run(vec![
            a("Ich habe force-push benutzt."),
            u("das ist falsch, nie wieder force push"),
            a("Verstanden."),
            u("wtf, schon wieder!! lass das"),
            a("Entschuldige."),
            u("ok"),
            a("Weiter."),
            u("und jetzt die tests"),
            a("Tests laufen."),
            u("das ist falsch, du hast die falschen tests gestartet, wie gesagt"),
        ]);
        assert_eq!(an.moments.len(), 2);
        assert_eq!(an.moments[0].triggers, [1, 3]);
        // the mistake is what came before the first reaction
        assert_eq!(an.moments[0].mistake, Some(0));
        assert_eq!(an.moments[1].triggers, [9]);
        assert_eq!(an.moments[1].mistake, Some(8));
        let best = an.moments[0].score;
        assert!(an
            .scored
            .iter()
            .filter(|s| s.at <= 3)
            .all(|s| s.avoid <= best));
    }

    #[test]
    fn sealed_records_never_trigger() {
        let mut t = vec![
            a("Ich habe den Befund weitergeleitet."),
            u("nie wieder, das ist falsch"),
        ];
        t[1].sealed = true;
        let (_, an) = run(t);
        assert!(
            an.signals.is_empty() && an.moments.is_empty(),
            "nothing is expected here"
        );
    }

    #[test]
    fn the_window_of_a_repetition_includes_the_first_instruction() {
        let mut t = vec![u("please write all commit messages in English"), a("Ok.")];
        for i in 0..4 {
            t.push(u(&format!("und noch punkt {i} der liste bearbeiten")));
            t.push(a("Erledigt."));
        }
        t.push(a("Commit: «Fehler behoben»"));
        t.push(u("please write all commit messages in English!"));
        t.push(a("Sorry."));
        let (turns, an) = run(t);
        let m = an
            .moments
            .iter()
            .find(|m| m.has("repeat_instruction"))
            .unwrap();
        assert_eq!(m.original, Some(0));
        let w = window(&turns, m);
        assert!(w.starts_with(&[0, 1]), "{w:?}");
        assert!(w.contains(&m.trigger) && w.contains(&(m.trigger + 1)));
        assert!(!w.contains(&3), "{w:?}");
    }

    #[test]
    fn only_records_that_could_repeat_an_instruction_need_a_vector() {
        let turns = number(vec![
            u("wie spät ist es in tokio?"),
            a("Es ist 18 Uhr."),
            u("please keep answers short"),
            a("Ok."),
            u("und in lima?"),
            a("Es ist 4 Uhr morgens, und hier ist noch eine lange Erklärung dazu."),
            u("kürzer"),
        ]);
        // the instruction, and what was said after an answer to it
        assert_eq!(repeat_candidates(&turns), [2, 4, 6]);
        assert_eq!(repeat_candidates(&turns[..2]), Vec::<usize>::new());
    }

    #[test]
    fn instruction_heuristic() {
        for t in [
            "use pnpm for this repo",
            "Frag bitte immer zuerst",
            "kannst du bitte die tests starten",
            "Run the tests",
            "mach das kürzer",
            "nimm die andere datei",
            "don't touch the lockfile",
        ] {
            assert!(is_instruction(t), "{t}");
        }
        for t in [
            "the weather is strange today",
            "wieso ist das so langsam",
            "hm",
        ] {
            assert!(!is_instruction(t), "{t}");
        }
    }

    #[test]
    fn question_at_the_end_of_an_answer() {
        assert!(ends_with_question("Soll ich die alte Version löschen?"));
        assert!(ends_with_question(
            "Der Render dauert 3 h. Soll ich ihn starten?"
        ));
        assert!(!ends_with_question("Was nun? Ich lösche die alte Version."));
        assert!(!ends_with_question("Fertig."));
    }
}
