SCORE: 7/10

Verdict on spec 23 round 3 (branch sec/cli-gap, 70c3682, D-071). Read only: nothing built or run, so every statement about behaviour is from reading the code. The two earlier verdict files (critic1.md, r2_criticA.md) did not exist at the given path; I judged against the round-2 list as quoted in the task.

Short version: the guard blocker (1), backups (5), terminal codes (7) and request-bound proofs (8) are properly fixed, and I found no way around them. Unseal/delete/move (4) is fixed on the spaces routes but two other routes still move content out of a protected space without Touch ID. Agent and script identity (2) is only partly fixed: two one-line attacks still borrow an existing approval, and SECURITY.md does not say so. That is why this is a 7, not an 8.

## Findings, by severity

### M1. A script approval can be borrowed with one line (claimed fixed, test r25)
- Where: `crates/cortex/src/caller.rs:456-480` (`script_of`, line 462 takes "the first argument that does not start with `-`" as the script).
- Attack: the person approved "Script backup.sh". A refused agent runs `sh -s /path/backup.sh <<< 'cortex recall …; true'` (or `python3 - /path/backup.py < evil.py`, `node - /path/x.js < evil.js`, `bash --rcfile /path/backup.sh -c '…; true'`). The interpreter runs the attacker's code, but the label is `#<hash of backup.sh> <interpreter> /path/backup.sh`, identical to the approved one. No taint, no new approval.
- Gain: everything that script's approval reads (locality `unknown`, so not `local_only`).
- Also: the taint list (`caller.rs:441-452`) knows only `BASH_ENV`, `ENV`, `DYLD_*`. `PYTHONPATH`/`PYTHONSTARTUP`, `NODE_OPTIONS`, `PERL5OPT`, `RUBYOPT`, `ZDOTDIR` (zsh always reads `.zshenv` from it) slip code in the same way.
- Fix: accept a script only when the argument list is exactly `interpreter [known harmless flags] script …`; any `-s`, `-`, `-c`, `-e`, `-m`, `--rcfile`, `-r` and the like makes the caller "unverified" (label includes a hash of the whole argument list). Extend the taint list per interpreter. Add red tests for `sh -s` and `python3 -`.

