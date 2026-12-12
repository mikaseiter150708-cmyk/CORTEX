//! Logging of the service (07 §8.10): JSON lines in `~/Library/Logs/CORTEX/cortexd.log`, rotated
//! daily (`cortexd-<day>.log`), kept 14 days or 200 MB, and never with content: a filter on the
//! written line replaces the value of every field named `text`, `prompt`, `query`, `body`,
//! `content`, `excerpt`, `authorization`, `x-api-key` or `token` by its length and a hash prefix.
//! `log.include_content` lifts the filter for one hour at most (for a hunt for a bug).
//!
//! A panic writes `crash-<time>.txt` (version, place, backtrace; the panic message only as length
//! and hash, it could carry content) and ends the service with a non-zero code, so launchd starts
//! it again (`KeepAlive = {SuccessfulExit: false}`). The app shows a quiet notice with "Open log
//! folder" for crash files it has not shown yet (`GET /api/crashes`).

#![allow(
    clippy::case_sensitive_file_extension_comparisons,
    clippy::missing_fields_in_debug,
    reason = "log file names are written by this module in lower case"
)]
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

/// Field names whose values never reach a log file (07 §8.10).
pub const FORBIDDEN: [&str; 9] = [
    "text",
    "prompt",
    "query",
    "body",
    "content",
    "excerpt",
    "authorization",
    "x-api-key",
    "token",
];

/// Days of logs kept (07 §8.11 `[log] retention_days`).
pub const RETENTION_DAYS: i64 = 14;
/// At most this many bytes of logs (07 §8.10).
pub const MAX_BYTES: u64 = 200 * 1024 * 1024;
/// `log.include_content` switches itself off after this long.
pub const INCLUDE_CONTENT_MS: i64 = 60 * 60 * 1000;

/// Until when (ms) content may be logged; 0 = never (the default).
static INCLUDE_CONTENT_UNTIL: AtomicI64 = AtomicI64::new(0);

/// Allow content in logs until `until_ms` (capped at one hour from now); 0 switches it off.
pub fn set_include_content_until(until_ms: i64, now_ms: i64) -> i64 {
    let v = if until_ms <= now_ms {
        0
    } else {
        until_ms.min(now_ms + INCLUDE_CONTENT_MS)
    };
    INCLUDE_CONTENT_UNTIL.store(v, Ordering::Relaxed);
    v
}

/// Until when content may be logged (0 = off).
pub fn include_content_until() -> i64 {
    INCLUDE_CONTENT_UNTIL.load(Ordering::Relaxed)
}

/// The log folder of a record: `~/Library/Logs/CORTEX` for the person's own record, `<home>/logs`
/// for any other (tests, demo, `CORTEX_HOME`, `--home`), so a test never writes the real logs.
#[must_use]
pub fn dir_for(home: &cortex_core::paths::Home) -> PathBuf {
    let own = std::env::var_os("CORTEX_HOME").is_none()
        && cortex_core::paths::Home::resolve(None).is_ok_and(|d| d.root() == home.root());
    crate::hook::log_dir(home, !own)
}

fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

/// Length and hash prefix instead of a value.
fn mask(v: &Value) -> Value {
    let s = match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let h = hex::encode(Sha256::digest(s.as_bytes()));
    json!(format!("‹redacted len={} sha256={}›", s.len(), &h[..8]))
}

fn scrub(m: &mut Map<String, Value>) {
    for (k, v) in m.iter_mut() {
        if FORBIDDEN.contains(&k.to_ascii_lowercase().as_str()) {
            *v = mask(v);
        } else if let Value::Object(inner) = v {
            scrub(inner);
        } else if let Value::Array(items) = v {
            for i in items {
                if let Value::Object(inner) = i {
                    scrub(inner);
                }
            }
        }
    }
}

/// One log line with every forbidden field masked. A line that is not JSON is masked as a whole
/// if it names a forbidden field (`text=…`), else kept.
#[must_use]
pub fn redact_line(line: &str, now: i64) -> String {
    if include_content_until() > now {
        return line.to_string();
    }
    match serde_json::from_str::<Value>(line) {
        Ok(Value::Object(mut m)) => {
            scrub(&mut m);
            Value::Object(m).to_string()
        }
        _ => {
            let lower = line.to_ascii_lowercase();
            if FORBIDDEN
                .iter()
                .any(|f| lower.contains(&format!("{f}=")) || lower.contains(&format!("\"{f}\"")))
            {
                format!(
                    "‹line redacted len={} sha256={}›",
                    line.len(),
                    &hex::encode(Sha256::digest(line.as_bytes()))[..8]
                )
            } else {
                line.to_string()
            }
        }
    }
}

