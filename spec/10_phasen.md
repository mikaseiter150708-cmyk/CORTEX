# 10 – Bauphasen als Aufgabenlisten

Jede Phase ist eine abhakbare Liste. Reihenfolge innerhalb einer Phase ist die empfohlene Bau-Reihenfolge. Eine Phase gilt erst als abgeschlossen, wenn

- jede Aufgabe abgehakt ist,
- alle Tests aus den „Tests & Abnahme“-Abschnitten der genannten Spec-Dateien, soweit sie diese Phase betreffen, grün sind,
- die allgemeine Definition of Done aus `01_vision_prinzipien.md` erfüllt ist (Build, Clippy ohne Warnungen, tsc strict, ESLint, Unit-, Integrations- und End-to-End-Tests, keine Konsolenfehler, Screenshots, Kritiker ≥ 8/10, Performance-Budgets, **RAM-Budgets aus `20_wenig_ram.md` per `scripts/ramcheck.mjs`**),
- die komplette Testsuite aller früheren Phasen erneut grün ist (Regression),
- `docs/PROGRESS.md` den ehrlichen Stand mit Testzahlen enthält.

Legende: **[S]** = Spec-Datei mit den Details.

---

## Phase 0 – Vorbereitung

- [ ] Alle Spec-Dateien gelesen, `docs/PLAN.md` geschrieben (Architektur auf einer Seite, Modulgrenzen, Reihenfolge, Risiken, offene Fragen) **[S] 00_START.md**
- [ ] Alle Abschnitte „Schema-Ergänzungen“ aus allen Spec-Dateien gesammelt und gegen `03_datenmodell.md` abgeglichen; Konflikte in `docs/DECISIONS.md` entschieden **[S] 03**
- [ ] Repository angelegt: Monorepo-Struktur, Lizenzdatei, `.editorconfig`, `rustfmt.toml`, `clippy.toml`, ESLint/Prettier, `tsconfig` strict **[S] 07**
- [ ] CI-Pipeline (Build, Lint, Tests, später Bundle) läuft grün auf einem leeren Gerüst **[S] 07**
- [ ] Demo-Akte-Generator als erstes Werkzeug (deterministisch mit Seed, 50.000 Records über 9 Monate, 7 Spaces, 40 Projekte, Korrektur-Momente, Widersprüche, Directions, Dead Ends) **[S] Kurzfassung §16, 05**
- [ ] Test-Fixtures-Ordner mit erfundenen Beispieldateien für jede Import-Quelle **[S] 04**

✔ Abnahme: CI grün, Generator erzeugt reproduzierbar dieselbe Akte (gleicher Seed → gleicher Hash), Plan liegt vor.

---

## Phase 1 – Fundament + Siegel

**Shell & Speicher**
- [ ] Tauri-2-App startet, Fenster mit den vier Zonen (A Sidebar, B lens-Panel, C Canvas, D Detail) als statisches Layout exakt nach Design-Tokens **[S] 08**
- [ ] Design-Tokens als CSS-Variablen, Fonts eingebunden (Inter, JetBrains Mono), Standard-Theme Black **[S] 08**
- [ ] SQLCipher-Datenbank, Schlüssel im macOS-Schlüsselbund, Migrationssystem, alle Kern-Tabellen aus `03_datenmodell.md` **[S] 03, 06**
- [ ] Akte-Ordner mit Rechten 700, Spotlight-Ausschluss, Prüfung FileVault und Cloud-Ordner **[S] 06**
- [ ] Hintergrund-Dienst (launchd-Agent) mit IPC zur App **[S] 07**

**Ledger**
- [ ] `ledger_entries` mit Hash-Kette, exakte Serialisierung, Salt-Erzeugung, Append-only-Trigger **[S] 06**
- [ ] Tagesblöcke mit Merkle-Baum, Fingerprint, Zustandsautomat open → sealed **[S] 06**
- [ ] Zeitstempel (OpenTimestamps + RFC 3161), standardmässig aus, nach Einschalten: stamped, Upgrade von pending zu confirmed **[S] 06**
- [ ] `cortex verify` und eigenständiges `cortex-verify` **[S] 06, 07**
- [ ] Manipulationstests: ein Byte in Eintrag, Salt, Block oder Token ändern → Verify rot **[S] 06**

**Erster Import**
- [ ] Job-Queue mit Prioritäten, Pause, Fortsetzen nach Neustart, Fortschritt **[S] 04**
- [ ] Claude-Code-Importer inkl. Live-Beobachtung, Authorship-Markierung, claimed_at/sealed_at **[S] 04**
- [ ] Redaction vor dem Speichern abgeleiteter Daten und vor jedem Versand **[S] 04, 06**
- [ ] Dedupe und Re-Export-Erkennung **[S] 03, 04**
- [ ] FTS5-Volltextsuche, Records-Liste in Zone C (vorläufig), Suchfeld in Zone A mit Verlaufslinie **[S] 03, 08**

