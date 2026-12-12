//! The window's life (spec 20 §3.1): built, closed (web view destroyed), built again where it was.
//!
//! Closing has two steps so that nothing the person arranged is lost: the window disappears at once,
//! the page gets a moment to save its state (camera, form, panels, the particle snapshot) and says
//! so; then — or after [`FLUSH`] at the latest — the web view is destroyed. A window built after the
//! first one of this start tells its page that it is a reopen, so the page shows the saved picture
//! instead of playing the boot again.

use crate::switches::TestSwitches;
use serde_json::{json, Value};
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{
    AppHandle, Manager as _, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

/// Label of the one window.
pub const MAIN: &str = "main";
/// Longest wait for the page to save its state before the web view is destroyed. The `WebKit`
/// processes must be gone 2 s after the close (spec 20, test 2); this leaves them more than a second.
const FLUSH: Duration = Duration::from_millis(700);

/// Where the window was when it was closed, in logical points.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Frame {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

/// What the app remembers between two windows. It holds no data of the record.
pub struct Shell {
    test: TestSwitches,
    /// windows built since the start
    built: AtomicU32,
    frame: Mutex<Option<Frame>>,
    /// a close is under way: the window is hidden and its page is saving
    closing: AtomicBool,
    /// the person asked for the window while it was closing: build it again right after
    reopen_wanted: AtomicBool,
    /// number of the close the page has finished saving for
    flushed: Mutex<u64>,
    flushed_cv: Condvar,
    closes: AtomicU64,
    marks: Mutex<Option<std::fs::File>>,
}

fn home() -> Option<PathBuf> {
    if let Some(h) = std::env::var_os("CORTEX_HOME") {
        return Some(PathBuf::from(h));
    }
    // Windows: %APPDATA%\CORTEX (D-104)
    let (var, below) = if cfg!(windows) {
        ("APPDATA", "CORTEX")
    } else {
        ("HOME", "Library/Application Support/CORTEX")
    };
    std::env::var_os(var).map(|h| PathBuf::from(h).join(below))
}

/// Where the service listens and the token of this window: asked from the service over its socket
/// (`GET /api/app/token`, with the app key's proof, D-109). The service gives it only to the app the
/// person trusted; it lives in the service's memory and here, never on the disk (spec 23 §3 rule 5).
fn app_token() -> Option<(String, String)> {
    use crate::lock::Service as _;
    let h = home()?;
    match crate::lock::Socket::new(&h).call("GET", "/api/app/token", &Value::Null)? {
        (200, v) => Some((
            v["url"].as_str()?.to_string(),
            v["token"].as_str()?.to_string(),
        )),
        _ => None,
    }
}

/// `window.__CORTEX_API__`: the service's address and the window's token; and what this build is
/// (`window.__CORTEX_BUILD__`: `signed`, `unsigned`, `development`).
fn api_script() -> String {
    let build = format!(
        "window.__CORTEX_BUILD__ = {};",
        json!(crate::app_key::build())
    );
    match app_token() {
        Some((url, token)) => format!(
            "{build}window.__CORTEX_API__ = {};",
            json!({"url": url, "token": token})
        ),
        None => build,
    }
}

/// What the page needs when it has no token (D-109): the service is still starting (it waits up to
/// 40 s), or the person has not trusted this copy of the app yet — then the lock's state, read on
/// the socket, so the page can show "Create your cortex" or the sign-in, whose password goes
/// through [`app_trust`].
fn connect(limit: std::time::Duration) -> Value {
    use crate::lock::Service as _;
    let Some(h) = home() else {
        return json!({"error": "NO_RECORD"});
    };
    let sock = crate::lock::Socket::new(&h);
    let start = std::time::Instant::now();
    loop {
        if let Some((url, token)) = app_token() {
            return json!({"api": {"url": url, "token": token}});
        }
        if let Some((200, n)) = sock.call("POST", "/api/app/nonce", &Value::Null) {
            let lock = sock
                .call("GET", "/api/lock", &Value::Null)
                .and_then(|(st, v)| (st == 200).then_some(v))
                .unwrap_or(Value::Null);
            return json!({"trust": {"lock": lock, "sealed": n["sealed"], "trusted": n["trusted"]}});
        }
        if let Some((st, _)) = sock.call("GET", "/api/health", &Value::Null) {
            if st == 200 {
                // the service answers but does not take this program for CORTEX.app at all
                return json!({"error": "NOT_THE_APP"});
            }
        }
        if start.elapsed() >= limit {
            return json!({"error": "NO_SERVICE"});
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
}

/// `invoke('app_connect')` → `{api}` | `{trust: {lock, sealed}}` | `{error}`.
#[tauri::command]
pub async fn app_connect() -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(|| connect(std::time::Duration::from_secs(40)))
        .await
        .map_err(|e| e.to_string())
}

/// `invoke('app_trust', {body: {password, username?, create?, touch_id?}})` (D-109): the person's
/// password trusts this copy of the app. `{ok, lock, recovery_key?, api}` or `{ok: false, code}`.
/// The password goes into one request body on the socket and is not kept.
#[tauri::command]
pub async fn app_trust(body: Value) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        use crate::lock::Service as _;
        let Some(h) = home() else {
            return json!({"ok": false, "code": "NO_RECORD"});
        };
        let sock = crate::lock::Socket::new(&h);
        let wait_open = || {
            let start = std::time::Instant::now();
            while start.elapsed() < std::time::Duration::from_secs(30) {
                if let Some((200, n)) = sock.call("POST", "/api/app/nonce", &Value::Null) {
                    if n["sealed"] == false {
                        return true;
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
            false
        };
        let mut out =
            crate::app_key::trust(&h, &*crate::app_key::store(&h), &sock, &body, &wait_open);
        if out["ok"] != true {
            return out;
        }
        if let Some((url, token)) = app_token() {
            out["api"] = json!({"url": url, "token": token});
        }
        // the key of Touch-ID proofs (in an unsigned build: this very key), pinned with the same
        // password when it replaces an older one
        if let Some(pw) = body["password"].as_str() {
            let _ = crate::la_key::rekey_with_password(&*crate::la_key::signer(), &sock, pw);
        }
        out
    })
    .await
    .map_err(|e| e.to_string())
}

/// The script every window starts with: where the service is, which window of this start this is
/// (`opened` 1 = the first: the boot plays; later ones are reopens), whether a measurement runs,
/// and the hash of a test scenario.
fn init_script(api: &str, opened: u32, test: &TestSwitches) -> String {
    let mut s = String::from(api);
    let reopen = opened > 1 && !test.boot;
    let window = json!({"opened": opened, "reopen": reopen, "test": test.marks.is_some()});
    let _ = write!(s, "window.__CORTEX_WINDOW__ = {window};");
    if reopen {
        // a reopened window needs its saved state and picture first: ask now, while the page's own
        // code is still being loaded (lib/shellBridge.ts takes the answers)
        s.push_str(EARLY);
    }
    if let Some(h) = &test.hash {
        // before the page reads it: the same deep links the browser tests use
        let _ = write!(
            s,
            "if (location.hash === '') location.hash = {};",
            Value::String(h.clone())
        );
    }
    s
}

/// The launcher window's start script: where the service is, and that this page is the launcher
/// (02 §9).
pub fn launcher_script() -> String {
    format!("{}window.__CORTEX_LAUNCHER__ = true;", api_script())
}

/// Sends the two requests a reopened window starts with (`settings.ui.view` and `viz_snapshot.bin`).
const EARLY: &str = "(() => { const a = window.__CORTEX_API__; if (!a || location.protocol === 'about:') return; \
const o = { headers: { 'x-cortex-token': a.token } }; \
window.__CORTEX_EARLY__ = { \
view: fetch(a.url + '/api/ui/view', o).then((r) => (r.ok ? r.json() : null)).catch(() => null), \
layout: fetch(a.url + '/api/viz/layout', o).then((r) => (r.status === 200 ? r.arrayBuffer() : null)).catch(() => null) }; })();";

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

impl Shell {
    /// A shell with the switches of a measurement (none in normal use).
    pub fn new(test: TestSwitches) -> Self {
        let marks = test.marks.as_ref().and_then(|p| {
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(p)
                .ok()
        });
        Self {
            test,
            built: AtomicU32::new(0),
            frame: Mutex::new(None),
            closing: AtomicBool::new(false),
            reopen_wanted: AtomicBool::new(false),
            flushed: Mutex::new(0),
            flushed_cv: Condvar::new(),
            closes: AtomicU64::new(0),
            marks: Mutex::new(marks),
        }
    }

    /// Writes an instant of the window's life to the marks file of a measurement: its name, the
    /// wall clock in ms and what the page reported with it. Does nothing in normal use.
    pub fn mark(&self, name: &str, info: Option<&Value>) {
        let mut marks = self.marks.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(f) = marks.as_mut() {
            let line = json!({"mark": name, "t": now_ms(), "info": info});
            let _ = writeln!(f, "{line}");
        }
    }

    fn remember(&self, frame: Option<Frame>) {
        if frame.is_some() {
            *self.frame.lock().unwrap_or_else(PoisonError::into_inner) = frame;
        }
    }

    fn frame(&self) -> Option<Frame> {
        *self.frame.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The page finished saving for the close that is under way.
    fn note_flushed(&self) {
        let mut done = self.flushed.lock().unwrap_or_else(PoisonError::into_inner);
        *done = self.closes.load(Ordering::SeqCst);
        self.flushed_cv.notify_all();
    }

    /// Waits until the page has saved for close number `close`, at most `limit`. True when it has.
    fn wait_flushed(&self, close: u64, limit: Duration) -> bool {
        let done = self.flushed.lock().unwrap_or_else(PoisonError::into_inner);
        let (done, _) = self
            .flushed_cv
            .wait_timeout_while(done, limit, |d| *d < close)
            .unwrap_or_else(PoisonError::into_inner);
        *done >= close
    }
}

/// Position and inner size of a window in logical points.
fn frame_of(w: &WebviewWindow) -> Option<Frame> {
    let scale = w.scale_factor().ok()?;
    let pos = w.outer_position().ok()?.to_logical::<f64>(scale);
    let size = w.inner_size().ok()?.to_logical::<f64>(scale);
    // a minimised or zero-sized window has no frame worth returning to
    (size.width >= 100.0 && size.height >= 100.0).then_some(Frame {
        x: pos.x,
        y: pos.y,
        width: size.width,
        height: size.height,
    })
}

/// Builds the window. The first one of a start opens at 1440 × 900 (or 90 % of the screen); a later
/// one where the last was closed.
pub fn open_window(app: &AppHandle) -> tauri::Result<()> {
    let shell = app.state::<Shell>();
    let opened = shell.built.fetch_add(1, Ordering::SeqCst) + 1;
    let (mut w, mut h) = (1440.0, 900.0);
    if let Ok(Some(m)) = app.primary_monitor() {
        let size = m.size().to_logical::<f64>(m.scale_factor());
        w = f64::min(w, size.width * 0.9);
        h = f64::min(h, size.height * 0.9);
    }
    let mut builder = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::default())
        .title("cortex")
        .inner_size(w, h)
        .min_inner_size(880.0, 560.0)
        .theme(Some(tauri::Theme::Dark))
        // the frame before the page loads is --bg, never the system grey (08 §2.1)
        .background_color(tauri::window::Color(0, 0, 0, 255))
        .initialization_script(init_script(&api_script(), opened, &shell.test))
        // a data store that lives and dies with the web view: the page keeps nothing in the browser
        // (its state is in the record), nothing is written to ~/Library/WebKit, and WebKit lets go of
        // its Networking process once the last store is gone instead of keeping it for the app's life
        .incognito(true)
        .focused(!shell.test.unfocused);
    // the Mac's title bar lies over the page; Windows keeps its own title bar (D-104)
    #[cfg(target_os = "macos")]
    {
        builder = builder
            .title_bar_style(tauri::TitleBarStyle::Overlay)
            .hidden_title(true);
    }
    if let Some(f) = shell.frame() {
        builder = builder.inner_size(f.width, f.height).position(f.x, f.y);
    }
    let window = builder.build()?;
    shell.mark("window_built", Some(&json!({"opened": opened})));
    // the launcher is built hidden beside it, so ⌥Space only has to show it (02 §9)
    if let Err(e) = crate::launcher::build(app) {
        shell.mark("launcher_failed", Some(&json!({"error": e.to_string()})));
    }
    {
        // the service hears whether this Mac has a sensor before the page asks, and an open
        // record that wants Touch ID gets its key now (no prompt)
        let lock = app
            .state::<std::sync::Arc<crate::lock::LockShell>>()
            .inner()
            .clone();
        std::thread::spawn(move || {
            lock.report_device();
            lock.enroll_quietly();
        });
    }
    let handle = app.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::CloseRequested { api, .. } => {
            // the web view is destroyed after its page has saved, not hidden for good (20 §3.1)
            api.prevent_close();
            close_window(&handle);
        }
        // a file or folder dropped on the window goes to the Bring-in hub (08 §5.33, D-100)
        WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) => {
            if let Some(w) = handle.get_webview_window(MAIN) {
                let _ = w.eval(drop_script(&paths[..]));
            }
        }
        _ => {}
    });
    Ok(())
}

