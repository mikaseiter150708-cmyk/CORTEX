//! Deterministic generator for the CORTEX demo corpus (`cortex.demo/1`, D-008).
//!
//! Same seed, same bytes: the corpus hash is the phase-0 reproducibility check. The corpus is an
//! NDJSON stream (corpus header, spaces, projects, people, conversations with their records, then
//! ground-truth lines for evaluation). The normal import pipeline turns it into `demo/demo.db`.
//!
//! ```
//! let c = cortex_demo::generate(&cortex_demo::Config { seed: 7, records: 300, conversations: 12 }).unwrap();
//! assert_eq!(c.records, 300);
//! ```
// Numbers here are small, bounded counts and day offsets; float/int casts cannot overflow.
// Generator code reads like the plots it writes: short names (c = conversation, p = project,
// t = time, w = writer) are clearer here than long ones.
#![allow(clippy::many_single_char_names)]
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap
)]

pub mod chatgpt;
mod talk;
mod world;

use jiff::civil::{self, Date};
use jiff::tz::TimeZone;
use jiff::Span;
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use world::{Project, DEAD_ENDS, DIRECTIONS, FACTS, LESSONS, PEOPLE, PROJECTS, SPACES};

/// Format name written into the corpus header.
pub const FORMAT: &str = "cortex.demo/1";
/// Number of days covered (nine months).
pub const DAYS: u32 = 270;

/// Generator settings.
#[derive(Debug, Clone, Copy)]
pub struct Config {
    /// Random seed; the only source of variation.
    pub seed: u64,
    /// Exact number of records to produce.
    pub records: usize,
    /// Number of conversations.
    pub conversations: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            seed: 20_261_202,
            records: 50_000,
            conversations: 1_900,
        }
    }
}

/// A generated corpus.
#[derive(Debug)]
pub struct Corpus {
    /// NDJSON bytes.
    pub bytes: Vec<u8>,
    /// SHA-256 of `bytes`, lowercase hex.
    pub sha256: String,
    /// Records written.
    pub records: usize,
    /// Conversations written.
    pub conversations: usize,
    /// Records per speaker: user, assistant, machine.
    pub by_speaker: [usize; 3],
}

/// First day of the corpus (local, Europe/Zurich).
const START: Date = civil::date(2026, 3, 1);
/// Time zone of the invented person.
const TIME_ZONE: &str = "Europe/Zurich";

/// Local wall-clock time as seconds since `START` 00:00. Conversion to UTC happens once, at
/// output, with the real time-zone rules (DST gaps and overlaps handled by jiff).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Wall(i64);

impl Wall {
    fn at(day: u32, hour: u32, minute: u32, second: u32) -> Self {
        Wall(
            i64::from(day) * 86_400
                + i64::from(hour) * 3_600
                + i64::from(minute) * 60
                + i64::from(second),
        )
    }
    fn day(self) -> u32 {
        (self.0.div_euclid(86_400)) as u32
    }
    fn add(&mut self, seconds: i64) {
        self.0 += seconds;
    }
}

/// UTC timestamp string (`…Z`, milliseconds) and the local offset in minutes.
fn stamp(tz: &TimeZone, w: Wall) -> Result<(String, i64), jiff::Error> {
    let local = START
        .to_datetime(civil::Time::midnight())
        .checked_add(Span::new().seconds(w.0))?;
    // DST gap: shifted forward; overlap: the earlier instant (03 §3.2)
    let ts = tz.to_timestamp(local)?;
    let offset_min = i64::from(tz.to_offset(ts).seconds()) / 60;
    let utc = TimeZone::UTC.to_datetime(ts);
    let text = format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        utc.year(),
        utc.month(),
        utc.day(),
        utc.hour(),
        utc.minute(),
        utc.second(),
        utc.subsec_nanosecond() / 1_000_000
    );
    Ok((text, offset_min))
}

fn is_weekend(day: u32) -> Result<bool, jiff::Error> {
    let d = START.checked_add(Span::new().days(i64::from(day)))?;
    Ok(matches!(
        d.weekday(),
        jiff::civil::Weekday::Saturday | jiff::civil::Weekday::Sunday
    ))
}

/// Evening-heavy hour distribution (peak 20–21 h, lunch bump, almost nothing at night).
const HOUR_WEIGHTS: [u32; 24] = [
    2, 1, 0, 0, 0, 0, 1, 4, 7, 9, 10, 9, 11, 9, 8, 8, 9, 11, 15, 19, 24, 22, 14, 6,
];

