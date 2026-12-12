//! The tutorial's demo record (08 §5.17 "Tutorial lädt die eingebaute Demo-Akte in einem
//! abgetrennten Modus … echte Akte unberührt").
//!
//! `POST /api/tutorial {on: true}` opens a second record in `<record>/tutorial/` (made on first use
//! from the built-in demo corpus generator, `cortex_demo`, 1,500 entries from March 2026 on) and
//! points the service's database and folder at it ([`crate::state::State::db`], `home`) until
//! `{on: false}`. Every page and door then sees the demo record; the person's record is not read and
//! not written while the tutorial runs. Every start builds the demo record afresh, so each run of
//! the six steps begins from the same state.
//!
//! What the six steps need is put in once: the thesis entries of spring 2026 come with the corpus;
//! one entry says "4,000" (step 4 corrects it to 400); two folders hold the same project and are the
//! ones the window points at (`ui.focus_folders`, step 5 "these two folders"); the thesis project
//! has a note written by the note writer (No AI, 05 §12.8) and newer entries since, so it is stale
//! (step 6).

use cortex_core::clock::Clock;
use cortex_core::Record;
use rusqlite::params;
use serde_json::json;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// Entries of the demo record.
pub const RECORDS: usize = 1_500;
/// Conversations of the demo record.
const CONVERSATIONS: usize = 60;
/// The label the page shows (08 §5.17).
pub const LABEL: &str = "TUTORIAL · DEMO CORPUS";

/// The tutorial part of the service's state.
///
/// Every start begins from a fresh demo record (critic round 2: a second run showed the versions an
/// earlier run left, six of them under step 4's entry). The record of the run before is retired, not
/// freed: a page or a job may still hold a `&Db` that `State::db` handed out while it ran, so it stays
/// valid (idle readers closed, caches shrunk) until the service ends; one per tutorial start.
#[derive(Default)]
pub struct Tutorial {
    record: Mutex<Option<&'static Record>>,
    on: AtomicBool,
    building: Mutex<()>,
}

impl Tutorial {
    /// The demo record while the tutorial runs.
    pub fn active(&self) -> Option<&Record> {
        if self.on.load(Ordering::Acquire) {
            *self
                .record
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        } else {
            None
        }
    }

    /// Whether the tutorial runs.
    pub fn is_on(&self) -> bool {
        self.active().is_some()
    }

    /// Builds a fresh demo record in `<real_home>/tutorial/` (the one of an earlier run is removed
    /// first) and switches to it.
    pub fn start(
        &self,
        real_home: &Path,
        keys: &cortex_core::keys::KeySource,
        clock: &dyn Clock,
    ) -> cortex_core::Result<()> {
        let _one = self
            .building
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.on.store(false, Ordering::Release);
        let before = self
            .record
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(old) = before {
            old.db.close_idle_readers();
            old.db.shrink_memory();
        }
        let mut folder = real_home.join(FOLDER);
        // only ever the demo record's own folder inside the record folder
        if folder.parent() == Some(real_home) && folder.is_dir() {
            if let Err(e) = std::fs::remove_dir_all(&folder) {
                // Windows (D-104) does not delete a file that is open, and the earlier run's
                // database stays open for the life of the service: this run takes a folder of
                // its own; the old ones go at a later start, once nothing holds them
                if !cfg!(windows) {
                    return Err(e.into());
                }
                folder = real_home.join(format!("{FOLDER}-{}", clock.now_ms()));
            }
        }
        if cfg!(windows) {
            for e in std::fs::read_dir(real_home).into_iter().flatten().flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                let old = name
                    .strip_prefix(FOLDER)
                    .and_then(|r| r.strip_prefix('-'))
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
                if old && e.path() != folder {
                    let _ = std::fs::remove_dir_all(e.path());
                }
            }
        }
        let rec = Record::open(Some(&folder), keys, clock)?;
        seed(&rec, clock)?;
        let rec: &'static Record = Box::leak(Box::new(rec));
        *self
            .record
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(rec);
        self.on.store(true, Ordering::Release);
        Ok(())
    }

    /// Back to the person's record.
    pub fn stop(&self) {
        self.on.store(false, Ordering::Release);
    }
}

/// The demo record's folder inside the person's record folder.
pub const FOLDER: &str = "tutorial";

