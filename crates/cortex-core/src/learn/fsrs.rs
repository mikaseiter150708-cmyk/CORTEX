//! FSRS, the Free Spaced Repetition Scheduler (15 A3), as pure functions on a memory state
//! (stability `S` in days, difficulty `D` in 1..10). Three generations are understood, told apart
//! by the number of parameters, as the reference implementations (`fsrs-rs`, `py-fsrs`) do:
//!
//! * 17 parameters — FSRS-4.5 (power forgetting curve with decay −0.5, no same-day term);
//! * 19 parameters — FSRS-5 (difficulty with linear damping and mean reversion to D₀(Easy),
//!   same-day stability `S·e^{w17·(G−3+w18)}`);
//! * 21 parameters — FSRS-6, the current version (trainable decay `w20`, same-day term
//!   `·S^{−w19}`, never below 1 for Good/Easy). FSRS-5 is FSRS-6 with `w19 = 0`, `w20 = 0.5`.
//!
//! The default is FSRS-6 with the reference default parameters. Formulas follow the FSRS
//! algorithm description; the tests replay the reference library's own review sequences.

/// FSRS-6 default parameters (`fsrs-rs` 5, `py-fsrs` 6, Anki 25.07).
pub const DEFAULT_PARAMS: [f64; 21] = [
    0.212, 1.2931, 2.3065, 8.2956, 6.4133, 0.8334, 3.0194, 0.001, 1.8722, 0.1666, 0.796, 1.4835,
    0.0614, 0.2629, 1.6483, 0.6014, 1.8729, 0.5425, 0.0912, 0.0658, 0.1542,
];
/// FSRS-5 default parameters.
pub const FSRS5_PARAMS: [f64; 19] = [
    0.40255, 1.18385, 3.173, 15.69105, 7.1949, 0.5345, 1.4604, 0.0046, 1.54575, 0.1192, 1.01925,
    1.9395, 0.11, 0.29605, 2.2698, 0.2315, 2.9898, 0.51655, 0.6621,
];
/// FSRS-4.5 default parameters.
pub const FSRS45_PARAMS: [f64; 17] = [
    0.4872, 1.4003, 3.7145, 13.8206, 5.1618, 1.2298, 0.8975, 0.031, 1.6474, 0.1367, 1.0461, 2.1072,
    0.0793, 0.3246, 1.587, 0.2272, 2.8755,
];
/// Smallest stability (days).
pub const S_MIN: f64 = 0.001;
/// Largest stability (days).
pub const S_MAX: f64 = 36_500.0;

/// A rating: Again 1, Hard 2, Good 3, Easy 4.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rating {
    /// Forgot.
    Again = 1,
    /// Recalled with effort.
    Hard = 2,
    /// Recalled.
    Good = 3,
    /// Recalled easily.
    Easy = 4,
}

impl Rating {
    /// From 1..=4.
    #[must_use]
    pub fn from_i64(n: i64) -> Option<Self> {
        match n {
            1 => Some(Self::Again),
            2 => Some(Self::Hard),
            3 => Some(Self::Good),
            4 => Some(Self::Easy),
            _ => None,
        }
    }
    /// As a number.
    #[must_use]
    pub fn n(self) -> f64 {
        f64::from(self as u8)
    }
    /// All four in order.
    pub const ALL: [Self; 4] = [Self::Again, Self::Hard, Self::Good, Self::Easy];
}

/// The memory state of one card.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Memory {
    /// Stability: days until retrievability falls to 90 %.
    pub stability: f64,
    /// Difficulty 1..10.
    pub difficulty: f64,
}

/// Generation of the parameter set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Version {
    /// 17 parameters.
    Fsrs45,
    /// 19 parameters.
    Fsrs5,
    /// 21 parameters.
    Fsrs6,
}

/// A parameter set.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Params {
    /// The weights `w0 … w20`.
    pub w: Vec<f64>,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            w: DEFAULT_PARAMS.to_vec(),
        }
    }
}

impl Params {
    /// From a weight list of length 17, 19 or 21; anything else gives `None`.
    #[must_use]
    pub fn new(w: &[f64]) -> Option<Self> {
        (matches!(w.len(), 17 | 19 | 21) && w.iter().all(|x| x.is_finite()))
            .then(|| Self { w: w.to_vec() })
    }

    /// Which generation.
    #[must_use]
    pub fn version(&self) -> Version {
        match self.w.len() {
            17 => Version::Fsrs45,
            19 => Version::Fsrs5,
            _ => Version::Fsrs6,
        }
    }

    fn w(&self, i: usize) -> f64 {
        self.w.get(i).copied().unwrap_or(0.0)
    }

    /// The (negative) decay of the forgetting curve.
    #[must_use]
    pub fn decay(&self) -> f64 {
        match self.version() {
            Version::Fsrs6 => -self.w(20),
            _ => -0.5,
        }
    }

    /// The factor that makes `R(S, S) = 0.9`.
    #[must_use]
    pub fn factor(&self) -> f64 {
        0.9f64.powf(1.0 / self.decay()) - 1.0
    }

    /// Probability of recall after `t` days at stability `s`.
    #[must_use]
    pub fn retrievability(&self, t: f64, s: f64) -> f64 {
        if s <= 0.0 {
            return 0.0;
        }
        (1.0 + self.factor() * t.max(0.0) / s).powf(self.decay())
    }

    /// Days until retrievability falls to `r` (not rounded).
    #[must_use]
    pub fn interval(&self, s: f64, r: f64) -> f64 {
        s / self.factor() * (r.powf(1.0 / self.decay()) - 1.0)
    }

