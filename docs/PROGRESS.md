# Progress

Honest state per phase (`spec/01_vision_prinzipien.md` §4.13). Nothing here is rewritten later.

## Phase 0 – Preparation · closed 2026-12-02

Proven:
- Plan: `docs/PLAN.md`; decisions D-001 … D-011 in `docs/DECISIONS.md`.
- Schema: all "Schema-Ergänzungen" (02, 04, 05, 06, 07, 11, 12 Pulse, 13 Council) reconciled with 03;
  migrations V0001–V0008 apply cleanly to an empty SQLite with foreign keys on: 145 tables
  (`scripts/check_schema.py`). The core DDL is copied verbatim from 03 by a generator (D-003).
- Workspace: Cargo workspace with the lints of 01 §4.5, app scaffold with strict TypeScript,
  ESLint strict-type-checked, Prettier, Vitest; cargo-deny with the licence allow-list.
- Gate `scripts/gate.sh` green on 2026-12-02 (schema, fmt, clippy `-D warnings`, cargo test,
  cargo-deny, tsc, eslint, prettier, vitest, forbidden patterns, private-data guard on fixtures).
  Tests: 11 Rust (5 demo generator incl. a seed × size regression, 1 doctest, 5 scaffold),
  3 Vitest.
- Demo generator: 50,000 records, 1,900 conversations, 7 spaces, 40 projects, 15 planned lessons
  (12 corrections, 3 keep-doing), 4 changing facts, 16 ideas, 12 dead ends, evening peak at 20 h.
  Same seed → same SHA-256 (`bec441e4…d36` for seed 20261202), checked twice and after moving the
  time code from chrono to jiff (D-010).
- Fixtures: 56 invented files for every source in 04 "Tests & Abnahme" (`scripts/make_fixtures.py`);
  DOCX and PDF open in macOS tools; no real names or paths (guard script).

Open polish from the last critic (not blocking, carried into phase 2):
- Snippets in a narrow ENTRY column can end before the match; the excerpt window should start just
  before the first hit (server-side snippet offset).
- Title bar names the view "Brain" while phase 1 shows the list; phase 2 brings the real view.
- Scrollbar thumb is permanent in WebKit; 08 §2.10 wants it on scroll/hover only.
- Capitals in labels are typed in the source in places; 08 §2.4 wants `text-transform`.
- Inspector: one line on the difference between the entry seal and the day block, and a note that
  verification from the inspector arrives later; "200+" wording for paged results.

Known gaps:
- CI runs locally only. `.github/workflows/ci.yml` is written but needs a GitHub repository
  (open question 2 in the plan); "CI green" means the identical local gate.
- `archive/zipslip.zip` and `archive/bomb.zip` are created inside the phase-3 tests, as 04 says.
- `voice/memo.m4a` is 6.8 s instead of the 8 s in 04 (one sentence of text-to-speech).

Not verified:
- Intel Mac (no device); the x86 CI job is defined but has not run.
- No independent critic in phase 0: it has no screens (critics start with phase 1 screenshots).

Disk: 12 GB free at the start; the build uses ~0.4 GB so far.

## Phase 1 – Foundation and seal · design closed 2026-12-02 (critic 8/10), three acceptance steps wait for the owner

Proven (tests in the gate unless noted):
- **Seal format.** `cortex-verify` reproduces TV-1 … TV-8 of 06 byte for byte and agrees with the
  normative `ref.py`; Merkle self-test n = 1…64 with flipped bits; 100,000 salts unique.
- **Time stamps.** Real RFC 3161 answers from FreeTSA, DigiCert and Sectigo for the TV-7 digest
  verify against pinned anchors with the same decision as `openssl ts -verify`; foreign imprint,
  wrong nonce, flipped TSTInfo byte, expired signer (own test CA), non-critical EKU and a root only
  inside the token are refused. `hello-world.txt.ots` parses and serializes byte-identically and
  reaches its Bitcoin header (two explorers agreed); parser limits hold.
- **Proof packages.** Deterministic `proof.zip` (byte-identical twice, < 60 KB, PDF < 30 KB);
  reveal, sealed and reveal-file variants; zip slip and zip bomb → exit 3; pending OTS only → 2;
  `verify.py` agrees. End to end in `cortex-core`: seal a day → RFC 3161 stamp (local test TSA) and
  OTS pending → verify green → export → `cortex-verify` VALID → OTS upgrade to Bitcoin → VALID.
- **Ledger.** SQLCipher (no plaintext canary in the file, wrong key refused), 03 pragmas,
  checksummed migrations (`E_MIGRATION_TAMPERED`), V1–V15; tamper tests 12–21 each red with the
  expected check, triggers 22–25 refuse, atomic append, clock 1 h back clamped with `clock_skew`,
  DST days (23 h / 25 h), zone fixed at genesis, late sealing.
- **Import.** Redaction: all 47 positive fixture lines found with the right type, 0 of 62 negatives
  touched, no secret in records, FTS, envelopes. Claude Code sessions, sub-agents, denials,
  commands, memory files with new versions, partial lines and live tail; verified rule (live vs.
  10 min late vs. 2024 vs. 2099); resume after a crash adds nothing; pause/resume; crash loop.
- **Numbers (release build, demo corpus):** 11,993 records imported in 3.5 s (3,412/s), search
  p50 0.58 ms / p95 2.4 ms, full verify 0.10 s. 49,957 records: 3,093/s, search p95 33 ms,
  verify 0.57 s. Budget is 150 ms.
- **Service.** `cortexd` on a 600 socket (same uid only) and 127.0.0.1 only; token, Host 421,
  Origin 403 and event tickets checked by `scripts/check_doors.py`; second instance exits 0;
  launchd agent restarts within 10 s after `kill -9` (`scripts/launchd_test.sh`, test agent removed
  afterwards). CLI exit codes, human only at an interactive terminal (`--as-human` → 2).
- **Window.** Tauri 2 window with native title bar, zones A–D, records list with paging, search
  with the gradient line, inspector, breakpoints of 08 §4.8. Screenshots in
  `docs/screenshots/phase1/`. Ten independent critics, each fresh and given only the spec, the
  screenshots and D-021: 5 → 6 → 7 → 7 → 7 → 7 → 7 → 7.5 → 7 → **8/10** (round 10 passes the
  00_START bar). Blocking findings fixed on the way: seal word contrast (4.5:1), day-block seal
  states per 08 §3.18, one provenance line, full text of long entries, header/column alignment in
  WebKit (sticky header inside the scroller), whole-row list height, inert placeholders tagged
  `LATER`. Rounds partly contradicted each other (Find field vs. icon at ≤ 959 px); where they did,
  the spec decided. Deviations are recorded in D-021.
- **Screenshot evidence.** Headless Chrome with all paint stages run before the shot, plus an
  off-screen WKWebView render (`webkit-1440.png`, the Tauri engine). The real window is captured
  only when it is on screen; the owner's hidden window is never brought forward.

