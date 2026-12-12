//! The packer (05 §18.8) and the output format (§18.9).
//!
//! `B = floor(budget · 0.92)` (8 % safety for other tokenizers). Sections in a fixed order with a
//! minimum and maximum share of `B`: LESSONS 15–40 %, PREFERENCES 5–15 %, DECISIONS 5–20 %,
//! DEAD ENDS 0–15 %, CONTEXT the rest. Minimum shares are reserved for sections that have
//! candidates; critical lessons are never left out (if they do not fit, CONTEXT gets nothing and
//! the budget is exceeded, `degraded: ["budget_exceeded_for_critical"]`). CONTEXT is filled
//! greedily with the full form of each unit, else its short form, and stops after three units in a
//! row that fit in neither. Excerpts end at sentence or line borders, never inside a word.

use super::channels::Kind;
use super::fuse::Scored;
use super::index::{Mandatory, Pick};
use super::mask::Mask;
use super::query::Understood;
use super::{
    ContextOut, DeadEndOut, DecisionOut, Destination, LessonOut, PreferenceOut, RecallItem,
    RecallMode, RecallRequest,
};
use crate::error::Result;
use crate::ingest::chunk::Tokens;
use std::collections::{HashMap, HashSet};

/// Safety share of §18.8.
pub const SAFETY: f64 = 0.92;
/// Tokens of a record excerpt, full form.
pub const FULL_TOKENS: usize = 120;
/// Tokens of a record excerpt, short form.
pub const SHORT_TOKENS: usize = 40;
/// Placeholder for a passage the second check stopped (07 §2.4).
pub const WITHHELD: &str = "\u{2039}withheld:sealed\u{203a}";

/// Section headers of §18.9.
pub const H_LESSONS: &str = "LESSONS (must follow):";
/// PREFERENCES.
pub const H_PREFS: &str = "PREFERENCES:";
/// DECISIONS.
pub const H_DECISIONS: &str = "DECISIONS (do not reopen unless asked):";
/// DEAD ENDS.
pub const H_DEAD: &str = "DEAD ENDS (already tried, do not suggest again):";
/// CONTEXT.
pub const H_CONTEXT: &str = "CONTEXT:";

/// Everything the packer reads.
pub struct Input<'a> {
    /// The request.
    pub req: &'a RecallRequest,
    /// The understood query.
    pub q: &'a Understood,
    /// The mask.
    pub mask: &'a Mask,
    /// The mandatory share.
    pub mandatory: &'a Mandatory,
    /// Context candidates, final order.
    pub ranked: &'a [Scored],
    /// The owner's zone.
    pub tz: &'a jiff::tz::TimeZone,
    /// Now, ms.
    pub now_ms: i64,
    /// The new recall id.
    pub recall_id: &'a str,
    /// Token counter.
    pub tokens: &'a dyn Tokens,
    /// Carry over (spec 25 §3): FROM, LAST WORDS and OPEN, written before the usual sections.
    pub carry: Option<&'a super::carry::Head>,
}

/// What the packer made.
#[derive(Debug, Clone, Default)]
pub struct Packed {
    /// The text block.
    pub text: String,
    /// Its tokens.
    pub tokens: u32,
    /// Lessons packed.
    pub lessons: Vec<LessonOut>,
    /// Preferences packed.
    pub preferences: Vec<PreferenceOut>,
    /// Decisions packed.
    pub decisions: Vec<DecisionOut>,
    /// Dead ends packed.
    pub dead_ends: Vec<DeadEndOut>,
    /// Context packed.
    pub context: Vec<ContextOut>,
    /// Every packed object.
    pub items: Vec<RecallItem>,
    /// Passages withheld by the second check.
    pub withheld: u32,
}

/// `YYYY-MM-DD` of `ms` in `tz`.
#[must_use]
pub fn day(ms: i64, tz: &jiff::tz::TimeZone) -> String {
    jiff::Timestamp::from_millisecond(ms).map_or_else(
        |_| "1970-01-01".into(),
        |t| {
            t.to_zoned_datetime(tz.clone())
                .strftime("%Y-%m-%d")
                .to_string()
        },
    )
}

/// ISO 8601 with the local offset, seconds.
#[must_use]
pub fn local_iso(ms: i64, tz: &jiff::tz::TimeZone) -> String {
    jiff::Timestamp::from_millisecond(ms).map_or_else(
        |_| String::new(),
        |t| {
            t.to_zoned_datetime(tz.clone())
                .strftime("%Y-%m-%dT%H:%M:%S%:z")
                .to_string()
        },
    )
}

