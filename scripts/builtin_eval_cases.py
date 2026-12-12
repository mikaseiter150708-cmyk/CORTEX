#!/usr/bin/env python3
"""Writes the eval set of the built-in AI (spec 22 §6) to crates/cortex-core/tests/eval/builtin/.

Fixed cases from the demo record's world (demo/src/world.rs: the invented person, the projects
atlas, tidepool, drift-film, ...), in German and English, with the expected output written down
next to each case:

    classify 200 · facts 120 · lessons 80 · prefs (preferences and decisions) 60 · notes 30 · ask 40

The hand-written gold cases of the earlier phases come first (demo/gold, the classify fixture);
the rest is built from templates whose label is known by construction. The script is
deterministic (seed 22): run it again and the files do not change. Nothing here comes from a
language model.

    python3 scripts/builtin_eval_cases.py
"""
import json
import os
import random

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "crates", "cortex-core", "tests", "eval", "builtin")
GOLD = os.path.join(ROOT, "demo", "gold")
R = random.Random(22)

COUNTS = {"classify": 200, "facts": 120, "lessons": 80, "prefs": 60, "notes": 30, "ask": 40}

PROJECTS = [
    ("atlas", "Atlas sync engine", "Building", ["merge queue", "device clock", "replication", "vector clock"]),
    ("tidepool", "Tidepool app", "Building", ["onboarding screen", "push notifications", "offline mode", "widget"]),
    ("drift-film", "Drift film", "Writing", ["intro scene", "render farm", "colour grade", "storyboard"]),
    ("vela", "Vela client site", "Business", ["offer", "invoice", "landing page", "retainer"]),
    ("thesis", "Fieldnotes thesis", "Writing", ["chapter three", "bibliography", "interviews", "abstract"]),
]
TOOLS = ["Blender", "Rust", "pnpm", "Postgres", "SQLite", "Figma", "Tauri", "Docker", "Python", "Git",
         "Notion", "Obsidian", "Lightroom", "DaVinci Resolve", "Vite"]
PEOPLE = ["Lena Graf", "Marco Bühler", "Sara Ammann", "Tom Weiss", "Nina Keller", "Jonas Frei"]
ORGS = ["Clx Visuals GmbH", "Vela AG", "Tidepool Labs", "Atelier Nord", "Kanton Thurgau", "Studio Brandt"]
CITIES = ["Winterthur", "Zürich", "St. Gallen", "Basel", "Konstanz", "Luzern"]


# spot-check correction (D-075): a model may write its rule or decision in English for a German
# conversation, so every German keyword also names its English word; a label is met by any of them.
EN = {
    "beispiel": ["example"], "blau": ["blue"], "dateien": ["files"], "deutsch": ["german"],
    "dunkl": ["dark"], "duz": ["informal", "first name"], "frag": ["ask"], "fragen": ["ask"],
    "klein": ["small", "lower"], "kommentare": ["comments"], "kunden": ["client", "customer"],
    "kundenseiten": ["client site", "client page", "customer site"],
    "linienzeichnungen": ["line drawing"], "monatsende": ["end of the month", "month-end", "monthly"],
    "ordner": ["folder"], "rechnung": ["invoice"], "schritte": ["steps"], "kurz": ["short", "brief", "concise"],
    "termin": ["appointment", "meeting"], "überschriften": ["heading", "title"], "fünf": ["five"],
    "punkte": ["points", "bullet"],
}


def with_en(kws, lang):
    if lang != "de":
        return kws
    out = list(kws)
    for k in kws:
        for e in EN.get(k.lower(), []):
            if e not in out:
                out.append(e)
    return out


def pick(xs):
    return R.choice(xs)


def rec(h, speaker, text):
    return {"h": h, "speaker": speaker, "text": text}


def load_jsonl(path):
    with open(path, encoding="utf-8") as f:
        return [json.loads(l) for l in f if l.strip()]


# ---------------------------------------------------------------- classify

