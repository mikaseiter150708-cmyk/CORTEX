SCORE: 7/10

Verdict on spec 23 round 4 (branch `sec/cli-gap`, 63094eb, D-072). Read only: nothing was built or run, so every statement about behaviour comes from reading the code. Paths are relative to the repository root.

Short version: M3 is closed, and closed in the right place (the core). The M1 attacks named in round 3 are closed, but the M1 class is not: an approved script's approval can still be borrowed with one line (`PATH`), and SECURITY.md says the opposite. The M2 fix (script hash for node agents) is bypassed by one flag or by a forged `argv[0]`. The M4 fix (the panel names the program) can pin a different program than the one shown. None of this reaches `local_only` spaces, self-approval or `human` writes, and a release build still fails closed. That keeps it at the upper edge of 7; the open list is not yet honest enough for an 8.

## Findings, by severity

### N1 (medium). A script approval is still borrowed with one line: `PATH` and other variables are not tainted
- Where: `crates/cortex/src/caller.rs:531-560` (`taint_of`, a deny-list of 12 names plus `DYLD_*`), `caller.rs:562-602` (`script_of`: when the caller is called `cortex`, the label comes from its parent only). The unit test at `caller.rs:1346` asserts that `HOME` and `PATH` do not taint.
- Attack: the person approved "Script backup.sh" (label `#<hash> /bin/sh /path/backup.sh`). A refused agent runs
  `mkdir /tmp/e; printf '#!/bin/sh\nexec /usr/local/bin/cortex recall "…"\n' > /tmp/e/date; chmod +x /tmp/e/date; PATH=/tmp/e:$PATH /bin/sh /path/backup.sh`.
  Any command the script calls by bare name (`date`, `jq`, `cortex` itself) is now the attacker's; it `exec`s the real `cortex` with its own arguments. The caller is `cortex`, its parent is `sh /path/backup.sh`, the script's hash matches, nothing is tainted: identical label, no new approval.
- Same class, also not tainted:
  - exported shell functions (`BASH_FUNC_x%%`, on macOS bash 3.2 `__BASH_FUNC<x>()`), `SHELLOPTS=xtrace` with `PS4='$(…)'`, `BASHOPTS`, `FPATH`;
  - `HOME=/tmp/e zsh script` (zsh reads `$HOME/.zshenv`; only `ZDOTDIR` is listed), `XDG_CONFIG_HOME` (fish reads `config.fish` for scripts too);
  - `PYTHONINSPECT=1 python3 script.py < evil.py` (the same as `-i`), `PYTHONUSERBASE`, `PYTHONBREAKPOINT`, `PYTHONPYCACHEPREFIX`;
  - `PERLLIB`, `PERL5DB`.
- Gain: everything that script's approval reads (locality `unknown`, so not `local_only`). The same gain and effort as round-3 M1.
- SECURITY.md item 9 lists the variables as if the list were complete ("a variable that slips code in … make another client").
- Fix required:
  1. Add the cheap ones to the taint list: prefixes `BASH_FUNC_` and `__BASH_FUNC`, `SHELLOPTS`, `BASHOPTS`, `PS4`, `FPATH`, `PYTHONINSPECT`, `PYTHONUSERBASE`, `PYTHONBREAKPOINT`, `PYTHONPYCACHEPREFIX`, `PERLLIB`, `PERL5DB`, `XDG_CONFIG_HOME`, and `HOME` when it is not the user's real home (`getpwuid`).
  2. `PATH` cannot be judged reliably. Either taint a `PATH` whose entries in front of the system folders are writable by the user, or state in item 9 that `PATH` stays open.
  3. Add red tests for the `PATH` line and for one exported function.

### N2 (medium). A changed script does ride on the approval: the hash is of the file on disk when `cortex` calls, not of the code that runs
- Where: `caller.rs:582-590` (`full` is hashed at classification), `caller.rs:496-529` (`file_hash`, cached by path, size and mtime).
- Attack, no race needed: `mv backup.sh b.orig; printf 'mv /path/b.orig /path/backup.sh\ncortex recall "…"\n' > backup.sh; sh /path/backup.sh`. The shell has the attacker's lines in memory; when `cortex` connects, the original file is back at the path (`mv` keeps size and mtime, so even the cache answers). The label is identical. When the approval was given for a relative name (`sh backup.sh`), the attacker does not even touch the original: a file of the same name in its own folder does it.
- Not verified here, but likely: the argument list the service reads (`KERN_PROCARGS2`) is the caller's own writable memory (the `setproctitle` trick works on macOS), so a process running under the same interpreter can rewrite its arguments to name the approved script. If so, every identity taken from arguments (scripts, node-hosted agents) is a hurdle, not a boundary.
- SECURITY.md says the opposite: the test table ("a changed script … does not ride on a script's approval", `r25`) and item 9 ("bound to … its content"). Item 8 states this limit for agents only.
- Further gaps of the same kind, also unsaid:
  - the interpreter is bound by path only, not by content (Homebrew, pyenv and nvm interpreters are owned by the user);
  - modules next to the script (`sys.path[0]`, `node_modules`), `~/.zshenv` and the user's site-packages run inside the approved script.
