//! The card state machine of 15 A3: New → Learning → Review → Relearning, learning steps, the day
//! change at the rollover hour (default 04:00 local), FSRS (default) or SM-2 (Anki classic) for
//! the review intervals, the leech rule, fuzz, and the interval previews over the four buttons.
//!
//! Everything here is pure: a card's scheduling fields in, the next ones out. Storage lives in
//! [`super::store`].

use super::fsrs::{Memory, Params, Rating};
use serde::{Deserialize, Serialize};

/// Milliseconds per minute / day.
const MIN_MS: i64 = 60_000;
const DAY_MS: i64 = 86_400_000;

/// Queue state of a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// Never studied.
    New,
    /// In the learning steps.
    Learning,
    /// Graduated, scheduled in days.
    Review,
    /// Lapsed, in the relearning steps.
    Relearning,
}

impl State {
    /// Database word.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Learning => "learning",
            Self::Review => "review",
            Self::Relearning => "relearning",
        }
    }
    /// From the database word.
    #[must_use]
    pub fn parse(s: &str) -> Self {
        match s {
            "learning" => Self::Learning,
            "review" => Self::Review,
            "relearning" => Self::Relearning,
            _ => Self::New,
        }
    }
}

/// Which algorithm schedules reviews.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Algo {
    /// FSRS (default).
    #[default]
    Fsrs,
    /// SM-2, Anki's classic scheduler.
    Sm2,
}

/// Options of a deck (stored in `decks.config_json`; FSRS parameters and retention in
/// `fsrs_params`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Learning steps in minutes (default 1, 10).
    pub learn_steps: Vec<f64>,
    /// Relearning steps in minutes (default 10).
    pub relearn_steps: Vec<f64>,
    /// New cards per day (default 20).
    pub new_per_day: i64,
    /// Reviews per day (default 200).
    pub reviews_per_day: i64,
    /// SM-2: first interval after graduating (days).
    pub graduating_ivl: f64,
    /// SM-2: interval after Easy on a new card (days).
    pub easy_ivl: f64,
    /// SM-2: starting ease.
    pub starting_ease: f64,
    /// SM-2: easy bonus.
    pub easy_bonus: f64,
    /// SM-2: hard multiplier.
    pub hard_mult: f64,
    /// SM-2: interval modifier.
    pub ivl_modifier: f64,
    /// SM-2: new interval after a lapse, as a share of the old one.
    pub lapse_mult: f64,
    /// Smallest review interval (days).
    pub min_ivl: f64,
    /// Largest review interval (days).
    pub max_ivl: f64,
    /// Lapses that make a card a leech (default 8).
    pub leech_threshold: i64,
    /// Bury the siblings of a studied card until the next day.
    pub bury_siblings: bool,
    /// Spread review intervals a little, as Anki does (deterministic per card and review).
    pub fuzz: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            learn_steps: vec![1.0, 10.0],
            relearn_steps: vec![10.0],
            new_per_day: 20,
            reviews_per_day: 200,
            graduating_ivl: 1.0,
            easy_ivl: 4.0,
            starting_ease: 2.5,
            easy_bonus: 1.3,
            hard_mult: 1.2,
            ivl_modifier: 1.0,
            lapse_mult: 0.0,
            min_ivl: 1.0,
            max_ivl: 36_500.0,
            leech_threshold: 8,
            bury_siblings: true,
            fuzz: true,
        }
    }
}

/// The scheduler a card is answered with: algorithm, FSRS parameters and desired retention.
#[derive(Debug, Clone, PartialEq)]
pub struct Scheduler {
    /// FSRS or SM-2.
    pub algo: Algo,
    /// FSRS weights.
    pub params: Params,
    /// Desired retention 0.70–0.97 (default 0.9).
    pub retention: f64,
    /// Deck options.
    pub config: Config,
}

impl Default for Scheduler {
    fn default() -> Self {
        Self {
            algo: Algo::Fsrs,
            params: Params::default(),
            retention: 0.9,
            config: Config::default(),
        }
    }
}

