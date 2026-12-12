# Phase 7 "Ausliefern" — critic A

Main at ee90c97. Read only. Read: spec 10 phase 7 and its DoD, 08 §5.31–5.35, D-100…D-103, D-106,
the reports `phase7_a.md`, `phase7_b.md`, `phase7_s.md`, PROGRESS and CHECKLIST (phase 7), all 12 logs in
`docs/logs/phase7/`, all 48 stills in `docs/screenshots/phase7/`, and a frame sheet (1 frame per second
plus single frames) of the 3 films. I spot-checked the code. D-106 (Apple silicon only) is the owner's
choice and is not marked down. Windows is not part of this review.

## Verdict

| | Score |
|---|---|
| As the material stands | **5.0 / 10** |
| Owner-only items waived (Developer ID, notarisation, real Claude Code on camera, foreign computer, real chat-site selectors, proof waiting for 00:00) | **5.8 / 10** |

Below the owner's 7. The reason is one main fact: **the `.dmg` a stranger can install today cannot
run its own window, and the signed build the owner is meant to make cannot compile.** Both are
builder work, not only the owner's identity (findings 1 and 2). The rest is a list of real but smaller
gaps, most of them visible in the demo films a buyer sees first.

## What works

- **Honest labelling.** Every staged still carries a clear yellow STAGED band (`menu-bar-STAGED.png`,
  `updater-line-STAGED.png`, `settings/permissions-touch-id-STAGED.png`). "Not in this version" parts
  say so in plain words. The DoD log names owner steps as OWNER and the proof step as WAITS.
- **"What can leave this Mac"** (`leave-this-mac.png`): 17 rows computed by the service, each with
  state, what goes, to whom, where switched, last use. "4 switched on" matches the four ON rows. The
  AI agents row says "36 entries read … in the last 24 hours" next to ON. The old contradiction from
  critic 6A is gone. The T-03 scan test maps every network caller in the Rust code to a row.
- **Chrome extension.** Manifest V3, `host_permissions` only `http://127.0.0.1/*`, pairing code with 2
  minutes and 5 tries, own token per extension id. The headless log (`spec04_15-30_chrome_extension.log`)
  shows 3 requests, all to 127.0.0.1. The `.dmg` now carries a full extension folder (`dmg_contents.log`).
- **Updater** behind `updates.check`, signature checked on download and again on install, wrong key
  refused (`spec07_updater_test.log`). Restart before install copies the database (`pre-update-<v>.db`).
- **Spec 17 tests 9–11 green**, including witnesses in the proof package and a changed mail turning the
  package INVALID (`spec17_tests_9-11.log`).
- **Research fixes of D-101 hold** on screen: `research-answer.png` and `research-after-saved-note.png`
  show no raw ids, no false "contradicts", and the saved note is not quoted back as "your record".
- **First run is fast**: 36.4 s from a fresh home to a growing brain in the window (debug build,
  `first_run_growing_brain.log`); 110.7 s in the DoD run, limit 300 s. The birth stills
  (`first-run/6-birth-*.png`) really show the brain filling in.
- **Package hygiene**: arm64 only, macOS 13.0 on all four binaries, `codesign --verify --deep --strict`
  ok, `check_no_test_unlock.sh` passes on the `.dmg`'s `cortex`.

## Findings

**1. The shipped `.dmg` cannot use its own window. (a) builders, plus (b) owner for the signature.**
The window gets its token only from `GET /api/app/token`, and only a caller of class `app`
(`crates/cortex/src/api.rs`, `app_token`). A release build is class `app` only with a team id built in
(`crates/cortex/src/caller.rs`, `app_requirement()` returns `None` without `CORTEX_TEAM_ID`). The ad-hoc
`.dmg` has none. So `window.__CORTEX_API__` stays empty (`app/src-tauri/src/shell.rs`, `api_script`) and
every page request gets "token missing or wrong". `docs/SECURITY.md` says this ("nothing is the app").
`docs/INSTALL.md`, `README.md` and the "Read me first.md" on the disk image do not: they tell a buyer to
click Open Anyway and then go through Set Up and onboarding. Nobody in this round opened the release
app's window: the DoD run starts it "no window" (`dod_run.log` step 2) and hands every person step to a
debug service "person stand-in" (line "[01:39.6] the release service steps aside"). The first-run
film and stills are the debug build in headless Chrome. So the DoD chain "fresh Mac → installation →
Set Up" was never shown on the package itself.

