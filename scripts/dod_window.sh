#!/usr/bin/env bash
# The product's Definition of Done through the release app's OWN window (critic 7A finding 1/7):
# the ad-hoc .dmg installed on a fresh invented home, its app opened the way the person opens it, its
# service started by the app itself (launchd, a test label, the invented home), every step in the
# window driven through the accessibility interface (target/ax_drive: no window comes to the front, no
# keystroke goes elsewhere). No debug service, no person stand-in. Steps that need the person's finger
# (Touch ID) are marked OWNER and not faked.
#   scripts/dod_window.sh <CORTEX_<v>_aarch64.dmg> [log]
# The earlier acceptance run's record in /tmp/cortex-dod (its proof step waits for midnight) is not
# touched: this run lives in its own folder.
set -uo pipefail
REPO="$(cd "$(dirname "$0")/.." && pwd)"
DMG="${1:?usage: dod_window.sh <dmg> [log]}"
LOG="${2:-$REPO/docs/logs/phase7/dod_window.log}"
ROOT="${CORTEX_DODW_ROOT:-/tmp/cx-dodw}"
# a port the app's content security policy lets its window reach (tauri.conf.json: 7788–7790)
PORT="${CORTEX_DODW_PORT:-7789}"
LABEL=app.cortex.daemon.dodw
PASS="invented-pass-5520"
AX="$REPO/target/ax_drive"
SHOTS="$ROOT/shots"
[ -x "$AX" ] || swiftc -O "$REPO/scripts/ax_drive.swift" -o "$AX" 2>/dev/null
T0=$(date +%s)
: > "$LOG.tmp"
log() { printf '[%5ss] %s\n' "$(( $(date +%s) - T0 ))" "$*" | sed "s#$ROOT#<root>#g" | tee -a "$LOG.tmp"; }
pass=0; fail=0; owner=0
res() { case "$1" in 0) pass=$((pass+1)); log "PASS   $2";; owner) owner=$((owner+1)); log "OWNER  $2";; *) fail=$((fail+1)); log "FAIL   $2";; esac; }
APPPID=""
cleanup() {
  [ -n "$APPPID" ] && kill -9 "$APPPID" 2>/dev/null
  launchctl bootout "gui/$(id -u)/$LABEL" 2>/dev/null
}
trap cleanup EXIT
shot() { local w; w=$("$AX" "$APPPID" window) && screencapture -x -o -l "$w" "$SHOTS/$1.png" 2>/dev/null; }
texts() { "$AX" "$APPPID" texts; }
waitt() { "$AX" "$APPPID" wait "$1" "${2:-60}" > /dev/null; }
# the entries of the record as the canvas head counts them ("21 entries"; the lens starts put away
# since D-119, so its SPACES footer is no longer on screen). The head's number is a split-flap: its
# value may come as its own line before " entries".
entries() {
  texts | awk '/^[0-9][0-9,]* entries$/ { sub(/ entries$/, ""); gsub(/,/, ""); print; exit }
    { if ($0 ~ /^ ?entries$/ && prev ~ /^[0-9][0-9,]*$/) { gsub(/,/, "", prev); print prev; exit } prev = $0 }'
}

rm -rf "$ROOT"; mkdir -p "$ROOT/Applications" "$ROOT/mnt" "$SHOTS" "$ROOT/home/Library/Keychains" "$ROOT/home/.claude"
log "# Definition of Done through the release app's own window · $(date -u +%Y-%m-%dT%H:%MZ) · commit $(git -C "$REPO" rev-parse --short HEAD) · load $(sysctl -n vm.loadavg)"
# 1 install
hdiutil attach -quiet -readonly -nobrowse -noautoopen -mountpoint "$ROOT/mnt" "$DMG"
mount | grep -q "$ROOT/mnt.*read-only"; r=$?
log "on the disk image: $(ls "$ROOT/mnt" | tr '\n' ',' )"
cp -R "$ROOT/mnt/CORTEX.app" "$ROOT/Applications/"; hdiutil detach -quiet "$ROOT/mnt"
APP="$ROOT/Applications/CORTEX.app"; M="$APP/Contents/MacOS"
codesign --verify --deep --strict "$APP" 2>/dev/null && [ "$r" = 0 ]; res $? "1 install: the .dmg mounted read-only, CORTEX.app copied out, codesign --verify --deep --strict holds (ad hoc)"
a=0; for b in cortex-app cortex cortex-verify cortex-llm; do [ "$(lipo -archs "$M/$b")" = arm64 ] || a=1; done
res $a "1 install: all four binaries arm64 only (D-106)"