/// The page event for dropped paths: `cortex:drop` with the paths as its detail.
pub fn drop_script(paths: &[PathBuf]) -> String {
    let list: Vec<String> = paths
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    format!(
        "window.dispatchEvent(new CustomEvent('cortex:drop', {{ detail: {} }}))",
        Value::from(list)
    )
}

/// Closes the window the way the person does: it disappears at once, its page saves, then the web
/// view is destroyed and with it every `WebKit` process of the app.
pub fn close_window(app: &AppHandle) {
    let shell = app.state::<Shell>();
    let Some(window) = app.get_webview_window(MAIN) else {
        return;
    };
    if shell.closing.swap(true, Ordering::SeqCst) {
        return;
    }
    shell.remember(frame_of(&window));
    let close = shell.closes.fetch_add(1, Ordering::SeqCst) + 1;
    shell.mark("close_requested", None);
    let _ = window.hide();
    // a page that is not up yet (or failed) has nothing to save: the wait then runs out
    let _ = window.eval("window.__cortexFlush?.()");
    let handle = app.clone();
    std::thread::spawn(move || {
        let shell = handle.state::<Shell>();
        let saved = shell.wait_flushed(close, FLUSH);
        if let Some(w) = handle.get_webview_window(MAIN) {
            let _ = w.destroy();
        }
        // the launcher goes with it: no WebKit process stays (20 §3.1); a press builds it again
        crate::launcher::destroy(&handle);
        shell.mark("window_destroyed", Some(&json!({"saved": saved})));
        // the label is free once the event loop has let go of the window
        for _ in 0..100 {
            if handle.get_webview_window(MAIN).is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let again = shell.reopen_wanted.swap(false, Ordering::SeqCst);
        if !again && !shell.test.keephelpers {
            // nothing uses WebKit's GPU and Networking processes now: they end too (20 §3.1). The
            // WebContent process gets a moment to go by itself first.
            std::thread::sleep(Duration::from_millis(120));
            let asked = crate::helpers::end_all();
            shell.mark("helpers_ended", Some(&json!({"asked": asked})));
        }
        shell.closing.store(false, Ordering::SeqCst);
        if again || shell.reopen_wanted.swap(false, Ordering::SeqCst) {
            let again = handle.clone();
            let _ = handle.run_on_main_thread(move || open_or_show(&again, true));
        }
    });
}

/// "Open CORTEX" and the Dock icon: brings the window to the front, building it if it is closed.
/// `by_person` is false for a measurement's reopen, which must not take the focus.
pub fn open_or_show(app: &AppHandle, by_person: bool) {
    let shell = app.state::<Shell>();
    if shell.closing.load(Ordering::SeqCst) {
        shell.reopen_wanted.store(true, Ordering::SeqCst);
        return;
    }
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.unminimize();
        let _ = w.show();
        if by_person {
            let _ = w.set_focus();
        }
        return;
    }
    shell.mark("reopen_requested", None);
    if open_window(app).is_err() {
        shell.mark("reopen_failed", None);
    } else if by_person {
        // asked for from the menu bar or the Dock: the new window comes to the front
        if let Some(w) = app.get_webview_window(MAIN) {
            let _ = w.set_focus();
        }
    }
}

