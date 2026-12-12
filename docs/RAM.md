# Memory of CORTEX

Measured by `scripts/ramcheck.mjs` (spec/20_wenig_ram.md): `phys_footprint` summed over every process of the
app — service, app, and the WebKit helpers the app is responsible for — in MiB as Activity Monitor shows it.
Rest values are the mean of 5 s after 10 s of rest; peaks are the highest of the samples taken every 250 ms.
Newest run last.

## before (state of phases 1–3) · 2026-12-03 15:24 UTC · release build · 99,999 entries · Apple M2 Pro, 16 GB · window 1440 × 900 pt at the display's scale

| Scenario | Budget | Measured | | Mean | Peak | Service | App | WebContent | WebKit GPU | WebKit Network |
|---|---|---|---|---|---|---|---|---|---|---|
| Background: window closed, service only | ≤ 45 MB | **168 MB** | **over** | 168 | 168 | 168 | – | – | – | – |
| Window open, brain at rest | ≤ 220 MB | **573 MB** | **over** | 573 | 579 | 147 | 44 | 237 | 137 | 8 |
| Window open, full load (morph, shockwave, search, panels) | ≤ 300 MB peak | **763 MB** | **over** | 692 | 763 | 259 | 44 | 313 | 165 | 10 |
| Window minimised (after 5 s) | ≤ 130 MB | **527 MB** | **over** | 527 | 603 | 143 | 28 | 209 | 138 | 8 |
| All forms in turn: growth from round 3 to round 5 | ≤ 10 MB | **−45.6 MB** | ok | 553 | 855 | 154 | 29 | 213 | 148 | 8 |

Not measured in this run:
- Each `cortex mcp` bridge ≤ 4 MB — `cortex mcp` is built in phase 4.
- Record with 1,000,000 entries, brain at rest ≤ 320 MB — needs a generated record of that size (a long run, to be announced).
- Import of a 1 GB ChatGPT export: service + ≤ 200 MB — needs a generated 1 GB export (a long run, to be announced).
- Embedding job + ≤ 70 MB, back to rest after 60 s — no embedding model is bundled yet.
- Transcription only loaded during the job — transcription is built in phase 6.
- 8 hours open: end ≤ start + 25 MB — an 8-hour run, to be announced.

## Look comparison: noise floor (2026-12-03)

The unchanged state rendered again and compared with its own reference clips (`scripts/lookcheck.sh`,
`docs/videos/ram-reference/`). Two renders of the same state are not bit-equal (GPU float noise in the
simulation, film grain), so this is what "no change" looks like; a real change has to be judged against it.
Bars of spec 20 §3.5: mean ≥ 0.98, no frame below 0.95.

```
clip                 mean   lowest  verdict
boot.full          0.9969   0.9893  ok (100 frames)
birth.full         0.9986   0.9964  ok (331 frames)
morph.full         0.9968   0.9880  ok (150 frames)
dimension.full     0.9957   0.9834  ok (186 frames)
click.full         0.9962   0.9777  ok (127 frames)
magnet.full        0.9974   0.9888  ok (189 frames)
search.full        0.9963   0.9909  ok (162 frames)
scrub.full         0.9971   0.9903  ok (198 frames)
panels.full        0.9961   0.9896  ok (156 frames)
forms.full         0.9967   0.9835  ok (670 frames)
boot.calm          1.0000   1.0000  ok (70 frames)
morph.calm         0.9981   0.9914  ok (121 frames)
click.calm         1.0000   1.0000  ok (97 frames)
search.calm        0.9969   0.9933  ok (133 frames)
scrub.calm         1.0000   1.0000  ok (168 frames)
panels.calm        0.9978   0.9910  ok (127 frames)
boot.off           1.0000   1.0000  ok (48 frames)
morph.off          1.0000   0.9999  ok (99 frames)
click.off          0.9994   0.9568  ok (75 frames)
search.off         1.0000   0.9997  ok (111 frames)
```

The thinnest margin is one frame of `click.off` (0.9568): the frame in which the inspector appears.

## ram-window, for comparison (20,000-entry record): reopen as it was (boot again) and reopen with WebKit GPU/Network left running · 2026-12-03 17:09 UTC · release build · 19,999 entries · Apple M2 Pro, 16 GB · window 1440 × 900 pt at the display's scale

| Scenario | Budget | Measured | | Mean | Peak | Service | App | WebContent | WebKit GPU | WebKit Network |
|---|---|---|---|---|---|---|---|---|---|---|
| Window opened again the old way (boot plays again) | ≤ 400 ms | **11281 ms** | **over** | 571 | 571 | 109 | 43 | 308 | 104 | 7 |
| Window opened again with WebKit GPU and Network left running | ≤ 400 ms | **5562 ms** | **over** | 560 | 560 | 103 | 47 | 290 | 112 | 7 |

- Window opened again the old way (boot plays again): 11281 ms from the request to the first presented frame with the form standing (window built after 166 ms; the page itself needed 9709 ms from its start); form "anatomy", picture from: boot.
- Window opened again with WebKit GPU and Network left running: 5562 ms from the request to the first presented frame with the form standing (window built after 175 ms; the page itself needed 1896 ms from its start); form "clusters", picture from: snapshot. Compared with the state the window closed with: area, form, lens settings, panels, camera and particle positions are the same.
- **Not representative:** while this run was taken the machine went to a load average of 116 (other builds and a virus scanner; `uptime` right after: 116.01 41.09 23.21). The times say how slow a process start is on a machine that busy, nothing about the app. The same two scenarios measured a minute earlier at load 9, not written: 3,503 ms and 3,928 ms (boot again), 470 ms (helpers left running).

## service before (ram/service start, b6e4ec3) · 2026-12-03 15:32 UTC · release build · 99,999 entries · Apple M2 Pro, 16 GB · window 1440 × 900 pt at the display's scale

| Scenario | Budget | Measured | | Mean | Peak | Service | App | WebContent | WebKit GPU | WebKit Network |
|---|---|---|---|---|---|---|---|---|---|---|
| Background: window closed, service only | ≤ 45 MB | **102 MB** | **over** | 102 | 102 | 102 | – | – | – | – |

Not measured in this run:
- Each `cortex mcp` bridge ≤ 4 MB — `cortex mcp` is built in phase 4.
- Record with 1,000,000 entries, brain at rest ≤ 320 MB — needs a generated record of that size (a long run, to be announced).
- Import of a 1 GB ChatGPT export: service + ≤ 200 MB — needs a generated 1 GB export (a long run, to be announced).
- Embedding job + ≤ 70 MB, back to rest after 60 s — no embedding model is bundled yet.
- Transcription only loaded during the job — transcription is built in phase 6.
- 8 hours open: end ≤ start + 25 MB — an 8-hour run, to be announced.

## ram-window (20,000-entry record): closing destroys the web view, menu-bar item stays, WebKit helpers end; reopen from saved state and viz_snapshot.bin · 2026-12-03 17:23 UTC · release build · 19,999 entries · Apple M2 Pro, 16 GB · window 1440 × 900 pt at the display's scale

| Scenario | Budget | Measured | | Mean | Peak | Service | App | WebContent | WebKit GPU | WebKit Network |
|---|---|---|---|---|---|---|---|---|---|---|
| Window open, brain at rest | ≤ 220 MB | **493 MB** | **over** | 493 | 506 | 90 | 25 | 267 | 105 | 7 |
| Window closed for 10 s: service and menu-bar app | ≤ 45 MB | **99 MB** | **over** | 99 | 106 | 75 | 24 | – | – | – |
| Window opened again: until the brain stands as it was left | ≤ 400 ms | **934 ms** | **over** | 652 | 798 | 102 | 43 | 375 | 125 | 7 |

- Window closed: WebContent gone after 517 ms, WebKit GPU after 517 ms, WebKit Network after 517 ms (limit 2000 ms); the page had saved its state when its web view was destroyed 170 ms after the close.
- Window opened again: until the brain stands as it was left: 934 ms from the request to the first presented frame with the form standing (window built after 160 ms; the page itself needed 548 ms from its start); form "clusters", picture from: snapshot; load average of the machine at that time: 15.9 on 12 cores. Compared with the state the window closed with: area, form, lens settings, panels, camera and particle positions are the same. Picture before the close against the first picture after: SSIM 0.9994.

## SQLite: cache 4 MB per connection, two pooled readers, shrink_memory after start and jobs · 2026-12-03 15:39 UTC · release build · 99,999 entries · Apple M2 Pro, 16 GB · window 1440 × 900 pt at the display's scale

| Scenario | Budget | Measured | | Mean | Peak | Service | App | WebContent | WebKit GPU | WebKit Network |
|---|---|---|---|---|---|---|---|---|---|---|
| Background: window closed, service only | ≤ 45 MB | **16 MB** | ok | 16 | 16 | 16 | – | – | – | – |

Not measured in this run:
- Each `cortex mcp` bridge ≤ 4 MB — `cortex mcp` is built in phase 4.
- Record with 1,000,000 entries, brain at rest ≤ 320 MB — needs a generated record of that size (a long run, to be announced).
- Import of a 1 GB ChatGPT export: service + ≤ 200 MB — needs a generated 1 GB export (a long run, to be announced).
- Embedding job + ≤ 70 MB, back to rest after 60 s — no embedding model is bundled yet.
- Transcription only loaded during the job — transcription is built in phase 6.
- 8 hours open: end ≤ start + 25 MB — an 8-hour run, to be announced.

## ram-window (20,000-entry record), second run with the two comparisons: helpers left running, boot again · 2026-12-03 17:24 UTC · release build · 19,999 entries · Apple M2 Pro, 16 GB · window 1440 × 900 pt at the display's scale

| Scenario | Budget | Measured | | Mean | Peak | Service | App | WebContent | WebKit GPU | WebKit Network |
|---|---|---|---|---|---|---|---|---|---|---|
| Window opened again: until the brain stands as it was left | ≤ 400 ms | **1090 ms** | **over** | 631 | 732 | 110 | 43 | 355 | 117 | 7 |
| Window opened again with WebKit GPU and Network left running | ≤ 400 ms | **868 ms** | **over** | 680 | 817 | 109 | 44 | 384 | 136 | 7 |
| Window opened again the old way (boot plays again) | ≤ 400 ms | **3767 ms** | **over** | 693 | 754 | 99 | 34 | 421 | 132 | 7 |

- Window opened again: until the brain stands as it was left: 1090 ms from the request to the first presented frame with the form standing (window built after 87 ms; the page itself needed 705 ms from its start); form "clusters", picture from: snapshot; load average of the machine at that time: 15.9 on 12 cores. Compared with the state the window closed with: area, form, lens settings, panels, camera and particle positions are the same. Picture before the close against the first picture after: SSIM 1.0000.
- Window opened again with WebKit GPU and Network left running: 868 ms from the request to the first presented frame with the form standing (window built after 149 ms; the page itself needed 414 ms from its start); form "clusters", picture from: snapshot; load average of the machine at that time: 12.3 on 12 cores. Compared with the state the window closed with: area, form, lens settings, panels, camera and particle positions are the same. Picture before the close against the first picture after: SSIM 0.9999.
- Window opened again the old way (boot plays again): 3767 ms from the request to the first presented frame with the form standing (window built after 65 ms; the page itself needed 3578 ms from its start); form "anatomy", picture from: boot; load average of the machine at that time: 14.6 on 12 cores.

