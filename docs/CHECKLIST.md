# 10 – Bauphasen als Aufgabenlisten

Jede Phase ist eine abhakbare Liste. Reihenfolge innerhalb einer Phase ist die empfohlene Bau-Reihenfolge. Eine Phase gilt erst als abgeschlossen, wenn

- jede Aufgabe abgehakt ist,
- alle Tests aus den „Tests & Abnahme“-Abschnitten der genannten Spec-Dateien, soweit sie diese Phase betreffen, grün sind,
- die allgemeine Definition of Done aus `01_vision_prinzipien.md` erfüllt ist (Build, Clippy ohne Warnungen, tsc strict, ESLint, Unit-, Integrations- und End-to-End-Tests, keine Konsolenfehler, Screenshots, Kritiker ≥ 8/10, Performance-Budgets),
- die komplette Testsuite aller früheren Phasen erneut grün ist (Regression),
- `docs/PROGRESS.md` den ehrlichen Stand mit Testzahlen enthält.

Legende: **[S]** = Spec-Datei mit den Details.

---

## Phase 0 – Vorbereitung

- [x] 2026-12-02 · Alle Spec-Dateien gelesen, `docs/PLAN.md` geschrieben (Architektur auf einer Seite, Modulgrenzen, Reihenfolge, Risiken, offene Fragen) **[S] 00_START.md**
- [x] 2026-12-02 · Alle Abschnitte „Schema-Ergänzungen“ aus allen Spec-Dateien gesammelt und gegen `03_datenmodell.md` abgeglichen; Konflikte in `docs/DECISIONS.md` entschieden **[S] 03**
- [x] 2026-12-02 · Repository angelegt: Monorepo-Struktur, Lizenzdatei, `.editorconfig`, `rustfmt.toml`, `clippy.toml`, ESLint/Prettier, `tsconfig` strict **[S] 07**
- [x] 2026-12-02 · CI-Pipeline (Build, Lint, Tests, später Bundle) läuft grün auf einem leeren Gerüst **[S] 07**
- [x] 2026-12-02 · Demo-Akte-Generator als erstes Werkzeug (deterministisch mit Seed, 50.000 Records über 9 Monate, 7 Spaces, 40 Projekte, Korrektur-Momente, Widersprüche, Directions, Dead Ends) **[S] Kurzfassung §16, 05**
- [x] 2026-12-02 · Test-Fixtures-Ordner mit erfundenen Beispieldateien für jede Import-Quelle **[S] 04**

✔ Abnahme: CI grün, Generator erzeugt reproduzierbar dieselbe Akte (gleicher Seed → gleicher Hash), Plan liegt vor.

---

## Phase 1 – Fundament + Siegel

**Shell & Speicher**
- [x] Tauri-2-App startet, Fenster mit den vier Zonen (A Sidebar, B lens-Panel, C Canvas, D Detail) als statisches Layout exakt nach Design-Tokens **[S] 08**
- [x] Design-Tokens als CSS-Variablen, Fonts eingebunden (Inter, JetBrains Mono), Standard-Theme Black **[S] 08**
- [x] SQLCipher-Datenbank, Schlüssel im macOS-Schlüsselbund, Migrationssystem, alle Kern-Tabellen aus `03_datenmodell.md` **[S] 03, 06**
- [x] Akte-Ordner mit Rechten 700, Spotlight-Ausschluss, Prüfung FileVault und Cloud-Ordner **[S] 06**
- [x] Hintergrund-Dienst (launchd-Agent) mit IPC zur App **[S] 07**

**Ledger**
- [x] `ledger_entries` mit Hash-Kette, exakte Serialisierung, Salt-Erzeugung, Append-only-Trigger **[S] 06**
- [x] Tagesblöcke mit Merkle-Baum, Fingerprint, Zustandsautomat open → sealed **[S] 06**
- [ ] Zeitstempel (OpenTimestamps + RFC 3161), standardmässig aus, nach Einschalten: stamped, Upgrade von pending zu confirmed **[S] 06**  _(gebaut und getestet; erster echter Stempel wartet auf das Ja des Owners)_
- [x] `cortex verify` und eigenständiges `cortex-verify` **[S] 06, 07**
- [x] Manipulationstests: ein Byte in Eintrag, Salt, Block oder Token ändern → Verify rot **[S] 06**

**Erster Import**
- [x] Job-Queue mit Prioritäten, Pause, Fortsetzen nach Neustart, Fortschritt **[S] 04**
- [x] Claude-Code-Importer inkl. Live-Beobachtung, Authorship-Markierung, claimed_at/sealed_at **[S] 04**
- [x] Redaction vor dem Speichern abgeleiteter Daten und vor jedem Versand **[S] 04, 06**
- [x] Dedupe und Re-Export-Erkennung **[S] 03, 04**
- [x] FTS5-Volltextsuche, Records-Liste in Zone C (vorläufig), Suchfeld in Zone A mit Verlaufslinie **[S] 03, 08**

✔ Abnahme: 10.000+ Records importiert, Suche < 150 ms, erster Block gestempelt und mit `cortex-verify` auf einem anderen Rechner geprüft, alle Manipulationstests rot wie erwartet, Layout entspricht den Tokens (Screenshot-Vergleich).

---

## Phase 2 – Der Nebel

**Engine**
- [x] WebGL2-Renderer mit instanced Points, ein Draw-Call, Sprite mit additivem Blending **[S] 09**
- [x] WebGPU-Compute-Pfad mit Feature-Erkennung und Rückfall auf WebGL2 **[S] 09**  _(Sim und Punkt-Pass in WGSL, Ergebnis gleich WebGL2 und CPU-Referenz; die App rendert vorerst mit WebGL2, D-025)_
- [x] GPU-Partikelsimulation (Positionen/Geschwindigkeiten auf der GPU), Curl-Noise-Drift, Federn **[S] 09**
- [ ] Layout-Worker (d3-force, d3-hierarchy, Polar, Stack, UMAP) mit Transfer von Float32Arrays **[S] 09**  _(Worker mit Float32Array-Transfer und eigenen Layouts für alle acht Formen gebaut; UMAP/lens-Koordinaten brauchen Embeddings aus Phase 3)_
- [x] GPU-Picking, Hover-Tooltip mit Hover-Pfad, Boxed Labels mit Kollisionsvermeidung **[S] 08, 09**
- [x] Post-Processing: Bloom, DOF, Velocity-Stretch, chromatischer Versatz, Korn; Qualitätsregler **[S] 09**
- [x] Director für Animations-Warteschlange **[S] 09**

**Formen**
- [x] Anatomy: Gehirn-Mesh, Poisson-Sampling, Krone + Hirnstamm + Rückenmark, Qualle/Neuron-Look, Atmen **[S] 09**  _(ursprüngliche Form mit echtem Atlas-Gehirn, alles aus Punkten: D-031, D-033)_
- [x] Folders mit rauschenden Partikel-Bändern, Clusters 2D/3D, Spheres, Grid **[S] 09**
- [x] Morph-System (Punkt-Zuordnung, Stagger, Strömungsfeld, Einrasten), 2D ↔ 3D, Kamera **[S] 09**
- [ ] ARRANGEMENT-Slider Anatomy ↔ lens **[S] 09**  _(Regler Anatomy ↔ Layout gebaut; die lens-Seite braucht Embeddings aus Phase 3)_