fn pick_weighted<T>(rng: &mut ChaCha8Rng, items: &[T], weight: impl Fn(&T) -> u32) -> usize {
    let total: u32 = items.iter().map(&weight).sum();
    if total == 0 {
        return 0;
    }
    let mut x = rng.gen_range(0..total);
    for (i, it) in items.iter().enumerate() {
        let w = weight(it);
        if x < w {
            return i;
        }
        x -= w;
    }
    items.len().saturating_sub(1)
}

fn space_weight(key: &str) -> u32 {
    SPACES.iter().find(|s| s.key == key).map_or(1, |s| s.weight)
}

#[derive(Clone)]
enum Special {
    Mistake {
        lesson: usize,
        phrase: usize,
    },
    Praise {
        lesson: usize,
        phrase: usize,
    },
    FactOld(usize),
    FactNew(usize),
    Direction(usize),
    Outcome(usize),
    DeadEnd(usize),
    /// A thread over time (`talk::THREADS`): its first line, or its later line.
    Thread {
        thread: usize,
        later: bool,
    },
}

impl Special {
    /// Records this special writes.
    fn size(&self) -> usize {
        match self {
            Special::Mistake { .. } | Special::Praise { .. } => 2,
            _ => 1,
        }
    }
}

struct Conv {
    project: usize,
    source: &'static str,
    start: Wall,
    len: usize,
    specials: Vec<Special>,
}

fn plan(rng: &mut ChaCha8Rng, cfg: &Config) -> Result<Vec<Conv>, jiff::Error> {
    let mut convs: Vec<Conv> = Vec::with_capacity(cfg.conversations);
    for _ in 0..cfg.conversations {
        let day = rng.gen_range(0..DAYS);
        let weekend = is_weekend(day)?;
        let active: Vec<usize> = (0..PROJECTS.len())
            .filter(|&i| PROJECTS[i].from_day <= day && day <= PROJECTS[i].to_day)
            .collect();
        let pool = if active.is_empty() {
            (0..PROJECTS.len()).collect()
        } else {
            active
        };
        let pi = pool[pick_weighted(rng, &pool, |&i| {
            let p = &PROJECTS[i];
            let business_penalty = if weekend && p.space == "business" {
                1
            } else {
                3
            };
            space_weight(p.space) * p.weight * business_penalty
        })];
        let p = &PROJECTS[pi];
        let source = if p.code {
            *[
                "claude_code",
                "claude_code",
                "claude_code",
                "claude_export",
                "chatgpt_export",
            ]
            .choose(rng)
            .unwrap_or(&"claude_code")
        } else {
            *[
                "claude_export",
                "claude_export",
                "chatgpt_export",
                "chatgpt_export",
                "gemini_takeout",
                "quick_capture",
            ]
            .choose(rng)
            .unwrap_or(&"claude_export")
        };
        let hour = pick_weighted(rng, &HOUR_WEIGHTS, |w| *w) as u32;
        let minute = rng.gen_range(0..60);
        let start = Wall::at(day, hour, minute, rng.gen_range(0..60));
        convs.push(Conv {
            project: pi,
            source,
            start,
            len: 0,
            specials: Vec::new(),
        });
    }
    convs.sort_by_key(|c| c.start);

    // lengths: skewed, then corrected so the total is exact
    let lengths: Vec<usize> = convs
        .iter()
        .map(|c| {
            if c.source == "quick_capture" {
                1
            } else {
                4 + (rng.gen::<f64>().powf(2.2) * 70.0) as usize
            }
        })
        .collect();
    let mut lengths = lengths;
    let mut total: usize = lengths.iter().sum();
    while total != cfg.records {
        let i = rng.gen_range(0..lengths.len());
        if convs[i].source == "quick_capture" {
            continue;
        }
        if total < cfg.records {
            lengths[i] += 1;
            total += 1;
        } else if lengths[i] > 4 {
            lengths[i] -= 1;
            total -= 1;
        }
    }
    for (c, l) in convs.iter_mut().zip(lengths) {
        c.len = l;
    }
    place_specials(rng, &mut convs);
    Ok(convs)
}