fn utc_day(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms)
        .map(|t| t.strftime("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

struct Current {
    day: String,
    file: Option<std::fs::File>,
}

/// A log file that rotates at midnight (UTC) and prunes old days.
pub struct DailyLog {
    dir: PathBuf,
    stem: String,
    cur: Mutex<Current>,
    clock: Box<dyn Fn() -> i64 + Send + Sync>,
}

impl std::fmt::Debug for DailyLog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DailyLog").field("dir", &self.dir).finish()
    }
}

impl DailyLog {
    /// `<dir>/<stem>.log`.
    pub fn new(dir: &Path, stem: &str) -> Arc<Self> {
        Self::with_clock(dir, stem, Box::new(now_ms))
    }

    /// With a clock (tests).
    pub fn with_clock(
        dir: &Path,
        stem: &str,
        clock: Box<dyn Fn() -> i64 + Send + Sync>,
    ) -> Arc<Self> {
        let _ = std::fs::create_dir_all(dir);
        let log = Arc::new(Self {
            dir: dir.to_path_buf(),
            stem: stem.to_string(),
            cur: Mutex::new(Current {
                day: String::new(),
                file: None,
            }),
            clock,
        });
        // a file left from an earlier day is that day's file
        let path = log.path();
        if let Ok(m) = std::fs::metadata(&path) {
            if let Ok(t) = m.modified() {
                let ms = t
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0));
                let old = utc_day(ms);
                if old != utc_day((log.clock)()) {
                    let _ = std::fs::rename(&path, log.dir.join(format!("{}-{old}.log", log.stem)));
                }
            }
        }
        prune(&log.dir, (log.clock)(), RETENTION_DAYS, MAX_BYTES);
        log
    }

    fn path(&self) -> PathBuf {
        self.dir.join(format!("{}.log", self.stem))
    }

    /// Append lines (already complete, ending in `\n`).
    pub fn append(&self, bytes: &[u8]) {
        let now = (self.clock)();
        let today = utc_day(now);
        let mut cur = self
            .cur
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if cur.day != today {
            if !cur.day.is_empty() {
                cur.file = None;
                let _ = std::fs::rename(
                    self.path(),
                    self.dir.join(format!("{}-{}.log", self.stem, cur.day)),
                );
                prune(&self.dir, now, RETENTION_DAYS, MAX_BYTES);
            }
            cur.day = today;
        }
        if cur.file.is_none() {
            cur.file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(self.path())
                .ok();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ =
                    std::fs::set_permissions(self.path(), std::fs::Permissions::from_mode(0o600));
            }
        }
        let text = String::from_utf8_lossy(bytes);
        let mut out = String::with_capacity(text.len());
        for line in text.split_inclusive('\n') {
            let (body, nl) = line.strip_suffix('\n').map_or((line, ""), |b| (b, "\n"));
            out.push_str(&redact_line(body, now));
            out.push_str(nl);
        }
        if let Some(f) = cur.file.as_mut() {
            let _ = f.write_all(out.as_bytes());
        }
    }
}

/// The writer `tracing` gets for one event: collects the event, writes it masked on drop.
#[derive(Debug)]
pub struct EventWriter {
    log: Arc<DailyLog>,
    buf: Vec<u8>,
}