/// Local days with the day change at `rollover` o'clock (default 4): a day runs from 04:00 to
/// 04:00, so a card due "tomorrow" is not shown at 23:00 (15 test 7).
#[derive(Debug, Clone)]
pub struct Days {
    /// Time zone of the Mac.
    pub tz: jiff::tz::TimeZone,
    /// Hour of the day change, 0..=23.
    pub rollover: i8,
}

impl Days {
    /// Days in `tz` with the day change at `rollover`.
    #[must_use]
    pub fn new(tz: jiff::tz::TimeZone, rollover: i8) -> Self {
        Self {
            tz,
            rollover: rollover.clamp(0, 23),
        }
    }

    /// The day number (days since 1970-01-01, local, shifted by the rollover) of a moment.
    #[must_use]
    pub fn day_of(&self, ms: i64) -> i64 {
        let Ok(ts) = jiff::Timestamp::from_millisecond(ms) else {
            return ms.div_euclid(DAY_MS);
        };
        let dt = self.tz.to_datetime(ts);
        let shifted = dt
            .checked_sub(jiff::Span::new().hours(i64::from(self.rollover)))
            .unwrap_or(dt);
        let d = shifted.date();
        days_from_civil(
            i64::from(d.year()),
            i64::from(d.month()),
            i64::from(d.day()),
        )
    }

    /// The moment day `day` begins (its local rollover hour).
    #[must_use]
    pub fn start_of(&self, day: i64) -> i64 {
        let (y, m, d) = civil_from_days(day);
        let made = i16::try_from(y)
            .ok()
            .and_then(|y| jiff::civil::Date::new(y, m, d).ok())
            .and_then(|date| {
                date.at(self.rollover, 0, 0, 0)
                    .to_zoned_datetime(self.tz.clone())
                    .ok()
            });
        made.map_or(day * DAY_MS + i64::from(self.rollover) * 3_600_000, |z| {
            z.timestamp().as_millisecond()
        })
    }
}

/// Days since 1970-01-01 of a civil date (Howard Hinnant's algorithm).
#[must_use]
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The civil date of a day number.
#[must_use]
pub fn civil_from_days(z: i64) -> (i64, i8, i8) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (
        y,
        i8::try_from(m).unwrap_or(1),
        i8::try_from(d).unwrap_or(1),
    )
}

/// The scheduling fields of a card (the columns of `cards`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CardState {
    /// Queue state.
    pub state: State,
    /// When it falls due (UTC ms); review cards fall due at the start of their day.
    pub due_at: Option<i64>,
    /// Position in the (re)learning steps.
    pub step: i64,
    /// FSRS stability (days); also kept up to date under SM-2 so the brain can show it.
    pub stability: Option<f64>,
    /// FSRS difficulty.
    pub difficulty: Option<f64>,
    /// Current interval (days).
    pub interval_days: f64,
    /// SM-2 ease.
    pub ease: Option<f64>,
    /// Reviews so far.
    pub reps: i64,
    /// Lapses so far.
    pub lapses: i64,
    /// Last review.
    pub last_review_at: Option<i64>,
    /// Marked as a leech.
    pub leech: bool,
}

impl Default for CardState {
    fn default() -> Self {
        Self {
            state: State::New,
            due_at: None,
            step: 0,
            stability: None,
            difficulty: None,
            interval_days: 0.0,
            ease: None,
            reps: 0,
            lapses: 0,
            last_review_at: None,
            leech: false,
        }
    }
}

impl CardState {
    /// The FSRS memory, if the card has one.
    #[must_use]
    pub fn memory(&self) -> Option<Memory> {
        match (self.stability, self.difficulty) {
            (Some(s), Some(d)) => Some(Memory {
                stability: s,
                difficulty: d,
            }),
            _ => None,
        }
    }
}

/// What answering does.
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    /// The card afterwards.
    pub next: CardState,
    /// Days until the next review (0 inside the steps).
    pub scheduled_days: f64,
    /// Days since the review before.
    pub elapsed_days: f64,
    /// This answer made the card a leech.
    pub became_leech: bool,
}