/// Does `statement` already hold `reason` (letters and digits compared, case ignored)?
fn says_already(statement: &str, reason: &str) -> bool {
    let norm = |t: &str| -> String {
        t.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    let r = norm(reason);
    !r.is_empty() && norm(statement).contains(&r)
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Short handles: the last six characters of the id, eight where six collide inside the answer.
#[derive(Debug, Default)]
struct Shorts {
    used: HashMap<String, String>,
    taken: HashSet<String>,
}

impl Shorts {
    fn short(&mut self, id: &str) -> String {
        if let Some(s) = self.used.get(id) {
            return s.clone();
        }
        let tail = |n: usize| -> String {
            let chars: Vec<char> = id.chars().collect();
            chars[chars.len().saturating_sub(n)..].iter().collect()
        };
        let mut s = tail(6);
        if self.taken.contains(&s) {
            s = tail(8);
        }
        let mut n = 9;
        while self.taken.contains(&s) && n <= id.len() {
            s = tail(n);
            n += 1;
        }
        self.taken.insert(s.clone());
        self.used.insert(id.to_string(), s.clone());
        s
    }
}

/// Split into sentences and lines: `(start, end)` byte spans, each ending after its mark.
fn segments(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    for (k, &(i, c)) in chars.iter().enumerate() {
        let next = chars.get(k + 1).map(|x| x.1);
        let end = i + c.len_utf8();
        let border = c == '\n'
            || (matches!(c, '.' | '!' | '?' | ';') && next.is_none_or(char::is_whitespace));
        if border {
            if text[start..end].trim().is_empty() {
                start = end;
                continue;
            }
            out.push((start, end));
            start = end;
        }
    }
    if start < text.len() && !text[start..].trim().is_empty() {
        out.push((start, text.len()));
    }
    out
}

/// An excerpt of at most `max` tokens around the best place for the query (§18.8 steps 4–5).
#[must_use]
pub fn excerpt(text: &str, qbag: &HashSet<String>, max: usize, tok: &dyn Tokens) -> String {
    let text: String = text.chars().take(50_000).collect();
    let segs = segments(&text);
    if segs.is_empty() {
        return String::new();
    }
    let score = |s: &(usize, usize)| {
        super::query::content_tokens(&text[s.0..s.1])
            .iter()
            .filter(|w| qbag.contains(&super::index::stem(w)))
            .count()
    };
    let scores: Vec<usize> = segs.iter().map(score).collect();
    let best = scores
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(&a.0)))
        .map_or(0, |x| x.0);
    let join = |lo: usize, hi: usize| -> String {
        one_line(
            &segs[lo..=hi]
                .iter()
                .map(|s| &text[s.0..s.1])
                .collect::<Vec<_>>()
                .join(" "),
        )
    };
    let first = join(best, best);
    let (mut lo, mut hi) = (best, best);
    let mut body = if tok.count(&first) > max {
        // one long sentence or line: words around the first hit
        let words: Vec<&str> = first.split_whitespace().collect();
        let at = words
            .iter()
            .position(|w| {
                super::query::content_tokens(w)
                    .iter()
                    .any(|t| qbag.contains(&super::index::stem(t)))
            })
            .unwrap_or(0);
        let start = at.saturating_sub(12);
        let mut out = String::new();
        let mut end = start;
        for w in &words[start..] {
            let next = if out.is_empty() {
                (*w).to_string()
            } else {
                format!("{out} {w}")
            };
            if tok.count(&next) + 1 > max {
                break;
            }
            out = next;
            end += 1;
        }
        if out.is_empty() {
            return String::new();
        }
        let lead = if start > 0 || best > 0 {
            "\u{2026}"
        } else {
            ""
        };
        let tail = if end < words.len() || best + 1 < segs.len() {
            " \u{2026}"
        } else {
            ""
        };
        return format!("{lead}{out}{tail}");
    } else {
        first
    };
    loop {
        let mut grew = false;
        if hi + 1 < segs.len() {
            let t = join(lo, hi + 1);
            if tok.count(&t) + 2 <= max {
                hi += 1;
                body = t;
                grew = true;
            }
        }
        if lo > 0 {
            let t = join(lo - 1, hi);
            if tok.count(&t) + 2 <= max {
                lo -= 1;
                body = t;
                grew = true;
            }
        }
        if !grew {
            break;
        }
    }
    let lead = if lo > 0 { "\u{2026}" } else { "" };
    let tail = if hi + 1 < segs.len() { " \u{2026}" } else { "" };
    format!("{lead}{body}{tail}")
}

struct Line {
    text: String,
    tokens: usize,
}

struct Writer<'a> {
    tok: &'a dyn Tokens,
    remote: bool,
    pseudo: crate::llm::payload::Pseudonyms,
    withheld: u32,
}