**UI drumherum**
- [x] lens-Panel mit allen Sektionen (ARRANGEMENT, FORM, Frage/Antwort, Toggles, ANSWERS-Platzhalter, AXES, WHAT SHOWS, MERGE AND FOLD, SAVED TABLES, SPACES-Tabelle) **[S] 08**
- [ ] Detail-Spalte D mit Note, Belegen, Versionen **[S] 08**  _(Eintrag, Kontext, Versionen und Siegel gebaut; Note und Belege kommen mit den Notes in Phase 3)_
- [x] Mini-Histogramm mit Brush und Zeit-Scrubbing **[S] 08, 09**
- [x] Einstellungs-Drawer rechts **[S] 08**

**Animationen dieser Phase**
- [x] Boot, Geburt des Gehirns, Morphs mit Schwärmen, Klick-Schockwelle, Maus-Magnetismus, Suche-Welle, Zeit-Scrubbing, Panels mit Text-Scramble und Split-Flap **[S] 09**
- [x] Motion Full / Calm / Off und macOS „Bewegung reduzieren“ **[S] 09**
- [x] `cortex demo <name>` für jede dieser Animationen **[S] 07, 09**

✔ Abnahme: 100k Demo-Punkte bei 60 fps (M1), 200k im WebGPU-Pfad, kein Frame > 16,7 ms im Standard-Modus, jede Animation als Video aufgenommen, Kritiker ≥ 8/10 für Optik **und** Bewegung.

---

## Querschnitt – Wenig RAM (sofort, vor dem Weiterbau von Phase 3)

- [x] `scripts/ramcheck.mjs` bauen und Ist-Werte aller Szenarien messen, `docs/RAM.md` anlegen **[S] 20**
- [x] Referenz-Aufnahmen für den Look-Vergleich rendern (deterministisch) **[S] 20 §3.5**
- [ ] Fenster zu = WebView abbauen, Wiederöffnen ≤ 400 ms mit `viz_snapshot.bin` **[S] 20 §3.1**
- [ ] Ein einziger Grafik-Kontext, Render-Ziele halbe Auflösung, CPU-Kopien nach Upload freigeben, Undo nur eine GPU-Kopie **[S] 20 §3.3**
- [ ] Dienst: Allocator mit Purge, Threads, SQLite-Grenzen, Caches in Byte begrenzt, Embedding-Modell int8 und lazy **[S] 20 §3.2**
- [ ] Such-Trigramm-Index in den Dienst (FTS5 trigram), Präfix-Index im WebView ≤ 8 MB **[S] 20 §3.3**
- [ ] Speicherdruck-Signal, Anzeige in Settings → Advanced, `cortex doctor` **[S] 20 §3.6–3.7**
- [x] `ramcheck` ins Gate

✔ Abnahme: alle 15 Tests aus `20_wenig_ram.md` grün; Look-Vergleich SSIM ≥ 0,98 und Kritiker nicht schlechter; ab hier hält jede Phase die Budgets.

---

## Querschnitt – Startfilm und Anmeldung (nach Abnahme des RAM-Blocks, vor dem Weiterbau von Phase 3)

- [ ] Code-Zeilen aus dem eigenen Quellcode (`scripts/build_codelines.mjs`, Filter auf Schlüssel/URLs/Pfade) und Gehirn-Pfade aus der Atlas-Vorlage (`scripts/build_brain_paths.mjs`) **[S] 21 §3, §6**
- [ ] Signatur `startfilm`: Akt A Code zeichnet das Gehirn, Akt B Code wird zu Knoten und das Gehirn lebt, Akt C Gedanken-Funken formen das Anmeldefenster **[S] 21 §2**
- [ ] Anmeldefenster mit Website-Wortmarke, Benutzername + Passwort, Touch ID, Fehler, Abklingzeit, Forgot password, erster Start „Create your cortex“ **[S] 21 §4–5, 06**
- [ ] Touch-ID-Sperre aus `06` vollständig (aus Phase 7 vorgezogen): Sperren bei Leerlauf, Bildschirmsperre, Ruhezustand, `⌘⇧L`, Kurzfassung beim Wiederöffnen **[S] 21 §1, 06**
- [ ] Akt D „Welcome, {Name}“ in Code, Akt E Morph in die zuletzt offene Ansicht mit echten Daten **[S] 21 §2**
- [ ] Calm / Off / Bewegung reduzieren, Einstellungen `start.film`, `security.login_at_start`, Settings → Profile **[S] 21 §7, §9**
- [ ] `test-unlock` nur in Debug-Builds, `demo.mjs startfilm`, ramcheck-Szenario `startfilm` **[S] 21 §5, §8**

✔ Abnahme: alle 17 Tests aus `21_startfilm_anmeldung.md` grün; Kritiker Look und Bewegung je ≥ 8/10; RAM-Budgets aus 20 gehalten.

---

## Phase 3 – Das Gehirn

- [x] Alle übrigen Importer aus `04_import.md` mit Fixtures und Tests **[S] 04**  _(die 15 Arten der Phase 3 plus Text/CSV/Web, ein Registry-Eingang; offen: Live-Varianten der neuen Arten, Tabelle `attachments`, `conversation_versions`-Zeilen)_
- [ ] Record Live (Menüleisten-Schalter), Bring-in-Hub, Request an Export mit Downloads-Watcher, „Not mine“, Ausschlussregeln **[S] 04, 08**  _(Backend, Endpunkte und Seite Files → Sources gebaut; offen: Schalter in der Menüleiste (steht im Seitenkopf), Datei auf das Fenster ziehen, „Locate…“, Mitteilungen, „Forget them“)_
- [ ] Chunking, Embeddings (lokal und API), Modellwechsel = Re-Embedding-Job **[S] 04, 05**  _(Chunking, Ollama-Provider, Modellwechsel mit Re-Embedding gebaut; offen: gebündeltes ONNX-Modell für No AI, API-Embeddings, `vec0`-Index)_
- [ ] Modi API / lokal / No AI, Budget-Wächter, Kostenvoranschlag vor grossen Läufen **[S] 05**  _(LLM-Schicht mit Modi, Sendetor, Budget und Voranschlag gebaut und mit Fake-Provider getestet; im Dienst ist kein Provider verdrahtet, es läuft nur No AI)_
- [x] Klassifizieren (Kind, Space, Project) **[S] 05**  _(Regeln, Zentroide, Schlüsselwörter; der Modell-Durchgang wartet auf einen Provider)_
- [x] Entitäten & Fakten, Entity-Resolution, bi-temporale Facts, Widersprüche → Inbox **[S] 05**
- [x] Lessons-Erkennung (explizit, implizit, positiv), Zusammenführung, Konfidenz **[S] 05**
- [x] Preferences, Decisions, Directions, Dead Ends, Outcomes **[S] 05**
- [x] Notes schreiben und inkrementell aktualisieren, Markdown-Vault mit Frontmatter, Obsidian-Rücksync als amend **[S] 03, 05**
- [x] Auto-Ordner, Inbox, Tagging-Schemas mit Schätzung und Ja **[S] 05**
- [ ] Ansichten: Lessons, Inbox, Directions & Dead Ends, Ledger, Files, Spaces **[S] 08**  _(alle Seiten gebaut, Bildschirmfotos in `docs/screenshots/phase3/`; die Kritikrunde auf den Bildschirmfotos (3.11) steht aus)_

✔ Abnahme: Gold-Datensatz aus `05_gedaechtnis_recall.md` erreicht die dort festgelegten Werte; Stichprobe von 20 echten Lessons ≥ 80 % korrekt; Original-Worte nachweislich unverändert.  _(Stand D-056: Original-Worte bewiesen (`tests/phase3_acceptance.rs`); Gold-Zielwerte gelten für den API-Modus und sind ohne Modell nicht messbar; die 20-Lessons-Stichprobe macht der Besitzer mit `scripts/lesson_sample.sh`)_

