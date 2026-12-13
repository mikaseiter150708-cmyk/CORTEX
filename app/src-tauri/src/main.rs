//! The CORTEX app (spec/08 §4.1, spec/20 §3.1): a menu-bar item that is always there and one window
//! that only exists while it is open. Native title bar (transparent, 28 px), minimum 880 × 560, start
//! size 1440 × 900 or 90 % of the screen. Closing the window destroys its web view, so no `WebKit`
//! process is left; the Dock icon or "Open CORTEX" builds it again where it was. The Rust side tells
//! the web view where the service listens (`window.__CORTEX_API__ = {url, token}`) and whether this
//! is the first window of this start (`window.__CORTEX_WINDOW__`); every datum comes over REST.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_key;
mod approve;
mod carry;
mod glyph;
mod helpers;
mod la_key;
mod launcher;
mod live;
mod lock;
mod peer;
mod service;
mod shell;
mod switches;
mod updates;

use shell::Shell;
use std::path::PathBuf;
use tauri::menu::{CheckMenuItemBuilder, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
use tauri::tray::{TrayIconBuilder, TrayIconEvent};
use tauri::{Manager as _, RunEvent};

/// The menu-bar item: native `AppKit`, no web view (spec 20 §3.1), with the menu of 08 §5.35:
/// Record Live (check mark, `⌥⌘R`) · the status line · Quick Capture `⌥⌘K` · Request an Export ▸ ·
/// Open CORTEX · Lock CORTEX · Quit CORTEX and Stop Recording. Screen Memory's pause is not listed:
/// Screen Memory is not in this version (08 §5.35 shows it only while it is on).
fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    let live = CheckMenuItemBuilder::with_id("live", live::menu_label("live"))
        .accelerator(live::menu_key("live"))
        .build(app)?;
    let status = MenuItemBuilder::with_id("status", live::menu_label("status"))
        .enabled(false)
        .build(app)?;
    let capture = MenuItemBuilder::with_id("capture", live::menu_label("capture"))
        .accelerator(live::menu_key("capture"))
        .build(app)?;
    let mut export = SubmenuBuilder::with_id(app, "export", live::menu_label("export"));
    for (id, name, _) in live::EXPORTS {
        export = export.item(&MenuItemBuilder::with_id(format!("export:{id}"), name).build(app)?);
    }
    let export = export.build()?;
    let open = MenuItemBuilder::with_id("open", live::menu_label("open")).build(app)?;
    let lock = MenuItemBuilder::with_id("lock", live::menu_label("lock")).build(app)?;
    let quit = MenuItemBuilder::with_id("quit", live::menu_label("quit")).build(app)?;
    let menu = MenuBuilder::new(app)
        .item(&live)
        .item(&status)
        .separator()
        .item(&capture)
        .item(&export)
        .separator()
        .item(&open)
        .item(&lock)
        .item(&quit)
        .build()?;
    // asked from the service when the pointer comes to the item (and once at the start), never on
    // a timer: an app nobody looks at does nothing
    let handle = app.handle().clone();
    let (live_item, status_item) = (live.clone(), status.clone());
    let refresh = move || {
        let (live, status, handle) = (live_item.clone(), status_item.clone(), handle.clone());
        std::thread::spawn(move || {
            let m = shell::menu_state();
            let _ = live.set_checked(m.live);
            let _ = status.set_text(m.status);
            if let Some(t) = handle.tray_by_id("cortex") {
                let _ = t.set_visible(m.icon);
            }
        });
    };
    let on_enter = refresh.clone();
    let live_mark = live.clone();
    TrayIconBuilder::with_id("cortex")
        .icon_templated(tauri::image::Image::new_owned(
            glyph::rgba(),
            glyph::SIZE,
            glyph::SIZE,
        ))
        .tooltip("CORTEX")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(move |app, event| {
            let id = event.id().as_ref().to_string();
            match id.as_str() {
                "open" => shell::open_or_show(app, true),
                "lock" => lock::lock_and_tell(app),
                "capture" => shell::window_event(app, "cortex:quick-capture"),
                "live" => {
                    // the item flipped its own mark; the service decides and the mark follows it
                    let mark = live_mark.clone();
                    std::thread::spawn(move || {
                        let was = shell::menu_state().live;
                        let now = shell::set_live(!was).unwrap_or(was);
                        let _ = mark.set_checked(now);
                    });
                }
                "quit" => {
                    // Record Live off first, then the app ends (the service keeps the record)
                    let _ = shell::set_live(false);
                    app.exit(0);
                }
                other => {
                    let found = other
                        .strip_prefix("export:")
                        .and_then(|svc| live::EXPORTS.iter().find(|e| e.0 == svc));
                    if let Some((id, _, page)) = found {
                        let (id, page) = (*id, *page);
                        std::thread::spawn(move || shell::request_export(id, page));
                    }
                }
            }
        })
        .on_tray_icon_event(move |_, event| {
            if matches!(event, TrayIconEvent::Enter { .. }) {
                on_enter();
            }
        })
        .build(app)?;
    refresh();
    Ok(())
}

