//! The importers behind one entry (04 §1.2, §13): recognise what a path is, and bring it in through the
//! shared pipeline. A dropped file, ZIP or folder is sniffed by every importer; a confidence of 0.9 or
//! more imports without a question, 0.5–0.9 is a question for the person, below that it is not offered.
//!
//! Parsers only produce the intermediate model; storing (dedupe, redaction, seal, ledger) is
//! `store_batch`, the same for every source.
//!
//! An export can be far larger than memory (20 §2: a 1 GB export may cost the service 200 MB).
//! Importers of such sources also have a streaming form ([`ParseEach`]): it hands one
//! conversation at a time to the store loop ([`Storing`]), which writes it and lets it go before
//! the next one is read.
use super::{
    antigravity, capacities, chatgpt_export, claude_export, codex_cli, csv, cursor, day_one, docx,
    gemini_cli, gemini_takeout, heptabase, image, kindle, logseq, markdown, mem, mymind, notion,
    obsidian, pdf, pocket, readwise, reflect, roam, tana, text, things, todoist, versions, web,
    windsurf, Capture, Parsed, Sniff, Stats,
};
use crate::clock::Clock;
use crate::db::Db;
use crate::ledger::Ledger;
use crate::{record, Error, Result};
use rusqlite::OptionalExtension as _;
use std::collections::HashSet;
use std::path::Path;

/// From this confidence on a source is imported without asking.
pub const AUTO: f32 = 0.9;
/// Below this a detection is not offered at all.
pub const ASK: f32 = 0.5;

/// The streaming form of an importer's `parse`: the same conversations in the same order, handed
/// to the callback one at a time and released before the next one is read. Whatever makes the
/// input unusable as a whole is reported before the callback is called for the first time. An
/// error of the callback stops the parser and comes back from it.
pub type ParseEach = fn(&Path, &mut dyn FnMut(Parsed) -> Result<()>) -> Result<()>;

/// One importer: its kind (`sources.kind`), parser version and the functions of the contract.
pub struct Importer {
    /// `sources.kind`.
    pub kind: &'static str,
    /// Goes to `records.meta.pv`.
    pub parser_version: u32,
    /// Recognise a candidate by content.
    pub sniff: fn(&Sniff) -> Option<f32>,
    /// Parse into the intermediate model, everything at once.
    pub parse: fn(&Path) -> Result<Vec<Parsed>>,
    /// Parse one conversation at a time, for sources that can be larger than memory. Imports use
    /// it when it is there.
    pub parse_each: Option<ParseEach>,
}

/// Every importer that takes a path. (Claude Code is watched live and has its own runner in `run`.)
#[must_use]
pub fn importers() -> &'static [Importer] {
    macro_rules! imp {
        ($m:ident) => {
            Importer {
                kind: $m::KIND,
                parser_version: $m::PARSER_VERSION,
                sniff: $m::sniff,
                parse: $m::parse,
                parse_each: None,
            }
        };
        ($m:ident, each) => {
            Importer {
                kind: $m::KIND,
                parser_version: $m::PARSER_VERSION,
                sniff: $m::sniff,
                parse: $m::parse,
                parse_each: Some($m::parse_each),
            }
        };
    }
    static ALL: [Importer; 31] = [
        imp!(codex_cli),
        imp!(gemini_cli),
        imp!(antigravity),
        imp!(cursor),
        imp!(windsurf),
        imp!(claude_export, each),
        imp!(chatgpt_export, each),
        imp!(gemini_takeout, each),
        imp!(obsidian),
        imp!(markdown),
        imp!(docx),
        imp!(pdf),
        imp!(image),
        imp!(csv),
        imp!(text),
        imp!(web),
        // the comparison tools of 02 §1 (D-079)
        imp!(notion),
        imp!(tana),
        imp!(capacities),
        imp!(logseq),
        imp!(roam),
        imp!(heptabase),
        imp!(mem),
        imp!(reflect),
        imp!(mymind),
        imp!(kindle),
        imp!(readwise),
        imp!(pocket),
        imp!(todoist),
        imp!(things),
        imp!(day_one),
    ];
    &ALL
}

/// What a path looks like to one importer.
#[derive(Debug, Clone, PartialEq)]
pub struct Detection {
    /// `sources.kind`.
    pub kind: &'static str,
    /// 0..1.
    pub confidence: f32,
}

/// All importers that recognise `path` with at least [`ASK`], best first.
pub fn detect(path: &Path) -> Result<Vec<Detection>> {
    let s = Sniff::of(path)?;
    let mut out: Vec<Detection> = importers()
        .iter()
        .filter_map(|i| {
            (i.sniff)(&s).map(|c| Detection {
                kind: i.kind,
                confidence: c,
            })
        })
        .filter(|d| d.confidence >= ASK)
        .collect();
    out.sort_by(|a, b| b.confidence.total_cmp(&a.confidence));
    Ok(out)
}

