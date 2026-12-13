# Phase 7 security — agent K (`p7/sec`, D-113, D-114)

Answers to critic A round 2 (`docs/reviews/phase7_round2_criticA.md`), finding 1 (the release
blocker on D-111's polish list) and the release-path items 5 and 6. Everything runs on invented
records in a neutral folder; the real login keychain and real launchd labels were not touched.

| Critic item | What changed | Proof |
|---|---|---|
| 1 The app signs a proof for whoever answers on its socket path | **The app checks its peer before it sends anything** (`app/src-tauri/src/peer.rs`, `ffi/peer_mac.rs`; every call of `lock::Socket` and the approval stream): same user; team build — the team's requirement for `app.cortex.service` by audit token; unsigned build — the code hash of the `cortex` that `scripts/bundle.sh` signs first and builds into the app; both — hardened, not debuggable, the program beside the app, the image unchanged. Run folder and socket must be the user's, no links. A refusal sends not one byte. | app `peer::tests` (4), `lock::tests::a_stranger_on_the_socket_path_is_told_nothing`; bundle: step 9a of `docs/logs/phase7/d109_adhoc_bundle_trust.log` |
| 1 … and the signed message names the route | **The proof names the exact request and both ends** (`cortex_sys::app_proof`, `cortex-app-proof-v2`): nonce, the service's pid and start time as the app saw them, the app's own, method, target with query, body SHA-256. The service checks the service end against itself, the app end against the process on the request's connection, the request against the one it holds, and logs `app.proof_refused`. The app sends a proof only when the nonce came from the same service as the request's connection and names the app's own record. The bundle test found that the peer check alone can be passed by timing (the kernel names a listener's last user); those proofs were refused by the real service. | `app_trust_tests::app_trust_t05`, `app_trust::tests::a_proof_holds_only_for_its_request_and_this_service`, `cortex_sys` `the_proof_message_binds_the_request_and_the_service`, app `app_key::tests::a_proof_goes_only_to_the_service_that_gave_the_nonce_and_names_the_request`; bundle: steps 9b, 9c |
| 1 Run folder rights | The service binds only in a real folder of its user (mode 700, narrowed if wider; a link or another user's folder is refused) and checks the socket after the bind. Named as a hurdle, not the line. | `local::unix_tests`, `cortex_sys` `the_run_folder_must_be_a_private_folder_of_this_user` |
| 1 Bundle test with a fake socket | `scripts/socket_relay.py` (step 9 of `scripts/adhoc_trust_test.sh`): the real socket moved aside, a relay with a connect-then-`exec` connection that gets real "trusted" nonces; phase A a plain fake, phase B fakes whose listener the kernel names as the bundle's own `cortex`; the token is never handed out; afterwards the app opens as before | `docs/logs/phase7/d109_adhoc_bundle_trust.log` |
| 1 SECURITY item 10 calls the attack closed | Item 10 rewritten: what was open until D-113, what closes it, what stays open (TOFU of a new record; a denial by taking the path; the kernel's "last user of the socket" rule, read not tested; Windows pipe not checked, no key there). The unsigned-build list gets the service-by-code-hash point and the corrected phishing point; D-109's list carries a correction note; INSTALL (EN, DE) says the app talks only to its own service | `docs/SECURITY.md`, `docs/DECISIONS.md` D-109, D-113, `docs/INSTALL.md` |
| 5 Malformed team id; two rules for "team build" | One rule in `cortex_sys::team` for service and app: set means ten uppercase letters or digits, anything else does not compile. `release.sh` and `notarize.sh` stop on a malformed `APPLE_TEAM_ID` first. `cortex` is signed as `app.cortex.service` | `cortex_sys` `a_team_id_is_ten_uppercase_letters_or_digits`, `caller::tests::a_team_build_names_its_team`, app `peer::tests::this_build_expects_what_it_was_built_for`; `spec07_release_dry_run.log` |
| 5 The dry run is `cargo check` with 2 warnings | `release.sh --standin-build`: `cargo build --release` of service and app with `STANDIN001`, stops on any warning, shows malformed ids do not compile | `docs/logs/phase7/spec07_release_dry_run.log` |
| 6 RELEASE step 6 stale | Names the built update line and restart route | `docs/RELEASE.md` |
| 6 `dmg_contents.log` from before round 2 | Taken again from this branch's fresh aarch64 `.dmg` | `docs/logs/phase7/dmg_contents.log` |
| 6 DoD logs say "grows" where the brain is born whole | "brain shown … born whole" in `dod_window.log` step 6 and `first_run_growing_brain.log`; `scripts/dod_window.sh` and `scripts/first_run.mjs` write it so | the two logs |

## Numbers

- Real ad-hoc bundle (`scripts/adhoc_trust_test.sh`, commit d4bb4db, the `.dmg` built by `scripts/bundle.sh aarch64`):
  **14 passed, 0 failed** (the 10 of D-109 plus 9a–9d). Phase A: 123 connections from the app to a plain
  fake, 0 bytes. Phase B: the app took three fakes for its service (listener timing), relayed 3 real
  nonces, signed 3 proofs; the real service refused all 3 (403, `app.proof_refused`); token never handed out.
- Unit tests of the touched crates: 300 passed, 0 failed, 5 ignored (`docs/logs/phase7/d113_socket_peer_tests.log`;
  11 builtin tests first failed only because the debug helper `cortex-llm` was not built, then 17/17).
- clippy `-D warnings --all-features --all-targets` on cortex-sys, cortex, cortex-app: clean. `cargo fmt --check`: clean.
- App: tsc, eslint, prettier clean; vitest 796 passed. `forbidden.sh` ok; `check_no_test_unlock.sh` ok on the bundle's and
  the stand-in `cortex`.
- `release.sh --standin-build`: release build of service and app with STANDIN001, 0 warnings; malformed ids do not compile.

## Not closed

- **The password of the trust step.** The bundle test showed the kernel names the last user of a listening socket as the
  server of a new connection, so a program of the same user can pass the app's peer check by timing. Proofs are safe
  (they name both ends; all refused), but what the app sends without a proof — the record's password when it trusts a
  new copy — can reach such a program, and the program can make the app ask for it. Fix for a next round: a service
  key only the genuine service can read (keychain item trusted only for the service's code), pinned by the app at the
  first trust, the password sealed to it. Named in SECURITY item 10 (b) and D-113.
- To take the token a program would have to restart the real service itself in that timed way **and** start the
  person's app on a connection it holds; both are possible for a same-user program — hurdles, not proofs (SECURITY item 10).
- Windows: the pipe's server is not checked (the app has no key there, so no proof is signed); not built.
