//! The built-in AI's models (spec 22 §2, §3): the catalogue that ships with the app, the tier a Mac
//! may run, and the one way a model file reaches the Mac — a download the person started.
//!
//! - [`catalog`] reads `assets/models/builtin_catalog.json` (compiled in; never loaded from the
//!   network). Every entry is pinned to one revision with its SHA-256 and carries what was measured.
//! - [`offer`] says what this Mac is offered: nothing on Intel (spec 22 §1), else the tier its
//!   memory carries and every tier below it, never one above (§2).
//! - [`download`] writes `models/<file>.part`, resumes with an HTTP range, checks free disk space
//!   first (model size + 1 GB), checks the SHA-256 over the whole file, and only then renames it.
//!   A wrong hash deletes the file. The finished file is excluded from Time Machine.
//!   [`UreqFetch`] follows redirects itself and only to the model host's own domains.
//! - [`remove`] frees the space again.
//!
//! The download runs in the service (never in the model process) and only after the person's click
//! (the route needs the signed app and a Touch-ID proof, `crates/cortex/src/confirm.rs`).

use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[path = "ffi/models_sys.rs"]
mod sys;

pub use sys::{
    apple_silicon, exclude_from_backup, free_disk, free_memory, is_excluded_from_backup, mem_bytes,
};

/// Extra free disk space a download needs beyond the file (spec 22 §3).
pub const DISK_MARGIN: u64 = 1024 * 1024 * 1024;

/// Extra free memory loading needs beyond the file (spec 22 §5).
pub const MEMORY_MARGIN: u64 = 1536 * 1024 * 1024;

/// The hosts a model file may come from: the catalogue's host and the file stores it redirects to.
pub const HOSTS: [&str; 2] = ["huggingface.co", "hf.co"];

/// A RAM tier (spec 22 §2, `memory.builtin.tier`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    /// 8 GB Macs: 3–4 billion parameters.
    Small,
    /// 16–24 GB: 7–9 billion.
    Medium,
    /// 32 GB and more: 12–15 billion.
    Large,
}

impl Tier {
    /// Stored spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
        }
    }

    /// Parse the stored spelling.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "small" => Some(Self::Small),
            "medium" => Some(Self::Medium),
            "large" => Some(Self::Large),
            _ => None,
        }
    }

    /// The tier the installed memory carries (`hw.memsize`): below 16 GB small, below 32 GB medium.
    #[must_use]
    pub fn for_memory(bytes: u64) -> Self {
        const GB: u64 = 1024 * 1024 * 1024;
        // a "16 GB" Mac reports exactly 16 GiB; leave a little room for odd sizes
        if bytes >= 31 * GB {
            Self::Large
        } else if bytes >= 15 * GB {
            Self::Medium
        } else {
            Self::Small
        }
    }
}

/// One task of the quality table (spec 22 §6).
pub const TASKS: [&str; 6] = ["classify", "facts", "lessons", "prefs", "notes", "ask"];

/// What a task runs on with this model (spec 22 §6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskQuality {
    /// Meets every threshold: the model does the task.
    Full,
    /// Notes only: a critic gave ≥ 6/10; marked "Draft by built-in AI".
    Draft,
    /// Below a threshold: the No-AI method does the task.
    NoAi,
}

impl TaskQuality {
    /// Stored spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Draft => "draft",
            Self::NoAi => "no_ai",
        }
    }
}

/// Measured values of one task.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TaskScore {
    /// Cases run.
    #[serde(default)]
    pub cases: u32,
    /// F1 against the gold labels of the eval set (absolute).
    #[serde(default)]
    pub f1: Option<f64>,
    /// F1 of an optional reference run (the owner's own key); shown only, never used to decide (D-075).
    #[serde(default)]
    pub reference_f1: Option<f64>,
    /// Share of answers that were valid JSON of the schema at the first try.
    #[serde(default)]
    pub json_valid: Option<f64>,
    /// Share of the stored quotes (after the call wrapper's checks) found in their record (§3.3
    /// rules); the threshold of 100 % applies here.
    #[serde(default)]
    pub quote_fidelity: Option<f64>,
    /// Share of the quotes in the model's raw answers found in their record (how often the model
    /// itself quoted right; shown, not a threshold).
    #[serde(default)]
    pub raw_quote_share: Option<f64>,
    /// Seconds per case on the measuring Mac.
    #[serde(default)]
    pub s_per_case: Option<f64>,
    /// Notes: the critic's score out of 10, when given.
    #[serde(default)]
    pub critic: Option<f64>,
    /// `full`, `draft`, `no_ai` — decided by [`decide`]; `None` while the decision waits (for the
    /// reference run or the critic).
    #[serde(default)]
    pub quality: Option<TaskQuality>,
    /// Why, in one line.
    #[serde(default)]
    pub note: String,
}