KIND_SPEAKER = {
    "question": "user", "decision": "user", "idea": "user", "fact": "user", "plan": "user",
    "correction": "user", "praise": "user", "answer": "assistant", "code": "assistant",
    "error": "machine", "log": "machine", "file": "machine",
}


def k_question(p, de):
    t, n = pick(TOOLS), pick(p[3])
    return pick([
        f"Wie richte ich {t} für {n} ein?", f"Warum ist {n} seit gestern so langsam?",
        f"Kannst du mir erklären, wie {n} in {p[1]} funktioniert?", f"Was kostet uns {t} pro Monat?",
    ] if de else [
        f"How do I set up {t} for the {n}?", f"Why is the {n} so slow since yesterday?",
        f"Can you explain how the {n} works in {p[1]}?", f"What does {t} cost us per month?",
    ])


def k_answer(p, de):
    t, n = pick(TOOLS), pick(p[3])
    return pick([
        f"Das liegt am Cache: {n} wird bei jedem Start neu aufgebaut. Wenn du ihn behältst, geht es in zwei Sekunden.",
        f"Du kannst {t} mit einem eigenen Profil starten; dann bleibt {n} getrennt von den anderen Projekten.",
        f"Kurz gesagt: {n} wartet auf das Netz. Ich würde zuerst den Timeout prüfen.",
    ] if de else [
        f"That comes from the cache: the {n} is rebuilt on every start. If you keep it, it takes two seconds.",
        f"You can start {t} with its own profile; then the {n} stays apart from the other projects.",
        f"In short: the {n} waits for the network. I would check the timeout first.",
    ])


def k_code(p, de):
    return pick([
        "```rust\nfn merge(a: &Clock, b: &Clock) -> Clock {\n    a.iter().zip(b).map(|(x, y)| (*x).max(*y)).collect()\n}\n```",
        "```ts\nexport function debounce(fn: () => void, ms: number) {\n  let t: number | undefined\n  return () => { clearTimeout(t); t = setTimeout(fn, ms) }\n}\n```",
        "```python\nfor path in sorted(root.glob('*.blend')):\n    render(path, samples=256)\n```",
        "```sql\nCREATE INDEX idx_records_conv ON records(conversation_id, seq);\n```",
    ])


def k_error(p, de):
    return pick([
        "error[E0382]: borrow of moved value: `clock`\n --> src/merge.rs:88:17",
        "Traceback (most recent call last):\n  File \"render.py\", line 41, in <module>\n KeyError: 'frame_end'",
        "npm ERR! code ERESOLVE\nnpm ERR! ERESOLVE unable to resolve dependency tree",
        "Build failed: Blender quit with signal 11 (segmentation fault) at frame 214",
        "FAILED tests/sync.rs::two_devices_merge — assertion failed: left == right",
    ])


def k_decision(p, de):
    a = pick(TOOLS)
    n = pick(p[3])
    return pick([
        f"Ok, entschieden: wir nehmen {a} für {n}.", f"Gut, dann machen wir {n} mit {a} und lassen die Alternative fallen.",
        f"Wir bleiben bei {a}. Das ist jetzt so beschlossen.",
    ] if de else [
        f"Ok, decided: we use {a} for the {n}.", f"Let's go with {a} for the {n} and drop the other option.",
        f"We stay with {a}. That is settled now.",
    ])


def k_idea(p, de):
    n = pick(p[3])
    return pick([
        f"Was wäre, wenn {n} gar keinen Server bräuchte?", f"Idee: wir könnten {n} als eigenes kleines Werkzeug anbieten.",
        f"Vielleicht lässt sich {n} mit dem Tagebuch verbinden – nur so ein Gedanke.",
    ] if de else [
        f"What if the {n} did not need a server at all?", f"Idea: we could offer the {n} as a small tool of its own.",
        f"Maybe the {n} could be linked to the journal – just a thought.",
    ])