## service: + space-saving allocator mode, memory given back when idle, pressure signal, /api/memory · 2026-12-03 17:19 UTC · release build · 99,999 entries · Apple M2 Pro, 16 GB · window 1440 × 900 pt at the display's scale

| Scenario | Budget | Measured | | Mean | Peak | Service | App | WebContent | WebKit GPU | WebKit Network |
|---|---|---|---|---|---|---|---|---|---|---|
| Background: window closed, service only | ≤ 45 MB | **7 MB** | ok | 7 | 7 | 7 | – | – | – | – |

Not measured in this run:
- Each `cortex mcp` bridge ≤ 4 MB — `cortex mcp` is built in phase 4.
- Record with 1,000,000 entries, brain at rest ≤ 320 MB — needs a generated record of that size (a long run, to be announced).
- Import of a 1 GB ChatGPT export: service + ≤ 200 MB — needs a generated 1 GB export (a long run, to be announced).
- Embedding job + ≤ 70 MB, back to rest after 60 s — no embedding model is bundled yet.
- Transcription only loaded during the job — transcription is built in phase 6.
- 8 hours open: end ≤ start + 25 MB — an 8-hour run, to be announced.


## service: final state of ram/service · 2026-12-03 17:34 UTC · release build · 99,999 entries · Apple M2 Pro, 16 GB · window 1440 × 900 pt at the display's scale

| Scenario | Budget | Measured | | Mean | Peak | Service | App | WebContent | WebKit GPU | WebKit Network |
|---|---|---|---|---|---|---|---|---|---|---|
| Background: window closed, service only | ≤ 45 MB | **7 MB** | ok | 7 | 7 | 7 | – | – | – | – |

Not measured in this run:
- Each `cortex mcp` bridge ≤ 4 MB — `cortex mcp` is built in phase 4.
- Record with 1,000,000 entries, brain at rest ≤ 320 MB — needs a generated record of that size (a long run, to be announced).
- Import of a 1 GB ChatGPT export: service + ≤ 200 MB — needs a generated 1 GB export (a long run, to be announced).
- Embedding job + ≤ 70 MB, back to rest after 60 s — no embedding model is bundled yet.
- Transcription only loaded during the job — transcription is built in phase 6.
- 8 hours open: end ≤ start + 25 MB — an 8-hour run, to be announced.

## Service (20 §3.2, §3.6, §3.7): where the memory was, what each change is worth

Branch `ram/service`. Measured on the 100,000-entry demo record (99,999 entries, database 221 MB), release
build, Apple M2 Pro, with `scripts/ramcheck.mjs --scenarios background` (the runs above) and, for the
service under work, with `scripts/ram_service.py` (same footprint reader; MiB). The Mac was busy with
other work during every run; times are comparable only inside one table, where the variants ran in turn.

### Where the 168 MB were

`footprint`, `vmmap --summary` and `heap` on the service 12 s after start (88 MB in that run; the 102 MB
of `ramcheck` and the 168 MB of the first baseline are the same picture after more requests):

| Part | MB | What it is |
|---|---|---|
| Page cache of the write connection | 79 | 15,838 pages of 4 KB, each in a 5 KB block of the allocator. `cache_size` was 64 MB per connection, and the `quick_check` at start reads the whole database through it. |
| Other heap | 4.5 | the parsed schema of the open connections, Tokio, the HTTP server |
| Program data, stacks, allocator bookkeeping | 3 | `__DATA*` 1.5, malloc metadata 0.7, page table 0.4, stacks 0.2 |
| Canvas snapshot, caches, event ring | 0 | nothing of these is held between requests; the ring was empty |

Under work the rest came on top: every request opened a new read connection with its own 64 MB cache,
the snapshot was built as a list of rows, then as blocks, then copied once more behind its dictionary,
and nothing the allocator got back was returned to the system. Two windows' worth of requests, twice:
88 MB at rest → 300 MB peak → still 300 MB ten seconds later.

### What each change is worth

Background (`ramcheck`, rest value): **168 / 102 MB → 16 MB → 7 MB** (budget 45).

| Change | Background | Measured effect |
|---|---|---|
| Start (b6e4ec3) | 102 | |
| SQLite: `cache_size` 4 MB per connection, one writer + two pooled readers, `shrink_memory` after start and after jobs | 16 | load run: peak 291 → 85 MB; a request no longer opens, keys and parses a connection (hit list median 134 → 64 ms) |
| Snapshot encoded block by block, sent without a second copy | | six snapshots in a row: peak 216 → 26 MB, 230 → 204 ms each |
| Search highlight (`/api/search/nums`) from the index alone | | slowest keystroke 125 → 17 ms (table below) |
| Tokio: 2 workers, at most 4 blocking threads, stacks 512 KiB | | threads at rest 10 → 7; no measurable memory (an untouched stack costs nothing) |
| System allocator in its space-saving mode, memory given back 3 s after the last request and after jobs | 7 | load run: 10 s after the work 47 MB → 7.5 MB (table below) |
| Statements of the import kept prepared; writer cache 32 MiB while a job runs | | import of the record: 53 s → 29–31 s (table below) |

The service under work, variants in turn (`ram_service.py load`: the snapshot, 124 keystrokes with hit
nums and hit list, excerpts, status — from two clients at once, twice):

| | at rest | peak | 10 s after | keystroke → hit nums, median / p95 | hit list, median / p95 | after "warn" |
|---|---|---|---|---|---|---|
| before | 88.4 | 300.4 | 300.4 | 72.5 / 295 ms | 84.6 / 301 ms | – |
| now | 7.0 | 30.4 | 7.5 | 3.7 / 19.7 ms | 81.4 / 352 ms | 5.8 |
| now, allocator in default mode | 13.7 | 51.1 | 47.3 | 3.5 / 21.7 ms | 76.9 / 292 ms | 47.3 |

Six snapshots alone (`ram_service.py snap`, in turn, twice): before 287 / 316 ms each, peak 220 MB;
now 209 / 231 ms, peak 18.5 MB, back at 7 MB after ten seconds. Start to first answer: 1.8–1.9 s before,
1.85–2.35 s now (four starts each; the `quick_check` of the 221 MB file is most of it either way).

Import of the 100,000-entry record into a new folder (`ram_service.py install`, in turn):