---

## Phase 4 – Verbindung zur KI

- [x] Recall-Engine komplett (Hybrid-Suche, RRF, Re-Ranking, Packer, Format, Logging) **[S] 05**  _(Kanäle BM25/Vektor/Graph/Projekt/Aktualität, RRF, regelbasiertes Re-Ranking, Pflichtanteil, Packer, `<cortex_memory>`, `recall_log`; ohne Embedding-Provider im Dienst meldet der Vektor-Kanal `degraded`)_
- [x] MCP-Server stdio + Streamable HTTP mit allen Tools, Resources, Prompts **[S] 07**  _(50 Tools mit Vertrags-Tests; REST-Parität `POST /api/tools/{name}` über denselben Dispatcher)_
- [x] Touch-ID-Freigabe pro Agent, Berechtigungen pro Space **[S] 06, 07**  _(Dienst und Shell-Panel mit Fakes getestet; ein echter Finger fehlt noch: Abnahme-Video des Besitzers)_
- [ ] Set-Up-Bildschirm mit Ein-Klick-Einrichtung aller gefundenen Agenten, Copy Config **[S] 07, 08**  _(Seite, Erkennung, Diff, Apply/Remove, Snippets, Hooks, `/usr/local/bin` mit Admin-Passwort aus der Shell gebaut; offen: Dienst-Registrierung mit SMAppService, braucht das signierte Bundle)_
- [x] Claude-Code-Hooks (SessionStart, UserPromptSubmit, PreToolUse, Stop/SessionEnd) **[S] 07**  _(Ende-zu-Ende-Test mit dem echten Hook-Binary: `tests/phase4_e2e.rs`)_
- [x] `cortex` CLI mit allen Befehlen **[S] 07**  _(D-067: `forget`, `completions`, menschliche Autorschaft am Terminal; `export`/`backup` aus Phase 7; `proxy` gehört zu Phase 6 und antwortet mit Exit 6)_
- [x] „Your AI“-Spalte, Talk-to-it-Befehle mit Banner und Undo, Tutorial-Modus 1–6 **[S] 08**  _(D-067: eigene Demo-Akte `<record>/tutorial/`, echte Akte unberührt)_
- [x] Ask the corpus mit Belegen, Recall Log, Memory Inspector **[S] 05, 08**  _(Ask ohne Modell extraktiv)_
- [ ] Animationen: KI denkt (neuronales Feuern, Suchlicht, grosses Zitat), KI antwortet (Linien zu Quellen), neue Lesson (pinker Blitz), Undo rückwärts **[S] 09**  _(Zeiten nach 09 mit `timeline.test.ts` geprüft (D-067); neue Filme und Kritikrunde offen)_

✔ Abnahme: In Claude Code wird eine bekannte Lesson automatisch eingespielt und befolgt (Video); Recall < 300 ms p95; alle MCP-Tools mit Vertrags-Tests grün.  _(Stand D-057: automatischer Ersatz für das Video grün (`tests/phase4_e2e.rs`); Recall p95 29 ms auf 100.000 Einträgen (Release); alle 50 Tools mit Vertrags-Tests grün; das Video in Claude Code nimmt der Besitzer auf)_

---

## Phase 5 – Antworten

_Accepted 2026-12-12 at 7.3 / 7.6 (owner items waived), D-099. Open builder items listed there._

Round 2 (2026-12-12): agents F and P fixed and tested (`docs/reviews/phase5_round2_f.md`,
`phase5_round2_p.md`, logs in `docs/logs/phase5/`); agent S retook every picture and film from merged main
on one invented record and ticks what the pictures now prove (`docs/reviews/phase5_round2_s.md`).

- [x] **Prüfdatum für Hypothesen** (Spalten, Parser, Modal-Felder, Inbox-Vorschlag, J9-Ausnahme, Filter `Due`, Zählung, Satz in 09 §6.17) **[S] 24** — spec 24 tests t1–t10 green (`crates/cortex-core/tests/predictions.rs`); round 2: house date format, real "Holds if" prefill, overdue mark, visible lifeline (D-098)
- [x] Alle ANSWERS: Stream, Flow, Chord, Clock, Calendar, Returns, Lifelines, Balance, Waves, Columns, Bars, Ranks, Quiet, Strata, Seals, Origins, Directions **[S] 09** — all 17 on the 50,028-entry record, front and turned (`docs/screenshots/phase5/<view>/`), a film each (`docs/videos/phase5/answer-*.mp4`)
- [x] Klartext-Fragen und -Antworten aus echten Daten je Ansicht **[S] 09** — numbers against the SQL references (`docs/logs/phase5/spec09_answers_against_sql_references.log`); question and answer in every view still
- [ ] Table builder mit sechs Formen, Saved Tables, Export CSV/PNG/SVG **[S] 08, 09** — six forms front and turned, Saved Tables, PNG, transparent PNG and SVG exports opened (`docs/screenshots/phase5/tables/`). CSV: the route needs Touch ID in the signed app (D-069), so no CSV file can be made in the browser shots; the gate is pictured (`export-csv-needs-touch-id.png`), the CSV itself is tested only (`TablesPage.test.tsx`)
- [x] Themes (6) und Paletten (7) **[S] 08** — eight themes, seven palettes (`app/src/design/themes.test.ts`, `themes/settings-appearance.png`); switch without a half-themed frame (`appearance.test.ts`, D-097, `videos/phase5/themes.mp4`); an ANSWERS view, Pulse and a table in Paper, Blueprint and CRT; one view in each palette (`screenshots/phase5/palettes/`)
- [x] Wasserzeichen hinter Kreis-Ansichten, Hover-Pfad, Suchlicht in allen Ansichten **[S] 09** — watermark as 09 §9.18 in Chord, Clock and Wheel (`chord/`, `clock/`, `watermark/`); the hover path under a real mouse in five views (`hover/`); the searchlight in five views (`searchlight/`); tests `overlays.test.tsx`, `overlayBox.test.ts`
- [ ] **Alle Ansichten drehbar (16):** jede Antwort-Ansicht (Columns, Calendar, Chord, Clock, Waves, Table builder, Pulse-Kacheln mit Grafik) liegt als Ebene im Raum und bekommt beim Kippen Tiefe (Säulen → Quader, Linien → Bänder, Kreise → Ringe); Startansicht frontal, `0`/Doppelklick zurück **[S] 16 Teil 1, 09** — see phase5_round2_f (ANSWERS, Tables); Range views: spec 19 test 9 green; pictures of all turned views by agent S. Open: Pulse tiles with graphics do not turn yet
- [x] Pulse-Ansicht: Sidebar-Eintrag zwischen Numbers und Timeline (`⌘5`), Hero-Band, 12-Spalten-Kachelraster, Ticker, Wall-Modus `⇧⌘P` **[S] 12** — `⌘5` (D-097, `Sidebar.test.tsx`), wall mode (12 test 14, `PulsePage.test.tsx`)
- [x] Pulse-Kacheln aus lokalen Daten (TOKENS_TODAY, SPEND_MONTH, SPEND_BY_AGENT, CONTEXT_SAVED, MISTAKES_AVOIDED, RECALL_LATENCY, CACHE_HIT, INGEST_RATE, ACTIVITY_HEATMAP, SESSIONS_LIVE, TOOLS_TOP, MODELS, LEDGER, MEMORY_GROWTH, BRAIN_HEALTH) mit Quelle/Berechnung im Hover **[S] 12, 08** — tiles against SQL (`tests/pulse.rs`), hover on every tile (`PulsePage.test.tsx`, `scripts/pulse_layout_check.mjs` at 1000 and 1440 px)
- [x] Tabelle `pulse_minutely` mit minütlichem Aggregations-Job (13 Monate Aufbewahrung), `cortex pulse [--json]`, MCP-Tool `usage_summary` **[S] 12, 03, 07** — `tests/pulse.rs`
- [x] Theme „Blueprint“ (hell, technischer Poster-Look: Papierweiss, fast schwarze Haarlinien, Orange/Bernstein-Akzent, abgedunkelte Datenpaletten, Partikel dunkel auf hell ohne additives Blending) **[S] 14, 08, 09** — spec 14 test 13 green
- [x] Theme „CRT“ (Graublau, Phosphor-Text, OFL-Bitmap-Schrift, Scanlines, Wölbung, Bloom, Flimmern; bei Motion Calm/Off ohne Flimmern und Wölbung) **[S] 14, 08, 09** — spec 14 test 15 green
- [x] **Range-Ansichten (19):** Gebiete pro Eintrag (`fields`, `record_fields`: automatisch klassifiziert, Taxonomie ~40 Gebiete, erweiterbar, 1–3 Gebiete je Eintrag mit Gewicht, unabhängig von Spaces/Ordnern) und die fünf neuen ANSWERS – **Range** (Treemap Gebiet → Projekt → Note, Flächen proportional zur Anzahl, mit Partikeln gefüllt, Klick zoomt), **Bridges** (Linienbündel Gebiete → Brücken-Notes mit Edge-Bundling, Hover zeigt Belege aus beiden Gebieten wörtlich), **Fields × Time** (Matrix Gebiete × Wochen/Monate, Brücken als Marker), **Transfers** (Bögen von Gebiet A früh zu Gebiet B spät mit Zeitabstand), **Lineage** (Baum der Vorläufer einer Idee über Gebiete); je Klartext-Frage und -Antwort; alle drehbar nach 16; gefüllte Blasen-Variante von Clusters mit Gebiet als Farbe als Standardform im Gehirn-Kontext; funktionieren mit allen Paletten (Referenz: Sunset/Lava) **[S] 19 §1, §2, §5** — spec 19 tests 1–7 and 9 green (60 fps not measured here); pictures by agent S