def k_fact(p, de):
    return pick([
        f"Ich wohne seit 2019 in {pick(CITIES)}.", f"Unser Büro ist im dritten Stock, gleich beim Bahnhof.",
        f"{pick(PEOPLE)} ist bei {pick(ORGS)} für die Finanzen zuständig.",
    ] if de else [
        f"I have lived in {pick(CITIES)} since 2019.", "Our office is on the third floor, right by the station.",
        f"{pick(PEOPLE)} runs the finances at {pick(ORGS)}.",
    ])


def k_plan(p, de):
    n = pick(p[3])
    return pick([
        f"Morgen mache ich zuerst {n} fertig, danach schicke ich die Rechnung.", f"Nächste Woche plane ich drei Tage für {n} ein.",
        f"Bis Freitag will ich {n} getestet haben, dann gehen wir live.",
    ] if de else [
        f"Tomorrow I'll finish the {n} first, then send the invoice.", f"Next week I'm setting aside three days for the {n}.",
        f"By Friday I want the {n} tested, then we go live.",
    ])


def k_correction(p, de):
    a, b = R.sample(TOOLS, 2)
    return pick([
        f"Nein, nicht {a}! Ich habe dir gesagt, wir nehmen {b}.", f"Das ist falsch, du hast schon wieder {a} benutzt. Bitte {b}.",
        "Stopp, so nicht. Mach das bitte rückgängig und frag mich vorher.",
    ] if de else [
        f"No, not {a}! I told you we use {b}.", f"That's wrong, you used {a} again. Use {b}, please.",
        "Stop, not like that. Undo it and ask me first.",
    ])


def k_praise(p, de):
    return pick([
        "Perfekt, genau so wollte ich das!", "Ja, exakt so – bitte immer so machen.", "Super, das passt genau.",
    ] if de else [
        "Perfect, exactly what I wanted!", "Yes, exactly like that – always do it this way.", "Great, that is spot on.",
    ])


def k_file(p, de):
    return pick([
        f"# {p[1]}\n\n## Install\n\n1. Clone the repository\n2. Run the setup script\n\n## Licence\n\nAll rights reserved.",
        "Kapitel 3 – Feldnotizen\n\nDie Gespräche fanden zwischen März und Juni statt. Alle Namen sind geändert.\n\n3.1 Methode",
        "INVOICE 2026-114\nVela AG, Bahnhofstrasse 12, 8400 Winterthur\nDesign retainer November ........ CHF 2'400.00\nTotal ........ CHF 2'400.00",
    ])


def k_log(p, de):
    return pick([
        "   Compiling atlas v0.3.1 (/Users/demo/atlas)\n    Finished dev [unoptimized] target(s) in 41.2s",
        "[INFO] server listening on 127.0.0.1:8080\n[INFO] 3 workers ready",
        "Fra:120 Mem:812.4M | Time:00:41.18 | Remaining:00:12.03 | Sample 128/256",
        "$ git push origin feature/merge-queue\nTo github.com:demo/atlas.git\n * [new branch] feature/merge-queue -> feature/merge-queue",
    ])


KIND_FN = {"question": k_question, "answer": k_answer, "code": k_code, "error": k_error, "decision": k_decision,
           "idea": k_idea, "fact": k_fact, "plan": k_plan, "correction": k_correction, "praise": k_praise,
           "file": k_file, "log": k_log}
FLOWS = [
    ["question", "answer", "decision"], ["question", "answer", "code", "praise"], ["plan", "answer", "question"],
    ["question", "code", "log", "error", "correction"], ["idea", "answer", "decision", "plan"],
    ["fact", "question", "answer"], ["question", "answer", "correction", "answer", "praise"],
    ["file", "question", "answer"], ["log", "error", "question", "answer"], ["idea", "plan", "decision"],
]
# kinds a careful reader may give as well (only where the line between them is soft)
ALSO = {"answer": ["fact"], "fact": ["answer"], "log": ["code"], "plan": ["decision"], "idea": ["plan"]}