**2. The owner's one release command will not compile. (a) builders.**
`scripts/release.sh` line 53 exports `CORTEX_TEAM_ID`. `crates/cortex/src/caller.rs` has a compile-time
guard: `assert!(option_env!("CORTEX_TEAM_ID").is_none(), "… the per-connection proof of the app … is
not built yet")` (D-072, SECURITY open item 10). The dry run (`spec07_release_dry_run.log`) stops at the
identity check, before any build, so it never met this. Agent B's report says release.sh "builds
`CORTEX_TEAM_ID` into the service (was missing)" without naming the guard. `docs/RELEASE.md` does not
mention it. "Signierung/Notarisierung vorbereitet" is therefore not true yet: open item 10 must be built
first. The dry-run log is also stale: it still says "scripts/bundle.sh universal" and lists the
universal bundle (commit 81b87c5, before D-106).

**3. Onboarding offers an AI choice that does not exist. (a)**
`first-run/4-onboarding-ai-mode.png` offers "Use my AI subscription — Sorting uses your own AI account".
`settings/ai-providers-and-keys.png` says "Keys for an AI account come in a later version; nothing asks
for one today." The service only builds a provider for the built-in model (`crates/cortex/src/daemon.rs`
job route uses `builtin_api::job_ai` only). Picking it sets `memory.mode = api`, and then "What can
leave this Mac" would show "AI provider · ON → your AI account" while nothing is sent anywhere. INSTALL
repeats the three-way choice. Also "Built-in AI (offline) — RECOMMENDED": in the ad-hoc build the
service trusts no helper (D-102, `builtin_api.rs` "no helper is trusted (fail closed)"), so the
recommended choice cannot run in the package being shipped. The page should say so.

**4. "Check for updates" cannot be switched where the app says. (a)**
The row in `extension/leave-row-extension.png` says "Check for updates · OFF · Settings → About".
`settings/about.png` shows only two licences. No version, no "Check for updates", no "Open-source
licences" for the app itself, no "cortex sells nothing and sends nothing for training" line — all four
are in 08 §5.31. The leave page gives switches only to four rows (`app/src/settings/LeavePart.tsx`,
`SWITCH`), not to updates. INSTALL says the switch is in "Settings → What can leave this Mac" — it is not.

**5. The demo films are not yet what a buyer should see. (a)**
`demo-16x9.mp4`:
- ~6 s: "every chat" over the Folders form; the lens panel reads "0 folders yet. 50,421 entries are
  still in the Inbox.", "lens needs embeddings · 0 / 50,421"; the canvas is a pile of white blocks that
  reads as a glitch.
- ~14 s: the lens panel shows scrambled text ("Wqnx bgj 91 w0g+ … 3K nnx6vc 4m") under the question.
- 12–14 s: "Why does the replication test fail on the slow device?" is asked, "reading 200 entries"
  shows, and the film moves on. **The answer with its sources — the product's promise — is never shown.**
- 2–4 s: the punch-in cuts labels at the top edge ("CODEX CLI CHATS 2", "TIDEPOOL").
- "Timeline LATER", "Folders LATER … This list comes later." and "DEMO CORPUS" stay on screen all film.
- 22–23 s: the end card is a small "cortex" laid over the ribbon chart inside the window. No line, no
  call to act. No sound at all (music is phase 12, fine, but it is silent).
`demo-9x16.mp4`: most shots (0–1 s, 5–6 s, 10–14 s, 17 s, 22–23 s) are the 16:10 window shrunk into the
middle of the tall frame with large black bands; the punch-ins cut labels left and right (2–4 s,
"LDBOOK 6", "CHATGPT CHATS"); the question text is small. It is the wide film in a tall box, not a
phone cut.

**6. The first-run film shows the brain before it exists. (a)**
`first-run.mp4` ~6.5 s: a full brain stands with "0 originals from 0 sources" in the lens panel while
the header says "32 entries". ~8.5 s: the brain is gone ("records 2 · conversations 0") and grows again.
A buyer sees it appear, vanish and regrow. The film also opens with ~2 s of black, skips the sign-in
and AI-mode steps, and the last ~12 s (14–26 s) are a still brain.

**7. The DoD run is thinner than "all PASS" reads. (a)**
- Step 8: "lesson … not detected in time; recorded by the person with `cortex correct`". Automatic
  lesson finding did not work in the run; the fallback did.
- Steps 4–10 ran on the debug service (D-103). Only install, first start and the helper smoke are the
  release binaries. The helper "PASS" (step 3) is a direct smoke script; the release service itself
  would not trust that helper (finding 3).
- Step 6 says 110.7 s, but the log's own clock reads 02:16.5 at that line from the step-2 reset. Say
  which start the 110.7 s counts from.
- Step 9 proof: WAITS for 00:00. Judged as pending, not failed.

