#!/usr/bin/env python3
"""The built-in AI's measurements (spec 22 §6, D-075) from the eval reports in
crates/cortex-core/tests/eval/builtin/results/.

    python3 scripts/builtin_report.py                 print the tables (Markdown) for docs/BUILTIN_AI.md
    python3 scripts/builtin_report.py --write-catalog copy the full runs' values into the catalogue

A full run is `results/<catalogue name>.json` (every case of the set); a screening run is
`results/screen-<name>.json` (the first 20 cases of each task). Only full runs go into the catalogue.
The decisions are the ones the eval tool wrote (thresholds of eval_builtin::F1_MIN); nothing here
decides anew.
"""
import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RES = os.path.join(ROOT, "crates", "cortex-core", "tests", "eval", "builtin", "results")
CAT = os.path.join(ROOT, "crates", "cortex-core", "assets", "models", "builtin_catalog.json")
TASKS = ["classify", "facts", "lessons", "prefs", "notes", "ask"]
LABEL = {"classify": "Sorting", "facts": "Facts", "lessons": "Lessons", "prefs": "Preferences and decisions",
         "notes": "Notes", "ask": "Ask"}


def pct(x):
    return "–" if x is None else f"{x * 100:.1f} %"


def f2(x):
    return "–" if x is None else f"{x:.3f}"


def load(name):
    p = os.path.join(RES, f"{name}.json")
    if not os.path.exists(p):
        return None
    with open(p, encoding="utf-8") as f:
        return json.load(f)


def answers(r):
    a = sum(c.get("answers", 0) for c in r["cases"])
    p = sum(c.get("parsed", 0) for c in r["cases"])
    return a, p


def table(name, r):
    b = r.get("bench") or {}
    a, p = answers(r)
    out = [f"**{name}** — {r['who']}, {r['date']}, {r['device']}; "
           f"benchmark: load {b.get('load_s', 0):.1f} s, prompt {b.get('tokens_in_per_s', 0):.0f} tokens/s, "
           f"output {b.get('tokens_out_per_s', 0):.1f} tokens/s = {b.get('words_per_s', 0):.1f} words/s; "
           f"helper beyond the model file (peak `phys_footprint`): {r.get('extra_mb') or 0:.0f} MB; "
           f"answers {a}, JSON {p}/{a}.",
           "",
           "| Task | Cases | F1 | JSON valid | Quotes stored ok | Raw quotes ok | s/case | Decision |",
           "|---|---|---|---|---|---|---|---|"]
    for t in TASKS:
        s = r["tasks"].get(t)
        if s is None:
            continue
        q = s.get("quality")
        out.append(f"| {t} | {s['cases']} | {f2(s.get('f1'))} | {pct(s.get('json_valid'))} | {pct(s.get('quote_fidelity'))} | "
                   f"{pct(s.get('raw_quote_share'))} | {s.get('s_per_case', 0):.1f} | {q or 'waiting'} ({s.get('note', '')}) |")
    return "\n".join(out)


def main():
    with open(CAT, encoding="utf-8") as f:
        cat = json.load(f)
    if "--write-catalog" in sys.argv:
        for e in cat["models"]:
            r = load(e["name"])
            if r is None:
                continue
            b = r.get("bench") or {}
            e["measured"] = {
                "device": "Apple M2 Pro, 16 GB (the owner's Mac, under its usual load)",
                "date": r["date"][:10],
                "words_per_s": round(b.get("words_per_s", 0), 1),
                "tokens_in_per_s": round(b.get("tokens_in_per_s", 0), 0),
                "tokens_out_per_s": round(b.get("tokens_out_per_s", 0), 1),
                "load_s": round(b.get("load_s", 0), 1),
                "extra_mb": round(r.get("extra_mb") or 0, 0),
                "tasks": {t: {k: (round(v, 4) if isinstance(v, float) else v) for k, v in s.items()}
                          for t, s in r["tasks"].items()},
            }
        with open(CAT, "w", encoding="utf-8") as f:
            json.dump(cat, f, indent=2, ensure_ascii=False)
            f.write("\n")
        print("catalogue updated")
        return
    for e in cat["models"]:
        for name in (e["name"], f"screen-{e['name']}"):
            r = load(name)
            if r is not None:
                print(table(name, r))
                print()
    for f in sorted(os.listdir(RES)):
        n = f[:-5]
        if f.endswith(".json") and n not in {m["name"] for m in cat["models"]} and n.removeprefix("screen-") not in {m["name"] for m in cat["models"]}:
            print(table(n, load(n)))
            print()


if __name__ == "__main__":
    main()