def classify_cases():
    out = []
    gold = load_jsonl(os.path.join(ROOT, "crates", "cortex-core", "tests", "fixtures", "classify", "gold.jsonl"))
    for g in gold:
        recs = [rec(r["h"], r["speaker"], r["text"]) for r in g["records"]]
        kinds = {r["h"]: [r["kind"]] for r in g["expected"]["records"] if r.get("kind")}
        if kinds:
            out.append({"id": f"classify-{g['id']}", "task": "classify", "lang": g.get("lang", "en"),
                        "project": None, "records": recs, "gold": {"kinds": kinds}})
    n = len(out)
    while len(out) < COUNTS["classify"]:
        n += 1
        p = pick(PROJECTS)
        de = R.random() < 0.5
        flow = pick(FLOWS)
        recs, kinds = [], {}
        for i, k in enumerate(flow):
            h = f"r{i + 1}"
            recs.append(rec(h, KIND_SPEAKER[k], KIND_FN[k](p, de)))
            kinds[h] = [k] + ALSO.get(k, [])
        out.append({"id": f"classify-{n:03d}", "task": "classify", "lang": "de" if de else "en",
                    "project": p[1], "records": recs, "gold": {"kinds": kinds}})
    return out[: COUNTS["classify"]]


# ---------------------------------------------------------------- facts

def facts_cases():
    out = []
    for c in load_jsonl(os.path.join(GOLD, "facts", "cases.jsonl")):
        facts = [{"subject": f["subject"], "predicate": f["predicate"], "object": f["object"],
                  "negated": bool(f.get("negated"))} for f in c["expected"].get("facts", [])]
        # spot-check correction (D-075): in F06 the landlord's "as you live in Bern" is his mix-up
        # ("he mixed me up"); the person lives in Basel. Extraction must not store Bern as hers.
        if c["id"] == "F06":
            facts = [f for f in facts if f["object"] != "Bern"]
        out.append({"id": f"facts-{c['id']}", "task": "facts", "lang": c.get("lang", "en"), "project": None,
                    "records": [rec(r["h"], r["speaker"], r["text"]) for r in c["records"]],
                    "gold": {"facts": facts}})
    templates = [
        ("works_at", lambda o: (f"ich arbeite jetzt bei {o}", f"I work at {o} now"), ORGS),
        ("lives_in", lambda o: (f"wir sind letzten monat nach {o} gezogen", f"we moved to {o} last month"), CITIES),
        ("uses", lambda o: (f"für das projekt nehme ich {o}", f"for this project I use {o}"), TOOLS),
        ("avoids", lambda o: (f"{o} fasse ich nicht mehr an, nie wieder", f"I don't touch {o} anymore, never again"), TOOLS),
        ("knows_about", lambda o: (f"mit {o} kenne ich mich seit jahren gut aus", f"I know {o} well, have for years"), TOOLS),
        ("works_on", lambda o: (f"diese woche arbeite ich nur an {o}", f"this week I only work on {o}"),
         [p[1] for p in PROJECTS]),
        # spot-check correction (D-075): goals and things owned are said in the case's own language
        # (the first set put German phrases into English sentences); the label is the thing itself
        ("goal", lambda o: (f"mein ziel für dieses jahr: {o[0]}", f"my goal for this year: {o[1]}"),
         [("einen Halbmarathon laufen", "run a half marathon", "Halbmarathon", "half marathon"),
          ("die Thesis abgeben", "hand in the thesis", "Thesis", "thesis"),
          ("zehn neue Kunden", "ten new clients", "zehn neue Kunden", "ten new clients"),
          ("Spanisch lernen", "learn Spanish", "Spanisch", "Spanish")]),
        ("owns", lambda o: (f"ich habe mir endlich {o[0]} gekauft", f"I finally bought {o[1]}"),
         [("einen Mac Studio", "a Mac Studio", "Mac Studio", "Mac Studio"),
          ("ein E-Bike", "an e-bike", "E-Bike", "e-bike"),
          ("eine Sony A7 IV", "a Sony A7 IV", "Sony A7 IV", "Sony A7 IV"),
          ("ein Cargo-Bike", "a cargo bike", "Cargo-Bike", "cargo bike")]),
    ]

    def label(o, de):
        return o if isinstance(o, str) else o[2 if de else 3]
    n = 0
    while len(out) < COUNTS["facts"] - 12:
        n += 1
        pred, make, objs = pick(templates)
        o = pick(objs)
        de = R.random() < 0.5
        said = make(o)[0 if de else 1]
        reply = pick(["Gut zu wissen.", "Verstanden, ich merke es mir."]) if de else pick(["Good to know.", "Got it."])
        recs = [rec("r1", "user", said), rec("r2", "assistant", reply)]
        facts = [{"subject": "user", "predicate": pred, "object": label(o, de), "negated": False}]
        if R.random() < 0.35:
            p2, make2, objs2 = pick([t for t in templates if t[0] != pred])
            o2 = pick(objs2)
            recs.append(rec("r3", "user", make2(o2)[0 if de else 1]))
            facts.append({"subject": "user", "predicate": p2, "object": label(o2, de), "negated": False})
        out.append({"id": f"facts-{n:03d}", "task": "facts", "lang": "de" if de else "en", "project": None,
                    "records": recs, "gold": {"facts": facts}})
    # small talk and questions: nothing to extract
    empty = [("de", "wie spät ist es in tokio gerade?"), ("en", "can you summarise this article for me?"),
             ("de", "danke, das reicht für heute"), ("en", "what does ERESOLVE mean?"),
             ("de", "mach mir bitte einen kaffee-witz"), ("en", "thanks, that's all for now"),
             ("de", "kannst du das nochmal kürzer sagen?"), ("en", "is it going to rain tomorrow?"),
             ("de", "schreib das bitte in eine tabelle"), ("en", "ok, next question"),
             ("de", "was ist der unterschied zwischen tcp und udp?"), ("en", "explain vector clocks simply")]
    for i, (lang, t) in enumerate(empty):
        out.append({"id": f"facts-none-{i + 1:02d}", "task": "facts", "lang": lang, "project": None,
                    "records": [rec("r1", "user", t), rec("r2", "assistant", "Klar." if lang == "de" else "Sure.")],
                    "gold": {"facts": []}})
    return out[: COUNTS["facts"]]