/// What was measured for a model (spec 22 §6). Nothing here is claimed that was not measured.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Measured {
    /// The Mac it was measured on (`M2 Pro, 16 GB`); `None`: not measured on a reference device.
    #[serde(default)]
    pub device: Option<String>,
    /// Date of the measurement.
    #[serde(default)]
    pub date: Option<String>,
    /// Generated words per second (what Settings shows).
    #[serde(default)]
    pub words_per_s: Option<f64>,
    /// Prompt tokens per second.
    #[serde(default)]
    pub tokens_in_per_s: Option<f64>,
    /// Output tokens per second.
    #[serde(default)]
    pub tokens_out_per_s: Option<f64>,
    /// Load time in seconds (warm file cache).
    #[serde(default)]
    pub load_s: Option<f64>,
    /// Memory of the helper while working beyond the model file (MB): context cache and buffers.
    #[serde(default)]
    pub extra_mb: Option<f64>,
    /// Per task.
    #[serde(default)]
    pub tasks: BTreeMap<String, TaskScore>,
}

/// One model of the catalogue (spec 22 §2: every field).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// Catalogue name (`memory.builtin.model`).
    pub name: String,
    /// Shown in Settings.
    pub display: String,
    /// Version of the model.
    pub version: String,
    /// RAM tier.
    pub tier: Tier,
    /// The tier's default.
    #[serde(default)]
    pub default: bool,
    /// Licence (SPDX).
    pub license: String,
    /// Licence text.
    pub license_url: String,
    /// The notice the licence asks for (Settings → About → Licenses).
    #[serde(default)]
    pub notice: String,
    /// File URL, pinned to `revision`.
    pub url: String,
    /// The pinned revision (commit).
    pub revision: String,
    /// File name under `models/`.
    pub file: String,
    /// SHA-256 of the file, hex.
    pub sha256: String,
    /// Bytes.
    pub size_bytes: u64,
    /// Context length the helper uses (spec 22 §4: 8192, large tier 16384).
    pub context: u32,
    /// Least installed memory in GB.
    pub min_ram_gb: u32,
    /// Languages measured (`de`, `en`).
    pub languages: Vec<String>,
    /// llama.cpp built-in chat template (`chatml`, `mistral-v7-tekken`, …).
    pub chat_template: String,
    /// Written after the template's assistant start (e.g. an empty thinking block).
    #[serde(default)]
    pub assistant_prefix: String,
    /// Keep the context cache as `q8_0` (half the memory of `f16`).
    #[serde(default)]
    pub kv_q8: bool,
    /// Prompt tokens per decode step (the compute buffers grow with it; spec 22 §5's 350 MB).
    #[serde(default = "default_batch")]
    pub batch: u32,
    /// Parameters in billions.
    pub params_b: f64,
    /// Measured values.
    #[serde(default)]
    pub measured: Measured,
}

impl Entry {
    /// The host the file comes from.
    #[must_use]
    pub fn host(&self) -> String {
        crate::llm::provider::url_host(&self.url)
    }

    /// Size in GB with one decimal (`4.9 GB`).
    #[must_use]
    pub fn size_text(&self) -> String {
        #[allow(clippy::cast_precision_loss, reason = "a size for people")]
        let gb = self.size_bytes as f64 / 1e9;
        format!("{gb:.1} GB")
    }
}

fn default_batch() -> u32 {
    512
}

/// The llama.cpp build the helper links (shown with its licence).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Runtime {
    /// `llama.cpp`.
    pub name: String,
    /// Pinned tag.
    pub version: String,
    /// SPDX.
    pub license: String,
    /// Licence text.
    pub license_url: String,
    /// The notice.
    pub notice: String,
}