/// The one kind a path is recognised as with at least [`AUTO`], clearly ahead of the rest.
/// Unknown (`E_FORMAT_UNKNOWN`) and undecided (`E_FORMAT_AMBIGUOUS`, with the candidates) are errors:
/// the caller asks the person.
pub fn sure_kind(path: &Path) -> Result<&'static str> {
    let found = detect(path)?;
    match found.as_slice() {
        [best, rest @ ..]
            if best.confidence >= AUTO && rest.iter().all(|d| d.confidence < AUTO) =>
        {
            Ok(best.kind)
        }
        [] => Err(Error::Invalid(
            "E_FORMAT_UNKNOWN: no importer recognises this".into(),
        )),
        _ => {
            let names: Vec<&str> = found.iter().map(|d| d.kind).collect();
            Err(Error::Invalid(if let [one] = names.as_slice() {
                format!("E_FORMAT_AMBIGUOUS: looks like {one}, but not surely enough to take it unasked")
            } else {
                format!("E_FORMAT_AMBIGUOUS: could be {}", names.join(", "))
            }))
        }
    }
}

/// Result of one import.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct ImportReport {
    /// The kind it was imported as.
    pub kind: String,
    /// Conversations (or documents) the parser produced.
    pub conversations: u64,
    /// Conversations without any message (skipped).
    pub empty: u64,
    /// Conversations that were already in the record before this import.
    pub known: u64,
    /// Conversations this import brought in for the first time.
    pub new_conversations: u64,
    /// Known conversations in which something was new, changed or gone.
    pub changed_conversations: u64,
    /// At least half of the conversations were known: a newer copy of an earlier export (04 §6.4).
    pub re_export: bool,
    /// Messages of the record that this export does not contain any more (kept, only marked).
    pub absent_messages: u64,
    /// Whole conversations a newer copy does not contain any more (kept, only marked).
    pub absent_conversations: u64,
    /// Counters of the pipeline.
    pub stats: Stats,
}

/// Import `path`. With `kind = None` the path must be recognised by exactly one importer with at least
/// [`AUTO`] ahead of the rest; otherwise the caller has to ask the person and pass the kind.
pub fn import_path(
    db: &Db,
    clock: &dyn Clock,
    path: &Path,
    kind: Option<&str>,
) -> Result<ImportReport> {
    import_path_job(db, clock, path, kind, None)
}

/// [`import_path`] for a job: its id goes into the layers of `conversation_versions` and into the
/// notes on what a newer export does not contain any more.
pub fn import_path_job(
    db: &Db,
    clock: &dyn Clock,
    path: &Path,
    kind: Option<&str>,
    job_id: Option<&str>,
) -> Result<ImportReport> {
    let kind: &str = if let Some(k) = kind {
        k
    } else {
        sure_kind(path)?
    };
    let imp = importers()
        .iter()
        .find(|i| i.kind == kind)
        .ok_or_else(|| Error::Invalid(format!("E_FORMAT_UNKNOWN: no importer for {kind}")))?;
    let label: String = {
        let r = db.reader()?;
        r.query_row(
            "SELECT label FROM source_kinds WHERE kind = ?1",
            [kind],
            |x| x.get(0),
        )
        .optional()?
        .ok_or_else(|| Error::Invalid(format!("unknown source kind {kind}")))?
    };
    // the source row is made when the parser has something to store, not before: an input that
    // cannot be read leaves no trace
    let source = || -> Result<String> {
        let w = db.writer();
        record::ensure_source(
            &w,
            kind,
            &label,
            Some(&path.to_string_lossy()),
            clock.now_ms(),
        )
    };
    let Some(each) = imp.parse_each else {
        let parsed = (imp.parse)(path)?;
        return store_parsed(db, clock, &source()?, kind, parsed, job_id);
    };
    let mut storing: Option<Storing<'_>> = None;
    each(path, &mut |p| {
        if storing.is_none() {
            storing = Some(Storing::new(db, clock, &source()?, kind, job_id)?);
        }
        storing.as_mut().map_or(Ok(()), |st| st.push(p))
    })?;
    match storing {
        Some(st) => st.finish(),
        None => Storing::new(db, clock, &source()?, kind, job_id)?.finish(),
    }
}

/// Bring what a parser produced into the record through the shared pipeline: one transaction per
/// conversation (a crash loses at most the one in flight), the parser version on every record, and
/// the dated layer of this import for every conversation (04 §6.4). The one store loop for every
/// path import, whoever parsed.
pub fn store_parsed(
    db: &Db,
    clock: &dyn Clock,
    source_id: &str,
    kind: &str,
    parsed: Vec<Parsed>,
    job_id: Option<&str>,
) -> Result<ImportReport> {
    let mut storing = Storing::new(db, clock, source_id, kind, job_id)?;
    for p in parsed {
        storing.push(p)?;
    }
    storing.finish()
}

