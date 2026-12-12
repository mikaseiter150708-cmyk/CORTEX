# Phase 6 rework L — alive record, windows, animations, docs

Branch `p6/rework-alive`, 2026-12-11. Decisions D-087 (owner items b1–b7, calendar to phase 7, IMAP)
and D-088 (one living demo state). Shots: `docs/screenshots/phase6/alive/` (2880 × 1800, one debug build,
one invented record in a neutral folder). Films: `docs/videos/phase6/`. Logs: `docs/logs/phase6/`.

What is **staged**: the record is the demo corpus plus the invented rows of `POST /api/p6l/demo`
(`cortex_core::alive_demo`, D-088). The real No-AI code then ran over it: the night's consolidation,
the field classifier, the Range detectors, the Git and mail importers. The demo films play each sequence
on purpose (`#demo=seal|stamp|proof|idle`); live, the same code runs on the service's events.

| Critic item (phase6_criticA.md) | What changed | Proof |
|---|---|---|
| (a) 2 — four animations not mounted | Seal crystal (canvas particles + SVG edges, chain links, fingerprint), time-stamp beam from the status line's seal with PENDING → CONFIRMED, proof card folding into a seal and flying to the Activity corner, screensaver flight past 8 hubs with old thoughts. All on the engine clock; live on `seal.block`, `stamp.confirmed`, 120 s idle; "Prove this entry" in the Inspector | `docs/videos/phase6/{seal,stamp,proof,idle}-{full,calm,off}.mp4` |
| (a) 5 — source switches in the Bring-in hub | Files → Sources → Activity: Git, E-mail, IMAP; off by default; each switch is a ledger entry; later sources marked "not built yet", Calendar "Phase 7" | `alive/sources-activity.png`; `logs/phase6/spec17_t01-08_t16_t19.log` |
| (a) 5 — Day view | Review → Day: chats, mail, commits, notes of one day on one clock; turnable (drag, arrows, `0`); labels never overlap | `alive/day.png`, `alive/day-turned.png` |
| (a) 5 — witness list and seal strokes | Inspector → Witnesses: seal with 0–5 strokes, the reason in words, the list (DKIM, co-signature) | `alive/witnesses.png` |
| (a) 5 — RANGE / BRIDGES / TRANSFERS on Today and Pulse | Today: three numbers with plain lines, no rating. Pulse: the grid's own RANGE, BRIDGES, TRANSFERS tiles, now readable (a row grows with its text; small tiles in the label size, up to four lines) | `alive/today.png`, `alive/pulse-range-energy.png`; `logs/phase6/spec19_t08.log` |
| (a) 5 — energy tiles on Pulse | Mounted; b5: an unchecked factor is no source → "no reliable estimate · factors not checked yet" | `alive/pulse-range-energy.png`; `logs/phase6/spec12_t05-07_t19.log` |
| b3 — IMAP | Read-only client (EXAMINE, BODY.PEEK[]), TLS or loopback, password in the keychain; tested against a local fake server, which logs every command | `crates/cortex-core/tests/p6l_imap.rs`; `logs/phase6/spec17_t01-08_t16_t19.log` |
| (a) 8 — living demo state, full-size shots | One seeded record: brief with lessons, bridges, forgotten ideas, archive with Undo, strength; drift, break, comeback; proxy with one invented app on | all of `docs/screenshots/phase6/alive/`; the 640-px JPGs are removed |
| (a) 9 — window title of Today | "cortex — Today" (and "cortex — Day") | `alive/today.png`, `alive/day.png` |
| (a) 9 — "switch proxy.enabled on and restart" | A real Off/On switch, live; says whether 127.0.0.1:7777 listens or is taken | `alive/settings-proxy.png` |
| (a) 9 — "What can leave this Mac" cut | Wider side list; the table reads the proxy's real state ("on") | `alive/settings-leave.png` |
| (a) 10 — link popover "Untitled", double "v1" | Empty unnamed notes left out; every row says what it is and its date; one history row per version (a stale answer for another note is dropped) | `alive/write-link-popover.png` |
| (a) 13 — "Unconnected thoughts · Needs an AI" | No-AI bridges shown with "Found without an AI: far apart in time or space, sharing rare words", worded with the rarest telling words the pair shares (no stop, common or everyday words, English and German; a pair without one is no bridge), e.g. "Both talk about proofs and matte" | `alive/today.png` |
| (a) 14 — 50,000 new entries | New = recorded and written in the last day; an import's older history said apart ("Plus 50,040 older entries brought in by an import") | `alive/today-lower.png` |
| finding — quick capture | The panel no longer stretches to the bottom of the window | `alive/quick-capture.png` |
| retake — proof page | The static verifier with the fixture proof: P1–P7 OK, P8/P9 skipped (stamps need cortex-verify) | `alive/proof-verifier.png` |
| retake — Settings → Memory, Looking back | Retaken full size; Looking back shows a drift, a break and a comeback | `alive/settings-memory.png`, `alive/looking-back.png` |
| (a) 11, 12 — logs, PROGRESS, CHECKLIST | Logs per spec; phase-6 section in PROGRESS; CHECKLIST phase 6 ticked only with proof, three missing lines added | `docs/logs/phase6/`, `docs/PROGRESS.md`, `docs/CHECKLIST.md` |

Not done here, and why:

- **Calendar** (EventKit): moved to phase 7 by the main session (b3); needs the permission prompt and the
  signed app.
- **Benchmark with a real model** (b1), **proof on a foreign computer** (b2), **signing key and second
  device** (b6): owner items. The lesson replay runs a scripted model; the log says so.
- **Witness strokes above 1**: public stamps are off (and need the network), so every entry stops at 1
  once sealed — and at 0 while its day is open, as in the shot. The ladder 1 → 5 is proven by test
  (spec 17 test 7), not by a picture.
- **Whisper** (b4): unchanged, the model path is set by hand.
- **Hero band, anatomy polish, Council/Code views**: agents A and V.

Checks on this branch (2026-12-11, load average 40–190 from three agents and the model eval):

- `cargo fmt --all -- --check`: clean. `cargo clippy -p cortex-core -p cortex --all-targets --all-features -D warnings`: clean.
- `cargo test -p cortex-core --no-fail-fast`: 1,055 passed, 3 failed — the three `builtin.rs` tests need
  `target/debug/cortex-llm`, the llama.cpp helper this worktree never built (`cargo test --workspace`
  builds it). Not touched here.
- `cargo test -p cortex --all-features --no-fail-fast`: 184 passed, 17 failed, 5 ignored. Nine are the
  same missing helper (`builtin_tests`). The eight others (4 `hooks_api` timing tests, `sec23_t03`,
  `sec23_r04`–`r06`: "the fixture process gave no answer" under load) pass when run alone: 17 of 17.
- `app/`: `tsc --noEmit`, `eslint --max-warnings 0`, `prettier --check`: clean; `vitest run`: 26 files, 253 tests passed.
- `scripts/forbidden.sh`: exit 0. `scripts/check_no_test_unlock.sh` on a fresh release build: exit 0.

Fix round after the coordinator's look (2026-12-11 evening): all 15 shots retaken from the same record, each
waiting until the start screen is gone and the page's own content is in. `today.png` shows Today with the title
"cortex — Today"; Pulse shows RANGE once (the duplicate section is gone), its small tiles and the MODELS tile are
no longer cut, and `pulse-range-energy.png` is now a full-size crop of that part of Pulse. The proof page's drop
box no longer overlaps its text (`display: block` on the label). Films not retaken.
