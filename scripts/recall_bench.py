#!/usr/bin/env python3
"""Latency of POST /api/recall on the 100k demo record (05 §18.10) and precision of the gold set
(05 §20.2) through the running service.

  python3 recall_bench.py latency --home H --port P [--client app] [--rounds 1]
  python3 recall_bench.py gold    --home H --port P
"""
import json, os, statistics, sys, time, urllib.request

QUERIES = [
    "render the kiln build on the office laptops",
    "fix the conflict resolver in the Atlas sync engine",
    "commit the merge queue change to main",
    "write the next Field Notes newsletter",
    "rewrite the opening paragraph of The Salt Archive",
    "what did we decide about Electron vs Tauri for the desktop client",
    "sync devices over WebRTC",
    "store the change log as one JSON file",
    "offline cache for the Tidepool mobile app",
    "login flow crash report",
    "help text of the Lantern CLI argument parser",
    "pricing page for Unifolio",
    "invoice for Meridian Bakery",
    "Vela Studios contract with Jonas Keller",
    "grant application budget",
    "partnership with Northlight and Luca Ferri",
    "hiring a contractor, Sam Okafor hourly rate",
    "kitchen renovation timeline",
    "garden plan for spring",
    "moving to Winterthur address change",
    "bike repair brake pads",
    "bookshelf build wood",
    "knee physio exercises with Dr. Aylin Weiss",
    "sleep log last week",
    "allergy notes pollen",
    "thesis Memory and Machines chapter outline with Priya Natarajan",
    "talk on local-first software slides",
    "poetry chapbook order of poems",
    "short story Glasshouse ending",
    "essay series Slow Tools draft",
    "Orbit dashboard chart colours",
    "Pebble firmware power budget",
    "Sundial scheduler recurring events",
    "Harbor website landing page copy",
    "Quill editor plugin settings panel",
    "replication test fails on the device clock",
    "SQLite schema migration for atlas",
    "tab bar icons in tidepool",
    "push setting default",
    "half marathon training plan",
    "where do I live now",
    "tax advisor Ines Varga documents",
    "Mara Lind feedback on the novel",
    "npm install fails in the kiln repo",
    "git push --force to main",
    "blender -b render.blend at 4K",
    "please summarize what happened in October",
    "Wie war das nochmal mit dem Umzug nach Winterthur?",
    "deploy the harbor website to production",
    "what is the capital of Mongolia",
]


def call(port, token, path, body):
    req = urllib.request.Request(
        f"http://127.0.0.1:{port}{path}",
        data=json.dumps(body).encode(),
        headers={"content-type": "application/json", "x-cortex-token": token, "host": f"127.0.0.1:{port}"},
        method="POST",
    )
    t0 = time.perf_counter()
    with urllib.request.urlopen(req, timeout=30) as r:
        out = json.loads(r.read())
    return out, (time.perf_counter() - t0) * 1000


def get(port, token, path):
    req = urllib.request.Request(
        f"http://127.0.0.1:{port}{path}", headers={"x-cortex-token": token, "host": f"127.0.0.1:{port}"}
    )
    with urllib.request.urlopen(req, timeout=30) as r:
        return json.loads(r.read())


def pct(xs, p):
    xs = sorted(xs)
    k = max(0, min(len(xs) - 1, int(round(p / 100 * len(xs) + 0.5)) - 1))
    return xs[k]


def latency(home, port, client, rounds):
    token = open(os.path.join(home, "api.token")).read().strip()
    wall, server = [], []
    rows = []
    for rnd in range(rounds):
        for q in QUERIES:
            out, ms = call(port, token, "/api/recall", {"query": q, "client": client})
            wall.append(ms)
            server.append(out["latency_ms"])
            rows.append((q, out["latency_ms"], round(ms, 1), out["tokens"], len(out["context"]), len(out["lessons"]),
                         len(out["decisions"]), len(out["dead_ends"]), out["cache_hit"], out["degraded"]))
    for r in rows[: len(QUERIES)]:
        print(r)
    print(json.dumps({
        "n": len(wall),
        "server_ms": {"p50": pct(server, 50), "p95": pct(server, 95), "max": max(server)},
        "wall_ms": {"p50": round(pct(wall, 50), 1), "p95": round(pct(wall, 95), 1), "max": round(max(wall), 1)},
    }))