✔ Abnahme: 10.000+ Records importiert, Suche < 150 ms, erster Block gestempelt und mit `cortex-verify` auf einem anderen Rechner geprüft, alle Manipulationstests rot wie erwartet, Layout entspricht den Tokens (Screenshot-Vergleich).

---

## Phase 2 – Der Nebel

**Engine**
- [ ] WebGL2-Renderer mit instanced Points, ein Draw-Call, Sprite mit additivem Blending **[S] 09**
- [ ] WebGPU-Compute-Pfad mit Feature-Erkennung und Rückfall auf WebGL2 **[S] 09**
- [ ] GPU-Partikelsimulation (Positionen/Geschwindigkeiten auf der GPU), Curl-Noise-Drift, Federn **[S] 09**
- [ ] Layout-Worker (d3-force, d3-hierarchy, Polar, Stack, UMAP) mit Transfer von Float32Arrays **[S] 09**
- [ ] GPU-Picking, Hover-Tooltip mit Hover-Pfad, Boxed Labels mit Kollisionsvermeidung **[S] 08, 09**
- [ ] Post-Processing: Bloom, DOF, Velocity-Stretch, chromatischer Versatz, Korn; Qualitätsregler **[S] 09**
- [ ] Director für Animations-Warteschlange **[S] 09**

**Formen**
- [ ] Anatomy: Gehirn-Mesh, Poisson-Sampling, Krone + Hirnstamm + Rückenmark, Qualle/Neuron-Look, Atmen **[S] 09**
- [ ] **Anatomie-Grundlage (16):** echte Anatomie aus dem lizenzierten Atlas (Z-Anatomy, CC BY-SA 4.0) per reproduzierbarem headless Blender-Skript aufbereitet (Regionen, LOD, Krümmung/AO gebacken), Modelle in `assets/anatomy/` mit eigener LICENSE, Quelle im About; **alles aus Nodes, vom Modell selbst ist nichts zu sehen** (Entscheidung des Menschen, D-031): Struktur-Nodes auf den Atlas-Oberflächen; Aufbau wie die ursprüngliche Anatomy-Form (Krone, Hirnstamm, Rückenmark, ein Nervenast pro Quelle), nur das Gehirn selbst ist das echte Atlas-Gehirn aus Nodes (D-033), per Normalen beleuchtet, nicht zählend und nicht anklickbar, dazu die Daten-Nodes (Notes auf der Rinde, Originale entlang Mark und Nerven); Regler `Structure ↔ Data` im VIEW-Drawer; ersetzt die stilisierte Anatomy-Form **[S] 16 Teil 2, 09 §5.1**
- [ ] **Kamera (16):** freier Orbit für jede Form (Maus, Trackpad, Leertaste), Zoom auf den Cursor, Rollen, Pan, Trägheit (Stillstand nach ~1,2 s; Calm halb, Off keine), Pitch ±89°, Mindestabstand zur Hüllkugel, Tastatur (Pfeile 15°/90°, `0`, `F`, `T`, `⌥1–6`), Doppelklick-Fokus, Orientierungs-Würfel (A/P/L/R/S/I bei Anatomie), Labels stets lesbar, Kamera-Lesezeichen **[S] 16 Teil 1**
- [ ] Folders mit rauschenden Partikel-Bändern, Clusters 2D/3D, Spheres, Grid **[S] 09**
- [ ] Morph-System (Punkt-Zuordnung, Stagger, Strömungsfeld, Einrasten), 2D ↔ 3D, Kamera **[S] 09**
- [ ] ARRANGEMENT-Slider Anatomy ↔ lens **[S] 09**

**UI drumherum**
- [ ] lens-Panel mit allen Sektionen (ARRANGEMENT, FORM, Frage/Antwort, Toggles, ANSWERS-Platzhalter, AXES, WHAT SHOWS, MERGE AND FOLD, SAVED TABLES, SPACES-Tabelle) **[S] 08**
- [ ] Detail-Spalte D mit Note, Belegen, Versionen **[S] 08**
- [ ] Mini-Histogramm mit Brush und Zeit-Scrubbing **[S] 08, 09**
- [ ] Einstellungs-Drawer rechts **[S] 08**

**Animationen dieser Phase**
- [ ] Boot, Geburt des Gehirns, Morphs mit Schwärmen, Klick-Schockwelle, Maus-Magnetismus, Suche-Welle, Zeit-Scrubbing, Panels mit Text-Scramble und Split-Flap **[S] 09**
- [ ] Motion Full / Calm / Off und macOS „Bewegung reduzieren“ **[S] 09**
- [ ] `cortex demo <name>` für jede dieser Animationen **[S] 07, 09**