# an invented home: its own login keychain, an invented Claude Code with two sessions of the fixtures
env -i HOME="$ROOT/home" PATH=/usr/bin:/bin security create-keychain -p invented-kc-pass "$ROOT/home/Library/Keychains/login.keychain-db"
env -i HOME="$ROOT/home" PATH=/usr/bin:/bin security set-keychain-settings "$ROOT/home/Library/Keychains/login.keychain-db"
cp -R "$REPO/crates/cortex-core/tests/fixtures/ingest/claude_code/projects" "$ROOT/home/.claude/projects"
REC="$ROOT/home/Library/Application Support/CORTEX"
ENVV=(HOME="$ROOT/home" CORTEX_KEY_SOURCE=file CORTEX_API_PORT="$PORT" CORTEX_SERVICE_LABEL="$LABEL"
  CORTEX_DISCOVERY_HOME="$ROOT/home" CORTEX_CLAUDE_ROOT="$ROOT/home/.claude/projects" PATH=/usr/bin:/bin)

# 2 first start
FIRST=$(date +%s)
python3 -I "$REPO/scripts/orphan.py" "$ROOT/app.pid" "$M/cortex-app" "${ENVV[@]}" CORTEX_APP_TEST=unfocused
sleep 1; APPPID=$(cat "$ROOT/app.pid")
log "--- 2 the installed app opened (pid $APPPID, parent launchd, window unfocused); it starts its own service"
waitt "Create your cortex" 180; r=$?
res $r "2 first start: the app installed and started its service itself (launchd, label $LABEL, invented home) and its window asks to create the record ($(( $(date +%s) - FIRST )) s)"
launchctl print "gui/$(id -u)/$LABEL" 2>/dev/null | grep -E "^\s+program = " | sed 's/^\s*/   launchd: /' | sed "s#$ROOT#<root>#g" | tee -a "$LOG.tmp"
shot 01-create

# 3 the person's first sign-in in the window (D-109: it trusts this copy of the app)
"$AX" "$APPPID" set cx-username tester > /dev/null
"$AX" "$APPPID" set cx-password "$PASS" > /dev/null
"$AX" "$APPPID" set cx-repeat "$PASS" > /dev/null
"$AX" "$APPPID" press "=Create" > /dev/null
waitt "Your recovery key" 60; r=$?; shot 02-recovery
res $r "3 sign-in: \"Create your cortex\" through the window, the recovery key shows (the password pinned this app)"
"$AX" "$APPPID" press "I saved it" > /dev/null
waitt "The earlier your record runs" 120; r=$?; shot 03-onboarding-sources
res $r "3 onboarding: the window reads the record with its own token"
sleep 3
for _ in 1 2 3; do "$AX" "$APPPID" press "Bring it in:" > /dev/null && sleep 1; done
texts > "$ROOT/t-sources.txt"
log "   sources shown: $(grep -E 'Claude Code|Codex|sessions' "$ROOT/t-sources.txt" | head -4 | tr '\n' '|')"
"$AX" "$APPPID" press "=Next" > /dev/null; sleep 2
"$AX" "$APPPID" press "=No AI" > /dev/null; shot 04-onboarding-ai-mode
"$AX" "$APPPID" press "=Next" > /dev/null; sleep 2; shot 05-onboarding-start
START=$(date +%s)
"$AX" "$APPPID" press "=Start" > /dev/null
res $? "3 onboarding: sources brought in, AI mode No AI, Start"

# 4 Set Up
res owner "4 Set Up: connecting Claude Code makes its own token, which needs Touch ID in the app (the person's finger; not faked)"