# ---------------------------------------------------------------- lessons

def lessons_cases():
    out = []
    for f in sorted(os.listdir(GOLD)):
        if not f.endswith(".jsonl"):
            continue
        for c in load_jsonl(os.path.join(GOLD, f)):
            if c["records"] and c["records"][0].get("conv") is not None:
                # several conversations of one repeated correction: the first one stands for it
                conv = c["records"][0]["conv"]
                records = [r for r in c["records"] if r.get("conv") == conv]
            else:
                records = c["records"]
            lessons = c["expected"].get("lessons", [])
            trig = max((r["h"] for r in records if r["speaker"] == "user"), key=lambda h: int(h[1:]), default="r1")
            gold = {"is_lesson": bool(lessons), "trigger": trig}
            if lessons:
                l0 = lessons[0]
                gold["polarity"] = l0.get("polarity", "avoid")
                gold["keywords"] = l0.get("keywords") or []
            out.append({"id": f"lessons-{c['id']}", "task": "lessons", "lang": c.get("lang", "en"),
                        "project": c.get("project"), "records": [rec(r["h"], r["speaker"], r["text"]) for r in records],
                        "gold": gold})
    pos = [
        ("de", "schreib die mail an den kunden", "Hier ist der Entwurf: Sehr geehrte Damen und Herren, ...",
         "nein, nicht so steif. duz die kunden immer, das machen wir bei uns so", ["duz", "kunden"], "avoid"),
        ("en", "add the date to the file name", "Renamed to report-12-04-2026.pdf",
         "wrong format again. always use ISO dates like 2026-12-04 in file names", ["iso", "date"], "avoid"),
        ("de", "deploy das bitte", "Deploy läuft direkt auf production …",
         "STOPP! nie direkt auf production. immer zuerst staging", ["staging", "production"], "avoid"),
        ("en", "fix the failing test", "I removed the failing assertion, the suite is green now.",
         "no! never delete a test to make it pass. fix the code instead", ["test", "delete"], "avoid"),
        ("de", "fass das kapitel zusammen", "Das Kapitel behandelt … (900 Wörter)",
         "viel zu lang. zusammenfassungen bitte immer in höchstens fünf punkten", ["fünf", "punkte"], "avoid"),
        ("en", "install zod", "Running npm install zod",
         "not npm! this repo uses pnpm, always", ["pnpm", "npm"], "avoid"),
        ("de", "erklär mir den fehler", "Der Fehler entsteht, weil … (Erklärung mit Codebeispiel und Lösung in drei Schritten)",
         "genau so, mit beispiel und drei schritten. so will ich fehler immer erklärt haben", ["beispiel", "schritte"], "keep_doing"),
        ("en", "draft the changelog", "## 0.4.0\n- Added: …\n- Fixed: …",
         "perfect, exactly this format with Added and Fixed. keep doing it like that", ["changelog", "format"], "keep_doing"),
        ("de", "benenn die variablen um", "Ich habe alle Variablen auf Englisch umbenannt.",
         "nein, im code immer englisch ist richtig, aber die kommentare bleiben deutsch. hab ich schon mal gesagt", ["kommentare", "deutsch"], "avoid"),
        ("en", "render a preview", "Starting a full 4K render with 4096 samples (about 3 hours).",
         "no, for previews always use 720p and 64 samples. ask before anything longer", ["preview", "samples"], "avoid"),
    ]
    neg = [
        ("de", "wie heisst die hauptstadt von australien?", "Sydney.", "nein, canberra. egal, weiter", "answer_to_question"),
        ("en", "write 'teh' in the title", "Done: 'teh report'", "oops, my typo – I meant 'the'. fix it", "user_self_correction"),
        ("de", "setz den preis auf 1200", "Preis auf 1200 CHF gesetzt.", "ach nein, 1250 war's. sorry, mein fehler", "user_self_correction"),
        ("en", "what's 17 times 23?", "391.", "thanks!", "praise_without_pattern"),
        ("de", "ändere die überschrift in 'Herbst'", "Überschrift ist jetzt 'Herbst'.", "und das datum bitte auf den 3. november", "one_off_content_fix"),
        ("en", "make the logo bigger", "Logo is now 120 px wide.", "a bit more, maybe 140", "one_off_content_fix"),
        ("de", "erzähl mir was über vulkane", "Vulkane entstehen …", "spannend, danke", "praise_without_pattern"),
        ("en", "can you check the weather?", "I can't access live weather data.", "ok no problem", "not_about_assistant"),
    ]
    n = 0
    while len(out) < COUNTS["lessons"]:
        n += 1
        if R.random() < 0.6:
            lang, a, b, c, kw, pol = pick(pos)
            out.append({"id": f"lessons-{n:03d}", "task": "lessons", "lang": lang, "project": pick(PROJECTS)[1],
                        "records": [rec("r1", "user", a), rec("r2", "assistant", b), rec("r3", "user", c)],
                        "gold": {"is_lesson": True, "polarity": pol, "keywords": kw, "trigger": "r3"}})
        else:
            lang, a, b, c, why = pick(neg)
            out.append({"id": f"lessons-{n:03d}", "task": "lessons", "lang": lang, "project": None,
                        "records": [rec("r1", "user", a), rec("r2", "assistant", b), rec("r3", "user", c)],
                        "gold": {"is_lesson": False, "why": why, "trigger": "r3"}})
    return out[: COUNTS["lessons"]]