/// Days between the last review and `now`, in whole local days.
fn elapsed(card: &CardState, now: i64, days: &Days) -> Option<i64> {
    card.last_review_at
        .map(|l| (days.day_of(now) - days.day_of(l)).max(0))
}

/// Learning-step delay in ms for a rating at `step` of `steps` (Again/Hard/Good), or `None` when
/// the card graduates.
fn step_delay(steps: &[f64], step: i64, g: Rating) -> Option<(i64, i64)> {
    let len = i64::try_from(steps.len()).unwrap_or(0);
    let at = |i: i64| -> f64 {
        usize::try_from(i)
            .ok()
            .and_then(|i| steps.get(i))
            .copied()
            .unwrap_or(1.0)
    };
    #[allow(clippy::cast_possible_truncation, reason = "minutes to ms")]
    let ms = |m: f64| (m * 60_000.0).round() as i64;
    if len == 0 {
        return None;
    }
    match g {
        Rating::Again => Some((0, ms(at(0)))),
        Rating::Hard => {
            let step = step.min(len - 1);
            let m = if step == 0 && len == 1 {
                at(0) * 1.5
            } else if step == 0 {
                f64::midpoint(at(0), at(1))
            } else {
                at(step)
            };
            Some((step, ms(m)))
        }
        Rating::Good => {
            if step + 1 >= len {
                None
            } else {
                Some((step + 1, ms(at(step + 1))))
            }
        }
        Rating::Easy => None,
    }
}

/// A deterministic number in [0, 1) from a card's seed and its review count (fuzz).
fn unit(seed: u64, reps: i64) -> f64 {
    let mut x = seed ^ u64::from_ne_bytes(reps.to_ne_bytes()).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    #[allow(clippy::cast_precision_loss, reason = "53 bits")]
    let u = (x >> 11) as f64 / (1u64 << 53) as f64;
    u
}

/// Anki's fuzz: intervals of 2.5 days or more move by up to ±15 % (short) to ±5 % (long).
fn fuzz(ivl: f64, seed: u64, reps: i64, cfg: &Config) -> f64 {
    if !cfg.fuzz || ivl < 2.5 {
        return ivl;
    }
    let mut delta = 1.0;
    for (lo, hi, f) in [(2.5, 7.0, 0.15), (7.0, 20.0, 0.1), (20.0, f64::MAX, 0.05)] {
        delta += f * (ivl.min(hi) - lo).max(0.0);
    }
    let lo = (ivl - delta).round().max(2.0);
    let hi = (ivl + delta).round();
    (lo + (unit(seed, reps) * (hi - lo + 1.0)).floor())
        .min(hi)
        .clamp(cfg.min_ivl.max(1.0), cfg.max_ivl)
}

impl Scheduler {
    /// The FSRS memory after rating `g` (kept under SM-2 too, for the brain's colouring).
    fn memory_after(&self, card: &CardState, ela: Option<i64>, g: Rating) -> Memory {
        #[allow(clippy::cast_precision_loss, reason = "days")]
        let e = ela.unwrap_or(0) as f64;
        self.params
            .next(card.memory().filter(|_| card.state != State::New), e, g)
    }

    /// FSRS review intervals for Hard, Good, Easy from the memory each would give, ordered as Anki
    /// orders them (hard ≤ good < easy).
    fn fsrs_intervals(&self, card: &CardState, ela: Option<i64>) -> [f64; 3] {
        let cfg = &self.config;
        let ivl = |g: Rating| {
            let m = self.memory_after(card, ela, g);
            self.params
                .next_interval_days(m.stability, self.retention, cfg.max_ivl)
                .max(cfg.min_ivl)
        };
        let mut hard = ivl(Rating::Hard);
        let mut good = ivl(Rating::Good);
        let mut easy = ivl(Rating::Easy);
        if card.state == State::Review {
            hard = hard.min(good);
            good = good.max(hard + 1.0);
            easy = easy.max(good + 1.0);
        } else {
            easy = easy.max(good);
        }
        [hard, good, easy]
    }