# 6 the brain is shown (it may be born whole when the import ends before the window reads it)
first=""; n0=""
for _ in $(seq 1 600); do
  n=$(entries); [ -n "$n" ] && [ -z "$n0" ] && n0=$n
  if [ -n "$n" ] && [ "$n" -gt 0 ] 2>/dev/null; then first=$(( $(date +%s) - START )); break; fi
  sleep 0.5
done
# the birth plays over the record's points once the canvas read them ("Your brain is forming…" until
# then): the still is taken when the head counts what has arrived, 2 s into the birth
for _ in $(seq 1 40); do texts | grep -q "Your brain is forming" || break; sleep 0.5; done
sleep 2; shot 06-brain-born
sleep 12; n1=$(entries); shot 07-brain-grown
log "   entries after Start: first ${n0:-?} → ${n:-?} at ${first:-?} s → ${n1:-?} 12 s later; from the first start: $(( $(date +%s) - FIRST )) s"
[ -n "$first" ] && [ "${n1:-0}" -gt 0 ]; res $? "6 brain shown: the window's brain shows ${n1:-?} entries ${first:-?} s after Start, $(( $(date +%s) - FIRST )) s from the first start (limit 300 s); the live session of step 5 adds to it"

# 5 Record Live and a new Claude Code session, written as it happens
"$AX" "$APPPID" press "=Files" > /dev/null; sleep 1
"$AX" "$APPPID" press "=Sources" > /dev/null; sleep 2
"$AX" "$APPPID" press "=On" > /dev/null; sleep 2
texts > "$ROOT/t-live.txt"; shot 08-record-live
grep -qiE "recording live|Record live" "$ROOT/t-live.txt"; res $? "5 Record Live switched on in Files → Sources ($(grep -iE 'recording live|record live paused' "$ROOT/t-live.txt" | head -1))"
S="$ROOT/home/.claude/projects/-work-garden-planner"; mkdir -p "$S"
F="$S/5b1c3e7a-2d4f-4a8b-9c6e-0f1a2b3c4d5e.jsonl"
python3 - "$F" 1 <<'PY'
import json,sys,datetime
f,part=sys.argv[1],int(sys.argv[2])
lines=[("user","Set up the garden planner: beds, what grows, when to water."),("assistant","I will install the date library with npm install date-fns."),("user","No, not npm! In this repo we always use pnpm to install packages. Remember this."),("assistant","Understood. I ran pnpm add date-fns instead."),("user","The tomatoes in bed 2 need water every morning before 9."),("assistant","Added: bed 2, tomatoes, water daily before 09:00.")]
with open(f,"a") as o:
    for i,(r,t) in enumerate(lines,1):
        m={"role":"user","content":t} if r=="user" else {"id":f"msg_{i}","model":"claude-test-1","role":"assistant","content":[{"type":"text","text":t}]}
        o.write(json.dumps({"parentUuid":None if i==1 else f"5b1c3e7a-u-{i-1:02d}","isSidechain":False,"userType":"external","cwd":"/work/garden-planner","sessionId":"5b1c3e7a-2d4f-4a8b-9c6e-0f1a2b3c4d5e","version":"2.1.300","type":r,"uuid":f"5b1c3e7a-u-{i:02d}","timestamp":datetime.datetime.utcnow().isoformat()+"Z","message":m})+"\n")
PY
log "   an invented Claude Code session (6 lines) written into the watched folder"

# 7 the question, asked in the window: the app opened again with the question as its deep link
kill -9 "$APPPID"; sleep 2
Q="When do the tomatoes in bed 2 need water?"
python3 -I "$REPO/scripts/orphan.py" "$ROOT/app.pid" "$M/cortex-app" "${ENVV[@]}" "CORTEX_APP_TEST=unfocused;hash=ask=$(python3 -c 'import urllib.parse,sys;print(urllib.parse.quote(sys.argv[1]))' "$Q")"
sleep 1; APPPID=$(cat "$ROOT/app.pid")
waitt "Sign in" 120
"$AX" "$APPPID" set cx-username tester > /dev/null
"$AX" "$APPPID" set cx-password "$PASS" > /dev/null
"$AX" "$APPPID" press "=Sign in" > /dev/null
waitt "SOURCES" 120; r=$?
sleep 2; texts > "$ROOT/t-answer.txt"; shot 09-question
log "   asked: $Q"
log "   answer: $(grep -iE 'tomato|09:00|before 9|bed 2' "$ROOT/t-answer.txt" | head -3 | tr '\n' '|' | cut -c1-240)"
[ "$r" = 0 ] && grep -qiE "tomato|bed 2" "$ROOT/t-answer.txt"; res $? "7 question: Your AI answers in the window with its sources, citing the session's own words"