**8. Settings: several parts below 08 §5.31. (a)**
- Models (`settings/models.png`): only Built-in | Ollama and "Change model"; no per-task dropdowns
  (Extraction, Chat, Embeddings), no mode `Subscription | Local | No AI`.
- Advanced (`settings/advanced.png`): red "Over budget by 74.1 MB" and "OVER BUDGET · 119 MB" for
  "Background, window closed ≤ 45 MB". Either the service misses the spec 20 budget, or the page
  measures the wrong state. Either way it is red in a sales still.
- Budgets (`settings/budgets-and-costs.png`): google and anthropic "metered", cap "none", in a version
  with no keys (known demo oddity; spec says a cap is required for pay-as-you-go).
- Backup (`settings/backup-and-export.png`): "Back up now" text runs past its button border; the
  format menu is an unstyled native `<select>`. Permissions uses unstyled native selects too.
- Memory proxy (`settings/memory-proxy.png`): this part ignores the 640 px column (text runs to the
  right edge) and sits higher than every other part.
- Shortcuts: no `⌥⌘Q` (Quit and Stop Recording, 08); editing "comes in a later version".
- Encryption: "Sign-in and password" link is indented off the grid.

**9. The extension is fine technically but rough for a stranger. (a)**
- INSTALL / "Read me first.md" never say how to install it. Only the Sources page says "chrome://extensions
  → Load unpacked" (Developer mode is not mentioned).
- The popup (`extension/popup-*.png`) uses the system font, asks the person for a port (default 7788;
  the record in the stills is on 7883), and "Saved in CORTEX" does not name the page.
- `content_scripts` runs on `https://claude.ai/*` from install on, so Chrome will warn "read and change
  your data on claude.ai". The claim "host permission only 127.0.0.1" is true for
  `host_permissions` but should say claude.ai is read by default (chatgpt/gemini only after "Allow").

**10. Menu bar and hub are partly done. (a)**
The filled/hollow Record Live dot in the icon (08 §5.35, test 48) is not built. "Forget them" for a
whole source is not built. The hub (`hub-drop-locate.png`) and the pairing page
(`extension/app-pairing-code.png`) list several rows all named "Claude Code"; one has no place and no
actions. A buyer cannot tell them apart.

**11. Small content slips on show. (a)**
- `council-answers.png`: "3 · GPT — A month is 12*30 = 340 entries" and the VERIFY column says
  "CLAUDE checks GPT: ok". A wrong sum passed as checked.
- `research-answer.png`: source [2] is the "Weekly digest" plugin's text, shown as KNOWN next to your
  own words; citations in the second still run [2], [1], [3].
- `agent-ops.png`: the build pipeline is ten identical grey blocks all labelled "READING".
- Brain labels overlap ("CLAUDE.AI CHATS 313" / "GEMINI CHATS 155" in `updater-line-STAGED.png`).

**12. Owner items, not counted. (b)**
Developer ID signing and notarisation; real Claude Code following a lesson on camera; the proof on a
foreign computer; the real chat-site selector check. The real Touch ID sheet, native menu and signed
update line are honestly STAGED.

## The five fixes that would move the score most

1. **Make the package a stranger installs work, or say plainly that it does not.** Build SECURITY open
   item 10 (the app proves itself per connection) so a team-id build is allowed. Until then, write in
   INSTALL, README and "Read me first" what the unsigned build can and cannot do. Then run the DoD once
   through the release app's own window on an invented home and keep a still of what the buyer sees.
2. **Fix `release.sh` against the compile guard** and prove it: a build step with a stand-in
   `CORTEX_TEAM_ID` (for example `cargo check -p cortex`) in the dry run, past the identity check.
   Re-run and replace the stale universal dry-run log; name the guard in RELEASE.md.
3. **Tell the truth about AI and updates in the app.** Remove or mark "Use my AI subscription" as not
   in this version; mark "Built-in AI" as waiting for the signed build when the helper is not trusted.
   Give About its version, the "Check for updates" switch the leave row points to, the never-training
   line and the app's licences; make INSTALL match.
4. **Re-cut both demo films.** Show the answer with its numbered sources after the question; no
   scrambled text (~14 s), no "0 folders yet / LATER / embeddings 0" in frame (~6 s), labels inside the
   frame (2–4 s), a real 9:16 layout instead of the shrunk window, and a proper end card.
5. **Clean the first run and close the DoD.** No full brain with "0 originals" before the import
   (`first-run.mp4` ~6.5 s → ~8.5 s), trim the black start and still tail; run the proof step after
   midnight and add the line to `dod_run.log`; add the extension install to INSTALL; fix the Advanced
   "OVER BUDGET" (or measure the right state).