/// Fills an empty demo record: the generated corpus and what the six steps need.
fn seed(rec: &Record, clock: &dyn Clock) -> cortex_core::Result<()> {
    let n: i64 = rec
        .db
        .reader()?
        .query_row("SELECT count(*) FROM records", [], |r| r.get(0))?;
    if n > 0 {
        return Ok(());
    }
    let corpus = cortex_demo::generate(&cortex_demo::Config {
        records: RECORDS,
        conversations: CONVERSATIONS,
        ..cortex_demo::Config::default()
    })
    .map_err(|e| cortex_core::Error::Invalid(format!("demo corpus: {e}")))?;
    let file = rec.home.root().join("corpus.ndjson");
    std::fs::write(&file, &corpus.bytes)?;
    let installed = cortex_core::ingest::demo::install(&rec.db, clock, &file, usize::MAX);
    let _ = std::fs::remove_file(&file);
    installed?;
    fixtures(rec, clock)
}

fn fixtures(rec: &Record, clock: &dyn Clock) -> cortex_core::Result<()> {
    use cortex_core::ingest::{store_batch, Capture, NormConversation, NormMessage};
    let now = clock.now_ms();
    let mut w = rec.db.writer();
    let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    // step 4: an entry with a wrong number
    let ledger = cortex_core::ledger::Ledger::load(&tx, clock)?;
    // the demo corpus's own quick-capture source: one "Quick capture" in the Brain, not two
    let src = cortex_core::record::ensure_source(
        &tx,
        "quick_capture",
        "Demo · quick_capture",
        Some("demo:quick_capture"),
        now,
    )?;
    let st = store_batch(
        &tx,
        &ledger,
        &src,
        "quick_capture",
        "capture",
        &NormConversation {
            external_id: "tutorial-print-run".into(),
            title: Some("Print run".into()),
            ..NormConversation::default()
        },
        &[NormMessage {
            external_id: "tutorial-4000".into(),
            speaker: "user".into(),
            author: "human".into(),
            text: "The first print run of the chapbook is 4,000 copies.".into(),
            ..NormMessage::default()
        }],
        Capture::Live,
    )?;
    let newest = st.ids.first().cloned();
    // the entry step 4 opens in the inspector before the sentence is sent
    cortex_core::db::set_setting(&tx, "tutorial.correct_entry", &json!(newest), now)?;
    // steps 1 and 3: the person's own words about the thesis last spring (the generated corpus has
    // the thesis from June on), imported with their dates — step 1 lights them, step 3 finds the first
    let day = |m: i8, d: i8| -> Option<i64> {
        jiff::civil::date(2026, m, d)
            .at(10, 0, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .ok()
            .map(|z| z.timestamp().as_millisecond())
    };
    let spring: Vec<NormMessage> = [
        ((3, 4), "First idea for the thesis: people trust a memory more when they can see where it came from."),
        ((3, 12), "Thesis outline: memory, provenance, trust. Three chapters, then the interview study."),
        ((3, 25), "Asked Priya whether the thesis can use interviews instead of a survey. She said yes."),
        ((4, 9), "The literature review of the thesis is longer than the method chapter. That has to flip."),
        ((4, 22), "Ran the first two interviews for the thesis today; both checked the source before trusting a note."),
        ((5, 6), "The thesis needs one clear research question by the end of May."),
        ((5, 20), "Sent the draft of the thesis method chapter to Priya."),
        ((5, 29), "Thesis: the interview data is coded. Twelve people, four patterns."),
    ]
    .iter()
    .enumerate()
    .map(|(i, ((m, d), t))| NormMessage {
        external_id: format!("tutorial-spring-{i}"),
        speaker: "user".into(),
        author: "human".into(),
        claimed_at_ms: day(*m, *d),
        text: (*t).into(),
        ..NormMessage::default()
    })
    .collect();
    store_batch(
        &tx,
        &ledger,
        &src,
        "quick_capture",
        "capture",
        &NormConversation {
            external_id: "tutorial-thesis-spring".into(),
            title: Some("Thesis notes".into()),
            ..NormConversation::default()
        },
        &spring,
        cortex_core::ingest::Capture::Import,
    )?;
    // step 5: two folders that hold the same project, the ones the window points at
    let thesis: Vec<String> = {
        let mut q = tx.prepare(
            "SELECT id FROM records WHERE text LIKE '%thesis%' OR text LIKE '%Memory and Machines%' ORDER BY created_at LIMIT 40",
        )?;
        let v = q.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
        v
    };
    let mut folders = Vec::new();
    for (name, part) in [
        ("Thesis", &thesis[..thesis.len() / 2]),
        ("Memory and Machines", &thesis[thesis.len() / 2..]),
    ] {
        let id = cortex_core::ids::new_id("fld");
        tx.execute(
            "INSERT INTO folders(id, name, origin, entry_count, created_by, created_at, updated_at) VALUES (?1, ?2, 'ai', ?3, 'system:tutorial', ?4, ?4)",
            params![id, name, i64::try_from(part.len()).unwrap_or(0), now],
        )?;
        for r in part {
            tx.execute(
                "INSERT OR IGNORE INTO folder_membership(folder_id, object_type, object_id, is_primary, created_by, created_at) VALUES (?1, 'record', ?2, 1, 'system:tutorial', ?3)",
                params![id, r, now],
            )?;
        }
        folders.push(id);
    }
    cortex_core::db::set_setting(&tx, "ui.focus_folders", &json!(folders), now)?;
    tx.commit()?;
    drop(w);
    stale_note(rec, clock)
}

/// Step 6: the note of the thesis project as the note writer builds it (No AI, 05 §12.8), then six
/// newer entries of the project, so the note has fallen behind its material (`new_mentions ≥ 5`).
fn stale_note(rec: &Record, clock: &dyn Clock) -> cortex_core::Result<()> {
    use cortex_core::ingest::{store_batch, Capture, NormConversation, NormMessage};
    // the corpus files only code projects under a project; the thesis is writing, so the demo
    // record gets its project here: the conversations that talk about it
    let now = clock.now_ms();
    let project = cortex_core::ids::new_id("prj");
    {
        let w = rec.db.writer();
        w.execute(
            "INSERT INTO projects(id, name, slug, status, created_by, created_at) VALUES (?1, 'Thesis: Memory and Machines', 'thesis', 'active', 'system:tutorial', ?2)",
            params![project, now],
        )?;
        let n = w.execute(
            "UPDATE conversations SET project_id = ?1 WHERE project_id IS NULL AND id IN \
               (SELECT r.conversation_id FROM records r WHERE r.text LIKE '%thesis%' OR r.text LIKE '%Memory and Machines%')",
            [&project],
        )?;
        if n == 0 {
            return Ok(());
        }
    }
    let job = {
        let w = rec.db.writer();
        let id = cortex_core::jobs::enqueue(
            &w,
            cortex_core::notes::STEP,
            &json!({"targets": [{"type": "project", "id": project}]}),
            cortex_core::notes::PRIORITY,
            None,
            now,
        )?;
        w.execute(
            "UPDATE jobs SET status = 'running', lease_owner = 'tutorial', lease_until = ?2 WHERE id = ?1",
            params![id, now + 600_000],
        )?;
        id
    };
    let tok = cortex_core::ingest::chunk::Cl100k::new()?;
    cortex_core::notes::run_job(&rec.db, clock, &job, &cortex_core::notes::Deps::no_ai(&tok))?;
    let mut w = rec.db.writer();
    // built a day ago; what follows is newer
    w.execute(
        "UPDATE notes SET built_at = ?2, updated_at = ?2 WHERE target_type = 'project' AND target_id = ?1",
        params![project, now - 86_400_000],
    )?;
    let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let ledger = cortex_core::ledger::Ledger::load(&tx, clock)?;
    // the demo corpus's own quick-capture source: one "Quick capture" in the Brain, not two
    let src = cortex_core::record::ensure_source(
        &tx,
        "quick_capture",
        "Demo · quick_capture",
        Some("demo:quick_capture"),
        now,
    )?;
    let lines = [
        "The method chapter of the thesis is done; the interview data now has its own section.",
        "Priya wants the literature review of the thesis cut to twelve pages.",
        "Thesis: the research question now asks whether people trust a memory they can trace.",
        "I moved the thesis abstract to the end; it is easier to write once the chapters stand.",
        "The citation style of the thesis is settled: author-year, no footnotes.",
        "Next for the thesis: the interview data chapter, then the conclusion.",
    ];
    let msgs: Vec<NormMessage> = lines
        .iter()
        .enumerate()
        .map(|(i, t)| NormMessage {
            external_id: format!("tutorial-thesis-{i}"),
            speaker: "user".into(),
            author: "human".into(),
            text: (*t).into(),
            ..NormMessage::default()
        })
        .collect();
    let st = store_batch(
        &tx,
        &ledger,
        &src,
        "quick_capture",
        "capture",
        &NormConversation {
            external_id: "tutorial-thesis-news".into(),
            title: Some("Thesis, this week".into()),
            ..NormConversation::default()
        },
        &msgs,
        Capture::Live,
    )?;
    // the new conversation belongs to the thesis project
    for id in &st.ids {
        tx.execute(
            "UPDATE conversations SET project_id = ?1 WHERE id = (SELECT conversation_id FROM records WHERE id = ?2)",
            params![project, id],
        )?;
    }
    tx.execute(
        "UPDATE notes SET stale = 1 WHERE target_type = 'project' AND target_id = ?1",
        [&project],
    )?;
    tx.commit()?;
    Ok(())
}
