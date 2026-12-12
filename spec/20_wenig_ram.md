# 20 – Wenig RAM, voller Look

> Nachtrag, verbindlich für alle Phasen ab sofort (auch rückwirkend für den bereits gebauten Code aus Phase 1–3). Wunsch des Menschen: **CORTEX darf nur sehr wenig Arbeitsspeicher belegen, behält aber alle Funktionen und den ganzen Look.** Das heisst: Nichts wird gestrichen, keine Ansicht wird hässlicher, die Partikelzahl im Standard sinkt nicht. Gespart wird bei der Technik, nicht beim Erlebnis. Diese Datei gilt vor den älteren Speicherzahlen in `04` (Import ≤ 600 MB), `07` (Dienst < 400 MB), `09` (Undo-Schnappschüsse, Such-Worker) und `16` (GPU ≤ 600 MB). Verweise: Qualitätsregler `09` §1.15, Prozesse `07` §1, Recall-Caches `05`, Import-Streaming `04`.

## 1. Was gemessen wird

- **Messgrösse:** `phys_footprint` (das, was die Aktivitätsanzeige als „Speicher“ zeigt), **summiert über alle Prozesse der App**: Dienst `cortex`, Tauri-Hauptprozess, WebKit-`WebContent`, WebKit-`GPU` und WebKit-`Networking`, die zu CORTEX gehören, plus laufende `cortex mcp`-Brücken. Auf Apple Silicon ist GPU-Speicher normaler Arbeitsspeicher und zählt voll mit.
- **Werkzeug:** `scripts/ramcheck.mjs` startet die App mit der Demo-Akte, spielt die Szenarien aus §2 deterministisch ab (`scripts/demo.mjs`), liest die Prozess-Familie per `footprint --json` bzw. `proc_pid_rusage` und schreibt `docs/RAM.md` (Tabelle pro Szenario: Mittel, Spitze, je Prozess). Die Werte werden nach 10 s Ruhe gemessen; Spitzen werden während der Szenarien jede 250 ms abgetastet.
- **Referenzgeräte:** MacBook Air M1 8 GB (Mindestziel) und das Gerät des Menschen (M2 Pro). Die Budgets gelten auf beiden Geräten.
- **Gate:** `scripts/gate.sh` ruft `ramcheck` auf; ein Szenario über Budget macht das Gate rot. Jede Phase muss die Budgets halten (Teil der Definition of Done).

## 2. Budgets (Demo-Akte 100.000 Records, Standard-Qualität, Retina-Vollbild)

| Zustand | Budget gesamt | Bemerkung |
|---|---|---|
| **Hintergrund**: Fenster zu, nur Menüleiste, Dienst, Hooks, MCP | **≤ 45 MB** | kein WebView-Prozess läuft |
| Jede zusätzliche `cortex mcp`-Brücke (eine pro KI-Sitzung) | **≤ 4 MB** | reine stdio ⇄ Socket-Weiterleitung |
| **Fenster offen, Gehirn in Ruhe** (Idle-Animation läuft) | **≤ 220 MB** | |
| **Fenster offen, Volllast** (Morph, Shockwave, Bloom, Suche, Panel offen) | **≤ 300 MB** Spitze | |
| Fenster minimiert, verdeckt oder Bildschirm aus (nach 5 s) | **≤ 130 MB** | Render-Schleife steht |
| Ansichtswechsel durch alle Ansichten nacheinander | kein Anstieg > 10 MB nach dem 3. Durchlauf | Leck-Test |
| Akte mit 1.000.000 Records, Gehirn in Ruhe | **≤ 320 MB** | |
| Import ChatGPT-Export 1 GB | Dienst **+ ≤ 200 MB** über Ruhewert | statt 600 MB aus `04` |
| Embedding-Job läuft | **+ ≤ 70 MB**, 60 s nach Ende zurück auf Ruhewert | Modell wird entladen |
| Eingebaute KI arbeitet (Spec 22 §5) | **+ Modelldatei + ≤ 350 MB** (Kontext-Cache und Puffer), 60 s nach Job-Ende zurück auf den Ruhewert | ohne Job 0 MB: kein `cortex-llm`-Prozess |
| Transkription (whisper) | nur während des Jobs geladen, danach zurück auf Ruhewert | Modellwahl nach freiem RAM (§3.4) |
| 8 Stunden offen, Demo-Akte wächst per Simulation um 5.000 Records | Endwert ≤ Startwert + 25 MB | Langzeit-Leck-Test |

