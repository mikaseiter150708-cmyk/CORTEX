//! The global launcher `⌥Space` (02 §9; D-079): a small black window, 640 × 56 px, that grows with
//! its results up to 480 px, at the top centre of the screen the pointer is on. It is built hidden
//! together with the main window, so a press only places and shows it (≤ 100 ms); it goes with the
//! main window when that closes (no `WebKit` process stays, 20 §3.1), and a press while there is
//! none builds it first. The page in it (`#launcher`) asks the service only after the sign-in: before
//! it every route answers 423 and the page shows the lock line alone (spec 21).
//!
//! The decision of a press ([`press`]) is plain code over [`Surface`], tested without a window
//! system; the shortcut is registered only by the running app, never by a test.

#![cfg_attr(
    not(target_os = "macos"),
    allow(
        dead_code,
        reason = "the press and placing logic serves the macOS hotkey; Windows has no global shortcut yet (D-104)"
    )
)]

use tauri::{AppHandle, Manager as _, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

#[cfg(target_os = "macos")]
#[path = "ffi/hotkey_mac.rs"]
mod hotkey;

/// Label of the launcher window.
pub const LABEL: &str = "launcher";
/// Width (02 §9).
pub const WIDTH: f64 = 640.0;
/// Height of the input line alone.
pub const MIN_HEIGHT: f64 = 56.0;
/// Most height with results.
pub const MAX_HEIGHT: f64 = 480.0;

/// A screen in logical points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width.
    pub w: f64,
    /// Height.
    pub h: f64,
}

impl Screen {
    fn holds(&self, p: (f64, f64)) -> bool {
        p.0 >= self.x && p.0 < self.x + self.w && p.1 >= self.y && p.1 < self.y + self.h
    }
}

/// Where the window goes: horizontally centred, its top a fifth down the screen.
#[must_use]
pub fn place(s: &Screen) -> (f64, f64) {
    (
        (s.x + (s.w - WIDTH) / 2.0).round(),
        (s.y + s.h * 0.2).round(),
    )
}

/// The screen the pointer is on, else the first one.
#[must_use]
pub fn active_screen(screens: &[Screen], pointer: Option<(f64, f64)>) -> Option<Screen> {
    pointer
        .and_then(|p| screens.iter().find(|s| s.holds(p)).copied())
        .or_else(|| screens.first().copied())
}

/// What the launcher window can do, for [`press`].
pub trait Surface {
    /// The window exists (built, maybe hidden).
    fn exists(&self) -> bool;
    /// It is on screen.
    fn visible(&self) -> bool;
    /// Build it hidden.
    fn build(&mut self) -> Result<(), String>;
    /// Put it at `(x, y)` with the input-line height, show it and give it the keyboard.
    fn show_at(&mut self, x: f64, y: f64) -> Result<(), String>;
    /// Hide it (the page keeps its state for the next press).
    fn hide(&mut self) -> Result<(), String>;
}

/// What a press did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pressed {
    /// It was open: now hidden.
    Hidden,
    /// Shown; `built` when the window had to be built first (the slow path).
    Shown {
        /// The window did not exist yet.
        built: bool,
    },
}

/// One press of `⌥Space`: open (building only when there is no window) or close.
pub fn press(w: &mut dyn Surface, screen: Option<Screen>) -> Result<Pressed, String> {
    if w.exists() && w.visible() {
        w.hide()?;
        return Ok(Pressed::Hidden);
    }
    let built = !w.exists();
    if built {
        w.build()?;
    }
    let s = screen.unwrap_or(Screen {
        x: 0.0,
        y: 0.0,
        w: 1440.0,
        h: 900.0,
    });
    let (x, y) = place(&s);
    w.show_at(x, y)?;
    Ok(Pressed::Shown { built })
}

/// The real window.
struct Real<'a> {
    app: &'a AppHandle,
}

impl Real<'_> {
    fn window(&self) -> Option<WebviewWindow> {
        self.app.get_webview_window(LABEL)
    }
}