/// A model that was measured for a tier and not taken (spec 22 §2: the choice is made by
/// measurement). "Change model" lists it, greyed, with the reason (D-075).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NotOffered {
    /// Name as it was measured.
    pub name: String,
    /// Shown name.
    pub display: String,
    /// The tier it was measured for.
    pub tier: Tier,
    /// One plain sentence: why it is not in the catalogue.
    pub reason: String,
}

/// A tier without a model of its own, and what such a Mac uses instead.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmptyTier {
    /// The tier.
    pub tier: Tier,
    /// One plain sentence.
    pub reason: String,
}

/// The catalogue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Catalog {
    /// Format version.
    pub format: u32,
    /// The runtime.
    pub runtime: Runtime,
    /// Models, by tier.
    pub models: Vec<Entry>,
    /// Models measured and not taken.
    #[serde(default)]
    pub not_offered: Vec<NotOffered>,
    /// Tiers with no model of their own.
    #[serde(default)]
    pub empty_tiers: Vec<EmptyTier>,
}

/// The catalogue file as it ships.
pub const CATALOG_JSON: &str = include_str!("../assets/models/builtin_catalog.json");

/// The catalogue (parsed once). A broken file is a build error caught by the tests; at run time it
/// gives an empty catalogue, which offers nothing.
pub fn catalog() -> &'static Catalog {
    static C: OnceLock<Catalog> = OnceLock::new();
    C.get_or_init(|| {
        serde_json::from_str(CATALOG_JSON).unwrap_or_else(|_| Catalog {
            format: 0,
            runtime: Runtime {
                name: String::new(),
                version: String::new(),
                license: String::new(),
                license_url: String::new(),
                notice: String::new(),
            },
            models: Vec::new(),
            not_offered: Vec::new(),
            empty_tiers: Vec::new(),
        })
    })
}

/// An entry by name.
#[must_use]
pub fn entry(name: &str) -> Option<&'static Entry> {
    catalog().models.iter().find(|m| m.name == name)
}

/// What the built-in AI offers on this Mac.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "offered", rename_all = "snake_case")]
pub enum Offer {
    /// Not offered, with the sentence the UI shows.
    No {
        /// "Built-in AI needs Apple silicon. …"
        reason: String,
    },
    /// Offered.
    Yes {
        /// The highest tier this memory carries.
        tier: Tier,
        /// The default model of that tier.
        default: String,
        /// Every model the person may choose (this tier and below).
        choices: Vec<String>,
    },
}

/// The sentence for Intel Macs (spec 22 §1).
pub const NOT_APPLE_SILICON: &str =
    "Built-in AI needs Apple silicon. Use a subscription, Ollama or No AI.";

/// What a Mac with this memory and processor is offered (spec 22 §1, §2).
#[must_use]
pub fn offer(mem_bytes: u64, apple_silicon: bool) -> Offer {
    if !apple_silicon {
        return Offer::No {
            reason: NOT_APPLE_SILICON.into(),
        };
    }
    let tier = Tier::for_memory(mem_bytes);
    let choices: Vec<&Entry> = catalog().models.iter().filter(|m| m.tier <= tier).collect();
    let default = choices
        .iter()
        .filter(|m| m.default)
        .max_by_key(|m| m.tier)
        .or_else(|| choices.iter().max_by_key(|m| m.tier));
    match default {
        Some(d) => Offer::Yes {
            tier,
            default: d.name.clone(),
            choices: choices.iter().map(|m| m.name.clone()).collect(),
        },
        None => Offer::No {
            reason: "No built-in model fits this Mac's memory.".into(),
        },
    }
}

/// This Mac's offer.
#[must_use]
pub fn offer_here() -> Offer {
    offer(sys::mem_bytes().unwrap_or(0), sys::apple_silicon())
}

/// May a Mac with this memory run `e`? Never a tier above its own (spec 22 §2).
#[must_use]
pub fn allowed(e: &Entry, mem_bytes: u64) -> bool {
    e.tier <= Tier::for_memory(mem_bytes)
}

/// Where `e` lies when installed.
#[must_use]
pub fn path_of(dir: &Path, e: &Entry) -> PathBuf {
    dir.join(&e.file)
}

fn part_of(dir: &Path, e: &Entry) -> PathBuf {
    dir.join(format!("{}.part", e.file))
}

fn verified_marker(dir: &Path, e: &Entry) -> PathBuf {
    dir.join(format!("{}.verified", e.file))
}

