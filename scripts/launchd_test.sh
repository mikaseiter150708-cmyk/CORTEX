#!/usr/bin/env bash
# 07 test 35 with a throw-away record: install a test agent, kill -9 it, expect launchd to bring it
# back within 10 s, then remove agent and record again. Never touches the real record or label.
set -u
cd "$(dirname "$0")/.."
T="$HOME/Library/Application Support/CORTEX-devtest"
LABEL=app.cortex.daemon.devtest
BIN="$T/cortex-bin"
rm -rf "$T"; mkdir -p "$T"
cp target/debug/cortex "$BIN"
export CORTEX_HOME="$T/home" CORTEX_KEY_SOURCE=file CORTEX_SERVICE_LABEL=$LABEL CORTEX_API_PORT=7790
"$BIN" service install || exit 1
for i in $(seq 1 40); do [ -S "$CORTEX_HOME/run/cortexd.sock" ] && break; sleep 0.25; done
P1=$("$BIN" --json service status | python3 -c 'import json,sys;print(json.load(sys.stdin)["pid"])')
echo "running pid $P1"
"$BIN" status | head -1
kill -9 "$P1"
START=$(date +%s)
P2=None
for i in $(seq 1 60); do
  sleep 0.5
  P2=$("$BIN" --json service status | python3 -c 'import json,sys;print(json.load(sys.stdin)["pid"])')
  if [ "$P2" != "None" ] && [ "$P2" != "$P1" ]; then break; fi
done
END=$(date +%s)
echo "after kill -9: pid $P2 after $((END - START)) s"
"$BIN" status | head -1
"$BIN" service uninstall
rm -rf "$T"
[ "$P2" != "None" ] && [ "$P2" != "$P1" ] && [ $((END - START)) -le 12 ]