/// The first window of a start, unless a measurement asked for the menu-bar item alone.
/// Started at login (`--background`, Settings → General "Start at login"): the menu-bar item
/// only, no window comes to the front.
pub fn open_first(app: &AppHandle) -> tauri::Result<()> {
    if app.state::<Shell>().test.nowindow || std::env::args().any(|a| a == "--background") {
        return Ok(());
    }
    open_window(app)
}

/// The record folder the app shows (`CORTEX_HOME` or the default), for the lock's socket and
/// keychain item.
pub fn record_home() -> Option<PathBuf> {
    home()
}

/// A lock from the shell, for a measurement's marks file.
pub fn mark_lock(app: &AppHandle, locked: bool) {
    app.state::<Shell>()
        .mark("locked", Some(&json!({"service": locked})));
}

/// Where the service listens and the token (from the service, see [`app_token`]).
fn service() -> Option<(u16, String)> {
    let (url, token) = app_token()?;
    let port = url.rsplit(':').next()?.parse().ok()?;
    Some((port, token))
}

/// What the menu-bar menu shows (08 §5.35): Record Live on, the status line, the menu-bar setting.
pub struct MenuState {
    /// Record Live is switched on.
    pub live: bool,
    /// "No AI running now" / "Running: …".
    pub status: String,
    /// Settings → General "Show the menu-bar item".
    pub icon: bool,
}

