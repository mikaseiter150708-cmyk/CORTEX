# 14 – Code Swarm, Agent Ops und neue Looks

> Nachtrag nach einer weiteren Referenz (Zusammenschnitt rund um ein KI-Coding-Werkzeug: heller technischer Poster-Look in Orange/Schwarz, ein Schwarm aus Datei-Karten um einen Kontext-Kern, ein Dashboard mit Agenten-Rollen, ein Spektrum-Fächer aus Partikeln, ein Retro-Röhrenbildschirm). Daraus werden drei Funktionen für Menschen, die mit Coding-Agenten arbeiten, plus zwei neue Themes. Gehört in Phase 5 (Themes), Phase 6 (Code Swarm, Agent Ops) und Phase 8 (Spectrum, CRT-Extras). Datenbasis: importierte Coding-Agent-Sitzungen mit ihren Tool-Aufrufen (`04_import.md`, Speaker `machine`), `tool_calls`, `ai_usage`. Design: `08_design_bildschirme.md`, Partikel: `09_visualisierung_animation.md`.

## 1. Code Swarm (Datei-Schwarm einer Coding-Sitzung)

**Frage, die die Ansicht beantwortet:** „Welche Dateien hat der Agent in dieser Sitzung gelesen, geändert, angelegt – und wie hängen sie zusammen?“

- **Mitte:** runder Kontext-Kern `CTX` mit konzentrischen Ringen und Tick-Marken; im innersten Ring kleine Kärtchen der Dateien, die gerade im Kontext des Agenten sind (aus den letzten Read/Edit-Aufrufen geschätzt).
- **Rundherum:** jede Datei des Projekts, die in der Sitzung vorkam, als **rechteckige Karte** (1-px-Rahmen, Dateiname in Mono, darunter Mini-Balken für Zeilen gelesen/geändert, Symbol für read/edit/create/delete). Grösse der Karte = Anzahl Zugriffe.
- **Verbindungen:** dünne Linien von Datei zu Datei, wenn der Agent sie direkt nacheinander bearbeitet hat oder eine Datei die andere importiert (Imports per einfacher Analyse für TS/JS/Rust/Python/Swift/Go erkannt, sonst nur Abfolge). Tausende halbtransparente Linien ergeben das typische Netz.
- **Kopfleiste (Mono):** `<AGENT> / FILE SWARM · <Projekt> · N FILES · LINES READ · LINES CHANGED · DURATION · COST`.
- **Live:** Läuft die Sitzung noch (Live-Import), erscheinen neue Karten mit Einflug-Animation, der aktuell bearbeitete Dateirahmen leuchtet, eine Linie zeichnet sich vom vorherigen zum aktuellen Datei-Knoten.
- **Zeitleiste unten:** Scrubbing durch die Sitzung, der Schwarm baut sich in Reihenfolge auf.
- **Klick auf Karte:** rechte Spalte zeigt alle Zugriffe auf diese Datei mit Zeit, Diff-Ausschnitt (nur wenn im Transkript vorhanden) und die Gesprächsstellen davor („warum wurde das geändert?“).
- **Verbindung zum Gedächtnis:** Karten mit zugehörigen Lessons/Dead Ends tragen ein kleines Zeichen; Hover zeigt die Regel („hier nie X tun“).
- Datenschutz: Code-Inhalte erscheinen nur, wenn sie ohnehin im Transkript stehen; Redaction gilt; Dateien in Ausschlussregeln erscheinen gar nicht.

## 2. Agent Ops (Rollen-Dashboard einer Coding-Sitzung)

Grosses Poster-Layout mit fetter Grotesk-Headline in Versalien (Standard-Text „BUILD AT THE SPEED OF THOUGHT.“, frei änderbar), darunter:

- **Kennzahl-Reihe:** `LATENCY` (mittlere Antwortzeit des Agenten), `TOKENS`, `TOOL CALLS`, `CONTEXT` (geschätzte Kontextgrösse), `MEMORY` (aus CORTEX eingespielte Lessons/Notes), `STATUS` (`THINKING` / `EDITING` / `TESTING` / `IDLE`, aus dem letzten Ereignis abgeleitet, gross und farbig).
- **Rollen-Kacheln** (automatisch aus den Tool-Aufrufen klassifiziert, Regeln konfigurierbar):

