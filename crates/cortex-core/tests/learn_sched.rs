//! Learn scheduling (spec/15 A3): FSRS against the reference library's review sequences (15 test
//! 5), SM-2 against hand-computed cases, the 04:00 day change (test 7) and the leech rule (test 8).
#![allow(clippy::unwrap_used, clippy::float_cmp, reason = "tests")]

use cortex_core::learn::fsrs::{Memory, Params, Rating, FSRS5_PARAMS};
use cortex_core::learn::sched::{Algo, CardState, Config, Days, Scheduler, State};

const DAY: i64 = 86_400;

/// The review loop of `py-fsrs` (`Scheduler(enable_fuzzing=False)`, learning steps 1 and 10
/// minutes, relearning step 10 minutes, retention 0.9): each review happens when the card falls
/// due, and the interval is `(due - last_review).days`. Its test `test_review_card` rates
/// Good ×6, Again ×2, Good ×5.
fn py_fsrs_replay(p: &Params, ratings: &[Rating]) -> Vec<i64> {
    #[derive(PartialEq)]
    enum St {
        Learning,
        Review,
        Relearning,
    }
    let (learn, relearn) = ([60, 600], [600]);
    let mut st = St::Learning;
    let mut step = 0usize;
    let mut mem: Option<Memory> = None;
    let mut last: Option<i64> = None;
    let mut t: i64 = 1_669_725_000; // 2022-11-29 12:30 UTC
    let mut out = Vec::new();
    for &g in ratings {
        let since = last.map(|l| (t - l).div_euclid(DAY));
        #[allow(clippy::cast_precision_loss, reason = "days")]
        let m = match (mem, since) {
            (None, _) => p.init(g),
            (Some(m), Some(d)) if d < 1 => Memory {
                stability: p.short_term_stability(m.stability, g),
                difficulty: p.next_difficulty(m.difficulty, g),
            },
            (Some(m), d) => p.next(Some(m), d.unwrap_or(0) as f64, g),
        };
        mem = Some(m);
        let days = |s: f64| -> i64 {
            #[allow(clippy::cast_possible_truncation, reason = "days")]
            let d = p.next_interval_days(s, 0.9, 36_500.0) as i64;
            d * DAY
        };
        let ivl = match st {
            St::Learning | St::Relearning => {
                let steps: &[i64] = if st == St::Learning { &learn } else { &relearn };
                match g {
                    Rating::Again => {
                        step = 0;
                        steps[0]
                    }
                    Rating::Hard => {
                        if step == 0 && steps.len() == 1 {
                            steps[0] * 3 / 2
                        } else if step == 0 {
                            i64::midpoint(steps[0], steps[1])
                        } else {
                            steps[step]
                        }
                    }
                    Rating::Good if step + 1 < steps.len() => {
                        step += 1;
                        steps[step]
                    }
                    _ => {
                        st = St::Review;
                        days(m.stability)
                    }
                }
            }
            St::Review => {
                if g == Rating::Again {
                    st = St::Relearning;
                    step = 0;
                    relearn[0]
                } else {
                    days(m.stability)
                }
            }
        };
        last = Some(t);
        out.push(ivl.div_euclid(DAY));
        t += ivl;
    }
    out
}

fn reference_ratings() -> Vec<Rating> {
    use Rating::{Again, Good};
    vec![
        Good, Good, Good, Good, Good, Good, Again, Again, Good, Good, Good, Good, Good,
    ]
}

#[test]
fn fsrs6_matches_the_reference_library() {
    // py-fsrs 6 `test_review_card` (FSRS-6 default parameters)
    let got = py_fsrs_replay(&Params::default(), &reference_ratings());
    assert_eq!(got, vec![0, 2, 11, 46, 163, 498, 0, 0, 2, 4, 7, 12, 21]);
}