✔ Abnahme: 100k Demo-Punkte bei 60 fps (M1), 200k im WebGPU-Pfad, kein Frame > 16,7 ms im Standard-Modus, jede Animation als Video aufgenommen, Kritiker ≥ 8/10 für Optik **und** Bewegung. Spec 16: Tests 2–6, 8, 9, 12, 13, 16, 22, 23 grün; Test 7 im WebGL2-Pfad (≥ 45 fps) gemessen.

---

## Querschnitt – Sicherheit CLI und Socket (sofort, vor allem anderen)

- [ ] Aufrufer-Erkennung im Dienst (Peer-PID, Vorfahren, Code-Signatur, Agenten-Katalog), Klassen `app`, `cli:human`, `cli:<agent>`, `cli:unknown` **[S] 23 §2**
- [ ] `own_profile()` ohne Auto-Freigabe, `x-cortex-tty` ignoriert, `allow` nur mit geprüftem `la_proof`, Wege nach draussen nur mit Touch ID über die App **[S] 23 §3**
- [ ] `api.token` nur im Speicher, alte Datei löschen, CLI nur über Socket **[S] 23 §3.5**
- [ ] Rückblick-Skript `scripts/audit_cli_reads.mjs`, Abschnitt in `docs/SECURITY.md` **[S] 23 §4**

✔ Abnahme: alle 12 Tests aus `23_cli_freigabe_sicherheit.md` grün; Gate grün.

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

- [ ] Alle übrigen Importer aus `04_import.md` mit Fixtures und Tests **[S] 04**
- [ ] Record Live (Menüleisten-Schalter), Bring-in-Hub, Request an Export mit Downloads-Watcher, „Not mine“, Ausschlussregeln **[S] 04, 08**
- [ ] Chunking, Embeddings (lokal und API), Modellwechsel = Re-Embedding-Job **[S] 04, 05**
- [ ] Modi API / lokal / No AI, Budget-Wächter, Kostenvoranschlag vor grossen Läufen **[S] 05**
- [ ] Klassifizieren (Kind, Space, Project) **[S] 05**
- [ ] Entitäten & Fakten, Entity-Resolution, bi-temporale Facts, Widersprüche → Inbox **[S] 05**
- [ ] Lessons-Erkennung (explizit, implizit, positiv), Zusammenführung, Konfidenz **[S] 05**
- [ ] Preferences, Decisions, Directions, Dead Ends, Outcomes **[S] 05**
- [ ] Notes schreiben und inkrementell aktualisieren, Markdown-Vault mit Frontmatter, Obsidian-Rücksync als amend **[S] 03, 05**
- [ ] Auto-Ordner, Inbox, Tagging-Schemas mit Schätzung und Ja **[S] 05**
- [ ] Ansichten: Lessons, Inbox, Directions & Dead Ends, Ledger, Files, Spaces **[S] 08**

✔ Abnahme: Gold-Datensatz aus `05_gedaechtnis_recall.md` erreicht die dort festgelegten Werte; Stichprobe von 20 echten Lessons ≥ 80 % korrekt; Original-Worte nachweislich unverändert.

---

## Phase 4 – Verbindung zur KI

- [x] Recall-Engine komplett (Hybrid-Suche, RRF, Re-Ranking, Packer, Format, Logging) **[S] 05**
- [x] MCP-Server stdio + Streamable HTTP mit allen Tools, Resources, Prompts **[S] 07**
- [x] Touch-ID-Freigabe pro Agent, Berechtigungen pro Space **[S] 06, 07**
- [ ] Set-Up-Bildschirm mit Ein-Klick-Einrichtung aller gefundenen Agenten, Copy Config **[S] 07, 08**
- [x] Claude-Code-Hooks (SessionStart, UserPromptSubmit, PreToolUse, Stop/SessionEnd) **[S] 07**
- [x] `cortex` CLI mit allen Befehlen **[S] 07**
- [x] „Your AI“-Spalte, Talk-to-it-Befehle mit Banner und Undo, Tutorial-Modus 1–6 **[S] 08**
- [x] Ask the corpus mit Belegen, Recall Log, Memory Inspector **[S] 05, 08**
- [ ] Animationen: KI denkt (neuronales Feuern, Suchlicht, grosses Zitat), KI antwortet (Linien zu Quellen), neue Lesson (pinker Blitz), Undo rückwärts **[S] 09**

- [ ] **Carry over** (Recall-Modus, Prompt, Resource, CLI, Kontextmenü, Talk-to-it, Vorschau-Blatt, Copy-Einstellung, Echo-Regel in 04 §7.2) **[S] 25**
- [ ] **Eingebaute KI (offline):** Modellwahl per Messung + Katalog, Download nur nach Klick (fortsetzbar, SHA-256), Hilfsprozess `cortex-llm` (Unix-Socket, ohne Netz), `BuiltinProvider`, `memory.local_engine`, nur während Jobs geladen, Speicherdruck, Eval pro Aufgabe mit Rückfall auf No AI, Onboarding- und Settings-Teil **[S] 22, 05, 20**