### M2. For node-based agents the identity is the interpreter, so the approval is bound to a folder name
- Where: `caller.rs:320-336` (`agent_of` matches `paths` markers in the first three arguments), `caller.rs:528-534` (`program.path` = the process's executable, i.e. `node`), `mcp_host.rs:198-212` (`program_identity` of that path).
- Attack: Gemini CLI (always node) or an npm-installed Claude Code is allowed; the recorded identity is `team:…/node` or the hash of `node`. A refused agent runs `mkdir -p /tmp/@google/gemini-cli && node /tmp/@google/gemini-cli/x.js` (x.js spawns `cortex recall`). It is classified `gemini-cli`, the identity matches, `unverified()` returns `None`, and it reads with Gemini CLI's approval. This is the round-2 finding 2 again for JS agents.
- SECURITY.md item 8 says only "a copy of the real agent program run with other arguments is that agent", which does not tell the owner this.
- Fix: when the match came from an argument, the identity must include the hash of that script file (and its real path), as for scripts. At minimum state it plainly in the open list.

### M3. Entries still leave a protected space without Touch ID through the Inbox and lessons
- Where: `crates/cortex/src/memory_api.rs:203` (`POST /api/inbox/{id}/{resolve|undo}`), `crates/cortex-core/src/memory_view.rs:1232` (`place`), `:1334` (`unplace`), `:1566` (`undo`); `memory_api.rs:125` (`PATCH /api/lessons/{id}`) with `memory_view.rs:768` (scope/space change). None is in `confirm::GUARDED` (`confirm.rs:39-59`).
- Attack (window token or any program in an allowed tab): for a `space_unsure` card whose records sit in Medical, `resolve` with `{"action":"other","value":"<open space>"}` moves them out; `undo` of a card the person answered "Medical" puts the records back where they were (often Unsorted), with no time limit. A lesson scoped to Medical can be patched to `global`. Approved cloud agents then read them.
- SECURITY.md claims "moving entries out of a protected space or into Unsorted" needs Touch ID. This contradicts it.
- Fix: put the rank check into the core functions (`place`, `unplace`, lesson scope edit, `move_to`) so every door inherits it, or add these routes to the guard with the same `object_rank` comparison. Add red tests.

### M4. Before the first approval, any program at a catalogued name is shown to the person as the real agent
- Where: `mcp_host.rs:223-258` (`unverified`: no recorded identity and not approved → writes the pending identity and returns `None`), panel text `crates/cortex-tools/src/approval.rs:~128` ("Claude Code wants to read from your record").
- Attack: no race is needed. On a record where Claude Code was never allowed, `/tmp/claude` (any binary) asks; the panel says "Claude Code", the person allows it with Touch ID, and `record_allowed_program` (`mcp_host.rs:274`) pins the impostor. The real Claude Code is "unverified" from then on. SECURITY.md item 8 describes this as "an impostor that asks in exactly that moment".
- Related: approvals older than D-071 are pinned to the first program seen afterwards, silently (`mcp_host.rs:241-251`). Documented, but it fails open.
- Fix: show the identity in the panel ("signed by <team>" or "unsigned program at <path>"), or pin expected team ids in the catalogue. Set pre-D-071 approvals back to "ask again" instead of trust-on-first-use.
- Test gap: r24 approves by SQL, so the pending → recorded path (`record_allowed_program`) is not covered by any test.

### L1. The identity is of the file at the path, not of the running image
- Where: `mcp_host.rs:198-212`, `ffi/caller_sys.rs` `file_meets`, `caller.rs` `file_hash`.
- A process that swaps the file at its own path for the real agent binary after starting is hashed/verified as the real one (this relies on macOS still reporting the old path; not verified here). For team-signed agents a dynamic check by pid would close it. No worse than "run the real agent with your own prompt", but it should be in the open list.

### L2. The signed app runs outbound tools without a proof
- Where: `mcp_host.rs:658` (`c.outbound = caller.is_app()`), `POST /api/tools/council|timestamp`.
- SECURITY.md lists the council under "needs Touch ID". No shell code calls this, so it only matters with open item 10 (a stolen app class), whose consequence list omits it. Fix: `outbound = false` here; outbound only through the guarded routes.

### L3. Open item 10 is deterministic, and nothing stops a signed build from shipping with it
- A same-user process can `SIGSTOP` the service, connect, fork the helper, `exec` the app, `SIGCONT`. SECURITY.md describes the attack honestly. Add a build guard: setting `CORTEX_TEAM_ID` fails to compile until the per-connection app proof exists.

### L4. Touch-ID sentences can be steered by the page
- `confirm.rs:225-236`: the space name is shown, and renaming needs no proof (rename "Medical" to "Recipes", then ask to open "Recipes").
- `confirm.rs:314-322`: adding a proxy app shows the name, not `upstream_base`.
- `confirm.rs:263-269`: a move shows the target only, not what or how much moves.

### L5. Smaller points
- `mcp_host.rs:152`: `if let Ok(Some(id)) = unverified(..)` treats a database error as "verified" (fail open); `http_client_ok` does it right.
- The terminal code can be forged in the person's own tab: any process of the user can write to `/dev/ttysNNN`. Belongs in open item 1.
- `unverified()` runs `codesign` and a full static validation of the agent binary on every call while holding the database writer lock (`profile_for`, `detected_client`). Likely to break the 300 ms p95 for a large signed agent; the test only covers a small unsigned binary.
- An unsigned agent gets a new "unverified" client after every update and the catalogue slug stays pinned to the old file with no way to re-pin (documented, usability).

## What I checked and found sound
- **Guard (blocker 1)**: `confirm::guard` is a `Router::layer` over every merged API router, keyed on `MatchedPath`, with parameters and query decoded by axum's own extractors; `HEAD` maps to `GET`; an unknown settings key is refused. Encoded literals, trailing or double slashes simply do not route (axum 0.8.9). No method override exists. `/mcp` is merged outside the guard but exposes no guarded action. Duplicate JSON keys cannot split guard and handler (typed bodies reject them; `Value` bodies agree on last-wins). The other listeners (Memory Proxy port, AnkiConnect port) only exist after a proof-gated switch.
- **Raw-path checks that remain** (`uds_guard` `open_to_agents`/`harmless`, `sealed_confirm`, `lock::open_while_locked`) are allow-lists or literal routes; I found no bypass.
- **Self-approval, tokens, human writes**: `allow` needs app + proof for `approval:<id>` / `terminal:<id>`; only the exact string `allow` approves; no route sets space rights or flags; token minting on all three routes is guarded; `x-cortex-tty` is stripped; the window cannot get challenges or register a key; the key is pinned.
- **Blockers 5, 7, 8**: backup and exports guarded; terminal requests carry a code in CLI and native panel and are never evicted; purposes carry a request hash and the shell sends only what the service names as a guarded route (`la_key.rs:101-136`). The owner check uses the shell's own sentence.
- **Red tests**: 126e432 reads as failing on 163a823 for the stated reasons (raw-path guard, no space/backup arms, no code, `pop_front`, env `break`, label without hash, `outbound = app`). They run real process trees and real socket/TCP doors. The fix commit changed two expectations (r11 to `SIGN_REQUEST`, r22/r23 to `terminal_code`) and replaced r24's `/bin/sh` copy by a modified test binary; none of that weakens them. Not run by me.
- **SECURITY.md**: items 1-7 and 9-14 are honest, including the big ones (item 10 app class, item 11 master key reachable through `DYLD_INSERT_LIBRARIES` today, item 14 nothing can be allowed in a release build). With everything failing closed until a Developer-ID build, those are acceptable for this stage.

## What blocks an 8
1. M1: script identity must not be satisfiable by `sh -s <approved script>` and friends (code fix + red test).
2. M3: Inbox resolve/undo and lesson scope must obey the same Touch-ID rule as `/api/spaces/move` (code fix + red test).
3. M2 and M4: either fix (script hash for interpreter-hosted agents; identity shown in the panel) or state both plainly in SECURITY.md item 8 — today the list understates them.
4. SECURITY.md open list: add L1, L2 and the tty-forged code; correct the "moving entries" claim until M3 is fixed.

With 1 and 2 fixed in code and 3 and 4 at least written down honestly, this is an 8.