/// First conversation of `project` on or after `day` that is long enough to hold a special.
fn conv_at(convs: &[Conv], project: usize, day: u32, size: usize) -> Option<usize> {
    // the first record is always the opening user line, so a special needs len - 1 - used >= size
    let fits = |c: &Conv| {
        c.project == project
            && c.len > 1 + size + c.specials.iter().map(Special::size).sum::<usize>()
    };
    convs
        .iter()
        .position(|c| c.start.day() >= day && fits(c))
        .or_else(|| convs.iter().rposition(fits))
}

fn project_index(key: &str) -> usize {
    PROJECTS.iter().position(|p| p.key == key).unwrap_or(0)
}

fn place_specials(rng: &mut ChaCha8Rng, convs: &mut [Conv]) {
    for (li, l) in LESSONS.iter().enumerate() {
        let p = project_index(l.project);
        let pr = &PROJECTS[p];
        let span = pr.to_day.saturating_sub(pr.from_day).max(1);
        let n = l.corrections.len() as u32;
        for k in 0..n {
            let day = pr.from_day + span * (2 * k + 1) / (2 * n) + rng.gen_range(0..5);
            if let Some(ci) = conv_at(convs, p, day.min(DAYS - 1), 2) {
                let s = if l.keep_doing {
                    Special::Praise {
                        lesson: li,
                        phrase: k as usize,
                    }
                } else {
                    Special::Mistake {
                        lesson: li,
                        phrase: k as usize,
                    }
                };
                convs[ci].specials.push(s);
            }
        }
    }
    for (fi, f) in FACTS.iter().enumerate() {
        let p = project_index(f.project);
        let before = f.change_day.saturating_sub(40).max(PROJECTS[p].from_day);
        if let Some(ci) = conv_at(convs, p, before, 1) {
            convs[ci].specials.push(Special::FactOld(fi));
        }
        if let Some(ci) = conv_at(convs, p, f.change_day, 1) {
            convs[ci].specials.push(Special::FactNew(fi));
        }
    }
    for (di, d) in DIRECTIONS.iter().enumerate() {
        let p = project_index(d.0);
        if let Some(ci) = conv_at(convs, p, d.2, 1) {
            convs[ci].specials.push(Special::Direction(di));
        }
        if let Some((_, day)) = d.3 {
            if let Some(ci) = conv_at(convs, p, day, 1) {
                convs[ci].specials.push(Special::Outcome(di));
            }
        }
    }
    for (ei, e) in DEAD_ENDS.iter().enumerate() {
        if let Some(ci) = conv_at(convs, project_index(e.0), e.3, 1) {
            convs[ci].specials.push(Special::DeadEnd(ei));
        }
    }
    for (ti, th) in talk::THREADS.iter().enumerate() {
        let p = project_index(th.project);
        for (later, day) in [(false, th.first_day), (true, th.later_day)] {
            if let Some(ci) = conv_at(convs, p, day, 1) {
                convs[ci]
                    .specials
                    .push(Special::Thread { thread: ti, later });
            }
        }
    }
}

// ------------------------------------------------------------------ text

fn noun<'a>(rng: &mut ChaCha8Rng, p: &'a Project) -> &'a str {
    p.nouns.choose(rng).copied().unwrap_or("draft")
}

fn person(rng: &mut ChaCha8Rng) -> &'static str {
    PEOPLE.choose(rng).map_or("Mara Lind", |p| p.0)
}

fn fill(rng: &mut ChaCha8Rng, p: &Project, t: &str) -> String {
    let mut out = String::with_capacity(t.len() + 32);
    let mut rest = t;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let Some(j) = rest[i..].find('}') else { break };
        let key = &rest[i + 1..i + j];
        let v = match key {
            "n" | "m" => noun(rng, p).to_string(),
            "a" => p.artefact.to_string(),
            "p" => person(rng).to_string(),
            "num" => rng.gen_range(3..400).to_string(),
            "pct" => rng.gen_range(5..60).to_string(),
            _ => String::new(),
        };
        out.push_str(&v);
        rest = &rest[i + j + 1..];
    }
    out.push_str(rest);
    out
}