✔ Abnahme: In Claude Code wird eine bekannte Lesson automatisch eingespielt und befolgt (Video); Recall < 300 ms p95; alle MCP-Tools mit Vertrags-Tests grün. Eingebaute KI: alle 16 Tests aus `22_eingebaute_ki.md` grün, Werte in `docs/BUILTIN_AI.md`.

---

## Phase 5 – Antworten

- [ ] **Prüfdatum für Hypothesen** (Spalten, Parser, Modal-Felder, Inbox-Vorschlag, J9-Ausnahme, Filter `Due`, Zählung, Satz in 09 §6.17) **[S] 24**
- [ ] Alle ANSWERS: Stream, Flow, Chord, Clock, Calendar, Returns, Lifelines, Balance, Waves, Columns, Bars, Ranks, Quiet, Strata, Seals, Origins, Directions **[S] 09**
- [ ] Klartext-Fragen und -Antworten aus echten Daten je Ansicht **[S] 09**
- [ ] Table builder mit sechs Formen, Saved Tables, Export CSV/PNG/SVG **[S] 08, 09**
- [ ] Themes (6) und Paletten (7) **[S] 08**
- [ ] Wasserzeichen hinter Kreis-Ansichten, Hover-Pfad, Suchlicht in allen Ansichten **[S] 09**
- [ ] **Alle Ansichten drehbar (16):** jede Antwort-Ansicht (Columns, Calendar, Chord, Clock, Waves, Table builder, Pulse-Kacheln mit Grafik) liegt als Ebene im Raum und bekommt beim Kippen Tiefe (Säulen → Quader, Linien → Bänder, Kreise → Ringe); Startansicht frontal, `0`/Doppelklick zurück **[S] 16 Teil 1, 09**
- [ ] Pulse-Ansicht: Sidebar-Eintrag zwischen Numbers und Timeline (`⌘5`), Hero-Band, 12-Spalten-Kachelraster, Ticker, Wall-Modus `⇧⌘P` **[S] 12**
- [ ] Pulse-Kacheln aus lokalen Daten (TOKENS_TODAY, SPEND_MONTH, SPEND_BY_AGENT, CONTEXT_SAVED, MISTAKES_AVOIDED, RECALL_LATENCY, CACHE_HIT, INGEST_RATE, ACTIVITY_HEATMAP, SESSIONS_LIVE, TOOLS_TOP, MODELS, LEDGER, MEMORY_GROWTH, BRAIN_HEALTH) mit Quelle/Berechnung im Hover **[S] 12, 08**
- [ ] Tabelle `pulse_minutely` mit minütlichem Aggregations-Job (13 Monate Aufbewahrung), `cortex pulse [--json]`, MCP-Tool `usage_summary` **[S] 12, 03, 07**
- [ ] Theme „Blueprint“ (hell, technischer Poster-Look: Papierweiss, fast schwarze Haarlinien, Orange/Bernstein-Akzent, abgedunkelte Datenpaletten, Partikel dunkel auf hell ohne additives Blending) **[S] 14, 08, 09**
- [ ] Theme „CRT“ (Graublau, Phosphor-Text, OFL-Bitmap-Schrift, Scanlines, Wölbung, Bloom, Flimmern; bei Motion Calm/Off ohne Flimmern und Wölbung) **[S] 14, 08, 09**
- [ ] **Range-Ansichten (19):** Gebiete pro Eintrag (`fields`, `record_fields`: automatisch klassifiziert, Taxonomie ~40 Gebiete, erweiterbar, 1–3 Gebiete je Eintrag mit Gewicht, unabhängig von Spaces/Ordnern) und die fünf neuen ANSWERS – **Range** (Treemap Gebiet → Projekt → Note, Flächen proportional zur Anzahl, mit Partikeln gefüllt, Klick zoomt), **Bridges** (Linienbündel Gebiete → Brücken-Notes mit Edge-Bundling, Hover zeigt Belege aus beiden Gebieten wörtlich), **Fields × Time** (Matrix Gebiete × Wochen/Monate, Brücken als Marker), **Transfers** (Bögen von Gebiet A früh zu Gebiet B spät mit Zeitabstand), **Lineage** (Baum der Vorläufer einer Idee über Gebiete); je Klartext-Frage und -Antwort; alle drehbar nach 16; gefüllte Blasen-Variante von Clusters mit Gebiet als Farbe als Standardform im Gehirn-Kontext; funktionieren mit allen Paletten (Referenz: Sunset/Lava) **[S] 19 §1, §2, §5**

