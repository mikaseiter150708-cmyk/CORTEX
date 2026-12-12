//! The batching table of 05 §2.7 and what follows from it: how much goes into one call per step and
//! mode, how a long conversation is cut into windows, and how long to wait after a busy answer.

use super::mode::{Mode, Tier};

/// Limits of one step (§2.7) with its tier (§2.3) and its priority in the job graph (§1.1, 0 = highest).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepLimits {
    /// `jobs.type` of the step.
    pub step: &'static str,
    /// Model tier.
    pub tier: Tier,
    /// Priority in the job graph.
    pub priority: u8,
    /// Units per call in API mode.
    pub batch_api: u32,
    /// Units per call in local mode.
    pub batch_local: u32,
    /// Content tokens per call in API mode (window or material size); 0 when the table names none.
    pub content_api: u32,
    /// Content tokens per call in local mode.
    pub content_local: u32,
    /// Window overlap in tokens, API mode.
    pub overlap_api: u32,
    /// Window overlap in tokens, local mode.
    pub overlap_local: u32,
    /// Hard limit of input tokens of one call.
    pub max_input: u32,
    /// `max_tokens` of the answer.
    pub max_output: u32,
}

impl StepLimits {
    /// Units per call in a mode (0 in `no_ai`: no call at all).
    #[must_use]
    pub fn batch(&self, mode: Mode) -> u32 {
        match mode {
            Mode::Api => self.batch_api,
            Mode::Local => self.batch_local,
            Mode::NoAi => 0,
        }
    }

    /// Content tokens per call in a mode.
    #[must_use]
    pub fn content(&self, mode: Mode) -> u32 {
        match mode {
            Mode::Api => self.content_api,
            Mode::Local => self.content_local,
            Mode::NoAi => 0,
        }
    }

    /// Window overlap in a mode.
    #[must_use]
    pub fn overlap(&self, mode: Mode) -> u32 {
        match mode {
            Mode::Api => self.overlap_api,
            Mode::Local => self.overlap_local,
            Mode::NoAi => 0,
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "one argument per column of the table"
)]
const fn row(
    step: &'static str,
    tier: Tier,
    priority: u8,
    batch: (u32, u32),
    content: (u32, u32),
    overlap: (u32, u32),
    max_input: u32,
    max_output: u32,
) -> StepLimits {
    StepLimits {
        step,
        tier,
        priority,
        batch_api: batch.0,
        batch_local: batch.1,
        content_api: content.0,
        content_local: content.1,
        overlap_api: overlap.0,
        overlap_local: overlap.1,
        max_input,
        max_output,
    }
}

/// The table of §2.7, one row per step that calls a model.
pub const STEPS: [StepLimits; 10] = [
    row(
        "classify",
        Tier::Light,
        3,
        (40, 15),
        (300, 300),
        (0, 0),
        14_000,
        40 * 45,
    ),
    row(
        "extract_conv",
        Tier::Extract,
        4,
        (1, 1),
        (6_000, 3_000),
        (600, 300),
        8_000,
        3_000,
    ),
    row(
        "resolve_entities",
        Tier::Extract,
        4,
        (10, 4),
        (0, 0),
        (0, 0),
        4_000,
        800,
    ),
    row(
        "reconcile_facts",
        Tier::Extract,
        4,
        (8, 3),
        (0, 0),
        (0, 0),
        4_000,
        900,
    ),
    row(
        "detect_lessons",
        Tier::Extract,
        2,
        (1, 1),
        (0, 0),
        (0, 0),
        5_000,
        1_200,
    ),
    row(
        "merge_lessons",
        Tier::Extract,
        2,
        (8, 4),
        (0, 0),
        (0, 0),
        4_000,
        1_000,
    ),
    row(
        "extract_prefs_decisions",
        Tier::Extract,
        3,
        (1, 1),
        (6_000, 3_000),
        (0, 0),
        8_000,
        1_500,
    ),
    row(
        "extract_directions",
        Tier::Extract,
        5,
        (1, 1),
        (6_000, 3_000),
        (0, 0),
        8_000,
        1_500,
    ),
    row(
        "write_notes",
        Tier::Extract,
        7,
        (1, 1),
        (10_000, 5_000),
        (0, 0),
        14_000,
        2_500,
    ),
    row(
        "run_schema",
        Tier::Light,
        8,
        (50, 15),
        (200, 200),
        (0, 0),
        12_000,
        50 * 25,
    ),
];

/// Limits of a step, if it is one of the table.
#[must_use]
pub fn limits(step: &str) -> Option<&'static StepLimits> {
    STEPS.iter().find(|s| s.step == step)
}

/// Tokens of the running summary that every window after the first carries in front (`carry_summary`).
pub const CARRY_SUMMARY_TOKENS: usize = 300;

/// One window over the records of a conversation: records `start..end` (indexes), of which the first
/// `overlap` repeat the end of the previous window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    /// First record.
    pub start: usize,
    /// One past the last record.
    pub end: usize,
    /// Leading records that already were in the previous window.
    pub overlap: usize,
    /// Tokens of the window.
    pub tokens: usize,
    /// A single record larger than the window: cut it at the chunk borders of `chunks` before sending.
    pub oversize: bool,
}