✔ Abnahme: Jede Ansicht beantwortet ihre Frage mit korrekten Zahlen (gegen SQL-Referenzabfragen geprüft), Kritiker ≥ 8/10. Spec 19: Tests 1–7 und 9 grün. Pulse: Tests 1, 3, 4, 8–10, 13, 14, 17, 18, 20 aus `12_pulse_dashboard.md` grün. Themes Blueprint/CRT: Tests 13 und 15 aus `14_code_swarm_themes.md` grün. Spec 16: Test 1 für alle Ansichten dieser Phase grün.
- [x] Spec 19 tests 1–7, 9 — `docs/logs/phase5/spec19_tests_1-7_9.log`
- [x] Pulse tests 1, 3, 4, 8–10, 13, 14, 17, 18, 20 — `docs/logs/phase5/spec12_pulse_tests.log`
- [x] Themes tests 13 and 15 — `docs/logs/phase5/spec14_themes_tests_13_15.log`
- [x] SQL reference queries for every ANSWERS view, spec 16 test 1 — `docs/logs/phase5/spec09_answers_against_sql_references.log`, `spec16_test1_phase5_views.log`, rerun by agent S on merged main: `spec16_test1_phase5_views_round2_s.log` (28 of 28)
- [ ] Critic ≥ 8/10 — round 1 6.3 (`docs/reviews/phase5_criticA.md`); round 2 waits for the critic (proofs: `docs/reviews/phase5_round2_s.md`)

---

## Phase 6 – Lebendig

_Accepted 2026-12-11 at 6.9 (owner items waived) / 6.4, owner's call, D-089. Open builder items listed there; lines still `[ ]` below are not proven._

_Rework 2026-12-11 after critic A (4.0/10): agent L ticked its lines with proof; agents A and V tick theirs after the merge (see `docs/reviews/phase6_rework_a.md` / `docs/reviews/phase6_rework_v.md`). Decisions D-087, D-088._

- [x] Konsolidierung („Schlaf“) inkl. Brücken zwischen fernen Gedanken **[S] 05**  _(No AI: Wort-Brücken in den Worten des Menschen; `docs/logs/phase6/alive_tests.log`, `docs/screenshots/phase6/alive/today.png`)_
- [x] Verstärkung & Vergessen **[S] 05**  _(Stärke je neuer Regel und Undo fürs Archiv auf Today; `docs/screenshots/phase6/alive/today.png`, `today-lower.png`)_
- [x] Morning Brief (Today) **[S] 08**  _(lebender Demo-Zustand; Import getrennt von „new since yesterday“; `docs/screenshots/phase6/alive/today.png`, `today-lower.png`)_
- [ ] Proof-Export (`proof.zip` + PDF-Zertifikat), statische Prüf-Webseite **[S] 06**  _(Seite mit Fixture `docs/screenshots/phase6/alive/proof-verifier.png`, „Prove this entry“ im Inspector; Prüfung auf einem fremden Rechner = Owner b2)_
- [ ] Schnellerfassung `⌥⌘K` mit Tagesnotiz-Logik, Sprache (lokales Whisper) **[S] 04, 08**  _(Text und Tagesnotiz belegt `docs/screenshots/phase6/alive/quick-capture.png`; Whisper nur mit selbst gesetztem Modellpfad, b4)_
- [x] Write-Editor mit `[[`-Autocomplete und Versionen **[S] 08**  _(Zeilen mit Art und Datum, keine leeren „Untitled“; `docs/screenshots/phase6/alive/write-link-popover.png`)_
- [ ] Memory-Proxy (Anthropic + OpenAI kompatibel, Streaming) **[S] 07**  _(echter Schalter ohne Neustart, erfundene App an `docs/screenshots/phase6/alive/settings-proxy.png`; mit einer echten App nicht gezeigt)_
- [x] Selbsterkenntnis-Ansicht (Drifts, Brüche, Comebacks) **[S] 08**  _(`docs/screenshots/phase6/alive/looking-back.png`)_
- [ ] Lesson-Replay-Benchmark und LongMemEval-Lauf **[S] 05**  _(nur mit Skript-Modell getestet, `docs/logs/phase6/alive_tests.log`; echter Lauf = Owner b1)_
- [x] Animationen: Siegel-Kristallisation, Zeitstempel-Lichtstrahl, Proof-Falten, Screensaver-Kameraflug, Fehler-Flackern **[S] 09**  _(Full/Calm/Off: `docs/videos/phase6/seal-*.mp4`, `stamp-*.mp4`, `proof-*.mp4`, `idle-*.mp4`)_
- [x] Pulse: Energie-/Wasser-/CO₂-Schätzungen mit `pricing_energy.json` (Quelle und Datum je Faktor, „no reliable estimate“ ohne Quelle, lokale Modelle aus Laufzeit), Kacheln ENERGY_EST, WATER_EST, CO2_EST mit „≈ estimate“ **[S] 12**  _(b5: ungeprüfte Faktoren = keine Quelle; `docs/screenshots/phase6/alive/pulse-range-energy.png`, `docs/logs/phase6/spec12_t05-07_t19.log`)_
- [ ] Pulse-Hero-Szenen Core, Flow, Beams, Terrain, Burst, Clock und „Auto“-Wechsel alle 45 s mit Morph **[S] 12, 09**  _(see phase6_rework_a)_
- [ ] Council-Kern: Stufen ARRIVE → RECALL → DECOMPOSE → SOLVE → VERIFY → COMPOSE → ANSWER → LEARN, ein gemeinsamer Recall-Block für alle Modelle, Kreuzprüfung mit lokalem Nachrechnen, Herkunft je Satz, Budget-Schätzung vor jedem Lauf, Abbruch, Space-Regeln pro Anbieter **[S] 13, 05**  _(see phase6_rework_v)_
- [ ] Modell-Router mit Score pro Modell × Aufgabenart (Bayes-Mittel, „too few“ unter 20 Beobachtungen), Router-Modus für Fragen und Proxy, MCP-Tools `council` und `best_model`, `cortex council` **[S] 13, 07**  _(see phase6_rework_v)_
- [ ] Ansichten Constellation (Agenten-Netz mit Lichtpunkten) und Pipeline (Spalten je Stufe), `cortex demo constellation|pipeline` **[S] 13, 08, 09**  _(see phase6_rework_v)_
- [ ] Code Swarm: Datei-Schwarm einer Coding-Sitzung um den Kontext-Kern `CTX`, Karten nach Zugriffen, Folge- und Import-Kanten (TS/JS/Rust/Python/Swift/Go), Kopfleiste, Zeitleiste mit Scrubbing, live mit Einflug, Lesson-/Dead-End-Zeichen, Tabellen `session_files`/`session_file_edges`, MCP `session_swarm`, `cortex swarm <session|--live>` **[S] 14, 04, 07, 09**  _(see phase6_rework_v)_
- [ ] Agent Ops: Rollen-Dashboard einer Coding-Sitzung (Kennzahl-Reihe, sechs Rollen-Kacheln aus `tool_role_rules`, Terminal-Kachel, Build Pipeline, Verification Matrix, Linien-Emblem), vergangen und live, `cortex ops <session|--live>`, `cortex demo swarm|ops` **[S] 14, 08, 09**  _(see phase6_rework_v)_