✔ Abnahme: Jede Ansicht beantwortet ihre Frage mit korrekten Zahlen (gegen SQL-Referenzabfragen geprüft), Kritiker ≥ 8/10. Spec 19: Tests 1–7 und 9 grün. Pulse: Tests 1, 3, 4, 8–10, 13, 14, 17, 18, 20 aus `12_pulse_dashboard.md` grün. Themes Blueprint/CRT: Tests 13 und 15 aus `14_code_swarm_themes.md` grün. Spec 16: Test 1 für alle Ansichten dieser Phase grün.

---

## Phase 6 – Lebendig

- [ ] Konsolidierung („Schlaf“) inkl. Brücken zwischen fernen Gedanken **[S] 05**
- [ ] Verstärkung & Vergessen **[S] 05**
- [ ] Morning Brief (Today) **[S] 08**
- [ ] Proof-Export (`proof.zip` + PDF-Zertifikat), statische Prüf-Webseite **[S] 06**
- [ ] Schnellerfassung `⌥⌘K` mit Tagesnotiz-Logik, Sprache (lokales Whisper) **[S] 04, 08**
- [ ] Write-Editor mit `[[`-Autocomplete und Versionen **[S] 08**
- [ ] Memory-Proxy (Anthropic + OpenAI kompatibel, Streaming) **[S] 07**
- [ ] Selbsterkenntnis-Ansicht (Drifts, Brüche, Comebacks) **[S] 08**
- [ ] Lesson-Replay-Benchmark und LongMemEval-Lauf **[S] 05**
- [ ] Animationen: Siegel-Kristallisation, Zeitstempel-Lichtstrahl, Proof-Falten, Screensaver-Kameraflug, Fehler-Flackern **[S] 09**
- [ ] Pulse: Energie-/Wasser-/CO₂-Schätzungen mit `pricing_energy.json` (Quelle und Datum je Faktor, „no reliable estimate“ ohne Quelle, lokale Modelle aus Laufzeit), Kacheln ENERGY_EST, WATER_EST, CO2_EST mit „≈ estimate“ **[S] 12**
- [ ] Pulse-Hero-Szenen Core, Flow, Beams, Terrain, Burst, Clock und „Auto“-Wechsel alle 45 s mit Morph **[S] 12, 09**
- [ ] Council-Kern: Stufen ARRIVE → RECALL → DECOMPOSE → SOLVE → VERIFY → COMPOSE → ANSWER → LEARN, ein gemeinsamer Recall-Block für alle Modelle, Kreuzprüfung mit lokalem Nachrechnen, Herkunft je Satz, Budget-Schätzung vor jedem Lauf, Abbruch, Space-Regeln pro Anbieter **[S] 13, 05**
- [ ] Modell-Router mit Score pro Modell × Aufgabenart (Bayes-Mittel, „too few“ unter 20 Beobachtungen), Router-Modus für Fragen und Proxy, MCP-Tools `council` und `best_model`, `cortex council` **[S] 13, 07**
- [ ] Ansichten Constellation (Agenten-Netz mit Lichtpunkten) und Pipeline (Spalten je Stufe), `cortex demo constellation|pipeline` **[S] 13, 08, 09**
- [ ] Code Swarm: Datei-Schwarm einer Coding-Sitzung um den Kontext-Kern `CTX`, Karten nach Zugriffen, Folge- und Import-Kanten (TS/JS/Rust/Python/Swift/Go), Kopfleiste, Zeitleiste mit Scrubbing, live mit Einflug, Lesson-/Dead-End-Zeichen, Tabellen `session_files`/`session_file_edges`, MCP `session_swarm`, `cortex swarm <session|--live>` **[S] 14, 04, 07, 09**
- [ ] Agent Ops: Rollen-Dashboard einer Coding-Sitzung (Kennzahl-Reihe, sechs Rollen-Kacheln aus `tool_role_rules`, Terminal-Kachel, Build Pipeline, Verification Matrix, Linien-Emblem), vergangen und live, `cortex ops <session|--live>`, `cortex demo swarm|ops` **[S] 14, 08, 09**

- [ ] **Anatomie-Feinschliff (16, nur Nodes nach D-031):** Licht und Tiefe der Struktur-Nodes (Krümmung/Furchen, Rim, Tiefenunschärfe), AgX-ähnliche Tonkurve; LOD-Überblendung beim Zoomen (Folien des Kleinhirns, Faszikel, Neuronen-Körper); Hover/Klick auf Regionen und Nerven (anatomischer Name + Ordner/Quelle mit Anzahl), Schnitt-Ebene sagittal/koronal/axial, Explosionsansicht `X`, Partikel-Ströme und Recall-Feuern entlang der echten Bahnen, Fallback auf schwacher Hardware mit einmaliger Meldung; Constellation, Code Swarm und Mind Map drehbar **[S] 16 Teil 1–2**