impl Writer<'_> {
    /// The second check and other people's names for a cloud model (07 §2.4, §18.8 step 6).
    fn guard(&mut self, s: &str) -> String {
        if !self.remote {
            return s.to_string();
        }
        if !crate::llm::payload::clean(s) {
            self.withheld += 1;
            return WITHHELD.into();
        }
        if self.pseudo.is_empty() {
            s.to_string()
        } else {
            self.pseudo.apply(s)
        }
    }

    fn line(&self, s: String) -> Line {
        let tokens = self.tok.count(&s) + 1;
        Line { text: s, tokens }
    }
}

/// Whether `applies_when` is only the template's keyword list ("render, queue, timeout", with or
/// without a leading "Project: "): three words at most, none of them more than one word.
fn keyword_list(s: &str) -> bool {
    let s = s.trim();
    let rest = s.split_once(": ").map_or(s, |(_, r)| r);
    let parts: Vec<&str> = rest.split(',').map(str::trim).collect();
    !parts.is_empty()
        && parts.len() <= 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && !p.contains(char::is_whitespace))
}

/// Pack an answer.
#[allow(
    clippy::too_many_lines,
    reason = "the algorithm of §18.8 in one place, in its order"
)]
pub fn pack(inp: &Input<'_>, degraded: &mut Vec<String>) -> Result<Packed> {
    let req = inp.req;
    let ix = &inp.mandatory.ix;
    let tz = inp.tz;
    let b = (f64::from(req.budget_tokens) * SAFETY).floor() as usize;
    let mut shorts = Shorts::default();
    let mut w = Writer {
        tok: inp.tokens,
        remote: inp.mask.destination == Destination::Remote,
        pseudo: crate::llm::payload::Pseudonyms::new(
            &if inp.mask.destination == Destination::Remote {
                let mut p = ix.persons.clone();
                p.sort();
                p
            } else {
                Vec::new()
            },
        ),
        withheld: 0,
    };
    let project = inp
        .q
        .project
        .as_ref()
        .map_or("none".to_string(), |p| p.name.replace('"', "'"));
    let head = format!(
        "<cortex_memory {}project=\"{project}\" generated=\"{}\" recall_id=\"{}\" as_of=\"{}\">",
        inp.carry.map_or_else(String::new, |c| format!(
            "source=\"carry_over\" conversation=\"{}\" ",
            c.conv.id
        )),
        local_iso(inp.now_ms, tz),
        inp.recall_id,
        day(req.as_of.unwrap_or(inp.now_ms), tz)
    );
    let foot = "</cortex_memory>";
    let mut used = inp.tokens.count(&head) + 1 + inp.tokens.count(foot);
    let mut rank = 0u32;
    let mut packed = Packed::default();
    // carry over (spec 25 §3): the marker, FROM, LAST WORDS and OPEN come first
    let carry_text = match inp.carry {
        Some(c) => carry_sections(
            c,
            inp,
            b,
            &mut w,
            &mut shorts,
            &mut used,
            &mut rank,
            &mut packed,
        ),
        None => String::new(),
    };
    let lessons_only = req.mode == RecallMode::LessonsOnly;
    // candidate lines per mandatory section
    let mut lesson_lines: Vec<(Pick, Line, LessonOut)> = Vec::new();
    if req.includes("lessons") {
        for p in &inp.mandatory.lessons {
            let l = &ix.lessons[p.i];
            let short = shorts.short(&l.id);
            let rule = w.guard(&one_line(&l.rule));
            let s = if l.kind == "keep_doing" {
                format!(
                    "- [keep] {rule} (confirmed {}\u{d7}) [L:{short}]",
                    l.times_corrected
                )
            } else {
                // the No-AI template's "project: three keywords" (05 §8.7) is matching data, not a
                // condition: the reading AI gets nothing from "(applies: together, looked)" (critic
                // round 3), and lowercased names slipped through in it — such a list is left out
                let applies = if l.applies_when.trim().is_empty() || keyword_list(&l.applies_when) {
                    String::new()
                } else {
                    format!(" (applies: {})", w.guard(&one_line(&l.applies_when)))
                };
                let except = if l.never_when.trim().is_empty() {
                    String::new()
                } else {
                    format!(" (except: {})", w.guard(&one_line(&l.never_when)))
                };
                format!(
                    "- [{}] {rule}{applies}{except} (corrected {}\u{d7}, last {}) [L:{short}]",
                    l.severity,
                    l.times_corrected,
                    day(l.last_corrected, tz)
                )
            };
            let out = LessonOut {
                id: l.id.clone(),
                severity: l.severity.clone(),
                polarity: l.kind.clone(),
                rule,
                applies_when: l.applies_when.clone(),
                never_when: l.never_when.clone(),
                corrected: l.times_corrected,
                last: day(l.last_corrected, tz),
                score: p.score,
            };
            lesson_lines.push((*p, w.line(s), out));
        }
    }
    let mut pref_lines: Vec<(Pick, Line, PreferenceOut)> = Vec::new();
    if req.includes("preferences") && req.mode != RecallMode::Brief {
        for p in &inp.mandatory.prefs {
            let x = &ix.prefs[p.i];
            let st = w.guard(&one_line(&x.statement));
            let s = format!("- {st} [P:{}]", shorts.short(&x.id));
            let out = PreferenceOut {
                id: x.id.clone(),
                statement: st,
                scope: x.scope.clone(),
                score: p.score,
            };
            pref_lines.push((*p, w.line(s), out));
        }
    }
    let mut dec_lines: Vec<(Pick, Line, DecisionOut)> = Vec::new();
    if req.includes("decisions") && !lessons_only {
        for p in &inp.mandatory.decisions {
            let d = &ix.decisions[p.i];
            let mut why: Vec<String> = Vec::new();
            if !d.reasoning.trim().is_empty() {
                why.push(format!("why: {}", w.guard(&one_line(&d.reasoning))));
            }
            if !d.alternatives.is_empty() {
                why.push(format!("rejected: {}", d.alternatives.join(", ")));
            }
            let why = if why.is_empty() {
                String::new()
            } else {
                format!(" ({})", why.join("; "))
            };
            let date = day(d.decided_at, tz);
            let title = w.guard(&one_line(&d.title));
            let decision = w.guard(&one_line(&d.decision));
            let s = format!(
                "- {date} {title}: {decision}{why} [D:{}]",
                shorts.short(&d.id)
            );
            let out = DecisionOut {
                id: d.id.clone(),
                date,
                title,
                decision,
                reasoning: d.reasoning.clone(),
                rejected: d.alternatives.clone(),
                score: p.score,
            };
            dec_lines.push((*p, w.line(s), out));
        }
    }
    let mut dead_lines: Vec<(Pick, Line, DeadEndOut)> = Vec::new();
    if req.includes("dead_ends") && !lessons_only && req.mode != RecallMode::Brief {
        for p in &inp.mandatory.dead_ends {
            let d = &ix.dead_ends[p.i];
            let date = day(d.date, tz);
            let st = w.guard(&one_line(&d.statement));
            let reason = w.guard(&one_line(&d.reason));
            // a statement that already says why ("It did not work: iOS evicted the storage …") is
            // not followed by the same words again (critic round 2: the dead end repeated itself)
            let s = if reason.is_empty() || says_already(&st, &reason) {
                format!("- {st} ({date}) [X:{}]", shorts.short(&d.id))
            } else {
                format!(
                    "- {st} \u{2192} {reason} ({date}) [X:{}]",
                    shorts.short(&d.id)
                )
            };
            let out = DeadEndOut {
                id: d.id.clone(),
                statement: st,
                reason,
                date,
                score: p.score,
            };
            dead_lines.push((*p, w.line(s), out));
        }
    }
    // min / max shares (§18.8); lessons alone may take everything in LessonsOnly
    let share = |p: f64| (p * b as f64).floor() as usize;
    let (l_min, l_max) = if lessons_only {
        (share(0.15), b)
    } else {
        (share(0.15), share(0.40))
    };
    let has_ctx = !inp.ranked.is_empty() || !inp.mandatory.brief.is_empty();
    let mins = [
        if lesson_lines.is_empty() { 0 } else { l_min },
        if pref_lines.is_empty() || lessons_only {
            0
        } else {
            share(0.05)
        },
        if dec_lines.is_empty() { 0 } else { share(0.05) },
        0,
    ];
    let maxs = [l_max, share(0.15), share(0.20), share(0.15)];
    let headers = [H_LESSONS, H_PREFS, H_DECISIONS, H_DEAD];
    let mut text_sections: Vec<(usize, Vec<String>)> = Vec::new();
    let mut critical_over = false;
    // LESSONS
    {
        let later: usize = mins[1..].iter().sum();
        let hdr = inp.tokens.count(headers[0]) + 1;
        let mut sec = 0usize;
        let mut lines = Vec::new();
        for (p, line, out) in lesson_lines {
            let add = line.tokens + if lines.is_empty() { hdr } else { 0 };
            let fits = sec + add <= maxs[0] && used + sec + add <= b.saturating_sub(later);
            if p.must || fits {
                if p.must && !fits && used + sec + add > b {
                    critical_over = true;
                }
                sec += add;
                rank += 1;
                packed.items.push(item(
                    "LESSONS",
                    "lesson",
                    &out.id,
                    rank,
                    p.score,
                    line.tokens,
                ));
                lines.push(line.text);
                packed.lessons.push(out);
            }
        }
        used += sec;
        text_sections.push((0, lines));
    }
    // PREFERENCES, DECISIONS, DEAD ENDS
    {
        let later: usize = mins[2..].iter().sum();
        let hdr = inp.tokens.count(headers[1]) + 1;
        let cap = if lessons_only { b } else { maxs[1] };
        let (lines, outs) = fill(pref_lines, cap, b.saturating_sub(later), hdr, &mut used);
        for (o, s, t) in outs {
            rank += 1;
            packed
                .items
                .push(item("PREFERENCES", "preference", &o.id, rank, s, t));
            packed.preferences.push(o);
        }
        text_sections.push((1, lines));
    }
    {
        let later: usize = mins[3..].iter().sum();
        let hdr = inp.tokens.count(headers[2]) + 1;
        let (lines, outs) = fill(dec_lines, maxs[2], b.saturating_sub(later), hdr, &mut used);
        for (o, s, t) in outs {
            rank += 1;
            packed
                .items
                .push(item("DECISIONS", "decision", &o.id, rank, s, t));
            packed.decisions.push(o);
        }
        text_sections.push((2, lines));
    }
    {
        let hdr = inp.tokens.count(headers[3]) + 1;
        let (lines, outs) = fill(dead_lines, maxs[3], b, hdr, &mut used);
        for (o, s, t) in outs {
            rank += 1;
            packed
                .items
                .push(item("DEAD_ENDS", "dead_end", &o.id, rank, s, t));
            packed.dead_ends.push(o);
        }
        text_sections.push((3, lines));
    }
    // CONTEXT: the rest
    let mut ctx_lines: Vec<String> = Vec::new();
    if critical_over || used > b {
        degraded.push("budget_exceeded_for_critical".into());
    } else if has_ctx && !lessons_only {
        let mut room = b - used;
        let hdr = inp.tokens.count(H_CONTEXT) + 1;
        let qbag: HashSet<String> = inp.q.tokens.iter().map(|t| super::index::stem(t)).collect();
        // the brief's project statements first
        for s in &inp.mandatory.brief {
            let src = sources(&mut shorts, &s.sources, &HashMap::new(), tz);
            let body = w.guard(&one_line(&s.text));
            let line = w.line(format!("- {body}  [src: {src}]"));
            let add = line.tokens + if ctx_lines.is_empty() { hdr } else { 0 };
            if add > room {
                break;
            }
            room -= add;
            rank += 1;
            packed.items.push(item(
                "CONTEXT",
                "note_statement",
                &s.id,
                rank,
                1.0,
                line.tokens,
            ));
            packed.context.push(ContextOut {
                kind: "note_statement".into(),
                id: s.id.clone(),
                text: body,
                sources: s.sources.clone(),
                score: 1.0,
                date: None,
                speaker: None,
                other_field: None,
            });
            ctx_lines.push(line.text);
        }
        let claimed = claimed_dates(inp.ranked);
        // near-duplicate passages are handed over once (§18.6 step 2: "verhindert fünf fast gleiche
        // Records"): a passage whose words are those of one already packed is not packed again; the
        // packed line says how often it came up (critic round 2: one sentence twelve times in a block)
        let mut kept: Vec<(HashSet<String>, usize, usize)> = Vec::new();
        let mut misses = 0;
        let in_brief: HashSet<&str> = inp.mandatory.brief.iter().map(|s| s.id.as_str()).collect();
        for u in inp.ranked {
            if misses >= 3 {
                break;
            }
            if in_brief.contains(u.key.1.as_str()) {
                continue;
            }
            let (full, short) = forms(u, &qbag, inp.tokens);
            let bag = word_bag(&full);
            if let Some(k) = kept.iter_mut().find(|k| near_same(&k.0, &bag)) {
                if k.2 > 0 || room >= REPEAT_TOKENS {
                    if k.2 == 0 {
                        room -= REPEAT_TOKENS;
                    }
                    k.2 += 1;
                }
                continue;
            }
            let src = if u.sources.is_empty() {
                format!("{}_{}", prefix(u.key.0), shorts.short(&u.key.1))
            } else {
                sources(&mut shorts, &u.sources, &claimed, tz)
            };
            let mark = u
                .other_field
                .as_ref()
                .map(|f| format!(" (from another field: {f})"))
                .unwrap_or_default();
            let mut placed = None;
            for body in [full, short] {
                if body.is_empty() {
                    continue;
                }
                let body = w.guard(&body);
                let line = w.line(format!("- {body}{mark}  [src: {src}]"));
                let add = line.tokens + if ctx_lines.is_empty() { hdr } else { 0 };
                if add <= room {
                    room -= add;
                    placed = Some((body, line));
                    break;
                }
            }
            let Some((body, line)) = placed else {
                misses += 1;
                continue;
            };
            misses = 0;
            kept.push((bag, ctx_lines.len(), 0));
            rank += 1;
            packed.items.push(item(
                "CONTEXT",
                u.key.0.as_str(),
                &u.key.1,
                rank,
                u.final_score,
                line.tokens,
            ));
            if let Some(j) = &u.joined {
                rank += 1;
                packed
                    .items
                    .push(item("CONTEXT", "record", j, rank, u.final_score, 0));
            }
            packed.context.push(ContextOut {
                kind: u.key.0.as_str().into(),
                id: u.key.1.clone(),
                text: body,
                sources: u.sources.clone(),
                score: u.final_score,
                date: Some(day(u.at, tz)),
                speaker: u.speaker.clone(),
                other_field: u.other_field.clone(),
            });
            ctx_lines.push(line.text);
        }
        for (_, at, n) in kept.into_iter().filter(|k| k.2 > 0) {
            if let Some(l) = ctx_lines.get_mut(at) {
                let said = if n == 1 {
                    " (said once more)".to_string()
                } else {
                    format!(" (said {n} more times)")
                };
                match l.rfind("  [src: ") {
                    Some(i) => l.insert_str(i, &said),
                    None => l.push_str(&said),
                }
            }
        }
    }
    // the text (§18.9): empty sections are left out entirely
    let mut text = head;
    text.push('\n');
    text.push_str(&carry_text);
    for (i, lines) in &text_sections {
        if lines.is_empty() {
            continue;
        }
        text.push_str(headers[*i]);
        text.push('\n');
        for l in lines {
            text.push_str(l);
            text.push('\n');
        }
    }
    if !ctx_lines.is_empty() {
        text.push_str(H_CONTEXT);
        text.push('\n');
        for l in &ctx_lines {
            text.push_str(l);
            text.push('\n');
        }
    }
    text.push_str(foot);
    packed.tokens = u32::try_from(inp.tokens.count(&text)).unwrap_or(u32::MAX);
    packed.text = text;
    packed.withheld = w.withheld;
    Ok(packed)
}

