# Phase 7, agent W — "Windows"

Branch `p7/win`. Decisions D-104, D-105. The Windows build, its tests, the installer and the smoke run
happen on the `windows-latest` runner of the private repository (`.github/workflows/windows.yml`);
their logs are downloaded into `docs/logs/phase7/windows_*.log`. The installer itself is not
committed (CI artifact `cortex-windows-installer`, `CORTEX_0.1.0_x64-setup.exe`, 28.7 MB). The last
run (13) of `windows.yml` is green in both jobs.

| Item (brief) | What changed | Proof |
|---|---|---|
| First run on `ci/main` | It failed before compiling: `scripts/fetch_llama_cpp.sh` called `shasum`, which Git Bash lacks (now `sha256sum` when `shasum` is missing). The next run stopped at the vendored OpenSSL (Git Bash's Perl lacks a module: now Strawberry Perl) and at a missing `icon.ico` (made from `icon.png`), and listed the Unix-only parts of `cortex-llm`; the third listed `cortex-core` and the app | `docs/logs/phase7/windows_check_0.log` (the run on `ci/main`), `windows_check_1.log`, `windows_check_2.log` |
| Local link: Unix socket → named pipe with the same guarantees (spec 23) | `crates/cortex-sys` (new): the pipe `\\.\pipe\cortex-<hash of the record's socket path>`; the client opens it with overlapped I/O and time limits and refuses a server end of another user. `crates/cortex/src/local.rs` + `ffi/pipe_server.rs`: the service creates it with an access list for the user's SID alone, remote clients refused, the first instance claimed; per connection the client's pid and the same-user check stand where the socket's peer uid stood. Caller check on Windows: pid + start time for the audit token, parent and program from the process list; no TTY, no arguments/environment of other processes → agents by program, the rest are scripts, the person works in the app (D-104 says what differs) | `local::tests` (pid and same user given, a second server for the same record refused, a read times out), `cortex-sys` tests; smoke step 2 (the installed release service answers `cortex.exe status` over its pipe) |
| Record and keys: `%APPDATA%\CORTEX`, owner-only rights, key store | `cortex_sys::rights`: mode 700/600 on the Mac, on Windows a protected access list with the user's SID alone (read back entry by entry with full SIDs — the text form writes the runner's administrator as `LA`), owner check; `paths.rs` default folder; master key, IMAP password and the Touch-ID item in Windows Credential Manager | `paths::tests::windows_default_folder_is_appdata`, `mode_755_is_corrected_and_marker_written` (both systems), `keys::tests::credential_manager_round_trip`, `cortex-sys` tests; smoke step 2: `doctor` says "record folder (mode 700)", `icacls` lists the user alone |
| Sign-in; Windows Hello | Password always. Windows Hello not built: possible with crates in the lock (`windows`, `KeyCredentialManager`), but it means something only in a signed app, signs RSA where the service checks P-256, and the runner has no Hello (D-104) | — |
| Service at login | `cortex service install/uninstall/status` on Windows: a value under the user's Run key (`reg.exe`); the app starts the installed `cortex.exe` detached when no service answers | `service::tests::the_run_key_command_quotes_program_and_record` |
| Tray icon instead of the menu bar | Tauri's tray works on Windows; the glyph is a middle grey there (no template images, taskbar light or dark) | `glyph::tests` |
| Claude Code hook paths | `%USERPROFILE%\.claude\settings.json` and `…\projects` (`HOME` first when set); hooks run the installed `cortex.exe` (no stable link on Windows) and are recognised as CORTEX's own by `cortex.exe" hook ` (before, Windows hooks were "missing" right after an install); logs in `<record>\logs` | `hooks_install::tests` (a Windows command is ours), `tests/hooks_cli.rs` on the runner |
| Activity watchers | IMAP password in Credential Manager; Cursor in `%APPDATA%\Cursor\User`; the NTFS file index stands for the inode of a rotated log; stored relative paths (import paths, the daily note's file, backup entries) use `/` | `discover::tests::real_home_with_the_tools_own_overrides`; the import tests on the runner |
| `cortex-llm/build.rs` for MSVC x64 | CPU only, as llama.cpp's CMake for MSVC with `GGML_AVX2`/`GGML_BMI2`, `GGML_NATIVE` off: `/arch:AVX2`, `GGML_AVX2 GGML_FMA GGML_F16C __BMI2__ GGML_BMI2`, `/utf-8`, `/bigobj`; no Metal, no Accelerate; the shim's macOS malloc call guarded. The helper talks over stdin/stdout on Windows and refuses to run (no network fence; spec 22 §1: Apple silicon); the engine stays linked | `windows_sidecars.log` (release with `--features engine`: `cortex-llm.exe` 5.3 MB with llama.cpp built by MSVC; it has never answered a question on Windows) |
| NSIS installer | `app/src-tauri/tauri.win-bundle.conf.json` (per user, WebView2 bootstrapper embedded, sidecars `cortex.exe`, `cortex-verify.exe`, `cortex-llm.exe`), `scripts/build-sidecars-windows.sh`; unsigned | `windows_bundle.log`; smoke step 1 (silent install: `cortex-app.exe`, the three sidecars, `uninstall.exe`) |
| CI on Windows | `windows.yml`: `lint-test` (clippy `-D warnings`, `cargo test --workspace`) and `bundle` (sidecars, installer, smoke run); a newer snapshot cancels the older run; `[test]`/`[bundle]` in the subject runs one job; cache kept after a failed run; LF checkout; the owner's time zone for the canvas fixtures | run 13: `windows_clippy.log` (exit 0), `windows_test.log` (**1,344 passed, 0 failed, 13 ignored**, 103 test binaries) |
| Smoke job | `scripts/win_smoke.mjs`: silent install → release service on an invented record → profile through `/api/lock/create` → demo corpus → one question → proof checked by the installed `cortex-verify.exe` → every view headless with console errors counted | `docs/logs/phase7/windows_smoke.log` (run 13): **14 checks passed, 0 failed**; install 4.5 s; 2,000 demo entries; the question's first source says "60 loaves"; **40 pages and views opened, 0 console errors**. The proof step **waits**: the demo entries are today's, and a day block seals at 00:00 (as on the Mac, D-103), so the installed `cortex-verify.exe` checks the app's committed proof packages instead (exit 2: intact, no public stamp) and refuses a copy with one changed byte |
| Docs | Windows sections in `README.md`, `README.de.md`, `docs/INSTALL.md` (SmartScreen "More info → Run anyway"), `docs/RELEASE.md` (what the owner needs for a signed Windows release), D-104, D-105 | — |
| The Mac stays as it is | every change for Windows is behind `cfg(windows)` or keeps the Mac's behaviour | `docs/logs/phase7/windows_port_mac_tests.log` (the Mac's whole workspace after the port) |