- [ ] **Aktivitätsquellen I (17 A):** Git (eigene Commits, Signaturen), E-Mail (Apple Mail `.emlx`, IMAP lesend, mbox; gesendet = human, empfangen = quoted, Inhalt empfangener Mails nur per Schalter), Kalender (EventKit); jede Quelle einzeln im Bring-in-Hub, standardmässig aus (`activity_sources_policy`), Einschalten im Ledger, Pause als `gap`, Aufbewahrung je Quelle; Day-Ansicht (Zeitstrahl eines Tages, alle Spuren, drehbar) **[S] 17 A, 04, 16**
- [ ] **Gegenprüfung (17 B):** Zeugen (öffentlicher Zeitstempel, DKIM mit archiviertem Schlüssel, signierter Commit und Push-Zeit, Anbieter-Export vs. Live, zweites Gerät, Witness-Signatur Ed25519 mit verifiziertem Schlüssel, Veröffentlichung nur mit Erlaubnis, Kalender), nächtliche Konsistenz-Prüfungen (Uhrensprung > 2 min, Kettenvergleich, widersprüchliche Duplikate, Lücken ohne `gap`), Belegstärke 0–5 mit Siegel-Strichen und Zeugen-Liste, Zeugen im Proof-Paket **[S] 17 B, 06**

- [ ] **Range-Kennzahlen, Recall und MCP (19):** Brücken (Note, Direction oder Gespräch mit Belegen aus ≥ 2 Gebieten; erweiterte Tabelle `bridges`) und Transfers (gleicher Kern, Embedding-Ähnlichkeit > 0,8, zeitlich versetzt; Tabelle `transfers`) erkennen; Kennzahlen `RANGE` (aktive Gebiete 30 Tage / 12 Monate, normierte Entropie), `BRIDGES` (neue Brücken des Monats mit Link zur stärksten), `TRANSFERS` (mit mittlerem Zeitabstand) im Today-Screen und in Pulse – ohne Bewertung „gut/schlecht“; Recall liefert bei einer Frage in Gebiet B höchstens 2 als „from another field“ markierte Einträge aus anderen Gebieten im Budget; MCP-Tools `bridges(topic?)` und `range(period)`; Council kann „cross-field“ als Prüfkriterium nutzen **[S] 19 §3, §4**

✔ Abnahme: Benchmark zeigt messbar weniger wiederholte Fehler mit CORTEX als ohne; Proof eines Eintrags wird auf einem fremden Rechner ohne CORTEX als gültig bestätigt. Pulse: Tests 2, 5–7, 11, 12, 15, 16, 19 aus `12_pulse_dashboard.md` grün, Hero-Szenen als Video aufgenommen. Council: Tests 1–9, 11–13, 19, 20 und für Constellation/Pipeline Test 18 aus `13_council_agenten.md` grün. Code Swarm/Agent Ops: Tests 1–11, 14, 17–20 aus `14_code_swarm_themes.md` grün. Spec 16: Tests 1, 7, 10, 11, 14, 15, 17–21, 24 grün. Spec 17: Tests 1–8, 16, 19 grün (Test 16 für die Quellen dieser Phase). Spec 19: Test 8 grün; Kennzahlen stimmen mit SQL-Referenzabfragen überein.

---

## Phase 7 – Ausliefern

- [ ] „What can leave this Mac“, alle Sicherheits-Checks (Touch-ID-Sperre und Anmeldung schon im Block „Startfilm und Anmeldung“) **[S] 06, 21**
- [ ] Backup/Export/Restore **[S] 03, 06**
- [ ] **Preservation Package, Grundstufe (17 C1, C4):** Archiv-Export in offenen Formaten (`records/` JSON Lines mit Feldbeschreibung, `notes/` Markdown, `media/` offen + Original, `ledger/`, `witnesses/`, `README.txt` EN + DE, `verify/` mit Rust- und abhängigkeitsfreiem Python-Prüfer, `manifest-sha256.txt` + `bagit.txt`), SQLite optional beigelegt; Prüfung auf einem Rechner ohne CORTEX; `hash_alg` im Ledger **[S] 17 C, 06**
- [ ] Onboarding mit Geburts-Animation, Bring-in-Hub komplett, Menüleisten-App **[S] 04, 08, 09**
- [ ] Chrome-Erweiterung **[S] 04, 07**
- [ ] Settings komplett **[S] 08**
- [ ] `.dmg` (universal, macOS 13+), Signierung/Notarisierung vorbereitet, Updater **[S] 07**
- [ ] README (EN + DE), Installationsanleitung inkl. „Trotzdem öffnen“ **[S] 07**
- [ ] Demo-Film 9:16 und 16:9 im Aufnahme-Modus **[S] 09**