/// Start the app again in place (same process id, same arguments) with the system allocator's
/// space-saving mode on, unless whoever started it already chose a mode. The mode is read once,
/// when a process starts. Measured (docs/RAM.md, 100,000 entries): with the window closed the app
/// holds 19 MB with it and 41 MB without — pages a window once needed go back to the system.
/// The web view's own processes are not affected. Same switch as the service (`cortex daemon`).
fn restart_with_space_saving_allocator() {
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::process::CommandExt as _;
        const SWITCH: &str = "MallocSpaceEfficient";
        if std::env::var_os(SWITCH).is_some() {
            return;
        }
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        // `exec` only comes back when it failed: then the app runs as it is
        let _failed = std::process::Command::new(exe)
            .args(std::env::args_os().skip(1))
            .env(SWITCH, "1")
            .exec();
    }
}

/// What "Settings…" of the app menu runs in the window: the page opens its settings.
const SETTINGS_SCRIPT: &str = "window.dispatchEvent(new Event('cortex:open-settings'))";

/// The app menu of macOS with "Lock CORTEX" (`⌘⇧L`, 06 §6) after "About".
fn build_app_menu(app: &tauri::App) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItemKind};
    let menu = Menu::default(app.handle())?;
    let lock = MenuItemBuilder::with_id("lock", "Lock CORTEX")
        .accelerator("CmdOrCtrl+Shift+L")
        .build(app)?;
    // "Settings…" (⌘,, 08 §5.31): the page opens its settings on the event below
    let settings = MenuItemBuilder::with_id("settings", "Settings…")
        .accelerator("CmdOrCtrl+,")
        .build(app)?;
    if let Some(MenuItemKind::Submenu(first)) = menu.items()?.first() {
        first.insert(&lock, 1)?;
        first.insert(&settings, 2)?;
    }
    app.set_menu(menu)?;
    Ok(())
}

/// The lock part of the shell: `LocalAuthentication`, the keychain, the service's socket.
fn lock_shell() -> std::sync::Arc<lock::LockShell> {
    let home = shell::record_home().unwrap_or_default();
    let auth = lock::LocalAuth::default();
    let keychain = auth.keychain();
    let signer = la_key::signer_for(&auth);
    std::sync::Arc::new(
        lock::LockShell::new(
            Box::new(auth),
            Box::new(keychain),
            Box::new(lock::Socket::new(&home)),
            home.to_string_lossy().into_owned(),
        )
        // the owner check and the Touch-ID enrolment carry the key's proof (D-069)
        .with_signer(signer),
    )
}

/// A panic of the app leaves `crash-<time>-app.txt` in the log folder (07 §8.10): place and
/// backtrace, never the message (it could hold content). The service's reports have the same form.
fn install_crash_report() {
    let dir = std::env::var_os("CORTEX_HOME")
        .map(|h| PathBuf::from(h).join("logs"))
        .or_else(|| {
            // Windows: %APPDATA%\CORTEX\logs (D-104)
            if cfg!(windows) {
                std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("CORTEX").join("logs"))
            } else {
                std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Logs/CORTEX"))
            }
        });
    let Some(dir) = dir else { return };
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let place = info.location().map_or_else(
            || "unknown".to_string(),
            |l| format!("{}:{}", l.file(), l.line()),
        );
        let text = format!(
            "CORTEX crash report\ncomponent: app\nversion: {}\ntime: {secs} (seconds since 1970, UTC)\nplace: {place}\n\
             message: not kept (it could hold content of the record)\n\nNothing of this file is sent anywhere.\n\nbacktrace:\n{}\n",
            env!("CARGO_PKG_VERSION"),
            std::backtrace::Backtrace::force_capture()
        );
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join(format!("crash-{secs}-app.txt")), text);
        previous(info);
    }));
}