/// Is `e` installed: the file has its size and its SHA-256 was checked when it arrived.
#[must_use]
pub fn is_installed(dir: &Path, e: &Entry) -> bool {
    let size_ok = std::fs::metadata(path_of(dir, e)).is_ok_and(|m| m.len() == e.size_bytes);
    let marker = std::fs::read_to_string(verified_marker(dir, e)).unwrap_or_default();
    size_ok && marker.trim() == e.sha256
}

/// Bytes of a paused download.
#[must_use]
pub fn partial(dir: &Path, e: &Entry) -> u64 {
    std::fs::metadata(part_of(dir, e)).map_or(0, |m| m.len())
}

/// Installed models of the catalogue.
#[must_use]
pub fn installed(dir: &Path) -> Vec<&'static Entry> {
    catalog()
        .models
        .iter()
        .filter(|e| is_installed(dir, e))
        .collect()
}

/// Delete a model (and a paused download of it). Returns the bytes freed.
pub fn remove(dir: &Path, e: &Entry) -> Result<u64> {
    let mut freed = 0;
    for p in [path_of(dir, e), part_of(dir, e), verified_marker(dir, e)] {
        if let Ok(m) = std::fs::metadata(&p) {
            freed += m.len();
            std::fs::remove_file(&p)?;
        }
    }
    Ok(freed)
}

/// Is `url` on one of the model host's domains (https only)?
#[must_use]
pub fn allowed_url(url: &str) -> bool {
    if !url.starts_with("https://") {
        return false;
    }
    let host = crate::llm::provider::url_host(url);
    HOSTS
        .iter()
        .any(|h| host == *h || host.ends_with(&format!(".{h}")))
}

/// A response body being read.
pub struct Opened {
    /// HTTP status.
    pub status: u16,
    /// `Content-Range` total, or `Content-Length` plus the start.
    pub total: Option<u64>,
    /// The body.
    pub body: Box<dyn Read + Send>,
}

/// Fetches a URL from a byte offset (tests give their own).
pub trait Fetch: Send + Sync {
    /// GET `url` with `Range: bytes=<from>-` when `from > 0`.
    fn open(&self, url: &str, from: u64) -> std::result::Result<Opened, String>;
}

/// The real fetch: `ureq`, no automatic redirects; each hop must be an [`allowed_url`].
#[derive(Debug, Clone, Copy, Default)]
pub struct UreqFetch;

impl Fetch for UreqFetch {
    fn open(&self, url: &str, from: u64) -> std::result::Result<Opened, String> {
        let agent = ureq::AgentBuilder::new()
            .redirects(0)
            .timeout_connect(std::time::Duration::from_secs(20))
            .timeout_read(std::time::Duration::from_secs(60))
            .build();
        let mut at = url.to_string();
        for _ in 0..6 {
            if !allowed_url(&at) {
                return Err(format!(
                    "refused to fetch from {}",
                    crate::llm::provider::url_host(&at)
                ));
            }
            let mut req = agent.get(&at).set("user-agent", "CORTEX");
            if from > 0 {
                req = req.set("range", &format!("bytes={from}-"));
            }
            let resp = match req.call() {
                Ok(r) | Err(ureq::Error::Status(_, r)) => r,
                Err(e) => return Err(e.kind().to_string()),
            };
            let status = resp.status();
            if (300..400).contains(&status) {
                let Some(loc) = resp.header("location") else {
                    return Err("redirect without a location".into());
                };
                at = if loc.starts_with("https://") {
                    loc.to_string()
                } else if let Some(rest) = loc.strip_prefix('/') {
                    let host = crate::llm::provider::url_host(&at);
                    format!("https://{host}/{rest}")
                } else {
                    return Err("redirect to an unexpected place".into());
                };
                continue;
            }
            let total = resp
                .header("content-range")
                .and_then(|v| v.rsplit('/').next())
                .and_then(|v| v.trim().parse().ok())
                .or_else(|| {
                    resp.header("content-length")
                        .and_then(|v| v.trim().parse::<u64>().ok())
                        .map(|n| n + if status == 206 { from } else { 0 })
                });
            return Ok(Opened {
                status,
                total,
                body: Box::new(resp.into_reader()),
            });
        }
        Err("too many redirects".into())
    }
}