/// Asked from the service now (off the main thread).
pub fn menu_state() -> MenuState {
    let svc = service();
    let get = |path: &str| {
        svc.as_ref()
            .and_then(|(port, token)| crate::live::call(*port, token, "GET", path, None))
    };
    let live = svc
        .as_ref()
        .and_then(|(port, token)| crate::live::read(*port, token));
    // a paused Record Live says so before anything else (the check mark alone cannot)
    let paused = crate::live::text(live.as_ref()) == "Record live: paused";
    MenuState {
        live: crate::live::is_on(live.as_ref()),
        status: if paused {
            "Record Live is paused".into()
        } else {
            crate::live::status_text(get("/api/status").as_ref())
        },
        icon: get("/api/settings/app.menubar_icon").is_none_or(|v| v["value"] != false),
    }
}

/// Record Live on or off from the menu (`POST /api/live`); the new state, or `None`.
pub fn set_live(on: bool) -> Option<bool> {
    let (port, token) = service()?;
    let v = crate::live::call(port, &token, "POST", "/api/live", Some(&json!({"on": on})))?;
    Some(crate::live::is_on(Some(&v)))
}

/// "Request an Export ▸ `ChatGPT` …": the request in the service (it starts watching Downloads) and
/// the service's export page in the person's browser.
pub fn request_export(service_id: &str, page: &str) {
    if let Some((port, token)) = service() {
        let _ = crate::live::call(
            port,
            &token,
            "POST",
            "/api/exports",
            Some(&json!({"service": service_id})),
        );
    }
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer.exe").arg(page).spawn();
    #[cfg(not(windows))]
    let _ = std::process::Command::new("/usr/bin/open")
        .arg(page)
        .spawn();
}