fn main() {
    install_crash_report();
    restart_with_space_saving_allocator();
    let context = tauri::generate_context!();
    let app = updates::with_plugin(tauri::Builder::default(), &context)
        .manage(Shell::new(switches::TestSwitches::from_env()))
        .manage(lock_shell())
        .invoke_handler(tauri::generate_handler![
            shell::window_mark,
            shell::window_flushed,
            shell::test_shot,
            shell::app_connect,
            shell::app_trust,
            lock::lock_touch_id,
            lock::lock_owner_check,
            lock::touch_id_available,
            la_key::outbound_on_command,
            la_key::confirmed_call_command,
            la_key::la_key_rekey,
            service::open_log_folder,
            service::setup_link_command,
            carry::carry_copy,
            launcher::launcher_resize,
            launcher::launcher_hide,
            launcher::launcher_open,
            updates::update_restart
        ])
        .on_menu_event(|app, event| match event.id().as_ref() {
            "lock" => lock::lock_and_tell(app),
            "settings" => {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.eval(SETTINGS_SCRIPT);
                }
            }
            _ => {}
        })
        .setup(|app| {
            build_app_menu(app)?;
            {
                let handle = app.handle().clone();
                lock::watch_system(move || lock::lock_and_tell(&handle));
            }
            {
                // the service hears whether this Mac has a sensor before the page asks
                let shell = app
                    .state::<std::sync::Arc<lock::LockShell>>()
                    .inner()
                    .clone();
                std::thread::spawn(move || {
                    let _ = shell.report_device();
                });
            }
            {
                // agent approvals: the native panel, Touch ID, the answer over the socket
                let home = shell::record_home().unwrap_or_default();
                let auth = lock::LocalAuth::default();
                let signer = la_key::signer_for(&auth);
                let approvals = std::sync::Arc::new(approve::Approvals::new(
                    Box::new(auth),
                    signer,
                    Box::new(approve::NativePanel::new(app.handle().clone())),
                    Box::new(lock::Socket::new(&home)),
                ));
                approve::watch(home.join("run").join("cortexd.sock"), approvals);
                // the public half of the Touch-ID key goes to the service (spec 23 §3 rule 2)
                {
                    let home = home.clone();
                    std::thread::spawn(move || {
                        let _ = la_key::register(&*la_key::signer(), &lock::Socket::new(&home));
                    });
                }
                // the stable command path and the service of a bundled app (07 §1.1, §1.5)
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    if let Some(home) = shell::record_home() {
                        let word = service::ensure(&home);
                        handle
                            .state::<Shell>()
                            .mark("service", Some(&serde_json::json!({ "state": word })));
                    }
                });
            }
            build_tray(app)?;
            launcher::take_shortcut(app.handle());
            shell::open_first(app.handle())?;
            shell::run_test_switches(app.handle());
            updates::watch(app.handle());
            Ok(())
        })
        .build(context);
    let app = match app {
        Ok(app) => app,
        Err(e) => std::process::exit(match e {
            tauri::Error::Io(_) => 74,
            _ => 1,
        }),
    };
    app.run(on_run_event);
}

/// The app's own events.
#[cfg_attr(
    not(target_os = "macos"),
    allow(
        unused_variables,
        reason = "the app handle serves the Dock's reopen only"
    )
)]
fn on_run_event(app: &tauri::AppHandle, event: RunEvent) {
    match event {
        // the last window closing is not the end: the menu-bar item stays (spec 20 §3.1). "Quit
        // CORTEX" of the menu-bar item carries a code and ends the app; ⌘Q never comes by here.
        RunEvent::ExitRequested {
            code: None, api, ..
        } => api.prevent_exit(),
        // a click on the Dock icon (macOS only)
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => shell::open_or_show(app, true),
        _ => {}
    }
}