- [ ] **Anatomie-Feinschliff (16, nur Nodes nach D-031):** Licht und Tiefe der Struktur-Nodes (Krümmung/Furchen, Rim, Tiefenunschärfe), AgX-ähnliche Tonkurve; LOD-Überblendung beim Zoomen (Folien des Kleinhirns, Faszikel, Neuronen-Körper); Hover/Klick auf Regionen und Nerven (anatomischer Name + Ordner/Quelle mit Anzahl), Schnitt-Ebene sagittal/koronal/axial, Explosionsansicht `X`, Partikel-Ströme und Recall-Feuern entlang der echten Bahnen, Fallback auf schwacher Hardware mit einmaliger Meldung; Constellation, Code Swarm und Mind Map drehbar **[S] 16 Teil 1–2**  _(see phase6_rework_a)_

- [ ] **Aktivitätsquellen I (17 A):** Git (eigene Commits, Signaturen), E-Mail (Apple Mail `.emlx`, IMAP lesend, mbox; gesendet = human, empfangen = quoted, Inhalt empfangener Mails nur per Schalter), Kalender (EventKit); jede Quelle einzeln im Bring-in-Hub, standardmässig aus (`activity_sources_policy`), Einschalten im Ledger, Pause als `gap`, Aufbewahrung je Quelle; Day-Ansicht (Zeitstrahl eines Tages, alle Spuren, drehbar) **[S] 17 A, 04, 16**  _(alles ausser Kalender gebaut und belegt: `docs/screenshots/phase6/alive/sources-activity.png`, `day.png`, `day-turned.png`, `docs/logs/phase6/spec17_t01-08_t16_t19.log`; IMAP nur gegen einen Test-Server; Kalender → Phase 7, D-087)_

- [ ] **Gegenprüfung (17 B):** Zeugen (öffentlicher Zeitstempel, DKIM mit archiviertem Schlüssel, signierter Commit und Push-Zeit, Anbieter-Export vs. Live, zweites Gerät, Witness-Signatur Ed25519 mit verifiziertem Schlüssel, Veröffentlichung nur mit Erlaubnis, Kalender), nächtliche Konsistenz-Prüfungen (Uhrensprung > 2 min, Kettenvergleich, widersprüchliche Duplikate, Lücken ohne `gap`), Belegstärke 0–5 mit Siegel-Strichen und Zeugen-Liste, Zeugen im Proof-Paket **[S] 17 B, 06**  _(Zeugen-Liste und Siegel-Striche `docs/screenshots/phase6/alive/witnesses.png`; Tests 3–8, 19 grün; zweites Gerät und Signier-Schlüssel = Owner b6; ohne öffentlichen Stempel bleibt die Stärke ≤ 1)_

- [x] **Range-Kennzahlen, Recall und MCP (19):** Brücken (Note, Direction oder Gespräch mit Belegen aus ≥ 2 Gebieten; erweiterte Tabelle `bridges`) und Transfers (gleicher Kern, Embedding-Ähnlichkeit > 0,8, zeitlich versetzt; Tabelle `transfers`) erkennen; Kennzahlen `RANGE` (aktive Gebiete 30 Tage / 12 Monate, normierte Entropie), `BRIDGES` (neue Brücken des Monats mit Link zur stärksten), `TRANSFERS` (mit mittlerem Zeitabstand) im Today-Screen und in Pulse – ohne Bewertung „gut/schlecht“; Recall liefert bei einer Frage in Gebiet B höchstens 2 als „from another field“ markierte Einträge aus anderen Gebieten im Budget; MCP-Tools `bridges(topic?)` und `range(period)`; Council kann „cross-field“ als Prüfkriterium nutzen **[S] 19 §3, §4**  _(`docs/screenshots/phase6/alive/today.png`, `pulse-range-energy.png`, `docs/logs/phase6/spec19_t08.log`; ohne Embeddings misst der Transfer-Detektor Wortähnlichkeit, `method = words`)_

✔ Abnahme: Benchmark zeigt messbar weniger wiederholte Fehler mit CORTEX als ohne; Proof eines Eintrags wird auf einem fremden Rechner ohne CORTEX als gültig bestätigt. Pulse: Tests 2, 5–7, 11, 12, 15, 16, 19 aus `12_pulse_dashboard.md` grün, Hero-Szenen als Video aufgenommen. Council: Tests 1–9, 11–13, 19, 20 und für Constellation/Pipeline Test 18 aus `13_council_agenten.md` grün. Code Swarm/Agent Ops: Tests 1–11, 14, 17–20 aus `14_code_swarm_themes.md` grün. Spec 16: Tests 1, 7, 10, 11, 14, 15, 17–21, 24 grün. Spec 17: Tests 1–8, 16, 19 grün (Test 16 für die Quellen dieser Phase). Spec 19: Test 8 grün; Kennzahlen stimmen mit SQL-Referenzabfragen überein.
_(Stand L: Pulse 5–7, 19 grün; 11, 12, 15, 16 grün auf diesem Zweig (Hero = A); Spec 17 1–8, 16, 19 grün ohne Kalender; Spec 19 Test 8 grün; Benchmark und fremder Rechner = Owner b1, b2.)_

---

## Phase 7 – Ausliefern

**Angenommen am 2026-12-13 bei 6,9 (Entscheid des Besitzers, D-111).** Kritiker A Runde 2: 6,3 / 6,9 (`docs/reviews/phase7_round2_criticA.md`). Offene Punkte in D-111, darunter die Socket-Lücke im App-Nachweis: vor jedem Verkauf und jedem Tester-Build beheben.

