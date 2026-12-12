# 13 – Council: mehrere KIs zusammen, sichtbar gemacht

> Nachtrag nach einer weiteren Referenz (Visualisierungen eines Multi-Agenten-Systems: Aufgaben-Zerlegung in Spalten, Agenten-Netz mit Lichtpulsen, Kandidaten-Fäden, Hypothesen-Baum, Modell-Vergleich). Daraus wird eine echte Funktion: **Council** – CORTEX schickt eine schwierige Frage mit demselben Gedächtnis-Kontext an mehrere KIs, lässt sie sich gegenseitig prüfen, setzt die beste Antwort zusammen und lernt, welches Modell für welche Art Aufgabe am besten ist. Plus die dazugehörigen Ansichten. Gehört in Phase 6 (Council-Kern, Constellation, Pipeline) und Phase 8 (Lab-Ansichten, Scoreboard). Verweise: Recall `05_gedaechtnis_recall.md`, MCP/Proxy `07_mcp_cli_proxy_technik.md`, Design `08_design_bildschirme.md`, Partikel/Animation `09_visualisierung_animation.md`, Budget/Daten `03_datenmodell.md`.

## 1. Funktion: Council

### 1.1 Ablauf einer Council-Anfrage

| Stufe | Was passiert | Sichtbar in der Pipeline als |
|---|---|---|
| **ARRIVE** | Frage kommt rein (Ask-Feld, `⌘J`, MCP-Tool `council`, CLI `cortex council "…"`) | Karte mit Frage, Zeit, Herkunft |
| **RECALL** | Ein Recall (wie §6 der Kurzfassung) erzeugt **einen** gemeinsamen Kontext für alle Modelle | Liste der verwendeten Einträge |
| **DECOMPOSE** | Ein Planer-Modell zerlegt komplexe Fragen in 2–7 Teilfragen (einfache Fragen werden nicht zerlegt) | Teilfragen als Zeilen |
| **SOLVE** | Jede Teilfrage geht parallel an N Modelle (Standard 3, wählbar 2–5; z. B. Claude, GPT, Gemini, lokales Modell) | je Modell eine Spalte mit Streaming-Text |
| **VERIFY** | Jedes Modell prüft die Antworten der anderen (Kreuzprüfung) nach festen Kriterien: Widerspruch zur Akte, Widerspruch zu Lessons/Decisions/Dead Ends, Belegbarkeit, innere Logik, Rechenfehler (Rechnungen werden zusätzlich lokal nachgerechnet, wo möglich) | Prüf-Häkchen / Kreuze pro Zelle |
| **COMPOSE** | Ein Zusammensetzer erstellt die Endantwort aus den bestätigten Teilen, jeder Satz mit Herkunft (welches Modell, welche Belege) | finale Antwort |
| **ANSWER** | Antwort an den Menschen bzw. Agenten, mit „agreed by 3/3“ oder „disputed“-Markierungen | Status-Zeile |
| **LEARN** | Feedback (👍/👎 oder Korrektur), Kreuzprüf-Ergebnis und spätere Outcomes fliessen in den **Modell-Score pro Aufgabenart** | Score-Update |

Kopfzeile der Pipeline, Mono, Versalien, z. B.:
`COUNCIL · CALL 7E1A · FROM CLAUDE CODE · 5 STREAMS · 3 MODELS · 4 KEPT · 2 DECLINED · 41 S · $0.18`

### 1.2 Regeln

- **Budget zuerst:** Vor jedem Council wird geschätzt (Tokens × Modelle × Stufen); über der Grenze aus dem Budget-Wächter fragt CORTEX nach. Standard-Obergrenze pro Council: 0,50 USD, einstellbar.
- **Gleicher Kontext für alle:** Jedes Modell bekommt denselben Recall-Block; Unterschiede in den Antworten kommen nur vom Modell.
- **Datenschutz:** Es gelten die Space-Regeln pro Anbieter (`local_only`-Spaces gehen nur an lokale Modelle; fehlt eins, wird die Teilfrage ohne diese Inhalte gelöst und das sichtbar gesagt).
- **Keine Fake-Einigkeit:** Sind sich die Modelle uneinig, zeigt die Antwort die Positionen nebeneinander statt einer geglätteten Mitte.
- **Abbruch jederzeit**, bereits bezahlte Teile werden angezeigt.