#[test]
fn fsrs5_is_fsrs6_with_fixed_decay_and_no_short_term_exponent() {
    // FSRS-5 (19 weights) equals FSRS-6 with w19 = 0 and w20 = 0.5 over a whole history
    let five = Params::new(&FSRS5_PARAMS).unwrap();
    let mut w = FSRS5_PARAMS.to_vec();
    w.extend([0.0, 0.5]);
    let six = Params::new(&w).unwrap();
    assert!((five.factor() - six.factor()).abs() < 1e-15);
    let a = py_fsrs_replay(&five, &reference_ratings());
    let b = py_fsrs_replay(&six, &reference_ratings());
    assert_eq!(a, b);
    assert_eq!(
        &a[..3],
        &[0, 4, 14],
        "S0(Good) = 3.173, same-day ×e^(w17·w18) = 4.47"
    );
}

#[test]
fn fsrs6_first_states_by_hand() {
    // S₀ = w0..w3; D₀(G) = w4 − e^{w5(G−1)} + 1, clamped
    let p = Params::default();
    let m = p.init(Rating::Good);
    assert_eq!(m.stability, 2.3065);
    assert!((m.difficulty - (6.4133 - (0.8334f64 * 2.0).exp() + 1.0)).abs() < 1e-12);
    assert_eq!(p.init(Rating::Easy).difficulty, 1.0, "clamped at 1");
    // same-day Good: S·e^{w17(0+w18)}·S^{−w19}
    let s = p.short_term_stability(2.3065, Rating::Good);
    // FSRS-6 never lets Good shrink stability on the same day: max(SInc, 1)
    let inc = (0.5425f64 * 0.0912).exp() * 2.3065f64.powf(-0.0658);
    assert!(inc < 1.0);
    let want = 2.3065 * inc.max(1.0);
    assert!((s - want).abs() < 1e-12, "{s} {want}");
    // retrievability falls to 90 % after S days
    assert!((p.retrievability(s, s) - 0.9).abs() < 1e-12);
}

fn utc_days() -> Days {
    Days::new(jiff::tz::TimeZone::UTC, 4)
}

fn sm2() -> Scheduler {
    Scheduler {
        algo: Algo::Sm2,
        config: Config {
            fuzz: false,
            ..Config::default()
        },
        ..Scheduler::default()
    }
}

const T0: i64 = 1_767_268_800_000; // 2026-01-01 12:00 UTC

#[test]
fn sm2_hand_computed() {
    let s = sm2();
    let days = utc_days();
    let seed = 7;
    // new card: Good → step 2 (10 min), Good → graduates with 1 day, ease 2.5
    let a = s.answer(&CardState::default(), Rating::Good, T0, &days, seed);
    assert_eq!(a.next.state, State::Learning);
    assert_eq!(a.next.due_at, Some(T0 + 600_000));
    let b = s.answer(&a.next, Rating::Good, T0 + 600_000, &days, seed);
    assert_eq!(b.next.state, State::Review);
    assert_eq!(b.next.interval_days, 1.0);
    assert_eq!(b.next.ease, Some(2.5));
    // due at the start (04:00) of the next day
    assert_eq!(b.next.due_at, Some(days.start_of(days.day_of(T0) + 1)));
    // on time, Good: 1 × 2.5 = 2.5 → 3 (rounded); Hard: 1 × 1.2 → at least ivl + 1 = 2; Easy: 1 × 2.5 × 1.3 = 3.25 → max(3, good + 1 = 4) = 4
    let on_time = b.next.due_at.unwrap() + 3_600_000;
    let good = s.answer(&b.next, Rating::Good, on_time, &days, seed);
    assert_eq!(good.next.interval_days, 3.0);
    let hard = s.answer(&b.next, Rating::Hard, on_time, &days, seed);
    assert_eq!(hard.next.interval_days, 2.0);
    assert_eq!(hard.next.ease, Some(2.35));
    let easy = s.answer(&b.next, Rating::Easy, on_time, &days, seed);
    assert_eq!(easy.next.interval_days, 4.0);
    assert_eq!(easy.next.ease, Some(2.65));
    // ivl 10, ease 2.5, 4 days late, Good: (10 + 4/2) × 2.5 = 30; Easy: (10 + 4) × 2.5 × 1.3 = 45.5 → 46
    let card = CardState {
        state: State::Review,
        interval_days: 10.0,
        ease: Some(2.5),
        due_at: Some(days.start_of(days.day_of(T0))),
        last_review_at: Some(T0 - 10 * 86_400_000),
        reps: 5,
        ..CardState::default()
    };
    let late = T0 + 4 * 86_400_000;
    assert_eq!(
        s.answer(&card, Rating::Good, late, &days, seed)
            .next
            .interval_days,
        30.0
    );
    assert_eq!(
        s.answer(&card, Rating::Easy, late, &days, seed)
            .next
            .interval_days,
        46.0
    );
    // lapse: ease − 0.2, relearning step 10 min, then back with max(1, 10 × 0) = 1 day
    let lapse = s.answer(&card, Rating::Again, late, &days, seed);
    assert_eq!(lapse.next.state, State::Relearning);
    assert_eq!(lapse.next.ease, Some(2.3));
    assert_eq!(lapse.next.lapses, 1);
    let back = s.answer(&lapse.next, Rating::Good, late + 600_000, &days, seed);
    assert_eq!(back.next.state, State::Review);
    assert_eq!(back.next.interval_days, 1.0);
}