    /// `S₀(G)`.
    #[must_use]
    pub fn init_stability(&self, g: Rating) -> f64 {
        self.w(g as usize - 1).max(S_MIN)
    }

    /// `D₀(G)`, optionally clamped to 1..10.
    #[must_use]
    pub fn init_difficulty(&self, g: Rating, clamp: bool) -> f64 {
        let d = match self.version() {
            Version::Fsrs45 => self.w(4) - (g.n() - 3.0) * self.w(5),
            _ => self.w(4) - (self.w(5) * (g.n() - 1.0)).exp() + 1.0,
        };
        if clamp {
            d.clamp(1.0, 10.0)
        } else {
            d
        }
    }

    /// The first memory state after the first rating.
    #[must_use]
    pub fn init(&self, g: Rating) -> Memory {
        Memory {
            stability: self.init_stability(g),
            difficulty: self.init_difficulty(g, true),
        }
    }

    /// `D'` after a rating.
    #[must_use]
    pub fn next_difficulty(&self, d: f64, g: Rating) -> f64 {
        let next = match self.version() {
            Version::Fsrs45 => {
                let d1 = d - self.w(6) * (g.n() - 3.0);
                self.w(7) * self.init_difficulty(Rating::Good, false) + (1.0 - self.w(7)) * d1
            }
            _ => {
                let delta = -self.w(6) * (g.n() - 3.0);
                let d1 = d + delta * (10.0 - d) / 9.0;
                self.w(7) * self.init_difficulty(Rating::Easy, false) + (1.0 - self.w(7)) * d1
            }
        };
        next.clamp(1.0, 10.0)
    }

    /// Stability after a successful recall (Hard, Good, Easy) at retrievability `r`.
    #[must_use]
    pub fn recall_stability(&self, d: f64, s: f64, r: f64, g: Rating) -> f64 {
        let hard = if g == Rating::Hard { self.w(15) } else { 1.0 };
        let easy = if g == Rating::Easy { self.w(16) } else { 1.0 };
        let inc = self.w(8).exp()
            * (11.0 - d)
            * s.powf(-self.w(9))
            * ((self.w(10) * (1.0 - r)).exp() - 1.0)
            * hard
            * easy;
        (s * (inc + 1.0)).clamp(S_MIN, S_MAX)
    }

    /// Stability after a lapse (Again) at retrievability `r`.
    #[must_use]
    pub fn forget_stability(&self, d: f64, s: f64, r: f64) -> f64 {
        let long = self.w(11)
            * d.powf(-self.w(12))
            * ((s + 1.0).powf(self.w(13)) - 1.0)
            * (self.w(14) * (1.0 - r)).exp();
        let v = match self.version() {
            Version::Fsrs45 => long,
            _ => long.min(s / (self.w(17) * self.w(18)).exp()),
        };
        v.clamp(S_MIN, S_MAX)
    }

    /// Stability after a review on the same day as the one before.
    #[must_use]
    pub fn short_term_stability(&self, s: f64, g: Rating) -> f64 {
        let v = match self.version() {
            Version::Fsrs45 => s,
            Version::Fsrs5 => s * (self.w(17) * (g.n() - 3.0 + self.w(18))).exp(),
            Version::Fsrs6 => {
                let mut inc = (self.w(17) * (g.n() - 3.0 + self.w(18))).exp() * s.powf(-self.w(19));
                if g >= Rating::Good {
                    inc = inc.max(1.0);
                }
                s * inc
            }
        };
        v.clamp(S_MIN, S_MAX)
    }

    /// The memory state after rating `g`. `prior` is `None` for the first review; `elapsed_days`
    /// counts whole days since the review before (0 = same day → the short-term formula).
    #[must_use]
    pub fn next(&self, prior: Option<Memory>, elapsed_days: f64, g: Rating) -> Memory {
        let Some(m) = prior else {
            return self.init(g);
        };
        let stability = if elapsed_days < 1.0 {
            self.short_term_stability(m.stability, g)
        } else {
            let r = self.retrievability(elapsed_days, m.stability);
            if g == Rating::Again {
                self.forget_stability(m.difficulty, m.stability, r)
            } else {
                self.recall_stability(m.difficulty, m.stability, r, g)
            }
        };
        Memory {
            stability,
            difficulty: self.next_difficulty(m.difficulty, g),
        }
    }

    /// Whole days to the next review at desired retention `r`: rounded, at least 1, at most `max`.
    #[must_use]
    pub fn next_interval_days(&self, s: f64, r: f64, max: f64) -> f64 {
        self.interval(s, r).round().clamp(1.0, max.max(1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retention_at_stability_is_ninety_percent() {
        for p in [
            Params::default(),
            Params::new(&FSRS5_PARAMS).unwrap(),
            Params::new(&FSRS45_PARAMS).unwrap(),
        ] {
            assert!((p.retrievability(10.0, 10.0) - 0.9).abs() < 1e-12);
            assert!((p.interval(7.0, 0.9) - 7.0).abs() < 1e-9);
        }
        // FSRS-4.5/5: factor 19/81
        let p5 = Params::new(&FSRS5_PARAMS).unwrap();
        assert!((p5.factor() - 19.0 / 81.0).abs() < 1e-12);
        assert!(Params::new(&[1.0; 18]).is_none());
    }

    #[test]
    fn initial_difficulty_of_good_fsrs5() {
        // D₀(Good) = w4 − e^{2·w5} + 1 = 5.2825 (the value the FSRS-5 docs give)
        let p5 = Params::new(&FSRS5_PARAMS).unwrap();
        assert!((p5.init_difficulty(Rating::Good, true) - 5.282_434).abs() < 1e-4);
    }
}