### 1.3 Modell-Router (lernt mit)

- Aufgabenarten (automatisch klassifiziert): `code`, `debugging`, `writing`, `research`, `math`, `planning`, `design_critique`, `data`, `personal`, `other`.
- Pro Modell × Aufgabenart ein Score (Bayes-Mittel aus Kreuzprüf-Siegen, Mensch-Feedback, Lesson-Verletzungen, späteren Outcomes) mit Anzahl der Beobachtungen.
- **Router-Modus** (optional, Schalter): Für normale Fragen (nicht Council) wählt CORTEX automatisch das Modell mit dem besten Score für die erkannte Aufgabenart; im Proxy (§8 der Kurzfassung) als Vorschlag oder automatisch, je Einstellung.
- Ehrlich: unter 20 Beobachtungen pro Zelle zeigt der Score „too few“ und der Router wählt nicht danach.

### 1.4 Schnittstellen

- MCP-Tool `council(question, models?, max_cost_usd?, decompose?)` → Endantwort, Teilantworten, Prüf-Ergebnisse, Kosten.
- MCP-Tool `best_model(task_kind)` → Modell, Score, Beobachtungen.
- CLI `cortex council "…" [--models claude,gpt,gemini] [--max-cost 0.5] [--json]`.

## 2. Ansichten

### 2.1 Constellation (Agenten-Netz) – live

- Mitte: der **CORTEX-Kern** (kleines leuchtendes Logo-Symbol in einem weichen Partikel-Halo).
- Rundherum, frei im Raum verteilt, alle **verbundenen Agenten und Clients** als kleine Kreise mit Label in Versalien-Mono: `CLAUDE CODE · AGENT 3`, `CHATGPT · PROXY`, `GEMINI · CLI`, `CURSOR`, `CORTEX · COUNCIL`; inaktive gedimmt mit hohlem Kreis, aktive hell mit vollem Punkt.
- Jeder MCP-/Proxy-Aufruf = eine dünne, gebogene Linie vom Agenten zum Kern, auf der ein **Lichtpunkt** entlangläuft (hin = Anfrage, zurück = Antwort, Laufzeit = echte Latenz, verlangsamt auf min. 600 ms sichtbar).
- Labels an der Linie: `CALL 7E1A · 0 / 17` (Teilschritte), am Kern `SERVING · 4 CALLS OPEN`, Zähler `CERTIFIED · 310` (= heute ausgelieferte Antworten mit Belegen).
- Unten links Mini-Linien-Diagramm `COST TO CLOSE · COST TO CHECK · PER PROCESS` (Kosten der Antwort vs. Kosten der Prüfung, letzte 30 Tage).
- Phase 11 (Marktplatz): zusätzliche Knoten-Typen für Licensees/Labore (`LAB · ROBOT 2`, `CLINIC · TRIAL 6`) in anderer Form (Quadrat), sonst identisch.

### 2.2 Pipeline (Confluence-Board) – pro Council-Anfrage

- Breite Spalten mit Versal-Kopf: `ARRIVE · RECALL · DECOMPOSE · SOLVE · VERIFY · COMPOSE · ANSWER · LEARN`, getrennt durch 1-px-Linien.
- In den Spalten laufen **Zellen aus Mono-Text** von oben ein (Teilfragen, Treffer, Teilantworten, Prüfergebnisse), Textfarbe gedämpftes Grün (`--data-green`, sparsam, nur hier) bzw. Palettenfarbe; noch nicht erreichte Stufen zeigen grau „not yet reached“.
- Aktive Zelle mit dünnem Rahmen; Klick öffnet den vollen Text rechts.
- Einlauf-Effekt: Zeichen erscheinen im Text-Scramble-Stil, Zeilen rutschen nach unten wie ein Terminal-Log.