impl Write for EventWriter {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.buf.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Drop for EventWriter {
    fn drop(&mut self) {
        if !self.buf.is_empty() {
            self.log.append(&self.buf);
        }
    }
}

/// `MakeWriter` for `tracing_subscriber::fmt`.
#[derive(Debug, Clone)]
pub struct Make(pub Arc<DailyLog>);

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Make {
    type Writer = EventWriter;
    fn make_writer(&'a self) -> Self::Writer {
        EventWriter {
            log: self.0.clone(),
            buf: Vec::new(),
        }
    }
}

/// Remove rotated logs and crash reports older than `days`, then the oldest until all logs
/// together are below `max_bytes`. The file being written stays.
pub fn prune(dir: &Path, now: i64, days: i64, max_bytes: u64) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let cutoff = now - days * 86_400_000;
    let mut kept: Vec<(i64, u64, PathBuf)> = Vec::new();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let rotated = (name.ends_with(".log") && name.matches('-').count() >= 3)
            || name.ends_with(".log.1")
            || (name.starts_with("crash-") && name.ends_with(".txt"));
        if !rotated {
            continue;
        }
        let Ok(m) = e.metadata() else { continue };
        let at = m
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0));
        if at < cutoff {
            let _ = std::fs::remove_file(e.path());
        } else {
            kept.push((at, m.len(), e.path()));
        }
    }
    let live: u64 = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    n.ends_with(".log") && n.matches('-').count() < 3
                })
                .filter_map(|e| e.metadata().ok().map(|m| m.len()))
                .sum()
        })
        .unwrap_or(0);
    let mut total: u64 = live + kept.iter().map(|k| k.1).sum::<u64>();
    kept.sort();
    for (_, len, p) in kept {
        if total <= max_bytes {
            break;
        }
        if std::fs::remove_file(&p).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

/// Write `crash-<time>.txt` on a panic, then end with `exit_code` (the service) or go on to the
/// default handling (`None`).
pub fn install_panic_hook(dir: PathBuf, component: &'static str, exit_code: Option<i32>) {
    std::panic::set_hook(Box::new(move |info| {
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        let _ = write_crash(
            &dir,
            component,
            &msg,
            info.location().map(|l| (l.file(), l.line())),
        );
        if let Some(code) = exit_code {
            std::process::exit(code);
        }
    }));
}

/// The crash report (also used by tests).
pub fn write_crash(
    dir: &Path,
    component: &str,
    message: &str,
    location: Option<(&str, u32)>,
) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let now = jiff::Timestamp::now();
    let name = format!(
        "crash-{}-{component}.txt",
        now.strftime("%Y%m%d-%H%M%S%.3f")
    );
    let bt = std::backtrace::Backtrace::force_capture();
    let thread = std::thread::current();
    let text = format!(
        "CORTEX crash report\n\
         component: {component}\nversion: {}\ntime: {now}\nthread: {}\nplace: {}\n\
         message: length {}, sha256 {} (the text is not kept: it could hold content of the record)\n\
         \nNothing of this file is sent anywhere. It stays on this Mac.\n\nbacktrace:\n{bt}\n",
        cortex_core::VERSION,
        thread.name().unwrap_or("unnamed"),
        location.map_or_else(|| "unknown".into(), |(f, l)| format!("{f}:{l}")),
        message.len(),
        &hex::encode(Sha256::digest(message.as_bytes()))[..12],
    );
    let p = dir.join(name);
    std::fs::write(&p, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
    }
    Ok(p)
}

const SEEN: &str = ".crash-seen";

/// Crash reports the app has not shown yet: `{file, at}` newest first.
#[must_use]
pub fn unseen_crashes(dir: &Path) -> Vec<Value> {
    let seen = std::fs::read_to_string(dir.join(SEEN)).unwrap_or_default();
    let seen: std::collections::HashSet<&str> = seen.lines().collect();
    let mut v: Vec<(String, i64)> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    if !(n.starts_with("crash-") && n.ends_with(".txt"))
                        || seen.contains(n.as_str())
                    {
                        return None;
                    }
                    let at = e
                        .metadata()
                        .ok()?
                        .modified()
                        .ok()?
                        .duration_since(std::time::UNIX_EPOCH)
                        .ok()?
                        .as_millis();
                    Some((n, i64::try_from(at).unwrap_or(0)))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.0.cmp(&a.0)));
    v.into_iter()
        .map(|(file, at)| json!({"file": file, "at": at}))
        .collect()
}