/// Cut `text` (one line) to at most `max` tokens at a word border, with " …" when cut.
fn cut_tokens(text: &str, max: usize, tok: &dyn Tokens) -> String {
    if tok.count(text) <= max {
        return text.to_string();
    }
    let mut out = String::new();
    for w in text.split_whitespace() {
        let next = if out.is_empty() {
            w.to_string()
        } else {
            format!("{out} {w}")
        };
        if tok.count(&next) + 1 > max {
            break;
        }
        out = next;
    }
    format!("{out} \u{2026}")
}

/// FROM, LAST WORDS and OPEN of a carry over (spec 25 §3), within their shares of the budget. Every
/// line ends with its ref; the person's words pass the second check like every other line.
#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the packer's running state, handed through once; the three sections in their order"
)]
fn carry_sections(
    c: &super::carry::Head,
    inp: &Input<'_>,
    b: usize,
    w: &mut Writer<'_>,
    shorts: &mut Shorts,
    used: &mut usize,
    rank: &mut u32,
    packed: &mut Packed,
) -> String {
    use super::carry::{H_FROM, H_LAST, H_OPEN, LAST_SHARE, NOT_PROCESSED, OPEN_SHARE};
    let tz = inp.tz;
    let tok = inp.tokens;
    let mut text = String::new();
    let put = |text: &mut String, line: &str, used: &mut usize| {
        text.push_str(line);
        text.push('\n');
        *used += tok.count(line) + 1;
    };
    if !c.conv.resting {
        put(&mut text, NOT_PROCESSED, used);
    }
    // FROM
    // a title an importer cut from the first message ends at a word with "…" (spec 25 §3 FROM)
    let title = c
        .conv
        .title
        .as_deref()
        .map(|t| {
            super::carry::shown_title(
                t,
                c.first.as_ref().map(|q| q.text.as_str()),
                super::carry::TITLE_MAX,
            )
        })
        .map(|t| w.guard(&t))
        .filter(|t| !t.is_empty())
        .map_or_else(String::new, |t| {
            format!(" \u{b7} \"{}\"", t.replace('"', "'"))
        });
    put(&mut text, H_FROM, used);
    // "last message" is never earlier than a message quoted under LAST WORDS (the conversation's end
    // time can lag behind its newest record while it is still being written)
    let last_at = c
        .first
        .iter()
        .chain(c.last.iter())
        .map(|q| q.at)
        .fold(c.conv.last_at, i64::max);
    let from = format!(
        "- {}{title} \u{b7} last message {} [C:{}]",
        one_line(&c.conv.source),
        local_iso(last_at, tz),
        shorts.short(&c.conv.id)
    );
    put(&mut text, &from, used);
    // LAST WORDS: the first message and the last ones, verbatim, cut to the share
    let quotes: Vec<(&super::carry::Quote, bool)> = c
        .first
        .iter()
        .map(|q| (q, true))
        .chain(c.last.iter().map(|q| (q, false)))
        .collect();
    if !quotes.is_empty() {
        let cap = (LAST_SHARE * b as f64).floor() as usize;
        let hdr = tok.count(H_LAST) + 1;
        let per = cap.saturating_sub(hdr) / quotes.len();
        let mut lines = Vec::new();
        let mut sec = hdr;
        for (q, first) in quotes {
            let src = format!("[src: rec_{}]", shorts.short(&q.id));
            let lead = format!(
                "- {}{} ",
                if first { "first \u{b7} " } else { "" },
                local_iso(q.at, tz)
            );
            let room = per.saturating_sub(tok.count(&lead) + tok.count(&src) + 2);
            if room < 8 {
                continue;
            }
            let body = cut_tokens(&w.guard(&one_line(&q.text)), room, tok);
            let line = format!("{lead}\u{201c}{body}\u{201d} {src}");
            let t = tok.count(&line) + 1;
            if *used + sec + t > b {
                break;
            }
            sec += t;
            *rank += 1;
            packed
                .items
                .push(item("EVIDENCE", "record", &q.id, *rank, 1.0, t));
            lines.push(line);
        }
        if !lines.is_empty() {
            put(&mut text, H_LAST, used);
            for l in &lines {
                put(&mut text, l, used);
            }
        }
    }
    // OPEN
    if !c.open.is_empty() {
        let cap = (OPEN_SHARE * b as f64).floor() as usize;
        let mut sec = tok.count(H_OPEN) + 1;
        let mut lines = Vec::new();
        for d in &c.open {
            let st = w.guard(&one_line(&d.statement));
            let line = format!(
                "- [{}] {st} (since {}) [O:{}]",
                d.kind,
                day(d.since, tz),
                shorts.short(&d.id)
            );
            let t = tok.count(&line) + 1;
            if sec + t > cap || *used + sec + t > b {
                continue;
            }
            sec += t;
            *rank += 1;
            packed
                .items
                .push(item("CONTEXT", "direction", &d.id, *rank, 1.0, t));
            lines.push(line);
        }
        if !lines.is_empty() {
            put(&mut text, H_OPEN, used);
            for l in &lines {
                put(&mut text, l, used);
            }
        }
    }
    text
}