/// Runs a page event in the window, opening it first when it is closed (Quick Capture from the
/// menu bar): a new window needs a moment to load, so the event is sent again a few times (the
/// page's handler only opens, so a repeat changes nothing).
pub fn window_event(app: &AppHandle, event: &'static str) {
    let had = app.get_webview_window(MAIN).is_some();
    open_or_show(app, true);
    let script = format!("window.dispatchEvent(new Event('{event}'))");
    if had {
        if let Some(w) = app.get_webview_window(MAIN) {
            let _ = w.eval(&script);
        }
        return;
    }
    let handle = app.clone();
    std::thread::spawn(move || {
        for wait in [1_500, 1_500, 3_000] {
            std::thread::sleep(Duration::from_millis(wait));
            let h = handle.clone();
            let s = script.clone();
            let _ = handle.run_on_main_thread(move || {
                if let Some(w) = h.get_webview_window(MAIN) {
                    let _ = w.eval(&s);
                }
            });
        }
    });
}

/// Plays the `minimize`, `close` and `reopen` switches of a measurement.
pub fn run_test_switches(app: &AppHandle) {
    let shell = app.state::<Shell>();
    let after = |ms: u64, what: fn(&AppHandle)| {
        let handle = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(ms));
            let on_main = handle.clone();
            let _ = handle.run_on_main_thread(move || what(&on_main));
        });
    };
    if let Some(ms) = shell.test.minimize_ms {
        after(ms, |app| {
            if let Some(w) = app.get_webview_window(MAIN) {
                let _ = w.minimize();
            }
        });
    }
    if let Some(ms) = shell.test.close_ms {
        after(ms, close_window);
    }
    if let Some(ms) = shell.test.reopen_ms {
        after(ms, |app| open_or_show(app, false));
    }
}