| | seconds | peak | 15 s after |
|---|---|---|---|
| before | 53.2 (46.7–48.0 in four earlier runs) | 101 | 101 |
| only the 4 MB cache | 56.1 | 27 | 23 |
| + writer cache 32 MiB while a job runs | 49.8, 51.1 | 62 | 54 |
| + statements kept prepared (allocator in default mode) | 23.8, 24.3, 24.4 | 62 | 38–62 |
| **now** (+ space-saving allocator mode) | **29.3, 31.1** (34.2 in an earlier series; one run of 99 s while the Mac's load average was 75 is left out) | **58** | **13** |

A profile of the import (`sample`, 6 s) showed about two fifths of its time in `sqlite3Prepare`: the same two dozen
statements were parsed again for every entry. They are now prepared once per connection
(`db::Cached`), which is what pays for the allocator mode.

### Decisions (for docs/DECISIONS.md)

**Allocator.** Chosen: the system allocator in its space-saving mode (`MallocSpaceEfficient=1`, set by
`cortex daemon` restarting itself in place once, and by the launchd entry), plus giving memory back
when the service turns idle. By measurement between the two modes of the system allocator, the only
candidates that could be measured: **mimalloc and jemalloc are not on this Mac and the work was to be
done without downloads**, so the comparison 20 §3.2 asks for is still open. The numbers to beat are in
the two tables above: in default mode the allocator keeps what it once had (47 MB ten seconds after a
busy window with 4 MB in use, 38–62 MB after an import; neither `malloc_zone_pressure_relief` nor the
pressure reaction moves it), in space-saving mode the service is back at 7.5 MB and 13 MB. The price is
speed where many small blocks come and go: the import takes 29–31 s instead of 24 s — still 42 % faster
than before this branch. To compare the two crates later: add one as `#[global_allocator]` in
`crates/cortex/src/main.rs`, start with `MallocSpaceEfficient=0`, run `ram_service.py load` and
`install`.

**`mmap_size`: not used.** SQLCipher never reads through a memory map: with a codec the pager takes the
copying path (`setGetterMethod` in the bundled source: `getPageMMap` only `&& pPager->xCodec==0`).
Checked on the record: with `mmap_size` 1 GiB and a full scan of `records`, `vmmap` shows no mapping of
`cortex.db` (only the 32 KB `-shm`). A mapped page would be cipher text anyway; its plain copy has to
live on the heap.

**`temp_store = FILE`: not used, on purpose.** SQLCipher encrypts the database, its journal and its
WAL, not temporary files (the build is `SQLITE_TEMP_STORE=2`, so the pragma would be obeyed). The test
`db::tests::temp_store_file_would_write_plain_text` shows it: a sort of 12 MB with `temp_store = FILE`
leaves the text of the entries readable in a temporary file; with `MEMORY` nothing leaves memory. The
record's confidentiality goes first. Temporary data is bounded another way: the snapshot walks the
index `idx_rec_created` (no sort), the search and ledger lists have a `LIMIT` (a top-N sort holds only
that many rows), and what a job's sort took goes back when the job ends.

**Readers.** Two read connections are kept and lent in turn. A reader waits at most 50 ms for one;
after that, or at once when its own thread already holds one (waiting would never end), it works on a
temporary third that is closed afterwards. Counted in `/api/memory` (`readers_overflow`): 0 in every
load run.

**Writer cache while a job runs: 32 MiB**, 4 MiB otherwise. With 4 MiB the import was a fifth slower
(56 s against 47 s): its indexes are touched all over the file and every page was decrypted again and
again. 20 §2 gives an import 200 MB above rest; measured peak 58 MB.

**Search stays FTS5 with the `unicode61` tokenizer; no trigram index, no migration V0027.** Record
search already runs in the service and no index lives in the page. What was slow per keystroke was not
the tokenizer but looking every hit up in `records` again. SQL time per typed prefix of "memory",
"deploy", "budget", "error", "the plan" (best of 3, 4 MB cache):

| | slowest keystroke | hits there | database |
|---|---|---|---|
| before: index + lookup of every hit | 124.5 ms | "t", 87,080 | 221 MB |
| now: index alone (same hits, same order) | 16.6 ms ("t"); 6.6 ms for every other prefix | | 221 MB |
| trial: trigram index over the first 160 characters | 3.9 ms, but nothing for one or two letters and other hits (133 instead of 255 for "mem") | | 252 MB (+ 30.9 MB) |
| trial: trigram index over the whole text | – | | 288 MB (+ 67.1 MB) |
| trial: `unicode61` with one-letter prefixes | 3.4 ms | | 228 MB (+ 7 MB) |

Through HTTP, two clients at once: median 3.7 ms, p95 19.7 ms (before 72.5 / 295 ms). The single-letter
case is the only one near 16 ms; a one-letter prefix index would bring it to 3 ms for 7 MB of disk, but
needs the index rebuilt in a migration (and the copy of the database a migration makes first) — not
done. The hit list (`/api/records`, best 50 by rank) is unchanged in what it answers and in its time;
it ranks and cuts an excerpt for every hit before it takes 50, which is where its 80 ms go.

**Not written to disk: `viz_snapshot.bin`.** The service holds no snapshot between requests, so there is
nothing to move to disk for its sake; and the columns and group names of the snapshot would lie next to
the sealed database in the clear. If the window wants its particle positions on disk (20 §3.1), that is
a decision about what may be stored unsealed.

### Not measured here

- The 16 ms of 20 test 13 is keystroke → first frame; measured here is the service's part.
- `ramcheck --scenarios idle` (the service column with the window open) could not be run from this
  worktree: the app binary copied from the main checkout stayed at 0.2 MB and showed no window within a
  minute, and the app was not to be built here. The load table above stands in for it: the same
  requests the window makes, from two clients.
- `memory_pressure -S` was not run: it puts the whole Mac under pressure and needs an administrator.
  The reaction is tested through the same function the signal calls (`State::on_pressure`) and, on a
  running development service, through `POST /api/memory/pressure` (the "after warn" column).
- A record whose time order differs from its import order (old exports brought in late): the snapshot
  then walks the table out of order with a 4 MB cache. On the demo record both orders agree.
- Embedding model (20 §3.2): none is bundled yet; nothing to load late or unload.

## Import of a large ChatGPT export (spec 20 §2 and test 14) · 2026-12-03

`node scripts/ramcheck.mjs --scenarios import [--export-mb N] [--export-form zip|folder]`: the service alone on
an empty record, its rest value (mean of 5 s after 10 s of rest), then `cortex import chatgpt_export --path …`,
the service sampled every 250 ms until the import job is done. Budget: peak − rest ≤ 200 MB. The duration runs
from queueing the job to the poll (once a second) that sees it done. Release build, Apple M2 Pro, 16 GB; the
machine was shared with other builds during all runs.

The export is invented (`cortex-demo chatgpt-export`, seed 20261203), newest conversation first as the product
writes it. 1024 MiB: 26,935 conversations (11,251 with branches), 582,126 message nodes, 524,255 entries after the
import, 97 MB as a ZIP. 100 MiB: 2,628 conversations, 57,165 nodes, 51,575 entries.

| State | Export | Rest | Peak | Peak − rest | ≤ 200 MB | Duration |
|---|---|---|---|---|---|---|
| before (everything parsed, then stored) | 100 MiB ZIP | 11 | 244 | **+232 MB** | **over** | 44 s |
| before | 1024 MiB ZIP | 11 | 1599 | **+1588 MB** | **over** | 661 s |
| streaming, up to 64 MiB of conversations waiting unpacked | 100 MiB ZIP | 10 | 180 | +170 MB | ok | 191 s ¹ |
| the same build again | 100 MiB ZIP | 11 | 192 | +181 MB | ok | 44 s |
| the same build | 100 MiB folder | 11 | 125 | +115 MB | ok | 41 s |
| streaming, up to 32 MiB waiting, packed | 100 MiB ZIP | 11 | 152 | +142 MB | ok | 38 s |
| the same build | 1024 MiB ZIP | 11 | 236 | +225 MB | **over** | 518 s |
| the same build | 1024 MiB folder | 11 | 131 | **+119 MB** | ok | 518 s |
| **now**: up to 16 MiB waiting, packed, buffers reused | 1024 MiB ZIP | 11 | 147 | **+136 MB** | ok | 419 s |
| now | 100 MiB ZIP | 11 | 112 | +101 MB | ok | 33 s |
| now | 100 MiB folder | 11 | 125 | +114 MB | ok | 34 s |
| now, the committed build (305560a; run written out below) | 1024 MiB ZIP | 11 | 154 | **+143 MB** | ok | 429 s |

¹ One run; the same build took 44 s the next time. Not explained.

What changed: the importers of the export archives (`chatgpt_export`, `claude_export`, `gemini_takeout`) hand
their conversations to the store loop one at a time. The export is read twice: once to count what is damaged and
to note where every conversation lies and when it started, then again oldest first, which is the order the
all-at-once parser stored them in. A folder or a plain file is read in place. A ZIP entry cannot be read
backwards, so it is unpacked again from its start for every stretch of the order (about eight times for this
1 GiB export), and conversations met before their turn wait packed, at most 16 MiB of them.

What the remaining 120–140 MB are: not the export. In the 1024 MiB folder run the first pass (8 s, the whole
file once) ran at 14–16 MB; with the first stored conversations the service grew to about 100 MB within 6 s and
then stayed there (100 → 105 MB over the next 500 s, short spikes to 131). That is the record's side of the
import, the same for an export of any size; `db.rs` gives every connection a page cache of 64 MiB
(`cache_size = -65536`), which spec 20 §3.2 sets to 4 MB. Its share was not measured separately.

Duration (test 14, "not more than 10 % slower than before"): 661 s before; 518 s, 419 s and 429 s after for
the same ZIP. The runs after differ among themselves by more than the 10 % that is to be shown, so they say
"not slower", not by how much it is faster.

Not measured: the state before with the folder form; the 1024 MiB folder on the last build (only the ZIP path
changed after that run); a MacBook Air M1 with 8 GB. The first attempt at the 1024 MiB run before the change
gave no numbers: the job poll of the script failed once and its service kept running; both are fixed in the
script.

## import, streaming (ram/import 305560a) · 2026-12-03 18:12 UTC · release build · 524,255 entries · Apple M2 Pro, 16 GB

| Scenario | Budget | Measured | | Mean | Peak | Service | App | WebContent | WebKit GPU | WebKit Network |
|---|---|---|---|---|---|---|---|---|---|---|
| Import of a ChatGPT export: service peak over its rest value | ≤ 200 MB | **+143 MB** | ok | 123 | 154 | 154 | – | – | – | – |

Import: `target/ram-export/chatgpt-1024m.zip` (ZIP, conversations 1024 MiB unpacked) · rest 11 MB · peak 154 MB · peak − rest 143 MB · 429 s · 524,255 new entries.

Not measured in this run:
- Each `cortex mcp` bridge ≤ 4 MB — `cortex mcp` is built in phase 4.
- Record with 1,000,000 entries, brain at rest ≤ 320 MB — needs a generated record of that size (a long run, to be announced).
- Embedding job + ≤ 70 MB, back to rest after 60 s — no embedding model is bundled yet.
- Transcription only loaded during the job — transcription is built in phase 6.
- 8 hours open: end ≤ start + 25 MB — an 8-hour run, to be announced.

## after service, window and import (page not yet changed) · 2026-12-03 18:22 UTC · release build · 99,999 entries · Apple M2 Pro, 16 GB · window 1440 × 900 pt at the display's scale

| Scenario | Budget | Measured | | Mean | Peak | Service | App | WebContent | WebKit GPU | WebKit Network |
|---|---|---|---|---|---|---|---|---|---|---|
| Background: window closed, service only | ≤ 45 MB | **6 MB** | ok | 6 | 6 | 6 | – | – | – | – |
| Window closed for 10 s: service and menu-bar app | ≤ 45 MB | **48 MB** | **over** | 48 | 48 | 7 | 41 | – | – | – |
| Window opened again: until the brain stands as it was left | ≤ 400 ms | **401 ms** | **over** | 593 | 705 | 7 | 42 | 375 | 162 | 7 |

- Window closed: WebContent gone after 247 ms, WebKit GPU after 247 ms, WebKit Network after 247 ms (limit 2000 ms); the page had saved its state when its web view was destroyed 52 ms after the close.
- Window opened again: until the brain stands as it was left: 401 ms from the request to the first presented frame with the form standing (window built after 59 ms; the page itself needed 264 ms from its start); form "clusters", picture from: snapshot; load average of the machine at that time: 4.9 on 12 cores. Compared with the state the window closed with: area, form, lens settings, panels, camera and particle positions are the same. Picture before the close against the first picture after: SSIM 0.9321.

Not measured in this run:
- Each `cortex mcp` bridge ≤ 4 MB — `cortex mcp` is built in phase 4.
- Record with 1,000,000 entries, brain at rest ≤ 320 MB — needs a generated record of that size (a long run, to be announced).
- Import of a 1 GB ChatGPT export: service + ≤ 200 MB — needs an empty record of its own: run it alone with `--scenarios import` (about 12 minutes).
- Embedding job + ≤ 70 MB, back to rest after 60 s — no embedding model is bundled yet.
- Transcription only loaded during the job — transcription is built in phase 6.
- 8 hours open: end ≤ start + 25 MB — an 8-hour run, to be announced.

## app starts in the allocator's space-saving mode · 2026-12-03 18:25 UTC · release build · 99,999 entries · Apple M2 Pro, 16 GB · window 1440 × 900 pt at the display's scale

| Scenario | Budget | Measured | | Mean | Peak | Service | App | WebContent | WebKit GPU | WebKit Network |
|---|---|---|---|---|---|---|---|---|---|---|
| Window closed for 10 s: service and menu-bar app | ≤ 45 MB | **21 MB** | ok | 21 | 21 | 6 | 16 | – | – | – |
| Window opened again: until the brain stands as it was left | ≤ 400 ms | **394 ms** | ok | 676 | 775 | 6 | 16 | 471 | 176 | 7 |

- Window closed: WebContent gone after 138 ms, WebKit GPU after 307 ms, WebKit Network after 138 ms (limit 2000 ms); the page had saved its state when its web view was destroyed 37 ms after the close.
- Window opened again: until the brain stands as it was left: 394 ms from the request to the first presented frame with the form standing (window built after 51 ms; the page itself needed 265 ms from its start); form "clusters", picture from: snapshot; load average of the machine at that time: 5.9 on 12 cores. Compared with the state the window closed with: area, form, lens settings, panels, camera and particle positions are the same. Picture before the close against the first picture after: SSIM 0.9416.

Not measured in this run:
- Each `cortex mcp` bridge ≤ 4 MB — `cortex mcp` is built in phase 4.
- Record with 1,000,000 entries, brain at rest ≤ 320 MB — needs a generated record of that size (a long run, to be announced).
- Import of a 1 GB ChatGPT export: service + ≤ 200 MB — needs an empty record of its own: run it alone with `--scenarios import` (about 12 minutes).
- Embedding job + ≤ 70 MB, back to rest after 60 s — no embedding model is bundled yet.
- Transcription only loaded during the job — transcription is built in phase 6.
- 8 hours open: end ≤ start + 25 MB — an 8-hour run, to be announced.

## ram-view 1: targets only while read (no tissue depth, R16F weighted depth, DOF/ID targets on demand), release when hidden, copy-free uploads, worker ends idle · 2026-12-03 16:00 UTC · release build · 99,999 entries · Apple M2 Pro, 16 GB · window 1440 × 900 pt at the display's scale

| Scenario | Budget | Measured | | Mean | Peak | Service | App | WebContent | WebKit GPU | WebKit Network |
|---|---|---|---|---|---|---|---|---|---|---|
| Window open, brain at rest | ≤ 220 MB | **568 MB** | **over** | 568 | 582 | 189 | 39 | 205 | 127 | 8 |
| Window open, full load (morph, shockwave, search, panels) | ≤ 300 MB peak | **727 MB** | **over** | 654 | 727 | 261 | 45 | 306 | 184 | 9 |
| Window minimised (after 5 s) | ≤ 130 MB | **384 MB** | **over** | 384 | 417 | 185 | 32 | 134 | 25 | 8 |
| All forms in turn: growth from round 3 to round 5 | ≤ 10 MB | **−60.1 MB** | ok | 592 | 803 | 198 | 36 | 210 | 140 | 8 |

Not measured in this run:
- Each `cortex mcp` bridge ≤ 4 MB — `cortex mcp` is built in phase 4.
- Record with 1,000,000 entries, brain at rest ≤ 320 MB — needs a generated record of that size (a long run, to be announced).
- Import of a 1 GB ChatGPT export: service + ≤ 200 MB — needs a generated 1 GB export (a long run, to be announced).
- Embedding job + ≤ 70 MB, back to rest after 60 s — no embedding model is bundled yet.
- Transcription only loaded during the job — transcription is built in phase 6.
- 8 hours open: end ≤ start + 25 MB — an 8-hour run, to be announced.

## ram-view 2: sprites as one triangle from the vertex number, nothing drawn at alpha 0, hover reads a 5 × 5 target, exposure readback buffer made once · 2026-12-03 17:51 UTC · release build · 99,999 entries · Apple M2 Pro, 16 GB · window 1440 × 900 pt at the display's scale

| Scenario | Budget | Measured | | Mean | Peak | Service | App | WebContent | WebKit GPU | WebKit Network |
|---|---|---|---|---|---|---|---|---|---|---|
| Window open, brain at rest | ≤ 220 MB | **664 MB** | **over** | 664 | 698 | 179 | 37 | 310 | 130 | 8 |
| Window open, full load (morph, shockwave, search, panels) | ≤ 300 MB peak | **1059 MB** | **over** | 858 | 1059 | 268 | 41 | 573 | 175 | 9 |
| Window minimised (after 5 s) | ≤ 130 MB | **537 MB** | **over** | 537 | 538 | 254 | 34 | 206 | 35 | 8 |
| All forms in turn: growth from round 3 to round 5 | ≤ 10 MB | **−24.8 MB** | ok | 724 | 1083 | 206 | 29 | 349 | 132 | 8 |

The window during the run — idle: seen at 2x · load: seen at 2x · round: seen at 2x.

Not measured in this run:
- Each `cortex mcp` bridge ≤ 4 MB — `cortex mcp` is built in phase 4.
- Record with 1,000,000 entries, brain at rest ≤ 320 MB — needs a generated record of that size (a long run, to be announced).
- Import of a 1 GB ChatGPT export: service + ≤ 200 MB — needs a generated 1 GB export (a long run, to be announced).
- Embedding job + ≤ 70 MB, back to rest after 60 s — no embedding model is bundled yet.
- Transcription only loaded during the job — transcription is built in phase 6.
- 8 hours open: end ≤ start + 25 MB — an 8-hour run, to be announced.

## before, measured again for the page (page sources of d415101, built-in display at 2x) · 2026-12-03 18:01 UTC · release build · 99,999 entries · Apple M2 Pro, 16 GB · window 1440 × 900 pt at the display's scale

| Scenario | Budget | Measured | | Mean | Peak | Service | App | WebContent | WebKit GPU | WebKit Network |
|---|---|---|---|---|---|---|---|---|---|---|
| Window open, brain at rest | ≤ 220 MB | **718 MB** | **over** | 718 | 739 | 130 | 40 | 396 | 145 | 7 |
| Window open, full load (morph, shockwave, search, panels) | ≤ 300 MB peak | **1077 MB** | **over** | 922 | 1077 | 258 | 41 | 601 | 181 | 9 |
| Window minimised (after 5 s) | ≤ 130 MB | **677 MB** | **over** | 677 | 690 | 252 | 38 | 352 | 28 | 6 |
| All forms in turn: growth from round 3 to round 5 | ≤ 10 MB | **−37.6 MB** | ok | 827 | 1046 | 177 | 39 | 430 | 173 | 8 |

The window during the run — idle: seen at 2x · load: seen at 2x · round: seen at 2x.

Not measured in this run:
- Each `cortex mcp` bridge ≤ 4 MB — `cortex mcp` is built in phase 4.
- Record with 1,000,000 entries, brain at rest ≤ 320 MB — needs a generated record of that size (a long run, to be announced).
- Import of a 1 GB ChatGPT export: service + ≤ 200 MB — needs a generated 1 GB export (a long run, to be announced).
- Embedding job + ≤ 70 MB, back to rest after 60 s — no embedding model is bundled yet.
- Transcription only loaded during the job — transcription is built in phase 6.
- 8 hours open: end ≤ start + 25 MB — an 8-hour run, to be announced.

## ram-view 3: final state of the page package (as ram-view 2, measured again) · 2026-12-03 18:21 UTC · release build · 99,999 entries · Apple M2 Pro, 16 GB · window 1440 × 900 pt at the display's scale

| Scenario | Budget | Measured | | Mean | Peak | Service | App | WebContent | WebKit GPU | WebKit Network |
|---|---|---|---|---|---|---|---|---|---|---|
| Window open, brain at rest | ≤ 220 MB | **621 MB** | **over** | 621 | 623 | 149 | 40 | 300 | 124 | 8 |
| Window open, full load (morph, shockwave, search, panels) | ≤ 300 MB peak | **1056 MB** | **over** | 886 | 1056 | 268 | 41 | 583 | 156 | 9 |
| Window minimised (after 5 s) | ≤ 130 MB | **586 MB** | **over** | 586 | 586 | 276 | 41 | 225 | 36 | 8 |
| All forms in turn: growth from round 3 to round 5 | ≤ 10 MB | **−61.6 MB** | ok | 844 | 1008 | 267 | 40 | 386 | 142 | 8 |

The window during the run — idle: seen at 2x · load: seen at 2x · round: seen at 2x.

Not measured in this run:
- Each `cortex mcp` bridge ≤ 4 MB — `cortex mcp` is built in phase 4.
- Record with 1,000,000 entries, brain at rest ≤ 320 MB — needs a generated record of that size (a long run, to be announced).
- Import of a 1 GB ChatGPT export: service + ≤ 200 MB — needs a generated 1 GB export (a long run, to be announced).
- Embedding job + ≤ 70 MB, back to rest after 60 s — no embedding model is bundled yet.
- Transcription only loaded during the job — transcription is built in phase 6.
- 8 hours open: end ≤ start + 25 MB — an 8-hour run, to be announced.

## The page and its graphics: where the memory is, and what was done (ram-view, 2026-12-03)

Read with `scripts/ramprobe.mjs` (`footprint`, `footprint -v` and `vmmap --summary` on the WebContent and the
WebKit GPU process of the measured app) and, for the engine's own share, with `window.__cortexMemory()`
(bytes per target, from size and format). 100,000-entry record: 104 k data nodes and 65 k structure nodes,
163,840 of them drawn (the engine's capacity).

**The display decides the numbers.** The app opens on the main display at that display's scale. The first
"before" run (15:24 UTC), the first probe and the run "ram-view 1" were taken while a 1920 × 1080 monitor at
1x was the main display: the canvas was 1240 × 872 px and its surfaces 4.4 MB (273 pages in
`footprint -v`), not 2480 × 1744 px. From about 16:30 UTC only the built-in display (2x) was connected, so
the baseline was measured again at 2x ("before, measured again for the page") and "ram-view 2" compares with
that run. A window that other windows cover, or that is on another desktop, is *hidden* for the page (macOS
tells WebKit; the page then parks, see below): `ramcheck` now writes whether the window was seen
(`scripts/window_seen.swift`), and a "window open" value without "seen" is a value of the hidden state.

### Breakdown before any change (window seen, 1x, 18 s after the page appeared)

| Process | MB | Item | MB | What it is |
|---|---|---|---|---|
| WebKit GPU | 138 | owned, not mapped: 865 pieces of 128 KB | 106 | the GPU's primitive list of the point pass (below) and the engine's textures |
| | | malloc | 13 | ANGLE and Metal objects |
| | | IOAccelerator and the rest | 19 | |
| WebContent | 177 | surfaces owned by the page (graphics, not mapped) | 72 | the canvas's own buffers and the backing stores of the page's layers |
| | | WebKit malloc | 62 | JavaScript heap of the page and of the layout worker, DOM, styles |
| | | JS VM Gigacage | 27 | typed arrays: layout, id columns, the worker's columns and the atlas |
| | | rest | 16 | JIT code, stacks, data segments |

At 2x (window seen, after the changes, 50 s after the page appeared, worker ended): WebContent 255 MB =
133 surfaces + 87 malloc + 19 typed arrays + 16 rest; GPU 127 MB = 85 in 698 pieces + 13 malloc + rest.
The page's dirty surfaces at 2x: one of 23 MB (the window's root layer), one of 17 MB (the canvas as
shown), three of 8 MB, one of 7 MB, tiles of 4 MB, and seven of 3.8 MB (1280 × 768 px at four bytes) that
are there at 1x and at 2x alike — 27 MB whose owner in the page was not found (open, see the end).

The engine's own textures, counted from size and format (MB):

| Target | Format | 1x before | 1x now | 2x before | 2x now |
|---|---|---|---|---|---|
| HDR colour | RGBA16F, canvas size | 8.7 | 8.7 | 34.6 | 34.6 |
| Weighted depth for the DOF | RG16F → R16F, canvas size, now only while the DOF runs | 4.3 | 2.2 | 17.3 | 8.7 |
| Tissue depth | DEPTH24, canvas size → only while tissue is drawn (never today) | 4.3 | 0 | 17.3 | 0 |
| DOF | RGBA16F, half size, now only while the aperture is open | 2.2 | 2.2 | 8.7 | 8.7 |
| Bloom chain | RGBA16F, six levels from half size | 2.9 | 2.9 | 11.5 | 11.5 |
| ID target (hover, only while the pointer is over the canvas) | RGBA32UI + depth at half the CSS size → R32UI + depth, 5 × 5 px | 5.4 | 0 | 5.4 | 0 |
| Particle state | 6 × RGBA32F + RGBA32UI, 1024 × 160 | 18.4 | 18.4 | 18.4 | 18.4 |
| **Sum** | | **46.2** | **34.4** | **113.2** | **81.9** |

Typed arrays the engine keeps (now): `meta` 2.6 MB (read at every layout, uploaded again per frame while
sizes morph), sizes on screen 0.7 MB (start of the next size morph); the size morph's from/to/delay arrays
(2 MB) only while it runs. The view keeps the layout on screen (4.5 MB: targets are read by hover zoom,
focus, labels, sparks and the demos; colour, size, flags and group by a repeated `setLayout` — boot in
Calm, the Off swap, birth) and the id columns (1.5 MB: hover, selection, scrubbing).

**The largest item of the GPU process is not a texture.** The 128-KB pieces stay when bloom, DOF and the
exposure readback are switched off, and are as many at 1x as at 2x (855–947, 107–118 MB). They are the tile
renderer's primitive list: Apple's GPU lists every primitive of a pass before it draws and keeps that
memory. Measured in headless Chrome (the same ANGLE/Metal path as WebKit; 77 k points; 128-KB pieces in its
GPU process 16 s after load): without the point pass 103–113; with it 504–562 (quads, instanced); half the
points 293; quarter-size or triple-size sprites 438 / 491 (size does not matter); varyings `flat` 449–475
(no difference); one triangle per sprite instead of a quad 442–477; that triangle from plain vertices
(`gl_VertexID`) instead of instances 420–421. About 0.5 KB per sprite whatever its shape. In the app at 2x:
900–947 pieces before, 698 after (117 → 85 MB).

Ruled out by measurement: the exposure readback's buffer (it was allocated again at every readback and is
allocated once now — the pieces did not change), the bloom and DOF targets, the simulation pass.