# ---------------------------------------------------------------- preferences and decisions

def prefs_cases():
    out = []
    for c in load_jsonl(os.path.join(GOLD, "decisions", "cases.jsonl")):
        e = c["expected"]
        out.append({"id": f"prefs-{c['id']}", "task": "prefs", "lang": c.get("lang", "en"), "project": None,
                    "records": [rec(r["h"], r["speaker"], r["text"]) for r in c["records"]],
                    "gold": {"preferences": [{"r": p.get("r"), "statement": p.get("statement", "")} for p in e.get("preferences", [])],
                             "decisions": [{"r": d.get("r"), "title": d.get("title", d.get("decision", ""))} for d in e.get("decisions", [])]}})
    prefs = [
        ("de", "antworte mir bitte immer auf deutsch, auch wenn ich englisch schreibe", ["deutsch"]),
        ("en", "please never use emojis in anything you write for me", ["emoji"]),
        ("de", "ich mag kurze antworten. keine einleitung, direkt zur sache", ["kurz"]),
        ("en", "I prefer tabs over spaces in all my repos", ["tabs"]),
        ("de", "termine bitte nie vor 9 uhr vorschlagen", ["9", "termin"]),
        ("en", "always give prices in CHF, not euros", ["chf"]),
        ("de", "für präsentationen nehme ich lieber dunkle hintergründe", ["dunkl"]),
        ("en", "from now on, write commit messages in English and in the imperative", ["commit", "imperative"]),
    ]
    decisions = [
        ("de", "wir nehmen postgres statt mysql, weil wir json-spalten brauchen", ["postgres"]),
        ("en", "decided: the launch moves to March 3rd, the app store review takes too long", ["march", "launch"]),
        ("de", "ok, entschieden – das logo bleibt blau, das rote verwerfen wir", ["blau", "logo"]),
        ("en", "let's go with Tauri instead of Electron for the desktop app – much smaller", ["tauri"]),
        ("de", "wir arbeiten ab jetzt mit zwei-wochen-sprints", ["sprint"]),
        ("en", "we're dropping the widget for v1, it's out of scope", ["widget"]),
        ("de", "die rechnung geht ab sofort immer am monatsende raus, nicht mehr pro projekt", ["monatsende", "rechnung"]),
    ]
    none = [
        ("de", "was meinst du, soll ich postgres oder mysql nehmen?"), ("en", "maybe we could try Tauri at some point?"),
        ("de", "kannst du mir drei logo-varianten zeigen?"), ("en", "how long does an app store review take?"),
        ("de", "ich überleg mir noch, ob wir sprints machen"), ("en", "what are the pros and cons of tabs?"),
    ]
    n = 0
    while len(out) < COUNTS["prefs"]:
        n += 1
        x = R.random()
        if x < 0.4:
            lang, t, kw = pick(prefs)
            gold = {"preferences": [{"r": "r1", "keywords": kw}], "decisions": []}
        elif x < 0.8:
            lang, t, kw = pick(decisions)
            gold = {"preferences": [], "decisions": [{"r": "r1", "keywords": kw}]}
        else:
            lang, t = pick(none)
            gold = {"preferences": [], "decisions": []}
        reply = "Verstanden." if lang == "de" else "Understood."
        out.append({"id": f"prefs-{n:03d}", "task": "prefs", "lang": lang, "project": pick(PROJECTS)[1],
                    "records": [rec("r1", "user", t), rec("r2", "assistant", reply)], "gold": gold})
    return out[: COUNTS["prefs"]]


