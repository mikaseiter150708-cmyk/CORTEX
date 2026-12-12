#!/usr/bin/env bash
# Phase 3 acceptance (spec/10, 05 §20.4): "20 random real lessons, checked by a person, >= 80 % correct".
#
# Only the owner runs this, on his own record, with his own service running. It asks the service over
# its Unix socket (nothing leaves the Mac, nothing is changed in the record), draws N random lessons
# and writes them with their evidence into one local Markdown file (mode 600: it holds your words).
# Mark every lesson in that file, then count:
#
#   scripts/lesson_sample.sh                      # draw 20 active lessons -> ./lesson-sample-<date>.md
#   scripts/lesson_sample.sh --n 20 --seed 7 --out ~/Desktop/sample.md --status all
#   scripts/lesson_sample.sh --score ./lesson-sample-<date>.md
#
# Options: --home DIR (record folder; default $CORTEX_HOME, else ~/Library/Application Support/CORTEX),
# --n N (20), --seed S (random), --status active|all (active), --out FILE.
# How to mark: in each lesson's "Verdict" line put an x into exactly one box:
#   correct = the rule is true, said by you, and worth keeping as it stands;
#   wrong   = not a real lesson, not what you meant, or the evidence does not carry it.
# --score prints correct / marked and whether the 80 % of the acceptance is reached.
set -euo pipefail

home="${CORTEX_HOME:-$HOME/Library/Application Support/CORTEX}"
n=20
seed=""
status="active"
out=""
score=""
while [ $# -gt 0 ]; do
  case "$1" in
    --home) home="$2"; shift 2 ;;
    --n) n="$2"; shift 2 ;;
    --seed) seed="$2"; shift 2 ;;
    --status) status="$2"; shift 2 ;;
    --out) out="$2"; shift 2 ;;
    --score) score="$2"; shift 2 ;;
    -h|--help) sed -n '2,19p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "unknown option: $1 (see --help)" >&2; exit 2 ;;
  esac
done

if [ -n "$score" ]; then
  python3 -I - "$score" <<'PY'
import re, sys
text = open(sys.argv[1], encoding="utf-8").read()
verdicts = re.findall(r"^Verdict: \[( |x|X)\] correct\s+\[( |x|X)\] wrong", text, re.M)
correct = sum(1 for c, w in verdicts if c.strip() and not w.strip())
wrong = sum(1 for c, w in verdicts if w.strip() and not c.strip())
unclear = len(verdicts) - correct - wrong
marked = correct + wrong
print(f"lessons in the file: {len(verdicts)}; marked: {marked}; correct: {correct}; wrong: {wrong}; not (clearly) marked: {unclear}")
if marked == 0:
    print("nothing marked yet")
    sys.exit(1)
share = correct / marked
print(f"correct: {share:.0%} (acceptance: >= 80 % of 20)")
sys.exit(0 if share >= 0.80 and marked >= 20 else 1)
PY
  exit $?
fi

case "$status" in active|all) ;; *) echo "--status must be active or all" >&2; exit 2 ;; esac
case "$n" in ''|*[!0-9]*) echo "--n must be a number" >&2; exit 2 ;; esac
sock="$home/run/cortexd.sock"
if [ ! -S "$sock" ]; then
  echo "no running CORTEX service at $sock (start the app, or pass --home)" >&2
  exit 1
fi
[ -n "$out" ] || out="./lesson-sample-$(date +%Y-%m-%d).md"
if [ -e "$out" ]; then
  echo "$out exists; pass another --out" >&2
  exit 1
fi

# GET over the socket; the body goes to stdout, a non-2xx answer stops the script
get() {
  local body code
  body="$(curl -sS --unix-socket "$sock" -H 'User-Agent: cortex-lesson-sample' -w '\n%{http_code}' "http://cortexd$1")"
  code="${body##*$'\n'}"
  body="${body%$'\n'*}"
  case "$code" in
    2??) printf '%s' "$body" ;;
    423) echo "the record is locked: unlock it in the app and run this again" >&2; exit 1 ;;
    *) echo "the service answered $code for $1: $body" >&2; exit 1 ;;
  esac
}

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
chmod 700 "$tmp"
get "/api/lessons?status=$status&limit=1000&sort=created&order=asc" > "$tmp/list.json"

python3 -I - "$tmp/list.json" "$n" "$seed" > "$tmp/ids" <<'PY'
import json, random, sys
data = json.load(open(sys.argv[1], encoding="utf-8"))
ids = [l["id"] for l in data.get("lessons", [])]
n, seed = int(sys.argv[2]), sys.argv[3]
if data.get("total", len(ids)) > len(ids):
    print(f"note: {data['total']} lessons, the sample is drawn from the first {len(ids)}", file=sys.stderr)
if len(ids) < n:
    print(f"note: only {len(ids)} lessons, all of them go into the file", file=sys.stderr)
rng = random.Random(seed or None)
for i in rng.sample(ids, min(n, len(ids))):
    print(i)
PY

if [ ! -s "$tmp/ids" ]; then
  echo "the record has no lessons with status $status yet" >&2
  exit 1
fi
i=0
while read -r id; do
  i=$((i + 1))
  get "/api/lessons/$id" > "$tmp/l$i.json"
done < "$tmp/ids"

umask 077
python3 -I - "$tmp" "$i" "$status" "$seed" > "$out" <<'PY'
import datetime, json, sys
tmp, count, status, seed = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4]

def quote(s, limit=600):
    s = (s or "").strip()
    if len(s) > limit:
        s = s[:limit].rstrip() + " …"
    return "\n".join("> " + line for line in s.splitlines()) or "> (empty)"

print(f"# Lesson sample, {datetime.date.today().isoformat()}")
print()
print(f"{count} random lessons (status: {status}; seed: {seed or 'random'}) for the phase-3 acceptance:")
print("at least 80 % must be correct. Put an x into exactly one box of each Verdict line, then run")
print("`scripts/lesson_sample.sh --score <this file>`. This file holds your own words: keep it local.")
print()
print("correct = the rule is true, said by you, and worth keeping as it stands.")
print("wrong = not a real lesson, not what you meant, or the evidence does not carry it.")
for k in range(1, count + 1):
    les = json.load(open(f"{tmp}/l{k}.json", encoding="utf-8"))["lesson"]
    print()
    print(f"## {k}. {les.get('title') or les.get('rule')}")
    print()
    print(f"- id: `{les['id']}`")
    print(f"- rule: {les.get('rule')}")
    print(f"- kind: {les.get('kind')} · severity: {les.get('severity')} · scope: {les.get('scope')}"
          f" · confidence: {les.get('confidence')} · corrected {les.get('times_corrected')}×"
          f" · status: {les.get('status')}")
    for field in ("mistake", "correction", "applies_when", "never_when"):
        if les.get(field):
            print(f"- {field.replace('_', ' ')}: {les[field]}")
    ev = les.get("evidence") or []
    print()
    print(f"Evidence ({len(ev)}):")
    for e in ev[:6]:
        who = "you" if e.get("mine") else e.get("speaker")
        where = e.get("conversation") or e.get("conversation_id") or ""
        print()
        print(f"*{e.get('role')}* · {who} · `{e.get('short')}` · {where}")
        print(quote(e.get("quote") if e.get("quote") is not None else "(hidden record)"))
    if len(ev) > 6:
        print(f"\n… and {len(ev) - 6} more in the app (Lessons → this lesson).")
    print()
    print("Verdict: [ ] correct  [ ] wrong")
    print("Note: ")
PY
echo "wrote $out ($i lessons). Mark each Verdict line, then: $0 --score \"$out\""