### 2.3 Candidates (Kandidaten-Fäden)

- Wenn das Lab Ideen erzeugt (Directions-Suche, Brücken zwischen Gedanken, Research): grosse **Ellipse aus tausenden feinen, gebogenen Fäden** (String-Art), jede Linie = ein Kandidat zwischen zwei Einträgen; Farbe warmes Gold/Weiss (Palette-abhängig).
- Während des Aussortierens verschwinden Fäden; Zähler unten: `192,430 CANDIDATES · CUT 71 %`.
- Links und rechts **Rund-Instrumente** (Dial-Widgets): Kreis mit mehreren Ringen und Ticks, Name in der Mitte (z. B. Name des Agenten/Verfahrens), darunter Mono-Kennzahlen (`recall 8788 · levels 14/18`). Fäden laufen von den Dials in die Ellipse.

### 2.4 Hypothesen-Baum

- Für eine Lab-Frage: ein nach oben wachsender Baum aus tausenden sehr feinen, halbtransparenten Ästen (gedämpftes Grün oder Palettenfarbe) = alle untersuchten Wege.
- Der **beste Pfad** hell hervorgehoben, Knoten als Punkte mit Boxed Labels (die Bedingung bzw. Teilschluss je Knoten, gekürzt mit „…“), Endknoten mit Glow.
- Unten eine Reihe kleiner Halbkreis-Dials (je Versuch/„shot“), der gewählte hell.

### 2.5 Scoreboard (Modell-Vergleich) – Editorial-Stil

- Einzige Ansicht mit **Serifen-Headline** (z. B. „Hard questions, solved and checked.“) in einer freien Serifenschrift (OFL, z. B. Source Serif 4 oder Newsreader); Rest wie immer.
- Hauptdiagramm: x = Monate seit Verbindung des Modells mit CORTEX, y = Anteil der Fragen, bei denen dieses Modell die beste Antwort lieferte (aus §1.3); eine weisse Linie pro Modell, rechts beschriftet mit Name und Wert; vertikale Marke „CONNECTED TO CORTEX“, links davon gestrichelt (ohne Gedächtnis), rechts durchgezogen (mit Gedächtnis), falls Vergleichsdaten vorhanden.
- Darunter: `COST TO CLOSE · COST TO CHECK · PER TASK KIND` und `OPEN QUESTIONS CLOSED · BY SPACE` (Punkte-Reihen).
- Optional: 3D-Punkt-Balken-Block (Partikel als gestapelte Säulen) für einen Benchmark-Lauf mit Label `BEST 17.84 % · N 200`.

### 2.6 Globus (Phase 11)

- Drahtgitter-Kugeln aus Grosskreis-Bögen mit Punkten: Pools und Open Calls weltweit, Bögen = Verbindungen zwischen beteiligten Akten (anonym), mehrere Kugeln überlagert = mehrere Pools.

## 3. Look und Animation

- Gleiche Tokens; neu nur `--data-green` (gedämpft, z. B. `#7FD99A` bei 70 % Deckkraft) für Pipeline/Baum, und die Editorial-Serifenschrift nur im Scoreboard und in Studio-Berichten.
- Constellation: Lichtpunkte mit kurzem Schweif (Velocity-Stretch), Kern pulsiert pro Antwort.
- Candidates: Fäden als instanced Bezier-Kurven (siehe Linien in `09`), Ausdünnen mit zufälliger Reihenfolge über 1,5–3 s.
- Hypothesen-Baum: wächst beim Öffnen von unten nach oben (800 ms), bester Pfad zeichnet sich danach nach (600 ms).
- Alle Animationen über den Director, Motion Calm/Off beachten, als `cortex demo constellation|pipeline|candidates|tree|scoreboard` auslösbar.

## Schema-Ergänzungen