/// Lines of one section by rank while the section's cap and the limit hold.
fn fill<T: Clone>(
    lines_in: Vec<(Pick, Line, T)>,
    cap: usize,
    limit: usize,
    hdr: usize,
    used: &mut usize,
) -> (Vec<String>, Vec<(T, f64, usize)>) {
    let mut sec = 0;
    let mut lines = Vec::new();
    let mut outs = Vec::new();
    for (p, line, out) in lines_in {
        let add = line.tokens + if lines.is_empty() { hdr } else { 0 };
        if sec + add <= cap && *used + sec + add <= limit {
            sec += add;
            lines.push(line.text);
            outs.push((out, p.score, line.tokens));
        }
    }
    *used += sec;
    (lines, outs)
}

fn item(section: &str, ty: &str, id: &str, rank: u32, score: f64, tokens: usize) -> RecallItem {
    RecallItem {
        section: section.into(),
        object_type: ty.into(),
        object_id: id.into(),
        rank,
        score,
        tokens: u32::try_from(tokens).unwrap_or(u32::MAX),
    }
}

fn prefix(k: Kind) -> &'static str {
    match k {
        Kind::Record => "rec",
        Kind::NoteStatement => "st",
        Kind::Note => "note",
        Kind::Fact => "fact",
    }
}