/// The page reports an instant of its life (first frame, state restored); only a measurement
/// listens.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // the shape Tauri hands state to a command
pub fn window_mark(shell: State<'_, Shell>, name: String, info: Option<Value>) {
    shell.mark(&name, info.as_ref());
}

/// The page has saved its state: the closing window may go.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // the shape Tauri hands state to a command
pub fn window_flushed(shell: State<'_, Shell>) {
    shell.note_flushed();
}

/// A picture of the page's canvas (PNG bytes as the raw body, its name in the `x-shot` header),
/// written beside the marks file of a measurement. Refused in normal use.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // the shape Tauri hands state and requests to a command
pub fn test_shot(shell: State<'_, Shell>, request: tauri::ipc::Request<'_>) -> Result<(), String> {
    let Some(marks) = shell.test.marks.as_ref() else {
        return Err("no measurement is running".into());
    };
    let name = request
        .headers()
        .get("x-shot")
        .and_then(|v| v.to_str().ok())
        .filter(|n| !n.is_empty() && n.len() <= 32 && n.bytes().all(|b| b.is_ascii_lowercase()))
        .ok_or("a shot needs a name of lower-case letters")?;
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("a shot is sent as bytes".into());
    };
    let mut path = marks.clone().into_os_string();
    path.push(format!(".{name}.png"));
    std::fs::write(path, bytes).map_err(|e| e.to_string())?;
    shell.mark("shot", Some(&json!({"name": name, "bytes": bytes.len()})));
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_drop_hands_the_paths_to_the_page_as_json() {
        let s = super::drop_script(&[
            std::path::PathBuf::from("/tmp/a b.zip"),
            std::path::PathBuf::from("/tmp/\"q\".md"),
        ]);
        assert_eq!(
            s,
            r#"window.dispatchEvent(new CustomEvent('cortex:drop', { detail: ["/tmp/a b.zip","/tmp/\"q\".md"] }))"#
        );
    }

    use super::*;

    #[test]
    fn first_window_is_not_a_reopen() {
        let s = init_script("", 1, &TestSwitches::default());
        assert_eq!(
            s,
            r#"window.__CORTEX_WINDOW__ = {"opened":1,"reopen":false,"test":false};"#
        );
    }

    #[test]
    fn later_windows_are_reopens_and_keep_the_api_and_the_hash() {
        let test = TestSwitches::parse("hash=demo=round;marks=/tmp/x");
        let s = init_script("window.__CORTEX_API__ = {};", 2, &test);
        assert!(s.starts_with("window.__CORTEX_API__ = {};window.__CORTEX_WINDOW__ = "));
        assert!(s.contains(r#""reopen":true"#));
        assert!(s.contains(r#""test":true"#));
        assert!(s.ends_with(r#"if (location.hash === '') location.hash = "demo=round";"#));
        assert!(s.contains("__CORTEX_EARLY__"));
    }

    #[test]
    fn the_boot_switch_makes_every_window_a_first_one() {
        let s = init_script("", 3, &TestSwitches::parse("boot"));
        assert!(s.contains(r#""opened":3,"reopen":false"#));
        assert!(!s.contains("__CORTEX_EARLY__"));
    }

    #[test]
    fn only_a_reopened_window_asks_early_for_its_state_and_picture() {
        let first = init_script("", 1, &TestSwitches::default());
        assert!(!first.contains("__CORTEX_EARLY__"));
        let again = init_script("", 2, &TestSwitches::default());
        assert!(again.contains("/api/ui/view"));
        assert!(again.contains("/api/viz/layout"));
        assert!(again.contains("'x-cortex-token': a.token"));
        // the token itself is never written into the request script
        let with_api = init_script(
            r#"window.__CORTEX_API__ = {"token":"SECRET","url":"http://127.0.0.1:1"};"#,
            2,
            &TestSwitches::default(),
        );
        assert_eq!(with_api.matches("SECRET").count(), 1);
    }

    #[test]
    fn a_hash_cannot_break_out_of_the_script() {
        let test = TestSwitches {
            hash: Some("\";alert(1);//".into()),
            ..TestSwitches::default()
        };
        let s = init_script("", 1, &test);
        assert!(s.ends_with(r#"location.hash = "\";alert(1);//";"#));
    }

    #[test]
    fn the_wait_ends_when_the_page_has_saved() {
        let shell = Shell::new(TestSwitches::default());
        // nothing saved yet: the wait runs out
        shell.closes.store(1, Ordering::SeqCst);
        assert!(!shell.wait_flushed(1, Duration::from_millis(20)));
        shell.note_flushed();
        assert!(shell.wait_flushed(1, Duration::from_millis(20)));
        // a save for an earlier close does not count for the next one
        assert!(!shell.wait_flushed(2, Duration::from_millis(20)));
    }

    #[test]
    fn marks_are_json_lines_and_silent_without_a_file() {
        let dir = std::env::temp_dir().join(format!("cortex-marks-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("marks.jsonl");
        let _ = std::fs::remove_file(&file);
        let shell = Shell::new(TestSwitches::parse(&format!("marks={}", file.display())));
        shell.mark("first_frame", Some(&json!({"form": "anatomy"})));
        shell.mark("close_requested", None);
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let lines: Vec<Value> = text
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["mark"], "first_frame");
        assert_eq!(lines[0]["info"]["form"], "anatomy");
        assert!(lines[1]["t"].as_f64().unwrap_or(0.0) > 1.0e12);
        let _ = std::fs::remove_dir_all(&dir);
        // without a file nothing is written and nothing fails
        Shell::new(TestSwitches::default()).mark("first_frame", None);
    }

    #[test]
    fn only_a_usable_frame_is_remembered() {
        let shell = Shell::new(TestSwitches::default());
        assert_eq!(shell.frame(), None);
        let f = Frame {
            x: 10.0,
            y: 20.0,
            width: 1200.0,
            height: 800.0,
        };
        shell.remember(Some(f));
        shell.remember(None);
        assert_eq!(shell.frame(), Some(f));
    }
}