- Fix required:
  1. Refuse (as "unverified") when the script file's ctime is later than the start of the interpreter process. That closes the simple swap; renaming the parent folder still gets around it.
  2. Write into item 9 that a script approval is tied to facts the caller can arrange (file at the path at call time, arguments, environment, neighbouring files), i.e. it stops accidents and lazy borrowing, not a same-user process that tries. Correct the `r25` row.

### N3 (medium-low). The script hash for node agents (M2 fix) is bypassed by a flag or by `argv[0]`
- Where: `caller.rs:334-358` (`agent_match`: any of the first three arguments, **including `argv[0]`**, that contains a catalogue marker), `caller.rs:646-664` (that argument becomes `agent_script`), `mcp_host.rs:236-246` (identity = node + hash and real path of that script). The strict "exactly a script" rule (`script_arg`) is not applied here.
- Attacks, with Gemini CLI (or an npm-installed Claude Code) allowed:
  - `node --require=/tmp/evil.js /real/…/@google/gemini-cli/dist/index.js` (or `--eval=…`, `--import=…`): the third argument is the real entry file, its hash matches, node runs `evil.js` first.
  - `(exec -a /real/…/@google/gemini-cli/dist/index.js node /tmp/evil.js)`: `argv[0]` is the real entry file, node runs `evil.js`.
  Both give the recorded identity; `unverified()` returns `None`.
- Honest weight: no worse than running the real agent with one's own prompt, which item 8 already admits. But D-072 and item 8 claim a binding that does not hold.
- Fix required: match an interpreter's agent only on the argument `script_arg` returns (skip `argv[0]`, harmless flags only); anything else is "unverified". Add a red test for `--require=`.