Lokale KI-Modelle in Ollama oder ähnlichem laufen in deren eigenem Prozess und zählen nicht zu CORTEX. Die App zeigt sie in Settings → Advanced aber getrennt an, damit nichts versteckt wird.

## 3. Wie das erreicht wird (ohne etwas wegzunehmen)

### 3.1 Prozesse

- **Fenster zu = WebView weg.** Schliesst der Mensch das Fenster, wird der WebView zerstört, nicht nur versteckt. Der Dienst und die Menüleiste laufen weiter (die Menüleiste ist native Tauri-/AppKit-UI, kein WebView). Beim Öffnen: Fenster in ≤ 400 ms sichtbar, mit gespeicherter Kamera, Ansicht und Panel-Zustand; die Partikel-Positionen kommen aus einem Schnappschuss (`viz_snapshot.bin`, per `mmap` gelesen), sodass das Gehirn sofort in der letzten Form steht und die Geburts-Animation nicht nochmal laufen muss (ausser der Mensch will sie).
- **`cortex mcp` bleibt dünn:** keine eigene Datenbank-Verbindung, kein Index, keine Modelle; nur Weiterleitung an den Dienst über den Unix-Socket (`07` §1). Gleiches gilt für `cortex hook`.
- **Ein Dienst für alles:** Proxy, MCP-HTTP, Jobs, Watcher und Recall laufen im selben Dienst-Prozess. Es gibt keine zusätzlichen Hilfsprozesse im Ruhezustand.

### 3.2 Dienst (Rust)

- **Allocator:** `mimalloc` mit aktivem Zurückgeben freier Seiten an das System (Purge nach Lastspitzen), oder `jemalloc` mit Hintergrund-Purge. Entscheidung per Messung in `docs/DECISIONS.md`.
- **Threads:** Tokio mit höchstens 2 Worker-Threads im Ruhezustand, Blocking-Pool begrenzt auf 4, Stack 512 KiB.
- **SQLite:** eine Schreib- und höchstens zwei Leseverbindungen; `cache_size` pro Verbindung 4 MB; Lesen über `mmap_size` (Seiten aus der Datei zählen nicht als eigener schmutziger Speicher); `temp_store = FILE` für grosse Sortierungen; `PRAGMA shrink_memory` nach grossen Jobs.
- **Vektor-Index** bleibt auf Platte (sqlite-vec). Abfragen lesen nur die nötigen Seiten.
- **Caches** aus `05`/`07` bekommen feste Obergrenzen in Byte (nicht nur in Einträgen) und werden beim Speicherdruck-Signal (§3.6) geleert: Lessons/Prefs/Decisions/Dead Ends ≤ 20 MB, Query-Embeddings ≤ 1 MB, Projekt-Erkennung ≤ 1 MB.
- **Modelle nur bei Bedarf:** Das Embedding-Modell (`multilingual-e5-small`) wird als **int8-quantisierte** ONNX-Datei gebündelt, erst beim ersten Bedarf geladen und nach 60 s ohne Anfrage entladen. Für Recall-Anfragen ohne geladenes Modell gilt das Kaltstart-Budget aus `05` (Vektor-Kanal wartet, die anderen Kanäle laufen sofort). Die Ergebnisqualität muss gegen fp32 im Recall-Benchmark aus `05` innerhalb von 1 Prozentpunkt liegen, sonst bleibt fp16.
- **Import und Jobs** streamen wie in `04` beschrieben; Batches werden nach dem Schreiben sofort freigegeben; nie die ganze Datei im Speicher.

### 3.3 Oberfläche (WebView, React)