_Abgehakt wird erst nach bestandener Abnahme (Kritiker, Besitzer ≥ 7). Stand je Zeile dahinter; Belege von Agent S aus einer erfundenen Akte und einem Build von `p7/shots` (`docs/reviews/phase7_s.md`)._

- [ ] Touch-ID-Sperre der App, „What can leave this Mac“, alle Sicherheits-Checks **[S] 06** — Liste vom Dienst (`GET /api/outbound`, D-100), Tests 01 T-03/T-04 (`docs/logs/phase7/spec01_T03_T04_outbound_settings.log`); Bild `docs/screenshots/phase7/leave-this-mac.png` (alle Zeilen, AI agents ON mit letzter Nutzung); Touch ID im Browser nur als Hinweis (STAGED `settings/permissions-touch-id-STAGED.png`)
- [x] Backup/Export/Restore **[S] 03, 06** — `cortex export|backup|restore`, `/api/export`, `/api/backup`; Tests `preserve_backup.rs`, `scripts/ship_check.sh` (p7); Bild `settings/backup-and-export.png`
- [x] Preservation Package, Grundstufe (17 C1, C4) — BagIt, Python-Prüfer ohne Abhängigkeiten, `hash_alg`; 17 Tests 9–11 grün (`docs/logs/phase7/spec17_tests_9-11.log`)
- [ ] Onboarding mit Geburts-Animation, Bring-in-Hub komplett, Menüleisten-App **[S] 04, 08, 09** — Runde 3 (F): Geburt aus dem Nichts, kein volles Gehirn vorher (Film und Bilder neu); „Use my AI subscription“ als „Later“ — erster Lauf als Film und Bilder (`docs/videos/phase7/first-run.mp4`, `docs/screenshots/phase7/first-run/`, Log `first_run_growing_brain.log`); Hub mit abgelegtem Ordner und „Locate…“ (`hub-drop-locate.png`); Menü von 08 §5.35 nur als Seite gezeichnet (STAGED `menu-bar-STAGED.png`); offen: „Forget them“ für eine ganze Quelle, gefüllter/hohler Punkt im Symbol
- [ ] Chrome-Erweiterung **[S] 04, 07** — Popup, Pairing-Code in der App, gespeicherte Seite im Reader, Zeile in „What can leave this Mac“ (`docs/screenshots/phase7/extension/`), Test im headless Chrome (`spec04_15-30_chrome_extension.log`); Selector Packs nicht gegen die echten Seiten geprüft (kein Netz)
- [ ] Settings komplett **[S] 08** — Runde 3 (F, D-110): About mit Version, „Check for updates“, Never-training-Satz und Lizenzen; Advanced misst ausserhalb der App nicht mehr gegen das Hintergrund-Budget; Menüs gestaltet; offen: Modelle je Aufgabe, ⌥⌘Q, Memory-proxy-Spalte — alle 23 Teile von 08 §5.31 als Bild (`docs/screenshots/phase7/settings/`); AI providers & keys, Privacy, Sync sagen „not in this version“; jeder Schlüssel übersteht einen Neustart (Test); Shortcuts nur als Liste
- [ ] `.dmg` (universal, macOS 13+), Signierung/Notarisierung vorbereitet, Updater **[S] 07** — Besitzer-Entscheid 2026-12-12 (D-106): nur Apple Silicon (M1 oder neuer), `CORTEX_<version>_aarch64.dmg` aus diesem Zweig, jede Binärdatei nur arm64 (Prüfung in `bundle.sh`, `release.sh`, `dod_run.mjs`; `docs/logs/phase7/dmg_contents.log`), ad hoc signiert; `release.sh` bis zur Identität des Besitzers (`spec07_release_dry_run.log`); Updater hinter `updates.check` mit Test gegen einen lokalen Server, Neustart mit `pre-update`-Kopie (07 §8.7); Zeile „Update x ready · Restart“ nur STAGED (`updater-line-STAGED.png`). Runde 3 (F, D-109): der unsignierte Test-Build öffnet sein eigenes Fenster (Passwort pinnt die App; `docs/logs/phase7/d109_adhoc_bundle_trust.log`, 10/10), `release.sh` kompiliert mit Team-ID (Stellvertreter STANDIN01, `spec07_release_dry_run.log`); Signatur und Notarisierung: Besitzer
- [x] README (EN + DE), Installationsanleitung inkl. „Trotzdem öffnen“ **[S] 07** — README.md, README.de.md, docs/INSTALL.md (p7)
- [ ] Demo-Film 9:16 und 16:9 im Aufnahme-Modus **[S] 09** — Runde 3 (F, D-110): neu geschnitten (Antwort mit Quellen, echtes Hochformat, Schlusskarte, Handy-Kopien `demo-*-phone.mp4`) — `docs/videos/phase7/demo-9x16.mp4`, `docs/videos/phase7/demo-16x9.mp4`: bildgenau, 60 fps, 1.440 Bilder für 24 s, die echte App auf der Demo-Akte; offen: Echtzeit-Aufnahme über ScreenCaptureKit, `cortex demo film` als Befehl, Musik (Phase 12)

✔ Abnahme (Definition of Done des Produkts): frischer Mac → Installation → Set Up → Record Live → Gehirn wächst → Frage mit korrekten Quellen → Claude Code befolgt Lesson → Proof auf anderem Rechner gültig → alle Ansichten ohne Konsolenfehler → Demo-Film. Alles in unter 5 Minuten bis zum ersten wachsenden Gehirn. — Runde 3 (F): Lauf durch das eigene Fenster der Release-App (`docs/logs/phase7/dod_window.log`); Touch-ID-Schritte (Set Up, Lesson) als OWNER. — Stand: `docs/logs/phase7/dod_run.log` (erfundener Ordner auf diesem Mac): alle Schritte bis auf den Proof grün; Proof wartet auf 00:00 (`node scripts/dod_run.mjs proof`); echter Claude Code vor der Kamera und fremder Rechner: Besitzer.

---

## Phase 8 – Superset I (Denken & Lernen)

_Accepted 2026-12-12 at 6.8 (owner items waived) / 6.2, owner's call, D-094. Open builder items (Research raw ids and self-contradiction first) listed there._

Liste auf dem Stand von `spec/10_phasen.md` (Kritiker K1). Abgehakt wird erst nach bestandener Abnahme; der Stand je Zeile steht dahinter. Die Zeilen von Learn, Canvas, Collections, Outliner, Launcher, Plugins, Importern und den Lab-Ansichten ergänzt Agent L (Runde 1).