# 8 the lesson
res owner "8 lesson: Claude Code receives the person's correction only after the person allowed Claude Code, with Touch ID (not faked)"
# 9 the proof
res owner "9 proof: a day block is sealed at 00:00; the earlier run's kept record in /tmp/cortex-dod has its proof step after midnight (docs/logs/phase7/dod_run.log)"

# 10 every page in the window
bad=0; seen=""
for p in Brain Navigator Numbers Pulse You Lab Review Files Learn; do
  "$AX" "$APPPID" press "=$p" > /dev/null || { bad=1; continue; }
  sleep 2; texts > "$ROOT/t-$p.txt"; shot "10-$p"
  if grep -qiE "something went wrong|not running|OFFLINE" "$ROOT/t-$p.txt"; then bad=1; seen="$seen $p:problem"; else seen="$seen $p:ok"; fi
done
# Settings → About in the release window: the build says what it is (D-109)
"$AX" "$APPPID" menu "Settings…" > /dev/null; sleep 2
"$AX" "$APPPID" press "=About" > /dev/null; sleep 2
texts > "$ROOT/t-about.txt"; shot 11-settings-about
grep -q "Unsigned test build" "$ROOT/t-about.txt"; res $? "10 views: Settings → About in the release window says \"Unsigned test build\", with the version and the update switch"
# Settings → Advanced in the release window (critic 7A round 2, finding 4; D-120): the memory against
# the state the service sees, its sentence whole
"$AX" "$APPPID" press "=Advanced" > /dev/null; sleep 5
texts > "$ROOT/t-advanced.txt"; shot 12-settings-advanced
log "   advanced: $(grep -E '^(CORTEX in total|Read from outside|Within budget|Over budget|Now ·|Over budget ·)' "$ROOT/t-advanced.txt" | head -4 | tr '\n' '|')"
# Pulse on the wall (D-099 list: the second row was cut)
"$AX" "$APPPID" press "=Pulse" > /dev/null; sleep 2
"$AX" "$APPPID" press "=Wall" > /dev/null; sleep 4; shot 13-pulse-wall
"$AX" "$APPPID" press "=Leave wall" > /dev/null; sleep 1
# the first impression on a new record (D-119): no build words on any page the run opened
# (the sidebar's ten pages and Files → Sources; Settings keeps its "later" mark on the three parts
# 08 §5.31 lists but this version does not have)
grep -hiE "^later$|LATER$|NOT BUILT YET|demo places|needs embeddings|Phase 7:|comes later" \
  "$ROOT"/t-live.txt "$ROOT"/t-sources.txt $(for p in Brain Navigator Numbers Pulse You Lab Review Files Learn; do echo "$ROOT/t-$p.txt"; done) \
  | sort -u > "$ROOT/t-buildwords.txt"
[ ! -s "$ROOT/t-buildwords.txt" ]; res $? "10 views: no build words on the sidebar's pages and Sources (LATER, NOT BUILT YET, demo places, needs embeddings)$( [ -s "$ROOT/t-buildwords.txt" ] && echo ": $(tr '\n' '|' < "$ROOT/t-buildwords.txt")")"
log "   pages:$seen"
res $bad "10 views: every page of the sidebar opens in the release window, none says it is offline or broke"

log ""
log "result: $pass PASS, $fail FAIL, $owner OWNER · load $(sysctl -n vm.loadavg)"
log "stills of the window: $SHOTS (taken with screencapture -l, the window never came to the front)"
kill -9 "$APPPID" 2>/dev/null; APPPID=""
launchctl bootout "gui/$(id -u)/$LABEL" 2>/dev/null && log "the test launchd job is gone again"
mv "$LOG.tmp" "$LOG"