### What was done (spec 20 §3.3), each measured

| Change | Worth (measured) |
|---|---|
| Targets only while a pass reads them: no tissue depth, weighted depth in one channel (the HDR alpha already is the weight), DOF and weighted depth only while the aperture is open | engine textures 113.2 → 81.9 MB at 2x, 46.2 → 34.4 MB at 1x (counted) |
| Sprites as one triangle from the vertex number; a sprite of alpha 0 is not drawn (the 65 k structure nodes in every form but Anatomy) | GPU process, primitive list: 117 → 85 MB at 2x at rest in Anatomy |
| Hover: only the 5 × 5 px that are read are drawn (pick matrix); the ID pass no longer lists all points a second time and has no target of half the canvas | ID target 5.4 MB → 200 bytes; same hits at 40 positions |
| Hidden window (minimised, covered, other desktop, screen off): loop stands at once; after 5 s post targets, ID target and the canvas buffer are released, the worker ends; the first frame on return builds them again | minimised, WebContent + GPU: 347 → 159 MB at 1x, 380 → 241 / 261 MB at 2x |
| Uploads hand whole rows over as views; no zero arrays for velocities; size-morph arrays freed when it ends; exposure readback reuses its arrays | no 2.6 MB copy per upload (per frame while sizes morph); part of the WebContent numbers below |
| Layout worker ends after 30 s without work and starts again with the next request | WebContent typed arrays 40 → 19 MB between 18 s and 50 s after start (with the collector's own work) |
| Excerpt cache: 2,000 entries and 4 MB | bound only |
| One graphics context: `window.__cortexContexts()`; `#simtest` runs WebGL2 and WebGPU one after the other; `dispose` deletes every GPU object | 1 in the app, always |

WebContent + WebKit GPU, from the runs above (MB):

| Scenario | 1x before | 1x ram-view 1 | 2x before | 2x ram-view 2 | 2x ram-view 3 (final) |
|---|---|---|---|---|---|
| Window open, at rest | 237 + 137 = 374 | 205 + 127 = 332 | 396 + 145 = 541 | 310 + 130 = 440 | 300 + 124 = 424 |
| Full load, peak of each | 313 + 165 | 306 + 184 | 601 + 181 | 573 + 175 | 583 + 156 |
| Minimised | 209 + 138 = 347 | 134 + 25 = 159 | 352 + 28 = 380 | 206 + 35 = 241 | 225 + 36 = 261 |
| All forms in turn, mean | 213 + 148 = 361 | 210 + 140 = 350 | 430 + 173 = 603 | 349 + 132 = 481 | 386 + 142 = 528 |

Two runs of the same state differ by up to about 40 MB in the WebContent process (ram-view 2 and 3 are the
same engine code). One reason besides the collector: the page restores the view the last run left (form,
open drawer), so a run does not always start from the same picture. A picture of the measured app's window
(`ramprobe.mjs --shot`, the window is not raised) showed the final state drawing correctly in WebKit.

The budgets of §2 are for the whole family; the page alone is still above them in every scenario. What a
look-identical page cannot give back at 2x: the canvas's own buffers and the window's root layer (WebKit's,
≈ 60 MB), the HDR target at full size (35 MB), the particle state (18 MB), the primitive list of 164 k
sprites (≈ 85 MB).

### Look and speed

`scripts/lookcheck.sh` against `docs/videos/ram-reference/`, all twenty clips, final state (bars: mean
≥ 0.98, no frame below 0.95; the unchanged state gives 0.9957–1.0000 and a lowest frame of 0.9568):

```
clip                 mean   lowest  verdict
boot.full          0.9961   0.9819  ok (100 frames)
birth.full         0.9979   0.9950  ok (331 frames)
morph.full         0.9963   0.9894  ok (150 frames)
dimension.full     0.9956   0.9835  ok (186 frames)
click.full         0.9961   0.9777  ok (127 frames)
magnet.full        0.9972   0.9895  ok (189 frames)
search.full        0.9962   0.9897  ok (162 frames)
scrub.full         0.9970   0.9901  ok (198 frames)
panels.full        0.9964   0.9890  ok (156 frames)
forms.full         0.9967   0.9885  ok (670 frames)
boot.calm          0.9975   0.9957  ok (70 frames)
morph.calm         0.9979   0.9912  ok (121 frames)
click.calm         0.9973   0.9956  ok (97 frames)
search.calm        0.9969   0.9951  ok (133 frames)
scrub.calm         0.9973   0.9957  ok (168 frames)
panels.calm        0.9976   0.9910  ok (127 frames)
boot.off           0.9993   0.9992  ok (48 frames)
morph.off          0.9992   0.9973  ok (99 frames)
click.off          0.9986   0.9559  ok (75 frames)
search.off         0.9993   0.9988  ok (111 frames)
```

Two things in it are not noise and are known:

- The Off clips were bit-equal to their reference (1.0000); they are 0.9992–0.9994 now. One triangle per
  sprite is rasterised from other vertices than a quad, so a sprite's edge pixels differ in the last bit.
  With quads from vertex numbers the clips are 1.0000 again; the triangle is kept for its memory.
- `forms.full` passes in the run above (0.9967 / 0.9885) but came out 0.9929 / 0.9034 in two earlier runs:
  there the last morph (back to Anatomy) started one frame earlier than in the reference. The
  recorder steps frames in real time (105 ms per frame here) and the worker's Anatomy layout takes
  92–104 ms: in the reference it arrived just after the next frame (113 ms round trip), now just before
  (98 ms). Compared with the reference shifted by one frame that stretch is 0.984; unshifted 0.926. The
  other seven forms arrive within their frame in both versions.

Frame times, `node scripts/demo.mjs morph --json` (headless Chrome, development record, 77 k points, Q4),
before and after in turn on the same server: p50 16.7 / 16.7 ms, p95 17.4–17.6 / 17.3–17.5 ms, no missed
frames either way. Both are bound by the 60 Hz of the display: the numbers show that nothing got slower
than one frame, not how much GPU time a frame costs. The machine was shared and at times heavily loaded
(load average up to 200 while other work ran); the pairs above were taken at load 5–13.

Hover: the ID pass drew none of the dated entries (its time-window uniforms were never set), so hover
found no record; they are set now, and the 5 × 5 pass finds the same entries as a full-size pass at 40
positions.

### Open

- Seven surfaces of 1280 × 768 px (27 MB) in the WebContent process at 1x and 2x: owner not found.
- The page's layers above the canvas (three full-size SVG overlays, the labels) may each hold a backing
  store of canvas size; hiding the three SVGs in a test build gave no clear answer (the surfaces of two runs
  differ in size and format). Needs Web Inspector's layer view on a debug build.
- Undo return paths (09: up to three GPU snapshots) do not exist in the code yet: nothing to reduce.
- The worker hands its arrays over as transferables (it did before); `SharedArrayBuffer` is not available:
  neither the app's protocol nor the dev server sets COOP/COEP.
- Fonts are already woff2 subsets with unicode ranges (`@fontsource`); lists are not part of this package.

## after all five packages · 2026-12-03 18:35 UTC · release build · 99,999 entries · Apple M2 Pro, 16 GB · window 1440 × 900 pt at the display's scale

| Scenario | Budget | Measured | | Mean | Peak | Service | App | WebContent | WebKit GPU | WebKit Network |
|---|---|---|---|---|---|---|---|---|---|---|
| Background: window closed, service only | ≤ 45 MB | **6 MB** | ok | 6 | 7 | 6 | – | – | – | – |
| Window open, brain at rest | ≤ 220 MB | **469 MB** | **over** | 469 | 478 | 10 | 21 | 303 | 128 | 7 |
| Window open, full load (morph, shockwave, search, panels) | ≤ 300 MB peak | **756 MB** | **over** | 581 | 756 | 21 | 21 | 542 | 172 | 7 |
| Window minimised (after 5 s) | ≤ 130 MB | **282 MB** | **over** | 282 | 287 | 9 | 21 | 211 | 35 | 7 |
| All forms in turn: growth from round 3 to round 5 | ≤ 10 MB | **−195.7 MB** | ok | 455 | 712 | 10 | 21 | 325 | 92 | 7 |
| Window closed for 10 s: service and menu-bar app | ≤ 45 MB | **27 MB** | ok | 27 | 27 | 7 | 20 | – | – | – |
| Window opened again: until the brain stands as it was left | ≤ 400 ms | **435 ms** | **over** | 516 | 625 | 12 | 21 | 357 | 118 | 8 |

- Window closed: WebContent gone after 166 ms, WebKit GPU after 331 ms, WebKit Network after 166 ms (limit 2000 ms); the page had saved its state when its web view was destroyed 83 ms after the close.
- Window opened again: until the brain stands as it was left: 435 ms from the request to the first presented frame with the form standing (window built after 64 ms; the page itself needed 292 ms from its start); form "clusters", picture from: snapshot; load average of the machine at that time: 5.2 on 12 cores. Compared with the state the window closed with: area, form, lens settings, panels, camera and particle positions are the same. Picture before the close against the first picture after: SSIM 0.9322.

The window during the run — idle: seen at 2x · load: seen at 2x · round: not on screen (another desktop): hidden for the page.

Not measured in this run:
- Each `cortex mcp` bridge ≤ 4 MB — `cortex mcp` is built in phase 4.
- Record with 1,000,000 entries, brain at rest ≤ 320 MB — needs a generated record of that size (a long run, to be announced).
- Import of a 1 GB ChatGPT export: service + ≤ 200 MB — needs an empty record of its own: run it alone with `--scenarios import` (about 12 minutes).
- Embedding job + ≤ 70 MB, back to rest after 60 s — no embedding model is bundled yet.
- Transcription only loaded during the job — transcription is built in phase 6.
- 8 hours open: end ≤ start + 25 MB — an 8-hour run, to be announced.

## Look comparison after all five packages (2026-12-03, merged `main`)

All twenty clips against `docs/videos/ram-reference/` (`scripts/lookcheck.sh`). Bars: mean ≥ 0.98, no frame
below 0.95. The noise floor of the unchanged state is in the section above (mean 0.9957–1.0000, lowest 0.9568).

```
clip                 mean   lowest  verdict
boot.full          0.9962   0.9893  ok (100 frames)
birth.full         0.9979   0.9950  ok (331 frames)
morph.full         0.9967   0.9899  ok (150 frames)
dimension.full     0.9959   0.9824  ok (186 frames)
click.full         0.9965   0.9777  ok (127 frames)
magnet.full        0.9972   0.9895  ok (189 frames)
search.full        0.9966   0.9894  ok (162 frames)
scrub.full         0.9967   0.9904  ok (198 frames)
panels.full        0.9960   0.9895  ok (156 frames)
forms.full         0.9966   0.9886  ok (670 frames)
boot.calm          0.9975   0.9957  ok (70 frames)
morph.calm         0.9979   0.9911  ok (121 frames)
click.calm         0.9973   0.9956  ok (97 frames)
search.calm        0.9969   0.9954  ok (133 frames)
scrub.calm         0.9973   0.9957  ok (168 frames)
panels.calm        0.9976   0.9906  ok (127 frames)
boot.off           0.9993   0.9992  ok (48 frames)
morph.off          0.9993   0.9973  ok (99 frames)
click.off          0.9991   0.9989  ok (75 frames)
search.off         0.9993   0.9988  ok (111 frames)
```

Every clip passes. The Calm and Off clips that were bit-equal before (1.0000) are now 0.997–0.999: sprites are
drawn as one triangle instead of a quad (D-051). No blind critic round has judged the new look yet.

## ram-gpu: the WebKit GPU process (2026-12-03, branch `ram/gpu`)

**How it was measured.** Every `ramcheck` run of this package (19:17–20:40 UTC, three before and three
after) found the app window "not on screen (another desktop): hidden for the page", so none of them is a
valid "window open" value and none is written as a table here. The GPU process was measured instead with
a small off-screen WKWebView host (the same WebKit and the same AGX/Metal path as the app; its window is
ordered in far off screen, never on the owner's screen, with WebKit's occlusion and timer throttling
switched off, so the page counts as seen and draws at 60 fps). It loads the real page from a Vite server
whose `/api` goes to a service on the 100,000-entry demo record (163,840 sprites, canvas 2108 × 1482 px at
2x, Anatomy with DOF) and reads the host's `com.apple.WebKit.GPU` with `footprint -v` 23–30 s after the
start. A synthetic page with only the point pass was used to find the shape of the effect first.

**Where the 128-KB pieces come from.** They are the tile renderer's list of the primitives of one GPU
pass, and the driver keeps it at the size of the largest pass it has seen. Two things make it smaller:
fewer vertices per sprite and fewer sprites per pass.

| GPU process, real page, 100,000 entries | at rest (MB) | 128-KB pieces | full load (`#demo=ramload`), peak (MB) |
|---|---|---|---|
| before: one triangle per sprite, one pass | 125.3 / 126.5 / 125.8 | 731 / 740 / 731 | 161 / 161 |
| one point per sprite, one pass | 81.7 / 80.7 | 383 / 387 | – |
| points, 2 passes | 66.9 / 65.6 | 243 / 244 | – |
| points, 3 passes | 63.0 | 201 | – |
| **points, 4 passes (kept)** | **62.0 / 61.8** | **185 / 180** | **92 / 93 / 95 / 97** |
| points, 6 passes | 68.7 | 195 | – |
| triangles, 2 passes | 82.9 | 372 | – |
| triangles, 4 passes | 74.8 | 267 | – |
| points, 4 passes + bloom chain R11G11B10F (final) | 64.1 | 182 | – |

Paired `ramcheck` runs with the window hidden in both (only the load scenario draws there, so only its
peak compares): WebKit GPU at full load 154 (before) → 78 (points, 4 passes) → 65 (final).

At rest the GPU process (final) is 64 MB: 17 MB primitive list, 24 MB graphics (the engine's textures;
fewer bytes than counted, the GPU keeps render targets compressed), 18 MB malloc of ANGLE and Metal.

**Look.** All twenty clips against `docs/videos/ram-reference/`, final state:

```
clip                 mean   lowest  verdict
boot.full          0.9964   0.9904  ok (100 frames)
birth.full         0.9976   0.9945  ok (331 frames)
morph.full         0.9960   0.9845  ok (150 frames)
dimension.full     0.9955   0.9831  ok (186 frames)
click.full         0.9962   0.9773  ok (127 frames)
magnet.full        0.9969   0.9906  ok (189 frames)
search.full        0.9963   0.9909  ok (162 frames)
scrub.full         0.9964   0.9910  ok (198 frames)
panels.full        0.9961   0.9884  ok (156 frames)
forms.full         0.9964   0.9883  ok (670 frames)
boot.calm          0.9972   0.9954  ok (70 frames)
morph.calm         0.9976   0.9899  ok (121 frames)
click.calm         0.9969   0.9952  ok (97 frames)
search.calm        0.9965   0.9933  ok (133 frames)
scrub.calm         0.9969   0.9952  ok (168 frames)
panels.calm        0.9972   0.9901  ok (127 frames)
boot.off           0.9989   0.9988  ok (48 frames)
morph.off          0.9990   0.9969  ok (99 frames)
click.off          0.9983   0.9556  ok (75 frames)
search.off         0.9989   0.9983  ok (111 frames)
```

Against "after all five packages" no clip loses more than 0.0010 of its mean (click.off 0.9991 → 0.9983,
its lowest frame is the known inspector frame). A point and a triangle give the same pixels: rendered
side by side into RGBA32F, sprites at the edges, streaked up to 3× and turned, have the same light to
1e-4; 3,000 random sprites of 0.6–6 px differ only in single edge pixels, the sum of light by −0.06 % to
+0.10 %. Points are not clipped by their centre on this path (a sprite half outside the picture keeps
its inner half).

**Frame time** (`demo.mjs morph --json`, headless Chrome, dev record, Q4, three pairs in turn): p50 16.7 /
16.7 ms, p95 17.3–17.5 / 16.8–17.6 ms, no missed frames either way. On the 100,000-entry record the old
renderer's governor stepped down to Q1 in both runs, the new one stayed at Q4 (one vertex per sprite
instead of three).

