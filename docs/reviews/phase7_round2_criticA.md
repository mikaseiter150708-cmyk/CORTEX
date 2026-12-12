# Phase 7 "Ausliefern" — critic A, round 2

Main at a523617. Read only. Read: my round-1 review, `phase7_round2_f.md`, D-106, D-109, D-110,
SECURITY ("The unsigned test build", open item 10, owner list), RELEASE, INSTALL, README (EN, DE),
PROGRESS and CHECKLIST (phase 7), all 15 logs in `docs/logs/phase7/`. I opened all 38 new or changed
stills at full size (`release-window/`, `unsigned-build/`, `first-run/`, six `settings/` stills; the
other 35 are byte-identical to round 1). I made frame sheets (1 frame per second, plus single frames
at the cuts) of all five films, the two phone copies included. I read the trust code:
`crates/cortex/src/caller.rs`, `crates/cortex/src/app_trust.rs`, the token guard in `api.rs`,
`app/src-tauri/src/app_key.rs`, `lock.rs` (the app's socket client), `shell.rs`. Nothing was built
or run.

Not marked down (owner): Apple silicon only (D-106), Windows. Waived for the second score: Developer
ID signing and notarisation, real Claude Code following a lesson on camera, the proof on a foreign
computer, steps that need the owner's Touch ID, the real chat-site selector check. The DoD proof step
still says WAITS (`dod_run.log` line 60, sealing at 00:00): judged pending, not failed.

## Verdict

| | Round 1 (ee90c97) | Round 2 (a523617) |
|---|---|---|
| As the material stands | 5.0 / 10 | **6.3 / 10** |
| Owner items waived | 5.8 / 10 | **6.9 / 10** |

Close to the owner's 7, not over it. Both round-1 blockers are closed and proven on the real
package. What holds the score down is one new security finding in the fix itself (finding 1: the
app signs a proof for whoever answers on its socket path), and a demo film whose key answer is still
weak (finding 2). Fix finding 1 with a test through the bundle and the waived score is above 7.

## What moved

- **The unsigned `.dmg` now works through its own window (round-1 finding 1).** `d109_adhoc_bundle_trust.log`:
  10/10 through the real ad-hoc bundle. A plain process gets 403 for nonce and token. The window shows
  "Create your cortex" before the password. The key item cannot be read in silence. Connect-then-exec
  gets the image but no token. A copy outside the bundle is not an image at all. A second start is
  trusted at once. The stills in `unsigned-build/` match the log.
- **The DoD ran through the release window** (`dod_window.log`, 11 PASS, 3 OWNER). App started with
  launchd as parent, its own service, every step through the accessibility interface. Touch-ID steps
  are marked OWNER, not faked. This is the chain I asked for in round 1.
- **The team-id build compiles (round-1 finding 2).** The D-072 guard is gone.
  `release.sh --standin-compile` compiles service and app with `CORTEX_TEAM_ID=STANDIN01` and prints the
  keychain-group entitlement. The stale universal lines in the dry-run log are replaced. RELEASE names it.
- **A team build has no ad-hoc path** (`caller.rs` `app_image`: with a requirement only `AppKind::Team`
  is possible). A terminal or an agent never becomes the app (`app_trust::upgrade` returns unless the
  class is `Unknown`; tested). No pin means no app (fail closed).
- **Truth in the app.** "Use my AI subscription" is shown as LATER and cannot be picked
  (`release-window/04-onboarding-ai-mode.png`). About has version, build kind "Unsigned test build", the
  never-training line, the update switch (off and explained) and the licences (`11-settings-about.png`).
  INSTALL (EN, DE) and README (EN, DE) say what the unsigned build protects less. Backup's button and
  menu are fixed. The extension has install steps in INSTALL. The council sum is fixed.
- **Films.** The 16:9 film now shows the question answered with five numbered sources (12–16.5 s),
  the lens panel is closed, no scramble, no "0 folders", an end card with a line and a call to act.
  The 9:16 film is a real portrait composition, not the wide window in a tall box. Phone copies are
  13 MB each and match the masters.
- **First run.** The brain is no longer full, then gone, then regrowing. The film starts on the
  sign-in, shows "Welcome", sources, then the birth from nothing (`first-run.mp4` 7–19 s).

## Findings

**1. The app signs a proof for whoever answers on its socket path. (a) builders.**
`app/src-tauri/src/lock.rs` `Socket::call` asks `<home>/run/cortexd.sock` for a nonce and signs it
with the app key (`app_key::proof_for`, `header_for`) when the answer says `"trusted": true`. It never
checks who is on the other end of that socket. The record folder is writable by every process of
the user, agents included. The nonce is not bound to a connection or a purpose (`app_trust::Nonces`).
So, by reading the code (not run): a process of the user (1) moves the real socket file aside and
listens on the old path, (2) connects to the real service, hands the descriptor to a helper and execs
the genuine `CORTEX.app/Contents/MacOS/cortex-app` with a clean environment and no agent parent — the
service then sees the app's image on that connection (proven possible, bundle log step 5), (3) the
helper asks the real service for a nonce on that connection (allowed for an app image), (4) the
genuine app starts, reads its key silently (it is the trusted code), asks the fake socket for a
nonce, gets the real one with `trusted: true`, and signs it, (5) the helper sends
`GET /api/app/token` with that proof on the inherited connection. The proof verifies, the pinned code
hash matches, the class becomes `App`, and the helper holds the window's token — which over
127.0.0.1 "reads and acts like the person" (`api.rs` token guard). No password and no finger are
needed. This works the same way in a team build (`Pin::admits` is `true` for any team image).
`docs/SECURITY.md` item 10 says the exec race is "closed by the app's own key"; item 5 mentions only
phishing the password through a fake service. Fix: before it signs, the app checks the socket's
server (its audit token: the `cortex` program beside the app in the same bundle — team requirement,
or the same code hash pinned by the app), and the signed message names the route it is for. Add a
test through the bundle: a fake socket at the path gets no signature. Then correct item 10.

**2. The demo film's key answer is not yet a strong answer. (a)**
`demo-16x9.mp4` 12–16.5 s (same in `demo-9x16.mp4`): the panel reads "YOUR AI · No AI" and "Closest
passages in your record: [1]–[5]". It is a list of passages, not an answer. Source [3] is about running
pace ("one minute per kilometre slower than race…") — unrelated to a replication test — and [2] is a
retry question. A buyer sees the product's promise answered with an off-topic source and the words
"No AI". The fix report calls this "answered by Your AI with its 5 numbered sources"; that oversells
it. Other cuts:
- 18.5–20 s: the grid view is a full-frame field of tiny coloured dots. Under the word "sealed" (and
  in the phone copies) it reads as TV static. The round-1 "glitch pile" is still there in a new form.
- 0–1.5 s: "your AI forgets" is written over the label "ATLAS SYNC ENGINE 380"; labels overlap
  ("CAPACITIES CHATS 4" / "ATLAS-WEB 1"); two different "CLAUDE CODE CHATS" labels (4 and 1).
- 9:16 at 12–16 s: the answer sits in the top half in small type, the bottom half of the panel is
  black, the chord is cut off at the left. Readable, but not made for a phone.
- Still silent (music is phase 12; noted, not counted).

**3. The release window a buyer meets still shows build words. (a)** (`docs/screenshots/phase7/release-window/`)
- The lens panel is open by default with "lens needs embeddings · 0 / 21", and the sidebar says
  "Timeline LATER" and "FOLDERS LATER … This list comes later." on every page (`06`–`11`).
- `06-brain-born.png` (named "born") is an empty canvas with "0 originals from 0 sources" while the header
  says "21 entries". `unsigned-build/4-second-start.png` is the opposite: a full brain with "0 entries"
  and "0 originals". The round-1 contradiction is fixed in the first-run film, not in the window.
- `08-record-live.png`: "Calendar NOT BUILT YET — Phase 7: it needs your permission and the signed app",
  five "NOT BUILT YET / Later phase" rows, and a "· demo places" tag at the top on a real record.
- Brain labels do not match other pages: "ATLAS 5" in the brain, "atlas 19" in Numbers (`10-Numbers.png`).
- `10-Pulse.png`: the Ledger tile's last line is cut by the footer ("no day sealed yet").
- `10-Numbers.png`: the table builder still uses unstyled native selects.

**4. Advanced is quieter but still compares the wrong state. (a)** `settings/advanced.png`: the row
"Background, window closed ≤ 45 MB" is still highlighted with "NOW · 118 MB", and the explanation is cut
off ("The budgets hold for th…"). The still is a debug service read from headless Chrome with a DEMO
CORPUS badge. Take it from the release window (the DoD window run could) or hide the NOW marker
when no window is seen.

**5. The team-id build is only half proven, and two places disagree on what a team build is. (a)**
- The dry run is `cargo check --release`, not a build, and it prints "`cortex` (bin) generated 2
  warnings" under the team id (`spec07_release_dry_run.log`), although clippy is clean without it.
- The service is a team build only when the id is 1–16 ASCII letters or digits
  (`caller::app_requirement`); the app is "signed" whenever `CORTEX_TEAM_ID` is set at all
  (`app_key::TEAM`, `build()`). `release.sh` exports `APPLE_TEAM_ID` without checking its form. A
  secret with a stray space or newline gives a Developer-ID-signed app whose service runs the ad-hoc
  path and whose About says "Unsigned test build". Make release.sh stop on a malformed id, and use one
  test for both sides.

**6. Small doc and log slips. (a)**
- `docs/RELEASE.md` step 6 still says the update line and `POST /api/service/restart?after_update=1`
  are "still open in the code"; both exist (D-106, `p7_tests.rs`, `app/src/shell/UpdateLine.tsx`).
- `docs/logs/phase7/dmg_contents.log` is from 19:16Z, before this round (its "Read me first.md" is
  the old 5.3 KB INSTALL). The image testers get now is not listed.
- `dod_window.log` step 6 says "brain grows", but its own line shows 21 → 21 → 21 entries; the brain
  was born whole. `first_run_growing_brain.log` says the same ("born whole"). Name it "brain shown
  within 41 s" or show growth.
- `phase7_round2_f.md` row 1 says the built-in AI "runs in the unsigned build"; it is tested in a unit
  test (`helper_pin_tests`) and pinned in the bundle log, but never shown running in the package.

**7. Round-1 items not touched this round. (a)** As F's table says: per-task model menus and the
mode switch in Models, the memory-proxy column, `⌥⌘Q`, the encryption link, the extension's port
field, the menu-bar filled/hollow dot, "Forget them" for a source, several hub and pairing rows all
named "Claude Code", the research source [2] shown as KNOWN, the ten identical "READING" blocks in
`agent-ops.png`, overlapping brain labels. Small each, visible together.

**8. Owner items, not counted. (b)** Developer ID signing and notarisation (and the one hand check
that macOS takes `keychain-access-groups` for a Developer ID app without a profile, SECURITY owner
list point 2); real Claude Code following a lesson on camera; the proof on a foreign computer; Set Up
and lesson steps that need the owner's Touch ID (`dod_window.log` steps 4 and 8, OWNER); the real
chat-site selector check; the DoD proof step after 00:00 (`dod_run.log` WAITS — pending).

## The five fixes that would move the score most

1. **Close the socket relay (finding 1).** The app signs only for the real service: check the server's
   audit token before signing, and bind the signed message to the route. Add a bundle test with a
   fake socket at the path, and correct SECURITY item 10.
2. **Give the demo a real answer (finding 2).** Ask a question the demo record answers well, show it
   with the built-in AI's sentence (or label the No-AI list honestly as "closest passages" in the
   cue), drop off-topic sources, and replace the static-like grid shot under "sealed".
3. **Clean the release window's first impression (finding 3).** Lens panel closed by default, no
   "LATER / embeddings 0/21 / Phase 7 / demo places" on a fresh record, no empty "born" canvas and no
   full brain on zero entries; retake the release-window stills.
4. **Finish the team-build proof (finding 5).** A real `cargo build --release` with the stand-in id,
   zero warnings, release.sh refusing a malformed team id, one shared rule for "team build".
5. **Close the loose ends (findings 4, 6, 8).** Advanced still from the release window, RELEASE step 6,
   a fresh `dmg_contents.log` of this image, honest "shown/born" wording in the DoD logs, and the
   proof line after midnight in `dod_run.log`.
