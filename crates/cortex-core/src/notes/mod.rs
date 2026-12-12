//! Notes written by the system and kept up to date (05 §12, stage 3.9; job J10 `write_notes`).
//!
//! A system note is not free prose: it is an ordered list of sections with statements, and under
//! every statement what was actually said — a record and the position of the quoted words in it
//! (`note_statements`, `note_statement_evidence`). `notes.body_md` and the Markdown file in the
//! vault are rendered from those tables. A statement without evidence is not written.
//!
//! * [`material`] — when a note arises and for which target (§12.1), and what is known about it.
//! * [`build`] — the No-AI note: the fixed structure filled from the stored objects (§12.8).
//! * [`model`] — the way through a language model: schema `note.v3`, prompt `note_write.v3`,
//!   validation (§12.5–§12.7). Only through `llm::call`.
//! * [`store`] — a new version, only changed statements rewritten; what a person wrote is never
//!   overwritten (§12.8).
//! * [`render`] — the fixed structure as Markdown (§12.3).
//! * [`vault`] — each note as a file with frontmatter; a change made outside comes back as a sealed
//!   human version (03 §11.7, §22).
//! * [`job`] — the job `write_notes`.

pub mod build;
pub mod job;
pub mod material;
pub mod model;
pub mod render;
pub mod store;
pub mod text;
pub mod vault;

pub use job::{enqueue, run_job, Deps};

/// Who derives (`derivation_runs.agent`, `note_versions.actor`).
pub const AGENT: &str = concat!("cortex.notes@", env!("CARGO_PKG_VERSION"));
/// `jobs.type` and `derivation_runs.step`.
pub const STEP: &str = "write_notes";
/// Queue priority of the job: below classification (25) and lessons (28) — J10 has priority 7 of
/// the job graph (05 §1.1), the lowest of the steps built so far.
pub const PRIORITY: i64 = 15;
/// `prompt_version` of a run that built its notes without a model.
pub const EXTRACTIVE_VERSION: &str = "note_extractive.v1";
/// The line under the status line, word for word (05 §12.3).
pub const NOTICE: &str = "This is the model's view of your record, not your own words. Every line below cites what was actually said.";

/// `notes.note_kind` of a system note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// A whole area (a space).
    AreaHub,
    /// A project.
    Project,
    /// A person, tool, company …
    Entity,
    /// A cluster without an entity (found in the sleep step; not built yet).
    Topic,
}

impl Kind {
    /// Value of `notes.note_kind`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::AreaHub => "area_hub",
            Kind::Project => "project",
            Kind::Entity => "entity",
            Kind::Topic => "topic",
        }
    }

    /// Kind of a stored value.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "area_hub" => Some(Kind::AreaHub),
            "project" => Some(Kind::Project),
            "entity" => Some(Kind::Entity),
            "topic" => Some(Kind::Topic),
            _ => None,
        }
    }

    /// The section that says what the subject is: `WHAT IT IS` for an area, `SUMMARY` otherwise.
    #[must_use]
    pub fn head(self) -> Section {
        if self == Kind::AreaHub {
            Section::WhatItIs
        } else {
            Section::Summary
        }
    }
}

/// What a note is about.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Target {
    /// Kind of the note.
    pub kind: Kind,
    /// Id of the space, project or entity.
    pub id: String,
}

impl Target {
    /// Value of `notes.target_type`: `space`, `project`, `entity`, `cluster`.
    #[must_use]
    pub fn target_type(&self) -> &'static str {
        match self.kind {
            Kind::AreaHub => "space",
            Kind::Project => "project",
            Kind::Entity => "entity",
            Kind::Topic => "cluster",
        }
    }

    /// A target from its stored type and id.
    #[must_use]
    pub fn from_parts(target_type: &str, id: &str) -> Option<Self> {
        let kind = match target_type {
            "space" => Kind::AreaHub,
            "project" => Kind::Project,
            "entity" => Kind::Entity,
            _ => return None,
        };
        Some(Self {
            kind,
            id: id.to_string(),
        })
    }

    /// `type:id`, the order of a job's units.
    #[must_use]
    pub fn key(&self) -> String {
        format!("{}:{}", self.target_type(), self.id)
    }
}

/// The sections of a note, in their fixed order (05 §12.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Section {
    /// Area hub: what the area is.
    WhatItIs,
    /// Project, entity, topic: two to four statements.
    Summary,
    /// The latest known state.
    WhereItStands,
    /// Decisions.
    Decisions,
    /// Unanswered questions, unfinished work.
    Open,
    /// Lessons.
    Lessons,
    /// What was tried and dropped.
    DeadEnds,
    /// Milestones.
    Timeline,
}

impl Section {
    /// All sections in their order.
    pub const ALL: [Section; 8] = [
        Section::WhatItIs,
        Section::Summary,
        Section::WhereItStands,
        Section::Decisions,
        Section::Open,
        Section::Lessons,
        Section::DeadEnds,
        Section::Timeline,
    ];

    /// The heading, as stored in `note_statements.section`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Section::WhatItIs => "WHAT IT IS",
            Section::Summary => "SUMMARY",
            Section::WhereItStands => "WHERE IT STANDS",
            Section::Decisions => "DECISIONS",
            Section::Open => "OPEN",
            Section::Lessons => "LESSONS",
            Section::DeadEnds => "DEAD ENDS",
            Section::Timeline => "TIMELINE",
        }
    }

    /// Section of a heading.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }

    /// Must a statement here quote a record word for word? (`LESSONS`, `DECISIONS`, `DEAD ENDS` may
    /// point to the object instead, which has its own evidence; `TIMELINE` likewise.)
    #[must_use]
    pub fn needs_quote(self) -> bool {
        matches!(
            self,
            Section::WhatItIs | Section::Summary | Section::WhereItStands | Section::Open
        )
    }
}

/// What stands under a statement.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Evidence {
    /// Words of a record: character offsets `[start, end)` in `records.text`.
    Quote {
        /// `rec_…`
        record_id: String,
        /// First character.
        start: usize,
        /// One past the last character.
        end: usize,
    },
    /// A derived object with evidence of its own (`fact`, `decision`, `lesson`, `dead_end`,
    /// `direction`).
    Object {
        /// Type of the object.
        object_type: String,
        /// Its id.
        object_id: String,
    },
}

/// A statement of a note to be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Statement {
    /// Its section.
    pub section: Section,
    /// The statement, at most 280 characters.
    pub text: String,
    /// One to three pieces of evidence.
    pub evidence: Vec<Evidence>,
    /// The stored statement this one continues (a model's `existing_id`, translated).
    pub existing: Option<String>,
}

/// A note as a run wants it: the input of [`store::apply`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    /// Title.
    pub title: String,
    /// `active`, `quiet`, `dormant`, `done`, `abandoned`.
    pub status_word: String,
    /// Statements in the order of the note.
    pub statements: Vec<Statement>,
    /// `true`: the draft is the whole note (a rebuild) — stored statements it does not contain are
    /// retired. `false`: an update — only the statements named in `retire` are.
    pub whole: bool,
    /// Stored statements a model said are no longer true, with its reason.
    pub retire: Vec<(String, String)>,
}
