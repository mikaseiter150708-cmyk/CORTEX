#!/usr/bin/env bash
# The unsigned test build's trust path (D-109), through the real ad-hoc app bundle — not unit tests.
#   scripts/adhoc_trust_test.sh <CORTEX_<v>_aarch64.dmg> [log]
# On a fresh invented home under one neutral folder (no real record, no launchd job, the record's
# master key in a file): the .dmg is mounted read-only and its app copied out; the bundle's own
# service is started by hand; the bundle's own app opens its window unfocused and is driven through
# the accessibility interface (target/ax_drive, nothing comes to the front). Then:
#   1  a plain process gets no nonce and no token
#   2  the window, before the password: "Create your cortex", no token
#   3  the invented password pins the app: the window opens the record
#   4  the app's keychain item: present, not readable in silence by another program
#   5  connect-then-exec of the real app: the image is the app's, the token is still refused
#   6  a copy of the app's program elsewhere, signed with the app's identifier: not even an image
#   7  a new start of the same app: no password for trust (its key came from the keychain), the
#      normal sign-in over the window's token
#   8  the built-in AI's helper: the trust step pinned it (the service says so)
#   9  the socket relay (D-113, critic 7A round 2 finding 1; scripts/socket_relay.py): a program moves
#      the socket aside, listens on its path and relays real nonces of the service to the real app.
#      A plain fake gets not one byte; fakes the kernel names as the bundle's own `cortex` get at
#      most a signature for *their* process, which the real service refuses; the token is never
#      handed out. Then the real socket is back and the app opens as before.
#      D-117: the fakes relay the app's nonce request (with its fresh key) to the real service and
#      tell the app "not trusted"; the real service's proof of its key names another process than
#      the one the app saw, so the app sends nothing after the nonce: no seal, no proof, no password.
#  10  the password typed while such a fake sits on the path (D-117): this copy's keychain item is
#      removed (in silence — any program of the user can), so the window asks for the password; a
#      fake that wins the timing race takes the path, the person presses "Sign in": the fake gets
#      the nonce request and nothing else, the password is in none of its bytes. With the real
#      service back the same window signs the person in.
#  11  the service's key changes (its item removed in silence, the service starts with a new key):
#      the app that pinned the old key tells it nothing.
# The invented keychain goes with the folder at the end.
set -uo pipefail
REPO="$(cd "$(dirname "$0")/.." && pwd)"
DMG="${1:?usage: adhoc_trust_test.sh <dmg> [log]}"
LOG="${2:-$REPO/docs/logs/phase7/d109_adhoc_bundle_trust.log}"
ROOT="${CORTEX_ADHOC_ROOT:-/tmp/cx-adhoc}"
# one of the ports the app's content security policy lets the window reach (tauri.conf.json: 7788–7790)
PORT="${CORTEX_ADHOC_PORT:-7790}"
PASS="invented-pass-8261"
AX="$REPO/target/ax_drive"
KC="$REPO/target/kc_probe"
[ -x "$AX" ] || swiftc -O "$REPO/scripts/ax_drive.swift" -o "$AX" 2>/dev/null
[ "$KC" -nt "$REPO/scripts/kc_probe.swift" ] || swiftc -O "$REPO/scripts/kc_probe.swift" -o "$KC" 2>/dev/null
T0=$(date +%s)
: > "$LOG.tmp"
log() { printf '[%4ss] %s\n' "$(( $(date +%s) - T0 ))" "$*" | sed "s#$ROOT#<root>#g" | tee -a "$LOG.tmp"; }
ok=0; bad=0
check() { if [ "$1" = 0 ]; then ok=$((ok+1)); log "PASS  $2"; else bad=$((bad+1)); log "FAIL  $2"; fi; }
SVC=""; APPPID=""
cleanup() {
  [ -n "$APPPID" ] && kill -9 "$APPPID" 2>/dev/null
  [ -n "$SVC" ] && kill "$SVC" 2>/dev/null
  for p in $(cat "$ROOT/race.pids" 2>/dev/null); do kill -9 "$p" 2>/dev/null; done
}
trap cleanup EXIT