/// Where a download stands (for Activity: size, speed, time left).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Progress {
    /// Bytes on disk.
    pub done: u64,
    /// Bytes in all.
    pub total: u64,
    /// Bytes per second over this session.
    pub bytes_per_s: f64,
    /// Seconds left at that speed.
    pub eta_s: Option<u64>,
}

/// How a download ended.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "end", rename_all = "snake_case")]
pub enum DownloadEnd {
    /// Checked and in place.
    Done {
        /// The file.
        path: PathBuf,
    },
    /// Stopped by the person (or the service going to sleep); the `.part` stays for later.
    Paused {
        /// Bytes so far.
        done: u64,
    },
    /// The SHA-256 did not match: the file was deleted.
    HashMismatch,
    /// Not enough free disk space; nothing was fetched.
    NoSpace {
        /// Bytes free.
        free: u64,
        /// Bytes needed (rest of the file + 1 GB).
        need: u64,
    },
}

/// "Not enough disk space (12.3 GB free, 6.1 GB needed)" (spec 22 §3).
#[must_use]
pub fn no_space_text(free: u64, need: u64) -> String {
    #[allow(clippy::cast_precision_loss, reason = "sizes for people")]
    let gb = |b: u64| b as f64 / 1e9;
    format!(
        "Not enough disk space ({:.1} GB free, {:.1} GB needed)",
        gb(free),
        gb(need)
    )
}