✔ Abnahme (Definition of Done des Produkts): frischer Mac → Installation → Set Up → Record Live → Gehirn wächst → Frage mit korrekten Quellen → Claude Code befolgt Lesson → Proof auf anderem Rechner gültig → alle Ansichten ohne Konsolenfehler → Demo-Film. Alles in unter 5 Minuten bis zum ersten wachsenden Gehirn. Spec 17: Tests 9–11 grün, Preservation Package ohne CORTEX geprüft.

---

## Phase 8 – Superset I (Denken & Lernen)

- [ ] Canvas (offenes `.canvas`-Format) **[S] 02**
- [ ] Collections & Typen mit Standard-Typen **[S] 02**
- [ ] Outliner-Modus, adressierbare Blöcke **[S] 02**
- [ ] Studio: Bericht und Präsentations-Gliederung über eine Auswahl (Audio, Mind Map, Lernkarten, Quiz → Notebooks und Learn aus 15) **[S] 02, 15**
- [ ] **Learn** (Anki-Klasse): Decks, Note Types (Basic, Reversed, Type-in, Cloze inkl. verschachtelt, Image Occlusion, Definition, Lesson, eigene mit Anki-Vorlagensyntax), Planer FSRS (Ziel-Erinnerungsrate, Optimierung ab 1.000 Reviews) und SM-2 wählbar, Lernschritte, Tageswechsel 04:00, Bury/Suspend/Flag/Leech, Filter-Decks, Cram, Anki-Suchsyntax **[S] 15 A1–A3**
- [ ] Learn: Karten aus der Akte (Note, Lesson, Highlight, Entity, Notebook, PDF, Gespräch) nur als Vorschläge in Review, mit Beleg-Zitat, Qualitätsregeln und Duplikat-Prüfung **[S] 15 A4**
- [ ] Learn: Abfrage-Bildschirm (Tastatur komplett, Umdreh-Animation, Quellen-Chip), Statistiken im CORTEX-Look, Vergessens-Färbung im Gehirn **[S] 15 A5–A6, 09**
- [ ] Learn: `.apkg`/`.colpkg`-Import (mit Reviews, Planer-Zustand, Medien), `.apkg`-Export, CSV/TSV, AnkiConnect-kompatible lokale API, MCP `make_cards`/`due_cards`/`review_stats` **[S] 15 A7, 07**
- [ ] **Notebooks** (NotebookLM-Klasse): Quellen-Sammlung als Ansicht auf die Akte, Chat nur aus aktivierten Quellen mit Fussnoten, Quellen-Leitfaden, Audio-Übersicht (Skript mit Quellen, lokale Stimme oder eigener ElevenLabs-Key, Unterbrechen und fragen), Folien-Übersicht, Mind Map, Lernkarten & Quiz, Leitfaden/FAQ/Zeitstrahl/Briefing, Vergleich, „Was fehlt?“, Teilen **[S] 15 B**
- [ ] Research (Akte + Web, getrennte Quellen) **[S] 02**
- [ ] Reader mit Highlights; Daily Review läuft über Learn (Highlight → Cloze-Karte) **[S] 02, 15**
- [ ] Globaler Launcher `⌥Space` **[S] 02**
- [ ] Plugin-API mit Sandbox und Rechten **[S] 02, 07**
- [ ] Importer für alle Vergleichs-Tools **[S] 02, 04**
- [ ] Lab-Ansichten Candidates (Kandidaten-Fäden mit Dial-Instrumenten) und Hypothesen-Baum, `cortex demo candidates|tree` **[S] 13, 09**
- [ ] Scoreboard (Modell-Vergleich im Editorial-Stil, Serifenschrift nur hier und in Studio-Berichten), `cortex demo scoreboard` **[S] 13, 08**
- [ ] Session Spectrum (Partikel-Fächer je Sitzung, Abstand = Zeit, Winkel = Ereignisart, Ereignis-Log, Small Multiples), `cortex demo spectrum` **[S] 14, 09**
- [ ] CRT-Retro-Start: Brief Zeile für Zeile aus echten Tageszahlen (neue Einträge, Lessons, Siegel-Status), per Klick abbrechbar, `cortex demo crt-boot` **[S] 14, 09**

✔ Abnahme: Für jede Funktion Vergleich mit dem Original-Tool an derselben Aufgabe (Screenshots nebeneinander) und ehrliche Liste, wo CORTEX noch schlechter ist; LongMemEval-Ergebnis veröffentlicht. Council-Ansichten: Tests 10, 14–18 aus `13_council_agenten.md` grün. Spectrum und CRT-Start: Tests 12 und 16 aus `14_code_swarm_themes.md` grün. Learn und Notebooks: Tests 1–25 aus `15_lernen_notebooks.md` grün (Test 2 als dokumentierter manueller Anki-Import); Vergleich Learn ↔ Anki und Notebooks ↔ NotebookLM an derselben Aufgabe.

---

## Phase 9 – Superset II (Alltag & Geräte)

