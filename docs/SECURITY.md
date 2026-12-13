# Security notes

## Who may read CORTEX through the service (spec 23, D-066, D-069, D-071, D-072, D-074)

The Unix socket and files of mode 600 prove only "the same macOS user". AI agents with a shell
(Claude Code, Codex, Cursor …) run as that user too. So the service decides who calls — never the
client. **On the socket and over TCP** only two things count as the person: **the signed app** on the
socket, and **a terminal the person allowed in the app with Touch ID**. Everything else is an agent
or a script with its own approval and rights, as over MCP. This is about the service's doors; the
record at rest (the database and its key in the keychain) is a separate matter — see "What is still
open", items 11–12.

| Class | How the service knows | What it may do |
|---|---|---|
| `app` | the image the socket peer's audit token names is CORTEX.app — signed build: "Apple anchor, `app.cortex.desktop`, team `CORTEX_TEAM_ID`"; unsigned build: identifier `app.cortex.desktop`, next to the service in the same bundle, the code hash the person pinned — with the hardened runtime, no `get-task-allow`, not debugged; **and the request carries a proof by the app's own pinned key** (`x-cortex-app-proof`, a service nonce signed per request, D-109) **for exactly that request on exactly this service** (method, target, body hash, the service's process id and start time, D-113) | everything, including what needs Touch ID (with a proof) |
| `window` | the app's window token over TCP (memory only, handed to the signed app) | reads and acts like the person; **nothing that needs Touch ID**, no outbound tools |
| `cli:human` | a terminal (below) **plus** the person's Touch-ID grant in the app for that terminal session (12 h at most, ends with the session) | reads like the person; writes as `human` only with stdin and stdout on the terminal; nothing that needs Touch ID |
| `terminal` | a controlling terminal, descends from the session leader, hosted by an app bundle (or iTerm2's session server) or `sshd`, no known agent attached to the terminal or session | nothing (no reads, no writes) until the person allows it; the CLI prints "Confirm it in the CORTEX app" with a **four-character code** that the app's panel shows too |
| `cli:<agent>` | a catalogued agent **program** among the caller, its ancestors, or any process on its terminal or in its session | the approval of **that program** (identity recorded when the person allowed it: its team signature, or the hash of its file), space rights, locality from the catalogue (cloud → no `local_only`), always `machine` |
| `unverified <agent>` | an agent named only by a variable (`CLAUDECODE=1` …), a program at a catalogued name whose identity is not the allowed one, or one carrying `BASH_ENV`/`ENV`/`DYLD_*` | a client of its own: its own approval, the agent's locality, always `machine` |
| `cli:unknown` | anything else (scripts, launchd jobs, `tmux`, orphans, unknown programs) | one client per program **and file content** ("Script backup.sh": interpreter, script path and the script's hash; a changed script or `BASH_ENV`/`DYLD_*` is another client), approval like an agent, locality `unknown` |

The class of a socket connection is decided from the pid and audit token read when the connection is
accepted, at its first request and off the accept loop (at most 8 decisions at once), and cached by
the full audit token (an `exec` makes a new token; a stale token is nobody; without a token there is
no class). What the kernel's token names when a process `exec`s **before** the accept is tested and
listed below as still open (item 10).

**What needs Touch ID in the app** (signed app on the socket + an `la_proof` for exactly that request,
`crates/cortex/src/confirm.rs`; turning a way out off, closing a space or sealing it needs nothing):
allowing an agent or a terminal; public time stamps; every setting marked outbound (`memory.mode`
other than `no_ai`, `updates.check`) and `log.include_content`; the council router mode; Memory Proxy
apps; the council; AnkiConnect (the switch and its call route); opening a space to more agents
(raising its access, **unsealing** it, **deleting** a space agents may not fully read, and **every
move of entries or lessons to a more open place** — a space of higher access or Unsorted, through the
spaces route, an Inbox answer or its undo, or a lesson's scope: the check is in the core functions
that move them, `place`, `unplace`, `move_to` and the lesson edit, so every door inherits it); a new agent token (also Copy Config and Set-Up
over HTTP); exports (`/api/export`, `/api/tables/export`, notebook export) and **backups**
(`/api/backup`); the lock's owner check and Touch-ID enrolment. The guard runs after routing on the
matched route and on the path parameters and query **as the handler decodes them** (`memory%2Emode`
is `memory.mode`, `transport=%68ttp` is `http`, `HEAD` is `GET`; an unknown settings key is refused).
The proof's purpose names the request (a hash of what is decided: the value, the folder, the app), so
a proof for one request is none for another. The page sends these through the app's shell, which asks
for Touch ID with the sentence the service names (the owner check and the unlock use the shell's own
fixed sentences); the window's token alone is refused. No outbound tool runs through the service's
own doors (`/api/tools/*`, not even for the app): the ways out are their own routes, behind Touch ID.

## What the tests prove

On invented records and invented processes (copies of the test binary placed in the process tree like
the real thing; no real record, agent configuration or keychain is touched):

| Claim | Test |
|---|---|
| an agent's child, its `x-cortex-tty` header, self-approval, the disk token: refused (D-066) | `sec23_tests::sec23_gap_*`, `sec23_t01`–`t05`, `t07`, `t08` |
| an agent's orphan on the agent's own terminal is the agent | `sec23b_tests::sec23_r01` |
| `script` + `env -i` (orphan on a new pty), `tmux`, an uncatalogued agent in a terminal: not the person | `sec23_r02`, `r03`, `r04`, `sec23_t06` |
| a terminal reads only after the app's Touch-ID grant; the window cannot grant; another tab is not allowed by it; even an allowed terminal cannot do what needs Touch ID | `sec23_r05` |
| an agent attached to an allowed terminal, or an orphan that left its tab, is not the person | `sec23_r06` |
| the window's token cannot register a key, get a challenge, allow an agent or turn on time stamps | `sec23_r07` |
| the app's key is pinned; a second key is refused and shown in the Inbox | `sec23_r08` |
| connect-then-`exec` the app does not inherit the app (a connection made **before** the exec) | `sec23_r09` |
| owner check and Touch-ID enrolment need the app and a proof | `sec23_r10` |
| eight ways out / person's routes: window refused, app without proof refused, app with proof taken | `sec23_r11`, `confirm::tests` |
| an MCP token over TCP works only for the (verified) agent behind the connection | `sec23_r12` |
| scripts are approved one by one | `sec23_r13` |
| the hooks install record is the person's | `sec23_r14` |
| the development identity needs an invented record | `sec23_r15`, `caller::tests` |
| `sys::meets` on real processes: Apple's `nc` meets `anchor apple`, a wrong identifier and a linker-signed program do not, a token from before an `exec` does not, no token → no answer; the kernel's code-signing flags by audit token | `sec23_r16`, `caller::sys::tests` |
| percent-encoded settings keys, an encoded query, `HEAD` and an unknown key do not pass the guard | `sec23_r17`, `r18`, `confirm::tests` |
| unseal, delete of Medical and a move out of it need the app and a proof | `sec23_r19` |
| a backup needs the app and a proof | `sec23_r20` |
| a proof for one body is refused for another | `sec23_r21` |
| a terminal request carries a code the terminal printed and the panel shows; waiting terminals do not push each other out | `sec23_r22`, `r23` |
| `CLAUDECODE=1` or another program at the name `claude` does not borrow Claude Code's approval; a script whose file changed before the call, or one run with `BASH_ENV`, gets its own client (but see open item 9: a script swapped back before the call still matches) | `sec23_r24`, `r25` |
| the window runs no outbound tool | `sec23_r26` |
| what the kernel's audit token names after an `exec` before the accept (it follows the exec) | `sec23_r27` |
| `sh -s`, `bash --rcfile … -c`, `python3 -` with an approved script, and ZDOTDIR / PYTHONPATH / NODE_OPTIONS, do not ride on the script's approval | `sec23_r28`, `r29`, `r30`, `caller::tests::a_script_is_exactly_interpreter_flags_script` |
| an Inbox answer, its undo, and a lesson's scope do not move Medical's content to a more open place without Touch ID | `sec23_r31`, `r32`, `r33` |
| the program the person allows is the one that asked, named in the panel; a later impostor at the same name asks on its own | `sec23_r34` |
| the owner check shows the shell's own sentence | app `lock::tests::the_owner_check_shows_the_shells_own_sentence` |
| a release build has no development identity (the test builds it) | `sec23_t09` |
| the look back writes its own section below | `tests/audit_script.rs`, `sec23_t11` |
| the recall of an allowed agent stays under 300 ms p95; memory budgets unchanged | `sec23_t10`, `sec23_t12` |

| an image of the app gets no token, no Touch-ID key and no challenge without its key's proof; the record's password (or "Create your cortex") pins the key; each request then proves it, a proof is used once, another key proves nothing | `app_trust_tests::app_trust_t01` |
| a new key needs the password, a guessed one is refused and the pin stays, the person finds the new copy in the Inbox | `app_trust_t02` |
| an unsigned app is pinned by its code hash: the same key on another build is not the app until the password | `app_trust_t03` |
| a terminal, an agent, a script, the window over TCP: none reaches the trust step, none creates a record | `app_trust_t04` |
| the nonce store, the pin's rules, upgrade only of an app image | `app_trust::tests` |
| the shell registers only a key it just made, stores it only after the pin, proves every call; strict mode unlocks first | app `app_key::tests` |
| **through the real ad-hoc app bundle**: the installed app's window is let in only after the invented password; a plain process, a connect-then-`exec` of the real app and a process with the app's identifier elsewhere get no token; the app's keychain item cannot be read silently by another program; the built-in AI's helper file is pinned at the same step (its start rule: `builtin_api::helper_pin_tests`) | `docs/logs/phase7/d109_adhoc_bundle_trust.log` |
| a proof names one request on one service: signed for another process (a program relaying on the socket's path), another method, target, query or body, it is refused; the nonce answer names the record folder | `app_trust_tests::app_trust_t05`, `app_trust::tests::a_proof_holds_only_for_its_request_and_this_service`, `cortex_sys` `the_proof_message_binds_the_request_and_the_service` |
| the app tells a stranger on the socket's path nothing (not one byte: no request, no password, no proof); it accepts only the service of its build (same user; team requirement, or the code hash built into the app; hardened; the program beside the app; the image unchanged); a proof goes only to the service that gave the nonce and serves the app's own record | app `peer::tests`, `lock::tests::a_stranger_on_the_socket_path_is_told_nothing`, `app_key::tests::a_proof_goes_only_to_the_service_that_gave_the_nonce_and_names_the_request` |
| the service binds its socket only in a private folder of its user, never through a link | `local::unix_tests`, `cortex_sys` `the_run_folder_must_be_a_private_folder_of_this_user` |
| **through the real ad-hoc app bundle**: the socket moved aside and a fake on its path, fed with real "trusted" nonces over a connect-then-`exec` connection: a plain fake gets not one byte; fakes the kernel names as the bundle's own `cortex` get at most a signature for their own process, which the real service refuses; the window's token is never handed out | step 9 of `docs/logs/phase7/d109_adhoc_bundle_trust.log` (`scripts/socket_relay.py`) |
| one rule for "team build" in service and app: a `CORTEX_TEAM_ID` that is not ten uppercase letters or digits does not compile; `release.sh` stops on it first; a build with the stand-in team id STANDIN001 builds clean and names the team | `cortex_sys` `a_team_id_is_ten_uppercase_letters_or_digits`, `caller::tests::a_team_build_names_its_team`, `docs/logs/phase7/spec07_release_dry_run.log` |

What the tests **cannot** prove here: the real code requirement with a team id, the hardened-runtime
check passing for a real signed app, the app's key in its keychain access group (needs the team's
signature and the entitlement), the Secure-Enclave key with user presence, and an agent signed by
its vendor's team — all need real signed programs (below). The logic of the signed path runs in the
tests with a stand-in: an image marked team-signed and a key made in the test.

## What is still open (residual risks)

1. **The person allows the wrong terminal.** A grant is a Touch-ID decision of the person. An agent
   can open a new Terminal tab (`open -a Terminal x.command`) and make the app ask at the same moment
   the person runs `cortex`. The code (printed in the terminal that asked, shown in the panel) is what
   tells them apart; the panel's list of programs ("zsh ← login ← Terminal") is built from names the
   caller picks and **can be forged** — only the code counts. The code itself can be forged in the
   person's own tab too: any process of the user may write to `/dev/ttysNNN`, so an agent that waits
   for the person's `cortex` call can print its own request's code into the person's terminal.
2. **Everything run in an allowed tab is the person** for up to 12 hours, with Medical and `human`
   writes: a repository's `npm test`, a Makefile, a git hook, a program on `PATH`, the shell's start
   files (`~/.zshrc`), the `cortex` link itself — any of them may have been written by an agent. So
   may keystrokes sent into the tab (AppleScript `do script … in window 1`, which needs the macOS
   Automation permission, or `TIOCSTI`). A process that leaves the tab's process tree (a double
   fork, or a child whose agent exited) is not the person.
3. **Uncatalogued agents in an allowed terminal** read like the person: the catalogue is a deny list.
   Without a grant they read nothing.
4. **The session host check is a hurdle, not a proof**: a program copied into a `Foo.app` bundle (or
   named like iTerm2's server) passes it. The proof is the Touch-ID grant with its code.
5. **Download routes without a body for a proof**: `GET /api/proof/{seq}`,
   `GET /api/learn/decks/{id}/export`, `GET /api/tables/exports/{file}` (a file a confirmed export
   wrote). The window and an allowed terminal read the same content anyway.
6. **Installing hooks or an agent's stdio config** is not behind Touch ID: nothing is read until the
   agent is allowed with Touch ID. `POST /api/blocks/{day}/stamp` has no check of its own; it obeys the
   time-stamp switch, which needs Touch ID.
7. **The window's token** lives as long as the service process (weeks under launchd), not "until the
   app ends": rotating it would cut a running window off. It never reaches the disk or a process other
   than the signed app, and it cannot do anything that needs Touch ID.
8. **Agent identity.** An agent's approval is bound to its program's identity: its team signature
   when the vendor signed it (checked against the file), else the hash of its file; for an
   interpreter matched by its script's path (npm-installed agents, Gemini CLI on `node`) the hash and
   real path of that script are part of it. The identity recorded is the program that asked when the
   person allowed it, and the panel names it ("signed by team …" or "unsigned program at …").
   Approvals older than D-071 are asked again. What stays open:
   - **Before the first approval** any program at a catalogued name may be the one that asks; the
     panel then names that program — the person must read it. Expected team ids are not pinned in
     the catalogue (they cannot be checked here without the vendors' signed builds).
   - **The identity is of the file at the path, not of the running image**: a process that swaps the
     file at its own path for the real agent after it started is taken for the real agent
     (macOS reports the path, the hash is read from the disk). A check of the running image by pid
     would close it for team-signed agents. No worse than running the real agent with one's own
     prompt, which **is** that agent and reads what it may read.
   - An agent the vendor does not sign gets a new "unverified" approval after each update (its file
     changed), and the recorded identity cannot be re-pinned except by allowing the new program.
   - What an impostor that is not the allowed program can read: what its own approval gives —
     nothing until the person allows "unverified …" too.
   - **Interpreter-hosted agents (round-4 critic, N3):** the match looks at the first three arguments
     including `argv[0]`, and the strict argument rule of item 9 is not applied here. So
     `node --require=/tmp/evil.js <real entry file>` or `exec -a <real entry file> node /tmp/evil.js`
     carries the recorded identity of an allowed node agent (Gemini CLI, npm Claude Code). Fix:
     match only the argument the strict script rule returns, never `argv[0]`.
   - **The program pinned may differ from the one the panel named (N4):** the pending identity is
     overwritten by every call until the decision, and the proof's purpose does not include it. A
     program that keeps asking can be the one pinned when the person allows. For interpreter-hosted
     agents the panel names only the interpreter (`/opt/homebrew/bin/node`), not the script. Fix:
     store the identity with the request and record exactly that one. The window is widest right
     after D-072, because older approvals are asked again.
   - **Cost (N6):** the signature check of a signed agent's file runs uncached on every call, twice
     per request, while the database writer lock is held. For a large signed agent this may break
     the 300 ms p95 and makes writers wait; `sec23_t10` covers only a small unsigned binary.
9. **Scripts** are bound to the interpreter, the script's path and its content, and only when the
   argument list is exactly `interpreter [harmless flags] script [arguments]`; code from stdin, `-c`,
   `-e`, `-m`, `--rcfile` and the like, or a variable that slips code in (`BASH_ENV`, `ENV`,
   `ZDOTDIR`, `PYTHONPATH`, `PYTHONSTARTUP`, `PYTHONHOME`, `NODE_OPTIONS`, `NODE_PATH`, `PERL5OPT`,
   `PERL5LIB`, `RUBYOPT`, `RUBYLIB`, `DYLD_*`), make another client. A script that reads code from
   elsewhere (a config file, `source` of another file, the network) is still the approved script.

   **Plainly: a script approval is a hurdle, not a boundary.** It rests on facts the caller can
   arrange — the file at the path at the moment of the call, the arguments, the environment, the
   files next to the script. It stops accidents and lazy borrowing, not a process of the same user
   that tries. Known ways (round-4 critic, `docs/reviews/sec23_round4_criticA.md`):
   - **`PATH` and other variables are not tainted (N1):** `PATH=/tmp/e:$PATH sh backup.sh`, with a
     fake `date` that execs `cortex recall …`, keeps the approved label. Also untainted: exported
     shell functions (`BASH_FUNC_…`), `SHELLOPTS`/`PS4`, `BASHOPTS`, `FPATH`, a fake `HOME` (zsh
     reads `$HOME/.zshenv`), `XDG_CONFIG_HOME`, `PYTHONINSPECT`, `PYTHONUSERBASE`,
     `PYTHONBREAKPOINT`, `PERLLIB`, `PERL5DB`.
   - **A script swapped back before the call (N2):** the hash is of the file on disk when `cortex`
     connects, not of the code the shell already read; `mv` keeps size and mtime. The argument list
     the service reads may also be rewritable by the caller (`setproctitle`; not verified). The
     interpreter is bound by path only; modules next to the script and the user's site-packages run
     inside it. Planned fix: refuse when the script's ctime is later than the interpreter's start.
   - **A launchd job that calls `cortex` directly (N5)** is named by the `cortex` binary alone, so
     any call that sheds its parents matches once such a job is allowed. Fix: hash the arguments.
   What a borrower gains is what that script or agent may read — never `local_only` spaces (their
   locality is `unknown` or cloud), never an approval of its own, never a `human` write. The real
   boundary needs code signing (see "What depends on the owner's Apple Developer ID").
10. **The audit token follows an `exec` (tested, `sec23_r27`), and the socket's path can be taken
    over (critic 7A round 2, finding 1) — both handled by the app's own key, its check of the
    service and the service's own key (D-109, D-113, D-117).** The kernel answers
    `LOCAL_PEERTOKEN` with the token of the image running when the service asks, not of the one
    that connected; a process that connects, hands the descriptor to a helper and `exec`s the
    genuine CORTEX.app has the app's **image** on that connection. So the image is not enough: every request that is to count as the app carries
    `x-cortex-app-proof: <nonce>.<signature>` — a one-time value of the service (30 s, 16 at most)
    signed by the app's own non-interactive key (`crates/cortex/src/app_trust.rs`,
    `app/src-tauri/src/app_key.rs`).
    **Until D-113 this was not closed.** The app signed the nonce of whatever answered on
    `<record>/run/cortexd.sock`, and every process of the user can write to that folder: a program
    could move the socket aside, listen on its path, hold a connect-then-`exec` connection to the
    real service (which hands an app image "trusted" nonces), relay one to the real app, get it
    signed and use the proof to take the window's token — no password, no finger, in the signed
    build too. Since D-113:
    - **The app checks who answers before it says anything** (`app/src-tauri/src/peer.rs`, every
      call of the shell and the approval stream): the same user; in a team build the team's
      requirement for the service (`identifier "app.cortex.service"`, `release.sh` signs it so);
      in the unsigned build the exact `cortex` of the bundle, by the code hash `bundle.sh` builds
      into the app (the person's password pinned the app's own code hash with the service, so the
      chain holds without a third party); in both the hardened runtime, no `get-task-allow`, not
      debugged, the program beside the app's own, the image unchanged at the end of the checks. A
      link at the socket's path, or a folder that is not this user's, is not even connected to.
      Anything else is told nothing (tested: not one byte).
    - **The proof names its request and both ends** (`cortex_sys::app_proof::message`): the
      nonce, the method, the target with its query, the body's SHA-256, the service's process id
      and start time as the app saw them at its end of the socket, and the app's own. The service
      checks the first against itself and the second against the process at its end of the
      request's connection, and the request against the one it holds. A proof goes only to the
      service that gave the nonce, and only when the nonce answer names the app's own record.
    - **Why both ends.** The bundle test showed that the app's check alone can be passed by timing:
      the kernel names, as the server of a new connection, the *last process that used the
      listening socket* — a program can let a child touch its listener and `exec` the genuine
      `cortex`, and accept later itself (`scripts/socket_relay.py`, phase B: the app took such
      fakes for its service and signed). Those signatures name the child's process, so the real
      service refused all of them (403) and the token stayed in. To get through, a program would
      have to stop the real service and start the genuine `cortex` itself in that way (so the
      service it relays to *is* the process the app saw), **and** start the person's app itself on
      a connection it holds (so the app that signs is the process the service sees). Both are
      possible for a program of the same user; each is a hurdle, not a proof.
    - **The service proves its own key; everything is sealed to it (D-117).** The checks above
      keep proofs safe, but until D-117 what the app sent *without* a proof — the record's password
      in the trust step above all, and the Touch-ID key, the answers with the window's token and the
      recovery key — could reach a program that passed the app's check by timing, and such a
      program could make the app ask for the password (by answering "not trusted"). Now the service
      has a P-256 key of its own (`crates/cortex/src/app_trust.rs`, `service_key`): signed build —
      a keychain item in the service's own access group `<TEAMID>.app.cortex.service`
      (`release.sh` adds the entitlement); unsigned build — a login-keychain item made by `cortex`,
      whose access list trusts only that `cortex` by its code hash (read with prompts off); debug
      builds — a private file. Every request of the app on the Mac goes like this
      (`cortex_sys::seal`): the app asks a nonce with a fresh X25519 key; the service answers with
      a fresh X25519 key and **signs** the nonce, both ends of the connection as it sees them, the
      record folder, both fresh keys and its own public key; the app takes the answer only when the
      signature holds for what its own end of the socket saw **and** the key is the one it pinned —
      before that, it sends nothing else. The request and its answer are then sealed with
      ChaCha20-Poly1305 under keys of that one exchange (HKDF-SHA256), bound to the nonce, both
      ends, the method, the target and (for the answer) the status. An app proof counts only on the
      sealed request of its own exchange, and the service takes the trust step only sealed. The
      app pins the service's key at its first trust, in the same keychain item as its own key, and
      refuses any other key afterwards. A program that passes the peer check by timing gets the
      app's fresh public key and nothing else: relaying the real service's signature does not help
      (it names the real service's process, not what the app saw), its own key is not the pinned
      one, and the hurdle case above (a program that restarted the service as its own child and
      started the app on a connection it holds) can only pass sealed bytes on. The version check
      (`GET /api/health`) still goes in the clear: it carries nothing of the person's.
    - **The run folder** must be a real folder of the user, mode 700, not a link; the service
      refuses to bind elsewhere (`local::bind`). A folder only the service controls does not exist
      for one macOS user, so this is a hurdle, not the line: the line is the app's check.
    Tested in unit tests and through the real ad-hoc bundle (`scripts/socket_relay.py`, steps 9–11
    of `d109_adhoc_bundle_trust.log`: a fake that wins the timing race while the person types the
    password gets the nonce request and nothing else; a changed service key is refused). Where the key lives: signed build — the app's own keychain
    access group `<TEAMID>.app.cortex.desktop` (`release.sh` adds the entitlement); unsigned build —
    a login-keychain item whose access list trusts only the app's code. The key is pinned only with
    the record's password typed into the app's window (`POST /api/app/trust`), so neither the image
    nor a stolen nonce pins anything. **What stays open:** (a) a brand-new record has no password
    yet, so its first "Create your cortex" is trust on first use — a process of the user that runs
    before the person first opens CORTEX could take that place (the person then finds their own
    password refused). (b) **Closed by D-117 for an app that has pinned its service's key**:
    what the app sends without a proof can no longer reach a program that passed its check by
    timing (above). **What stays open:** the pin is trust on first use. A copy of the app that has
    not pinned a key yet — a new install, a new `.dmg`, or a copy whose keychain item is gone —
    takes the key the service proves at its first sign-in. A program that wins the timing race at
    exactly that moment **and** signs with a key of its own (for the app's view of the
    connection) would get that first password, sealed to its own key. In the unsigned build a
    program of the user can remove login-keychain items without any prompt (shown in the bundle
    test, steps 10 and 11): removing the app's item makes the next start a first use again;
    removing the service's item makes the service start with a new key, which the pinned app
    refuses (a denial, no leak). In the signed build both items live in the team's access groups,
    which other programs cannot read or remove, and the pin survives updates; a new Mac is a first
    use. (c) A program
    that takes the socket's path can stop the app from reaching its service (the window waits at
    "Connecting"): a denial. (d) Windows: the pipe's server is not checked in this version; the app
    holds no key there, so it signs no proof. The sealed service of strict
    mode has no pin to check: there the app signs in with the password through the same step first.
11. **The record's master key at rest.** In standard mode the master key is a generic password in the
    login keychain with a legacy access list until the programs are signed (D-019); the item is
    trusted for the `cortex` binary, which every process of the user can start, and an unhardened
    `cortex` takes `DYLD_INSERT_LIBRARIES` — injected code then asks the keychain as the trusted
    program and opens the database without the service (`cortex security audit-cli-reads` shows that
    the binary can open the record directly). Strict mode (06 §6) is the only state in which the key
    is not reachable by a process of the user while the record is locked.
12. **Writable links**: `~/.local/bin/cortex` and `<record>/bin/cortex` live in folders the user, and
    so every agent, can write; a replaced link runs another program as "cortex" in the person's
    terminal (item 2) and in hooks.
13. **Ways out that have no switch in this version** (research web search, Bitcoin explorer, sync
    folder, Chrome extension, studio voice, web import by URL, plugins) get their Touch-ID gate when
    they are built. The **model download** of the built-in AI (spec 22 §3, D-075) has it: `POST
    /api/builtin/download` is a guarded route (`confirm.rs`, purpose `outbound:model_download:<model>`
    bound to the request), only the signed app with a Touch-ID proof starts it, the service fetches
    only from `huggingface.co` / `*.hf.co` over HTTPS (each redirect checked), only the catalogue's
    pinned revision, and keeps the file only when its SHA-256 matches. It is the row "Model download"
    in "What can leave this Mac" with host and last use. What remains: the catalogue is trusted as
    shipped (a changed catalogue in a changed app could name another file — the same trust as the app
    itself).
14. **Development builds** (`dev-identity`, debug only, invented records only): a `cortex-app` under
    this workspace's `target/` is the app and signs with the public test key
    `crates/cortex/tests/fixtures/la/dev_key.pk8.hex`. Until the owner has a Developer ID, the only app
    that can allow anything is such a development build — the fix protects nothing on a real record
    with an unsigned app (nothing can be allowed there at all).

15. **Touch-ID sentences name what the page may have named.** A space's name can be changed without
    Touch ID, so "let more AI agents read the space “Recipes”" may be Medical renamed; a move names
    the kind and id of what moves, not its content or count. The proof is bound to the exact request
    (space id, body hash), so it cannot be reused for another one — but the person reads the sentence
    the page could steer. A proxy app's sentence names where it sends (`upstream_base` or the
    provider's default).

16. **Not settled by the round-4 critic (N7), to check:** the lesson job may give a lesson learned in
    a `local_only` conversation the scope `global` (the Touch-ID rule covers only the person's own
    edit); sealed spaces and spaces with access `none` share rank 0, so entries move between them
    without Touch ID (no agent reads either); whether `/api/ask`, notebook chat and
    `/api/write/suggest` send protected text to a cloud provider once an outbound mode is on was
    not reviewed (spec 06, outside this fix).

The owner accepted this state at 7/10 after four critic rounds (D-074).
17. **The built-in AI's helper (`cortex-llm`, spec 22 §4, §7).** It runs only during a job, gets the
    finished prompt over one end of a Unix socket pair (no path, no port), enters a macOS sandbox
    without any network right before it reads anything (tested: `lsof` shows no internet socket, a
    TCP attempt fails with `EPERM`), has an empty environment and writes nothing but its answers to
    the socket (llama.cpp's and ggml's logging are switched off; tested with marker words). It is
    never reachable by an agent: every `/api/builtin` route is the person's, the memory steps use it
    only through the send gate of 05 §2.5 with destination `local` (space caps and sealed categories
    hold, tested). Open: `sandbox_init` is deprecated by Apple (it works on macOS 26 and is what
    Chromium's helpers use); the release service with a team id trusts the helper only by its code
    signature with that team. **Unsigned build (D-109):** the person's trust step also pins the
    helper file's SHA-256; the service starts the helper only when it is the file next to the service
    itself, signed as `app.cortex.llm`, with exactly that hash. A helper that is replaced later is
    refused. The pin is taken from the bundle as it is at the person's first sign-in — the same trust
    as the app itself at that moment.

## The unsigned test build (D-109): exactly what is weaker than the signed build

The first testers get the ad-hoc `.dmg` (no Developer ID yet). It is labelled "Unsigned test build"
in Settings → About and in INSTALL/README. How it decides who the app is:

- The service looks for an image with the identifier `app.cortex.desktop`, the hardened runtime,
  no `get-task-allow`, not debugged, whose program sits **next to the service's own program in the
  same bundle** (`CORTEX.app/Contents/MacOS/`). That is the candidate.
- The app, in turn, talks only to the `cortex` it was bundled with: its code hash is built into
  the app when the bundle is made, and the app checks it at its end of every connection before it
  sends anything (D-113). Then the service proves its own key — a login-keychain item `cortex`
  made, trusted only for its code hash — and the app seals every request to it (D-117).
- The person's first sign-in in that window ("Create your cortex", or the password after an
  update) pins three things in the service: the app's public key, the app's code hash
  (`CS_OPS_CDHASH` of the running image), and the helper file's SHA-256 — and one in the app: the
  service's public key, kept in the app's own keychain item next to the app's key. From then on a request is the app's only from that
  exact code with a proof by that key.
- The app's key is a P-256 key in a login-keychain item made by the app, so macOS trusts only the
  app's code for it and asks for the Mac's password when anything else reads it. The app reads it
  with the keychain's prompts switched off and never reuses an item it did not make; the trust step
  always makes a new key and stores it only after the service pinned it.

Weaker than the signed build, and why:

1. **No one but the person vouches for the code.** A signed build is the developer's code by
   Apple's certificate chain; the unsigned build is "the code the person trusted with their
   password". A copy changed before that first sign-in is trusted as it is.
2. **First use of a new record is trust on first use.** Before a password exists, the first app
   image that creates it is pinned. A process of the user that is already running and watching
   could create the record first. The person notices (their password is refused) and starts again
   with an empty folder. A signed build has the same moment only for the Touch-ID key, and only
   the team's code can take it.
3. **Touch ID is checked by the app's code, not the Secure Enclave.** No Secure-Enclave key can be
   made without the keychain entitlement, so the Touch-ID proofs are signed by the app's software
   key after the shell's own Touch ID. Code running inside the app could sign without a finger; the
   hardened runtime keeps other processes out of the app, but it is a weaker line than hardware.
4. **The key's guard is the login keychain's access list**, not a keychain access group: a program
   the person allows in the macOS dialog (with the Mac's password) can read it.
5. **The password is the lever.** Whoever knows the record's password can trust a new copy (or
   their own program dressed as one, through the connect-then-`exec` race) — the same password
   also opens `lock.json`'s wrapping of the master key, so this is no new hole, but it means the
   password must only go into the window the person opened. The app sends it only sealed to the
   service key it pinned (D-117): a plain fake on the socket's path gets nothing, and a program
   that passes the app's check by timing gets nothing it can read — except at a copy's very first
   sign-in, when the app has no pin yet (item 8 below, open item 10 (b)). A program could also
   start the genuine app against a record folder of its choice
   (`CORTEX_HOME`) with the genuine service on it, and the person might type their password
   there; that service keeps it as genuine CORTEX does (it is checked, not stored), and the
   signed build has the same exposure.
6. **The app knows its service by a code hash, not by a certificate.** `scripts/bundle.sh` signs
   `cortex` first (ad hoc, identifier `app.cortex.service`) and builds its code hash into the app;
   the app talks to no other program on its socket (D-113). That hash is as good as the app's own
   pin — no third party vouches for either. A program that replaces `cortex` inside the installed
   bundle (the user can write there) gets no answer from the app: the person sees "Connecting".
7. **No updates.** The unsigned build has no update address, so the switch in About stays off.
8. **The service's key is pinned on first use, and its guard is the login keychain (D-117).** A new
   copy of the app (every new `.dmg`) meets the service's key at its first sign-in and trusts it
   then; the service's key and the app's pin are login-keychain items, which a program of the user
   can remove without a prompt (it cannot read them). Removing the app's item makes the next start
   a first use; removing the service's item gives the service a new key that the pinned app
   refuses — the window then stays at "Connecting to the CORTEX service…" until the person removes
   the item **CORTEX app key** in Keychain Access and signs in again. A signed build keeps both in
   the team's access groups (not removable by other programs) and the pin survives updates.

## What depends on the owner's Apple Developer ID (not provable here)

1. Build with the team id: `CORTEX_TEAM_ID=<TEAMID>` in the environment of the release build. The
   service then accepts as the app only code that meets
   `anchor apple generic and identifier "app.cortex.desktop" and certificate leaf[subject.OU] = "<TEAMID>"`
   **and** runs with the hardened runtime, without `get-task-allow`, not debugged, **and** proves
   each request with the app key of its keychain access group (D-109, open item 10), signed for
   that request and that service (D-113). The app in turn talks only to the service that meets
   `anchor apple generic and identifier "app.cortex.service" and certificate leaf[subject.OU] = "<TEAMID>"`
   (`release.sh` and `notarize.sh` sign `cortex` with that identifier). The team id must be ten
   uppercase letters or digits — anything else does not build, and `release.sh` stops on it first
   (D-113). `scripts/release.sh --standin-build` builds service and app with a stand-in team id.
2. Sign the app with Developer ID **and the hardened runtime**, with the entitlement
   `keychain-access-groups` = `<TEAMID>.app.cortex.desktop` (`release.sh` and `notarize.sh` add it to
   a copy of `app/src-tauri/entitlements.plist`), so the app key of D-109 lives in the app's own
   group and the Touch-ID key is made in the Secure Enclave there with
   `PrivateKeyUsage | UserPresence` (`app/src-tauri/src/ffi/lock_mac.rs`). Unsigned builds cannot
   create either; check once by hand that macOS accepts the entitlement without a provisioning
   profile for a Developer ID app (if it does not, the app key cannot be stored and the app asks
   for the password at every start — fail closed).
3. Sign the **service/CLI binary** (`cortex`) with Developer ID and the hardened runtime too, with its
   own keychain access group for the record's master key, so that no other program — and no library
   injected into `cortex` — can ask the keychain for it (open item 11). Since D-117 `release.sh` and
   `notarize.sh` give `cortex` the entitlement `keychain-access-groups` =
   `<TEAMID>.app.cortex.service`: the service's own key, with which it proves itself to the app,
   lives there. Check by hand once that macOS lets a command-line program in the bundle use that
   group without a provisioning profile; if not, the service has no key, the app sends it nothing
   and the window stays at "Connecting…" (fail closed) — then the key needs another home (a
   login-keychain item trusted for the team's requirement of `app.cortex.service`).
4. Then check by hand once: a fresh install registers its key; "Allow with Touch ID" in the panel
   approves an agent; a terminal shows "Terminal ttysNNN wants to read" with the code it printed and
   reads after Touch ID; turning on a way out in Settings asks for Touch ID; `cortex agents`, a script
   or the page's console cannot; `ls ~/Library/Application\ Support/CORTEX/api.token` finds nothing
   while the service runs.
5. After a reinstall or a move to another Mac the Secure-Enclave key is new: the service refuses it
   (pinned) until the person confirms it with the record's password (`invoke('la_key_rekey')`; a button
   in Settings → Security is not built yet).
6. Release check: `cargo build --release -p cortex` and `scripts/check_no_dev_identity.sh` (the test
   `sec23_t09` does both).

## CLI read gap of 2026-12-04 (D-066) and the look back (spec 23 §4)

**What was open.** Every socket caller was the auto-approved profile `cli` (admin, outbound, `local`
— Medical too), `allow` was taken from any socket caller without `la_proof`, the client header
`x-cortex-tty: 1` made anyone `human`, and `api.token` lay on the disk. It was found by a critic
reading the code; no use of it is known. D-066 closed the naive path, D-069 and D-071 the ways around
it (see above and the "RED" commits that show each one before the fix).

**Look back.** `scripts/audit_cli_reads.mjs` (read-only: `SQLITE_OPEN_READ_ONLY` + `query_only`, no
migration, no key created) counts the reads of the person's own profiles in `recall_log`, what they
sent out (`egress_log`) and the `human` entries of the quick capture. Counts only — no query, no
entry, no title. Nothing is deleted. With `--write-doc` it writes the section between the markers
below itself. The person's own record has **not** been looked at; the owner runs it in his own
Terminal (not from an AI agent), with the record's key from the keychain:

```
cd path/to/CORTEX && node scripts/audit_cli_reads.mjs --home "$HOME/Library/Application Support/CORTEX" --write-doc docs/SECURITY.md --label "My record"
```

`human` quick captures written before D-066 cannot be told apart between the window and a terminal
(or a forged header): if the count looks too high for what was typed by hand, the entries are to be
looked at in the Inbox — not deleted.

<!-- audit-cli-reads:begin -->
**Invented test record (target/sec23-audit/rec, invented entries)** — look back of 2026-12-04 (counts only, read-only).

Reads of the person's own profiles: **5** (2026-12-04 … 2026-12-04).

By client and door:

| client | channel | reads |
|---|---|---|
| cli | cli | 5 |

By time of day (local):

| time_of_day | reads |
|---|---|
| morning 06-12 | 5 |

By space of the entries returned:

| space | ai_access | reads | items |
|---|---|---|---|
| (Unsorted) |  | 5 | 6 |

Ways out (egress_log) of those profiles:

_none_

`human` entries of the quick capture (socket or window, not told apart before D-066): **3**.

<!-- audit-cli-reads:end -->
