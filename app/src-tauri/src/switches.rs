//! Switches for measurements (`scripts/ramcheck.mjs`, spec 20 §1), read from `CORTEX_APP_TEST`.
//! Without the variable nothing here does anything.

use std::path::PathBuf;

/// What a measurement asked of the app. Parts are separated by `;`:
///
/// * `hash=<url hash>` — a scenario of the page, e.g. `demo=ramload`
/// * `unfocused` — the window never takes the focus from what the person is doing
/// * `minimize=<ms>` — minimise the window that long after the start
/// * `close=<ms>` — close the window that long after the start, the way the person does
/// * `reopen=<ms>` — open it again that long after the start
/// * `nowindow` — start with the menu-bar item only (what the app costs before any window)
/// * `keephelpers` — leave `WebKit`'s GPU and Networking processes running after the close (what
///   `WebKit` does by itself), to measure what ending them costs the next opening
/// * `boot` — a window opened again starts like the first one (boot animation, default form):
///   the way it was before the saved picture, kept to measure against
/// * `marks=<file>` — append every instant of the window's life to this file, one JSON object
///   per line; with it the page may also hand over pictures of its canvas (`<file>.<name>.png`)
#[derive(Debug, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)] // independent switches of a test run, not a state
pub struct TestSwitches {
    /// Hash the page starts with.
    pub hash: Option<String>,
    /// The window opens without the focus.
    pub unfocused: bool,
    /// Minimise after this many milliseconds.
    pub minimize_ms: Option<u64>,
    /// Close after this many milliseconds.
    pub close_ms: Option<u64>,
    /// Open again after this many milliseconds.
    pub reopen_ms: Option<u64>,
    /// A window opened again plays the boot like the first one.
    pub boot: bool,
    /// Start without a window.
    pub nowindow: bool,
    /// `WebKit`'s helper processes are not ended after the close.
    pub keephelpers: bool,
    /// File the instants are written to.
    pub marks: Option<PathBuf>,
}

impl TestSwitches {
    /// The switches of the environment.
    pub fn from_env() -> Self {
        Self::parse(&std::env::var("CORTEX_APP_TEST").unwrap_or_default())
    }

    /// Parses the value of `CORTEX_APP_TEST`; unknown parts are ignored.
    pub fn parse(raw: &str) -> Self {
        let mut t = Self::default();
        for part in raw.split(';').filter(|p| !p.is_empty()) {
            match part.split_once('=') {
                Some(("hash", v)) => t.hash = Some(v.to_string()),
                Some(("minimize", v)) => t.minimize_ms = v.parse().ok(),
                Some(("close", v)) => t.close_ms = v.parse().ok(),
                Some(("reopen", v)) => t.reopen_ms = v.parse().ok(),
                Some(("marks", v)) if !v.is_empty() => t.marks = Some(PathBuf::from(v)),
                None if part == "unfocused" => t.unfocused = true,
                None if part == "boot" => t.boot = true,
                None if part == "nowindow" => t.nowindow = true,
                None if part == "keephelpers" => t.keephelpers = true,
                _ => {}
            }
        }
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_without_the_variable() {
        assert_eq!(TestSwitches::parse(""), TestSwitches::default());
    }

    #[test]
    fn every_switch_is_read() {
        let t = TestSwitches::parse(
            "unfocused;boot;nowindow;keephelpers;hash=demo=ramload;minimize=11000;close=20000;reopen=32000;marks=/tmp/m.jsonl",
        );
        assert!(t.unfocused);
        assert!(t.boot);
        assert!(t.nowindow);
        assert!(t.keephelpers);
        // the hash keeps its own `=`
        assert_eq!(t.hash.as_deref(), Some("demo=ramload"));
        assert_eq!(t.minimize_ms, Some(11_000));
        assert_eq!(t.close_ms, Some(20_000));
        assert_eq!(t.reopen_ms, Some(32_000));
        assert_eq!(t.marks, Some(PathBuf::from("/tmp/m.jsonl")));
    }

    #[test]
    fn unknown_and_broken_parts_are_ignored() {
        let t = TestSwitches::parse("focus;close=soon;marks=;speed=3;;unfocused");
        assert_eq!(
            t,
            TestSwitches {
                unfocused: true,
                ..TestSwitches::default()
            }
        );
    }
}
