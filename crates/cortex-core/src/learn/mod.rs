//! Learn (`spec/15_lernen_notebooks.md` Part A): spaced repetition of Anki class inside the record.
//!
//! * [`fsrs`] — FSRS-4.5/5/6 memory model (default FSRS-6), [`sched`] — the card state machine with
//!   learning steps, the 04:00 day change, SM-2 as an alternative, leeches and fuzz;
//!   [`optimize`] — FSRS parameters fitted to the person's own reviews (from 1,000 reviews).
//! * [`template`] — Anki template syntax, cloze (nested), Image Occlusion; [`store`] — decks, note
//!   types, card notes, cards, the study queue, answer/undo, bury/suspend/flag, filtered decks and
//!   cram; [`search`] — Anki search syntax; [`media`] — images and sounds of cards.
//! * [`suggest`] — cards made from the record (notes, lessons, highlights, entities), only ever as
//!   proposals with evidence quote, quality rules and duplicate check.
//! * [`stats`] — today, forecast, calendar, intervals, retention per deck, the plain-text answer and
//!   the knowledge stability of the brain's points.
//! * [`apkg`] — `.apkg`/`.colpkg` import (schema 11) and `.apkg` export; [`csv`] — CSV/TSV import;
//!   [`ankiconnect`] — the AnkiConnect-compatible local API.

#![allow(
    clippy::single_match_else,
    clippy::many_single_char_names,
    clippy::similar_names,
    reason = "scheduler and checksum formulas keep the short names of their specifications (S, D, R, G, w)"
)]

pub mod ankiconnect;
pub mod apkg;
pub mod csv;
pub mod fsrs;
pub mod media;
pub mod optimize;
pub mod phrase;
pub mod sched;
pub mod search;
mod sha1;
pub mod stats;
pub mod store;
pub mod suggest;
pub mod template;

pub use fsrs::Rating;
pub use sched::{Algo, CardState, Config, Days, Scheduler, State};

use crate::Result;
use rusqlite::Connection;

/// Setting: hour of the day change (default 4).
pub const ROLLOVER_SETTING: &str = "learn.rollover_hour";
/// Setting: make cards from lessons ("learn my lessons", default off).
pub const LESSONS_SETTING: &str = "learn.lessons_to_cards";

/// Now and the local days, as every Learn function needs them.
#[derive(Debug, Clone)]
pub struct Env {
    /// Now, UTC ms.
    pub now: i64,
    /// Local days with the rollover.
    pub days: Days,
}

impl Env {
    /// Now in `tz`, with the rollover hour of the settings (default 04:00).
    pub fn load(conn: &Connection, now: i64, tz: &jiff::tz::TimeZone) -> Result<Self> {
        let hour = crate::db::get_setting(conn, ROLLOVER_SETTING)?
            .and_then(|v| v.as_i64())
            .and_then(|h| i8::try_from(h).ok())
            .unwrap_or(4);
        Ok(Self::new(now, Days::new(tz.clone(), hour)))
    }

    /// From parts.
    #[must_use]
    pub fn new(now: i64, days: Days) -> Self {
        Self { now, days }
    }

    /// Today's day number.
    #[must_use]
    pub fn today(&self) -> i64 {
        self.days.day_of(self.now)
    }

    /// When today began (its rollover).
    #[must_use]
    pub fn today_start(&self) -> i64 {
        self.days.start_of(self.today())
    }

    /// When tomorrow begins: review cards due before it are due today.
    #[must_use]
    pub fn tomorrow_start(&self) -> i64 {
        self.days.start_of(self.today() + 1)
    }
}

/// Clamp a count to i64.
pub(crate) fn int(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// `Error::Invalid` with a message.
pub(crate) fn invalid(m: impl Into<String>) -> crate::Error {
    crate::Error::Invalid(m.into())
}