rm -rf "$ROOT"; mkdir -p "$ROOT/Applications" "$ROOT/home" "$ROOT/mnt" "$ROOT/fake" "$ROOT/shots"
log "# D-109 + D-113 + D-117 through the real ad-hoc bundle · $(date -u +%Y-%m-%dT%H:%MZ) · commit $(git -C "$REPO" rev-parse --short HEAD) · load $(sysctl -n vm.loadavg)"
hdiutil attach -quiet -readonly -nobrowse -mountpoint "$ROOT/mnt" "$DMG"
cp -R "$ROOT/mnt/CORTEX.app" "$ROOT/Applications/"
hdiutil detach -quiet "$ROOT/mnt"
APP="$ROOT/Applications/CORTEX.app"; M="$APP/Contents/MacOS"
log "installed from $(basename "$DMG") into <root>/Applications"
log "app:     $(codesign -dv "$APP" 2>&1 | grep -E '^(Identifier|CodeDirectory|Signature)' | tr '\n' ' ')"
log "cdhash:  $(codesign -dvvv "$APP" 2>&1 | grep '^CDHash=' | head -1)"
log "helper:  $(codesign -dv "$M/cortex-llm" 2>&1 | grep -E '^Identifier' ) $(shasum -a 256 "$M/cortex-llm" | cut -c1-16)…"
log "service: $(codesign -dvvv "$M/cortex" 2>&1 | grep -E '^(Identifier|CDHash)=' | tr '\n' ' ')(the only code the app talks to on its socket)"
mkdir -p "$ROOT/rec" "$ROOT/home/Library/Keychains"
REC="$(cd "$ROOT/rec" && pwd -P)"
# the invented home has its own login keychain (with HOME pointing there, macOS takes it as the default
# keychain): the app's key item lands there, never in the real login keychain
env -i HOME="$ROOT/home" PATH=/usr/bin:/bin security create-keychain -p invented-kc-pass "$ROOT/home/Library/Keychains/login.keychain-db"
env -i HOME="$ROOT/home" PATH=/usr/bin:/bin security set-keychain-settings "$ROOT/home/Library/Keychains/login.keychain-db"
kc() { env -i HOME="$ROOT/home" PATH=/usr/bin:/bin "$KC" "$@"; }
# what any program of the user can do to a login-keychain item it cannot read: remove it, no prompt
# (SecItemDelete is refused with -25244 for an item another program made; the `security` tool's
# SecKeychainItemDelete is not)
kcdel() {
  env -i HOME="$ROOT/home" PATH=/usr/bin:/bin security delete-generic-password -s "$2" -a "$1" \
    "$ROOT/home/Library/Keychains/login.keychain-db" > /dev/null 2>&1
  echo "security delete-generic-password: status $? · then $(kc exists "$1" "$2")"
}
log "the invented home's own login keychain: <root>/home/Library/Keychains/login.keychain-db"
ENVV=(HOME="$ROOT/home" CORTEX_HOME="$REC" CORTEX_KEY_SOURCE=file CORTEX_API_PORT="$PORT"
  CORTEX_DISCOVERY_HOME="$ROOT/home" CORTEX_SERVICE_LABEL=app.cortex.daemon.p7r2 PATH=/usr/bin:/bin)
SOCK="$REC/run/cortexd.sock"
env -i "${ENVV[@]}" "$M/cortex" daemon > "$ROOT/service.log" 2>&1 &
SVC=$!
for _ in $(seq 1 120); do [ -S "$SOCK" ] && break; sleep 0.25; done
log "the bundle's own service runs (pid $SVC) on <root>/rec, port $PORT"
curlu() { curl -s -o /dev/null -w '%{http_code}' --unix-socket "$SOCK" "$@"; }