## Windows bugs the runner found, fixed

- The command line overflowed Windows' 1 MB main stack (`0xC00000FD`): `cortex.exe` and the app now
  get 8 MB, as on the Mac (`crates/cortex/build.rs`, `app/src-tauri/build.rs`).
- Hook commands of the installed `cortex.exe` were not recognised as CORTEX's own.
- Backup archives were written with `\` in their entry names and refused at restore.
- The tutorial's second run could not delete the first run's demo record (Windows does not delete an
  open file): a new run takes a folder of its own.
- The saved picture of the brain was memory-mapped; a mapped file cannot be replaced on Windows: it
  is read into memory there.
- The Windows key stores (`Credentials`, `Protect`, `Vault`) are refused to the tools like the
  keychains.

## Tests marked for one system

macOS only (they test a Mac thing): `crates/cortex/src/sec23_tests.rs`, `sec23b_tests.rs` and
`ffi/test_procs.rs` (the macOS caller check: process tree, TTYs, `exec`, audit tokens) and the
modules that run as their seats — `builtin_tests.rs` (the built-in AI is Apple silicon only),
`carry_tests.rs`, `launcher_tests.rs`, `mcp_host::tests::the_first_read_waits_for_touch_id_and_answers_in_the_same_call` —,
`hub_api::tests::memory_lists_the_family_the_budgets_and_what_the_service_holds` (macOS `phys_footprint`),
`crates/cortex-llm/tests/helper.rs` (`sandbox_init`, the socket pair), `crates/cortex/tests/mcp_bridges.rs`
(macOS `phys_footprint` of ten bridges), `crates/cortex-core/tests/builtin.rs` (the helper),
`notebooks::the_audio_overview_is_read_by_a_local_voice_line_by_line` (`say`, `afinfo`),
the Time Machine assertion in `models::tests::download_checks_the_hash_and_resumes`,
`keys::tests::keychain_round_trip`.
Unix only (a plain Unix listener stands for the service; the pipe has its own tests):
`hook::tests::a_service_that_does_not_answer_is_cut_off_at_the_deadline`,
`hook::tests::a_locked_record_or_an_error_prints_nothing`,
`approve::tests::the_listener_follows_a_real_socket_and_shows_open_and_new_requests`,
`service::tests::the_link_follows_the_app` (app), `db::tests::temp_store_file_would_write_plain_text`
(reads `/dev/fd`), and the part of `tests/hub.rs` that checks a symbolic link is not followed.

## What differs on Windows (see D-104)

- The person is never a terminal: Windows has no TTY to tie a grant to. The CLI is a script for the
  service; the person's routes are in the app.
- The app is recognised only by a code-signing check, which on Windows (Authenticode,
  `WinVerifyTrust`) is not built — like the Mac, which waits for its team id (docs/SECURITY.md, open
  item 10). Until then the release app is not the person on Windows either.
- Credential Manager items carry no per-app access list: programs of the same Windows user can read
  them.
- No built-in AI (the helper is built and shipped but refuses to run without a network fence).
- Locking when the screen locks or the PC sleeps is not watched yet; the native approval panel is not
  built (requests wait in the window); no global ⌥Space launcher; Copy to the clipboard is a macOS
  feature (concealed pasteboard type).
- No restart of the service after a crash (the Run key has no KeepAlive); the app and the hooks start
  it again.
- `cortex doctor` names the Windows parts (login service, Credential Manager, BitLocker not asked);
  its memory line measures nothing on Windows (macOS `phys_footprint`).

## Not done

- Signing (the owner's certificate) and the Windows app-identity check (Authenticode) — docs/RELEASE.md.
- Windows Hello; the screen-lock watcher; the native approval panel; the global launcher; the built-in
  AI on Windows; the memory measurement on Windows.
- The updater's Windows entry in `latest.json` (`scripts/make-latest-json.mjs` names the Mac only).
- A run on a real Windows 10/11 desktop (only the CI runner, Windows Server 2025, was used).