**What was decided, with the evidence:**
- Sprites are points (one vertex, `gl_PointCoord` + streak axis in the fragment shader), drawn in four
  passes with a `flush` between batches. Above the GPU's point size (511 px here) a sprite would lose its
  shape, so a frame whose largest possible sprite exceeds it draws triangles as before (`spriteBound`: all
  size factors at their maximum; at the default point size the bound is 430 px, so the triangle path
  only comes back with the point size setting above ≈ 1.2). Picking stays on triangles.
- Bloom chain R11G11B10F (11.5 → 5.8 MB counted at 2480 × 1744; within the noise of the process
  measurement). Its alpha carried a diagnostic only (lit luminance); that now counts lit texels.
- HDR target stays RGBA16F. Measured: R11G11B10F under additive blending loses 1.8 % of the light at
  α 0.18–0.38 and 12 % in a dense core at α 0.85, with up to 17 steps of 255 after the tone curve — and
  its alpha is the DOF weight.
- DOF target stays RGBA16F (its alpha is the blend amount). No pool between bloom and DOF: bloom mip 0,
  the DOF target and the HDR target are all read by the composite, so their lives overlap; the other
  mips are a quarter of the DOF target's size or less.
- Particle state unchanged: all seven textures are read every frame; positions and velocities need the
  ping-pong; targets in half floats would move points by up to 0.004 units (≈ 0.35 CSS px at the home
  view, visible in Grid); freeing target A at rest would save 2.6 MB and change the anchor curve's last
  bits. Not worth its risk at this size.