#[allow(
    clippy::too_many_lines,
    reason = "one download: the checks, the transfer with its progress, the hash and the rename"
)]
/// Download `e` into `dir` (spec 22 §3). `on` sees the progress about every 0.5 s and every 8 MiB and
/// returns `false` to pause. `free` tells the free bytes of `dir`'s volume (tests give their own).
pub fn download(
    e: &Entry,
    dir: &Path,
    fetch: &dyn Fetch,
    free: &dyn Fn(&Path) -> Option<u64>,
    clock_ms: &dyn Fn() -> i64,
    on: &mut dyn FnMut(&Progress) -> bool,
) -> Result<DownloadEnd> {
    if !allowed_url(&e.url) {
        return Err(Error::Invalid(format!(
            "model URL not on {}",
            HOSTS.join(" / ")
        )));
    }
    std::fs::create_dir_all(dir)?;
    let part = part_of(dir, e);
    let mut have = std::fs::metadata(&part).map_or(0, |m| m.len());
    if have > e.size_bytes {
        std::fs::remove_file(&part)?;
        have = 0;
    }
    let need = e.size_bytes - have + DISK_MARGIN;
    let free_now = free(dir).unwrap_or(0);
    if free_now < need {
        return Ok(DownloadEnd::NoSpace {
            free: free_now,
            need,
        });
    }
    if have < e.size_bytes {
        let opened = fetch.open(&e.url, have).map_err(Error::Invalid)?;
        let resume = have > 0 && opened.status == 206;
        if !(opened.status == 200 || resume) {
            return Err(Error::Invalid(format!(
                "the model host answered HTTP {}",
                opened.status
            )));
        }
        if !resume {
            have = 0;
        }
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(resume)
            .truncate(!resume)
            .open(&part)?;
        let mut body = opened.body;
        let mut buf = vec![0u8; 1 << 20];
        let t0 = clock_ms();
        let start = have;
        let mut last_tell = (t0, have);
        loop {
            let n = body
                .read(&mut buf)
                .map_err(|x| Error::Invalid(x.to_string()))?;
            if n == 0 {
                break;
            }
            let room = usize::try_from(e.size_bytes - have).unwrap_or(usize::MAX);
            f.write_all(&buf[..n.min(room)])?;
            have += u64::try_from(n.min(room)).unwrap_or(0);
            let now = clock_ms();
            if now - last_tell.0 >= 500 || have - last_tell.1 >= 8 << 20 || have >= e.size_bytes {
                last_tell = (now, have);
                #[allow(clippy::cast_precision_loss, reason = "a rate for people")]
                let rate = (have - start) as f64 / (((now - t0).max(1)) as f64 / 1000.0);
                #[allow(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    clippy::cast_precision_loss,
                    reason = "seconds left, rounded"
                )]
                let eta = (rate > 0.0).then(|| ((e.size_bytes - have) as f64 / rate) as u64);
                let p = Progress {
                    done: have,
                    total: e.size_bytes,
                    bytes_per_s: rate,
                    eta_s: eta,
                };
                if !on(&p) {
                    f.flush()?;
                    return Ok(DownloadEnd::Paused { done: have });
                }
            }
            if have >= e.size_bytes {
                break;
            }
        }
        f.flush()?;
        f.sync_all()?;
        if have < e.size_bytes {
            // the connection ended early: keep what came, the next start resumes; Activity shows
            // where it stands
            let _ = on(&Progress {
                done: have,
                total: e.size_bytes,
                bytes_per_s: 0.0,
                eta_s: None,
            });
            return Ok(DownloadEnd::Paused { done: have });
        }
    }
    // the whole file, hashed from the disk (a resumed one too)
    let mut h = Sha256::new();
    let mut f = std::fs::File::open(&part)?;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    let got = hex::encode(h.finalize());
    if !got.eq_ignore_ascii_case(&e.sha256) {
        std::fs::remove_file(&part)?;
        tracing::warn!(event = "model.hash_mismatch", model = %e.name);
        return Ok(DownloadEnd::HashMismatch);
    }
    let path = path_of(dir, e);
    std::fs::rename(&part, &path)?;
    std::fs::write(verified_marker(dir, e), &e.sha256)?;
    if !sys::exclude_from_backup(&path) {
        tracing::warn!(event = "model.backup_exclusion_failed", model = %e.name);
    }
    tracing::info!(event = "model.installed", model = %e.name, bytes = e.size_bytes);
    Ok(DownloadEnd::Done { path })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    fn entry_for(bytes: &[u8]) -> Entry {
        Entry {
            name: "test-model".into(),
            display: "Test".into(),
            version: "1".into(),
            tier: Tier::Small,
            default: true,
            license: "Apache-2.0".into(),
            license_url: "https://huggingface.co/x/LICENSE".into(),
            notice: String::new(),
            url: "https://huggingface.co/x/resolve/abc/m.gguf".into(),
            revision: "abc".into(),
            file: "m.gguf".into(),
            sha256: hex::encode(Sha256::digest(bytes)),
            size_bytes: u64::try_from(bytes.len()).unwrap(),
            context: 8192,
            min_ram_gb: 8,
            languages: vec!["de".into(), "en".into()],
            chat_template: "chatml".into(),
            assistant_prefix: String::new(),
            kv_q8: false,
            batch: 512,
            params_b: 1.0,
            measured: Measured::default(),
        }
    }

    /// Serves `data` from an offset; records every request; can cut the body short.
    struct Fake {
        data: Vec<u8>,
        cut_at: Mutex<Option<usize>>,
        seen: Mutex<Vec<(String, u64)>>,
        calls: AtomicUsize,
    }

    impl Fetch for Fake {
        fn open(&self, url: &str, from: u64) -> std::result::Result<Opened, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.seen.lock().unwrap().push((url.to_string(), from));
            let from = usize::try_from(from).unwrap();
            let end = self
                .cut_at
                .lock()
                .unwrap()
                .take()
                .unwrap_or(self.data.len());
            Ok(Opened {
                status: if from > 0 { 206 } else { 200 },
                total: Some(u64::try_from(self.data.len()).unwrap()),
                body: Box::new(std::io::Cursor::new(self.data[from..end].to_vec())),
            })
        }
    }

    #[allow(
        clippy::unnecessary_wraps,
        reason = "the shape of the free-space function"
    )]
    fn plenty(_: &Path) -> Option<u64> {
        Some(u64::MAX / 2)
    }

    #[test]
    fn tiers_follow_the_memory_and_never_go_up() {
        const GB: u64 = 1024 * 1024 * 1024;
        assert_eq!(Tier::for_memory(8 * GB), Tier::Small);
        assert_eq!(Tier::for_memory(16 * GB), Tier::Medium);
        assert_eq!(Tier::for_memory(24 * GB), Tier::Medium);
        assert_eq!(Tier::for_memory(32 * GB), Tier::Large);
        assert_eq!(Tier::for_memory(128 * GB), Tier::Large);
        let mut e = entry_for(b"x");
        e.tier = Tier::Medium;
        assert!(!allowed(&e, 8 * GB));
        assert!(allowed(&e, 16 * GB) && allowed(&e, 64 * GB));
        for t in [Tier::Small, Tier::Medium, Tier::Large] {
            assert_eq!(Tier::parse(t.as_str()), Some(t));
        }
    }

    #[test]
    fn only_the_model_hosts_over_https() {
        for (u, ok) in [
            ("https://huggingface.co/a/resolve/b/c.gguf", true),
            ("https://cas-bridge.xethub.hf.co/x", true),
            ("https://cdn-lfs.huggingface.co/x", true),
            ("http://huggingface.co/a", false),
            ("https://huggingface.co.evil.example/a", false),
            ("https://evilhf.co/a", false),
            ("https://example.com/hf.co", false),
        ] {
            assert_eq!(allowed_url(u), ok, "{u}");
        }
    }

    #[test]
    fn download_checks_the_hash_and_resumes() {
        let dir = tempfile::tempdir().unwrap();
        let data: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
        let e = entry_for(&data);
        let fake = Fake {
            data: data.clone(),
            cut_at: Mutex::new(Some(1_234_567)),
            seen: Mutex::new(Vec::new()),
            calls: AtomicUsize::new(0),
        };
        let clock = || 0i64;
        // first try: the connection ends early, the part stays
        let end = download(&e, dir.path(), &fake, &plenty, &clock, &mut |_| true).unwrap();
        assert_eq!(end, DownloadEnd::Paused { done: 1_234_567 });
        assert_eq!(partial(dir.path(), &e), 1_234_567);
        assert!(!is_installed(dir.path(), &e));
        // second: resumes from the byte it had
        let end = download(&e, dir.path(), &fake, &plenty, &clock, &mut |_| true).unwrap();
        assert!(matches!(end, DownloadEnd::Done { .. }));
        assert_eq!(fake.seen.lock().unwrap()[1].1, 1_234_567);
        assert!(is_installed(dir.path(), &e));
        assert_eq!(std::fs::read(path_of(dir.path(), &e)).unwrap(), data);
        // Time Machine's exclusion: a Mac thing
        #[cfg(target_os = "macos")]
        assert!(is_excluded_from_backup(&path_of(dir.path(), &e)));
        assert_eq!(
            installed(dir.path()).len(),
            0,
            "not in the shipped catalogue"
        );
        // remove frees it
        let freed = remove(dir.path(), &e).unwrap();
        assert!(freed >= 3_000_000);
        assert!(!is_installed(dir.path(), &e));
    }

    #[test]
    fn a_wrong_hash_deletes_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let data = vec![7u8; 100_000];
        let mut e = entry_for(&data);
        e.sha256 = "00".repeat(32);
        let fake = Fake {
            data,
            cut_at: Mutex::new(None),
            seen: Mutex::new(Vec::new()),
            calls: AtomicUsize::new(0),
        };
        let end = download(&e, dir.path(), &fake, &plenty, &|| 0, &mut |_| true).unwrap();
        assert_eq!(end, DownloadEnd::HashMismatch);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn pause_keeps_the_part_and_no_space_fetches_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let data = vec![1u8; 20 << 20];
        let e = entry_for(&data);
        let fake = Fake {
            data,
            cut_at: Mutex::new(None),
            seen: Mutex::new(Vec::new()),
            calls: AtomicUsize::new(0),
        };
        let mut n = 0;
        let end = download(&e, dir.path(), &fake, &plenty, &|| 0, &mut |p| {
            n += 1;
            p.done < 8 << 20
        })
        .unwrap();
        assert!(matches!(end, DownloadEnd::Paused { done } if done >= 8 << 20));
        assert!(n >= 1);
        let tight = |_: &Path| Some(1_000);
        let calls = fake.calls.load(Ordering::SeqCst);
        let end = download(&e, dir.path(), &fake, &tight, &|| 0, &mut |_| true).unwrap();
        assert!(matches!(end, DownloadEnd::NoSpace { free: 1_000, .. }));
        assert_eq!(
            fake.calls.load(Ordering::SeqCst),
            calls,
            "no request without space"
        );
        assert_eq!(
            no_space_text(12_300_000_000, 6_100_000_000),
            "Not enough disk space (12.3 GB free, 6.1 GB needed)"
        );
    }

    #[test]
    fn intel_is_not_offered() {
        assert_eq!(
            offer(16 << 30, false),
            Offer::No {
                reason: NOT_APPLE_SILICON.into()
            }
        );
    }
}