| Nr | Rolle | erkannt an | Kachel zeigt |
|---|---|---|---|
| 01 | ARCHITECT · plan & split | Plan-/Todo-Tools, lange Planungs-Antworten | Anzahl Teilaufgaben, Fortschrittsbalken |
| 02 | TEST RUNNER · checks | Befehle mit `test`, `pytest`, `vitest`, `cargo test` | bestandene/fehlgeschlagene Läufe, Sparkline |
| 03 | VERSION CONTROL · commits | `git`-Befehle | Commits, Branches, Diffs |
| 04 | CODE REVIEW · reading | Read/Grep/Search-Aufrufe | gelesene Dateien und Zeilen |
| 05 | DEPENDENCIES · installs | `npm`/`pnpm`/`cargo add`/`pip` | installierte Pakete |
| 06 | DEPLOY · ship | Build-/Deploy-/Publish-Befehle | Builds, Ergebnis |

- **Terminal-Kachel:** letzte Befehlszeile live („Running 420 verification checks…“).
- **Unten:** `BUILD PIPELINE` (Balken je Phase der Sitzung) und `VERIFICATION MATRIX` (Zeilen = Prüfarten Tests/Lint/Typecheck/Build, Spalten = Zeit, Zellen bestanden/fehlgeschlagen als Punkte).
- **Mitte:** ein feines Linien-Emblem (z. B. ein Dreieck mit strahlenförmigen Linien und Kreisbahnen, eigene Gestaltung), das bei jedem Tool-Aufruf kurz pulsiert.
- Funktioniert für jede importierte Coding-Sitzung (vergangen) und live für laufende.

## 3. Session Spectrum

- Ein **Fächer aus Partikeln**, der sich wie ein Lichtspektrum von links unten nach rechts oben öffnet; Farbe läuft über die Sitzungsdauer (früh = Orange/Gelb, spät = Violett/Weiss, je Palette).
- Jeder Punkt = ein Ereignis (Nachricht, Tool-Aufruf); Abstand vom Ursprung = Zeit, Winkel = Art des Ereignisses.
- Darunter läuft das Ereignis-Log der Sitzung in Mono; links Farbfelder-Legende.
- Gut für den Vergleich vieler Sitzungen: mehrere Fächer nebeneinander (Small Multiples).

## 4. Neue Themes

### 4.1 Theme „Blueprint“ (hell, technischer Poster-Look)

- Hintergrund warmes Papierweiss `#F4F1EA`, Linien und Text fast schwarz `#141414`, Akzent Orange/Bernstein `#E8742C` und `#F2A33A`, sekundäre Daten in Graustufen.
- Alles wie technische Zeichnungen: Haarlinien, Tick-Marken an Kreisen, Massketten, Step-Labels `STEP 3/4 · data.json`, Dot-Matrix-Glyphen, Kacheln mit Nummern `01 /`.
- Gleiche Komponenten wie Original, nur Farben + Linienstärke 1 px schwarz bei 85 %; Partikel werden dunkel auf hell gerendert (normales statt additives Blending, leichte Tiefen-Abdunklung statt Glow).
- Kontraste nach WCAG prüfen; Datenpaletten bekommen für Blueprint eigene, abgedunkelte Varianten.
- Pflicht: Code Swarm und Agent Ops sehen in Blueprint mindestens so gut aus wie in Original (Kritiker-Vergleich).

### 4.2 Theme „CRT“ (Retro-Röhrenbildschirm, Extra)

- Hintergrund Graublau `#2E3238`, Text in Phosphor-Hellblau/Weiss, Pixel-Schrift (freie Bitmap-Schrift mit OFL-Lizenz, z. B. „VT323“), Scanlines, leichte Wölbung (Barrel-Distortion im Post-Processing), Bloom, gelegentliches Flimmern, abgerundete Bildschirmecken.
- Gilt für Chat, Notes, Ledger, Terminal-Kacheln; Partikel-Ansichten bekommen Scanlines und Farbsäume.
- Optionaler **Retro-Start**: Wenn CRT aktiv ist, schreibt sich beim Start ein Brief Zeile für Zeile wie auf einem alten Terminal („Dear Archive, …“ mit Tagesstatistik: neue Einträge, neue Lessons, Siegel-Status), unterstrichen in Blau, danach Übergang in die App. Text aus echten Daten, abbrechbar per Klick.
- Motion Calm/Off: kein Flimmern, keine Wölbung.