    /// SM-2 review intervals for Hard, Good, Easy of a review card `days_late` days after its due day.
    fn sm2_intervals(&self, card: &CardState, days_late: f64) -> [f64; 3] {
        let cfg = &self.config;
        let ivl = card.interval_days.max(1.0);
        let ease = card.ease.unwrap_or(cfg.starting_ease);
        let clamp = |x: f64| x.round().clamp(cfg.min_ivl.max(1.0), cfg.max_ivl);
        let hard_min = if cfg.hard_mult > 1.0 { ivl + 1.0 } else { 0.0 };
        let hard = clamp((ivl * cfg.hard_mult * cfg.ivl_modifier).max(hard_min));
        let good = clamp(((ivl + days_late / 2.0) * ease * cfg.ivl_modifier).max(hard + 1.0));
        let easy =
            clamp(((ivl + days_late) * ease * cfg.easy_bonus * cfg.ivl_modifier).max(good + 1.0));
        [hard, good, easy]
    }

    /// Answer `card` with `g` at `now`. `seed` makes the fuzz repeatable (the card id's hash).
    #[must_use]
    #[allow(clippy::too_many_lines, reason = "one state machine")]
    pub fn answer(&self, card: &CardState, g: Rating, now: i64, days: &Days, seed: u64) -> Answer {
        let cfg = &self.config;
        let ela = elapsed(card, now, days);
        let today = days.day_of(now);
        let mut next = card.clone();
        next.reps += 1;
        next.last_review_at = Some(now);
        let memory = self.memory_after(card, ela, g);
        next.stability = Some(memory.stability);
        next.difficulty = Some(memory.difficulty);
        let mut became_leech = false;
        // a review interval in whole days, fuzzed, due at the start of that day
        let to_review = |next: &mut CardState, ivl: f64| {
            let ivl = fuzz(ivl, seed, card.reps, cfg);
            next.state = State::Review;
            next.step = 0;
            next.interval_days = ivl;
            #[allow(clippy::cast_possible_truncation, reason = "days")]
            let d = ivl.round() as i64;
            next.due_at = Some(days.start_of(today + d));
            ivl
        };
        let scheduled = match card.state {
            State::New | State::Learning => {
                let steps = &cfg.learn_steps;
                let step = if card.state == State::New {
                    0
                } else {
                    card.step
                };
                match step_delay(steps, step, g) {
                    Some((s, delay)) => {
                        next.state = State::Learning;
                        next.step = s;
                        next.due_at = Some(now + delay);
                        0.0
                    }
                    None => {
                        if self.algo == Algo::Sm2 {
                            next.ease = Some(cfg.starting_ease);
                        }
                        let ivl = match (self.algo, g) {
                            (Algo::Sm2, Rating::Easy) => cfg.easy_ivl,
                            (Algo::Sm2, _) => cfg.graduating_ivl,
                            (Algo::Fsrs, Rating::Easy) => self.fsrs_intervals(card, ela)[2],
                            (Algo::Fsrs, _) => self.fsrs_intervals(card, ela)[1],
                        };
                        to_review(&mut next, ivl)
                    }
                }
            }
            State::Review => {
                if g == Rating::Again {
                    next.lapses += 1;
                    if let Some(e) = card.ease {
                        next.ease = Some((e - 0.2).max(1.3));
                    }
                    let t = cfg.leech_threshold.max(1);
                    if next.lapses >= t && (next.lapses - t) % (t / 2).max(1) == 0 {
                        next.leech = true;
                        became_leech = true;
                    }
                    // the interval after relearning: SM-2 keeps a share, FSRS takes it from S
                    next.interval_days = match self.algo {
                        Algo::Sm2 => (card.interval_days * cfg.lapse_mult)
                            .round()
                            .clamp(cfg.min_ivl.max(1.0), cfg.max_ivl),
                        Algo::Fsrs => self
                            .params
                            .next_interval_days(memory.stability, self.retention, cfg.max_ivl)
                            .max(cfg.min_ivl),
                    };
                    match step_delay(&cfg.relearn_steps, 0, Rating::Again) {
                        Some((s, delay)) => {
                            next.state = State::Relearning;
                            next.step = s;
                            next.due_at = Some(now + delay);
                            0.0
                        }
                        None => {
                            let i = next.interval_days;
                            to_review(&mut next, i)
                        }
                    }
                } else {
                    let due_day = card.due_at.map_or(today, |d| days.day_of(d));
                    #[allow(clippy::cast_precision_loss, reason = "days")]
                    let late = (today - due_day).max(0) as f64;
                    let [hard, good, easy] = match self.algo {
                        Algo::Fsrs => self.fsrs_intervals(card, ela),
                        Algo::Sm2 => self.sm2_intervals(card, late),
                    };
                    if self.algo == Algo::Sm2 {
                        let e = card.ease.unwrap_or(cfg.starting_ease);
                        next.ease = Some(match g {
                            Rating::Hard => (e - 0.15).max(1.3),
                            Rating::Easy => e + 0.15,
                            _ => e,
                        });
                    }
                    let ivl = match g {
                        Rating::Hard => hard,
                        Rating::Easy => easy,
                        _ => good,
                    };
                    to_review(&mut next, ivl)
                }
            }
            State::Relearning => match step_delay(&cfg.relearn_steps, card.step, g) {
                Some((s, delay)) => {
                    next.state = State::Relearning;
                    next.step = s;
                    next.due_at = Some(now + delay);
                    0.0
                }
                None => {
                    let ivl = match self.algo {
                        Algo::Sm2 => {
                            card.interval_days.max(1.0) + if g == Rating::Easy { 1.0 } else { 0.0 }
                        }
                        Algo::Fsrs => {
                            let [_, good, easy] = self.fsrs_intervals(card, ela);
                            if g == Rating::Easy {
                                easy
                            } else {
                                good
                            }
                        }
                    };
                    to_review(&mut next, ivl)
                }
            },
        };
        #[allow(clippy::cast_precision_loss, reason = "days")]
        let elapsed_days = ela.unwrap_or(0) as f64;
        Answer {
            next,
            scheduled_days: scheduled,
            elapsed_days,
            became_leech,
        }
    }