- **Ein einziger Grafik-Kontext.** Alle Partikel-Ansichten, Mini-Vorschauen, das Gehirn und die Promo-Aufnahme teilen **einen** WebGL2-/WebGPU-Kontext und **ein** Canvas. Kleine Vorschauen (z. B. im Navigator) werden als Scissor-Viewports im selben Kontext gezeichnet oder als einmal gerenderte Standbilder, nie mit eigenem Kontext.
- **Keine doppelten Kopien:** Nach dem Hochladen in GPU-Puffer werden die CPU-Kopien (`ArrayBuffer`) freigegeben. Anatomie-Daten (`assets/anatomy`) werden nur in den benötigten Sample-Sets geladen und nach dem Upload verworfen.
- **Render-Ziele sparsam:** Bloom als Mip-Kette ab **halber Auflösung**, Format `RGBA16F` nur wo nötig, sonst `R11G11B10F`/`RGBA8`; Zwischenziele werden zwischen Durchgängen wiederverwendet (Ping-Pong-Pool) statt pro Effekt neu angelegt. Bei verdecktem oder minimiertem Fenster werden alle Post-Effekt-Ziele freigegeben und beim Zurückkommen in einem Frame neu angelegt.
- **Undo-Rückwege** (`09`, bisher bis zu 3 × 34 MB auf der GPU): Es bleibt nur der letzte Rückweg als GPU-Kopie. Ältere werden als Rezept gespeichert (Layout-Seed, Ziel-Form, Filter, Kamera) und beim Rückgängigmachen neu berechnet. Für den Menschen sieht Undo genau gleich aus.
- **Such-Worker** (`09` §Suche, bisher 30–60 MB): Der Trigramm-Index wandert in den Dienst (SQLite-FTS5 mit Trigramm-Tokenizer). Im WebView bleibt nur ein kompakter Präfix-Index der Titel (FST oder sortierte Arrays, ≤ 8 MB bei 100k). Das Ziel < 16 ms pro Tastendruck bleibt bestehen und wird gemessen.
- **Viz-Store** (56 Byte pro Objekt) bleibt in Typed Arrays, nie als JS-Objekte pro Record. Workers teilen Daten per `SharedArrayBuffer` (dafür setzt das Tauri-Protokoll COOP/COEP) oder übergeben Transferables, nie per Kopie. Höchstens 2 Worker; ein Worker ohne Arbeit beendet sich nach 30 s.
- **Listen, Tabellen und Texte** sind virtualisiert: nur sichtbare Zeilen existieren im DOM. Texte holt die Oberfläche gezielt (`viz_text`, LRU begrenzt auf 2.000 Einträge und 4 MB).
- **Schriften:** Inter und JetBrains Mono als woff2-Teilmengen (Latin + Latin-Ext + benötigte Zeichen), keine vollständigen Schriftfamilien.
- **Bilder und Vorschauen** (Notes, Notebooks, Canvas): Thumbnails in passender Grösse vom Dienst, Originale nur im Detailfenster, danach freigeben.
- **React:** keine globalen Stores mit ganzen Record-Listen; Zustand hält IDs, Inhalte kommen aus Caches mit Obergrenze.

### 3.4 Transkription und andere grosse Modelle

- whisper wird nur für die Dauer eines `transcribe`-Jobs geladen. Modellwahl nach **freiem** Speicher beim Start des Jobs: ≥ 3 GB frei → `large-v3-turbo` (quantisiert q5), sonst `small` (q5); der Mensch kann das in Settings fest einstellen. Nach dem Job wird das Modell sofort entladen.
- Gleiches Muster für jedes spätere lokale Modell (OCR, Bild-Embeddings, Sprachausgabe): laden bei Bedarf, entladen nach Ruhe, nie beim App-Start.

### 3.5 Look bleibt gleich

- Der Qualitätsregler (`09` §1.15) wählt die Stufe weiterhin nach Bildrate und Gerät, **nicht** nach RAM im Normalbetrieb. Die Standard-Partikelzahlen bleiben (Q5 250k … Q0 30k).
- **Prüfung:** Für alle Signature-Animationen (`09` Demo-Liste) und alle Ansichten werden Referenz-Aufnahmen vor und nach den Speicher-Änderungen deterministisch gerendert (`demo.mjs --deterministic`). Bildvergleich: SSIM ≥ 0,98 pro Frame im Mittel, kein Frame unter 0,95; Bloom bei halber Auflösung darf nur im Rahmen dieser Werte abweichen. Zusätzlich bewertet der Kritiker-Subagent beide Fassungen blind; die neue Fassung darf nicht schlechter bewertet werden.

### 3.6 Speicherdruck