## 5. Schnittstellen

- MCP-Tool `session_swarm(session_id)` → Dateien, Zugriffe, Verbindungen (für Agenten, die ihre eigene Arbeit sehen wollen).
- `cortex swarm <session_id|--live>` öffnet die Ansicht; `cortex ops <session_id|--live>`.
- `cortex demo swarm|ops|spectrum|crt-boot`.

## Schema-Ergänzungen

```sql
CREATE TABLE session_files (
  session_id TEXT NOT NULL,            -- conversation id der Coding-Sitzung
  path TEXT NOT NULL,                  -- relativ zum Projekt, redigiert falls ausgeschlossen
  reads INTEGER NOT NULL DEFAULT 0,
  edits INTEGER NOT NULL DEFAULT 0,
  creates INTEGER NOT NULL DEFAULT 0,
  deletes INTEGER NOT NULL DEFAULT 0,
  lines_read INTEGER NOT NULL DEFAULT 0,
  lines_changed INTEGER NOT NULL DEFAULT 0,
  first_at TEXT NOT NULL,
  last_at TEXT NOT NULL,
  PRIMARY KEY (session_id, path)
);
CREATE TABLE session_file_edges (
  session_id TEXT NOT NULL,
  from_path TEXT NOT NULL,
  to_path TEXT NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('sequence','import')),
  weight INTEGER NOT NULL DEFAULT 1,
  PRIMARY KEY (session_id, from_path, to_path, kind)
);
CREATE TABLE tool_role_rules (
  id INTEGER PRIMARY KEY,
  role TEXT NOT NULL CHECK (role IN ('architect','test_runner','version_control','code_review','dependencies','deploy')),
  match_tool TEXT,                     -- Name des Tools, z. B. Bash, Read, Edit
  match_pattern TEXT,                  -- Regex auf Befehl/Argumente
  priority INTEGER NOT NULL DEFAULT 100
);
```

## Tests & Abnahme

1. Demo-Coding-Sitzung mit 120 Dateizugriffen → Code Swarm zeigt alle betroffenen Dateien, Kartengrösse proportional zu Zugriffen.
2. Import-Kanten für eine TS-Datei mit 3 Imports werden als `import` erkannt.
3. Datei in Ausschlussregel erscheint nicht im Schwarm.
4. Live-Sitzung: neue Datei erscheint < 1 s nach Eingang des Tool-Aufrufs.
5. Scrubbing auf Minute 10 zeigt genau die bis dahin berührten Dateien.
6. Klick auf Karte zeigt die vorangehende Gesprächsstelle des Edits.
7. Karte mit zugehöriger Lesson trägt Zeichen; Hover zeigt die Regel.
8. Agent Ops: `cargo test`-Aufrufe landen in TEST RUNNER, `git commit` in VERSION CONTROL.
9. Eigene Rollen-Regel mit höherer Priorität überschreibt Standardregel.
10. STATUS wechselt innerhalb 1 s nach neuem Ereignis.
11. Verification Matrix stimmt mit den Exit-Codes der Test-/Lint-/Build-Befehle überein.
12. Session Spectrum: Punktzahl = Ereigniszahl der Sitzung.
13. Theme Blueprint: alle Texte ≥ 4.5:1 Kontrast, Linien sichtbar, Partikel dunkel auf hell ohne additives Ausbrennen.
14. Code Swarm in Blueprint vs. Original vom Kritiker mindestens gleich gut bewertet.
15. Theme CRT: Scanlines und Wölbung aktiv; bei Motion Off deaktiviert.
16. CRT-Retro-Start zeigt echte Tageszahlen und ist per Klick abbrechbar.
17. 60 fps im Code Swarm mit 2.000 Karten und 20.000 Linien auf M1.
18. `cortex swarm --live` öffnet die laufende Sitzung.
19. MCP `session_swarm` liefert dieselben Dateien wie die Ansicht.
20. Keine Code-Inhalte im Schwarm, die nicht im Transkript standen (Stichprobe).
