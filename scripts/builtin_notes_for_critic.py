#!/usr/bin/env python3
"""Write docs/reviews/builtin_notes_for_critic.md from the notes cases and the stored run (no model call)."""
import json
import sys
from collections import Counter

root = sys.argv[1]
ev = f"{root}/crates/cortex-core/tests/eval/builtin"
run = json.load(open(f"{ev}/results/qwen3.5-4b.json"))
cases = {json.loads(l)["id"]: json.loads(l) for l in open(f"{ev}/notes.jsonl")}
notes = [c for c in run["cases"] if c["task"] == "notes"]

o = []
w = o.append
w("# Built-in AI: the 30 notes, laid out for the critic")
w("")
w("For the critic who scores the notes task (spec 22 §6). Nothing here is scored. No model was called to")
w("make this page; it only reads two files:")
w("")
w("- the cases: `crates/cortex-core/tests/eval/builtin/notes.jsonl` (30 cases, input and gold);")
w(f"- the model's answers: `crates/cortex-core/tests/eval/builtin/results/qwen3.5-4b.json` (run of {run['date']},")
w(f"  {run['who']} on the {run['device']}).")
w("")
w("**Which run.** The last run of all tasks is the one above. The later JSON run")
w("(`results/qwen3.5-4b-json.json`, 2026-12-06) ran only preferences and Ask, so it holds no notes.")
w("")
w("**How the note was asked for.** The eval sends the case's records, a context line")
w("`note: <project> (project) · kind: project · existing statements: (none) · labels: (none) · write at most 600 words`,")
w("the product's system prompt `note_write.v3` and the schema `note.v3`")
w("(`crates/cortex-core/src/notes/prompts/`). Every statement in `note.v3` must carry one to three")
w("evidence items: a quote of a record (`r` + `quote`) or a label of the material (`F1`, `D1` …). The eval")
w("gives no material block, so only quotes can be evidence here.")
w("")
w("**What the file holds, read plainly (facts, not a score).**")
w("")
tot_st = sum(len(s["statements"]) for c in notes for s in c["output"].get("sections", []))
sec_counts = Counter(len(c["output"].get("sections", [])) for c in notes)
w(f"- Statements in all 30 stored notes together: **{tot_st}**. Every section of every note is empty.")
w("- The raw answers held no quote either (`raw_quotes` = 0 in every case). Quote-checking removes only")
w("  quotes that are not in their record, so nothing was taken out after the model: the model itself wrote")
w("  no statement. The raw answer texts are not kept by the eval; the stored answer is the checked one.")
w(f"- Every answer was valid JSON against `note.v3` (30 of 30). Sections per note: "
  + ", ".join(f"{n} section{'s' if n!=1 else ''} in {k} note{'s' if k!=1 else ''}" for n, k in sorted(sec_counts.items(), key=lambda x: -x[1]))
  + ". The 24-section answers repeat OPEN, LESSONS, DEAD ENDS, TIMELINE, SUMMARY in a loop.")
w("- The only words the model wrote about the content are the `reason` lines of `ops` (meant for updates).")
w("  They are listed under each case, as the model wrote them.")
w(f"- Time per case: {min(c['ms'] for c in notes)/1000:.1f}–{max(c['ms'] for c in notes)/1000:.1f} s.")
w("")
w("What the gold expects of every case: the note is about `subject`, names the decision in record `r1`, and")
w("mentions every word in `must mention`.")
w("")
w("---")
for c in notes:
    k = cases[c["id"]]
    out = c["output"]
    g = k.get("gold", {})
    w("")
    w(f"## {c['id']} · {k['project']} · {k['lang']}")
    w("")
    w("Input (records, as given to the model):")
    w("")
    for r in k["records"]:
        t = r["text"].replace("|", "\\|")
        w(f"- `{r['h']}` {r['speaker']}: {t}")
    w("")
    w(f"Gold: subject **{g.get('subject')}**, decision in `{g.get('decision_r')}`, must mention: "
      + ", ".join(f"“{x}”" for x in g.get("must_mention", [])))
    w("")
    names = [s["name"] for s in out.get("sections", [])]
    n_st = sum(len(s["statements"]) for s in out.get("sections", []))
    w(f"Model's note ({c['ms']/1000:.1f} s, valid JSON {c['valid']}/{c['answers']}):")
    w("")
    w(f"- title: “{out.get('title')}” · status word: `{out.get('status_word')}`")
    w(f"- sections ({len(names)}): {' · '.join(names) if names else '–'}")
    w(f"- statements: {n_st}")
    for s in out.get("sections", []):
        for st in s["statements"]:
            ev_ = "; ".join(e.get("quote", e.get("object_ref", "")) for e in st.get("evidence", []))
            w(f"  - {s['name']}: {st.get('text')} — evidence: {ev_}")
    ops = out.get("ops", [])
    if ops:
        w(f"- ops ({len(ops)}):")
        for op in ops:
            w(f"  - `{op.get('op')}` {op.get('reason', '')}")
    else:
        w("- ops: none")
w("")
open(f"{root}/docs/reviews/builtin_notes_for_critic.md", "w").write("\n".join(o))
print("ok", len(notes), tot_st)