- [ ] Canvas (offenes `.canvas`-Format) **[S] 02**
- [ ] Collections & Typen mit Standard-Typen **[S] 02**
- [ ] Outliner-Modus, adressierbare Blöcke **[S] 02**
- [ ] Studio: Bericht und Präsentations-Gliederung über eine Auswahl (Audio, Mind Map, Lernkarten, Quiz → Notebooks und Learn aus 15) **[S] 02, 15** — teils: Bericht, Gliederung, Mind Map, Zeitstrahl, Quiz, Karten; mit eingebautem Modell geschrieben, ohne Modell Auszug („Extract — no model ran“); Audio-Briefing mit lokaler Stimme nur mit Modell; Auswahl-Picker für Ordner/Projekte/Boards fehlen (p8/reader, D-078; p8/round1-notebooks, D-081)
- [ ] **Learn** (Anki-Klasse): Decks, Note Types (Basic, Reversed, Type-in, Cloze inkl. verschachtelt, Image Occlusion, Definition, Lesson, eigene mit Anki-Vorlagensyntax), Planer FSRS (Ziel-Erinnerungsrate, Optimierung ab 1.000 Reviews) und SM-2 wählbar, Lernschritte, Tageswechsel 04:00, Bury/Suspend/Flag/Leech, Filter-Decks, Cram, Anki-Suchsyntax **[S] 15 A1–A3**
- [ ] Learn: Karten aus der Akte (Note, Lesson, Highlight, Entity, Notebook, PDF, Gespräch) nur als Vorschläge in Review, mit Beleg-Zitat, Qualitätsregeln und Duplikat-Prüfung **[S] 15 A4**
- [ ] Learn: Abfrage-Bildschirm (Tastatur komplett, Umdreh-Animation, Quellen-Chip), Statistiken im CORTEX-Look, Vergessens-Färbung im Gehirn **[S] 15 A5–A6, 09**
- [ ] Learn: `.apkg`/`.colpkg`-Import (mit Reviews, Planer-Zustand, Medien), `.apkg`-Export, CSV/TSV, AnkiConnect-kompatible lokale API, MCP `make_cards`/`due_cards`/`review_stats` **[S] 15 A7, 07**
- [ ] **Notebooks** (NotebookLM-Klasse): Quellen-Sammlung als Ansicht auf die Akte, Chat nur aus aktivierten Quellen mit Fussnoten, Quellen-Leitfaden, Audio-Übersicht (Skript mit Quellen, lokale Stimme oder eigener ElevenLabs-Key, Unterbrechen und fragen), Folien-Übersicht, Mind Map, Lernkarten & Quiz, Leitfaden/FAQ/Zeitstrahl/Briefing, Vergleich, „Was fehlt?“, Teilen **[S] 15 B** — teils: alle Kacheln; Chat, Quiz, Mind Map, „Was fehlt?“, Vergleich und Audio-Skript mit eingebautem Modell (D-081; gezeigt im Test-Build), sonst nach Regeln und so beschriftet; Audio-Übersicht mit der Stimme des Macs, Player und Transkript, Unterbrechen an der Zeile; ElevenLabs-Key, Web-/PDF-/YouTube-Quellen und die geteilte Seite im Bild fehlen (p8/notebooks D-060, p8/round1-notebooks)
- [ ] Research (Akte + Web, getrennte Quellen) **[S] 02** — teils: Akte und Web getrennt, KNOWN/NEW/CONTRADICTS, Antwort mit eingebautem Modell; Web nur gegen erfundene Fixture-Seiten, ein Lauf gegen das echte Web ist Sache des Besitzers (p8/reader D-078, D-081)
- [ ] Reader mit Highlights; Daily Review läuft über Learn (Highlight → Cloze-Karte) **[S] 02, 15**
- [ ] Globaler Launcher `⌥Space` **[S] 02**
- [ ] Plugin-API mit Sandbox und Rechten **[S] 02, 07**
- [ ] Importer für alle Vergleichs-Tools **[S] 02, 04**
- [ ] Lab-Ansichten Candidates (Kandidaten-Fäden mit Dial-Instrumenten) und Hypothesen-Baum, `cortex demo candidates|tree` **[S] 13, 09**
- [ ] Scoreboard (Modell-Vergleich im Editorial-Stil, Serifenschrift nur hier und in Studio-Berichten), `cortex demo scoreboard` **[S] 13, 08**
- [ ] Session Spectrum (Partikel-Fächer je Sitzung, Abstand = Zeit, Winkel = Ereignisart, Ereignis-Log, Small Multiples), `cortex demo spectrum` **[S] 14, 09**
- [ ] CRT-Retro-Start: Brief Zeile für Zeile aus echten Tageszahlen (neue Einträge, Lessons, Siegel-Status), per Klick abbrechbar, `cortex demo crt-boot` **[S] 14, 09**

Round 3 (2026-12-12, agent S): every phase-8 picture and film comes from one build and one invented record
(`scripts/p8_one_record.sh`); proof per critic item in `docs/reviews/phase8_round3_s.md`. Spec 13 test 18
and spec 15 test 25 are measured (`docs/logs/phase8/`). Studio's audio tile without a model hands over to
Notebooks, which reads aloud with the Mac's voice. Still the owner's: side-by-sides with the original
tools, LongMemEval, Anki test 2, a real web search provider. No box is ticked before the acceptance.

✔ Abnahme: Für jede Funktion Vergleich mit dem Original-Tool an derselben Aufgabe (Screenshots nebeneinander) und ehrliche Liste, wo CORTEX noch schlechter ist; LongMemEval-Ergebnis veröffentlicht. Council-Ansichten: Tests 10, 14–18 aus `13_council_agenten.md` grün. Spectrum und CRT-Start: Tests 12 und 16 aus `14_code_swarm_themes.md` grün. Learn und Notebooks: Tests 1–25 aus `15_lernen_notebooks.md` grün (Test 2 als dokumentierter manueller Anki-Import); Vergleich Learn ↔ Anki und Notebooks ↔ NotebookLM an derselben Aufgabe.

---
## Phase 9 – Superset II (Alltag & Geräte)

- [ ] Meetings (mit Aufnahme-Hinweis), Tasks, Kalender, Journal **[S] 02**
- [ ] Screen Memory (opt-in, Ausschlussliste, Auto-Löschung) **[S] 02, 06**
- [ ] Publish **[S] 02**
- [ ] Ende-zu-Ende-Sync über selbst gewählten Ordner **[S] 02, 06**
- [ ] iPhone-Begleiter (SwiftUI) **[S] 02**
- [ ] Windows- und Linux-Builds **[S] 07**

✔ Abnahme: Eine Woche Eigennutzung ohne anderes Notiz-/Gedächtnis-Tool, jede vermisste Funktion notiert und geschlossen.

---

## Phase 10 – Custody-ready (lokal)

- [ ] Aufgeteilter Schlüssel (Shamir 2 von 3 / 3 von 5), Wiederherstellungs-Kit, Vertrauensperson, Widerruf **[S] 11 A1, 06**
- [ ] Sandbox-Prozess `cortex-vault` ohne Netz, fester Antwortformat, Zitatgrenze **[S] 11 A2**
- [ ] Gate mit allen 8 Schritten inkl. Touch-ID-Freigabe **[S] 11 A3**
- [ ] Signierte Receipts (Ed25519), Receipts-Ansicht, Lösch-Quittungen **[S] 11 A4**
- [ ] Outcomes mit Nachweis-Typen und Prüfung (DOI, arXiv …) **[S] 11 A5, 05**
- [ ] Terms-Editor mit restriktiven Standardwerten, Versionen im Ledger **[S] 11 A6**
- [ ] Audit-Log und Audit-Bundle, `cortex-verify audit` **[S] 11 A7**
- [ ] Legacy-Einstellungen, Totmannschalter, Erben-Share mit Zeitschloss, Brief **[S] 11 A8**
- [ ] Lokaler Blindtest mit versiegelten Regeln **[S] 11 A9**

✔ Abnahme: alle Teil-A-Tests aus `11_custody_marktplatz.md` grün; ein kompletter lokaler Probe-Durchlauf (Zweck → Lesung in der Sandbox → Gate → Freigabe → Receipt → Audit) als Video aufgenommen.

---

## Phase 11 – Plattform: Ideen-Marktplatz (erst nach bestandenem Blindtest)