## ram-content: before (main 70541a9), minimised only — the window could not be seen this evening · 2026-12-03 20:10 UTC · release build · 99,999 entries · Apple M2 Pro, 16 GB · window 1440 × 900 pt at the display's scale

| Scenario | Budget | Measured | | Mean | Peak | Service | App | WebContent | WebKit GPU | WebKit Network |
|---|---|---|---|---|---|---|---|---|---|---|
| Window minimised (after 5 s) | ≤ 130 MB | **278 MB** | **over** | 278 | 283 | 9 | 22 | 207 | 34 | 7 |

Not measured in this run:
- Each `cortex mcp` bridge ≤ 4 MB — `cortex mcp` is built in phase 4.
- Record with 1,000,000 entries, brain at rest ≤ 320 MB — needs a generated record of that size (a long run, to be announced).
- Import of a 1 GB ChatGPT export: service + ≤ 200 MB — needs an empty record of its own: run it alone with `--scenarios import` (about 12 minutes).
- Embedding job + ≤ 70 MB, back to rest after 60 s — no embedding model is bundled yet.
- Transcription only loaded during the job — transcription is built in phase 6.
- 8 hours open: end ≤ start + 25 MB — an 8-hour run, to be announced.

## ram-content: after (4302314), minimised only · 2026-12-03 20:10 UTC · release build · 99,999 entries · Apple M2 Pro, 16 GB · window 1440 × 900 pt at the display's scale

| Scenario | Budget | Measured | | Mean | Peak | Service | App | WebContent | WebKit GPU | WebKit Network |
|---|---|---|---|---|---|---|---|---|---|---|
| Window minimised (after 5 s) | ≤ 130 MB | **186 MB** | **over** | 186 | 186 | 8 | 22 | 126 | 24 | 7 |

Not measured in this run:
- Each `cortex mcp` bridge ≤ 4 MB — `cortex mcp` is built in phase 4.
- Record with 1,000,000 entries, brain at rest ≤ 320 MB — needs a generated record of that size (a long run, to be announced).
- Import of a 1 GB ChatGPT export: service + ≤ 200 MB — needs an empty record of its own: run it alone with `--scenarios import` (about 12 minutes).
- Embedding job + ≤ 70 MB, back to rest after 60 s — no embedding model is bundled yet.
- Transcription only loaded during the job — transcription is built in phase 6.
- 8 hours open: end ≤ start + 25 MB — an 8-hour run, to be announced.