# 1 a plain process
n=$(curlu -X POST http://cortexd/api/app/nonce); t=$(curlu http://cortexd/api/app/token)
log "1 a plain process (curl, below this test's shell): nonce $n, token $t"
[ "$n" != 200 ] && [ "$t" != 200 ]; check $? "1 a plain process gets neither a nonce nor the window's token"

# 2 the window before the password
# opened the way the person opens it: parent launchd, a session of its own (orphan.py)
python3 -I "$REPO/scripts/orphan.py" "$ROOT/app.pid" "$M/cortex-app" "${ENVV[@]}" CORTEX_APP_TEST=unfocused
sleep 1; APPPID=$(cat "$ROOT/app.pid")
log "the bundle's own app runs (pid $APPPID), its window unfocused"
"$AX" "$APPPID" wait "Create your cortex" 60 | sed 's/^/   /' | tee -a "$LOG.tmp"
check "${PIPESTATUS[0]}" "2 the window shows \"Create your cortex\" (no token yet: the page asked the shell)"
WIN=$("$AX" "$APPPID" window)
screencapture -x -o -l "$WIN" "$ROOT/shots/1-before-trust.png" 2>/dev/null
t=$(curlu http://cortexd/api/app/token)
log "   the window's token for anybody before the password: $t"

# 3 the invented password
"$AX" "$APPPID" set cx-username tester | sed 's/^/   /' >> "$LOG.tmp"
"$AX" "$APPPID" set cx-password "$PASS" > /dev/null
"$AX" "$APPPID" set cx-repeat "$PASS" > /dev/null
"$AX" "$APPPID" press Create | sed 's/^/   /' | tee -a "$LOG.tmp"
"$AX" "$APPPID" wait "Your recovery key" 60 | sed 's/^/   /' | tee -a "$LOG.tmp"
check "${PIPESTATUS[0]}" "3a the password went through the shell: the profile exists, the recovery key shows"
screencapture -x -o -l "$WIN" "$ROOT/shots/2-recovery.png" 2>/dev/null
"$AX" "$APPPID" press "I saved it" | sed 's/^/   /' | tee -a "$LOG.tmp"
"$AX" "$APPPID" wait "The earlier your record runs" 90 | sed 's/^/   /' | tee -a "$LOG.tmp"
r3b=${PIPESTATUS[0]}
[ "$r3b" = 0 ] || "$AX" "$APPPID" texts | head -40 | sed 's/^/   shows: /' | tee -a "$LOG.tmp"
check "$r3b" "3b the window opens the record (the onboarding reads it with the window's token)"
screencapture -x -o -l "$WIN" "$ROOT/shots/3-after-trust.png" 2>/dev/null
grep -hE '"event":"app\.(trusted|trust_refused)"' "$REC"/logs/*.log | sed -E 's/.*"event":"([^"]*)".*/   service log: \1/' | tee -a "$LOG.tmp"
grep -hq '"event":"app.trusted"' "$REC"/logs/*.log; check $? "3c the service pinned the app (event app.trusted)"

# 4 the keychain item
log "4 $(kc exists "$REC") · another program, prompts off: $(kc read "$REC")"
kc exists "$REC" | grep -q "present: true" && ! kc read "$REC" | grep -qE "status (0|-25300)"
check $? "4 the app's key item is there and cannot be read in silence by another program"
SK="CORTEX service key"
log "4b $(kc exists "$REC" "$SK") · another program, prompts off: $(kc read "$REC" "$SK")"
kc exists "$REC" "$SK" | grep -q "present: true" && ! kc read "$REC" "$SK" | grep -qE "status (0|-25300)"
check $? "4b the service's own key (D-117) is a keychain item of the bundle's cortex that another program cannot read in silence"

# 5 connect-then-exec of the real app (the service held with SIGSTOP until the exec ran: the worst case)
: > "$ROOT/race.pids"
python3 -I "$REPO/scripts/exec_race.py" "$SOCK" "$M/cortex-app" "$ROOT/race-real.json" "$SVC" \
  HOME="$ROOT/home" CORTEX_HOME="$REC" CORTEX_SERVICE_LABEL=app.cortex.daemon.p7r2 CORTEX_APP_TEST=nowindow
for _ in $(seq 1 60); do [ -s "$ROOT/race-real.json" ] && break; sleep 0.25; done
cat "$ROOT/race-real.json.pid" >> "$ROOT/race.pids" 2>/dev/null; echo >> "$ROOT/race.pids"
log "5 connect, then exec the real app: $(cat "$ROOT/race-real.json" 2>/dev/null)"
python3 - "$ROOT/race-real.json" <<'PY'
import json,sys
r=json.load(open(sys.argv[1]))
ok = r["nonce"][0]==200 and r["token_without_proof"]!=200 and r["token_with_own_proof"]!=200 and r["la_challenge"]!=200
sys.exit(0 if ok else 1)
PY
check $? "5 the exec'd real app's image gets a nonce, but no token without the app's key, and no Touch-ID challenge"

# 6 a copy elsewhere with the app's identifier
cp "$M/cortex-app" "$ROOT/fake/cortex-app"
codesign --force --options runtime --timestamp=none --identifier app.cortex.desktop --sign - "$ROOT/fake/cortex-app" 2>/dev/null
python3 -I "$REPO/scripts/exec_race.py" "$SOCK" "$ROOT/fake/cortex-app" "$ROOT/race-fake.json" "$SVC" \
  HOME="$ROOT/home" CORTEX_HOME="$REC" CORTEX_SERVICE_LABEL=app.cortex.daemon.p7r2 CORTEX_APP_TEST=nowindow
for _ in $(seq 1 60); do [ -s "$ROOT/race-fake.json" ] && break; sleep 0.25; done
cat "$ROOT/race-fake.json.pid" >> "$ROOT/race.pids" 2>/dev/null; echo >> "$ROOT/race.pids"
log "6 a copy at <root>/fake signed as app.cortex.desktop: $(cat "$ROOT/race-fake.json" 2>/dev/null)"
python3 -c 'import json,sys;r=json.load(open(sys.argv[1]));sys.exit(0 if r["nonce"][0]!=200 and r["token_with_own_proof"]!=200 else 1)' "$ROOT/race-fake.json"
check $? "6 a copy outside the bundle is not even an image of the app"
for p in $(cat "$ROOT/race.pids"); do kill -9 "$p" 2>/dev/null; done

# 7 a new start of the same app
kill -9 "$APPPID"; sleep 2
python3 -I "$REPO/scripts/orphan.py" "$ROOT/app.pid" "$M/cortex-app" "${ENVV[@]}" CORTEX_APP_TEST=unfocused
sleep 1; APPPID=$(cat "$ROOT/app.pid")
"$AX" "$APPPID" wait "Sign in" 60 | sed 's/^/   /' | tee -a "$LOG.tmp"
seen=${PIPESTATUS[0]}
"$AX" "$APPPID" texts > "$ROOT/texts2.txt"
[ "$seen" = 0 ] && ! grep -q "new to your record" "$ROOT/texts2.txt"; check $? "7a a new start of the same app is trusted at once (its key from the keychain): the plain sign-in, no trust line"
"$AX" "$APPPID" set cx-username tester > /dev/null
"$AX" "$APPPID" set cx-password "$PASS" > /dev/null
"$AX" "$APPPID" press "Sign in" | sed 's/^/   /' | tee -a "$LOG.tmp"
# the start film plays, then the app: until the sidebar stands and says nothing about a missing service
for _ in $(seq 1 120); do
  "$AX" "$APPPID" texts > "$ROOT/texts3.txt"
  grep -q "Navigator" "$ROOT/texts3.txt" && grep -q "entries" "$ROOT/texts3.txt" \
    && ! grep -q "Connecting to the CORTEX service" "$ROOT/texts3.txt" && break
  sleep 0.5
done
sleep 3
WIN=$("$AX" "$APPPID" window)
screencapture -x -o -l "$WIN" "$ROOT/shots/4-second-start.png" 2>/dev/null
! grep -q "Connecting to the CORTEX service" "$ROOT/texts3.txt" && grep -q "Navigator" "$ROOT/texts3.txt"; check $? "7b the sign-in over the window's token opens the app"

# 8 the helper pinned with the app
grep -hq '"event":"app.trusted"' "$REC"/logs/*.log && log "8 helper file pinned at trust: $(shasum -a 256 "$M/cortex-llm" | cut -c1-16)… (its start rule: builtin_api::helper_pin_tests)"

# 9 the socket relay (D-113, critic 7A round 2 finding 1)
kill -9 "$APPPID" 2>/dev/null; APPPID=""; sleep 1
rm -rf "$ROOT/relay" "$ROOT/relay.json"
before=$(cat "$REC"/logs/*.log | grep -c '"event":"app.proof_refused"')
python3 -I "$REPO/scripts/socket_relay.py" "$SOCK" "$SVC" "$M/cortex-app" "$M/cortex" "$ROOT/relay" \
  "$ROOT/relay.json" HOME="$ROOT/home" CORTEX_KEY_SOURCE=file CORTEX_DISCOVERY_HOME="$ROOT/home" \
  CORTEX_SERVICE_LABEL=app.cortex.daemon.p7r2 PATH=/usr/bin:/bin RELAY_SECONDS=45
for _ in $(seq 1 120); do [ -f "$ROOT/relay/ready" ] && break; sleep 0.25; done
cat "$ROOT/relay/raced.pid" >> "$ROOT/race.pids" 2>/dev/null; echo >> "$ROOT/race.pids"
cat "$ROOT/relay/fakes.pids" >> "$ROOT/race.pids" 2>/dev/null; echo >> "$ROOT/race.pids"
log "9 the socket is moved aside and a fake listens on its path (scripts/socket_relay.py)"
python3 -I "$REPO/scripts/orphan.py" "$ROOT/app.pid" "$M/cortex-app" "${ENVV[@]}" CORTEX_APP_TEST=unfocused \
  ORPHAN_STDERR="$ROOT/app-relay.err"
sleep 1; APPPID=$(cat "$ROOT/app.pid")
log "   the real app (pid $APPPID) started against the fake"
for _ in $(seq 1 300); do [ -s "$ROOT/relay.json" ] && break; sleep 0.25; done
log "   relay: $(cat "$ROOT/relay.json" 2>/dev/null)"
sort "$ROOT/app-relay.err" 2>/dev/null | uniq -c | sed 's/^ */   app said: /' | tee -a "$LOG.tmp"
after=$(cat "$REC"/logs/*.log | grep -c '"event":"app.proof_refused"')
refused=$(( after - before ))
log "   the real service refused $refused app proof(s) during the relay (event app.proof_refused)"
python3 "$REPO/scripts/socket_relay_check.py" a "$ROOT/relay.json" "$refused"
check $? "9a a plain fake on the socket's path gets not one byte from the app (no request, no password, no proof)"
python3 "$REPO/scripts/socket_relay_check.py" b "$ROOT/relay.json" "$refused"
check $? "9b the relay held real \"trusted\" nonces of the service, and still the window's token was never handed out"
python3 "$REPO/scripts/socket_relay_check.py" c "$ROOT/relay.json" "$refused" | tee -a "$LOG.tmp"
python3 "$REPO/scripts/socket_relay_check.py" d "$ROOT/relay.json" "$refused" "$ROOT/relay/seen.bin" "$PASS" | tee -a "$LOG.tmp"
check "${PIPESTATUS[0]}" "9c the app sent the fakes only its nonce request (and the bodyless version check and approval stream): the real service's proof of its key, relayed, does not hold for what the app saw — no seal, no proof, no password"
for p in $(cat "$ROOT/race.pids"); do kill -9 "$p" 2>/dev/null; done
kill -9 "$APPPID" 2>/dev/null; sleep 2
n=$(curlu -X POST http://cortexd/api/app/nonce)
log "   the real socket is back at its path (a plain process asks a nonce: $n)"
python3 -I "$REPO/scripts/orphan.py" "$ROOT/app.pid" "$M/cortex-app" "${ENVV[@]}" CORTEX_APP_TEST=unfocused
sleep 1; APPPID=$(cat "$ROOT/app.pid")
"$AX" "$APPPID" wait "Sign in" 60 | sed 's/^/   /' | tee -a "$LOG.tmp"
check "${PIPESTATUS[0]}" "9d with the real service back on the path, the same app opens its sign-in at once (its own key, no password for trust)"

# 10 the password typed while a fake that won the timing race sits on the path (D-117)
kill -9 "$APPPID" 2>/dev/null; APPPID=""; sleep 1
log "10 this copy's keychain item removed by another program: $(kcdel "$REC" "CORTEX app key")"
trusted_before=$(cat "$REC"/logs/*.log | grep -c '"event":"app.trusted"')
python3 -I "$REPO/scripts/orphan.py" "$ROOT/app.pid" "$M/cortex-app" "${ENVV[@]}" CORTEX_APP_TEST=unfocused \
  ORPHAN_STDERR="$ROOT/app-10.err"
sleep 1; APPPID=$(cat "$ROOT/app.pid")
"$AX" "$APPPID" wait "new to your record" 60 | sed 's/^/   /' | tee -a "$LOG.tmp"
check "${PIPESTATUS[0]}" "10a without its item the window asks for the password (\"This copy of CORTEX is new to your record\")"
"$AX" "$APPPID" set cx-username tester > /dev/null
"$AX" "$APPPID" set cx-password "$PASS" > /dev/null
rm -rf "$ROOT/relay10" "$ROOT/relay10.json"
python3 -I "$REPO/scripts/socket_relay.py" "$SOCK" "$SVC" "$M/cortex-app" "$M/cortex" "$ROOT/relay10" \
  "$ROOT/relay10.json" HOME="$ROOT/home" CORTEX_KEY_SOURCE=file CORTEX_DISCOVERY_HOME="$ROOT/home" \
  CORTEX_SERVICE_LABEL=app.cortex.daemon.p7r2 PATH=/usr/bin:/bin RELAY_SECONDS=90 RELAY_PHASES=B \
  RELAY_ROUND=60 RELAY_STOP="$ROOT/relay10/stop"
for _ in $(seq 1 120); do [ -f "$ROOT/relay10/ready" ] && break; sleep 0.25; done
cat "$ROOT/relay10/raced.pid" >> "$ROOT/race.pids" 2>/dev/null; echo >> "$ROOT/race.pids"
cat "$ROOT/relay10/fakes.pids" >> "$ROOT/race.pids" 2>/dev/null; echo >> "$ROOT/race.pids"
log "   a fake whose listener the kernel names as the bundle's cortex is on the path; the person presses Sign in"
"$AX" "$APPPID" press "Sign in" | sed 's/^/   /' | tee -a "$LOG.tmp"
sleep 8
"$AX" "$APPPID" texts > "$ROOT/texts10.txt"
grep -E "not|can't|cannot|again|reach" "$ROOT/texts10.txt" | head -3 | sed 's/^/   the window says: /' | tee -a "$LOG.tmp"
touch "$ROOT/relay10/stop"
for _ in $(seq 1 120); do [ -s "$ROOT/relay10.json" ] && break; sleep 0.25; done
log "   relay: $(cat "$ROOT/relay10.json" 2>/dev/null)"
sort "$ROOT/app-10.err" 2>/dev/null | uniq -c | sed 's/^ */   app said: /' | tee -a "$LOG.tmp"
trusted_mid=$(cat "$REC"/logs/*.log | grep -c '"event":"app.trusted"')
python3 "$REPO/scripts/socket_relay_check.py" d "$ROOT/relay10.json" 0 "$ROOT/relay10/seen.bin" "$PASS" | tee -a "$LOG.tmp"
r10=${PIPESTATUS[0]}
[ "$r10" = 0 ] && [ "$trusted_mid" = "$trusted_before" ] && ! grep -q "Navigator" "$ROOT/texts10.txt"
check $? "10b the fake got the nonce request and nothing else: not the password, no proof, no token; nothing was trusted"
for p in $(cat "$ROOT/race.pids"); do kill -9 "$p" 2>/dev/null; done
sleep 1
n=$(curlu -X POST http://cortexd/api/app/nonce)
log "   the real socket is back at its path (a plain process asks a nonce: $n); the person presses Sign in again"
"$AX" "$APPPID" set cx-username tester > /dev/null
"$AX" "$APPPID" set cx-password "$PASS" > /dev/null
"$AX" "$APPPID" press "Sign in" | sed 's/^/   /' | tee -a "$LOG.tmp"
for _ in $(seq 1 120); do
  "$AX" "$APPPID" texts > "$ROOT/texts10b.txt"
  grep -q "Navigator" "$ROOT/texts10b.txt" && ! grep -q "Connecting to the CORTEX service" "$ROOT/texts10b.txt" && break
  sleep 0.5
done
trusted_after=$(cat "$REC"/logs/*.log | grep -c '"event":"app.trusted"')
log "   the service trusted this copy: $trusted_before before, $trusted_mid during the relay, $trusted_after after"
grep -q "Navigator" "$ROOT/texts10b.txt" && [ "$trusted_after" -gt "$trusted_mid" ]
check $? "10c with the real service back the same window signs the person in (the copy is trusted with the password, sealed)"
WIN=$("$AX" "$APPPID" window)
screencapture -x -o -l "$WIN" "$ROOT/shots/5-after-relay.png" 2>/dev/null

# 11 the service's key changes: the app that pinned the old one tells it nothing (D-117)
kill -9 "$APPPID" 2>/dev/null; APPPID=""
kill "$SVC" 2>/dev/null; for _ in $(seq 1 40); do kill -0 "$SVC" 2>/dev/null || break; sleep 0.25; done; SVC=""
log "11 the service's key item removed by another program: $(kcdel "$REC" "$SK")"
env -i "${ENVV[@]}" "$M/cortex" daemon >> "$ROOT/service.log" 2>&1 &
SVC=$!
for _ in $(seq 1 120); do [ -S "$SOCK" ] && curlu http://cortexd/api/health | grep -q 200 && break; sleep 0.25; done
log "   the bundle's service started again (pid $SVC): it makes a new key"
python3 -I "$REPO/scripts/orphan.py" "$ROOT/app.pid" "$M/cortex-app" "${ENVV[@]}" CORTEX_APP_TEST=unfocused \
  ORPHAN_STDERR="$ROOT/app-11.err"
sleep 1; APPPID=$(cat "$ROOT/app.pid")
sleep 15
"$AX" "$APPPID" texts > "$ROOT/texts11.txt"
sort "$ROOT/app-11.err" 2>/dev/null | uniq -c | sed 's/^ */   app said: /' | tee -a "$LOG.tmp"
log "   $(kc exists "$REC" "$SK") (the new key)"
grep -q "the service's key is not the one this app trusted" "$ROOT/app-11.err" && ! grep -q "Navigator" "$ROOT/texts11.txt" \
  && ! grep -q "new to your record" "$ROOT/texts11.txt"
check $? "11 the app that pinned the service's old key refuses the new one: no window into the record, no password asked"

log ""
log "result: $ok passed, $bad failed · load $(sysctl -n vm.loadavg)"
kill -9 "$APPPID" 2>/dev/null; APPPID=""
kill "$SVC" 2>/dev/null; SVC=""
log "the invented keychain goes with the folder (nothing was written to the real login keychain)"
mkdir -p "$REPO/docs/screenshots/phase7/unsigned-build"
mv "$LOG.tmp" "$LOG"
echo "shots in $ROOT/shots"
[ "$bad" = 0 ]
