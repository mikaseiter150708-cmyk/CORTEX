# Phase 7, agent B — "the package"

Branch `p7/ship2`. Decisions D-102, D-103. Logs in `docs/logs/phase7/`. The `.dmg` itself is not
committed (`scripts/bundle.sh universal` makes it in `target/universal-apple-darwin/release/bundle/`).

| Item (brief / spec) | What changed | Proof |
|---|---|---|
| Universal `.dmg`, macOS 13+ (07, phase 7) | `crates/cortex-llm/build.rs` builds for the target's CPU family: Apple silicon keeps `-mcpu=apple-m1` + Metal; Intel gets the CPU backend with the AVX2-class flags of llama.cpp's own CMake (Metal off, as llama.cpp's macOS x64 release); clang's runtime linked for Metal's `@available` checks. `cortex-llm` is a third sidecar for both arches (own cargo run). Every binary says macOS 13.0. `bundle.sh universal` → `CORTEX_0.1.0_universal.dmg` (82 MB) with hdiutil | `docs/logs/phase7/dod_run.log` step 1 (`lipo`, `file`, `minos` of all four binaries from the mounted image), `spec07_release_dry_run.log` (codesign identifiers) |
| x86_64 under Rosetta, smoke on an invented record | the x86_64 service from the installed app runs under `arch -x86_64`: health, status, doctor; the Intel helper loads the 4B model and answers (≈ 7–11 s load, ≈ 7–8 s answer; arm64 + Metal 0.4 s) | `dod_run.log` step 3, `scripts/llm_helper_smoke.py` |
| Updater (07 §8.7) | `tauri-plugin-updater` 2.14.1 (the one fetched crate), `app/src-tauri/src/updates.rs`: registered only with a real key + address (none in the ad-hoc build); checks at start and every 6 h only while `updates.check` is on; keeps a download only when its signature matches; `update_restart` installs (signature checked again); the status line "Update x ready · Restart" (`app/src/shell/UpdateLine.tsx`) | `cargo test -p cortex-app updates` (4 tests, local fake server: found → downloaded → wrong key refused → app folder unchanged; right key passes as control); `UpdateLine.test.tsx` (3). Row in "What can leave this Mac" (agent A's page): **Check for updates**, key `updates.check` |
| Signing / notarisation prepared | `release.sh` builds unsigned, then signs inside out (sidecars, helper with identifier `app.cortex.llm`, app), dmg with hdiutil, notarises, staples, then the updater archive of the stapled app; builds `CORTEX_TEAM_ID` into the service (was missing). `notarize.sh` signs the helper too. RELEASE.md: one command | `docs/logs/phase7/spec07_release_dry_run.log` (stops at the identity, exit 3, also with an invented identity) |
| Product acceptance run (phase 7 DoD) | `scripts/dod_run.mjs`: install from the read-only mounted `.dmg` → first start of the release app (launchd test label) → Intel half → Set Up → Record Live → brain grows → question → lesson reaches Claude Code's hook → views. Person steps on the debug service of the same commit (D-103), clients stay release | `docs/logs/phase7/dod_run.log`: first growth 67 s after the first start (limit 300 s); 40 pages/views, 0 console errors; lesson in the release hook client's `additionalContext` (20 ms) |
| Proof checked with standalone `cortex-verify` | in the run as step 9: **waits** — a new record's day block seals at 00:00. `node scripts/dod_run.mjs proof` after midnight on the kept folder `/tmp/cortex-dod` | not yet run (staged) |
| Spec 17 tests 9–11 | test 9 was not covered: proof packages now carry `witnesses/` (signed mail + DKIM key, co-signatures; no local paths); `cortex-verify` W1 and the package's `verify.py` (plain-Python Ed25519 + DKIM) check them | `docs/logs/phase7/spec17_tests_9-11.log` (test 9: stranger's folder, `python3 -I`, changed mail → INVALID; tests 10, 11: `preserve_backup.rs`) |
| README / INSTALL | universal `.dmg` name, Intel note, updates, "Open Anyway" kept, Windows heading "Coming" (EN + DE) | `README.md`, `README.de.md`, `docs/INSTALL.md` |

## Waits for the owner

- Real Claude Code following the lesson (video); the proof on a foreign computer.
- Developer ID, API key, updater key, update host → `scripts/release.sh` (docs/RELEASE.md).

## Not done here

- The proof step of the run (after 00:00, see above).
- `POST /api/service/restart?after_update=1` with the `pre-update` database copy (07 §8.7): the
  updater installs and restarts the app; the service is restarted by the version handshake.
- Found on the way, not changed: a script's `cortex add` on a fresh record waits for the person's
  approval and the client then says "the CORTEX service is not running" after 30 s — a misleading
  message; the No-AI Ask says "I couldn't find this in your record. Closest entries: …" while its
  first source is the right one.