const USER_Q: &[&str] = &[
    "How should I structure the {n} so the {m} stays simple?",
    "Can you look at the {n} again? Something feels off since yesterday.",
    "What are the trade-offs if we change the {n} before the {m} is done?",
    "I think the {n} is too slow when the {m} grows past {num}. Ideas?",
    "Draft a short note to {p} about the {n} and the {m}.",
    "Can you summarise where the {a} stands, especially the {n}?",
    "Is there a cleaner way to handle the {n}? The current one is hard to explain.",
    "Give me three options for the {n}, with one sentence each on the risk.",
    "Remind me why we decided on the current {n}.",
    "Check the {m} against what we said last week about the {n}.",
];
const USER_PLAN: &[&str] = &[
    "Let's do the {n} first, then the {m}. Keep it small.",
    "Plan for today: finish the {n}, send the {a} to {p}, then stop.",
    "Write the {n} part now. I'll review the {m} tonight.",
    "Next step is the {n}. After that the {m} should be easy.",
    "Ok, go ahead with the {n}. Leave the {m} as it is.",
];
/// Openers of an assistant line that comes right before a correction (no project words: the
/// mistake that follows carries the content).
const AI_OPEN: &[&str] = &[
    "Quick update.",
    "Here is where things stand.",
    "One thing first.",
    "Done with the first part.",
    "I went ahead with it.",
];
const TOOL_CALLS: &[&str] = &[
    "Bash: cargo test -p {key}",
    "Bash: git status --short",
    "Read: src/{key}/mod.rs",
    "Edit: src/{key}/lib.rs (14 lines)",
    "Bash: npm run build",
    "Grep: \"{n}\" in src/",
];
const TOOL_RESULTS: &[&str] = &[
    "running {num} tests\ntest result: ok. {num} passed; 0 failed; 0 ignored",
    "M src/lib.rs\n?? src/{key}/new.rs",
    "error[E0308]: mismatched types\n  --> src/{key}/lib.rs:{num}:9\n   expected `usize`, found `u32`",
    "built in {num} ms\n  dist/index.js  {num}.2 kB",
    "{num} matches in {pct} files",
    "test {key}::tests::handles_empty_input ... FAILED\nassertion failed: left == right",
];

fn fill_from(rng: &mut ChaCha8Rng, p: &Project, list: &[&str]) -> String {
    let t = list.choose(rng).copied().unwrap_or("");
    fill(rng, p, t)
}

/// One assistant line of the project's dialogues (praise specials, the `ChatGPT` export).
fn assistant_text(rng: &mut ChaCha8Rng, p: &Project) -> String {
    let lines: Vec<&str> = talk::of(p.key)
        .iter()
        .flat_map(|d| d.iter().skip(1).step_by(2).copied())
        .collect();
    (*lines.choose(rng).unwrap_or(&"Noted.")).to_string()
}

/// One line of the person: the opening question of a dialogue when `first`, else any of their lines.
fn user_text(rng: &mut ChaCha8Rng, p: &Project, first: bool) -> (String, &'static str) {
    let ds = talk::of(p.key);
    let line = if first {
        ds.choose(rng).and_then(|d| d.first().copied())
    } else {
        let all: Vec<&str> = ds
            .iter()
            .flat_map(|d| d.iter().step_by(2).copied())
            .collect();
        all.choose(rng).copied()
    }
    .unwrap_or("Where do we stand?");
    (line.to_string(), user_kind(line))
}

/// The truth kind of a line the person says in a dialogue.
fn user_kind(line: &str) -> &'static str {
    if line.trim_end().ends_with('?') {
        "question"
    } else if line.starts_with("Decision") {
        "decision"
    } else {
        "plan"
    }
}

/// One line of a conversation still to be said: speaker, text, and whether a dialogue starts here.
type Turn = (&'static str, &'static str, bool);

/// The lines of a conversation: the project's dialogues in a random order, then the generic ones;
/// [`Script::next`] starts a new round when a very long conversation has used them all.
struct Script {
    turns: Vec<Turn>,
    at: usize,
    key: &'static str,
}

impl Script {
    fn new(rng: &mut ChaCha8Rng, p: &Project) -> Self {
        let mut s = Script {
            turns: Vec::new(),
            at: 0,
            key: p.key,
        };
        s.round(rng);
        s
    }

    fn round(&mut self, rng: &mut ChaCha8Rng) {
        let mut own: Vec<&[&str]> = talk::of(self.key).to_vec();
        own.shuffle(rng);
        let mut generic: Vec<&[&str]> = talk::GENERIC.to_vec();
        generic.shuffle(rng);
        for d in own.into_iter().chain(generic) {
            for (i, line) in d.iter().enumerate() {
                let speaker = if i % 2 == 0 { "user" } else { "assistant" };
                self.turns.push((speaker, line, i == 0));
            }
        }
    }

    fn peek(&mut self, rng: &mut ChaCha8Rng) -> Turn {
        if self.at >= self.turns.len() {
            self.round(rng);
        }
        self.turns[self.at]
    }