    /// The four next intervals as the buttons show them (`<1m`, `10m`, `3d`, `1.2mo` …).
    #[must_use]
    pub fn preview(&self, card: &CardState, now: i64, days: &Days, seed: u64) -> [String; 4] {
        Rating::ALL.map(|g| {
            let a = self.answer(card, g, now, days, seed);
            let due = a.next.due_at.unwrap_or(now);
            #[allow(clippy::cast_precision_loss, reason = "ms of a day and of a step")]
            let ms = if a.next.state == State::Review {
                a.next.interval_days * DAY_MS as f64
            } else {
                (due - now) as f64
            };
            span_text(ms)
        })
    }
}

/// `45s`, `10m`, `3h`, `4d`, `1.5mo`, `2.1y`.
#[must_use]
pub fn span_text(ms: f64) -> String {
    let s = ms / 1000.0;
    #[allow(clippy::cast_precision_loss, reason = "constants")]
    let (min, hour, day) = (MIN_MS as f64 / 1000.0, 3600.0, DAY_MS as f64 / 1000.0);
    if s < min {
        format!("{}s", s.round().max(1.0))
    } else if s < hour {
        format!("{}m", (s / min).round())
    } else if s < day {
        format!("{}h", (s / hour).round())
    } else if s < 30.0 * day {
        format!("{}d", (s / day).round())
    } else if s < 365.0 * day {
        format!("{:.1}mo", s / (30.0 * day))
    } else {
        format!("{:.1}y", s / (365.0 * day))
    }
}

/// A stable seed for a card id (FNV-1a).
#[must_use]
pub fn seed_of(id: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in id.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}