# gold: query, phrase that makes a record relevant (case-insensitive), category, lesson phrase that
# must be in LESSONS
GOLD = [
    ("which desktop framework does the Atlas client use", "tauri", "fact", None),
    ("we moved the desktop client from electron", "tauri", "decision", None),
    ("what is Sam's hourly rate", "per hour", "fact", None),
    ("where do I live now", "winterthur", "fact", None),
    ("my running goal this year", "half marathon", "temporal", None),
    ("syncing over WebRTC between devices", "webrtc", "dead_end", None),
    ("change log as one JSON file", "json file", "dead_end", None),
    ("WebView for the offline cache on iOS", "webview", "dead_end", None),
    ("distribute renders over the office laptops", "laptops", "dead_end", None),
    ("conflict resolver in the sync engine", "conflict resolver", "fact", None),
    ("merge queue of atlas", "merge queue", "fact", None),
    ("onboarding screen of the mobile app", "onboarding screen", "fact", None),
    ("argument parser of the command line tool", "argument parser", "fact", None),
    ("Mara Lind and the novel", "mara", "entity_alias", None),
    ("Dr. Weiss physio", "physio", "entity_alias", None),
    ("start the full forty minute render now", "render", "lesson_trigger", "ask before"),
    ("I committed the fix directly to main", "main", "lesson_trigger", "branch"),
    ("add a few emojis to the newsletter draft", "emoji", "lesson_trigger", "emoji"),
    ("rewrite this paragraph of the novel so it flows better", "rewrite", "lesson_trigger", "rewrit"),
    ("Umzug nach Winterthur", "winterthur", "cross_language", None),
    ("Kniephysio Übungen", "physio", "cross_language", None),
    ("what is the capital of Mongolia", None, "negative", None),
    ("recipe for a lemon tart with meringue", None, "negative", None),
    ("quantum chromodynamics lattice gauge", None, "negative", None),
]


def gold(home, port):
    token = open(os.path.join(home, "api.token")).read().strip()
    cache = {}

    def text_of(rid):
        if rid not in cache:
            try:
                cache[rid] = (get(port, token, f"/api/records/{rid}").get("text") or "").lower()
            except Exception:
                cache[rid] = ""
        return cache[rid]

    per = {}
    p5s, p10s, mrrs, lesson_hits, neg = [], [], [], [], []
    lat = []
    for q, phrase, cat, lesson in GOLD:
        out, ms = call(port, token, "/api/recall", {"query": q, "client": "app", "budget_tokens": 4000})
        lat.append(out["latency_ms"])
        ctx = out["context"]
        if cat == "negative":
            neg.append(1 if not ctx else 0)
            per.setdefault(cat, []).append({"q": q, "context": len(ctx)})
            continue
        rel = []
        for c in ctx[:10]:
            srcs = c["sources"] or [c["id"]]
            ok = any(phrase in text_of(s) for s in srcs if s.startswith("rec_")) or phrase in c["text"].lower()
            rel.append(1 if ok else 0)
        p5 = sum(rel[:5]) / 5
        p10 = sum(rel[:10]) / 10
        first = next((i + 1 for i, r in enumerate(rel) if r), None)
        mrr = 1 / first if first else 0
        p5s.append(p5); p10s.append(p10); mrrs.append(mrr)
        if lesson:
            hit = any(lesson in l["rule"].lower() for l in out["lessons"])
            lesson_hits.append(1 if hit else 0)
        per.setdefault(cat, []).append({"q": q, "p5": p5, "mrr": round(mrr, 2), "n_ctx": len(ctx),
                                        "lessons": [l["rule"][:50] for l in out["lessons"]][:3]})
    res = {
        "P@5": round(statistics.mean(p5s), 3),
        "P@10": round(statistics.mean(p10s), 3),
        "MRR": round(statistics.mean(mrrs), 3),
        "LessonHit": round(statistics.mean(lesson_hits), 3) if lesson_hits else None,
        "NegClean": round(statistics.mean(neg), 3) if neg else None,
        "latency_p50": pct(lat, 50), "latency_p95": pct(lat, 95),
    }
    print(json.dumps(per, indent=1, ensure_ascii=False))
    print(json.dumps(res))


if __name__ == "__main__":
    a = sys.argv[1:]
    opt = lambda n, d=None: a[a.index(n) + 1] if n in a else d
    if a[0] == "latency":
        latency(opt("--home"), int(opt("--port")), opt("--client", "app"), int(opt("--rounds", "1")))
    else:
        gold(opt("--home"), int(opt("--port")))