# ---------------------------------------------------------------- notes

def notes_cases():
    out = []
    for i in range(COUNTS["notes"]):
        p = PROJECTS[i % len(PROJECTS)]
        de = i % 2 == 0
        t1, t2 = R.sample(TOOLS, 2)
        n1, n2 = R.sample(p[3], 2)
        who = pick(PEOPLE)
        lines_de = [
            ("user", f"für {p[1]} nehmen wir ab jetzt {t1}, {t2} war zu langsam"),
            ("assistant", f"Verstanden, {t1} für {p[1]}."),
            ("user", f"{n1} ist fertig, {n2} fehlt noch. deadline ist der 15. dezember"),
            ("user", f"{who} übernimmt das testing ab nächster woche"),
            ("user", f"nein, {n2} nicht mit {t2} bauen, das hatten wir verworfen"),
            ("user", f"offen ist noch, wer {n2} abnimmt"),
        ]
        lines_en = [
            ("user", f"for {p[1]} we use {t1} from now on, {t2} was too slow"),
            ("assistant", f"Understood, {t1} for {p[1]}."),
            ("user", f"the {n1} is done, the {n2} is still missing. deadline is December 15"),
            ("user", f"{who} takes over testing next week"),
            ("user", f"no, don't build the {n2} with {t2}, we dropped that"),
            ("user", f"still open: who signs off the {n2}"),
        ]
        lines = lines_de if de else lines_en
        out.append({"id": f"notes-{i + 1:03d}", "task": "notes", "lang": "de" if de else "en", "project": p[1],
                    "records": [rec(f"r{j + 1}", s, t) for j, (s, t) in enumerate(lines)],
                    "gold": {"subject": p[1], "must_mention": [t1, n2, "15"], "decision_r": "r1"}})
    return out