## ram-content: before (main 70541a9), minimised only, second run · 2026-12-03 20:13 UTC · release build · 99,999 entries · Apple M2 Pro, 16 GB · window 1440 × 900 pt at the display's scale

| Scenario | Budget | Measured | | Mean | Peak | Service | App | WebContent | WebKit GPU | WebKit Network |
|---|---|---|---|---|---|---|---|---|---|---|
| Window minimised (after 5 s) | ≤ 130 MB | **267 MB** | **over** | 267 | 284 | 12 | 22 | 198 | 30 | 7 |

Not measured in this run:
- Each `cortex mcp` bridge ≤ 4 MB — `cortex mcp` is built in phase 4.
- Record with 1,000,000 entries, brain at rest ≤ 320 MB — needs a generated record of that size (a long run, to be announced).
- Import of a 1 GB ChatGPT export: service + ≤ 200 MB — needs an empty record of its own: run it alone with `--scenarios import` (about 12 minutes).
- Embedding job + ≤ 70 MB, back to rest after 60 s — no embedding model is bundled yet.
- Transcription only loaded during the job — transcription is built in phase 6.
- 8 hours open: end ≤ start + 25 MB — an 8-hour run, to be announced.

## ram-content: after (4302314), minimised only, second run · 2026-12-03 20:14 UTC · release build · 99,999 entries · Apple M2 Pro, 16 GB · window 1440 × 900 pt at the display's scale

| Scenario | Budget | Measured | | Mean | Peak | Service | App | WebContent | WebKit GPU | WebKit Network |
|---|---|---|---|---|---|---|---|---|---|---|
| Window minimised (after 5 s) | ≤ 130 MB | **217 MB** | **over** | 217 | 231 | 11 | 22 | 151 | 27 | 7 |

Not measured in this run:
- Each `cortex mcp` bridge ≤ 4 MB — `cortex mcp` is built in phase 4.
- Record with 1,000,000 entries, brain at rest ≤ 320 MB — needs a generated record of that size (a long run, to be announced).
- Import of a 1 GB ChatGPT export: service + ≤ 200 MB — needs an empty record of its own: run it alone with `--scenarios import` (about 12 minutes).
- Embedding job + ≤ 70 MB, back to rest after 60 s — no embedding model is bundled yet.
- Transcription only loaded during the job — transcription is built in phase 6.
- 8 hours open: end ≤ start + 25 MB — an 8-hour run, to be announced.

## The WebContent process, second round (ram-content, 2026-12-03)

**The window could not be seen this evening.** Every `ramcheck` run with the window open (idle, load,
round) reported "not on screen (another desktop): hidden for the page" — the owner was working on
another desktop — so none of them is a valid "window open" value and none is written here as one. The
minimised scenario does not depend on it and was measured with `ramcheck` (runs above, two pairs:
**before 267–278 MB, after 186–217 MB**; WebContent 198–207 → 126–151, WebKit GPU 30–34 → 24–27).

For the open window the page was measured with a probe instead (`scripts/webkit_probe.swift`): a `WKWebView` (the engine of the Tauri
window) in a borderless window far off screen with WebKit's occlusion detection switched off
(`_setWindowOcclusionDetectionEnabled:`), so the page counts as visible and draws at 60 fps without
appearing anywhere or taking the focus. It loaded the **release build** of the page (`vite build`,
served by `vite preview` with the `/api` proxy) against the 100,000-entry record of `ramcheck` (own
service, port 7789), 1440 × 900 pt at 2x, the quality governor held at Q4 (render scale 1: the
measured app at 2x; left to itself it stepped down in the probe). Read: `footprint -v` of the probe's
WebContent process (dirty "owned unmapped (graphics)" regions, WebKit malloc, JS VM Gigacage) and
`_caLayerTreeAsText` / the CALayer tree (which element has a backing store and of what size).
WebContent only, MB:

| Scenario (probe, release page, Q4, 2x) | before (70541a9) | after | |
|---|---|---|---|
| Open, at rest (18 s after start) | 331, 332 | 265, 267, 268, 269, 284, 302 | −63 (median) |
| Full load (`demo=ramload`), peak from the start | 555 | 430 | −125 |
| Hidden 8–18 s (window ordered out) | 181–198 | 146–185 | −15 … −35 |

The spread of the "after" values is a fourth display buffer of the canvas (17 MB) that WebKit sometimes
keeps, and the page's heap (WebKit malloc 63–83 MB between runs).

### Where the WebContent memory is (probe, at rest, after the changes)

| Item | MB | Whose |
|---|---|---|
| WebGL HDR target (RGBA16F, canvas size) | 33.5 | GPU side (counted in WebContent: WebKit charges the page for its GPU-process textures) |
| WebGL display buffers, three of the canvas's size | 3 × 16.6 | WebKit (swap chain; four for a while after the canvas changes size) |
| Bloom chain | 3 × 8.8 | GPU side |
| Particle state, seven 1024 × 160 textures | 7 × 2.5 | GPU side (sim) |
| Root layer tiles (the page itself) | ≈ 20 | WebKit |
| Lens panel, labels, view cube, histogram, find, status | ≈ 4 | page |
| WebKit malloc (JS heaps of page and worker, DOM, styles) | 63–83 | page |
| JS VM Gigacage (typed arrays) | ≈ 32, of it ≈ 21 the layout worker's | page |
| JIT, stacks, the rest | ≈ 10 | |

The layout worker is alive in the "at rest" measurement (it ends 30 s after its last request): ending it
gives back 11 MB of malloc and 21 MB of typed arrays (measured by terminating it in the probe).

### What was changed, each measured

| Change | Worth |
|---|---|
| Engine textures as immutable one-level storage (`texStorage2D`, `gl.ts`): WebKit's ANGLE gave a texture made by `texImage2D` room for more than its level | probe at rest (dev build), graphics 226 → 177 MB: HDR 46.1 → 33.5, particle state 7 × 3.8 → 7 × 2.5, bloom 3 × 11.8 → 3 × 8.8 (test page: RGBA32F 1024 × 160 is 3.8 MB by `texImage2D`, 2.5 by `texStorage2D`) |
| Click-ring SVG rendered only while a ring lives (`Fx.tsx`) | a full-canvas backing store of 16.8 MB at rest, always |
| Closed-fold chevron drawn turned instead of CSS-rotated (`icons.tsx`, `Lens.tsx`, `Inspector.tsx`): the rotation made WebKit count the lens panel's layer 527 pt wide instead of 164 | lens layer 7.0 → 2.2 MB |
| Worker module no longer loaded into the page (`NATIVE_3D` in its own module): the page fetched and kept the 4 MB atlas samples and set `window.onmessage` | the 4.1 MB samples buffer and its parsed arrays are gone from the page's heap (Chrome heap snapshot) |
| Boot burst without two array literals per particle (`Engine.ts`, `burst`) | 36 MB of short-lived arrays at every boot (Chrome allocation sampling: `burst` was the largest allocator of the boot) |
| Ring overlays (cluster rims, click rings, hover line) in a box around their drawing instead of the whole canvas, in 64-px steps (`overlayBox.ts`, `Rings.tsx`, `Fx.tsx`, `Tooltip.tsx`); rim rings not rendered while faded out | rim rings in Clusters: 16.8 → 5–6 MB per backing store (one to four stores); full-load peak 468 → 452 with boxes that followed the size, 430 with steps (a box that changes size makes a new store, and WebKit keeps the old ones) |
| Search hits without a 100 k-entry `Map` (`CanvasView.tsx`): record oids sorted by ref, built at the first search | the Map stood in the heap at all times (V8: 1.75 MB table plus the numbers) |
| Layouts write four values without an array literal (`put4`) | 100 k+ short-lived arrays per layout in the worker |
| Snapshot columns copied straight into place (`columns.ts`) | 5.7 MB less garbage in the worker per load; not visible at rest in the probe |

### What could not be done from the page

- **Minimised.** A hidden page keeps what it last showed: the root layer's tiles (20 MB), one or two
  WebGL display buffers (17–33 MB) and whatever was painted at the moment of hiding (sometimes a second
  set of tiles). Changing the DOM while hidden (canvas or body `visibility: hidden`, at once or when
  parked) frees none of it (probe). Without data the page's floor is about 80 MB WebContent; with the
  record, the particle state (17.5 MB) and its heap come on top. 90 MB for WebContent + GPU while
  minimised is only reachable by destroying the web view on minimise, as on close, and opening it
  again from the saved state on restore: that is `app/src-tauri` (not changed here) and costs what a
  reopen costs, ≈ 0.4 s to the first frame (run "after all five packages": 435 ms), not one frame.
- **The canvas's surfaces.** Three display buffers of the canvas's size are WebKit's swap chain; after
  a resize (a panel opening) the old set lives on for up to ten seconds. Nothing in the page changes
  that short of a smaller canvas, which the rule forbids.
- **Sparks** (`Sparks.tsx`) are mounted only while a birth plays (`birthCounts` is set back to null
  after it): no canvas, no surface at rest; not changed.
- **Seven 1280 × 768 surfaces** of the first round were the particle state's seven textures (3.8 MB
  each by `texImage2D`), not a page layer.

### Look

All twenty clips against `docs/videos/ram-reference/`, rendered from the dev server like the references
(bars: mean ≥ 0.98, no frame below 0.95):

```
clip                 mean   lowest  verdict
boot.full          0.9968   0.9911  ok (100 frames)
birth.full         0.9979   0.9950  ok (331 frames)
morph.full         0.9963   0.9898  ok (150 frames)
dimension.full     0.9959   0.9834  ok (186 frames)
click.full         0.9966   0.9777  ok (127 frames)
magnet.full        0.9972   0.9827  ok (189 frames)
search.full        0.9966   0.9888  ok (162 frames)
scrub.full         0.9967   0.9902  ok (198 frames)
panels.full        0.9965   0.9894  ok (156 frames)
forms.full         0.9966   0.9888  ok (670 frames)
boot.calm          0.9975   0.9957  ok (70 frames)
morph.calm         0.9979   0.9907  ok (121 frames)
click.calm         0.9973   0.9956  ok (97 frames)
search.calm        0.9969   0.9942  ok (133 frames)
scrub.calm         0.9973   0.9957  ok (168 frames)
panels.calm        0.9976   0.9910  ok (127 frames)
boot.off           0.9993   0.9992  ok (48 frames)
morph.off          0.9993   0.9973  ok (99 frames)
click.off          0.9983   0.9329  DIFFERENT (75 frames)
search.off         0.9993   0.9988  ok (111 frames)
```