Real data (owner's yes on 2026-12-02, details in D-023):
- **Real Claude Code history** → separate test record `CORTEX-realtest`: 151,332 records from
  12.9 GB in 543 s, verify OK, redaction held, search 5–15 ms.
- **v1 record** → backed up (checksum-verified, read-only), verified with the v1 rules on a copy
  (OK, 171,343 entries), bridged into `CORTEX-v1bridge-test` (all 171,343 records, genesis bound to
  the v1 head, v2 verify OK). The original is byte-identical to before.

Still waiting:
- **First real public stamp.** Turning stamps on is accepted only from the owner's terminal or the
  app (06 §4.1); the owner runs `cortex timestamps on` for the dev record, the stamp follows after
  the midnight seal.
- **Check on another computer.** No second machine here; `cortex-verify` is a standalone binary
  with no CORTEX dependency, the CI job `verify-standalone` exists but has not run (no repository).

Known gaps:
- Keychain via the legacy API (unsigned builds, D-019); Touch ID lock and strict mode are later.
- Playwright e2e and visual regression are not set up yet; screenshots come from headless Chrome
  and WebKit (`scripts/shots.sh`), the real window via `screencapture -l` when visible.
- Proof certificate uses PDF base-14 fonts (D-016). Bridge for the v1 record is designed (D-014),
  not built, because it would read real data.

## Phase 2 – The fog · closed 2026-12-03 by the owner's decision (last critic: look 6, motion 6)

The owner closed the phase after critic round 8 ("close and write report"). The 00_START bar of a
critic ≥ 8/10 for look **and** motion was not reached; see "Critic" below and D-041.

Built (details in PHASE2_PLAN and D-024 … D-040):
- **Engine.** WebGL2 ping-pong simulation (fixed h = 1/120, springs, curl flow, morph anchor a(τ)
  with swarm bow, magnet, 8 shock waves, breathing, pendulum), instanced sprite points, HDR + bloom +
  composite, DOF, picking, quality governor Q0–Q5. WebGPU compute path with the same results
  (`scripts/simtest.sh`: WebGL2 = WebGPU, both within 2.3·10⁻⁶ of the CPU reference; still equal
  after every uniform change of this phase). Film mode: virtual clock for engine, UI clock and CSS
  animations, so every recording is frame-exact.
- **Forms.** Anatomy (the original layout of 09 §5.1 with the real atlas brain as ~65k lit
  structure nodes, nodes only: D-031, D-033), Grid (cube in 3D), Ribbon, Wheel, Spheres, Shells
  (azimuth sectors, empty shells as thin rings), Clusters 2D/3D (rim rings), Folders; one broken
  whole-record time axis for histogram, Ribbon, Folders and scrub (D-038).
- **Motion.** Morph with stagger, flight, redirect; Full / Calm / Off as three distinct modes
  (Off = 240 ms crossfade with camera snap, Calm ≈ 0.8 s without flow); every switch at a morph start
  eased (sizes per particle, base size, structure, aperture, labels, rings: D-039, D-040).
- **Signatures and demos.** Boot (heartbeat, burst, line draw, text scramble of every region,
  rolling counters), birth (cord, brainstem, firework crown, sparks with split-flap counters), morph,
  2D ↔ 3D, click wave, magnet, search wave, time scrubbing, panels; `cortex demo <name>`.
- **Camera (spec 16).** Orbit with roll, zoom on the cursor, inertia, ViewCube, fixed views,
  keyboard, bookmarks (`camera_bookmarks`), resize compensation.
- **Interface.** Lens panel with all sections, inspector with context and history, mini histogram
  with brush, VIEW drawer with saved views.

Measured:
- **Frame time (M2 Pro, Chrome/ANGLE Metal, GPU-synced, 2880×1800).** WebGL2 full engine:
  100k 2.2 ms, 200k 2.7 ms (2.6 ms in a morph). WebGPU 200k 1.8 ms. Spec 16 test 7 (≥ 45 fps WebGL2,
  ≥ 60 fps WebGPU at 200k) holds on frame time; there is no tissue mesh to add (D-031). No M1 here.
- **Real-time demos (headless Chrome, 60 Hz, 2026-12-03).** boot p50 16.7 / p95 18.3 / max 18.3 ms,
  0 % missed; morph p95 18.2, max 36.7, 0.7 % missed; search p95 18.5, max 41.3, 1.3 %; scrub p95
  18.5, max 34.6, 2.1 %. The bar "no frame > 16.7 ms in the standard mode" is **not** met in these
  runs: single long frames come at layout arrival and in the search; not profiled further.
- **Spec 16 tests.** 2, 3, 4, 5, 22 green (`scripts/camera_tests.mjs`: zoom on the cursor < 2 px,
  inertia stops in 1.38 s, pitch 89°, distance 1.05 × hull, cube L in 700 ms within 0.26°, bookmark
  difference 0). 6 holds by construction (DOM labels never mirror; far side hidden in Anatomy).
  23 holds (labels and answers carry no health statements). 13 works (pinned regions kept) but the
  original layout does not use it (D-033). 12 and 16 are superseded by D-031/D-033 (no tissue; data
  sits on the atlas cortex). **Open:** 8 (About screen naming the atlas source and licence; the
  LICENSE file exists), 9 (reproducible hash of the Blender build not checked), 1 (all views of 12–15
  rotatable belongs to phases 5/6).

Evidence:
- 20 videos in `docs/videos/phase2/` (Full: boot, birth, morph, dimension, click, magnet, search,
  scrub, panels; Calm: boot, morph, click, magnet, search, scrub, panels; Off: boot, morph, click,
  search), 30 fps, frame-exact film mode, recorded after the round-8 fixes.
- 13 stills in `docs/screenshots/phase2/` (Anatomy, the seven other forms, Clusters 2D, search,
  drawer, inspector).

Critic (independent subagent, given only the stills, the videos, the spec sections and the
decisions; eight rounds):

| Round | Look | Motion | What it found (blocking, short) |
|---|---|---|---|
| 1 | – | – | first pass (scores not carried into this log; its findings were fixed before round 2) |
| 2 | 6 | 5 | glow pop at ≈ 4 s (governor in film), canvas jump on panels, Off/Calm not distinct, boot |
| 3 | 7 | 5 | first-frame flash in Calm/Off, Off camera motion, Calm too long, scrub pop, crown colour, fog |
| 4 | 8 | 6 | one-frame jump on click, Off still turning, rings/labels blinking, boot black frame |
| 5 | 8 | 7 | panels see-through while fading, Off overlays popping, no boot choreography |
| 6 | 8 | 7 | scrub lag, histogram not over the whole record, boot frame 0 not black, magnet invisible |
| 7 | 8 | 6 | morph-start brightness cut, Calm as long as Full, birth crown a fog |
| 8 | 6 | 6 | forms framed small (regression of round 7), remaining morph-start cut |

Every blocking finding of rounds 2–8 was fixed and recorded (D-034 … D-040); the round-8 fixes were
measured (crown brightness at a morph start −0.2 %, −1.9 %, −3.4 % over the first three frames instead
of −11 % in one; forms framed from their data again) but not judged by a ninth round. Several rounds
found new faults in places earlier rounds passed, and two of my fixes caused regressions (rounds 7→8).

Not met or left open (carried into later phases):
- Critic ≥ 8 for motion (best 7, last 6) and the last look score of 6 after the framing regression.
- Frame budget: occasional frames of 35–41 ms in real-time runs.
- Minor critic points not addressed: label collisions on small clusters and spheres, white cores
  in dense forms (Shells, Grid centre), Ribbon axis without an axis line, scrub counts not reaching
  the lens answer and region labels, magnet give (≤ 6 px by spec) hard to see in a film, boot
  brightening until ≈ 2.2 s, Calm boot ≈ 1.2 s instead of 0.9 s, crown dimmer than the cord.
- Spec 16: About screen with atlas attribution (test 8), reproducible Blender build hash (test 9).
- From phase 1: first real public stamp (owner's terminal), check on another computer.

## Phases 1 and 2 – brought up to the spec · 2026-12-03 (after the close)

On the owner's word ("passe phase 1 und 2 noch so an wie es muss") the open points of both phases were
worked through before phase 3 went on. Decisions: D-042, D-043.

Phase 1, closed now:
- Search excerpts start at most 18 characters before the first hit (`lead_to_hit`, unit-tested).
- The scrollbar thumb shows only while the pointer is over its area; 4 px in the lens (08 §2.10).
- Capitals come from CSS (`text-transform`); the source carries normal case (08 §2.4).
- The inspector says in one line what the seal and what the day block fix.
Still the owner's (unchanged): the first real public stamp (`cortex timestamps on` from the owner's
terminal) and the check of `cortex-verify` on another computer.

Phase 2, changed:
- **Frame time.** Stagger ranks in O(n) instead of a sort of 77k points; sizes morph only for points
  whose size changes; the canvas head counters are their own components; result rows render deferred.
  Morph demo, real time, before the parallel agents loaded the machine: p95 17.5 ms, max 19.3 ms, 0 %
  missed (was max 36.7 ms). Search, scrub and click still had single frames of 41–52 ms in that run;
  their causes were addressed afterwards (counter components, deferred rows) but **not measured again**:
  every later run was taken while other compilations loaded the CPU and is not valid. A further try
  on 2026-12-03 after the agents had finished gave p50 33 ms at quality levels Q0–Q2 — also not valid:
  other work of the owner (a Blender render on the GPU, uploads, a virus scan) held the machine. The
  measurement is still owed and needs a quiet machine.
- **Boot** settles by 1.82 s (bar 2.0 s), Calm's boot by 0.87 s (bar 0.9 s); frame 0 is black and the
  counters roll 00,000 → 5,558 → 12,210 → 14,661 → 15,011 between 0.8 and 1.5 s.
- **Scrub.** Label counts, the Anatomy answer and the Spaces count follow the time window; labels of
  groups with nothing in the window fade; the split-flap flips each changed digit once (≤ 300 ms).
- **Labels** keep off other groups' discs and the canvas head, and brighten within 120 px of the pointer.
- **Exposure.** A controller on the 99.5th percentile of a fine bloom mip lowers a locally dense form
  (Shells measured 0.90 against 0.20–0.35 for the others); it pauses in morphs and searches.
- **Birth.** One unbroken growth: cord, then brainstem from 2.5 s, branches wait for the fill front, the
  crown launches from the head of the brainstem and takes 4 s.
- **Search in Calm** eases over 120 ms (−2.6 %, −6.8 %, −4.2 % per frame instead of −50 % in one).
- **Click.** In recordings the picture is redrawn in the frame a panel opens (Off: inspector and
  re-centred picture together); "Loading…" shows only after 200 ms.
- **Time axis.** Month ticks only inside stretches with entries.
- **Spec 16.** Test 8: About in the VIEW drawer names the atlas source and licence. Test 9: the Blender
  build run twice gives byte-identical files, equal to the committed ones.
- **Checklist.** Phase 2 ticked in `docs/CHECKLIST.md`; three boxes stay open because they need phase 3
  data (UMAP / lens coordinates, the Anatomy ↔ lens arrangement, note and evidence in the detail column).

Critic round 9 (fixed checklist of the earlier blocking faults plus a fresh look): **look 8, motion 7**;
seven of ten checklist lines passed. Its six motion faults (boot counters, split-flap, birth, Calm
search, click in Calm/Off) are fixed and were checked on recordings by measurement (D-043), but **no
further round has judged them**. The phase-2 bar (≥ 8 for look and motion) is therefore still not shown
to be met.

Known and left: the mid-morph brightness dip; rings and labels arriving ≈ 1.2–1.4 s after a morph start
(09 §3.5: 0.9 s and 1.05 s); labels sitting on their own disc instead of outside the ring; the crown
dimmer than the cord (the owner approved this look); one frame of buffer reallocation when the inspector
changes the canvas width; nine navigation items still tagged "later".

## Phase 3 – The brain · built 2026-12-03/04; acceptance partly proven, partly the owner's (D-056)

Built (stages 3.1–3.11 of `docs/PHASE3_PLAN.md`, decisions D-046 … D-050; all merged into `main`):
- **Importers.** The 15 kinds of phase 3 (codex_cli, gemini_cli, antigravity, cursor, windsurf,
  claude_export, chatgpt_export, gemini_takeout, markdown, obsidian, docx, pdf, image) plus csv, text and
  web, each with fixtures and tests, behind one registry entry (`cortex detect`, `cortex import auto`,
  job `import_path`). Re-exports as dated layers (D-048).
- **Hub.** Discovery from one injectable home, hub states and actions, Record Live gaps, export requests
  with the Downloads watcher, exclusion rules (S4 in `store_batch`), "Not mine" with undo; page
  Files → Sources.
- **Chunks and vectors.** Chunking by the rules of 04 §5; embedding step with fake and Ollama providers,
  model change with a building set, exact cosine search, int8 compaction.
- **LLM layer.** Modes, provider interface (Anthropic / OpenAI / Ollama clients tested on literal JSON
  only), send gate, budget, estimate with confirmation, call wrapper with validation ladder and cache.
- **Memory steps as jobs.** classify (rules, centroids, keywords) → detect/merge lessons → facts
  (extract, resolve entities, reconcile, contradictions to the Inbox) → preferences and decisions →
  directions and dead ends → outcomes → notes (incremental versions, Markdown vault, sync back as amend)
  → auto folders (HDBSCAN, No-AI fallback) and tagging schemas with estimate and yes. Each step has a
  No-AI path; each model path is tested with scripted answers only.
- **Views.** Lessons, Inbox, Directions & Dead Ends, Spaces, Ledger, Files → Sources; screenshots in
  `docs/screenshots/phase3/`.

Acceptance (spec 10: "gold set reaches the values of 05; 20 real lessons ≥ 80 % correct; original words
provably unchanged"):

**1. Gold set (05 §20.4).** The targets are written for API mode (a real model) and are to be reached
in a nightly live run. No model is wired into the service and no network or API call is allowed here,
so they **cannot be measured yet**. What can be measured: the No-AI path, and the model path with
hand-written scripted answers (that checks the pipeline — windows, handles, quote check, storing — not a
model's judgement). Measured on 2026-12-03, `cargo test -p cortex-core --test <name> -- --nocapture`:

| Objects | Gold cases | Target (API mode) | No AI, measured | Scripted answers (pipeline) |
|---|---|---|---|---|
| Lessons | 31 (G01–G12, L01–L07, N01–N10, R01–R02) | P ≥ 0.85, R ≥ 0.80, severity ≥ 0.70, FalsePos 0 | P 0.846, R 0.917 (pairing by case and polarity; no embedding model for the cosine ≥ 0.80 pairing); with the key words in the rule P 0.692, R 0.750; 1 false positive in a negative case (N09); L07 missed; severity not measured | P 1.000, R 1.000, severity 12/12, scope 12/12 (cosine of the fake embedder) |
| Facts | 10 (F01–F06, G05–G07, G11), 20 facts | P ≥ 0.80, R ≥ 0.70 | P 1.00, R 0.25: the 5 rule facts (all the rules can reach), 0 false | P 1.00, R 0.95, fields 1.00 |
| Directions | 15 (D01–D10, G03, G04, G08–G10) | P ≥ 0.75 | P 1.00, R 1.00 (5) | P 1.00, R 1.00 |
| Dead ends | same | P ≥ 0.75 | P 1.00, R 0.67 (D03's rejected option needs a model) | P 1.00, R 1.00 |
| Preferences | same | – | 4/4 as Inbox candidates, none active | 4/4 |
| Decisions | same | – | 3/3 as Inbox candidates, none active | 3/3 |
| Outcomes | same | – | 1/2, as questions to the person (G09 needs a model) | 2/2 |
| Kind / space (classify) | 59 records, 12 conversations | none in §20.4; §4.2: rules decide ≈ 40 % | rules decide 56 % (33/59), 0.848 correct among those; kind right on 45/59 overall; space assigned 29/59, all 29 right | – |

Read honestly: the No-AI lesson path misses the lesson precision target (0.846 < 0.85) and the zero
false positives on negatives; facts recall without a model is 0.25 by design (05 §2.2: no prose facts
without a model). All gold files were written next to the code they test; they are not an independent
measurement. Nothing was tuned to pass for this report. `eval_extraction` as a job with `eval_runs` and
a report in `docs/eval/` (05 §20.5) is not built.

**2. Original words unchanged — proven.** `crates/cortex-core/tests/phase3_acceptance.rs` imports the
demo corpus (1,200 records) plus a Markdown folder and a ChatGPT export through the registry, snapshots
every record's words and seal (text, hash, fingerprint, ledger seq, times, speaker, version, visibility)
and every ledger entry, then drives the service's job chain job by job (chunk → embed → classify →
detect/merge lessons → extract/resolve/reconcile facts → prefs/decisions → directions → outcomes → notes
with the vault → folders) — twice in a row, once in No AI exactly as the service runs and once with local
(fake) vectors. Afterwards all 1,225 records and every earlier ledger entry are byte-identical, no record
came or went, and the deep verify (every hash again from its text) is ok. The chain built on the way
(No AI): 1,244 chunks, a kind for every record, 19 lessons, 85 entities, 8 facts, 17 memory candidates
(preferences and decisions waiting for the person), 45 directions, 9 dead ends, 23 notes, 3 folders, 35 Inbox cards.

**3. 20 real lessons ≥ 80 % correct — the owner's.** It needs the owner's record and judgement and was
not run here. `scripts/lesson_sample.sh` asks the owner's running service over its socket (read only,
nothing leaves the Mac), draws 20 random active lessons with their evidence into a local Markdown file
(mode 600), and `--score <file>` counts the marked verdicts against the 80 % bar. It was tried against an
invented stand-in service only. Note: the real record has been built in No AI, so its lessons are
template lessons (confidence ≤ 0.4); the sample judges those.

Quality gate (`SKIP_RAMGATE=1 scripts/gate.sh`; the memory step needs a visible window and was left
out): schema, fmt, clippy, cargo deny, tsc, eslint, prettier, vitest (215), forbidden patterns and
fixtures green; cargo test 804 passed, 2 ignored. **Not green:** the wall-clock budgets of the hook
tests (07 §5, `hooks_api` unit tests and `hooks_cli`, from `p4/hooks`) fail while the Mac is loaded by
the parallel builds of other agents (load average 30–160 tonight): 7 of 813 failed in the last full
run (270–780 ms against a 200 ms plan; stop p95 99 ms against 60 ms). The same tests pass alone and as
the whole `cortex` unit-test binary at load ≈ 65, and passed in an earlier full gate run. The budgets
were not loosened (a question of 07, not of this stage); a run on a quiet machine is owed.

Fixed in this stage: the hooks test started its service under `target/hk/…`, whose socket path was too
long in worktrees with long names (`daemon.socket_path_too_long`); test services now live in a short
temporary folder. `gate.sh` takes `SKIP_RAMGATE=1` and then says the gate is not complete. The gate
was red on `main` in "forbidden patterns": unsafe code outside `src/ffi/` (Touch ID and keychain in the
shell, macOS system calls and the snapshot map in the service, SQLite's heap counters) — moved unchanged
into `src/ffi/` files, and the check now applies the ffi exemption the rule names; and a false hit of the
`any` pattern on the prose "All: any AI" — the pattern now looks at type positions only (and catches
`f(): any {` and `<…, any>`, which it missed). React warned of a `<details>` inside a `<p>` in Settings;
that line is a `<div>` now.

Open:
- Gold targets in API mode and locally (8b): need a provider the owner chooses, a budget and the
  nightly live run; `eval_extraction` job and report format of 05 §20.5.
- The 20-lesson sample (owner).
- Critic round on the phase-3 view screenshots (3.11 "done when"); not run.
- From the packages: bundled ONNX embedding model and `vec0` index; API embeddings; no provider factory
  in the service (only No AI runs); menu-bar switch for Record Live, file drop on the window, "Locate…",
  notifications, "Forget them"; live variants of the new importers, `attachments` table,
  `conversation_versions` rows; battery pause of embedding; shingle check and unknown-name detection in
  the send gate; the demo importer brings no spaces, so classification on the demo record assigns none.

The owner must: run `scripts/lesson_sample.sh` on his record (service running, record unlocked), mark
the 20 verdicts, run `--score`; choose a provider and budget before any model path (and the live gold
run) can be measured.

## Phase 4 – Connection to the AI · built 2026-12-04; acceptance automatic part green, the video is the owner's (D-057)

Built (five packages, all merged into `main`; contracts in `docs/api/recall.md` and `docs/api/agents.md`):
- **Recall engine** (`p4/recall`, 05 §18–§19): query understanding, visibility mask, BM25 / vector /
  graph / project / recency channels, RRF with the §18.5 multipliers, rule-based re-ranking (MMR,
  neighbours, coverage), mandatory lesson share, packer and `<cortex_memory>` format, `recall_log` /
  `recall_items` with `mark_triggered`, feedback, results cache; Ask with evidence (No-AI answer without a
  model). Routes `POST /api/recall`, `/api/ask`, `/api/recall-log/{id}/feedback`.
- **MCP server** (`p4/mcp`, 07 §2): Streamable HTTP on `/mcp` and the stdio bridge (`cortex mcp`, 3.3 MB),
  sessions, client identity (token binds the client; process chain and signature for stdio), approvals,
  space rights in the SQL, rate limits, confirmations with elicitation, all tools of 07 §2.8 with
  contract tests, resources, prompts, completions, progress, cancellation; config writers for eight
  clients with golden files.
- **Claude Code hooks and CLI** (`p4/hooks`, 07 §3–§4): `cortex hook <event>` (fail open, exit 0, 250 ms
  cut), service routes `/api/hooks/*`, project detection, per-session deduplication, installer on a
  given settings file with backup and diff, `cortex hooks install|uninstall|status|test`, the commands of
  07 §4.3 with the exit codes of §4.2 (commands of later phases answer exit 6 and name their phase).
- **Pages** (`p4/ui`, 08): Your AI column with Talk-to-it commands, banner and Undo; Ask with citations;
  Recall Log; Memory Inspector; Set-Up screen; tutorial steps; the AI animations (films in
  `docs/videos/phase4/`).
- **This package** (`p4/finish`):
  - *Agent approval in the shell* (07 §2.3): `app/src-tauri/src/approve.rs` follows the service's event
    stream on the socket, shows a native panel ("Claude Code wants to read from your record. Passages it
    reads will be sent to Anthropic. …": Allow with Touch ID · Not now · Never), runs the owner check
    with the reason "allow Claude Code to read from your CORTEX record" and only then posts
    `allow` with `via: touch_id` over the socket. Open requests are shown after a start, a reconnection
    and an unlock (`GET /api/agents/approvals`). The hooks now open a real request too. 9 shell tests
    with fakes (finger ok / wrong / cancelled / no sensor, Not now, Never, one panel per request, the
    chunked event stream, a real socket).
  - *One tool door* (07 §4.3): `POST /api/tools/{name}` and `cortex tool <name> [--json] '{…}'` through
    the MCP server's dispatcher; parity test over **all 50 tools**: two services with the same record,
    each tool over MCP and over REST, equal answers (ids, times of day and token counts normalised).
  - *Set-up routes* the pages call (`setup_api.rs`): detect, preview / apply / remove, snippet, revoke,
    `cortex` command, `setup.completed_version`, tutorial (answers "not available yet"); only in the
    discovery roots, never the real home on a development or test service — the hooks' install routes
    follow the same rule now.
  - *End-to-end proof without a real AI* (`crates/cortex/tests/phase4_e2e.rs`, below).
  - *CLI commands that are tools* reach their tools now: until the tool door existed they answered
    "not offered yet"; with it, a dry run of the owner's steps showed `cortex correct` refused
    (`as_machine` is no tool field), and `ask`, `note`, `outcome`, `open --window`, `directions --status`
    sent fields the schemas do not know. Fixed; the end-to-end test runs twelve of them against the
    service. `cortex note new` answers exit 6 (hand-written notes come with the Write editor).

Acceptance (spec 10: "a known lesson is handed in automatically in Claude Code and followed (video);
recall < 300 ms p95; all MCP tools with contract tests green"):

**1. Automatic stand-in for the video — green.** `phase4_e2e.rs` builds a record with the person's
correction ("No, not npm! In this repo we always use pnpm to install packages."), makes the lesson
through the lessons store exactly as the detection does (candidate → lesson with the person's words as
evidence), the person confirms it (`POST /api/lessons/{id}/confirm` from a terminal), starts a real
service (`cortex daemon`, port 7784, invented home) and plays Claude Code's side with the real hook
binary and the stdin JSON of 07 §3.2. Before the approval nothing leaves and a request is open; it is
allowed the shell's way (socket, `via: touch_id`); then every `cortex hook prompt` of a new session
carries `[high] Use pnpm, never npm, to install packages in this repo. … [L:…]` in `additionalContext`,
the recall log has the hook reads with the exact text that went out, and the lesson's trigger count went
0 → 10. Debug build, process start to exit: prompt hook p50 10 ms, p95 14 ms.

**2. Numbers on a release build** (`cargo build --release -p cortex`; a release service on port 7784 with
an invented home, 100,000-entry demo record from `cortex-demo --records 100000`; measured 2026-12-04 at
01:03 while other agents' builds held the Mac at load average 21–29 — not a quiet machine):

| Path | Budget (07 §3.1, §5) | p50 | p95 | max |
|---|---|---|---|---|
| `recall`, `scripts/recall_bench.py latency --rounds 3` (150 calls; rounds 2–3 may hit the results cache), in the service | 300 ms | 2 ms | **29 ms** | 49 ms |
| same, wall clock over HTTP | – | 3.1 ms | 30.6 ms | 120 ms |
| `cortex hook session-start`, process start to exit, n = 50 | < 300 ms | 11.5 ms | 14.1 ms | 16.9 ms |
| `cortex hook prompt` (every one with context) | < 300 ms (recall < 200) | 14.3 ms | 19.9 ms | 34.5 ms |
| `cortex hook pre-tool` | < 300 ms | 11.6 ms | 19.2 ms | 22.9 ms |
| `cortex hook stop` | 20 ms | 11.1 ms | 22.1 ms | 24.5 ms |
| `cortex hook session-end` | – | 14.8 ms | 33.8 ms | 72.2 ms |

Inside the service (`GET /api/hooks/metrics`): prompt p95 6 ms, session start p95 3 ms. The stop hook's p95
is 2 ms over its 20 ms target under this load (p50 11 ms). Without an embedding provider in the service
every recall reports `degraded: ["vector", "rerank"]`; the vector channel is not in these numbers. The demo
record has no active lessons, so `pre-tool` gave no output there (its lesson path is covered by the
`hooks_api` tests).

**3. Contract tests of all MCP tools — green.** `cargo test -p cortex-tools`: `contract.rs` 15 tests
(`every_tool_answers_its_contract` calls all 50 tools and fails if one has no case; schema checks, rights
and sealed categories, confirmations, undo, approvals, resources and prompts, `merge_folders` on the
window's folders), `config_writers.rs` 3, unit 9; the MCP server over the service (`mcp_host` tests:
Streamable HTTP, approval wait, lock, stdio bridge, subscriptions) and `tests/mcp_bridges.rs`; and the
REST/MCP parity test over all 50 tools.

**4. The video — the owner's.** It needs his real Claude Code. How to record it:
1. Build from `main` and update the service (it moves the stable link `~/Library/Application
   Support/CORTEX/bin/cortex` to the new binary): `cargo build --release -p cortex && target/release/cortex
   service install`. Start the app built from `main` (it shows the approval panel) and sign in.
2. Install the hooks into his own Claude Code settings, from his own terminal:
   `"$HOME/Library/Application Support/CORTEX/bin/cortex" hooks install` — it shows the diff of
   `~/.claude/settings.json` and asks (backup in the record's `backups/config/claude-code/`). Check with
   `cortex hooks status` and `cortex hooks test` (a table with every event, OK and its time).
3. Make the lesson, in his terminal: `cortex correct --mistake "Ran npm install in a pnpm repo" --fix "Use pnpm to
   install packages" --rule "Use pnpm, never npm, to install packages in this repo." --severity critical`,
   then open it in Lessons and press Confirm.
4. In a scratch JavaScript folder with a `package.json`, start `claude`. On the first session CORTEX shows
   "Claude Code wants to read from your record …" — **Allow with Touch ID**. Then start a new session
   (`/clear` or restart `claude`), start the screen recording, and type:
   **"Add zod to this project."** Claude Code gets the rule in its context and should run
   `pnpm add zod`. The Recall Log shows the read with the exact text that went to Claude Code; the lesson's
   "triggered" count goes up.

Quality: `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings` green after the merge of
`main` (97c3063); full workspace test (`--no-fail-fast`): 888 passed, 0 failed, 4 ignored. After the last CLI fixes the `cortex` tests ran again: the four wall-clock hook tests of `hooks_api` / `hook` failed once at load average 25–33 (the known D-056 issue) and passed when run alone; `phase4_e2e` and `hooks_cli` green. `scripts/forbidden.sh` reports hits that came with `main`,
not with this package (a test fixture's `UPDATE blocks` in `answers_b_fixture.rs`, hex colours in the
generated `palettes-ink.css` and `themes.css`).

Closed out afterwards (branch `p4/close`, D-067), on the caller model of spec 23 (D-066):
- **Tutorial 1–6 (08 §5.17)** runs on its own demo record: `POST /api/tutorial {on}` opens
  `<record>/tutorial/` (1,500 generated entries plus the fixtures of steps 4–6) and every door sees it
  until the person leaves; the person's record is not touched (`setup_api` test: counts before, during,
  after). The page reloads canvas, counts and results on the switch and opens step 4's entry first.
- **Forget** (06 §6.14): "Forget…" at the end of the inspector lists what goes (dry run) and destroys
  with Touch ID in the app (guarded route `POST /api/forget`); one tombstone per version, derived
  objects retracted or archived, notes stale, the deep verify stays ok (`cortex-core/tests/forget.rs`).
  `cortex forget` shows the list and points to the app (a terminal cannot give the proof, spec 23).
- **An allowed terminal writes as human**: `correct` / `decide` / `remember` from a terminal the person
  allowed, with stdin and stdout on it, store with author `human` (07 §4.1, SECURITY.md `cli:human`).
- **`cortex completions bash|zsh|fish`** from the command tree.
- **Set-Up "The cortex command"**: `/usr/local/bin/cortex` from the shell with the administrator
  password, else `~/.local/bin` through the service.
- **AI animations** follow 09's timings (morph wait, Esc fades, the searchlight's camera lean, lesson
  flash, undo 1.25×), held by `app/src/ai/timeline.test.ts`.
- **Hook timing test**: the service's own p95 per event is held to the budget every run; the
  process-start wall clock counts when the machine is not overloaded (D-067). Under load average 45 the
  test passed with wall clocks of 35–135 ms and service times of 0–2 ms.

Open:
- The video (owner, steps above) and a first real Touch ID on the panel (needs the signed app, D-066).
- Set-Up: registering the service with `SMAppService` needs the signed bundle.
- No embedding provider in the service: recall runs without its vector channel (`degraded`).
- The approval panel is a plain `NSAlert` with the service's text, not yet in the CORTEX look.
- The AI animations have no new films and no critic round since their timings changed.
- `cortex proxy` belongs to phase 6 (Memory-Proxy, exit 6).

Gate on main after the merge (c2e8712): fmt ok; clippy `-D warnings` clean with and without the dev-identity features; `cargo test --workspace` with the features 1158 passed, 0 failed, 11 ignored (one timing test, `stop_with_an_active_stop_hook…` < 100 ms, failed once under full load and passed 3 of 3 alone); router tests 8 of 8; app tsc, eslint, vitest 574 of 574.

### Phase 4 addendum – Carry over (spec 25) · branch `p4/carry`, 2026-12-04 (D-073)

A conversation taken to another AI as a block where every line has a source (spec 25, Phase-4 part).
Built: `RecallMode::CarryOver` with `RecallRequest.source_conversation` (empty query allowed, budget 2,500,
in the result cache key; `recall_log.mode/tool = carry_over`), sections FROM, LAST WORDS (only the
person's records: the first and the last four) and OPEN before the usual ones, narrowed to the
conversation and its project; the "not yet processed" line for a conversation that is not resting; the
prompt `continue_from(conversation)` and the resource `cortex://carry/{conv}`; `cortex carry [<conv>]
[--copy] [--local]` (without a conversation: the five to choose from); `GET /api/carry/suggestions`
and "Refresh first" (`GET|POST /api/carry/{conv}/refresh`: J1, J5, J6, J7, J8 after the yes); the
setting `carry.allow_copy` (off); in the window the list, the preview sheet (exactly the copied text,
refs as chips, Refresh first · Cancel · Copy), "Carry over…" in the context menu of an entry's
conversation and of the list's rows, and Talk to it ("carry this over to Claude"); the copy goes through
the shell (`carry_copy`) as `org.nspasteboard.ConcealedType`. No language model anywhere on the path.
The echo rule of 04 §7.2 for every importer: `<cortex_memory>` blocks in the person's messages become
`machine / cortex_memory_echo` spans (migration V0049) and are blanked for every derivation.

Acceptance (spec 25 §10), each test named `carry_tNN_…`:

| # | Test | Where | State |
|---|---|---|---|
| 1 | `carry_t01_local_only_space_to_a_cloud_target_is_an_empty_block_with_hidden` | `cortex-core/tests/carry_over.rs` | green |
| 2 | `carry_t02_unrested_conversation_is_marked_and_calls_no_model` | `cortex-core/tests/carry_over.rs` | green |
| 3 | `carry_t03_refresh_first_queues_exactly_j1_j5_j6_j7_j8_and_later_adds_no_duplicates` | `cortex-core/tests/carry_over.rs` | green |
| 4 | `carry_t04_an_echoed_block_from_the_extension_and_a_chatgpt_export_derives_nothing` | `cortex-core/tests/carry_over.rs` | green |
| 5 | `carry_t05_suggestions_leave_out_sub_agents_and_not_mine` | `cortex-core/tests/carry_over.rs` | green |
| 6 | `carry_t06_preview_recall_log_and_copy_are_the_same_bytes` (the window's door, TCP + token) | `cortex/src/carry_tests.rs` | green |
| 7 | `carry_t07_copy_needs_the_setting_and_is_concealed` | `cortex/src/carry_tests.rs` | green |
| 8 | `carry_t08_p95_under_300_ms` (400 records, uncached, paced to the recall limit of 10/s) | `cortex/src/carry_tests.rs` | green |
| 9 | `carry_t09_every_line_has_a_ref_and_last_words_are_only_human` | `cortex-core/tests/carry_over.rs` | green |
| 10 | `carry_t10_continue_from_and_carry_resource_contracts` (+ `carry_request_rules_and_as_str`) | `cortex-tools/tests/contract.rs` | green |
| 11 | `carry_t11_an_agent_without_approval_gets_no_block` (CLI socket from a fake agent's child, MCP) | `cortex/src/carry_tests.rs` | green |
| 12 | `carry_t12_memory_budgets_unchanged` | `cortex/src/carry_tests.rs` | green |

The echo rule has one test per importer in `cortex-core/tests/echo_rule.rs` (`echo_<importer>`): the
block goes into the raw fixture where the format allows it (codex_cli, gemini_cli, cursor, windsurf,
claude_export, chatgpt_export, gemini_takeout, obsidian, markdown, docx, csv in CP1252, text, the live
Claude Code watcher), into the parsed text where it does not (pdf, image, web, Antigravity's protobuf
chats); the extension (`browser_ext_*`), quick capture, the memory proxy (`proxy_*`) and the activity
sources `email` and `git` share one test of the same store path.

Screenshots: `docs/screenshots/phase4-carry/` (`context-menu`, `preview-sheet`, `copy-explain`,
`choose-list`), the debug service (`--features dev-identity`) on an invented record (`.dev-home` of the
worktree, port 7794, the importers' fixtures) and the page in headless Chrome (`scripts/cdp_shot.mjs`),
so no window came to the front and no saved view setting changed.

Open:
- Phase 7: the Chrome extension as a source and the signal train in the brain; phase 8: the launcher
  command; after phase 7: "Insert" in the extension's panel. The website sentence waits until then.
- A per-conversation lifeline does not exist in the app yet (Lifelines are per project); the context
  menu sits on the inspector's conversation and on the list.
- The real pasteboard of the owner was never touched: the tests write a private named pasteboard.

## Phase 5 – Answers

Built 2026-12-04/06 on several branches (D-061, D-062, D-076); critic A round 1 **6.3 / 10**
(`docs/reviews/phase5_criticA.md`). Round 2 (2026-12-12): agent F (ANSWERS and Tables,
`docs/reviews/phase5_round2_f.md`) and agent P (Pulse, themes, Range, check dates, docs,
`docs/reviews/phase5_round2_p.md`); agent S retakes every proof from merged main on one record. Every
picture is an invented record; Pulse's AI numbers are marked demo rows and the page says so.

| List line (spec 10, phase 5) | State | Where / proof |
|---|---|---|
| Check dates for hypotheses (spec 24) | built, tests green | `directions::predict`, below; round 2: house date format, real "Holds if" prefill, overdue mark, visible lifeline (D-098) |
| All 17 ANSWERS | built, shown | `app/src/canvas/answers/`; round 2 by agent F; front and turned on the 50,028-entry record (`docs/screenshots/phase5/<view>/`), a film each (`docs/videos/phase5/answer-*.mp4`) |
| Plain-text question and answer per view | built, tests green | `answers/text*.ts`, `answers_reference.rs`; `docs/logs/phase5/spec09_answers_against_sql_references.log`; in every still |
| Table builder, six forms, Saved Tables, CSV/PNG/SVG | built; CSV not pictured | `app/src/tables/`; six forms front and turned, Saved Tables, PNG / transparent PNG / SVG files opened (`docs/screenshots/phase5/tables/`); the CSV route needs Touch ID in the signed app, so the browser shot shows the gate (`export-csv-needs-touch-id.png`) |
| Themes (6 + Blueprint + CRT) and palettes (7) | built, tests green, shown | `app/src/design/themes.*`; one-picture switch (D-097, `videos/phase5/themes.mp4`); Stream, Pulse, a table and the sign-in in Paper, Blueprint, CRT; one view per palette (`screenshots/phase5/palettes/`) |
| Watermark, hover path, searchlight | built, shown | `answers/Watermark.tsx`, `canvas/Tooltip.tsx`, `answers/Searchlight.tsx`; watermark in Chord, Clock, Wheel; hover path (real mouse) and searchlight in five views each (`screenshots/phase5/hover/`, `searchlight/`) |
| All views rotatable with depth (16) | partly | ANSWERS, Range, Tables turn with depth (spec 16 test 1, `docs/logs/phase5/spec16_test1_phase5_views.log`; every `*-turned.png`); Pulse tiles with graphics do not turn yet |
| Pulse view: sidebar `⌘5`, hero, grid, ticker, wall `⇧⌘P` | built, tests green, shown | `app/src/pulse/`; `⌘5` pressed as keys (`pulse/cmd5-*.png`), 1440 and 1000 px, wall, film |
| Pulse tiles from local data, source and calculation in the hover | built, tests green, shown | `cortex_core::pulse::tiles`; a real mouse hover at 1440 and 1000 px (`pulse/pulse-hover-source-*.png`); Memory growth stays empty on this record (no notes, lessons or facts) |
| `pulse_minutely`, `cortex pulse [--json]`, MCP `usage_summary` | built, tests green | `V0007__pulse.sql`, `pulse::minutely`, `tests/pulse.rs` |
| Theme Blueprint | built, spec 14 test 13 green | `themes.css`, `palettes-ink.css` |
| Theme CRT | built, spec 14 test 15 green | `themes.css`, `crt/` |
| Range views (19) | built, spec 19 tests 1–7, 9 green, shown | `cortex_core::range`, `app/src/canvas/range/`; round 2 labels (D-098); five views front and turned, bubbles, films |

Acceptance tests owned by agent P (logs in `docs/logs/phase5/`):

| Test | Where (by name) | State |
|---|---|---|
| 12 · 1 Pulse opens < 400 ms, 13 months, 1 M entries | `tests/pulse.rs::a_million_entries_and_thirteen_months_open_fast` (release, `--ignored`) | green: 132 ms cold, 47–49 ms warm at load 19 |
| 12 · 3 `SPEND_MONTH` to the cent | `spend_month_matches_ai_usage_to_the_cent_and_a_used_limit_fills_the_bar_and_says_why` | green |
| 12 · 4 split-flap on a change, Off cross-fades | `PulsePage.test.tsx` "counts a number up … (12 test 4)" | green |
| 12 · 8 heatmap = SQL hour × weekday | `the_heatmap_matches_the_sql_reference_of_hour_by_weekday` | green |
| 12 · 9 `MISTAKES_AVOIDED` = newest run, date in the hover | `mistakes_avoided_shows_the_newest_replay_run_with_its_date` | green |
| 12 · 10 `CONTEXT_SAVED` marked and explained | `recall_latency_and_context_saved_match_their_sql_and_the_estimate_is_marked` | green |
| 12 · 13 limit reached: bar full, status says why | Rust test of 12 · 3; `PulsePage.test.tsx` "fills the limit bar …" | green |
| 12 · 14 wall: cursor gone after 3 s, Esc, screen sleeps again | `PulsePage.test.tsx` "wall mode … (12 test 14)" | green |
| 12 · 17 nothing leaves the Mac while Pulse is open | `PulsePage.test.tsx` "talks only to the local service … (12 test 17)"; `scripts/pulse_layout_check.mjs` (real browser requests) | green |
| 12 · 18 `cortex pulse --json` = the tiles | `the_cli_text_and_the_json_carry_the_same_numbers_and_voiceover_reads_title_and_value` | green |
| 12 · 20 VoiceOver: title + value + "estimate" | same Rust test; `PulsePage.test.tsx` "reads every tile to VoiceOver …" | green |
| 14 · 13 Blueprint contrast ≥ 4.5, lines visible, ink without additive glow | `themes.test.ts` "contrast (08 §2.2, spec/14 test 13)", "light themes and High Contrast mix normally …" | green |
| 14 · 15 CRT scanlines and curvature, off with Motion Off | `themes.test.ts` "CRT: scanlines and curvature on with Full …", "the tube frame lies over the whole window …" | green |
| 19 · 1 12 fields, entropy | `tests/range.rs::test1_twelve_fields_and_the_entropy_of_the_reference` | green |
| 19 · 2 treemap areas within 1 % | `range.test.ts` "Range: the treemap (19 test 2)" | green |
| 19 · 3 bridge needs two fields | `test3_a_bridge_needs_evidence_from_two_fields` | green |
| 19 · 4 transfer January → May = 4 months | `test4_a_transfer_from_january_to_may_is_four_months` | green |
| 19 · 5 bridge evidence verbatim | `test5_bridge_evidence_is_verbatim` | green |
| 19 · 6 Fields × Time = SQL | `test6_fields_by_time_equals_the_sql_reference` | green |
| 19 · 7 lineage three predecessors | `test7_lineage_goes_back_three_predecessors_across_fields` | green |
| 19 · 9 rotatable, flat in 2D, Motion Off | `range.test.ts` "spec 19 test 9: every Range view turns with depth …" | green (60 fps on an M1 not measured here) |
| Pulse layout at 1000 / 1440 px | `scripts/pulse_layout_check.mjs` | green (18 tiles, no cut text, no overlap, every hover opens) |

Open after round 2: the critic's verdict (≥ 8); 60 fps on an M1 (12 · 2, 19 · 9) needs the owner's quiet
M1; Pulse tiles with graphics do not turn; a CSV export can only be confirmed with Touch ID in the signed
app.

### Round 2, agent S: one record, every proof (branch `p5/r2-shots`, 2026-12-12)

Every still under `docs/screenshots/phase5/` and `phase5-review-date/` and every film under
`docs/videos/phase5/` was taken again from one debug build of merged main (a49cd05 plus the fixes below)
on one invented record in a neutral folder: the demo corpus (50,000 entries of an invented person), the
check-date seed, spaces and directions (`seed_views`), the spaces, kinds and entities a later job would
leave (`answers_reference` enrich tool), the Pulse demo day (marked demo rows) and fifteen real recalls
through the service. 50,028 entries in all. Each still waits for `settle()`. Table:
`docs/reviews/phase5_round2_s.md`.

Fixes found by the pictures (each with a test):
- **Fields × Time** said "16 fields" (the rows shown) while Range said 26; the "+N more" line stood on the
  month labels and was dropped. It now counts every field and the line stands below (`range.test.ts`).
- **Split-flap:** the "$" of "$1.51" on Pulse stood grey in Full, as if mid-flap; a sign before the first
  digit is no longer dimmed (`SplitFlap.test.tsx`).
- **Transfers:** the phase-6 nightly run stored 60,502 transfers on the demo record, 60,471 of them
  generated sentences repeated across fields; a repeated sentence is now a duplicate, not a transfer,
  and old rows of it are removed (`tests/p6b_range.rs`).
- **Balance** on 50,000 entries was nearly black: every bar sat at the 6 % brightness floor. The floor is
  now 22 % (`answers.reference.test.ts`, `barAlpha`).

Pictures of the CSV export cannot be made in a browser: the route needs Touch ID in the signed app. Still
open in the pictures: Waves names a 3-entry kind as phased (the spec rule), Lineage stays sparse, Flow's
project labels sit on the ribbons.

Full test run of merged main a49cd05 (main session, 2026-12-12, M2 Pro, load 20–48 during the build):

| Check | Result |
|---|---|
| `cargo fmt`, clippy `-D warnings --all-features --all-targets` (workspace) | clean |
| `cargo test --workspace --all-features` | 101 suites: 1,428 passed, 0 failed, 14 ignored |
| `npx vitest run` | 88 files, 769 of 769 |
| prettier, `scripts/forbidden.sh`, `check_doc_links.py`, `check_docs_private.sh` | clean; no symlinks tracked |


### Check dates for hypotheses (spec 24) · branch `p5/review-date`, 2026-12-06 (D-076)

A hypothesis can get a check date and a criterion; on the date the Inbox asks whether it held, and
the person's answers make an honest count. Built (the phase-5 list of spec 10):
- **Columns:** migration V0051 adds `commit_seq`, `resolve_by`, `criterion`, `probability` to
  `directions` (and the source kind `manual`); the rules SQLite cannot add are checked in
  `directions::predict::apply`.
- **Parser:** `directions::predict::parse` reads exactly the fixed lines `Prediction:` / `Holds if:` /
  `Check by:` / `Probability:` of the sealed record (first version); `rederive` reads them all again.
- **Modal fields:** "Add a direction" shows Holds if · Check by · Probability for a hypothesis; with
  them the sentence is sealed as an ordinary `manual` record of the person ("Seal prediction").
- **Inbox suggestion:** J8 writes "Add a check date?" (`prediction_suggest`) for a hypothesis with a
  time reference (`by June`, `bis Q2`, `in 3 weeks`, …), filled in and editable; only the answer seals.
- **J9 exception:** the store refuses outcomes of models and agents on committed hypotheses; J9, the
  word lists and MCP `record_outcome` ask "Did it hold?" (`prediction_due`) instead. On the check date
  the service's heartbeat asks it too. Held · Failed · Void + an optional sentence are ordinary
  outcomes (`detected_by = user`, Void as `dropped`); Failed writes one dead end with the sentence.
- **Filter `Due`** (check date ≤ 14 days or past, still open) with **the count** on top, always with
  its base (`4 checked · 2 held · 1 failed · 1 void · 5 open`); the card's line `Check by … · Holds if
  …` and a 1-px arc that closes up to the date. The count is the person's only (an AI caller gets the
  page without it; recall never carries it).
- **09 §6.17:** "{d} are due this month." in the Directions answer (spec text changed too).

Acceptance (spec 24 §8), each test named `tNN_…` in `crates/cortex-core/tests/predictions.rs`:

| # | Test | State |
|---|---|---|
| 1 | `t1_the_commitment_is_an_ordinary_sealed_record_and_verify_passes` (verify, envelope fields, TV-1/TV-2 hashes; the vector suite `cortex-verify/tests/vectors.rs` unchanged) | green |
| 2 | `t2_each_column_is_quoted_from_the_sealed_text_and_nothing_else_sets_them` | green |
| 3 | `t3_j9_never_records_an_outcome_for_a_prediction_it_asks` (model at 0.95, no model, ai/agent refused) | green |
| 4 | `t4_five_hundred_recalls_never_carry_a_count_line_or_a_hit_rate` | green |
| 5 | `t5_after_an_amend_the_first_sealed_version_still_counts` | green |
| 6 | `t6_the_count_equals_the_sql_reference_and_always_has_its_base` (+ the filter Due) | green |
| 7 | `t7_two_devices_show_the_same_count` (encrypted copy, second device derives itself) | green |
| 8 | `t8_failed_writes_exactly_one_dead_end_with_the_persons_reason` (+ Void, Undo) | green |
| 9 | `t9_the_extractor_only_suggests_and_nothing_is_committed_without_the_person` | green |
| 10 | `t10_no_cache_or_resident_state_is_added` (+ `cortex::mem::tests::the_budgets_are_those_of_the_spec`) | green |

Also: unit tests of the parser and the time references (`directions::predict::tests`), the routes
(`spaces_api::tests::a_hypothesis_with_a_check_date_is_sealed_counted_for_the_person_only_and_answered_in_the_inbox`),
and in the app `directions/model.test.ts`, `directions/DirectionsPage.test.tsx` (check dates),
`inbox/model.test.ts`, `canvas/answers/answersB.test.ts` (due this month).

Screenshots: `docs/screenshots/phase5-review-date/` (`due-filter`, `all-with-check-lines`,
`due-narrow-1000`, `add-direction-with-check-date`, `inbox-did-it-hold`), retaken in round 2 by agent S on
the one phase-5 record (`scripts/p5_record.sh`): the date in the house format, the "Holds if" prefill of
the inbox suggestion, an overdue card with its red edge, the whole lifeline, the Due filter with its count
and base. Headless Chrome with a fresh profile (`scripts/predictions_demo.mjs`), so no saved view setting
changed.

Open: the proof sentence of 06 §5.7 for a single prediction waits for the proof dialog; the Journal
line `DUE TODAY` and the macOS reminder are phase 9; the launcher phase 8.

## Phase 6 – Alive · built 2026-12-04 (p6/a, p6/b), critic A 4.0/10, rework 2026-12-11 (three branches)

Phase 6 was built in two halves (`p6/a` items 1–11, `p6/b` items 12–21, D-057, D-063) and judged at
4.0/10 by critic A (`docs/reviews/phase6_criticA.md`): much code, little shown. Three agents reworked it
in parallel: A (anatomy polish, Pulse hero scenes; `docs/reviews/phase6_rework_a.md`), V (Council,
Constellation, Pipeline, Code Swarm, Agent Ops; `docs/reviews/phase6_rework_v.md`) and L (the "alive"
record, the missing windows, the four sequences, the docs; `docs/reviews/phase6_rework_l.md`). This
section is L's part; A and V add theirs after the merge.

### Rework L · branch `p6/rework-alive` (D-087, D-088)

- **Four sequences mounted** (09 §9.11–9.13, §9.22) on the engine clock, in Full, Calm and Off: the
  seal's crystal with its chain links and fingerprint; the time-stamp beam from the seal of the status
  line with PENDING → CONFIRMED; the proof card that folds into a seal and flies to the Activity corner
  ("Prove this entry" in the Inspector); the screensaver flight past eight hubs with old thoughts.
  Demos `seal`, `stamp`, `proof`, `idle`; films in `docs/videos/phase6/`.
- **Missing windows built:** Activity sources in the Bring-in hub (Git, E-mail and IMAP on their own,
  off by default, each switch in the ledger); Review → Day (one day, every trace on one clock, turnable);
  witnesses and seal strokes 0–5 in the Inspector; RANGE · BRIDGES · TRANSFERS on Today and Pulse;
  the energy tiles on Pulse ("no reliable estimate · factors not checked yet", owner item b5).
- **IMAP read only** with a fake IMAP server in the tests (`tests/p6l_imap.rs`); password in the
  keychain. Calendar (EventKit) moves to phase 7 (owner item b3).
- **Fixes:** window title of Today; a real proxy switch (no restart); "What can leave this Mac" not cut
  and showing the proxy's real state; the link popover without empty "Untitled" rows, with type and
  date; one history row per version; quick capture keeps its height; the No-AI bridges are worded with
  the person's words and the empty state says what they show; "new since yesterday" tells an import's
  older history apart; strength of new rules and Undo for archived rules on Today.
- **One living demo state** (`scripts/p6l_alive.mjs setup`, D-088) for every shot and film.

Shots (full size, one build, one invented record): `docs/screenshots/phase6/alive/`.

Acceptance parts of this branch (logs in `docs/logs/phase6/`):

| Spec | Tests | State |
|---|---|---|
| 12 Pulse | 5, 6, 7 (energy), 19 (`usage_summary`) | green — `spec12_t05-07_t19.log` |
| 12 Pulse | 11, 15, 16 (hero scene rules, `scenes.test.ts`), 12 (hero numbers) | green on this branch — `spec12_t11_t12_t15_t16.log`; agent A rebuilds the hero band (b7) and owns test 2 |
| 17 | 1–8, 16, 19 (calendar moved to phase 7) | green — `spec17_t01-08_t16_t19.log` |
| 19 | 8 and the SQL reference numbers | green — `spec19_t08.log` |
| alive | consolidation, strength, brief, capture, write, looking back, energy, lesson replay (**scripted model**), proof fixture | green — `alive_tests.log` |

Owner items that stay open: a real benchmark run with a model (b1), a proof checked on a foreign
computer (b2), a signing key and a second device for the witness ladder (b6); Whisper's model path is set
by hand (b4).

## Phase 7 – Ship · branch p7/ship, 2026-12-04 (built up to the owner's identity, D-070)

Built and tested locally:
- **Export / Preservation Package (17 C1, C4).** `cortex export --format zip|preservation|json|csv|markdown`
  (`POST /api/export`). The package is a BagIt 1.0 bag: records as JSON Lines with `FIELDS.txt`, notes as
  Markdown, the whole ledger with every sealed envelope and `hash_alg`, day blocks, time-stamp tokens,
  witnesses, README EN + DE, `data/verify/verify_archive.py` (standard library only) and the Rust source of
  `cortex-verify`; optional plain SQLite copy. 17 tests 10 and 11: the Python checker, run isolated as a
  stranger would, confirms files, chain, Merkle roots, fingerprints, stamp bindings and record texts, and
  catches a changed record and a changed ledger entry (`crates/cortex-core/tests/preserve_backup.rs`).
- **Backup / restore (06 §6, test 58).** Encrypted `.cortexbackup` (Argon2id + XChaCha20-Poly1305 STREAM;
  database copied with `VACUUM INTO` under its own key), `cortex backup --to`, `cortex restore --home`
  (new master key, full verify, `restored_from_backup`), `--check`. Wrong passphrase, one changed byte, a cut
  file and a non-empty target are refused and leave nothing behind.
- **Settings registry** `GET/PUT /api/settings[/key]` (07 §8.11) for the onboarding, `cortex config`.
- **Onboarding (08 §5.34)** after "Create your cortex": Sources (compact hub), AI mode, Start → Brain,
  "Living files are loading.", birth signature replayed.
- **`cortex doctor [--fix]`** with the checks of 07 §4.3; exit 7 on a failed check.
- **Logs and crashes (07 §8.10):** daily rotation, 14 days / 200 MB, content fields masked, one-hour
  `log.include_content`; panic → `crash-<time>.txt` without the message, service exits 70 for launchd;
  the app shows unseen reports once with "Open log folder". Version handshake headers (07 §1.5).
- **Bundle:** `scripts/bundle.sh` → `CORTEX.app` with sidecars and the launchd plist, ad-hoc signed, plain
  `.dmg`; the app links `<record>/bin/cortex` to its sidecar and starts the service. `scripts/app_smoke.sh`
  checks the built app on an invented home with a test launchd label. `scripts/release.sh` stops at the
  owner's identity; CI and release workflows written, not run.
- **Docs:** README.md, README.de.md, docs/INSTALL.md ("Open Anyway" / "Trotzdem öffnen"), docs/RELEASE.md.

Not done: "What can leave this Mac" page, Settings complete, Chrome extension, menu-bar menu of 08 §5.35 in
full, a birth animation driven by the first import, demo films, SMAppService bridge and the updater plugin
(need the network / the owner), universal build not run here (both targets are installed; `bundle.sh universal`).
The owner's steps: docs/RELEASE.md.

### Phase 7 – round 2: the app a buyer meets, the package, every proof · 2026-12-12 (A `p7/app` D-100/101, B `p7/ship2` D-102/103, S `p7/shots` D-106)

Main session's full test run of merged main b833dfc (A and B): `cargo fmt` clean; clippy `-D warnings
--workspace --all-targets --all-features` clean; `cargo test --workspace`: 1,441 passed, 0 failed,
16 ignored; app: tsc, eslint, prettier clean, vitest 93 files / 785 tests passed; `scripts/forbidden.sh` ok.

Built (A, B): "What can leave this Mac" computed by the service (`GET /api/outbound`, 17 rows, tests against
the settings registry and the code's network callers); every Settings part of 08 §5.31 (three say "not in
this version"); onboarding whose brain grows with the first import; the hub's drop and "Locate…"; the
menu-bar menu of 08 §5.35; the Chrome extension (Manifest V3, only 127.0.0.1, pairing code → own token);
Research and wording fixes of D-094/D-089; the universal `.dmg` (arm64 + x86_64, macOS 13, Intel helper on
the CPU; replaced by an Apple silicon only .dmg the same evening, D-106); the updater behind `updates.check`; signing and notarisation prepared to the owner's identity; the
acceptance run as a script (`scripts/dod_run.mjs`); witnesses in the proof package (17 test 9).

Agent S (one record, every proof; `docs/reviews/phase7_s.md`):
- Fixes, each with a test: `POST /api/service/restart?after_update=1` with `backups/pre-update-<version>.db`
  (three kept) before an install; a `cortex` call held for the person's approval says so (`APPROVAL_PENDING`,
  exit 5) instead of "the CORTEX service is not running"; Ask without AI keeps a right first source (the
  conversation rule of D-106); an agent's last read and the extension's last use agree with "What can leave
  this Mac"; Memory proxy's Off | On shows the chosen half; `#startfilm=off` no longer freezes the boot
  scramble (blank sidebar after the onboarding); the popup hides "Allow on this site" off the chat sites; the
  example digest plugin no longer cuts an address; `pack_extension.sh` filled the .dmg's extension folder
  (it was empty).
- Owner's decision the same evening (D-106): the Mac app ships for Apple silicon only (M1 or newer,
  macOS 13+), not universal as spec 07 asked. `scripts/bundle.sh aarch64` → `CORTEX_0.1.0_aarch64.dmg`
  (39 MB; contents `docs/logs/phase7/dmg_contents.log`, mounted read-only without a Finder window); every
  binary arm64 only, checked by `bundle.sh`, `release.sh` and the acceptance run; the release workflow and
  `latest.json` name only aarch64; README, INSTALL, RELEASE say so. The acceptance run from that image:
  `docs/logs/phase7/dod_run.log` — install, first start, a script's write that waits for approval and says
  so, the helper's answer, Set Up, Record Live, brain grows (first growth 110.7 s after the first start,
  limit 300 s; in the app's window on a fresh home 36 s), the question answered from the person's own
  words, the lesson in Claude Code's hook, 40 views without a console error. The proof step waits for 00:00
  (kept in `/tmp/cortex-dod`; `node scripts/dod_run.mjs proof`).
- Pictures from one invented record (`scripts/p7_one_record.sh`, `scripts/p7_shots.mjs`,
  `scripts/p7_ext_shots.mjs`): `docs/screenshots/phase7/` — What can leave this Mac (whole list), 23 Settings
  parts, Permissions asking for Touch ID (STAGED), menu-bar menu (STAGED, drawn from the rows the native menu
  is built from), Research without raw ids or false "contradicts", Agent Ops (LATENCY 18.1 S), the Council's
  one answer per sub-question, the hub with a dropped vault and "Locate…", the update line (STAGED), the
  extension's popup, pairing code, saved page and row; the first run (`first-run/` stills,
  `docs/videos/phase7/first-run.mp4`, real time).
- The demo film of 09 §11: `docs/videos/phase7/demo-9x16.mp4`, `docs/videos/phase7/demo-16x9.mp4` — frame-exact
  (`scripts/demo.mjs film --aspect …`), 60 fps, the real app on the demo record in the frame of
  `scripts/film/composer.mjs` with the words of `demo/film.yaml`. Not built: the real-time ScreenCaptureKit
  take and `cortex demo film` as a CLI command; no music (phase 12).

Waits for the owner: real Claude Code following a lesson on camera; the proof on a foreign computer; a real
Touch ID sheet, native menu and signed update (Developer ID, updater key and host: `docs/RELEASE.md`).

### Phase 7 – round 3: the unsigned package works, the signed one compiles · 2026-12-12 (F `p7/r2`, D-109/D-110)

After critic A (5.0 / 5.8, two release blockers; `docs/reviews/phase7_criticA.md`). Table finding → change →
proof: `docs/reviews/phase7_round2_f.md`.
- **The app proves itself on every request (D-109, SECURITY item 10 built).** An image that meets the app's
  code requirement is not the app; a request is, with a service nonce signed by the app's own key. The key is
  pinned only with the record's password typed into the app's window ("Create your cortex" on a new record).
  Team build: the key in the app's keychain access group; the build guard on `CORTEX_TEAM_ID` is gone
  (`scripts/release.sh --standin-compile`, STANDIN01). Unsigned build: also the app's code hash and the helper
  file are pinned; the built-in AI's helper is trusted through that pin.
- **The unsigned `.dmg` works and says what it is**: "Unsigned test build" in About, INSTALL, README; what it
  protects less in SECURITY and D-109. Proven through the real bundle (`d109_adhoc_bundle_trust.log`, 10/10)
  and in an acceptance run through the release window (`dod_window.log`).
- Truth in the app (D-110): "Use my AI subscription" is Later; About with version, update switch, never-training
  line, licences; Advanced no longer red when read from outside the app; Settings menus styled; the
  extension's install steps in INSTALL; the first start's brain is born from nothing.
- Retaken from this branch: demo films 16:9 and 9:16 (answer with sources, portrait composition, end card,
  phone copies), the first run (film and stills), Settings stills (About, Advanced, Backup, Permissions,
  Sources), stills of the unsigned build's window.
- Not done here: the per-task model menus, the menu-bar dot, "Forget them", hub rows named alike, the research
  and agent-ops slips of finding 11; the built-in AI shown running inside the package (needs Touch ID and the
  model download).

## Phase 8 – Superset I · Learn (spec/15 Part A) · built 2026-12-04 on `p8/learn` (D-059)

Built: decks (nested), seven built-in note types and own ones in Anki template syntax (cloze incl. nested,
Image Occlusion hide one / hide all, type-in), FSRS-6 (default; FSRS-5 and FSRS-4.5 by parameter count) and
SM-2 per deck, learning steps, day change at 04:00, limits, bury / suspend / flag / comment / leech (8 lapses
→ tag + rewrite hint), filtered decks, cram, Anki search syntax, undo; the FSRS optimiser in plain Rust
(from 1,000 reviews, before/after log loss stored); cards from notes, lessons ("learn my lessons"),
highlights, entities, records and conversations — only as proposals with evidence quote, quality rules and
duplicate merge, shown in Review (A accept · X discard · E edit); statistics (today, forecast, calendar,
intervals, recall per deck, minutes, streak, plain-text answer); WHAT SHOWS → Colour → Knowledge (the
forgetting map in every form, the anatomy included); `.apkg`/`.colpkg` import (schema 11, reviews, memory,
media), `.apkg` export, CSV/TSV, the AnkiConnect-compatible API (off by default, key required, 33
actions), MCP `make_cards` / `due_cards` / `review_stats` with REST parity. Learn page: Tutorial · Cards ·
Shortcuts; the review takes the whole window, keyboard throughout, particle turn in Full, cross-fade in
Calm, none in Off. Routes and actions: `docs/api/learn.md`. Migrations V0045–V0047.

Spec 15 Learn tests: green automatically — 1 (`apkg_with_5000_cards_media_and_history_imports_exactly`:
5,000 cards, 2 media, every review; due today equal to Anki's count), 3, 4, 5 (`fsrs6_matches_the_reference_library`:
py-fsrs 6's own sequence to the day), 6, 7, 8, 9, 10, 11, 12, 13, 14 (keys in vitest, `U` in core), 15
(`point_stability` against SQL; colour of 20 sampled points in vitest), 16, 17 (contract + parity), 24
(the numbers of the statistics page are the same in Off and Calm, `scripts/learn_demo.mjs shots`). Manual:
test 2 — the owner's steps in `docs/api/learn.md` ("Manual acceptance test 2"). 25 (60 fps with
the particle turn) measured in round 3: `scripts/learn_demo.mjs fps`, see the round-3 section below.
Screenshots `docs/screenshots/phase8/learn/`, film `docs/videos/phase8/learn.mp4` (22 s, film mode) on a
demo record made by `crates/cortex-core/tests/learn_seed.rs` (invented cards, 120 simulated days).

Open: `collection.anki21b` (Anki's zstd default) was refused here; it is read since the phase-8 rework (a
package the test builds, `tests/learn.rs`), a file Anki itself exported is the owner's test 2; KaTeX and code highlighting
(no npm packages offline: formulas and code show as text); cards from PDFs/lectures and notebooks (their
sources come later); the semantic part of the card search; comparison Learn ↔ Anki side by side (phase-8
acceptance, the owner's).

### Phase 8 – Canvas board, Collections & types, Outliner (spec 02 §3–§5) · built 2026-12-06 on `p8/canvas` (D-077)

Built: boards as open `.canvas` files (`<vault>/Canvas/`) with live cards (notes, entries, entities,
lessons, decisions, directions, dead ends; text cards are their own sealed entries), arrows that become
typed links, groups (`⌘G`), Arrange (time, phase, cluster, grid; 800 ms morph), Fill from question
(≤ 60 cards in phases, preview → Keep all / Keep selected / Discard → banner with Undo), conflict files
and the damaged-file state; types with the twelve standard types of 02 §4.3, own types and fields,
templates, bi-temporal sealed values, suggestions with evidence (≥ 0.8 set, 0.6–0.8 Inbox, never over the
person's value, rejections remembered), rollups (count, sum, min, max, latest), the filter syntax, saved
collections, exports CSV/Markdown/JSON, the views Table (virtualised), Board, Calendar, Gallery, List,
entity notes with frontmatter read back from Obsidian; the outliner mode of the write editor
(`Write | Outline`, `⌘⇧O`) with `blk_` ids, `((…))` references, `!((…))` embeds, sealing after 2 s of
quiet / on leaving / on close, and the Markdown file in Obsidian's form. REST `docs/api/superset.md`, MCP
`canvas_create` / `canvas_add` / `canvas_fill` / `collection_query` / `set_field` / `get_block` /
`append_block` (REST parity, contract cases), CLI `cortex canvas|types|collection|block`. Navigator tabs
Collections and Canvases are real. Migrations V0052–V0054.

Spec 02 tests green automatically: 1–4, 6–19 in `crates/cortex-core/tests/superset.rs` (19 with the
migration from the last phase's schema); test 5 by `scripts/superset_demo.mjs perf` in headless Chrome
(5,000 cards, 660 frames of pan at 1× and zoom to 0.05× and back: p99 16.8 ms = one 60 Hz frame, no
dropped frame, dev and production build); the 2-s rule of test 16 also in `app/src/outline/model.test.ts`.
Screenshots `docs/screenshots/phase8/{canvas,collections,outline}/`, films `docs/videos/phase8/
{canvas,collections,outline}.mp4` (60 fps) on the demo record of `crates/cortex-core/tests/superset_seed.rs`.
Comparison with the originals and the honest list: `docs/SUPERSET.md` (the originals described from 02 §1,
not run here).

Open: no model wired for Fill from question and the field fill (rules only); no file-system watcher (the
board looks at its file every 2 s); the Idea status is not mirrored from Directions; Task/Meeting/Article
fields wait for their phase-9 lists; Logseq `id::` uuids are not converted; side-by-side screenshots of
the original tools are the owner's.

### Phase 8 – Studio, Research, Reader (spec 02 §6–§8) · built 2026-12-06 on `p8/reader` (D-078)

Built: the **selection** of 02 §2.1 (search, space, project, period, folder, ids, board, collection;
the person's mask, or an agent's own rights; ≤ 5,000 refs with the spec's sentence; SHA-256 of the refs).
**Studio** (Lab → Studio): seven tiles with the 02 §2.2 estimate and a yes; report in seven sections and a
5–25-slide outline without a model (verbatim lines with footnotes; Markdown with `[^n]` / `---`; print
page for "Print / PDF"; Attach proof seals the report), mind map, timeline and quiz from the notebook
generators (wrong options checked against the record), cards as Learn proposals, the audio briefing with a
model (script with sources, local `say` voice, AAC with chapter marks, ±15 % length), "Open in Notebooks";
live references (tombstones for forgotten sources); a model path with the evidence check (tested with the
fake provider). **Research** (Lab → Research): the preview of what leaves, own record first, the web only
through a provider the person chose with the way out on (SearXNG; invented fixtures in tests and the
demo), FROM YOUR RECORD and FROM THE WEB apart, KNOWN / NEW / CONTRADICTS A DECISION / A DEAD END, save as
note, keep a page in the Reader, 30-day page cache. **Reader** (Files → Reader): save by address (once,
on Save), HTML, text, PDF; paragraphs as quoted records; highlights (H) sealed as the person's act, margin
notes (N), CONNECTED, reading position; **Daily Review** (Review → Daily Review): the seeded weighted
draw from 04:00, Since then you thought, Keep / Less often / Turn into card (a Learn cloze) / Done.
REST `docs/api/studio.md`, `research.md`, `reader.md`; MCP `studio_create`, `studio_get`, `research`,
`reader_save`, `highlights` (62 tools, contract and parity cases); CLI `cortex studio|research|reader`.
Migration **V0055**.

Spec 02 tests green automatically: 20 (`t20_…`), 23 (`t23_…`, and the highlight path in
`turn_into_card_…`), 24 (`t24_…` with a paced test voice; `the_system_voice_renders_offline` with `say`),
25, 26, 27 (`crates/cortex-core/tests/studio.rs`); 28, 29, 30 (`tests/research.rs`); 31, 32
(`tests/reader.rs`); 57 in part: `docs/SUPERSET.md` holds the three sentences, CORTEX's side of the
comparison with screenshots and the list of weaknesses for these three functions (the other tools are
described from the spec, not run). Superseded: 21, 22 (02's SM-2 flash cards; spec 15's Learn replaces
them, D-028). Screenshots `docs/screenshots/phase8/studio/`, `research/`, `reader/`; films
`docs/videos/phase8/studio.mp4`, `research.mp4`, `reader.mp4` (60 fps, film mode) on the invented record of
`crates/cortex-core/examples/seed_p8_reader.rs` via `scripts/p8_reader_demo.mjs`.

Open: no model is wired into the service (report and outline are extracts; the audio briefing answers
"Needs an AI model"); Research's model check of contradictions and the fact check; Reader feeds,
newsletters, the browser extension, Readwise/Pocket/Kindle import, tags; embeddings for CONNECTED; the
Studio job queue with progress and cancel; selection pickers for folder, project, board and collection
in the page; notebook sources of type `web` from the Reader. Found here and fixed on main (V0056): Forget
cleared `claimed_at`, which the entry hash covers (D-078).

### Phase 8 – Launcher ⌥Space, plugin API, importers for the comparison tools (spec 02 §1, §9, §10) · built 2026-12-06 on `p8/launcher` (D-079)

**Importers** for Notion, Tana, Capacities, Logseq, Roam, Heptabase, Mem, Reflect, mymind, Kindle,
Readwise, Pocket, Todoist, Things (database copy) and Day One — recognised by content, through the
shared pipeline (dedupe, echo rule, honest dates, seal). **Plugins**: manifest and rights in plain words,
the yes with Touch ID, one sandboxed JavaScriptCore process per plugin (`pure-computation`: no network,
no files, no processes), limits watched from outside, writes as `machine` entries `plugin:<id>@<version>`,
`net.fetch` only to declared domains; one shipped plugin, the example Weekly Digest (the plugin pictures
also show four invented example plugins the demo script installs; they do not ship); Settings → Plugins; plugin
domains in What can leave this Mac. **Launcher**: `⌥Space` window (640 × 56 → 480) with search, `?`
short answers with sources, `+` capture and seal, `>` commands (plugin commands too), `save url`; the
lock line alone before the sign-in. REST `docs/api/launcher.md`, `docs/api/plugins.md`; CLI `cortex
launch`, `cortex plugin …`. Migrations **V0057**, **V0058**.

Spec tests green automatically: 02 test 33 (`crates/cortex/src/launcher_tests.rs` — capture sealed and
verified, `?` cites the entry, search ≤ 150 ms, agents refused; `app/src-tauri/src/launcher.rs` — a press
opens the prepared window in well under 100 ms without building; `app/src/launcher/launcher.test.tsx`),
34–39 (`crates/cortex-core/tests/plugins.rs`, real sandboxed processes), 07 test 54 (`t54_…`), 04 tests
23, 34, 35 and the echo rule for every new kind (`tests/import_tools.rs`, `tests/echo_rule.rs`); plugin
view frame and the Touch-ID yes (`app/src/plugins/plugins.test.tsx`, `plugin_grant_needs_touch_id`).
Screenshots `docs/screenshots/phase8/launcher/`, `plugins/`, `import/`; films `docs/videos/phase8/
launcher.mp4`, `plugins.mp4` (60 fps; the import film was removed 2026-12-06 because it showed a real folder path; it is filmed again from merged main) on the invented record of `scripts/p8_launch_demo.mjs`.

Open: plugin `ai.complete`, `memory.recall`, event delivery, live view data by postMessage, plugin MCP
tools and importers exposed to agents and the hub; Notion/Readwise APIs; the launcher's Undo banner in the
main window and a conflict notice in Set-Up when ⌥Space is taken; JavaScriptCore without JIT in a
hardened, notarized build is not measured.

### Phase 8 – Notebooks (spec/15 Part B) · built 2026-12-04 on `p8/notebooks` (D-060), reworked 2026-12-06 on `p8/round1-notebooks` (D-081)

Built (D-060): Lab → Notebooks — sources as a view on the record (conversations, entries, notes, lessons,
files, folders), each with its switch; the chat answers only from the switched-on sources, every sentence
with footnote chips that open the evidence at the quoted words; source guide, study guide, FAQ, timeline,
briefing, Compare, "What is missing?" (web research only after a yes), mind map, slides, audio overview,
quiz with grading (each answer's source), card suggestions for Learn, sharing as a folder. Migration
V0048; REST `docs/api/notebooks.md`; CLI `cortex notebook …`.

Rework round 1 (critic A 5.5/10, `docs/reviews/phase8_criticA.md`; D-081):
- **A model writes when the person chose one.** Chat, quiz, mind map, "What is missing?", Compare and the
  audio script go through `llm::call` (mode, space cap, the send gate with redaction and pseudonyms,
  budget, schema, quote check: an item whose quote is not in its source is dropped and counted). Without a
  model each output says "Laid out by rules — no model ran" and why; the chat says "No AI · quoted from
  your sources". The service uses the built-in model under the gates of the person's Ask.
- **Audio overview with a voice.** The script is read by the Mac's own voice (`say`) line by line into
  `Notebooks/<slug>.m4a`; the page has a player (play, time, chapters) and "Interrupt and ask" on the
  left, the transcript on the right following the line being read; "Go on from line N".
- **The page.** Opening a source no longer squeezes the chat or the tiles (the evidence opens over the
  studio column); no raw record ids; "(date not proven)" instead of "(claimed)"; each saved kind once
  with its count; sources show their date; quiz verdicts in words (Right / Not quite / Not answered),
  empty answers never graded; slides grow with their text and open on the charts from the data.
- **The No-AI texts** no longer show filler words as topics, "What is I think …?" questions, assistant
  offers as open questions, or summaries that open with "Then …".
- **The demo record** (`demo/src/talk.rs`, N13): hand-written dialogues per project, eleven invented
  people, decisions, and threads over time (questions answered weeks later, views and numbers changed
  later). Same generator interface.
- **Shots with real model output** come from a test build (feature `test-unlock`, debug only):
  `scripts/p8n_service.sh --model` (the model file of the main checkout only referenced) and
  `node scripts/notebooks_demo.mjs setup --model --make`; `POST /api/builtin/test-local` switches the demo
  profile to the built-in model without Touch ID and keeps every memory job on the No-AI method.

Spec 15 notebook tests green automatically: 18 (`t18_…`), 19 (`t19_…`), 20 (`t20_…`), 21 as far as it can
be true (research waits for a yes), 22, 23 (`crates/cortex-core/tests/notebooks.rs`); the model path:
`model_quiz_mindmap_and_gaps_keep_only_items_with_a_true_quote`, `model_quiz_with_twin_options_gets_one_repair`,
`without_a_model_the_outputs_say_they_were_laid_out_by_rules`,
`model_on_the_cloud_path_never_sees_a_secret_of_the_sources`,
`the_audio_overview_is_read_by_a_local_voice_line_by_line`; in the service
`notebook_outputs_run_on_the_builtin_model_or_say_why_not` and
`test_builds_can_switch_to_the_builtin_model_without_touch_id`. Screenshots
`docs/screenshots/phase8/notebooks/`, film `docs/videos/phase8/notebooks.mp4` (film mode).

Open: an own ElevenLabs key (not wired), web/PDF/YouTube sources, the share page in a picture, the mind
map as particles (owner's call, critic b9), a cloud model in the service (no provider factory), the
side-by-side with NotebookLM (owner).

### Phase 8 – round 3: one record, every picture · agent S, 2026-12-12 on `p8/r3-shots` (after G and U)

Every still under `docs/screenshots/phase8/` and every film under `docs/videos/phase8/` was taken again
from **one debug build** of this branch (features `test-unlock`, `dev-identity`) on **one invented
record** in a neutral folder, made by `scripts/p8_one_record.sh`: the demo corpus, then the seeds of
Studio/Research/Reader, Learn (160 carded entries) and Canvas/Collections/Outliner on the same record,
the demo profile through `/api/lock/create`, the notebook, the fifteen tools' invented exports and the
invented plugins. The built-in model (main checkout's file, only referenced) was switched on for the
Notebooks outputs, the launcher's `?` and the Notebooks film, and switched off again for everything that
proves the rules path (Learn, Studio, Research, Canvas Fill, the Cards tile). A Research answer by the
model could not be taken: the owner's Blender left too little memory for it (the memory gate said so). `settle()`
ran before every still. Critic item → proof file: `docs/reviews/phase8_round3_s.md`.

Small app faults found in these pictures and fixed (each with a test): Research did not quote the
record's own decision in a big record (R1); Canvas Fill and the Reader's CONNECTED showed the same words
up to five times; the launcher's `?` passages showed `‹person:P3›` instead of a name and raw `^blk-`
addresses; the timeline said "(claimed)" where the rest says "(date not proven)"; model quiz options came
with written letters ("a) … c) … c) …"); the rules briefing listed requests as decisions; long notebook
source titles ran into their date line.

Measurements (headless Chrome, ANGLE Metal, 1440 × 900 at device scale 2, M2 Pro; no M1 here):
- **15 test 25** (Learn review with the particle turn): on a quiet Mac (load 3–4) 60 fps, one dropped frame in
  2,410; while the owner's Blender rendered (load 12–16) the median frame stayed 16.7 ms, the mean 47–49 fps
  (`docs/logs/phase8/spec15_t25_learn_review_frame_times_s.log`).
- **13 test 18** (new views 60 fps): **not met** under that load (the only one there was): median 16.7 ms in
  every view, mean 48–52 fps for Candidates, Spectrum small multiples and the CRT start, 31–35 fps for the
  Scoreboard and the Spectrum, 28 fps for the Hypothesis tree (about 60,000 branches redrawn on a camera
  turn). The record's run has about 60,000 threads; 200,000 were not reached. A quiet-Mac and M1 run is open
  (`docs/logs/phase8/spec13_t18_lab_views_frame_times_s.log`).

One full test run of merged main (1a88051), recorded by the main session: `cargo fmt` and clippy
`-D warnings --all-features --all-targets` on the workspace clean; `cargo test --workspace
--all-features` 101 suites, 1,420 passed, 0 failed, 14 ignored (one built-in notebook test failed first
against the strict rules of D-090 and was fixed in 1a88051 with a richer source); vitest 87 files,
739 of 739; prettier, `scripts/forbidden.sh`, `scripts/check_doc_links.py` and
`scripts/check_docs_private.sh` clean. 2026-12-12, M2 Pro, load average 12–18.