/// The store loop of one import, fed one conversation at a time ([`Storing::push`]) and closed
/// with [`Storing::finish`]. Nothing of a conversation is kept after it is written except what a
/// newer copy of an export is recognised by: its key and the time of its newest message.
pub struct Storing<'a> {
    db: &'a Db,
    clock: &'a dyn Clock,
    source_id: String,
    kind: String,
    family: String,
    job_id: Option<String>,
    /// Parser version of the kind, for `records.meta.pv`.
    pv: Option<u32>,
    report: ImportReport,
    /// Keys of the conversations this import brought (04 §6.4: what a newer copy still contains).
    keys: HashSet<String>,
    /// Time of the newest message of the whole import.
    export_latest: Option<i64>,
}

impl<'a> Storing<'a> {
    /// Start the store loop of an import of `kind` into the source `source_id`.
    pub fn new(
        db: &'a Db,
        clock: &'a dyn Clock,
        source_id: &str,
        kind: &str,
        job_id: Option<&str>,
    ) -> Result<Self> {
        let family: String = {
            let r = db.reader()?;
            r.query_row(
                "SELECT family FROM source_kinds WHERE kind = ?1",
                [kind],
                |x| x.get(0),
            )
            .optional()?
            .ok_or_else(|| Error::Invalid(format!("unknown source kind {kind}")))?
        };
        let pv = importers()
            .iter()
            .find(|i| i.kind == kind)
            .map(|i| i.parser_version);
        Ok(Storing {
            db,
            clock,
            source_id: source_id.to_string(),
            kind: kind.to_string(),
            family,
            job_id: job_id.map(str::to_string),
            pv,
            report: ImportReport {
                kind: kind.to_string(),
                ..ImportReport::default()
            },
            keys: HashSet::new(),
            export_latest: None,
        })
    }

    /// Store one conversation in its own transaction.
    pub fn push(&mut self, mut p: Parsed) -> Result<()> {
        let (db, clock, kind, family) = (self.db, self.clock, &self.kind, &self.family);
        let (source_id, job_id) = (self.source_id.as_str(), self.job_id.as_deref());
        let report = &mut self.report;
        report.conversations += 1;
        if p.messages.is_empty() {
            report.empty += 1;
            return Ok(());
        }
        if !p.conv.meta.is_object() {
            p.conv.meta = serde_json::json!({});
        }
        if let Some(pv) = self.pv {
            p.conv.meta["pv"] = serde_json::json!(pv);
        }
        let conv_key = format!("{family}:{}", p.conv.external_id);
        let latest_ms = p.messages.iter().filter_map(|m| m.claimed_at_ms).max();
        self.export_latest = self.export_latest.max(latest_ms);
        let external_ids: HashSet<String> = p
            .messages
            .iter()
            .map(|m| format!("{}#{}", m.external_id, m.part))
            .collect();
        let mut w = db.writer();
        let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let was_known = versions::conversation_id(&tx, &conv_key)?.is_some();
        let ledger = Ledger::load(&tx, clock)?;
        let s = super::store_batch(
            &tx,
            &ledger,
            source_id,
            kind,
            family,
            &p.conv,
            &p.messages,
            Capture::Import,
        )?;
        // the dated layer of this import; a conversation kept out entirely has no row
        if let Some(conv_id) = versions::conversation_id(&tx, &conv_key)? {
            let seen = versions::Seen {
                conv_id: &conv_id,
                source_id,
                source_kind: kind,
                job_id,
                title: None,
                external_ids: &external_ids,
                latest_ms,
                new: s.new,
                changed: s.versions,
            };
            let layer = layer_of(&tx, &seen, clock.now_ms())?;
            report.absent_messages += layer.absent;
            match (was_known, layer.version) {
                (false, _) => report.new_conversations += 1,
                (true, Some(_)) => {
                    report.known += 1;
                    report.changed_conversations += 1;
                }
                (true, None) => report.known += 1,
            }
            self.keys.insert(conv_key);
        }
        tx.commit()?;
        report.stats.add(&s);
        Ok(())
    }

    /// Close the import: decide whether it was a newer copy of an earlier export and, if so, mark
    /// the conversations it does not contain any more (04 §6.4).
    pub fn finish(self) -> Result<ImportReport> {
        let mut report = self.report;
        let with_messages = report.conversations - report.empty;
        report.re_export = with_messages > 0
            && count_f64(report.known) >= versions::RE_EXPORT_SHARE * count_f64(with_messages);
        if report.re_export {
            let w = self.db.writer();
            report.absent_conversations = versions::mark_absent_conversations(
                &w,
                &self.kind,
                &self.keys,
                self.export_latest,
                self.job_id.as_deref(),
            )?;
        }
        Ok(report)
    }
}

/// The layer of one export, with the title the conversation has after the pipeline (redacted there).
fn layer_of(
    tx: &rusqlite::Connection,
    seen: &versions::Seen<'_>,
    now: i64,
) -> Result<versions::Layer> {
    let title: Option<String> = tx.query_row(
        "SELECT title FROM conversations WHERE id = ?1",
        [seen.conv_id],
        |r| r.get(0),
    )?;
    versions::note_export(
        tx,
        &versions::Seen {
            title: title.as_deref(),
            ..*seen
        },
        now,
    )
}

fn count_f64(n: u64) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}