/// Remember that every crash report up to now was shown (the service's and the app's, whose
/// names differ in form, so the list is of names, not a high-water mark).
pub fn mark_crashes_seen(dir: &Path) -> std::io::Result<()> {
    let new: Vec<String> = unseen_crashes(dir)
        .iter()
        .filter_map(|v| v["file"].as_str().map(String::from))
        .collect();
    if new.is_empty() {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(SEEN))?;
    for n in new {
        writeln!(f, "{n}")?;
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicI64;

    const SECRET: &str = "the secret prompt about my health";

    #[test]
    fn forbidden_fields_never_reach_the_file() {
        let d = tempfile::tempdir().unwrap();
        let log = DailyLog::with_clock(d.path(), "cortexd", Box::new(|| 1_796_115_600_000));
        let line = json!({"timestamp": "x", "level": "INFO", "fields": {"event": "recall", "query": SECRET,
            "nested": {"Text": SECRET}, "list": [{"excerpt": SECRET}]},
            "span": {"prompt": SECRET, "authorization": "Bearer abc"}})
        .to_string();
        log.append(format!("{line}\nplain text={SECRET}\nhello world\n").as_bytes());
        let out = std::fs::read_to_string(d.path().join("cortexd.log")).unwrap();
        assert!(!out.contains(SECRET), "{out}");
        assert!(!out.contains("Bearer abc"));
        assert!(out.contains("\"event\":\"recall\""));
        assert!(out.contains(&format!("len={}", SECRET.len())));
        assert!(out.contains("hello world"));
        assert_eq!(out.lines().count(), 3);
    }

    #[test]
    fn include_content_switches_itself_off_after_an_hour() {
        // a time long before the other tests' clocks: the switch is one per process
        let now = 1_000;
        let until = set_include_content_until(now + 10 * INCLUDE_CONTENT_MS, now);
        assert_eq!(until, now + INCLUDE_CONTENT_MS);
        let line = json!({"fields": {"query": SECRET}}).to_string();
        assert!(redact_line(&line, now + 1000).contains(SECRET));
        assert!(!redact_line(&line, now + INCLUDE_CONTENT_MS + 1).contains(SECRET));
        set_include_content_until(0, now);
        assert!(!redact_line(&line, now).contains(SECRET));
    }

    #[test]
    fn rotates_daily_and_prunes_old_days() {
        let d = tempfile::tempdir().unwrap();
        let t = Arc::new(AtomicI64::new(1_796_115_600_000));
        let t2 = t.clone();
        let log = DailyLog::with_clock(
            d.path(),
            "cortexd",
            Box::new(move || t2.load(Ordering::Relaxed)),
        );
        log.append(b"{\"a\":1}\n");
        t.fetch_add(86_400_000, Ordering::Relaxed);
        log.append(b"{\"a\":2}\n");
        let names: Vec<String> = std::fs::read_dir(d.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(names.contains(&"cortexd.log".to_string()), "{names:?}");
        assert!(
            names.iter().any(|n| n.starts_with("cortexd-2026-")),
            "{names:?}"
        );
        // a rotated file older than 14 days goes
        let old = d.path().join("cortexd-2020-01-01.log");
        std::fs::write(&old, "x").unwrap();
        let f = std::fs::File::options().write(true).open(&old).unwrap();
        f.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_577_836_800))
            .unwrap();
        prune(
            d.path(),
            t.load(Ordering::Relaxed),
            RETENTION_DAYS,
            MAX_BYTES,
        );
        assert!(!old.exists());
        // the size cap removes the oldest rotated file first, never the live one
        std::fs::write(d.path().join("cortexd-2026-12-03.log"), vec![b'x'; 2000]).unwrap();
        prune(d.path(), t.load(Ordering::Relaxed), RETENTION_DAYS, 100);
        assert!(d.path().join("cortexd.log").exists());
        assert!(!d.path().join("cortexd-2026-12-03.log").exists());
    }

    #[test]
    fn crash_report_has_no_content_and_is_shown_once() {
        let d = tempfile::tempdir().unwrap();
        let p = write_crash(d.path(), "daemon", SECRET, Some(("src/x.rs", 7))).unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(!text.contains(SECRET));
        assert!(text.contains("src/x.rs:7") && text.contains("backtrace:"));
        assert!(text.contains(cortex_core::VERSION));
        assert_eq!(unseen_crashes(d.path()).len(), 1);
        mark_crashes_seen(d.path()).unwrap();
        assert_eq!(unseen_crashes(d.path()).len(), 0);
        // an app report has another form of name; it is still new until shown
        std::fs::write(d.path().join("crash-1796115600-app.txt"), "x").unwrap();
        assert_eq!(unseen_crashes(d.path()).len(), 1);
        mark_crashes_seen(d.path()).unwrap();
        assert_eq!(unseen_crashes(d.path()).len(), 0);
    }
}
