#!/usr/bin/env bash
# Smoke test of the built CORTEX.app on a throw-away record (07 §8.5 "macOS-Smoke-Test"): the app
# starts with the menu-bar item only (no window comes up), links <record>/bin/cortex to its own
# sidecar, registers the service with launchd under a TEST label from an invented home, the service
# answers, doctor passes; then everything is removed again (bootout, folder). Never the real record,
# the real label or the real ~/Library/LaunchAgents.
#   scripts/app_smoke.sh [path/to/CORTEX.app] [port]
set -u
cd "$(dirname "$0")/.."
APP="${1:-target/aarch64-apple-darwin/release/bundle/macos/CORTEX.app}"
PORT="${2:-7780}"
[ -d "$APP" ] || { echo "no $APP (scripts/bundle.sh first)"; exit 2; }
# outside ~/Documents, ~/Desktop and ~/Downloads: a launchd job that touches those folders waits for a
# privacy (TCC) decision, so the test home and a copy of the app live in a temporary folder
T=$(mktemp -d /tmp/cortex-appsmoke.XXXXXX)
mkdir -p "$T/fakehome"
cp -R "$APP" "$T/CORTEX.app"; APP="$T/CORTEX.app"
export HOME="$T/fakehome" CORTEX_HOME="$T/h" CORTEX_KEY_SOURCE=file CORTEX_API_PORT="$PORT" \
  CORTEX_SERVICE_LABEL=app.cortex.daemon.p7smoke CORTEX_DISCOVERY_HOME="$T/fakehome" \
  CORTEX_CLAUDE_ROOT="$T/fakehome/.claude" CORTEX_APP_TEST="nowindow;marks=$T/marks.jsonl"
fail=0
bad() { echo "FAIL $*"; fail=1; }
"$APP/Contents/MacOS/cortex-app" >"$T/app.out" 2>&1 &
APID=$!
# a first start under launchd (ProcessType Background, low-priority I/O) creates the database slowly
START=$(date +%s)
for _ in $(seq 1 480); do "$CORTEX_HOME/bin/cortex" status >/dev/null 2>&1 && break; sleep 0.25; done
echo "info service answered after $(( $(date +%s) - START )) s"
for _ in $(seq 1 120); do grep -q '"service"' "$T/marks.jsonl" 2>/dev/null && break; sleep 0.5; done
LINK=$(readlink "$CORTEX_HOME/bin/cortex")
[ "$LINK" = "$(cd "$APP/Contents/MacOS" && pwd -P)/cortex" ] && echo "ok   bin/cortex → the app's sidecar" || bad "link: $LINK"
grep -q '"service"' "$T/marks.jsonl" 2>/dev/null && echo "ok   app reported: $(grep '"service"' "$T/marks.jsonl" | head -1)" || bad "no service mark"
[ -f "$HOME/Library/LaunchAgents/$CORTEX_SERVICE_LABEL.plist" ] && echo "ok   test plist in the invented home" || bad "no plist"
"$CORTEX_HOME/bin/cortex" status | head -1 | grep -q "ready" && echo "ok   service ready (launchd, test label)" || bad "status"
"$CORTEX_HOME/bin/cortex" --json service status | grep -q '"registered":true' && echo "ok   registered with launchd" || bad "not registered"
"$CORTEX_HOME/bin/cortex" doctor >"$T/doctor.txt"; [ $? -ne 1 ] && echo "ok   doctor ran ($(tail -1 "$T/doctor.txt"))" || bad doctor
codesign --verify --deep --strict "$APP" && echo "ok   signature (ad-hoc) holds" || bad codesign
kill "$APID" 2>/dev/null; wait "$APID" 2>/dev/null
"$CORTEX_HOME/bin/cortex" service uninstall >/dev/null
sleep 1
launchctl print "gui/$(id -u)/$CORTEX_SERVICE_LABEL" >/dev/null 2>&1 && bad "test label still registered" || echo "ok   test label removed again"
[ $fail -eq 0 ] && { echo "APP SMOKE OK"; rm -rf "$T"; } || echo "APP SMOKE FAILED (left in $T)"
exit $fail