Nineteen pass at the levels of "after all five packages". `click.off` fails on one frame (22, the frame
in which the inspector opens and the canvas moves over): run again three times it gave 0.9991 / 0.9989
once and 0.9983 / 0.9329 twice, and the unchanged `main` (70541a9) gave 0.9983 / 0.9329 three times out
of three the same evening — the frame depends on when the inspector's data arrives, not on this package.
A second full run against the release build of the page (`vite preview`) passed every clip but
`search.off`, whose frame 16 shows the result rows one frame earlier than the reference (the release
build is faster than the dev server the references were made with; from the dev server 0.9993 /
0.9988). `click.off` passed there (0.9986 / 0.9559).

## after round 2 (page: points in four passes, texture storage, overlays) · 2026-12-03 20:37 UTC · release build · 99,999 entries · Apple M2 Pro, 16 GB · window 1440 × 900 pt at the display's scale

| Scenario | Budget | Measured | | Mean | Peak | Service | App | WebContent | WebKit GPU | WebKit Network |
|---|---|---|---|---|---|---|---|---|---|---|
| Background: window closed, service only | ≤ 45 MB | **7 MB** | ok | 7 | 7 | 7 | – | – | – | – |
| Window open, brain at rest | ≤ 220 MB | **218 MB** | ok | 218 | 219 | 8 | 22 | 151 | 30 | 7 |
| Window open, full load (morph, shockwave, search, panels) | ≤ 300 MB peak | **517 MB** | **over** | 283 | 517 | 22 | 22 | 392 | 80 | 7 |
| Window minimised (after 5 s) | ≤ 130 MB | **222 MB** | **over** | 222 | 224 | 8 | 22 | 158 | 28 | 7 |
| All forms in turn: growth from round 3 to round 5 | ≤ 10 MB | **−4.7 MB** | ok | 370 | 489 | 9 | 18 | 265 | 73 | 6 |
| Window closed for 10 s: service and menu-bar app | ≤ 45 MB | **27 MB** | ok | 27 | 27 | 7 | 20 | – | – | – |
| Window opened again: until the brain stands as it was left | ≤ 400 ms | **384 ms** | ok | 386 | 454 | 8 | 21 | 287 | 64 | 7 |

- Window closed: WebContent gone after 175 ms, WebKit GPU after 345 ms, WebKit Network after 175 ms (limit 2000 ms); the page had saved its state when its web view was destroyed 65 ms after the close.
- Window opened again: until the brain stands as it was left: 384 ms from the request to the first presented frame with the form standing (window built after 73 ms; the page itself needed 270 ms from its start); form "clusters", picture from: snapshot; load average of the machine at that time: 3.6 on 12 cores. Compared with the state the window closed with: area, form, lens settings, panels, camera and particle positions are the same. Picture before the close against the first picture after: SSIM 0.9351.

The window during the run — idle: not on screen (another desktop): hidden for the page · load: not on screen (another desktop): hidden for the page · round: seen at 2x.

Not measured in this run:
- Each `cortex mcp` bridge ≤ 4 MB — `cortex mcp` is built in phase 4.
- Record with 1,000,000 entries, brain at rest ≤ 320 MB — needs a generated record of that size (a long run, to be announced).
- Import of a 1 GB ChatGPT export: service + ≤ 200 MB — needs an empty record of its own: run it alone with `--scenarios import` (about 12 minutes).
- Embedding job + ≤ 70 MB, back to rest after 60 s — no embedding model is bundled yet.
- Transcription only loaded during the job — transcription is built in phase 6.
- 8 hours open: end ≤ start + 25 MB — an 8-hour run, to be announced.

## Round 2, valid values (2026-12-03, 20:40–20:55 UTC, merged `main` 276daab, window seen)

The run "after round 2" above took its *idle* and *load* values while the window was not on screen
(another desktop): those two values are the hidden state, not the open window. Measured again with the
window visible on the built-in display (2x), checked with `scripts/window_seen.swift` during the run:

| Scenario | Budget | Before round 1 | After round 1 | **After round 2** | Service | App | WebContent | WebKit GPU | Network |
|---|---|---|---|---|---|---|---|---|---|
| Background, service only | 45 MB | 168 | 6 | **7** ok | 7 | – | – | – | – |
| Window open, at rest | 220 MB | 541 | 469 | **330** over | 8 | 21 | 233 | 61 | 7 |
| Full load, peak | 300 MB | 782 | 756 | **568** over | 10 | 22 | 447 | 86 | 7 |
| Minimised (after 5 s) | 130 MB | 380 | 282 | **222** over | 8 | 22 | 158 | 28 | 7 |
| Forms in turn, growth round 3 → 5 | 10 MB | – | – | **−4.7** ok | | | | | |
| Window closed, service + menu-bar app | 45 MB | – | 27 | **27** ok | 7 | 20 | – | – | – |
| Window opened again | 400 ms | 3.5–3.9 s | 435 ms | **384 ms** ok | | | | | |

Round 2 took the open window from 469 to 330 MB at rest and the full-load peak from 756 to 568 MB; the
three window budgets are still missed (at rest by 50 %, full load by 89 %, minimised by 71 %).

## Look comparison after round 2 (2026-12-03, merged `main` 276daab)

```
clip                 mean   lowest  verdict
boot.full          0.9959   0.9886  ok (100 frames)
birth.full         0.9976   0.9945  ok (331 frames)
morph.full         0.9960   0.9886  ok (150 frames)
dimension.full     0.9952   0.9832  ok (186 frames)
click.full         0.9958   0.9772  ok (127 frames)
magnet.full        0.9969   0.9892  ok (189 frames)
search.full        0.9963   0.9907  ok (162 frames)
scrub.full         0.9964   0.9891  ok (198 frames)
panels.full        0.9961   0.9886  ok (156 frames)
forms.full         0.9963   0.9830  ok (670 frames)
boot.calm          0.9972   0.9954  ok (70 frames)
morph.calm         0.9976   0.9900  ok (121 frames)
click.calm         0.9969   0.9952  ok (97 frames)
search.calm        0.9965   0.9933  ok (133 frames)
scrub.calm         0.9969   0.9952  ok (168 frames)
panels.calm        0.9972   0.9899  ok (127 frames)
boot.off           0.9989   0.9988  ok (48 frames)
morph.off          0.9990   0.9969  ok (99 frames)
click.off          0.9980   0.9325  DIFFERENT (75 frames)
search.off         0.9989   0.9983  ok (111 frames)
```

All clips pass except one frame of `click.off` in the first run: frame 22, the frame in which the inspector
appears. Run three more times it gave 0.9325 / 0.9556 / 0.9556 (mean 0.998). The round-2 agent saw the same
frame fail on unchanged `main` the same evening, and the noise-floor run had 0.9568 there: whether the
inspector is in that frame or the next depends on timing in the recorder, not on the memory changes. Every
other clip lies within 0.001 of the floor.

## Start film (spec 21 §8, test 14): what it holds, and the scenario `startfilm` — not measured yet

The film adds no context and no video. What it holds while it runs, counted from size and format
(`window.__cortexMemory().film`, 1440 × 900):

| Item | Where | Size |
|---|---|---|
| Glyph atlas, JetBrains Mono SDF, 512 × 512 RGBA8 with two smaller mip levels | GPU | 1.31 MB |
| Path control points (163 paths, 3,108 points, position + normal), RGBA32F 1024 × 7 | GPU | 112 KB |
| Path plans (start, speed, advance per path), RGBA32F 512 × 1 | GPU | 8 KB |
| Instances of one act (act A: ≈ 12,000 × 48 B with fibres and impulses; act C: ≈ 3,900; act D: ≈ 4,000) | GPU | ≤ 580 KB |
| Path points in the page's frame, code lines | CPU | 100 KB + ≈ 60 KB |
| Template brain layout (every 6th of the 65,000 structure nodes + 1,400 stem nodes; the engine's particle state is the existing one) | CPU | 0.3 MB |

After act E all of it is released: the layer deletes its program, textures and buffer, the plans, paths
and lines are dropped, and the template layout is no longer referenced (`__cortexMemory().film` is
`{gpu: {}, cpu: {}}` from the frame act E starts; checked in the recordings of `demo.mjs startfilm`).

`scripts/ramcheck.mjs --scenarios startfilm` starts the release app with `#demo=startfilm` (the page signs
in through the flow store; a lock in the measured service is opened by the script through its API with an
invented password of that record folder), samples from the first frame until the page reports the brain
standing after act E (peak, budget 300 MB) and then 10 s of rest (row `startfilmrest`, budget 220 MB). It
has not been run: the release app was not built and its window could not be seen in this round. Until it
runs, the film's share is the table above; the rest values of the open window are those of round 2 (330 MB,
already over the 220 MB budget without the film).

Frame times of the film (`node scripts/demo.mjs startfilm --json`, headless Chrome on the real GPU, 1440 ×
900 at 2x, the dev build, 2026-12-03): 594 frames, p50 16.7 ms, p95 17.5 ms, max 45 ms, 0.5 % of frames
missed, governor at Q4 — on a busy machine (load average 8.8 while the owner worked), so the one 45-ms
frame says little; a quiet run on the M1 8 GB (21 §8) is still to be made. A click at 1.0 s (`--skip 1.0`)
brought the film to the sign-in state in 6 ms; the window then fades in over 150 ms. The first act-A
mark came 1.14 s after navigation in the dev build (unbundled modules, `GET /api/lock`, the atlas
samples and the template in the worker before the first line): the 400 ms of 21 §8 are for the release
build and not measured here.

## builtin_job (spec 22) · 2026-12-04 18:23 UTC · debug build · 2,000 entries · Apple M2 Pro, 16 GB · window 1440 × 900 pt at the display's scale

| Scenario | Budget | Measured | | Mean | Peak | Service | App | WebContent | WebKit GPU | WebKit Network |
|---|---|---|---|---|---|---|---|---|---|---|
| Background: window closed, service only | ≤ 45 MB | **9 MB** | ok | 9 | 9 | 9 | – | – | – | – |
| Built-in AI working: peak over rest beyond the model file | ≤ model + 350 MB | **+330 MB** | pass | 331 | 339 | 9 | – | – | – | – |

- Built-in AI (qwen3.5-4b, model file 2614 MB): rest 9 MB · peak 339 MB · peak − rest 330 MB beyond the model file, whose pages are mapped from the disk and not counted (limit 350 MB; cortex-llm alone 330 MB) · job 14 s · 70 s after it: 11 MB, cortex-llm gone · benchmark 34.8 words/s.

Not measured in this run:
- Each `cortex mcp` bridge ≤ 4 MB — `cortex mcp` is built in phase 4.
- Record with 1,000,000 entries, brain at rest ≤ 320 MB — needs a generated record of that size (a long run, to be announced).
- Import of a 1 GB ChatGPT export: service + ≤ 200 MB — needs an empty record of its own: run it alone with `--scenarios import` (about 12 minutes).
- Embedding job + ≤ 70 MB, back to rest after 60 s — no embedding model is bundled yet.
- Transcription only loaded during the job — transcription is built in phase 6.
- 8 hours open: end ≤ start + 25 MB — an 8-hour run, to be announced.
