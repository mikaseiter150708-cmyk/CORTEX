# Phase 7 security — agent K2 (`p7/sec2`, D-117, D-118)

The last open part of the app-proof gap that agent K documented (`phase7_sec_k.md`, "Not closed";
D-113; SECURITY item 10 (b)): the kernel names the last process that used a listening socket as the
server of a new connection, so a program of the same user can pass the app's peer check by timing;
what the app sent without a proof — the record's password above all — could reach it. Everything ran
on invented records in a neutral folder with an invented login keychain; the real login keychain and
real launchd labels were not touched.

| Item | What changed | Proof |
|---|---|---|
| A service key only the genuine service code can use | `crates/cortex/src/app_trust.rs` `service_key`: P-256 key; signed build — keychain item in the service's own access group `<TEAMID>.app.cortex.service` (`release.sh`, `notarize.sh` add the entitlement to `cortex`); unsigned — login-keychain item made by `cortex` (access list: that `cortex` by its code hash), read with prompts off, an unreadable item replaced; debug — private file `service-dev.key`; Windows — none. A key that cannot be kept is not used. | `app_trust::tests::the_service_key_is_kept_or_not_used`, `app_trust_tests::app_trust_t06`; bundle step 4b |
| The service proves possession before anything sensitive is sent | `cortex_sys::seal` (`cortex-service-seal-v1`, only `ring`): the app's nonce request carries a fresh X25519 key; the service answers with a fresh X25519 key and an ECDSA signature over nonce, both ends (process id + start time as each end sees them), record folder, both fresh keys and its public key. The app checks it against its own end of the socket and the pinned key before it sends anything else. | `seal::tests::only_the_pinned_key_signing_this_exchange_is_taken`, `app_trust::tests::the_nonce_answer_offers_this_services_key_for_the_apps_hello`, app `app_key::tests::a_changed_service_key_is_refused_once_pinned` |
| The password sealed to the pinned key, fresh nonce bound to the connection | Every app request on the Mac (except `GET /api/health`) is sealed with ChaCha20-Poly1305 under HKDF-SHA256 keys of that one exchange, bound to nonce, both ends, method, target; answers too (status bound). The socket guard opens it (`app.seal_refused` otherwise) and seals the answer; the app takes no unsealed answer. | `seal::tests::an_exchange_seals_one_request_and_its_answer`, `app_trust_tests::app_trust_t06`, app `lock::tests::a_relay_that_passes_the_peer_check_learns_nothing` |
| Pinning at first trust, a changed key refused | The trust step stores the service key it was sealed to in the app's own keychain item next to the app key (`app_key::Item`: `1 ‖ service key ‖ PKCS#8`); afterwards any other key is refused, also after a new start. | app `app_key::tests::a_changed_service_key_is_refused_once_pinned`, `a_new_key_is_pinned_only_with_the_password_and_then_proves_each_request`, `the_item_keeps_the_key_and_the_pin`; bundle step 11 |
| The other things the app sends without a proof | All go through the same sealed call: Touch-ID key (`/api/lock/touch-id`), `la_key_rekey`'s password (`/api/la/key`), confirmed calls; all answers (window token, recovery key, a new Touch-ID key). A proof counts only on the sealed request of its own exchange; the trust step only sealed. The approval stream sends no body and acts only through sealed calls; the version check carries nothing of the person's. | `app_trust_tests::app_trust_t01`–`t06`; D-117 |
| Fail closed | No key, no offer; no offer or another key, no word; unsealed answer, no answer; a seal that does not open, refused unread. | the tests above |
| Bundle: a relay that wins the timing race | `scripts/socket_relay.py` relays the app's nonce request with its fresh key to the real service and rewrites the answer to "not trusted"; it records every byte. Steps 9c, 10 (password typed while it sits on the path), 11 (changed service key); `kc_probe` takes a service name. | `docs/logs/phase7/d109_adhoc_bundle_trust.log` |
| Docs | SECURITY item 10 and (b), the unsigned-build list (pin line, item 5, new item 8), the Developer-ID list (item 3); D-113's note; D-117, D-118; INSTALL EN and DE (the service's key, first use of a new copy, the way out after a keychain reset). | the files |

## Numbers

- Real ad-hoc bundle (`scripts/adhoc_trust_test.sh`, the `.dmg` built by `scripts/bundle.sh aarch64` from
  this branch, port 7789): **19 passed, 0 failed** (`docs/logs/phase7/d109_adhoc_bundle_trust.log`).
  - 9 (a fake that wins the timing race, while the app is pinned): the app sent the fakes 5 requests,
    766 bytes — 2 nonce requests with its fresh key, the bodyless version check and approval stream;
    the real service's offer was relayed twice and refused by the app ("does not hold for this
    connection"); 0 sealed requests, 0 proofs, the token never handed out.
  - 10 (the person types the password while such a fake sits on the path): the fake got 2 requests,
    314 bytes (the nonce request, the approval stream); the password is in none of them; nothing was
    trusted. With the real service back the same window signed the person in (app.trusted 1 → 2).
  - 11 (the service's key item removed, the service starts with a new key): the pinned app refused
    it ("the service's key is not the one this app trusted"); no window into the record, no
    password asked.
  - 4b: the service's key item is there, a silent read by another program fails (-25293).
  - Found: a program of the user removes either item with `security delete-generic-password` without
    a prompt (status 0); `SecItemDelete` is refused (-25244). Hence D-118 and the residual below.
- Unit tests of the touched crates (`cortex-sys`, `cortex`, `cortex-app`, `--all-features
  --no-fail-fast`): **309 passed, 0 failed, 5 ignored** — the first run had 11 `builtin_tests`
  failing only because the debug helper `cortex-llm` was not built in this worktree; built, they
  pass 17/17 (`docs/logs/phase7/d117_sealed_service_tests.log`). New or changed for D-117:
  `seal::tests` 3, service `app_trust::tests` 2 new + 2 changed, `app_trust_tests` t01–t05 changed
  + t06 new, app `app_key::tests` 2 new + 2 changed, `lock::tests::a_relay_that_passes_the_peer_check_learns_nothing`.
- `cargo fmt --check` and clippy `-D warnings --all-targets --all-features` on the three crates:
  clean. App: tsc, eslint, prettier clean; vitest 100 files, 814 tests passed. `forbidden.sh` ok;
  `check_no_test_unlock.sh` ok on the bundle's `cortex`. No symlink committed.
- Windows: not built here (no Windows target on this Mac); the Mac-only exchange code is behind
  `cfg(target_os = "macos")` or allowed to be unused there. The main session's Windows CI decides.

## Not closed

- **First use of a new copy.** A copy of the app without a pin (a new install, every new `.dmg`,
  or a copy whose keychain item is gone) takes the key the service proves at its first sign-in. A
  program that wins the timing race at exactly that moment and signs with a key of its own would
  get that first password (sealed to its own key). In the unsigned build a program of the user can
  remove login-keychain items without a prompt (steps 10, 11), so it can make a copy's next start a
  first use. The signed build keeps both items in the team's access groups. (SECURITY item 10 (b),
  unsigned list item 8, D-118.)
- **The signed build's service group** (`<TEAMID>.app.cortex.service` on a command-line program in
  the bundle) is not provable without the owner's signature; if macOS wants a provisioning profile
  for it, the service has no key and the app tells it nothing (fail closed). SECURITY, Developer-ID
  list item 3.
- Windows: unchanged (the pipe's server is not checked; the app holds no key there and seals
  nothing).