/// Claimed dates of the records among the units (`[src: rec_8812 (claimed 2024-03-12)]`).
fn claimed_dates(units: &[Scored]) -> HashMap<String, i64> {
    units
        .iter()
        .filter(|u| u.key.0 == Kind::Record)
        .filter_map(|u| u.claimed_at.map(|c| (u.key.1.clone(), c)))
        .collect()
}

fn sources(
    shorts: &mut Shorts,
    ids: &[String],
    claimed: &HashMap<String, i64>,
    tz: &jiff::tz::TimeZone,
) -> String {
    ids.iter()
        .take(4)
        .map(|id| {
            let s = format!("rec_{}", shorts.short(id));
            match claimed.get(id) {
                Some(c) => format!("{s} (claimed {})", day(*c, tz)),
                None => s,
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Tokens kept free for " (said 12 more times)" on a line that collapses repeats.
const REPEAT_TOKENS: usize = 8;
/// Share of shared words from which two passages are the same passage (Jaccard of their word sets).
pub const NEAR_SAME: f64 = 0.8;

/// The words of a passage, lower case, two characters or more (the ellipsis and marks left out).
fn word_bag(text: &str) -> HashSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 2)
        .map(str::to_lowercase)
        .collect()
}

/// Two passages say the same: at least [`NEAR_SAME`] of their words are shared.
fn near_same(a: &HashSet<String>, b: &HashSet<String>) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let shared = a.intersection(b).count();
    let all = a.len() + b.len() - shared;
    #[allow(clippy::cast_precision_loss, reason = "word counts of one passage")]
    let j = shared as f64 / all as f64;
    j >= NEAR_SAME
}

/// Full and short form of a context unit (§18.8 step 4).
fn forms(u: &Scored, qbag: &HashSet<String>, tok: &dyn Tokens) -> (String, String) {
    match u.key.0 {
        Kind::Record => {
            if let Some(j) = &u.joined_text {
                let half = FULL_TOKENS / 2;
                let a = excerpt(&u.text, qbag, half, tok);
                let b = excerpt(j, qbag, half, tok);
                let full = format!("{a} \u{2026} {b}");
                let short = excerpt(&u.text, qbag, SHORT_TOKENS, tok);
                (full, short)
            } else {
                (
                    excerpt(&u.text, qbag, FULL_TOKENS, tok),
                    excerpt(&u.text, qbag, SHORT_TOKENS, tok),
                )
            }
        }
        Kind::NoteStatement | Kind::Fact => {
            let s = one_line(&u.text);
            (s.clone(), s)
        }
        Kind::Note => {
            let label = one_line(&u.label);
            (
                format!("{label}: {}", excerpt(&u.text, qbag, FULL_TOKENS, tok)),
                format!("{label}: {}", excerpt(&u.text, qbag, SHORT_TOKENS, tok)),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Words;
    impl Tokens for Words {
        fn count(&self, text: &str) -> usize {
            text.split_whitespace().count()
        }
    }

    #[test]
    fn a_dead_end_that_says_why_is_not_followed_by_its_reason_again() {
        assert!(says_already(
            "It did not work: iOS evicted the storage after a few days.",
            "iOS evicted the storage after a few days"
        ));
        assert!(!says_already(
            "Tried IndexedDB on iOS",
            "iOS evicted the storage"
        ));
    }

    #[test]
    fn excerpts_end_at_sentence_borders_around_the_hit() {
        let text = "Intro sentence one. Another filler sentence here. The render farm crashed at 4K with Cycles. \
                    After that we switched to Eevee. Closing words of the message.";
        let q: HashSet<String> = ["render", "crash"]
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        let e = excerpt(text, &q, 12, &Words);
        assert!(
            e.contains("The render farm crashed at 4K with Cycles."),
            "{e}"
        );
        assert!(e.starts_with('\u{2026}'), "{e}");
        assert!(Words.count(&e) <= 12, "{e}");
        // nothing is cut inside a word
        for w in e.split_whitespace() {
            assert!(text.contains(w.trim_matches('\u{2026}')), "{w}");
        }
        // a whole short text comes back as it is
        assert_eq!(excerpt("Short one.", &q, 40, &Words), "Short one.");
    }

    #[test]
    fn shorts_are_six_characters_and_eight_on_a_collision() {
        let mut s = Shorts::default();
        assert_eq!(s.short("les_01JF0K2M9QXABCDEF123456"), "123456");
        assert_eq!(s.short("les_01JF0K2M9QXABCDEF123456"), "123456");
        assert_eq!(s.short("dec_01JF0K2M9QXABCDEFAA123456"), "AA123456");
    }

    #[test]
    fn a_keyword_list_is_no_condition() {
        assert!(keyword_list("together, varga, ines"));
        assert!(keyword_list("Unifolio: render, queue, timeout"));
        assert!(keyword_list("render"));
        assert!(!keyword_list("when working in the Unifolio repo"));
        assert!(!keyword_list("Unifolio: before a long render, ask first"));
        assert!(!keyword_list("a, b, c, d"));
    }

    #[test]
    fn near_same_passages_share_most_of_their_words() {
        let a = word_bag("Write the merge queue part now. I'll review the merge queue tonight.");
        let b = word_bag(
            "\u{2026} Write the merge queue part now. I'll review the merge queue tonight!",
        );
        let c = word_bag("Next step is the merge queue. After that the release notes.");
        assert!(near_same(&a, &b));
        assert!(!near_same(&a, &c));
        assert!(!near_same(&a, &HashSet::new()));
    }

    #[test]
    fn dates_are_local() {
        let tz = jiff::tz::TimeZone::get("Europe/Zurich").unwrap();
        // 2026-12-01 23:30 UTC is already the 2nd in Zurich
        let ms = 1_796_167_800_000;
        assert_eq!(day(ms, &tz), "2026-12-02");
        assert!(local_iso(ms, &tz).ends_with("+01:00"));
    }
}