    fn next(&mut self, rng: &mut ChaCha8Rng) -> Turn {
        let t = self.peek(rng);
        self.at += 1;
        t
    }
}

fn tool_text(rng: &mut ChaCha8Rng, p: &Project, call: bool) -> (String, &'static str) {
    let t = if call {
        TOOL_CALLS.choose(rng)
    } else {
        TOOL_RESULTS.choose(rng)
    }
    .unwrap_or(&"");
    let s = fill(rng, p, &t.replace("{key}", p.key));
    let kind = if call {
        "code"
    } else if s.contains("error") || s.contains("FAILED") {
        "error"
    } else {
        "log"
    };
    (s, kind)
}

// ------------------------------------------------------------------ output

struct Writer {
    tz: TimeZone,
    lines: Vec<String>,
    by_speaker: [usize; 3],
    records: usize,
    msg_seq: usize,
    lesson_evidence: Vec<Vec<String>>,
    fact_evidence: Vec<[Option<String>; 2]>,
    direction_evidence: Vec<[Option<String>; 2]>,
    dead_end_evidence: Vec<Option<String>>,
    thread_evidence: Vec<[Option<String>; 2]>,
}

impl Writer {
    fn push(&mut self, v: &Value) {
        self.lines.push(v.to_string());
    }

    #[allow(clippy::too_many_arguments)]
    fn record(
        &mut self,
        conv: &str,
        idx: usize,
        speaker: &str,
        text: &str,
        kind: &str,
        at: Wall,
        truth: &Value,
    ) -> Result<String, jiff::Error> {
        self.msg_seq += 1;
        self.records += 1;
        let id = format!("demo-msg-{:06}", self.msg_seq);
        let (utc, tz) = stamp(&self.tz, at)?;
        let slot = match speaker {
            "user" => 0,
            "assistant" => 1,
            _ => 2,
        };
        self.by_speaker[slot] += 1;
        let v = json!({
            "$type": "record", "conversation": conv, "idx": idx, "id": id, "speaker": speaker,
            "text": text, "claimed_at": utc,
            "tz_min": tz, "truth": { "kind": kind, "extra": truth },
        });
        self.push(&v);
        Ok(id)
    }
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// Generate the corpus for `cfg`.
///
/// # Errors
/// Only if the bundled time-zone data cannot place a local time (never for the built-in dates).
pub fn generate(cfg: &Config) -> Result<Corpus, jiff::Error> {
    let mut rng = ChaCha8Rng::seed_from_u64(cfg.seed);
    let convs = plan(&mut rng, cfg)?;
    let mut w = Writer {
        tz: TimeZone::get(TIME_ZONE)?,
        lines: Vec::with_capacity(cfg.records + cfg.conversations + 200),
        by_speaker: [0; 3],
        records: 0,
        msg_seq: 0,
        lesson_evidence: vec![Vec::new(); LESSONS.len()],
        fact_evidence: vec![[None, None]; FACTS.len()],
        direction_evidence: vec![[None, None]; DIRECTIONS.len()],
        dead_end_evidence: vec![None; DEAD_ENDS.len()],
        thread_evidence: vec![[None, None]; talk::THREADS.len()],
    };

    w.push(&json!({
        "$type": "corpus", "format": FORMAT, "seed": cfg.seed, "days": DAYS,
        "start": START.to_string(), "time_zone": TIME_ZONE,
        "person": { "name": "Lena Ostrow", "about": "invented person: writer and independent developer", "fictional": true },
    }));
    for s in SPACES {
        w.push(&json!({ "$type": "space", "key": s.key, "name": s.name }));
    }
    for p in PROJECTS {
        w.push(&json!({ "$type": "project", "key": p.key, "name": p.name, "space": p.space,
                        "path": if p.code { Value::String(format!("/Users/lena/code/{}", p.key)) } else { Value::Null } }));
    }
    for (name, role) in PEOPLE {
        w.push(&json!({ "$type": "person", "name": name, "role": role }));
    }

    // every conversation gets its own title: a dialogue that comes back later is named with the
    // month it came back in (phase-8 critic round 2 G9: three sources shared one title)
    let mut titles: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
    let mut used: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (ci, c) in convs.iter().enumerate() {
        let p = &PROJECTS[c.project];
        let conv_id = format!("demo-conv-{:04}", ci + 1);
        let mut script = Script::new(&mut rng, p);
        let first: String = script.peek(&mut rng).1.chars().take(70).collect();
        let seen = titles.entry(first.clone()).or_insert(0);
        *seen += 1;
        let title = if *seen == 1 {
            first
        } else {
            let day = stamp(&w.tz, c.start)?.0;
            let month = MONTHS
                .get(day[5..7].parse::<usize>().unwrap_or(1).saturating_sub(1))
                .copied()
                .unwrap_or("");
            let d = day[8..10].parse::<u32>().unwrap_or(1);
            let mut t = format!("{first} (again, {d} {month})");
            let mut k = 2;
            while used.contains(&t) {
                t = format!("{first} (again, {d} {month}, {k})");
                k += 1;
            }
            t
        };
        used.insert(title.clone());
        w.push(
            &json!({ "$type": "conversation", "id": conv_id, "source": c.source, "project": p.key,
                        "space": p.space, "title": title,
                        "started_at": stamp(&w.tz, c.start)?.0 }),
        );
        emit_conversation(&mut rng, &mut w, c, &conv_id, &mut script)?;
    }

    for (li, l) in LESSONS.iter().enumerate() {
        w.push(&json!({ "$type": "truth", "object": "lesson", "key": l.key, "project": l.project, "rule": l.rule,
                        "severity": l.severity, "kind": if l.keep_doing { "keep_doing" } else { "avoid" },
                        "evidence": w.lesson_evidence[li] }));
    }
    for (fi, f) in FACTS.iter().enumerate() {
        w.push(&json!({ "$type": "truth", "object": "fact", "key": f.key, "subject": f.subject, "predicate": f.predicate,
                        "old": f.old, "new": f.new, "change_day": f.change_day, "evidence": w.fact_evidence[fi] }));
    }
    for (di, d) in DIRECTIONS.iter().enumerate() {
        w.push(&json!({ "$type": "truth", "object": "direction", "project": d.0, "statement": d.1, "first_day": d.2,
                        "outcome": d.3.map(|o| o.0), "evidence": w.direction_evidence[di] }));
    }
    for (ei, e) in DEAD_ENDS.iter().enumerate() {
        w.push(&json!({ "$type": "truth", "object": "dead_end", "project": e.0, "statement": e.1, "reason": e.2,
                        "evidence": w.dead_end_evidence[ei] }));
    }

    for (ti, th) in talk::THREADS.iter().enumerate() {
        w.push(
            &json!({ "$type": "truth", "object": "thread", "project": th.project, "kind": th.kind,
                        "first": th.first, "later": th.later, "evidence": w.thread_evidence[ti] }),
        );
    }

    let mut bytes = w.lines.join("\n").into_bytes();
    bytes.push(b'\n');
    let sha256 = hex::encode(Sha256::digest(&bytes));
    Ok(Corpus {
        bytes,
        sha256,
        records: w.records,
        conversations: convs.len(),
        by_speaker: w.by_speaker,
    })
}

fn emit_conversation(
    rng: &mut ChaCha8Rng,
    w: &mut Writer,
    c: &Conv,
    conv_id: &str,
    script: &mut Script,
) -> Result<(), jiff::Error> {
    let p = &PROJECTS[c.project];
    let mut t = c.start;
    let mut idx = 0usize;
    // specials are spread over the conversation, never before the first line and never inside a
    // dialogue (between a question and its answer)
    let mut specials = c.specials.clone();
    while idx < c.len {
        // records still needed by specials are reserved; dialogue lines only use the rest
        let needed: usize = specials.iter().map(Special::size).sum();
        let free = c.len - idx - needed.min(c.len - idx);
        let boundary = script.peek(rng).2;
        let want_special =
            idx > 0 && !specials.is_empty() && (free == 0 || (boundary && rng.gen_bool(0.35)));
        if want_special {
            if let Some(s) = specials.pop() {
                emit_special(rng, w, p, conv_id, &mut idx, &mut t, &s)?;
                continue;
            }
        }
        if free == 0 {
            break;
        }
        let (speaker, text, _) = script.next(rng);
        if speaker == "user" {
            w.record(conv_id, idx, "user", text, user_kind(text), t, &Value::Null)?;
            idx += 1;
            // tools in coding sessions, between the question and the answer
            if c.source == "claude_code" && free > 3 && rng.gen_bool(0.45) {
                for call in [true, false] {
                    t.add(rng.gen_range(2..25));
                    let (text, kind) = tool_text(rng, p, call);
                    w.record(conv_id, idx, "machine", &text, kind, t, &Value::Null)?;
                    idx += 1;
                }
            }
            t.add(rng.gen_range(4..45));
        } else {
            w.record(conv_id, idx, "assistant", text, "answer", t, &Value::Null)?;
            idx += 1;
            t.add(rng.gen_range(30..360));
        }
    }
    Ok(())
}

// One arm per special kind keeps the text-to-ground-truth mapping in one place.
#[allow(clippy::too_many_lines)]
fn emit_special(
    rng: &mut ChaCha8Rng,
    w: &mut Writer,
    p: &Project,
    conv: &str,
    idx: &mut usize,
    t: &mut Wall,
    s: &Special,
) -> Result<(), jiff::Error> {
    let step = |rng: &mut ChaCha8Rng, t: &mut Wall| t.add(rng.gen_range(20..200));
    match s {
        Special::Mistake { lesson, phrase } => {
            let l = &LESSONS[*lesson];
            let a = w.record(
                conv,
                *idx,
                "assistant",
                &format!("{} {}", fill_from(rng, p, AI_OPEN), l.mistake),
                "answer",
                *t,
                &json!({"lesson": l.key, "role": "mistake"}),
            )?;
            *idx += 1;
            step(rng, t);
            let u = w.record(
                conv,
                *idx,
                "user",
                l.corrections.get(*phrase).copied().unwrap_or(l.rule),
                "correction",
                *t,
                &json!({"lesson": l.key, "role": "correction"}),
            )?;
            *idx += 1;
            w.lesson_evidence[*lesson].extend([a, u]);
        }
        Special::Praise { lesson, phrase } => {
            let l = &LESSONS[*lesson];
            let a = w.record(
                conv,
                *idx,
                "assistant",
                &assistant_text(rng, p),
                "answer",
                *t,
                &json!({"lesson": l.key, "role": "good_answer"}),
            )?;
            *idx += 1;
            step(rng, t);
            let u = w.record(
                conv,
                *idx,
                "user",
                l.corrections.get(*phrase).copied().unwrap_or(l.rule),
                "praise",
                *t,
                &json!({"lesson": l.key, "role": "praise"}),
            )?;
            *idx += 1;
            w.lesson_evidence[*lesson].extend([a, u]);
        }
        Special::FactOld(i) | Special::FactNew(i) => {
            let f = &FACTS[*i];
            let new = matches!(s, Special::FactNew(_));
            let text = if new { f.new_line } else { f.old_line };
            let id = w.record(
                conv,
                *idx,
                "user",
                text,
                if new { "decision" } else { "fact" },
                *t,
                &json!({"fact": f.key, "state": if new { "new" } else { "old" }}),
            )?;
            *idx += 1;
            w.fact_evidence[*i][usize::from(new)] = Some(id);
        }
        Special::Direction(i) => {
            let d = &DIRECTIONS[*i];
            let id = w.record(
                conv,
                *idx,
                "user",
                d.1,
                "idea",
                *t,
                &json!({"direction": i}),
            )?;
            *idx += 1;
            w.direction_evidence[*i][0] = Some(id);
        }
        Special::Outcome(i) => {
            let d = &DIRECTIONS[*i];
            let (result, _) = d.3.unwrap_or(("dropped", 0));
            let idea = d.1.trim_end_matches(['?', '.']);
            let text = match result {
                "implemented" => format!("Update: we did it. \"{idea}\" is built and works."),
                "confirmed" => format!("The interviews back it up: \"{idea}\" holds."),
                "refuted" => {
                    format!("That idea did not hold up: \"{idea}\". The test showed the opposite.")
                }
                _ => format!("Dropping this one for good: \"{idea}\"."),
            };
            let id = w.record(
                conv,
                *idx,
                "user",
                &text,
                "decision",
                *t,
                &json!({"direction": i, "outcome": result}),
            )?;
            *idx += 1;
            w.direction_evidence[*i][1] = Some(id);
        }
        Special::Thread { thread, later } => {
            let th = &talk::THREADS[*thread];
            let text = if *later { th.later } else { th.first };
            let kind = if !*later && text.ends_with('?') {
                "question"
            } else if *later && th.kind == "changed" {
                "decision"
            } else {
                "fact"
            };
            let id = w.record(
                conv,
                *idx,
                "user",
                text,
                kind,
                *t,
                &json!({"thread": thread, "part": if *later { "later" } else { "first" }}),
            )?;
            *idx += 1;
            w.thread_evidence[*thread][usize::from(*later)] = Some(id);
        }
        Special::DeadEnd(i) => {
            let e = &DEAD_ENDS[*i];
            let id = w.record(
                conv,
                *idx,
                "user",
                &format!("{}. It did not work: {}.", e.1, e.2),
                "fact",
                *t,
                &json!({"dead_end": i}),
            )?;
            *idx += 1;
            w.dead_end_evidence[*i] = Some(id);
        }
    }
    step(rng, t);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small(seed: u64) -> Corpus {
        generate(&Config {
            seed,
            records: 3_000,
            conversations: 120,
        })
        .unwrap()
    }

    #[test]
    fn every_conversation_has_its_own_title() {
        // phase-8 critic round 2 G9: three sources shared one title
        let c = generate(&Config::default()).unwrap();
        let mut seen = std::collections::HashSet::new();
        for line in String::from_utf8(c.bytes).unwrap().lines() {
            let v: Value = serde_json::from_str(line).unwrap();
            if v["$type"] == "conversation" {
                let t = v["title"].as_str().unwrap().to_string();
                assert!(seen.insert(t.clone()), "title twice: {t}");
            }
        }
        assert_eq!(seen.len(), c.conversations);
    }

    #[test]
    fn same_seed_same_bytes() {
        assert_eq!(small(1).sha256, small(1).sha256);
    }

    #[test]
    fn other_seed_other_bytes() {
        assert_ne!(small(1).sha256, small(2).sha256);
    }

    #[test]
    fn exact_record_count_and_valid_json() {
        let c = small(3);
        assert_eq!(c.records, 3_000);
        let mut recs = 0;
        for line in String::from_utf8(c.bytes).unwrap().lines() {
            let v: Value = serde_json::from_str(line).unwrap();
            if v["$type"] == "record" {
                recs += 1;
                assert_ne!(v["text"].as_str().unwrap(), "");
                assert!(v["claimed_at"].as_str().unwrap().ends_with('Z'));
            }
        }
        assert_eq!(recs, 3_000);
    }

    #[test]
    fn record_count_is_exact_for_many_sizes_and_seeds() {
        // regression: a two-record correction at the end of a conversation used to overshoot by one
        for seed in 0..25 {
            for (records, conversations) in [(400, 30), (999, 41), (2_500, 90)] {
                let c = generate(&Config {
                    seed,
                    records,
                    conversations,
                })
                .unwrap();
                assert_eq!(c.records, records, "seed {seed}, {records}/{conversations}");
            }
        }
    }

    #[test]
    fn full_corpus_has_lessons_with_evidence_and_evening_peak() {
        let c = generate(&Config::default()).unwrap();
        assert_eq!(c.records, 50_000);
        assert_eq!(c.conversations, 1_900);
        let text = String::from_utf8(c.bytes).unwrap();
        let mut hours = [0usize; 24];
        let mut lessons_with_evidence = 0;
        for line in text.lines() {
            let v: Value = serde_json::from_str(line).unwrap();
            if v["$type"] == "record" {
                let utc = v["claimed_at"].as_str().unwrap();
                let h: i64 = utc[11..13].parse().unwrap();
                let local = (h * 60 + v["tz_min"].as_i64().unwrap()).rem_euclid(1440) / 60;
                hours[local as usize] += 1;
            }
            if v["$type"] == "truth"
                && v["object"] == "lesson"
                && !v["evidence"].as_array().unwrap().is_empty()
            {
                lessons_with_evidence += 1;
            }
        }
        assert_eq!(lessons_with_evidence, LESSONS.len());
        // every thread has its first and its later line, in that order of time
        let threads: Vec<Value> = text
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .filter(|v| v["$type"] == "truth" && v["object"] == "thread")
            .collect();
        assert_eq!(threads.len(), talk::THREADS.len());
        for t in &threads {
            let ev = t["evidence"].as_array().unwrap();
            assert!(ev.iter().all(Value::is_string), "{t}");
            assert!(ev[0].as_str() < ev[1].as_str(), "{t}");
        }
        // no template is left in any line, and no line is a noun swapped into a frame
        assert!(!text.contains("{n}") && !text.contains("{m}"));
        let peak = (0..24).max_by_key(|&h| hours[h]).unwrap();
        assert!((19..=22).contains(&peak), "peak at {peak}");
    }
}