#[test]
fn day_change_at_four() {
    // a card due "tomorrow" is not due at 23:00 today, but is at 04:00 tomorrow (15 test 7)
    let tz = jiff::tz::TimeZone::get("Europe/Zurich").unwrap();
    let days = Days::new(tz.clone(), 4);
    let at = |s: &str| -> i64 {
        jiff::civil::DateTime::strptime("%Y-%m-%d %H:%M", s)
            .unwrap()
            .to_zoned_datetime(tz.clone())
            .unwrap()
            .timestamp()
            .as_millisecond()
    };
    let morning = at("2026-03-10 09:00");
    // a learning card at its last step graduates with one day (SM-2 graduating interval)
    let s = sm2();
    let card = CardState {
        state: State::Learning,
        step: 1,
        last_review_at: Some(morning - 600_000),
        reps: 1,
        ..CardState::default()
    };
    let a = s.answer(&card, Rating::Good, morning, &days, 1);
    let due = a.next.due_at.unwrap();
    assert_eq!(due, at("2026-03-11 04:00"));
    let tomorrow_start = days.start_of(days.day_of(at("2026-03-10 23:00")) + 1);
    assert!(due >= tomorrow_start, "not due at 23:00");
    assert_eq!(
        days.day_of(at("2026-03-11 03:59")),
        days.day_of(at("2026-03-10 23:00"))
    );
    assert_eq!(
        days.day_of(at("2026-03-11 04:00")),
        days.day_of(at("2026-03-10 23:00")) + 1
    );
}

#[test]
fn leech_after_eight_lapses() {
    let s = sm2();
    let days = utc_days();
    let mut c = CardState {
        state: State::Review,
        interval_days: 5.0,
        ease: Some(2.5),
        reps: 10,
        ..CardState::default()
    };
    let mut now = T0;
    for i in 1..=8 {
        c.due_at = Some(days.start_of(days.day_of(now)));
        let a = s.answer(&c, Rating::Again, now, &days, 3);
        assert_eq!(a.became_leech, i == 8, "lapse {i}");
        // relearn, then back to review
        let b = s.answer(&a.next, Rating::Good, now + 600_000, &days, 3);
        c = b.next;
        now += 2 * 86_400_000;
    }
    assert!(c.leech);
    assert_eq!(c.lapses, 8);
}

#[test]
fn fsrs_intervals_are_ordered_and_previewed() {
    let s = Scheduler::default();
    let days = utc_days();
    let card = CardState {
        state: State::Review,
        stability: Some(20.0),
        difficulty: Some(5.0),
        interval_days: 20.0,
        due_at: Some(T0),
        last_review_at: Some(T0 - 20 * 86_400_000),
        reps: 4,
        ..CardState::default()
    };
    let ivl: Vec<f64> = Rating::ALL[1..]
        .iter()
        .map(|g| s.answer(&card, *g, T0, &days, 9).next.interval_days)
        .collect();
    assert!(ivl[0] <= ivl[1] && ivl[1] < ivl[2], "{ivl:?}");
    let p = s.preview(&CardState::default(), T0, &days, 9);
    assert_eq!(p[0], "1m");
    assert_eq!(p[1], "6m");
    assert_eq!(p[2], "10m");
}