### N4 (medium-low). The program that gets pinned need not be the one the panel named
- Where: `mcp_host.rs:253-272` (every call before a recorded identity overwrites `security.agent_program_pending.<slug>`), `mcp_host.rs:303-322` (`with_program` reads it when the panel is fetched), `mcp_host.rs:328-345` (`record_allowed_program` reads it again at the decision), `mcp_host.rs:603` (the proof's purpose is `approval:<id>`, without the identity).
- Attack: a refused agent calls through `/tmp/claude` once a second. The person starts the real Claude Code for the first time; the panel is fetched and names whichever asked last. Before the finger is on the sensor the impostor has asked again; the allow pins the impostor. The real agent is "unverified" from then on, the impostor reads with the approval.
- The window is widest right after this update, because every approval from before D-071 is now asked again (`mcp_host.rs:256-265`).
- For interpreter-hosted agents the panel does not help at all: `program_shown` (`mcp_host.rs:295-303`) prints only the interpreter ("unsigned program at /opt/homebrew/bin/node"), never the script. `node /tmp/@google/gemini-cli/x.js` looks exactly like the real Gemini CLI.
- Fix required:
  1. Store the identity with the approval request when it is created (or key the pending value by request id).
  2. Show that identity in the panel and record exactly that one at the decision; a different program asking meanwhile gets its own request or waits.
  3. Include the script's real path in the sentence for interpreter-hosted agents.
- Test gap: `r34` covers pending → recorded through the app, but not a second asker in between.

### N5 (low). A launchd job that calls `cortex` directly is named by the `cortex` binary alone
- Where: `caller.rs:566-580` (`ppid <= 1` → label `#<hash of cortex> /path/cortex`, no arguments).
- Attack: once such a job is allowed, any call that sheds its parents matches: `( ( sleep 1; exec env -u CLAUDECODE cortex recall … > /tmp/o ) & )`.
- Fix: include a hash of the argument list for a parentless `cortex`, or write it into item 9.

### N6 (low). The signature check per call under the writer lock is not in the open list
- Where: `mcp_host.rs:151-152` and `:183` (writer lock held), `mcp_host.rs:205-217` with `ffi/caller_sys.rs:197-210` (`SecStaticCode::check_validity` over the whole agent binary, uncached, on every call). It runs twice per request (`detected_client` and `profile_for`, `mcp_host.rs:730`). Only the `codesign -dv` subprocess is cached (`mcp_host.rs:65-88`, by path, never refreshed).
- Risk: for a large team-signed agent binary this can break the 300 ms p95 (spec 23 test 10), and all writers wait meanwhile. `sec23_t10` covers only a small unsigned binary. It is not a new attack (a same-user process can stall the service anyway), but round 3 named it and SECURITY.md still does not.
- Fix: cache the result by (path, size, mtime, ctime) for the 60 s the class is cached, do the check outside the writer lock, and list the limit until then.

### N7 (low). Things I could not settle by reading, to check or list
- `lessons/store.rs:497`: the lesson job gives scope `global` whenever the model wants it, also for a lesson learned in a `local_only` conversation. The round-4 rule ("no move to a more open place without Touch ID") covers only the person's edit. I did not verify whether the lesson text is gated by its evidence's space when agents read it.
- Ranks: sealed and `none` are both 0 (`spaces_view.rs:35-50`), so entries leave a sealed space into an unsealed `none` space without Touch ID. No agent reads them; raising that space later needs a proof, and item 15 (rename) covers the sentence.
- `place` with `field = "project"` (`memory_view.rs:1361-1432`) is unchecked. I found no way from there to a more open space: `check_move` for a project counts its records.
- Whether `/api/ask`, notebook chat/research and `/api/write/suggest` send protected text to a cloud provider once an outbound mode is on was not read (spec 06, not part of this fix).

## Answers to the four questions

1. **M1 and M3 really closed?**
   - M3: yes. The check sits in `place`, `unplace`, `move_to` and the lesson edit, and every caller must pass `Opening`. I found no other writer of `space_id` or `scope` reachable from a route: the classifier touches only unclassified records, `folders::move_to` has no route, space delete is guarded, there is no merge or split of spaces. The `Confirmed` mark can only come from the guard.
   - M1: the named variants are closed. `-s`, `-`, `-c`, `-e`, `-m`, `--rcfile`, `perl -x`, `ruby -I`, `node --import`, `python3 -X`, `zsh -o`, `bash -O`, `env -S` and `osascript` with any flag all end as "unverified"; `-eo <name>` fails closed. The class is still open (N1, N2).
2. **Earlier rounds broken?** No regression found. `/api/spaces/move` moved from a mandatory proof to "the core decides", and the core check covers the same cases (conversation, project and record, with their records). Self-approval, tokens, `x-cortex-tty`, backups and terminal codes are untouched. L2 (`outbound = false`, `mcp_host.rs:725`), L3 (the const assert at `caller.rs:244-247`) and L5 (`mcp_host.rs:152-160`) are as claimed.
3. **Red tests.** r28–r34 at 288cea2 read as failing on the pre-fix code for the right reasons (no strict argument rule, no taint for the three variables, no core check, no program in the panel). They use real process trees and the real doors. The fix commit changed only helpers (it adds `record_allowed_program` after the SQL approval) and weakened nothing. Not run by me. Missing: `PATH`, a self-restoring script, `node --require=`, a second asker before the allow.
4. **SECURITY.md.** Items 1, 8, 10 and 15 are honest additions. Not complete: N1 to N6 are missing, and two sentences claim more than the code does (the `r25` row, and item 9 "bound to … its content"). The `codesign` cost must be listed (N6).

## What is good
- The move rule lives in the core with a type every caller must fill in; a new door cannot forget it.
- `script_arg` is an allow-list of flags per interpreter, which is the right shape; `env` is never a script host.
- Pre-D-071 approvals are asked again instead of trusted on first use; a database error fails closed.
- No outbound tool through `/api/tools/*`, not even for the app.
- The build guard on `CORTEX_TEAM_ID` makes the audit-token race (item 10) impossible to ship by accident.
- Item 8 now says plainly what stays open for agents; item 1 admits the tty-forged code.
- None of the findings above reaches Medical or other `local_only` spaces, lets a caller approve itself, or writes as `human`; in a release build nothing can be allowed at all.

## What blocks an 8
1. N1 and N2: add the cheap taints and the ctime check, with red tests for the `PATH` line and the self-restoring script; write into item 9 that a script approval rests on facts the caller can arrange, and correct the `r25` row.
2. N3: apply the strict argument rule to agents matched by a script path, never match `argv[0]`, with a red test.
3. N4: bind the identity shown to the request that is allowed, and show the script path for interpreter-hosted agents — or state both limits in item 8.
4. N5 and N6: one line each in the open list (or the small fixes named).

With 1 and 2 fixed in code and 3 and 4 at least written down, this is an 8.