/// Cut a conversation into windows of at most `max_tokens` (§2.7): only at record borders, each window
/// starting with up to `overlap_tokens` from the end of the one before. A record larger than a window
/// stands alone and is marked `oversize`.
#[must_use]
pub fn windows(record_tokens: &[usize], max_tokens: usize, overlap_tokens: usize) -> Vec<Window> {
    let mut out: Vec<Window> = Vec::new();
    let n = record_tokens.len();
    let mut i = 0;
    while i < n {
        // overlap: whole records from the end of the previous window, as many as fit the allowance
        let mut start = i;
        let mut tokens = 0;
        if let Some(prev) = out.last() {
            if !prev.oversize && record_tokens[i] <= max_tokens {
                while start > prev.start
                    && tokens + record_tokens[start - 1] <= overlap_tokens
                    && tokens + record_tokens[start - 1] + record_tokens[i] <= max_tokens
                {
                    start -= 1;
                    tokens += record_tokens[start];
                }
            }
        }
        let overlap = i - start;
        let mut end = i;
        while end < n && (end == i || tokens + record_tokens[end] <= max_tokens) {
            tokens += record_tokens[end];
            end += 1;
            if tokens > max_tokens {
                break;
            }
        }
        out.push(Window {
            start,
            end,
            overlap,
            tokens,
            oversize: tokens > max_tokens,
        });
        i = end;
    }
    out
}

/// Most attempts for a busy provider (429, 503, 529) before the job fails with the reason (§2.7).
pub const MAX_BUSY_ATTEMPTS: u32 = 6;

/// Wait before attempt `attempt + 1` after a busy answer: `min(60 s, 2^attempt · 1 s) · (0.5 + rand)`,
/// `rand` in `[0, 1)`; never shorter than the provider's `retry-after`.
#[must_use]
pub fn backoff_ms(attempt: u32, rand: f64, retry_after_s: Option<u64>) -> u64 {
    let base_s = 2u64.saturating_pow(attempt.min(16)).min(60);
    let jitter = 0.5 + rand.clamp(0.0, 1.0);
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "at most 90 000 ms, never negative"
    )]
    let ms = (base_s as f64 * 1000.0 * jitter).round() as u64;
    ms.max(retry_after_s.unwrap_or(0).saturating_mul(1000))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_of_2_7() {
        let c = limits("classify").unwrap();
        assert_eq!(
            (
                c.batch(Mode::Api),
                c.batch(Mode::Local),
                c.batch(Mode::NoAi)
            ),
            (40, 15, 0)
        );
        assert_eq!(
            (c.max_input, c.max_output, c.tier),
            (14_000, 1_800, Tier::Light)
        );
        let e = limits("extract_conv").unwrap();
        assert_eq!((e.content(Mode::Api), e.overlap(Mode::Api)), (6_000, 600));
        assert_eq!(
            (e.content(Mode::Local), e.overlap(Mode::Local)),
            (3_000, 300)
        );
        assert_eq!((e.max_input, e.max_output), (8_000, 3_000));
        let l = limits("detect_lessons").unwrap();
        assert_eq!((l.priority, l.max_input, l.max_output), (2, 5_000, 1_200));
        assert_eq!(limits("run_schema").unwrap().max_output, 1_250);
        assert_eq!(limits("write_notes").unwrap().content(Mode::Local), 5_000);
        assert!(limits("embed").is_none());
        // every window fits its call together with the carried summary
        for s in &STEPS {
            assert!(
                s.content_api as usize + CARRY_SUMMARY_TOKENS <= s.max_input as usize
                    || s.batch_api > 1
            );
        }
    }

    #[test]
    fn windows_cut_at_record_borders_with_overlap() {
        // ten records of 100 tokens, windows of 350, overlap 100
        let w = windows(&[100; 10], 350, 100);
        assert_eq!(
            w.iter()
                .map(|x| (x.start, x.end, x.overlap, x.tokens))
                .collect::<Vec<_>>(),
            [
                (0, 3, 0, 300),
                (2, 5, 1, 300),
                (4, 7, 1, 300),
                (6, 9, 1, 300),
                (8, 10, 1, 200)
            ]
        );
        assert!(w.iter().all(|x| !x.oversize && x.tokens <= 350));
        // everything is covered, in order
        assert_eq!(w.last().unwrap().end, 10);
        // short conversation: one window
        assert_eq!(windows(&[10, 20, 30], 6_000, 600).len(), 1);
        assert!(
            windows(&[], 100, 10).is_empty(),
            "{:?}",
            windows(&[], 100, 10)
        );
        // no overlap wanted
        let w = windows(&[100; 4], 200, 0);
        assert_eq!(
            w.iter().map(|x| (x.start, x.end)).collect::<Vec<_>>(),
            [(0, 2), (2, 4)]
        );
    }

    #[test]
    fn a_record_larger_than_the_window_stands_alone() {
        let w = windows(&[100, 900, 100, 100], 300, 100);
        assert_eq!(
            w.iter()
                .map(|x| (x.start, x.end, x.oversize))
                .collect::<Vec<_>>(),
            [(0, 1, false), (1, 2, true), (2, 4, false)]
        );
        assert_eq!(w[1].overlap, 0);
        assert_eq!(w[2].overlap, 0);
    }

    #[test]
    fn backoff_formula() {
        // min(60, 2^attempt) * (0.5 + rand)
        let table = [
            (0, 0.0, None, 500),
            (0, 0.5, None, 1_000),
            (1, 0.5, None, 2_000),
            (3, 0.25, None, 6_000),
            (5, 0.5, None, 32_000),
            (6, 0.5, None, 60_000),
            (9, 0.999, None, 89_940),
            (0, 0.5, Some(7), 7_000),
            (5, 0.5, Some(7), 32_000),
        ];
        for (attempt, rand, after, want) in table {
            assert_eq!(backoff_ms(attempt, rand, after), want, "attempt {attempt}");
        }
        assert_eq!(MAX_BUSY_ATTEMPTS, 6);
    }
}