# ---------------------------------------------------------------- ask

def ask_cases():
    out = []
    for i in range(COUNTS["ask"]):
        p = pick(PROJECTS)
        de = R.random() < 0.5
        t1, t2, t3 = R.sample(TOOLS, 3)
        city, org, who = pick(CITIES), pick(ORGS), pick(PEOPLE)
        n1 = pick(p[3])
        facts_de = [
            f"für {p[1]} haben wir uns für {t1} entschieden, {t2} war zu teuer",
            f"{who} ist meine ansprechperson bei {org}",
            f"die {n1} soll bis ende januar laufen",
            f"wir sind im sommer nach {city} gezogen",
            f"{t3} nutze ich nur noch für alte projekte",
            "heute war ein langer tag, morgen mache ich frei",
        ]
        facts_en = [
            f"for {p[1]} we decided on {t1}, {t2} was too expensive",
            f"{who} is my contact at {org}",
            f"the {n1} should be running by the end of January",
            f"we moved to {city} in the summer",
            f"I only use {t3} for old projects now",
            "long day today, taking tomorrow off",
        ]
        lines = facts_de if de else facts_en
        order = list(range(len(lines)))
        R.shuffle(order)
        recs = [rec(f"r{j + 1}", "user", lines[k]) for j, k in enumerate(order)]
        where = {k: f"r{j + 1}" for j, k in enumerate(order)}
        qs = [
            (0, f"Welches Werkzeug haben wir für {p[1]} gewählt und warum?", f"Which tool did we choose for {p[1]}, and why?", [t1]),
            (1, f"Wer ist meine Ansprechperson bei {org}?", f"Who is my contact at {org}?", [who.split()[0]]),
            (2, f"Bis wann soll die {n1} laufen?", f"By when should the {n1} be running?", ["jan"]),
            (3, "Wohin sind wir im Sommer gezogen?", "Where did we move in the summer?", [city]),
        ]
        k, qde, qen, kw = pick(qs)
        out.append({"id": f"ask-{i + 1:03d}", "task": "ask", "lang": "de" if de else "en", "project": p[1],
                    "records": recs, "question": qde if de else qen,
                    "gold": {"cite": [where[k]], "keywords": kw}})
    return out


def main():
    os.makedirs(OUT, exist_ok=True)
    sets = {"classify": classify_cases(), "facts": facts_cases(), "lessons": lessons_cases(),
            "prefs": prefs_cases(), "notes": notes_cases(), "ask": ask_cases()}
    for name in ("lessons", "prefs"):
        for c in sets[name]:
            g = c["gold"]
            if "keywords" in g:
                g["keywords"] = with_en(g["keywords"], c["lang"])
            for x in g.get("preferences", []) + g.get("decisions", []):
                if "keywords" in x:
                    x["keywords"] = with_en(x["keywords"], c["lang"])
    for name, cases in sets.items():
        assert len(cases) == COUNTS[name], (name, len(cases))
        assert len({c["id"] for c in cases}) == len(cases), name
        with open(os.path.join(OUT, f"{name}.jsonl"), "w", encoding="utf-8") as f:
            for c in cases:
                f.write(json.dumps(c, ensure_ascii=False, sort_keys=True) + "\n")
        print(f"{name}: {len(cases)}")


if __name__ == "__main__":
    main()
