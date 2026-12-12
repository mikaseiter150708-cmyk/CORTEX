#!/usr/bin/env bash
# Phase 7 check on a throw-away record (never the real one, never the real HOME): a service on its
# own port, a few entries, export (zip, checked by the package's own Python checker run from
# elsewhere), csv, settings, encrypted backup, restore into a fresh folder (verify green,
# restored_from_backup), wrong passphrase refused, doctor (and --fix), crash notice route.
#   scripts/ship_check.sh [port]          (default 7780; builds nothing, uses target/debug/cortex)
set -u
cd "$(dirname "$0")/.."
PORT="${1:-7780}"
C="$PWD/target/debug/cortex"
T="$PWD/target/shipchk"
[ -x "$C" ] || { echo "build first: cargo build -p cortex"; exit 2; }
rm -rf "$T"; mkdir -p "$T/fakehome"
export CORTEX_HOME="$T/h" CORTEX_KEY_SOURCE=file HOME="$T/fakehome"
unset CORTEX_SERVICE_LABEL
"$C" daemon --port "$PORT" >"$T/daemon.out" 2>&1 &
PID=$!
trap 'kill $PID 2>/dev/null; wait $PID 2>/dev/null' EXIT
for _ in $(seq 1 60); do [ -S "$CORTEX_HOME/run/cortexd.sock" ] && break; sleep 0.25; done
fail=0
step() { printf '%-58s' "$1"; }
ok() { echo "ok"; }
bad() { echo "FAIL $*"; fail=1; }

step "service answers with its version (07 §1.5)"
H=$(curl -s -i --unix-socket "$CORTEX_HOME/run/cortexd.sock" http://cortexd/api/health | tr -d '\r')
echo "$H" | grep -q "^x-cortex-version: " && echo "$H" | grep -q "^x-cortex-api: 3" && ok || bad "$H"

for i in 1 2 3 4 5 6; do "$C" add "Ship check entry $i, with \"quotes\", commas, and a line
break." >/dev/null || bad "add $i"; done

step "settings: set, get, refuse unknown key and bad value"
"$C" config set memory.mode '"local"' >/dev/null && [ "$("$C" config get memory.mode)" = '"local"' ] \
  && ! "$C" config set memory.mode '"cloud"' 2>/dev/null && ! "$C" config get no.such.key 2>/dev/null && ok || bad settings

step "export zip = Preservation Package, valid without CORTEX"
"$C" --json export --format zip -o "$T/out" >"$T/export.json" || bad export
Z=$(python3 -c 'import json,sys;print(json.load(open(sys.argv[1]))["path"])' "$T/export.json")
mkdir -p "$T/stranger"; (cd "$T/stranger" && unzip -q -j "$Z" '*/data/verify/verify_archive.py' -d .)
OUT=$(cd "$T/stranger" && python3 -I verify_archive.py "$Z"); echo "$OUT" | grep -q "^VALID" && ok || bad "$OUT"

step "export csv / json / markdown"
"$C" export --format csv -o "$T/out" >/dev/null && "$C" export --format json -o "$T/out" >/dev/null \
  && "$C" export --format markdown -o "$T/out" >/dev/null && ok || bad formats

step "backup (encrypted, no plain text inside)"
echo "ship check passphrase" | "$C" --json backup --to "$T/bk" --passphrase-stdin >"$T/backup.json" || bad backup
B=$(python3 -c 'import json,sys;print(json.load(open(sys.argv[1]))["path"])' "$T/backup.json")
grep -q "Ship check entry" "$B" && bad "plain text in backup" || ok

step "restore refuses the folder of a running service"
echo "ship check passphrase" | "$C" restore "$B" --passphrase-stdin 2>/dev/null; [ $? -eq 10 ] && ok || bad "expected exit 10"

step "restore: wrong passphrase refused, nothing left"
echo "not the passphrase" | "$C" --home "$T/r-bad" restore "$B" --passphrase-stdin 2>/dev/null && bad "accepted" \
  || { [ ! -e "$T/r-bad/cortex.db" ] && ok || bad "db left"; }

step "restore into a fresh folder: verify ok, restored_from_backup"
R=$(echo "ship check passphrase" | env -u CORTEX_HOME "$C" --json --home "$T/r" restore "$B" --passphrase-stdin)
echo "$R" | python3 -c 'import json,sys;v=json.load(sys.stdin);sys.exit(0 if v["verify"]=="ok" and v["restored_seq"]==v["backup_head_seq"]+1 else 1)' && ok || bad "$R"

step "doctor: checklist with exit code, --fix repairs the symlink"
"$C" --json doctor >"$T/doctor.json"; D1=$?
"$C" --json doctor --fix >"$T/doctor-fix.json"; D2=$?
python3 - "$T/doctor.json" "$T/doctor-fix.json" "$D1" "$D2" <<'EOF' && ok || bad doctor
import json, sys
a, b = json.load(open(sys.argv[1])), json.load(open(sys.argv[2]))
ids = {c["id"] for c in a["checks"]}
need = {"folder", "service", "port", "token", "symlink", "filevault", "cloud", "spotlight", "keychain", "disk", "clock", "crashes"}
sym_a = next(c for c in a["checks"] if c["id"] == "symlink")["state"]
sym_b = next(c for c in b["checks"] if c["id"] == "symlink")["state"]
sys.exit(0 if need <= ids and sym_a == "fail" and sys.argv[3] == "7" and sym_b == "ok" else 1)
EOF

step "crash notice: none, then one, then seen"
S="$CORTEX_HOME/run/cortexd.sock"
N0=$(curl -s --unix-socket "$S" http://cortexd/api/crashes | python3 -c 'import json,sys;print(len(json.load(sys.stdin)["crashes"]))')
printf 'CORTEX crash report\n' >"$CORTEX_HOME/logs/crash-20991231-000000.000-daemon.txt"
N1=$(curl -s --unix-socket "$S" http://cortexd/api/crashes | python3 -c 'import json,sys;print(len(json.load(sys.stdin)["crashes"]))')
curl -s -X POST --unix-socket "$S" http://cortexd/api/crashes/seen >/dev/null
N2=$(curl -s --unix-socket "$S" http://cortexd/api/crashes | python3 -c 'import json,sys;print(len(json.load(sys.stdin)["crashes"]))')
[ "$N0$N1$N2" = "010" ] && ok || bad "$N0 $N1 $N2"

step "logs: no entry text in any log file"
grep -rl "Ship check entry" "$CORTEX_HOME/logs" 2>/dev/null && bad "content in logs" || ok

[ $fail -eq 0 ] && { echo "ALL OK"; rm -rf "$T"; } || echo "SOME FAILED (left in $T)"
exit $fail