```sql
CREATE TABLE council_runs (
  id TEXT PRIMARY KEY,
  question TEXT NOT NULL,
  origin TEXT NOT NULL,               -- ui | mcp:<client> | cli
  task_kind TEXT NOT NULL,
  models_json TEXT NOT NULL,
  recall_id TEXT,
  status TEXT NOT NULL CHECK (status IN ('running','done','aborted','over_budget')),
  cost_minor INTEGER NOT NULL DEFAULT 0,
  started_at TEXT NOT NULL,
  finished_at TEXT,
  answer_md TEXT,
  agreement TEXT CHECK (agreement IN ('agreed','partial','disputed'))
);
CREATE TABLE council_steps (
  id TEXT PRIMARY KEY,
  run_id TEXT NOT NULL REFERENCES council_runs(id) ON DELETE CASCADE,
  stage TEXT NOT NULL CHECK (stage IN ('arrive','recall','decompose','solve','verify','compose','answer','learn')),
  model TEXT,
  subquestion_idx INTEGER,
  content TEXT,
  verdict TEXT CHECK (verdict IN ('kept','declined','pending')),
  tokens_in INTEGER, tokens_out INTEGER, cost_minor INTEGER,
  created_at TEXT NOT NULL
);
CREATE TABLE model_scores (
  model TEXT NOT NULL,
  task_kind TEXT NOT NULL,
  wins REAL NOT NULL DEFAULT 0,
  trials INTEGER NOT NULL DEFAULT 0,
  score REAL,                          -- Bayes-Mittel, NULL wenn trials < 20
  updated_at TEXT NOT NULL,
  PRIMARY KEY (model, task_kind)
);
```

## Tests & Abnahme

1. Council mit 3 Modellen auf Demo-Akte: alle 8 Stufen erscheinen nacheinander in der Pipeline, Endantwort mit Herkunft je Satz.
2. Alle Modelle erhalten byte-gleichen Recall-Block (Hash-Vergleich).
3. Schätzung über Budget → Nachfrage, ohne Ja kein Aufruf.
4. Abbruch während SOLVE → Status `aborted`, angefallene Kosten angezeigt.
5. `local_only`-Space und kein lokales Modell → Teilfrage ohne diese Inhalte, sichtbarer Hinweis.
6. Uneinige Modelle → Antwort zeigt Positionen nebeneinander, `agreement = disputed`.
7. Rechenfehler in einer Teilantwort wird bei VERIFY durch lokales Nachrechnen erkannt und `declined`.
8. Antwort, die einer Lesson widerspricht, wird bei VERIFY `declined` mit Verweis auf die Lesson.
9. Feedback 👎 senkt den Score des gewählten Modells für die Aufgabenart.
10. Unter 20 Beobachtungen zeigt Scoreboard „too few“; Router wählt nicht danach.
11. Router-Modus an, Score-Bester vorhanden → Proxy-Anfrage dieser Art geht an das beste Modell (bzw. Vorschlag, je Einstellung).
12. Constellation zeigt jeden verbundenen Client; Aufruf erzeugt Lichtpunkt innerhalb 100 ms nach Eingang.
13. `SERVING · N CALLS OPEN` stimmt mit offenen Aufrufen in `tool_calls` überein.
14. Candidates-Zähler und Schnitt-% stimmen mit dem Lab-Lauf überein.
15. Hypothesen-Baum: bester Pfad entspricht dem höchstbewerteten Pfad im Lauf.
16. Scoreboard-Linien entsprechen `model_scores` über die Zeit.
17. Serifenschrift erscheint nur im Scoreboard und in Studio-Berichten.
18. Alle neuen Ansichten 60 fps auf M1 (Candidates mit 200.000 Fäden im WebGPU-Pfad, 50.000 im WebGL2-Pfad).
19. `cortex council "…" --json` liefert dieselben Daten wie die UI.
20. Motion Off: Pipeline ohne Scramble, Baum ohne Wachstum, Constellation ohne laufende Lichtpunkte (nur Zähler).