- [ ] Rechtliche Vorbereitung abgeschlossen: Charter, Verträge, Anwalts-Prüfung, Kryptografie-Review, Datenschutz-Folgenabschätzung **[S] 11 B7** (Voraussetzung, nicht von Claude allein erledigbar: Menschen einbeziehen)
- [ ] Plattform-Dienste `api`, `vault-runner` (Confidential Computing mit Attestierung), `gate`, `steward-bridge`, `ledger-anchor`, `payouts`, `auditor-portal`, `console`, `headless` **[S] 11 B4**
- [ ] Seats, Probes, Pools, Open Calls mit Erfolgskriterium vorab **[S] 11 B2, B5**
- [ ] Marketplace-Modul in der Desktop-App (standardmässig aus) **[S] 11 B4, 06**
- [ ] Globus-Ansicht (Drahtgitter-Kugeln für Pools und Open Calls) und Constellation-Knoten für Licensees/Labore **[S] 13**
- [ ] Royalty-Ledger, Aufteilung, Auszahlungen über Zahlungsanbieter mit KYC **[S] 11 B6**
- [ ] Forschungsprogramm-Infrastruktur (Studien-Zustimmung, Methoden-Vorregistrierung) **[S] 11 B8**
- [ ] Beweis-Test B9 durchgeführt und veröffentlicht **[S] 11 B9**

✔ Abnahme: alle Teil-B-Tests grün auf einer Staging-Umgebung mit erfundenen Akten; externer Audit bestanden; Beweis-Test veröffentlicht. Erst dann der erste echte Seat.

---

## Phase 12 – Launch-Filme (erst nach Abnahme von Phase 7; bei Bedarf erneut nach Phase 8–11)

Start frühestens, wenn Phase 7 abgenommen ist. Nichts hiervon wird vorgezogen. Für Funktionen aus Phase 8–11 kann die Phase später erneut laufen (neue Stile/Varianten). **Videos werden nie automatisch veröffentlicht:** sie landen als Dateien in `promo/out/`; Posten nur nach ausdrücklichem OK des Menschen pro Video und Plattform.

**Promo Studio (Werkzeug `promo/`, CLI `cortex promo …`)**
- [ ] Drehbuch-Format `promo/scripts/<name>.yaml`: Format (9:16 1080×1920, 16:9 1920×1080, 1:1 1080×1080), Länge, Musik-Datei, Shots (App-Ansicht + Kamera-/Interaktions-Anweisungen + Dauer in Beats), Text-Karten (Wort/Satz, Zeitpunkt in Beats, Stil) **[S] 18 §2**
- [ ] Beat-Analyse: Tempo und Beat-Zeitpunkte → `beats.json`; alle Schnitte und Texte rasten auf Beats ein **[S] 18 §2**
- [ ] Aufnahme der **echten App** im Aufnahme-Modus (feste Fenstergrösse je Format, Cursor ausgeblendet oder eigener sauberer Cursor, nur Demo-Akte geladen, fester Zufalls-Seed, steuerbarer Takt statt Systemuhr), Bild für Bild bei 60 fps; Steuerung über die vorhandenen Fenster-Tools (`show_view`, `highlight`, `set_period`, Kamera-Lesezeichen) und `cortex demo <name>`; Log der App-Befehle je Shot **[S] 18 §2, 09 Demo-Film**
- [ ] Die echte Akte ist während der Aufnahme gesperrt **[S] 18 §1, Test 3**
- [ ] Kinetic-Typografie und Schnitt: fette weisse Typo 7–11 % der Bildhöhe, hartes Einblenden mit Scale-Punch 103 % → 100 % in 120 ms, harte Schnitte auf Beats, Ansichtswechsel als echter Morph der App, Glitch-Frames ≤ 4 Frames, sichere Zonen der Plattformen frei, Endkarte mit Wortmarke (Wartelisten-Hinweis nur, wenn es eine gibt) **[S] 18 §4**
- [ ] Komposition: Shots + Text-Karten + Übergänge, einheitliche Farbe, Ausgabe H.264 (Reels/TikTok) und ProRes (Archiv) **[S] 18 §2**
- [ ] Musik: eigene oder ordentlich lizenzierte Tracks mit Lizenz in `promo/music/LICENSES.md`; optional prozedurale Musik-Engine (deterministisch aus Seed, 120–150 BPM); nie geschützte Songs ohne Lizenz; Lautheit −14 LUFS **[S] 18 §5**
- [ ] Automatische Prüfung `cortex promo check`: Schwarzbilder, Frame-Duplikate/Ruckler, Text in unsicheren Zonen je Plattform-Profil, Lautheit, Länge, Beat-Treue ±1 Frame **[S] 18 §2, Tests 5–8, 14**
- [ ] Ausgabe `promo/out/<name>_<format>.mp4` + Vorschaubild + Text-Vorschlag für Beschreibung und Hashtags (nur Vorschlag) **[S] 18 §2**
- [ ] Schnittstellen: `cortex promo list`, `cortex promo render <script.yaml> [--format 9x16|16x9|1x1]`, `cortex promo check <video.mp4>`; MCP-Tool `promo_render(script, format)` (nur lokal, nur Dateien) **[S] 18 §7**

**Die acht Stile als Drehbuch-Vorlagen**
- [ ] A Brain Edit · B Nervous System Reveal · C Pulse / Dashboard · D Council / Agents · E Code Swarm · F Never Again (Lessons) · G Proof · H All in one – je 9:16 und 16:9, Varianten über Ansichten, Paletten, Themes und Texte **[S] 18 §3**
- [ ] **I Polymath (19):** drei Gegenstimmen als grosse weisse Text-Karten in Anführungszeichen (eigene Formulierungen), harte Schnitte auf Range-Treemap, Fields × Time, Bridges-Bündel, Lineage-Baum, Bubbles und Node-Gehirn in Sunset-Palette, ein einzelnes Wort in Palettenfarbe über dem Bridges-Bündel, Ende „cortex shows where your fields meet.“; 15–20 s; 9:16 und 16:9 **[S] 19 §6**

**Regeln, die für jede Einstellung gelten**
- [ ] Echt: jede Einstellung ist eine Aufnahme der laufenden App auf der Demo-Akte (fiktive Person, als Demo erkennbar), nie ein Mock-up, nie die echte Akte **[S] 18 §1**
- [ ] Ehrlich: keine Funktion, die es nicht gibt; keine erfundenen Nutzerzahlen, Preise oder Zitate echter Personen; jede Zahl in Text-Karten stammt aus der Demo-Akte (gekennzeichnet) oder hat eine Quelle in `12_pulse_dashboard.md`; keine fremden Marken, Logos oder Personen im Bild **[S] 18 §1, Tests 10–11**
- [ ] Kritiker-Subagent bewertet jedes Video gegen die Stil-Beschreibung; unter 8/10 nachbessern **[S] 18 §2**
- [ ] Wochenbericht `promo/REPORT.md` (fertige Videos, Kritiker-Note, offene Punkte); Veröffentlichen entscheidet der Mensch **[S] 18 §6**

✔ Abnahme: alle 14 Tests aus `18_promo_videos.md` grün – jede der 8 Vorlagen rendert in 9:16 und 16:9; zwei Renders mit gleichem Seed und gleicher Musik sind bildgleich (Hash der Frames); jeder Schnitt und jede Text-Karte liegt ±1 Frame auf einem Beat; keine Ruckler bei 60 fps; kein Text in unsicheren Zonen; Lautheit −14 LUFS ±1; Musik lizenziert oder prozedural; keine erfundenen Zahlen, keine fremden Marken; Kritiker ≥ 8/10 je Video; **nichts wurde hochgeladen**.