impl Surface for Real<'_> {
    fn exists(&self) -> bool {
        self.window().is_some()
    }
    fn visible(&self) -> bool {
        self.window()
            .and_then(|w| w.is_visible().ok())
            .unwrap_or(false)
    }
    fn build(&mut self) -> Result<(), String> {
        build(self.app).map_err(|e| e.to_string())
    }
    fn show_at(&mut self, x: f64, y: f64) -> Result<(), String> {
        let w = self.window().ok_or("no launcher window")?;
        let e = |e: tauri::Error| e.to_string();
        w.set_size(tauri::LogicalSize::new(WIDTH, MIN_HEIGHT))
            .map_err(e)?;
        w.set_position(tauri::LogicalPosition::new(x, y))
            .map_err(e)?;
        w.show().map_err(e)?;
        w.set_focus().map_err(e)?;
        // the page empties its line and asks for the lock state again
        let _ = w.eval("window.dispatchEvent(new Event('cortex:launcher-open'))");
        Ok(())
    }
    fn hide(&mut self) -> Result<(), String> {
        self.window()
            .ok_or("no launcher window")?
            .hide()
            .map_err(|e| e.to_string())
    }
}

/// Build the launcher window hidden: black, frameless, above other windows, on every Space.
pub fn build(app: &AppHandle) -> tauri::Result<()> {
    if app.get_webview_window(LABEL).is_some() {
        return Ok(());
    }
    let script = crate::shell::launcher_script();
    let w = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html#launcher".into()))
        .title("CORTEX launcher")
        .inner_size(WIDTH, MIN_HEIGHT)
        .resizable(false)
        .decorations(false)
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .skip_taskbar(true)
        .shadow(true)
        .visible(false)
        .focused(false)
        .background_color(tauri::window::Color(0, 0, 0, 255))
        .initialization_script(&script)
        .incognito(true)
        .build()?;
    let handle = app.clone();
    w.on_window_event(move |e| {
        // clicking elsewhere closes it, like every launcher
        if let tauri::WindowEvent::Focused(false) = e {
            if let Some(w) = handle.get_webview_window(LABEL) {
                let _ = w.hide();
            }
        }
    });
    Ok(())
}

/// The window goes with the main window (20 §3.1: no `WebKit` process stays).
pub fn destroy(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.destroy();
    }
}

fn screens(app: &AppHandle) -> (Vec<Screen>, Option<(f64, f64)>) {
    let list = app
        .available_monitors()
        .unwrap_or_default()
        .into_iter()
        .map(|m| {
            let f = m.scale_factor();
            let p = m.position().to_logical::<f64>(f);
            let s = m.size().to_logical::<f64>(f);
            Screen {
                x: p.x,
                y: p.y,
                w: s.width,
                h: s.height,
            }
        })
        .collect();
    // the pointer comes in physical pixels of the main screen's scale
    let scale = app
        .primary_monitor()
        .ok()
        .flatten()
        .map_or(1.0, |m| m.scale_factor());
    let pointer = app
        .cursor_position()
        .ok()
        .map(|p| (p.x / scale, p.y / scale));
    (list, pointer)
}

/// The handler of `⌥Space`.
pub fn toggle(app: &AppHandle) {
    let (list, pointer) = screens(app);
    let mut w = Real { app };
    let _ = press(&mut w, active_screen(&list, pointer));
}

/// Register `⌥Space` for the running app (never in a test, and not when
/// `CORTEX_APP_TEST=nohotkey` asks so). A shortcut another app holds is left alone; Settings says
/// so (02 §9: "bei Konflikt … Hinweis").
pub fn register_shortcut(app: &AppHandle) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let handle = app.clone();
        hotkey::register(
            hotkey::SPACE,
            hotkey::OPTION,
            Box::new(move || {
                let h = handle.clone();
                let _ = handle.run_on_main_thread(move || toggle(&h));
            }),
        )
        .map_err(|code| format!("⌥Space is taken (Carbon status {code})"))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
        Err("no global shortcut on this system".into())
    }
}

/// ⌥Space for the app the person runs; never for a measurement or a test run (`CORTEX_APP_TEST`
/// set). A refusal is a mark for Settings, not an error of the start.
pub fn take_shortcut(app: &AppHandle) {
    if std::env::var_os("CORTEX_APP_TEST").is_some() {
        return;
    }
    if let Err(e) = register_shortcut(app) {
        app.state::<crate::shell::Shell>().mark(
            "launcher_shortcut",
            Some(&serde_json::json!({ "error": e })),
        );
    }
}

