# Phase 7 release polish — agent Q (`p7/polish`, D-119, D-120)

What a first-time buyer sees in the first five minutes: critic 7A round 2 (finding 3, finding 4, fix 3
and fix 5), D-111's release polish list, and the parts of D-099's list that could be checked quickly.

**How the stills were taken.** The Mac's screen was locked for the whole run (the owner is away):
`screencapture -l` cannot make an image of a window and the window's web view gives the
accessibility interface no texts, so the release window (`scripts/dod_window.sh`) could not be driven
or captured. A start of it on the `.dmg` of main's front end stopped at step 2 for that reason (no
window text in 213 s; the run was ended, its app and launchd job removed). The stills below come from
`scripts/first_look.mjs` instead: the same first minutes (a fresh invented home with the invented
Claude Code of the fixtures, a new record, "Bring it in" · No AI · Start) in headless Chrome against
the debug service, with a **production build** of the front end (no development-only words). "Before"
is main's front end at 1394640 (an extracted copy, `CORTEX_FL_APP`), "after" this branch; both from
the same script on the same kind of record (`docs/logs/phase7/d119_first_look.log`). The release-window
stills in `docs/screenshots/phase7/release-window/` are the earlier run's and serve as the "before" from
the real window; they are **not** retaken.

| Critic item | What changed | Proof |
|---|---|---|
| Lens open by default with "lens needs embeddings · 0 / 21" | The lens starts put away as its tab (a reopened window keeps it as it was left); the "needs embeddings" line is gone, the slider's title says it turns on once CORTEX has read the entries for meaning | before `release-window/06-brain-born.png`; after `polish/02-brain-lens-put-away.png`, `polish/03-brain-lens-open.png`; `firstImpression.test.tsx` "the lens on a new window" |
| Sidebar "Timeline LATER", "FOLDERS LATER … This list comes later" | Only built areas have a row; Folders keeps its heading and one line to the Brain's Folders view, no badge | before `release-window/10-*.png`; after any `polish/` still; `firstImpression.test.tsx` "the sidebar says no later" |
| Sources: five "NOT BUILT YET" rows, "Phase 7: …", "· demo places" | Only sources this version reads have a row; the rest are named once ("In a later version: Calendar, Document versions, Shell history, Browser, Design & media."); "demo places" only in development builds | before `release-window/08-record-live.png` (first_look before: 12 build words on Sources); after `polish/05-sources.png` (none); `firstImpression.test.tsx` "Sources says no …" |
| "Brain-born" with "0 originals" beside "21 entries" | While the birth holds the canvas the head says "Your brain is forming…"; the anatomy's answer is "Counting…" before the record's layout | before `release-window/06-brain-born.png` (first_look before reproduces it: "21 entries", empty canvas, "0 originals from 0 sources"); after `polish/01-brain-forming.png`; `firstImpression.test.tsx` "the canvas head …", "says Counting…" |
| Second start with 0 entries shows a full brain | A record with 0 entries and nothing coming in shows no brain, one line and "Add a source" | before `unsigned-build/4-second-start.png`; after `polish/06-empty-record.png` (0 entries after Start with no source; the second start itself was not reached in headless Chrome, see below); `firstImpression.test.tsx` "shows no brain …" |
| Brain "ATLAS 5" vs Numbers "atlas 19" | A region label counts the originals of its project/space/folder, a nerve branch all originals of its source (the newest sit on the cord); same inside a time window; source regions read "Claude Code · no project"; the hover card says "entries" | first_look before: "ATLAS 5 · CLAUDE CODE CHATS 2 · CLAUDE CODE 13" beside Numbers "atlas … 19"; after: "ATLAS 19 · CLAUDE CODE · NO PROJECT 2 · CLAUDE CODE 21", lens "21 originals", SPACES 21, Numbers 19 (`polish/02`, `03`, `04`); `anatomyCounts.test.ts` |
| Advanced: "NOW · 118 MB" on the 45 MB window-closed row, sentence cut "…hold for th…" | Read from outside the app window no row is "now"; head "read from outside the app"; the sentence wraps; the built-in AI's row has a short label | before `settings/advanced.png`; after `polish/07-settings-advanced.png` (from headless Chrome, i.e. exactly the outside case the critic saw); `settings/model.test.ts` |
| Lens answer text scrambles mid-view (critic, promo agents) | Decode within 0.3 s whatever the length (short texts keep 18 ms steps); a scramble cut short by a motion change ends on the words; same-question text changes swap | `design/Scramble.test.tsx` (3 tests); no new film was made |
| D-099: Pulse wall cuts its second row | Wall rows grow with their text (`minmax(150px, auto)`, no hidden overflow); the wall scene gives up height (17vh) | before `phase5/pulse/pulse-wall-1440.png`; after `polish/08-pulse-wall.png` (both tile rows whole at 1440 × 900; the third row starts at the ticker, the wall scrolls); `firstImpression.test.tsx` "Pulse wall …" |
| D-099: brain → Returns / Lineage go black ~0.6 s; Waves labels one band low; Stream drops Home; Quiet drops Medical | Not done: each needs the demo corpus record and frame measurements to verify; not quick | — |
| Fix 5: DoD window run from a fresh `.dmg`, retake release-window stills | `dod_window.sh` updated (entries from the canvas head; the born still once the birth runs; Settings → Advanced and Pulse wall stills; a build-words check on the sidebar's pages and Sources). The `.dmg` was built from this branch, but the run **could not happen** (screen locked) | `scripts/dod_window.sh`; `docs/logs/phase7/dod_window.log` unchanged (still the earlier run) |

## Numbers

- Rust, the worktree's own `target/`: `cargo fmt --check` clean; `cargo clippy --workspace --all-targets
  --all-features -- -D warnings` clean; `cargo test --workspace --all-features --no-fail-fast`:
  **1,487 passed, 0 failed, 14 ignored** (no Rust code changed; load 15–30 during the run).
- App: `tsc`, `eslint --max-warnings 0`, `prettier --check` clean; `vitest run`: **103 files, 827 tests
  passed**; the D-119/D-120 tests alone: 35 passed (`docs/logs/phase7/d119_d120_polish_tests.log`).
- `.dmg`: `scripts/bundle.sh aarch64` from this branch's last code commit, all four binaries arm64,
  `codesign --verify --deep --strict` inside the script.
- `scripts/forbidden.sh` clean; `check_no_test_unlock.sh` clean on the bundle's `cortex`; no symlink committed.

## Left

- The release DoD window run and new `release-window/` stills: run
  `scripts/dod_window.sh target/aarch64-apple-darwin/release/bundle/CORTEX_0.1.0_aarch64.dmg` on an
  unlocked screen (ports 7788–7790).
- The second start of an empty record was not reached in headless Chrome (the sign-in after a reload
  went into the start film and did not come back within 60 s); the empty state itself is shown after
  the first start and tested. The canvas holds on `counts.records === 0` on any start.
- D-099: the two dark morphs, Waves/Stream/Quiet labels, turned-view axes.
- Settings keeps its three "later" parts (08 §5.31 lists every part); the onboarding keeps "LATER" on
  "Use my AI subscription" (critic round 2 named it honest).
- With the lens put away, the canvas head and the brain are not centred in the free canvas (they keep
  the lens's room); small, not changed.