- Der Dienst hört auf das macOS-Speicherdruck-Signal (`DISPATCH_SOURCE_TYPE_MEMORYPRESSURE`). Bei „warn“: Caches leeren, Modelle entladen, SQLite `shrink_memory`. Bei „critical“ zusätzlich: Hintergrund-Jobs pausieren.
- Die Oberfläche bekommt das Ereignis und gibt Undo-Kopie, Thumbnails und Post-Effekt-Ziele frei. **Erst bei „critical“** und nur solange der Druck anhält, darf sie eine Qualitätsstufe tiefer gehen; danach kehrt sie von selbst zurück. Die Statuszeile zeigt dann kurz „Saving memory“.

### 3.7 Sichtbar für den Menschen

- Settings → Advanced zeigt den aktuellen Speicher von CORTEX (gesamt und je Prozess, Zahlen wie in §1 gemessen), die Budgets aus §2 und getrennt davon externe Modelle.
- `cortex doctor` meldet Überschreitungen der Budgets mit dem Prozess, der sie verursacht.

## 4. Rückwirkende Aufgaben (jetzt, vor dem Weiterbau von Phase 3)

1. `scripts/ramcheck.mjs` bauen, Ist-Werte aller Szenarien aus §2 messen und in `docs/RAM.md` eintragen (vorher-Stand).
2. Referenz-Aufnahmen für den Look-Vergleich (§3.5) mit dem aktuellen Stand rendern und ablegen.
3. Die grössten Posten aus der Messung zuerst angehen (erwartet: WebView mit mehreren Kontexten oder Render-Zielen in voller Auflösung, Undo-Kopien, Such-Index, Modell beim Start geladen, Fenster-zu ohne WebView-Abbau).
4. Nach jeder Änderung neu messen und den Look-Vergleich laufen lassen; Ergebnis in `docs/RAM.md` (nachher-Stand) und Entscheidung in `docs/DECISIONS.md`.
5. `ramcheck` ins Gate aufnehmen.

## Schema-Ergänzungen

Keine neuen Tabellen. Einstellungen in `settings`: `ram.transcribe_model` (`auto` | `small` | `large-v3-turbo`), `ram.show_external_models` (bool).

## Tests & Abnahme

1. `ramcheck` misst alle Szenarien aus §2 und alle liegen im Budget, auf M1 8 GB und M2 Pro.
2. Fenster schliessen: der WebContent-Prozess endet innerhalb von 2 s; Hintergrund ≤ 45 MB.
3. Fenster wieder öffnen: sichtbar in ≤ 400 ms, gleiche Kamera, gleiche Ansicht, Gehirn steht sofort.
4. Zehn gleichzeitige `cortex mcp`-Brücken zusammen ≤ 40 MB.
5. Nur ein WebGL-/WebGPU-Kontext existiert zu jeder Zeit (Test-Hook zählt Kontexte).
6. Ansichten-Rundlauf dreimal: kein Anstieg > 10 MB nach dem dritten Durchlauf.
7. 8-Stunden-Test: Endwert ≤ Startwert + 25 MB.
8. Embedding-Modell: geladen erst bei Bedarf, entladen 60 s nach letzter Anfrage (Prozess-Speicher sinkt messbar); Recall-Benchmark mit int8 innerhalb 1 Prozentpunkt von fp32.
9. whisper ist ausserhalb eines `transcribe`-Jobs nicht geladen.
10. Speicherdruck-Simulation (`memory_pressure -S -l warn`/`critical`): Caches und Modelle werden freigegeben, Qualität sinkt nur bei „critical“ und kehrt danach zurück.
11. Look-Vergleich: SSIM ≥ 0,98 im Mittel, kein Frame < 0,95, Kritiker bewertet die neue Fassung nicht schlechter.
12. Bildrate unverändert: Frame-Statistik der Signature-Animationen (Median, p95) nicht schlechter als vorher.
13. Suche: < 16 ms pro Tastendruck bei 100k Records nach dem Umzug des Trigramm-Index.
14. Import 1 GB: Dienst ≤ Ruhewert + 200 MB, Dauer nicht mehr als 10 % langsamer als vorher.
15. Settings → Advanced zeigt Speicher je Prozess; Werte stimmen mit `ramcheck` auf ±5 MB überein.