/// `launcher_resize`: the page's height for its results (56–480 px).
#[tauri::command]
#[allow(
    clippy::needless_pass_by_value,
    reason = "a Tauri command takes its arguments by value"
)]
pub fn launcher_resize(app: AppHandle, height: f64) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let h = height.clamp(MIN_HEIGHT, MAX_HEIGHT);
        let _ = w.set_size(tauri::LogicalSize::new(WIDTH, h));
    }
}

/// `launcher_hide`: `Esc`, or after an action.
#[tauri::command]
#[allow(
    clippy::needless_pass_by_value,
    reason = "a Tauri command takes its arguments by value"
)]
pub fn launcher_hide(app: AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.hide();
    }
}

/// `launcher_open`: show something in the main window (`⌘Enter`, a chosen line). The detail goes
/// to the page as an event; the main window is built if it is closed.
#[tauri::command]
#[allow(
    clippy::needless_pass_by_value,
    reason = "a Tauri command takes its arguments by value"
)]
pub fn launcher_open(app: AppHandle, target: serde_json::Value) {
    launcher_hide(app.clone());
    crate::shell::open_or_show(&app, true);
    let script =
        format!("window.dispatchEvent(new CustomEvent('cortex:open', {{ detail: {target} }}))");
    let handle = app.clone();
    // a freshly built main window needs its page first
    std::thread::spawn(move || {
        for _ in 0..50 {
            if let Some(w) = handle.get_webview_window(crate::shell::MAIN) {
                if w.eval(&script).is_ok() {
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// A window that only remembers what was done to it.
    #[derive(Default)]
    struct Fake {
        built: bool,
        shown: bool,
        at: Option<(f64, f64)>,
        builds: u32,
    }

    impl Surface for Fake {
        fn exists(&self) -> bool {
            self.built
        }
        fn visible(&self) -> bool {
            self.shown
        }
        fn build(&mut self) -> Result<(), String> {
            self.built = true;
            self.builds += 1;
            Ok(())
        }
        fn show_at(&mut self, x: f64, y: f64) -> Result<(), String> {
            self.shown = true;
            self.at = Some((x, y));
            Ok(())
        }
        fn hide(&mut self) -> Result<(), String> {
            self.shown = false;
            Ok(())
        }
    }

    const LEFT: Screen = Screen {
        x: 0.0,
        y: 0.0,
        w: 1512.0,
        h: 982.0,
    };
    const RIGHT: Screen = Screen {
        x: 1512.0,
        y: -200.0,
        w: 2560.0,
        h: 1440.0,
    };

    /// 02 test 33 (the window part): with the window built beforehand a press only places and
    /// shows it — well within 100 ms — and a second press closes it.
    #[test]
    fn t33_a_press_opens_the_prepared_window_within_100_ms() {
        let mut w = Fake {
            built: true,
            ..Fake::default()
        };
        let t = Instant::now();
        let r = press(&mut w, Some(LEFT));
        assert!(t.elapsed() < Duration::from_millis(100));
        assert_eq!(r, Ok(Pressed::Shown { built: false }));
        assert_eq!(w.builds, 0, "nothing is built on the fast path");
        assert_eq!(w.at, Some((436.0, 196.0)), "top centre of the screen");
        assert_eq!(press(&mut w, Some(LEFT)), Ok(Pressed::Hidden));
        assert!(!w.shown);
    }

    #[test]
    fn without_a_window_the_press_builds_it_once() {
        let mut w = Fake::default();
        assert_eq!(press(&mut w, None), Ok(Pressed::Shown { built: true }));
        press(&mut w, None).unwrap();
        press(&mut w, None).unwrap();
        assert_eq!(w.builds, 1);
    }

    #[test]
    fn the_screen_under_the_pointer() {
        let s = [LEFT, RIGHT];
        assert_eq!(active_screen(&s, Some((2000.0, 100.0))), Some(RIGHT));
        assert_eq!(active_screen(&s, Some((10.0, 10.0))), Some(LEFT));
        assert_eq!(active_screen(&s, None), Some(LEFT));
        assert_eq!(place(&RIGHT), (2472.0, 88.0));
    }
}
