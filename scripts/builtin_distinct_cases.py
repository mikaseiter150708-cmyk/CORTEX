#!/usr/bin/env python3
"""Spec 22 test 5 with distinct calls: build N classify cases that no other case repeats.

Each new case is 2-8 records drawn from the pool of all records in the fixed classify cases
(same language inside a case), renumbered r1..rk, each record keeping its own gold kinds. So every
call sends a different input, and the answers can still be scored against gold labels.

    python3 scripts/builtin_distinct_cases.py --n 1000 --seed 22 --out target/builtin-distinct
    builtin_eval ... --dir target/builtin-distinct --tasks classify
"""
import argparse
import json
import os
import random

HERE = os.path.dirname(os.path.abspath(__file__))
SRC = os.path.join(HERE, "..", "crates", "cortex-core", "tests", "eval", "builtin", "classify.jsonl")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--n", type=int, default=1000)
    ap.add_argument("--seed", type=int, default=22)
    ap.add_argument("--out", required=True)
    a = ap.parse_args()

    pool = {}
    for line in open(SRC, encoding="utf-8"):
        c = json.loads(line)
        for r in c["records"]:
            pool.setdefault(c["lang"], []).append((r, c["gold"]["kinds"][r["h"]]))

    rng = random.Random(a.seed)
    langs = sorted(pool)
    weights = [len(pool[l]) for l in langs]
    seen, out = set(), []
    while len(out) < a.n:
        lang = rng.choices(langs, weights)[0]
        k = rng.randint(2, 8)
        picks = rng.sample(range(len(pool[lang])), min(k, len(pool[lang])))
        key = (lang, tuple(picks))
        if key in seen:
            continue
        seen.add(key)
        recs, kinds = [], {}
        for i, p in enumerate(picks, 1):
            r, g = pool[lang][p]
            h = f"r{i}"
            recs.append({**r, "h": h})
            kinds[h] = g
        out.append({
            "gold": {"kinds": kinds},
            "id": f"classify-D{len(out) + 1:04d}",
            "lang": lang,
            "project": None,
            "records": recs,
            "task": "classify",
        })

    os.makedirs(a.out, exist_ok=True)
    with open(os.path.join(a.out, "classify.jsonl"), "w", encoding="utf-8") as f:
        for c in out:
            f.write(json.dumps(c, ensure_ascii=False, sort_keys=True) + "\n")
    print(f"{len(out)} distinct cases, {sum(len(c['records']) for c in out)} records -> {a.out}")


if __name__ == "__main__":
    main()