- [ ] Meetings (mit Aufnahme-Hinweis), Tasks, Kalender, Journal **[S] 02**
- [ ] Screen Memory (opt-in, Ausschlussliste, Auto-Löschung) **[S] 02, 06**
- [ ] Publish **[S] 02**
- [ ] Ende-zu-Ende-Sync über selbst gewählten Ordner **[S] 02, 06**
- [ ] iPhone-Begleiter (SwiftUI) **[S] 02**
- [ ] Windows- und Linux-Builds **[S] 07**

- [ ] **Aktivitätsquellen II (17 A):** Dokument-Versionen (FSEvents, Hash je Version, Text voll), Shell-Verlauf (strenge Redaction), Browser (nur nach ausdrücklicher Erlaubnis, sonst keine Leseversuche), Design & Medien (Metadaten, optionale Beschriftung); Verdichtung hochfrequenter Quellen zu Tages-Zusammenfassungen; Day-Ansicht mit allen Quellen **[S] 17 A**

✔ Abnahme: Eine Woche Eigennutzung ohne anderes Notiz-/Gedächtnis-Tool, jede vermisste Funktion notiert und geschlossen. Spec 17: Tests 16–18 grün.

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

- [ ] **Bewahrung vollständig (17 C2–C5):** 3-2-1-Assistent („Your record exists in 1 place. Add 2 more.“) mit Ende-zu-Ende-verschlüsselten externen Kopien (Schlüssel aus 11 A1, Shamir-geteilt), monatliche Fixity mit Wiederherstellung aus gesunder Kopie, Ledger-Eintrag und `BRAIN_HEALTH`, Medienalter-Warnung, Re-Stamping mit neuem `hash_alg` über datierten Übergangs-Eintrag, Migrationsbericht, Legacy-Paket mit Preservation Package, Hinterlegung mit Sperrfrist **[S] 17 C, 11 A8**

✔ Abnahme: alle Teil-A-Tests aus `11_custody_marktplatz.md` grün; ein kompletter lokaler Probe-Durchlauf (Zweck → Lesung in der Sandbox → Gate → Freigabe → Receipt → Audit) als Video aufgenommen. Spec 17: Tests 12–15 und 20 grün.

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

**Die Stile als Drehbuch-Vorlagen (A–H aus 18, I aus 19)**
- [ ] A Brain Edit · B Nervous System Reveal · C Pulse / Dashboard · D Council / Agents · E Code Swarm · F Never Again (Lessons) · G Proof · H All in one – je 9:16 und 16:9, Varianten über Ansichten, Paletten, Themes und Texte **[S] 18 §3**
- [ ] **I Polymath (19):** drei Gegenstimmen als grosse weisse Text-Karten in Anführungszeichen (eigene Formulierungen), harte Schnitte auf Range-Treemap, Fields × Time, Bridges-Bündel, Lineage-Baum, Bubbles und Node-Gehirn in Sunset-Palette, ein einzelnes Wort in Palettenfarbe über dem Bridges-Bündel, Ende „cortex shows where your fields meet.“; 15–20 s; 9:16 und 16:9 **[S] 19 §6**

**Regeln, die für jede Einstellung gelten**
- [ ] Echt: jede Einstellung ist eine Aufnahme der laufenden App auf der Demo-Akte (fiktive Person, als Demo erkennbar), nie ein Mock-up, nie die echte Akte **[S] 18 §1**
- [ ] Ehrlich: keine Funktion, die es nicht gibt; keine erfundenen Nutzerzahlen, Preise oder Zitate echter Personen; jede Zahl in Text-Karten stammt aus der Demo-Akte (gekennzeichnet) oder hat eine Quelle in `12_pulse_dashboard.md`; keine fremden Marken, Logos oder Personen im Bild **[S] 18 §1, Tests 10–11**
- [ ] Kritiker-Subagent bewertet jedes Video gegen die Stil-Beschreibung; unter 8/10 nachbessern **[S] 18 §2**
- [ ] Wochenbericht `promo/REPORT.md` (fertige Videos, Kritiker-Note, offene Punkte); Veröffentlichen entscheidet der Mensch **[S] 18 §6**

✔ Abnahme: alle 14 Tests aus `18_promo_videos.md` grün – jede der 8 Vorlagen rendert in 9:16 und 16:9; zwei Renders mit gleichem Seed und gleicher Musik sind bildgleich (Hash der Frames); jeder Schnitt und jede Text-Karte liegt ±1 Frame auf einem Beat; keine Ruckler bei 60 fps; kein Text in unsicheren Zonen; Lautheit −14 LUFS ±1; Musik lizenziert oder prozedural; keine erfundenen Zahlen, keine fremden Marken; Kritiker ≥ 8/10 je Video; **nichts wurde hochgeladen**. Spec 19: Test 10 grün (Vorlage I rendert in 9:16 und 16:9 und besteht `cortex promo check`).
