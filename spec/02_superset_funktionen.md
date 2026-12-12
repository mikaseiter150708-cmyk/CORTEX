# 02 – Superset-Funktionen (Phase 8–9) und Zukunftskonzept

> Teil der CORTEX-Spezifikation. Baut Kurzfassung §1b, §10 Punkte 15–25 und §18 aus. Datenbank-Ergänzungen stehen gesammelt am Ende unter „Schema-Ergänzungen“. Import-Details aller Quellen stehen in `04_import.md`, MCP/CLI-Grundlagen in `07_mcp_cli_proxy_technik.md`, Bildschirm-Details in `08_design_bildschirme.md`.

---

## 0. Geltung und gemeinsame Regeln

### 0.1 Phasen

| Funktion | Phase | Abschnitt |
|---|---|---|
| Canvas board | 8 | §3 |
| Collections & Typen | 8 | §4 |
| Outliner-Modus | 8 | §5 |
| Studio | 8 | §6 |
| Research | 8 | §7 |
| Reader + Daily Review | 8 | §8 |
| Launcher `⌥Space` | 8 | §9 |
| Plugin-API | 8 | §10 |
| Meetings | 9 | §11 |
| Tasks | 9 | §12 |
| Kalender | 9 | §13 |
| Journal | 9 | §14 |
| Screen Memory | 9 | §15 |
| Publish | 9 | §16 |
| Sync | 9 | §17 |
| iPhone-Begleiter | 9 | §18 |
| Später (NICHT JETZT) | – | §19 |

Keine dieser Funktionen wird begonnen, bevor Phase 1–7 alle Gates aus `01_vision_prinzipien.md` §4 erfüllt (Prinzip P13b).

### 0.2 Sechs Regeln für jede Superset-Funktion

1. **Eine Akte, viele Ansichten.** Text liegt nur in `records` bzw. `notes`. Superset-Tabellen speichern Zustand (Position einer Karte, Fälligkeit einer Aufgabe, Lernkarten-Intervall), nie eine zweite Kopie des Textes. Ausnahme mit Begründung: generierte Studio-Ausgaben (eigene Artefakte, §6) und Screen-Memory-Rohtext (flüchtiger Cache, §15).
2. **Jede Schreibaktion ist ein Ledger-Eintrag.** Neue Karte mit Text, Highlight, Randnotiz, Aufgabe, Journal-Eintrag, Meeting-Transkript: alles wird ein Record mit Ledger-Eintrag (`author` korrekt). Reine Layout-Änderungen (Karte verschoben, Spalte breiter) sind **keine** Ledger-Einträge.
3. **Headless-Parität.** Jede Funktion hat API-Routen, CLI-Befehle und MCP-Tools (Liste je Abschnitt; Aufnahme in den Katalog von `07_mcp_cli_proxy_technik.md`).
4. **Datenschutz-Matrix.** Jede Funktion nennt, was das Gerät verlassen kann. Grundsatz: Standard aus, Space-Rechte gelten, versiegelte Kategorien nie.
5. **„Warum besser als das Original“** steht als Satz in jedem Abschnitt und wird vor dem Bau in `docs/SUPERSET.md` übernommen (P14).
6. **Vergleichstest.** Abnahme Phase 8/9: Für jede Funktion dieselbe Aufgabe im Original-Tool und in CORTEX, Screenshots nebeneinander, ehrliche Liste „wo CORTEX schlechter ist“ in `docs/SUPERSET.md`.

### 0.3 Datenschutz-Matrix aller Superset-Funktionen

| Funktion | Kann das Gerät verlassen | Bedingung | Nie |
|---|---|---|---|
| Canvas board | KI-Vorbefüllung: Titel + Auszüge der gewählten Einträge | Space `all`, Anbieter gewählt | versiegelte Kategorien |
| Collections | Feldwert-Vorschläge: Auszüge der Belege | wie oben | Kontaktdaten anderer Personen |
| Outliner | nichts | – | – |
| Studio | Auszüge der Auswahl an KI; Skript an Sprach-Dienst (nur wenn externe Stimme gewählt) | Space `all`; TTS-Weg eingeschaltet | Medical-Inhalte an externe Stimme |
| Research | Frage (redigiert) an Suchdienst; Frage + Web-Auszüge + gewählte eigene Auszüge an KI | Weg `WebSearch` an; Space `all` für eigene Auszüge | Akte als Ganzes |
| Reader | Abruf der gespeicherten URL | Klick `Save` (Mensch löst aus) | Highlights |
| Meetings | nichts (Transkription lokal); Zusammenfassung optional an KI | Space `all` | Audio |
| Tasks | nichts; Erkennung optional per KI | Space `all` | – |
| Kalender | nichts | – | Teilnehmernamen an KI |
| Journal | nichts | – | Fotos, Ort |
| Screen Memory | nichts | – | alles (auch nicht an KI mit `all`) |
| Publish | nichts automatisch (Dateien landen im Ordner) | Mensch lädt selbst hoch | – |
| Sync | verschlüsselte Pakete in gewählten Ordner | Sync an | Klartext, Schlüssel |
| iPhone | verschlüsselte Pakete über Sync-Ordner | Sync an | – |
| Plugins | nur deklarierte Domains | Recht `network` vom Menschen erteilt | Akte-Inhalt an nicht deklarierte Ziele |

---

## 1. Vergleichs-Tools: was sie können, was CORTEX übernimmt

Jede Zeile beschreibt das Funktionsbild des Originals (Stand 2026, so wie es Nutzer kennen), was CORTEX übernimmt (mit Abschnitt), was bewusst **nicht** übernommen wird, und den Import-Weg (`04_import.md`). Namen fremder Tools erscheinen in CORTEX nur als Bezeichnung einer Quelle oder eines Import-Formats, nie als Teil einer CORTEX-Funktion.

### 1.1 Notizen und Wissensgraph

**Obsidian**
- Funktionsbild: lokale Markdown-Dateien in einem Vault-Ordner; `[[Wikilinks]]`, Backlinks, ungelinkte Erwähnungen; Graph-Ansicht; Canvas (`.canvas`, offenes JSON-Format); Daily Notes mit Vorlagen; Tags, Frontmatter-Properties; Suche mit Operatoren; Community-Plugins und Themes; Block-Referenzen `^id`; Embeds `![[…]]`; Publish und Sync als Zusatzdienste.
- CORTEX übernimmt: denselben Vault (Notes als `.md` mit Frontmatter, Kurzfassung §3), Backlinks und ungelinkte Erwähnungen in der Detail-Spalte, `.canvas`-Format (§3), Daily-Notes-Einstellungen für die Schnellerfassung (Kurzfassung §10.12), Block-Referenzen `^id` (§5), Embeds beim Rendern, Plugin-API (§10), Publish (§16), Sync (§17).
- Nicht übernommen: Theme-Marktplatz (CORTEX hat 6 Themes und 7 Paletten), CSS-Snippets durch Nutzer.
- Import: Ordner-Import mit Wikilinks, Tags, Frontmatter, Canvas-Dateien, Attachments.
- Besser: Ordnet sich selbst, Graph trägt 100.000 Punkte flüssig, jede Notiz ist datiert und beweisbar, und dieselben Notizen gehen als Gedächtnis an jede KI.

**Notion**
- Funktionsbild: Seiten aus Blöcken; Datenbanken mit Properties (Text, Zahl, Select, Multi-Select, Datum, Person, Relation, Rollup, Formel, Checkbox, URL); Ansichten Table, Board, Calendar, Timeline, Gallery, List; Vorlagen; Teamseiten mit Rechten; KI-Assistent; Webseiten-Veröffentlichung.
- CORTEX übernimmt: Collections mit Ansichten Table, Board, Calendar, Gallery, List (§4); Feldtypen inklusive Relation (`entity_ref`) und Rollup (Zählung/Summe, §4.4); Vorlagen für Typen; Publish.
- Nicht übernommen: Teamseiten und Mehrbenutzer-Rechte (CORTEX ist persönlich), Timeline-Ansicht als eigene Collection-Ansicht (dafür Answer **Lifelines** und Kalender), freie Formel-Sprache (nur feste Rollups, um Fehlerquellen zu vermeiden).
- Import: Markdown+CSV-Export (Datenbanken → Typ + Entities), optional API mit Token des Menschen.
- Besser: Collections füllen sich aus der eigenen Akte selbst, mit Belegen, und bleiben lokal.

**Tana**
- Funktionsbild: Outliner mit Knoten; Supertags machen Knoten zu Objekten mit Feldern; Live-Suchabfragen als Knoten; Sprach-Erfassung; KI-Befehle auf Knoten.
- CORTEX übernimmt: Typen mit Feldern (§4), Outliner (§5), gespeicherte Abfragen als Collection-Filter, Spracherfassung (Schnellerfassung, iPhone).
- Nicht übernommen: frei programmierbare Befehls-Ketten auf Knoten (dafür Plugins).
- Import: JSON-Export (Knoten → `note_blocks`, Supertags → Typen).
- Besser: Typen werden aus der Akte vorgeschlagen statt von Hand modelliert, und jeder Block ist ein datierter Eintrag.

**Capacities**
- Funktionsbild: objektbasierte Notizen (Person, Buch, Seite, Idee …) mit Eigenschaften; Tagesnotizen; Graph; Medien-Objekte.
- CORTEX übernimmt: Standard-Typen (§4.3), Tagesnotiz, Medien als Records.
- Import: Markdown-Export mit Objekt-Typ im Frontmatter.
- Besser: Objekte entstehen automatisch aus Gesprächen, mit Beleg und Gültigkeitszeitraum.

**Logseq / Roam Research**
- Funktionsbild: Outliner, jeder Block adressierbar, Block-Referenzen und -Embeds, Daily Journal als Startseite, bidirektionale Links, Abfragen, Lernkarten aus Blöcken.
- CORTEX übernimmt: Outliner-Modus mit Block-IDs, Referenzen, Embeds (§5); Journal als Tagesansicht (§14); Lernkarten im Studio (§6.4).
- Import: Logseq-Markdown-Ordner (`id::`-Properties → Block-IDs), Roam-JSON.
- Besser: Blöcke sind zugleich versiegelte, beweisbare Einträge; Lernkarten tragen Quellen.

**Heptabase**
- Funktionsbild: Whiteboards mit Karten, Karten erscheinen auf mehreren Boards, Abschnitte/Gruppen, Verbindungen, PDF-Annotation auf dem Board, Tagesjournal.
- CORTEX übernimmt: Canvas board mit lebendigen Karten (dieselbe Note auf mehreren Boards), Gruppen, Pfeile als echte Links, PDF-Karten mit Highlights aus dem Reader (§3).
- Import: Export als Markdown + Whiteboard-JSON, soweit vorhanden; sonst Notes ohne Positionen.
- Besser: Pfeile werden typisierte Links im Gedächtnis, und die KI kann ein Board zu einer Frage vorbefüllen.

### 1.2 Automatisch ordnende Notiz-Apps

**Mem / Reflect / mymind**
- Funktionsbild: Erfassen ohne Ablegen; KI gruppiert, taggt, findet Verwandtes; tägliche Notizen; Sprachnotizen; Bild-/Link-Sammlung mit automatischer Beschreibung (mymind); Chat über eigene Notizen; teils Ende-zu-Ende-Verschlüsselung.
- CORTEX übernimmt: Auto-Ordner, Auto-Tags, Inbox (Kurzfassung §5.9b), „Related“ in der Detail-Spalte, Ask the corpus, Bild-Einträge mit lokaler OCR-Beschreibung.
- Nicht übernommen: Ordnung, die sich nicht erklären lässt; jede Zuordnung zeigt ihren Grund (`Filed here because: 14 entries mention "pricing"`).
- Import: Markdown-/JSON-Exporte; mymind-Export (Bilder + Metadaten).
- Besser: Jede automatische Ordnung hat Belege und Undo, und nichts liegt in einer fremden Cloud.

### 1.3 Lernen und Quellen-Fragen

**NotebookLM**
- Funktionsbild: Notizbücher aus hochgeladenen Quellen (PDF, Webseiten, Dokumente, Videos); Antworten nur aus diesen Quellen mit Zitaten; Audio-Übersichten als Gespräch zweier Stimmen; Mind Maps; Lernkarten und Quiz; Studienführer; Zeitleisten; Briefing-Dokumente.
- CORTEX übernimmt: Studio mit Audio-Briefing (ein oder zwei Stimmen), Mind Map, Lernkarten mit Spaced Repetition, Quiz, Zeitstrahl, Bericht, Präsentations-Gliederung (§6); Antworten nur aus eigener Akte (Ask the corpus).
- Nicht übernommen: Obergrenze der Quellenzahl pro Notizbuch.
- Import: keiner nötig; Quellen kommen als Dateien/URLs in den Reader.
- Besser: Die Quelle ist das ganze eigene Leben (Gespräche, Notizen, Highlights, Meetings), nicht eine Handvoll hochgeladener PDFs, und alles bleibt lokal.

### 1.4 KI-Gedächtnis

**ChatGPT Memory & Projects / Claude Memory & Projects**
- Funktionsbild: gespeicherte Erinnerungen über Chats hinweg (vom Modell oder auf Wunsch angelegt), Referenz auf frühere Chats, Projekte mit Dateien und Anweisungen, Bearbeiten/Löschen einzelner Erinnerungen, Export.
- CORTEX übernimmt: Import dieser Memories als Preferences/Facts mit Quelle (`04_import.md`), Projekt-Kontext als Project mit Decisions/Lessons, sichtbare und editierbare Erinnerungen (Memory Inspector).
- Nicht übernommen: Gedächtnis, das nur für einen Anbieter gilt.
- Besser: Gehört dem Menschen, funktioniert über alle Anbieter und lokalen Agenten, und jeder Eintrag zeigt seine Quelle.

**Mem0 / Zep (Graphiti) / Letta / Supermemory**
- Funktionsbild: Gedächtnis-Schicht für Agenten über API/SDK; Extraktion von Fakten; zeitlicher Wissensgraph mit Gültigkeiten (Zep/Graphiti); selbst-editierende Memory-Blöcke im Kontext (Letta); Vektor- und Graphsuche; MCP-Server; Konnektoren zu Datenquellen (Supermemory).
- CORTEX übernimmt: bi-temporale Facts, Hybrid-Recall, MCP, Lessons, Dead Ends (Kurzfassung §5–§7).
- Nicht übernommen: Cloud-Betrieb als Standard, Konto-Pflicht.
- Besser: Lokal, mit Lessons und Sackgassen als eigener Objektart, mit Oberfläche für den Menschen und ehrlich veröffentlichtem LongMemEval-Ergebnis.

### 1.5 Recherche und Lesen

**Perplexity**
- Funktionsbild: Web-Suche mit KI-Antwort und nummerierten Quellen; Folgefragen; Recherche-Modus mit vielen Suchschritten; Sammlungen.
- CORTEX übernimmt: Research mit Akte + Web, getrennte Quellenarten (§7).
- Besser: Weiss, was der Mensch schon weiss, verworfen oder entschieden hat, und markiert Widersprüche dazu.

**Readwise Reader / Pocket**
- Funktionsbild: Artikel, PDFs, Newsletter, Feeds speichern; ablenkungsfreies Lesen; Highlights und Notizen; Tags; tägliche Wiederholung alter Highlights; Export zu Notiz-Apps. Pocket wurde 2025 eingestellt, Exporte (HTML/CSV) existieren weiter.
- CORTEX übernimmt: Reader mit Highlights, Randnotizen, Feeds, Daily Review (§8).
- Import: Readwise-Export/API, Pocket-Export, Kindle `My Clippings.txt`.
- Besser: Highlights verbinden sich automatisch mit dem, was der Mensch vorher und nachher dazu gedacht hat.

### 1.6 Meetings, Bildschirm, Aufgaben, Zeit

**Granola / Otter**
- Funktionsbild: Meeting-Aufnahme, Transkript mit Sprechern, KI-Zusammenfassung, Vorlagen, Aufgaben, Kalender-Verknüpfung; teils Bot im Meeting.
- CORTEX übernimmt: lokale Aufnahme (Mikrofon + Systemaudio), lokales Transkript, Sprecher, Zusammenfassung, Decisions, Tasks, Kalender-Verknüpfung (§11).
- Nicht übernommen: Bot, der Meetings betritt.
- Besser: Audio und Transkript bleiben lokal, und Entscheidungen fliessen direkt ins KI-Gedächtnis.

**Rewind / Screenpipe**
- Funktionsbild: kontinuierliche Bildschirm- (und Audio-)Aufzeichnung, Texterkennung, Zeitstrahl-Suche, Ausschluss von Apps.
- CORTEX übernimmt: Screen Memory nur als Texterkennung des aktiven Fensters (§15).
- Nicht übernommen: Bildschirm-Video, dauerhafte Audioaufnahme.
- Besser: Strikt opt-in, sichtbare Pausen, sensible Apps standardmässig ausgeschlossen, automatische Löschung, nichts verlässt den Mac.

**Things / Todoist**
- Funktionsbild: Aufgaben mit Heute/Demnächst/Irgendwann, Projekte, Fälligkeiten, Wiederholungen, Erinnerungen, Schnellerfassung mit natürlicher Sprache.
- CORTEX übernimmt: Tasks mit diesen Listen, Fälligkeiten, einfache Wiederholungen, macOS-Mitteilungen (§12).
- Import: Todoist-CSV/JSON, Things-Export via Datenbank-Kopie (nur lesen).
- Besser: Jede Aufgabe kennt das Gespräch, aus dem sie kam.

**Apple Kalender**
- Funktionsbild: Termine, mehrere Kalender, Einladungen.
- CORTEX übernimmt: Lesen über EventKit, Termine als Anker im Zeitstrahl (§13).
- Besser: „Was war in dem Meeting?“ beantwortet sich aus allem, was um den Termin herum gedacht wurde.

**Raycast / Spotlight**
- Funktionsbild: globaler Tastatur-Launcher, Befehle, Erweiterungen, Datei- und App-Suche.
- CORTEX übernimmt: Launcher `⌥Space` (§9).
- Besser: Antwortet mit eigenem Wissen und Belegen statt mit Websuche.

**Day One**
- Funktionsbild: Tagebuch mit Fotos, Ort, Wetter, Tags, „An diesem Tag“, Verschlüsselung.
- CORTEX übernimmt: Journal (§14).
- Import: Day-One-JSON-Export inklusive Fotos.
- Besser: Tagebuch, Arbeit und KI-Gespräche stehen in einer Zeitlinie, datiert und versiegelt.

### 1.7 Veröffentlichen, Synchronisieren, Mobil

| Original | Funktionsbild | CORTEX | Besser weil |
|---|---|---|---|
| Obsidian Publish / Notion Sites | Notizen als Webseite, Navigation, Graph, eigene Domain | Publish als statischer Export (§16) | Optionaler Datums-Beweis pro Seite, kein Hosting-Zwang |
| Obsidian Sync / iCloud | Geräte-Synchronisation, Versionen, E2E (Obsidian) | Sync über eigenen Ordner, E2E (§17) | Ledger bleibt über Geräte gültig, kein CORTEX-Server |
| Mobile Apps aller Tools | Schnellerfassen, Lesen, Suchen | iPhone-Begleiter (§18) | Dieselbe Akte, dieselben Siegel |

---

## 2. Gemeinsame Bausteine

### 2.1 Auswahl („Selection“) als Eingabe

Studio, Canvas-Vorbefüllung, Research-Eingrenzung und Publish nehmen dieselbe Auswahl-Struktur entgegen:

```ts
type Selection =
  | { kind: "folder"; folderId: string }
  | { kind: "space"; spaceId: string }
  | { kind: "project"; projectId: string }
  | { kind: "period"; from: string; to: string }          // RFC 3339, inclusive from, exclusive to
  | { kind: "search"; query: string; filters?: SearchFilters }
  | { kind: "ids"; ids: ObjectRef[] }                      // explicit records/notes/entities
  | { kind: "collection"; collectionId: string }
  | { kind: "canvas"; canvasId: string };

type ObjectRef = { type: "record" | "note" | "entity" | "lesson" | "decision" | "direction" | "dead_end"; id: string };
```

Jede Auswahl wird vor Verwendung **aufgelöst** in eine Liste von `ObjectRef` (max. 5.000; darüber: Hinweis `Selection is large (12,480 entries). Narrow it or let CORTEX pick the 5,000 most relevant.`). Aufgelöste Auswahlen werden mit Hash gespeichert, damit ein Ergebnis später nachvollziehbar zeigt, woraus es entstand.

### 2.2 Schätzen, bestätigen, ausführen

Jede KI-gestützte Superset-Aktion (Studio-Ausgabe, Canvas-Vorbefüllung, Feldwert-Vorschläge im Batch, Research, Meeting-Zusammenfassung) folgt dem Budget-Wächter (Kurzfassung §5):

1. **Schätzung:** Einträge, Eingabe-Tokens, Ausgabe-Tokens, Kosten (bei Pay-as-you-go), Dauer, Ziel-Anbieter, Spaces mit Rechten.
2. **Bestätigung:** Dialog-Zeile `Uses ~38k tokens · ~0.21 USD · ~40 s · Anthropic · 3 entries held back (sealed)` mit `Run` / `Cancel`. Unter 2.000 Tokens und innerhalb des Budgets kann der Mensch „Don't ask under 2k tokens“ aktivieren.
3. **Ausführung als Job** (`jobs`-Tabelle) mit Fortschritt, abbrechbar.
4. **Ergebnis** mit Provenance; bei Abbruch bleibt nichts Halbes sichtbar.

### 2.3 Lebendige Referenzen

Karten, Collection-Zeilen, Studio-Quellen und Publish-Seiten zeigen immer die **aktuelle** Fassung eines Objekts. Wurde es vergessen (Forget), erscheint an seiner Stelle ein gestalteter Tombstone: `Forgotten on 3 Dec 2026` (hohle Karte, 1-px-Linie gestrichelt), nie ein Fehler.

---

## 3. Canvas board (Kurzfassung §10.15)

**Warum besser als das Original:** Karten sind lebendige Fenster auf dieselbe Akte, Pfeile werden echte Links im Gedächtnis, und die KI kann ein Board zu einer Frage mit Belegen vorbefüllen.

### 3.1 Datenformat

Boards werden als Dateien im offenen JSON-Canvas-Format gespeichert: `<vault>/Canvas/<slug>.canvas`. Die Datei ist die Wahrheit für Positionen; die Datenbank hält einen Index (`canvases`, `canvas_cards`) für Suche und Verknüpfung.

```json
{
  "nodes": [
    {"id": "c1", "type": "file", "file": "Notes/pricing.md", "x": 0, "y": 0, "width": 360, "height": 240},
    {"id": "c2", "type": "text", "text": "Open question: annual plan?", "x": 420, "y": 0, "width": 240, "height": 120,
     "cortex": {"record_id": "rec_01JEX…"}},
    {"id": "c3", "type": "link", "url": "https://example.org/article", "x": 0, "y": 300, "width": 360, "height": 200},
    {"id": "g1", "type": "group", "label": "Phase 1", "x": -40, "y": -60, "width": 760, "height": 640}
  ],
  "edges": [
    {"id": "e1", "fromNode": "c2", "toNode": "c1", "fromSide": "left", "toSide": "right", "label": "relates_to",
     "cortex": {"link_id": "lnk_01JEX…"}}
  ]
}
```

Regeln:
1. Zusätzliche CORTEX-Daten stehen nur im Unterobjekt `cortex`; andere Programme ignorieren es, Obsidian öffnet die Datei unverändert.
2. Kartentypen: `file` (Note oder Datei im Vault), `text` (freier Text = eigener Record, `author = human`), `link` (URL, beim Hinzufügen optional im Reader gespeichert), `group` (Rahmen). CORTEX-spezifische Karten (Record, Lesson, Entity, Direction) werden als `text`-Karte mit `cortex.ref = {type, id}` gespeichert; der `text` enthält eine lesbare Kurzfassung für fremde Programme.
3. Bilder und PDFs sind `file`-Karten auf Dateien im Vault-Ordner `Attachments/`.

### 3.2 Bedienung

| Aktion | Eingabe | Wirkung |
|---|---|---|
| Neues Board | Command Palette `New canvas board` | Leeres Board, Name abgefragt (Inline-Feld) |
| Karte hinzufügen | Ziehen aus Suche, Detail-Spalte, Partikel-Canvas (Punkt mit `⌥` ziehen); Doppelklick auf leere Fläche = Text-Karte | Karte erscheint mit Feder-Animation |
| Pfeil ziehen | Vom Rand einer Karte zur anderen | Link mit `rel = relates_to`; Klick auf Pfeil-Label öffnet Auswahl der Link-Typen (mentions, contradicts, caused, fixed_by, part_of, supersedes) |
| Gruppe | Auswahl + `⌘G` | Rahmen mit Label |
| Zoom / Pan | Trackpad, `⌘+`/`⌘-`, Leertaste halten + ziehen | Weiche Kamera, 0,05×–4× |
| Karte bearbeiten | Doppelklick auf Note-/Text-Karte | Inline-Editor; Speichern = Amend-Eintrag (Note) bzw. neuer Record-Version |
| Karte löschen | `⌫` | Entfernt nur die Karte vom Board; Note/Record bleibt. Pfeil löschen fragt: `Remove arrow only` / `Remove link everywhere` |
| Aufräumen | `Arrange` → `By time`, `By phase`, `By cluster`, `Grid` | Layout-Worker berechnet Positionen, Karten morphen in 800 ms |

### 3.3 KI-Vorbefüllung

Ablauf „Lege alles zu Projekt X als Karte aus, nach Phase sortiert“:
1. Eingabe in Your AI oder Board-Menü `Fill from question…`.
2. CORTEX löst die Auswahl auf (Projekt X → Notes, Decisions, Lessons, Directions, Dead Ends, wichtigste Records; max. 60 Karten).
3. Gruppierung: Phasen aus Lifeline-Analyse des Projekts (Aktivitätslücken > 14 Tage trennen Phasen) oder per KI, wenn Space `all`.
4. Vorschau als halbtransparente Karten; `Keep all` / `Keep selected` / `Discard`.
5. Übernommene Karten und Pfeile tragen `created_by = ai`; Board-Banner `Your AI laid out 48 cards in 4 phases · Undo`.

### 3.4 Zustände und Grenzen

- Leer: Raster aus feinen Punkten, Satz `Drag notes, entries or links here. Or ask: "Lay out everything about …"`.
- Bis 5.000 Karten bei 60 fps (Karten ausserhalb des Sichtbereichs als Rechtecke, Inhalte erst ab 0,4× Zoom gerendert).
- Datei extern geändert (Obsidian): File-Watcher lädt neu; hat der Mensch gleichzeitig in CORTEX verschoben, gewinnt die zuletzt gespeicherte Datei, die andere Fassung wird als `<slug>.conflict-<datum>.canvas` behalten und in der Inbox gemeldet.
- Defekte Datei: Board öffnet im Fehlerzustand mit `Open as text` und der Zeile/Spalte des JSON-Fehlers.

### 3.5 Headless

API `GET/POST /v1/canvas`, `POST /v1/canvas/{id}/cards`, `POST /v1/canvas/{id}/fill`. CLI `cortex canvas new|add|fill|export`. MCP `canvas_create(name)`, `canvas_add(canvas_id, refs[], group?)`, `canvas_fill(question, selection?)`.

---

## 4. Collections & Typen (Kurzfassung §10.16)

**Warum besser als das Original:** Datenbanken füllen sich aus der eigenen Akte selbst, jeder Feldwert hat einen Beleg und ein Gültigkeitsdatum, und Typen werden vorgeschlagen statt von Hand gebaut.

### 4.1 Begriffe

- **Typ** (`entity_types`): Name, Icon-Kürzel (Mono-Buchstabe, kein Emoji), Farbe aus Palette, Felder.
- **Feld** (`entity_type_fields`): Schlüssel, Anzeigename, Feldtyp, Optionen, Pflicht ja/nein, Reihenfolge.
- **Feldwert** (`entity_field_values`): Wert einer Entity für ein Feld, mit `source` (`user`, `ai`, `import`), Konfidenz, Status (`suggested`, `accepted`, `rejected`), Gültigkeit (`valid_from`, `valid_to`) und Provenance.
- **Collection** (`collections`): gespeicherte Abfrage über Entities (Typen + Filter + Sortierung + Gruppierung) mit einer oder mehreren Ansichten.

### 4.2 Feldtypen

| Feldtyp | Speicherung (`value` JSON) | Eingabe | Beispiel |
|---|---|---|---|
| `text` | `"…"` | einzeilig/mehrzeilig | „Head of Design“ |
| `number` | `42.5` | Zahl, Einheit optional in Optionen | 4.8 |
| `date` | `"2026-03-14"` | Datumswahl, natürliche Sprache („next friday“) | |
| `datetime` | `"2026-03-14T09:30:00Z"` | wie oben + Zeit | |
| `select` | `"reading"` | Optionen aus Liste | Status eines Buchs |
| `multi_select` | `["sci-fi","essay"]` | Optionen | Genres |
| `entity_ref` | `{"entity_id":"ent_…"}` oder Liste | Suche nach Entities eines Zieltyps | Autor eines Buchs → Person |
| `url` | `"https://…"` | URL-Prüfung | |
| `checkbox` | `true` | Schalter | |
| `rating` | `0..5` | 5 eckige Kästchen | |
| `duration` | Sekunden | „1h 20m“ | Filmlänge |
| `file` | `{"path":"Attachments/…"}` | Datei aus Vault | Cover |
| `rollup` | berechnet, nicht gespeichert | Optionen: Quelle (`entity_ref`-Feld oder Link-Typ), Aggregat (`count`, `sum`, `min`, `max`, `latest`) | Anzahl Meetings mit dieser Person |

### 4.3 Standard-Typen

Bei Phase-8-Migration angelegt, umbenenn- und erweiterbar, nicht löschbar solange Entities sie nutzen.

| Typ | Felder (Schlüssel: Feldtyp) |
|---|---|
| **Person** | `role: text`, `organization: entity_ref→Company`, `relationship: select(colleague, client, friend, family, mentor, other)`, `first_met: date`, `last_contact: rollup(latest record mention)`, `email: text` (sensibel, nie an KI), `notes_count: rollup(count notes)` |
| **Project** | `status: select(idea, active, paused, done, dropped)`, `started: date`, `ended: date`, `space: select(spaces)`, `goal: text`, `decisions: rollup(count decisions)`, `open_directions: rollup(count directions open)` |
| **Book** | `author: entity_ref→Person`, `status: select(want, reading, read, abandoned)`, `started: date`, `finished: date`, `rating: rating`, `highlights: rollup(count highlights)`, `isbn: text` |
| **Film** | `director: entity_ref→Person`, `year: number`, `watched: date`, `rating: rating`, `duration: duration` |
| **Company** | `industry: text`, `website: url`, `relationship: select(employer, client, supplier, competitor, other)`, `people: rollup(count Person by organization)` |
| **Meeting** | `date: datetime`, `participants: entity_ref→Person[]`, `project: entity_ref→Project`, `decisions: rollup(count)`, `tasks: rollup(count)`, `recording: checkbox` |
| **Idea** | `status: select(open, tested, held, failed, dropped)` (gespiegelt aus `directions`), `first_seen: date`, `space: select`, `outcome: text` |
| **Task** | gespiegelt aus `tasks` (§12): `due: date`, `status`, `origin: entity_ref` |
| **Article** | `url: url`, `author: entity_ref→Person`, `saved: date`, `read: checkbox`, `highlights: rollup(count)` |
| **Place** | `kind: select(city, venue, office, home, other)`, `country: text`, `visits: rollup(count journal days)` |
| **Tool** | `category: select(language, framework, app, service, hardware, other)`, `adopted: date`, `dropped: date`, `verdict: select(keep, avoid, unsure)` |
| **Concept** | `definition: text`, `field: text`, `related: entity_ref→Concept[]` |

### 4.4 KI-Vorschläge für Typen und Felder

1. **Typ einer Entity:** Bei Extraktion (`05_gedaechtnis_recall.md`) wird der Typ vorgeschlagen; Konfidenz ≥ 0,8 → gesetzt mit `source = ai`; 0,6–0,8 → Inbox; < 0,6 → Typ `Concept` oder ohne Typ.
2. **Feldwerte:** Job `fill_fields(type, scope)` liest die Belege jeder Entity und schlägt Werte vor. Vorschläge erscheinen in der Tabelle als graue Geisterwerte mit kleinem `?`; `Enter` akzeptiert, `⌫` lehnt ab (Ablehnung wird gemerkt, siehe `rejected_suggestions` in `01_vision_prinzipien.md`).
3. **Neue Typen:** Konsolidierung meldet „23 entities look like recipes (ingredients, cooking time). Create type Recipe?“ mit vorgeschlagenen Feldern; nur bei ≥ 10 Kandidaten.
4. **Zeitliche Werte:** Ändert sich ein Wert (Rolle einer Person), wird der alte mit `valid_to` geschlossen (bi-temporal wie Facts); die Tabelle zeigt den aktuellen, der Verlauf ist per Klick sichtbar.
5. Feldwerte vom Menschen (`source = user`) werden nie durch KI ersetzt.

### 4.5 Ansichten

| Ansicht | Darstellung | Besonderheiten |
|---|---|---|
| Table | Zeilen = Entities, Spalten = Felder, 1-px-Linien, Mono-Zahlen | Virtualisiert bis 100.000 Zeilen; Spaltenbreite ziehen; Inline-Edit |
| Board | Spalten nach einem `select`-Feld | Karte ziehen ändert Feldwert (Ledger-Eintrag) |
| Calendar | Monat/Woche nach einem `date`/`datetime`-Feld | Einträge ohne Datum in Seitenleiste `No date` |
| Gallery | Kacheln mit `file`-Feld als Bild, sonst Partikel-Miniatur der Entity | |
| List | Einzeilig, gruppiert | Schnellste Ansicht, Standard bei > 2.000 Einträgen |

Filter-Syntax (auch im Suchfeld und per MCP): `type:Book status:reading rating>=4 author:"Ursula" -tag:essay since:2026-01-01`. Sortierung mehrstufig; Gruppierung nach einem Feld. Jede Collection-Ansicht ist als Saved Table exportierbar (CSV, Markdown-Tabelle, JSON).

### 4.6 Export/Frontmatter

Entities mit Typ erscheinen im Vault als Note mit Frontmatter:

```yaml
---
cortex_id: ent_01JEX5…
type: Book
author: "[[Ursula K. Le Guin]]"
status: read
rating: 5
finished: 2026-08-02
---
```

Ändert der Mensch das Frontmatter in Obsidian, übernimmt CORTEX die Werte als `source = user`.

### 4.7 Headless

CLI `cortex types list|add-field`, `cortex collection query 'type:Book status:reading' --json`. MCP `collection_query(filter, sort?, limit?)`, `set_field(entity_id, field, value)` (schreibt `source = ai` als Vorschlag, wenn der Client eine KI ist; nur der Mensch akzeptiert).

---

## 5. Outliner-Modus (Kurzfassung §1b, Logseq/Roam-Zeile)

**Warum besser als das Original:** Jeder Block ist adressierbar wie gewohnt und zugleich ein datierter, beweisbarer Eintrag; Block-Referenzen bleiben gültig, auch wenn der Block später geändert wird, weil jede Fassung erhalten ist.

### 5.1 Modell

- Eine Note kann im Modus `document` (Fliesstext) oder `outline` (Blöcke) bearbeitet werden; Umschalten mit `⌘⇧O`. Die Markdown-Datei bleibt in beiden Modi gültiges Markdown (Outline = verschachtelte Liste `- `).
- Jeder Block hat eine stabile ID `blk_` + 10 Zeichen Base32, in der Datei als Obsidian-kompatibles Suffix ` ^blk-a1b2c3d4e5` gespeichert (nur sobald referenziert oder datiert; vorher nur in der DB, damit Dateien sauber bleiben).
- Tabelle `note_blocks` (Name bewusst nicht `blocks`, das sind die Tages-Siegel). Felder siehe Schema-Ergänzungen.

### 5.2 Versiegelung von Blöcken

Tippen erzeugt nicht pro Tastendruck einen Eintrag. Regel:
1. Ein Block wird **festgeschrieben**, wenn er 2 s nicht geändert wurde, der Cursor ihn verlässt oder die Note geschlossen wird.
2. Festschreiben = Record (Speaker `user`, Kind nach Klassifikation) + Ledger-Eintrag (`add` beim ersten Mal, sonst `amend` mit `refers_to_seq` der Vorfassung).
3. Unveränderter Text (gleicher `content_hash`) erzeugt keinen Eintrag.
4. Verschieben/Einrücken ist Struktur, kein Ledger-Eintrag; die Struktur wird in `note_blocks.parent_id/sort` gespeichert.

### 5.3 Tastatur

| Taste | Aktion |
|---|---|
| `Enter` | Neuer Block gleicher Ebene |
| `Tab` / `⇧Tab` | Einrücken / Ausrücken |
| `⌘↑` / `⌘↓` | Block mit Kindern verschieben |
| `⌘.` | Zuklappen/Aufklappen |
| `((` | Block-Suche, `Enter` setzt Referenz `((blk_…))` (Datei: `[[Note#^blk-…]]`) |
| `!((` | Block-Embed |
| `⌘⇧C` | Block-Referenz kopieren |
| `⌥⌘P` auf Block | `Prove this block` (Proof-Export, Kurzfassung §5.10) |

### 5.4 Anzeige

Links neben jedem Block ein 6-px-Punkt: voll = versiegelt verified, hohl = noch nicht festgeschrieben (während Tippen), Doppelring = referenziert von anderen Blöcken (Hover zeigt Anzahl). Referenzierte Blöcke zeigen eingebettet stets die aktuelle Fassung mit kleinem Hinweis `edited 3 Dec` und Zugang zur referenzierten Fassung.

### 5.5 Headless

MCP `get_block(id, version?)`, `append_block(note_id, text, parent_id?)` (`author = machine`). CLI `cortex block show|append`.

---

## 6. Studio (Kurzfassung §10.17)

**Warum besser als das Original:** Quelle ist die ganze eigene Akte statt einzelner hochgeladener Dateien; jede Aussage jeder Ausgabe trägt einen Beleg; Lernkarten wiederholen sich im Takt des eigenen Vergessens und verbinden sich mit späteren Gedanken.

### 6.1 Ablauf (für alle Formate gleich)

1. Auswahl (§2.1) im Partikel-Canvas, in Suche, Collection oder Ordner → Rechtsklick `Studio ▸` → Format wählen.
2. Optionen-Zeile je Format (siehe unten), Schätzung (§2.2), `Run`.
3. Pipeline: Auswahl auflösen → relevante Auszüge ranken (Recall-Engine, Budget je Format) → Gliederung erzeugen (KI) → Inhalt erzeugen mit Pflicht-Belegen → **Beleg-Prüfung**: jede Aussage muss auf mindestens eine gelieferte Record-/Note-ID zeigen; Aussagen ohne gültigen Beleg werden entfernt, Anzahl entfernter Aussagen erscheint im Ergebnis (`2 statements dropped (no source)`) → Speichern als `studio_outputs`.
4. Ergebnis öffnet sich in der Detail-Spalte bzw. eigener Ansicht `Studio`; im Partikel-Canvas leuchten die verwendeten Quellen.
5. Neu erzeugen mit gleicher Auswahl und neuem Modell erzeugt eine neue Version, alte bleibt.

`No AI`-Modus: Nur Mind Map (aus Clustern/Ordnern), Zeitstrahl, Bericht als strukturierter Auszug (ohne Fliesstext) und Lernkarten aus vorhandenen Highlights/Facts verfügbar; andere Formate zeigen `Needs an AI model. Choose one in Settings → AI.`

### 6.2 Audio-Briefing

| Option | Werte | Standard |
|---|---|---|
| Länge | 3, 8, 15 min | 8 |
| Stimmen | `One voice`, `Two voices (conversation)` | One |
| Stimme | `Local (macOS)`, `Local (model)`, `External (ElevenLabs)` | Local (macOS) |
| Sprache | Sprache der Mehrheit der Quellen oder gewählt | automatisch |
| Fokus | `Overview`, `What changed`, `Open questions`, `Decisions` | Overview |

- Skript: ca. 150 Wörter pro Minute; Abschnitte als Kapitel; Sprecher heissen im Skript `VOICE_A`, `VOICE_B`.
- Synthese: lokal über das System-Sprachsystem (AVSpeechSynthesizer via Swift-Plugin) oder ein lokales TTS-Modell; extern nur, wenn der Weg `TTS` in `What can leave this Mac` eingeschaltet ist und kein Inhalt aus Spaces mit `ai_access ≠ all` im Skript steht.
- Ausgabe: `Studio/<slug>.m4a` (AAC 128 kbit/s, Kapitelmarken), Transkript als Markdown mit Belegen pro Absatz, Dauer-Abweichung ≤ ±15 % von der gewählten Länge.
- Player im CORTEX-Look: Wellenform aus Partikeln, Kapitel als Ticks; beim Abspielen leuchtet im Canvas die Quelle des aktuellen Absatzes.

### 6.3 Mind Map

- Struktur: Baum mit Wurzel (Thema der Auswahl), 3–9 Hauptästen, max. Tiefe 4, max. 150 Knoten. Jeder Knoten: Label (≤ 60 Zeichen), Belege.
- Quelle der Struktur: mit KI Gliederung; ohne KI Cluster + Hub-Notes.
- Darstellung: radial, Partikel-Knoten, Boxed Labels, Klick auf Knoten zeigt Belege. Export: Markdown-Gliederung, OPML, SVG, PNG, und `Open as canvas board`.

### 6.4 Lernkarten mit Wiederholung

- Erzeugung: 10–200 Karten je Lauf; Kartentypen `basic` (Frage/Antwort), `cloze` (Lückentext `{{c1::…}}`), `reverse`. Jede Karte hat Belege; Antworttext stammt nur aus Belegen.
- Wiederholung: Algorithmus **SM-2** (deterministisch, gut testbar) mit diesen Parametern:
  - Bewertung `Again (0)`, `Hard (3)`, `Good (4)`, `Easy (5)`.
  - Startwerte: `ease = 2.5`, `interval = 0`, `reps = 0`.
  - Bei Bewertung < 3: `reps = 0`, `interval = 1` Tag.
  - Sonst: `reps = 1 → interval = 1`, `reps = 2 → interval = 6`, danach `interval = round(interval × ease)`; `ease = max(1.3, ease + 0.1 − (5 − q) × (0.08 + (5 − q) × 0.02))`.
  - Fälligkeit = lokales Datum + `interval` Tage, 04:00 Uhr als Tagesgrenze.
- Tägliche Übung: Ansicht `Review` (auch im Today-Screen als Zeile `12 cards due`), max. 50 neue Karten/Tag (einstellbar). Tastatur: `Space` zeigt Antwort, `1–4` bewertet.
- Wird eine Quelle einer Karte später per Amend korrigiert, wird die Karte als `needs review` markiert; wird sie vergessen, wird die Karte gelöscht.
- Export: CSV (Front, Back, Tags) und Markdown.

### 6.5 Quiz

- 5–50 Fragen, Typen `multiple_choice` (4 Optionen, genau eine richtig), `true_false`, `short_answer`. Falsche Optionen dürfen nicht wahr sein laut Akte (Prüfung: jede falsche Option wird gegen Belege geprüft; Treffer → Option ersetzt).
- Auswertung: sofort pro Frage mit Erklärung und Beleg; Endergebnis `14 / 20 · 70 %`; Ergebnis gespeichert (`quiz_attempts`). `short_answer` wird lokal per Embedding-Ähnlichkeit ≥ 0,82 oder per KI bewertet (gekennzeichnet).

### 6.6 Zeitstrahl

Chronologische Ereignisse aus Auswahl: Decisions, Outcomes, erste Erwähnungen von Entities, Meeting-Termine, Directions. Darstellung horizontal mit Partikel-Dichte als Aktivität; jedes Ereignis klickbar. Ohne KI verfügbar. Export SVG/PNG/Markdown.

### 6.7 Bericht

- Gliederung: Zusammenfassung · Stand · Entscheidungen · Offene Punkte · Lessons · Zeitlinie · Quellen. Länge `1 page`, `3 pages`, `Full`.
- Ausgabe Markdown (Fussnoten `[^n]` mit Record-Verweis) und PDF im CORTEX-Look (Inter/JetBrains Mono eingebettet, A4 und Letter, schwarzer Text auf weiss für Druck, Titelseite mit Datum und optional Fingerprint des Berichts).
- Option `Attach proof`: Der Bericht selbst wird als Record versiegelt; das PDF trägt in der Fusszeile Fingerprint und Datum.

### 6.8 Präsentations-Gliederung

Markdown mit `---` als Folientrenner, 5–25 Folien, pro Folie Titel, 3–5 Stichpunkte (≤ 12 Wörter), Sprechernotizen mit Belegen. Keine Bilder, kein Foliendesign (Ausgabe ist Gliederung, nicht Präsentationsdatei).

### 6.9 Headless

CLI `cortex studio <format> --selection '<json>' --yes`. MCP `studio_create(format, selection, options)` gibt Job-ID zurück, `studio_get(id)`. Schreibt `author = machine`.

---

## 7. Research (Kurzfassung §10.18)

**Warum besser als das Original:** Die Antwort weiss, was der Mensch schon weiss, entschieden oder verworfen hat, trennt eigene Einträge sichtbar von Webseiten und markiert Widersprüche zu früheren Entscheidungen und Sackgassen.

### 7.1 Ablauf

1. **Frage** in der Ansicht `Research` (More-Menü) oder `⌘J` mit Präfix `research:`. Optional Eingrenzung der eigenen Akte (Selection) und Tiefe `Quick` (1 Suchrunde, ≤ 8 Seiten) oder `Deep` (bis 4 Runden, ≤ 30 Seiten).
2. **Vorschau, was das Gerät verlässt:** Liste der Suchanfragen, die gesendet würden (aus der Frage abgeleitet, redigiert, ohne Namen anderer Personen), Ziel-Suchdienst, Ziel-KI. `Search the web` / `Only my record`.
3. **Eigene Akte zuerst:** Recall über die Frage (Budget 6.000 Tokens) → Liste `FROM YOUR RECORD`.
4. **Web:** Suchdienst über die Anbieter-Abstraktion (`WebSearch`-Purpose; Anbieter wählbar, Key im Schlüsselbund). Seiten werden lokal geladen, per Readability extrahiert, in Chunks zerlegt; nur die relevantesten Chunks gehen zusammen mit der Frage an die KI.
5. **Synthese** mit Pflicht-Zitaten im Format `[own:rec_…]` bzw. `[web:3]`. Sätze ohne Zitat werden entfernt.
6. **Abgleich:** Jeder Satz wird gegen Decisions, Dead Ends und aktive Facts geprüft (Embedding-Ähnlichkeit ≥ 0,75, dann KI-Prüfung „contradicts / supports / unrelated“).
7. **Anzeige** (siehe 7.2). **Speichern** als Note (`created_by = ai`, Provenance für eigene Quellen, Web-Quellen als URL-Liste mit Abrufdatum) und optional jede Web-Seite in den Reader.

### 7.2 Darstellung

Zweispaltig: links `ANSWER`, rechts zwei Quellenlisten `FROM YOUR RECORD` (weisse Kürzel) und `FROM THE WEB` (graue Kürzel mit Domain). Satz-Markierungen am linken Rand:

| Markierung | Bedeutung | Darstellung |
|---|---|---|
| `KNOWN` | Steht schon so in der eigenen Akte | dünner weisser Strich |
| `NEW` | Nur aus dem Web | dünner grüner Strich `#4CFF9A` |
| `CONTRADICTS A DECISION` | Widerspricht einer aktiven Decision | Lesson-Farbe `#FF3B6B`, Klick öffnet Decision |
| `CONTRADICTS A DEAD END` | Empfiehlt einen verworfenen Weg | wie oben, Text nennt Grund des Dead Ends |

Zustände: offline → nur eigene Akte, Hinweis `Web search is offline. Showing what you already know.`; Suchdienst-Fehler → Antwort nur aus Akte mit Code `CX-AI-…`; keine eigenen Treffer → `Nothing in your record about this yet.`

### 7.3 Datenschutz-Regeln

1. Suchanfragen enthalten nie Text aus der Akte, nur Begriffe aus der Frage.
2. Eigene Auszüge gehen nur an die KI, wenn alle betroffenen Spaces `all` erlauben; sonst Synthese mit lokalem Modell oder ohne diese Auszüge (Hinweis `4 of your entries were used only locally`).
3. Abgerufene Webseiten werden lokal gespeichert (Cache 30 Tage, dann gelöscht, ausser in den Reader übernommen).

### 7.4 Headless

MCP `research(question, depth?, selection?, web?)` (Web nur, wenn der Mensch den Weg eingeschaltet hat; sonst Fehler `CX-AI-…` mit Hinweis). CLI `cortex research "…" --depth quick --json`.

---

## 8. Reader und Daily Review (Kurzfassung §10.19)

**Warum besser als das Original:** Highlights verbinden sich automatisch mit dem, was der Mensch vorher und nachher gedacht hat, und landen als datierte Einträge im KI-Gedächtnis.

### 8.1 Speichern

| Weg | Ablauf |
|---|---|
| URL | Launcher/Suche: `save https://…`, Share-Menü von macOS, Browser-Erweiterung `Save to CORTEX` |
| PDF | Datei auf Reader ziehen oder Ordner-Watch `~/Documents/CORTEX Inbox` (optional) |
| Feed | RSS/Atom-URL abonnieren; Abruf alle 6 h (eigener Purpose `FeedFetch` in `What can leave this Mac`) |
| Newsletter | `.eml`-Datei hineinziehen; oder Mail-Regel des Menschen, die Newsletter in einen Ordner speichert, den CORTEX beobachtet (CORTEX selbst empfängt keine E-Mail) |
| Import | Readwise, Pocket, Kindle (siehe `04_import.md`) |

Extraktion: Readability für HTML, Text + Seitenzahlen für PDF. Das Original (HTML bereinigt bzw. PDF-Datei) liegt verschlüsselt in `reader/`. Artikeltext wird als Records gespeichert (`speaker = other`, `author = quoted`, Kind `file`), Absatz = Record.

### 8.2 Lesen

- Ansicht im CORTEX-Look, schwarz, Inter 15 px, Zeilenlänge max. 68 Zeichen, Zeilenhöhe 1,6; Themes gelten (Paper-Theme für langes Lesen empfohlen).
- Fortschritt pro Artikel (Prozent, zuletzt gelesene Position).
- Seitliche Leiste `CONNECTED`: bis zu 5 eigene Einträge, die zu dem gerade sichtbaren Absatz passen (Embedding-Ähnlichkeit ≥ 0,7), mit Datum.

### 8.3 Markieren und Randnotizen

- Text markieren → `H` oder Klick `Highlight`: Highlight = Verweis auf Record + Zeichenbereich (`reader_highlights`), dargestellt als weisse Unterstreichung 1 px, bei Hover heller Hintergrund 8 %.
- `N` auf Markierung: Randnotiz = eigener Record (`author = human`), verlinkt mit `relates_to` auf das Highlight.
- Jedes Highlight ist ein Ledger-Eintrag (`op = add`, `author = human`, Inhalt = markierter Text + Quelle), denn die Auswahl ist eine Handlung des Menschen; der markierte Text selbst bleibt `quoted`.

### 8.4 Daily Review

- Täglich ab 04:00 eine Sitzung mit 5 Highlights (einstellbar 3–15).
- Auswahl: Gewicht `w = age_factor × (1 + connected_new) × strength`, wobei `age_factor = min(1, Tage_seit_letzter_Anzeige / 30)`, `connected_new` = Anzahl eigener Einträge seit dem Highlight mit Ähnlichkeit ≥ 0,7 (gedeckelt bei 5); gezogen ohne Zurücklegen nach Gewicht, Seed = Datum.
- Pro Highlight: Text, Quelle, Datum, darunter `SINCE THEN YOU THOUGHT` mit bis zu 3 späteren eigenen Einträgen.
- Aktionen: `Keep` (Stärke +), `Less often` (Stärke −), `Turn into card` (Lernkarte), `Done`.
- Ist nichts fällig: `Nothing to review today. 214 highlights rest until they matter again.`

### 8.5 Headless

MCP `reader_save(url)` (löst Abruf aus, nur wenn der Mensch Reader-Abrufe für MCP erlaubt hat), `highlights(query?, since?)`. CLI `cortex reader save|list|review`.

---

## 9. Globaler Launcher `⌥Space`

**Warum besser als das Original:** Er antwortet aus dem eigenen Wissen mit Belegen und führt jede CORTEX-Aktion aus, ohne das Hauptfenster zu öffnen.

| Eigenschaft | Wert |
|---|---|
| Kürzel | `⌥Space` (änderbar; bei Konflikt mit Systemkürzel Hinweis im Set-Up) |
| Fenster | 640 × 56 px, wächst bis 480 px Höhe, schwarz, 1-px-Linie `--line-strong`, oben mittig auf dem aktiven Bildschirm |
| Öffnen | ≤ 100 ms (Fenster vorab erzeugt, versteckt) |
| Ergebnisse | erste Treffer ≤ 150 ms nach Tastendruck |

Modi nach Präfix:

| Eingabe | Modus | Ergebnis |
|---|---|---|
| beliebiger Text | Suche | Notes, Records, Entities, Ordner, Befehle gemischt, nach Score |
| `?` + Frage | Fragen | Kurzantwort (≤ 3 Sätze) aus Ask the corpus mit Belegen; `⌘Enter` öffnet im Hauptfenster |
| `+` + Text | Erfassen | wie Schnellerfassung; `Enter` speichert, Bestätigung `Sealed 21:14 · verified` |
| `>` + Befehl | Befehl | Command-Palette-Aktionen, z. B. `> seal now`, `> show clock` |
| `save ` + URL | Reader | speichert die URL |

Tastatur: `↑↓` wählen, `Enter` ausführen, `⌘C` Beleg kopieren, `Esc` schliessen. Aktionen mit Wirkung auf die Akte zeigen Undo im Hauptfenster-Banner.

---

## 10. Plugin-API (Kurzfassung §14)

**Warum besser als das Original:** Plugins laufen in einer echten Sandbox mit deklarierten Rechten, jede Schreibaktion ist ein datierter Ledger-Eintrag mit Plugin-Name, und kein Plugin kann still Daten nach draussen schicken.

### 10.1 Installation und Lebenszyklus

1. Plugins liegen als Ordner in `~/Library/Application Support/CORTEX/plugins/<id>/` mit `cortex-plugin.json` und gebündeltem `main.js` (ES-Modul). Kein Plugin-Marktplatz in Phase 8; Installation per `Settings → Plugins → Install from folder…` oder `cortex plugin install <pfad>`.
2. Beim Installieren zeigt CORTEX Name, Version, Autor (wie angegeben), angeforderte Rechte in Klartext und die Domains für Netzzugriff. Bestätigung per Touch ID.
3. Zustände: `installed` → `enabled` ↔ `disabled` → `removed`. Updates (neue Version im Ordner) verlangen erneute Bestätigung, wenn sich Rechte erweitern.
4. Entfernen löscht Plugin-Speicher (`storage`), aber nie Records/Ledger-Einträge, die das Plugin geschrieben hat (sie bleiben mit Autor `machine`, Client `plugin:<id>`).

### 10.2 Manifest

```json
{
  "id": "com.example.weekly-digest",
  "name": "Weekly Digest",
  "version": "1.2.0",
  "apiVersion": "1",
  "author": "Example Person",
  "description": "Writes a weekly summary note every Sunday.",
  "main": "main.js",
  "permissions": ["read:notes", "read:records", "write:notes", "commands", "schedule"],
  "network": [],
  "spaces": ["Business", "Building"],
  "minCortexVersion": "1.0.0"
}
```

Rechte:

| Recht | Erlaubt |
|---|---|
| `read:records` | Records lesen (nur erlaubte Spaces, nie versiegelte Kategorien) |
| `read:notes` | Notes lesen |
| `read:memory` | Lessons, Preferences, Decisions, Directions, Dead Ends lesen |
| `read:graph` | Entities, Facts, Links lesen |
| `write:records` | Records anlegen (`author = machine`) |
| `write:notes` | Notes anlegen/ändern (Amend-Einträge) |
| `write:fields` | Feldwerte als Vorschlag setzen |
| `commands` | Befehle in Command Palette und Launcher registrieren |
| `views` | Eigene Ansicht (in einem iframe, siehe 10.4) |
| `importer` | Eigener Importer für Dateitypen |
| `mcp` | Eigene MCP-Tools registrieren |
| `schedule` | Zeitgesteuerte Ausführung (min. alle 15 min) |
| `ai` | Anfragen an den eingestellten KI-Anbieter über CORTEX (Budget-Wächter und Space-Rechte gelten) |
| `network` | HTTP nur an die in `network` gelisteten Domains (exakt oder `*.domain.tld`), erscheint in `What can leave this Mac` |

`spaces` begrenzt Lese- und Schreibrechte; leer = nur `Unsorted` und vom Plugin selbst angelegte Objekte.

### 10.3 Sandbox

- Jedes Plugin läuft in einem eigenen Web Worker, der in einem eigenen, unsichtbaren iframe mit `sandbox="allow-scripts"` (ohne `allow-same-origin`) und strenger CSP (`default-src 'none'; script-src 'self'`) erzeugt wird. Kein DOM-Zugriff aufs Hauptfenster, kein `fetch` (CSP blockiert), keine Tauri-APIs.
- Kommunikation ausschliesslich über `postMessage` mit dem Host; jede Nachricht wird mit `zod` validiert, jede Anfrage gegen die Rechte geprüft (`CX-PLUGIN-003 permission denied: <recht>`).
- Netzwerk nur über `cortex.net.fetch`, das der Host gegen die Domain-Liste prüft und über den zentralen HTTP-Client mit Purpose `PluginFetch` ausführt.
- Limits: 64 MB Speicher pro Worker (Abbruch bei Überschreitung), 10 s CPU pro Aufruf, max. 100 API-Aufrufe/s, max. 1.000 Schreibvorgänge/Stunde; Überschreitung → Plugin wird `disabled`, Meldung in der Statuszeile.
- Ein abgestürztes Plugin beeinflusst weder Hauptfenster noch Dienst.

### 10.4 TypeScript-Schnittstelle (vollständig, `@cortex/plugin-api` v1)

```ts
// @cortex/plugin-api — version 1
export interface PluginContext {
  readonly manifest: PluginManifest;
  readonly api: CortexAPI;
  readonly storage: PluginStorage;          // private key-value store, max 10 MB
  readonly log: PluginLogger;
}

export interface PluginModule {
  activate(ctx: PluginContext): void | Promise<void>;
  deactivate?(): void | Promise<void>;
}

export interface PluginManifest {
  id: string; name: string; version: string; apiVersion: "1";
  author?: string; description?: string; main: string;
  permissions: Permission[]; network: string[]; spaces: string[];
  minCortexVersion?: string;
}

export type Permission =
  | "read:records" | "read:notes" | "read:memory" | "read:graph"
  | "write:records" | "write:notes" | "write:fields"
  | "commands" | "views" | "importer" | "mcp" | "schedule" | "ai" | "network";

export type Speaker = "user" | "assistant" | "machine" | "other";
export type Author = "human" | "machine" | "quoted" | "system";
export type RecordKind = "question" | "answer" | "code" | "error" | "decision" | "idea"
  | "fact" | "plan" | "correction" | "praise" | "file" | "log";
export type SealState = "verified" | "unverified" | "open";

export interface CortexRecord {
  id: string; conversationId: string | null; sourceId: string;
  speaker: Speaker; author: Author; kind: RecordKind; text: string;
  createdAt: string; claimedAt: string | null; sealedAt: string; seal: SealState;
  spaceId: string | null; projectId: string | null;
}

export interface CortexNote {
  id: string; title: string; slug: string; bodyMd: string;
  spaceId: string | null; projectId: string | null;
  createdAt: string; updatedAt: string; createdBy: "ai" | "user"; filePath: string | null;
}

export interface Lesson { id: string; title: string; rule: string; appliesWhen: string;
  neverWhen: string; severity: "low" | "med" | "high" | "critical"; status: "active" | "archived"; }
export interface Decision { id: string; title: string; decision: string; reasoning: string; decidedAt: string; }
export interface Direction { id: string; statement: string; kind: "hypothesis" | "idea" | "question" | "plan";
  status: "open" | "tested" | "held" | "failed" | "dropped"; createdAt: string; }
export interface DeadEnd { id: string; statement: string; reason: string; createdAt: string; }
export interface Entity { id: string; type: string; name: string; aliases: string[]; summary: string | null; }
export interface Fact { id: string; subjectId: string; predicate: string; objectText: string | null;
  objectId: string | null; validFrom: string | null; validTo: string | null; confidence: number;
  status: "active" | "superseded" | "disputed" | "retracted"; }

export interface SearchFilters { spaceIds?: string[]; projectIds?: string[]; speakers?: Speaker[];
  kinds?: RecordKind[]; from?: string; to?: string; authors?: Author[]; }
export interface SearchHit { ref: { type: "record" | "note"; id: string }; score: number; snippet: string; }
export interface Page<T> { items: T[]; nextCursor: string | null; }

export interface CortexAPI {
  readonly version: "1";
  records: {
    get(id: string): Promise<CortexRecord | null>;                                   // read:records
    search(query: string, filters?: SearchFilters, limit?: number): Promise<SearchHit[]>;
    list(filters: SearchFilters, cursor?: string): Promise<Page<CortexRecord>>;
    add(input: { text: string; kind?: RecordKind; spaceId?: string; projectId?: string;
                 meta?: Record<string, string | number | boolean> }): Promise<CortexRecord>; // write:records
  };
  notes: {
    get(idOrTitle: string): Promise<CortexNote | null>;                              // read:notes
    list(filter?: { spaceId?: string; projectId?: string }, cursor?: string): Promise<Page<CortexNote>>;
    create(input: { title: string; bodyMd: string; spaceId?: string }): Promise<CortexNote>; // write:notes
    update(id: string, bodyMd: string): Promise<CortexNote>;  // creates amend; refused if note is user-owned
  };
  memory: {                                                                          // read:memory
    lessons(task?: string): Promise<Lesson[]>;
    decisions(projectId?: string): Promise<Decision[]>;
    directions(status?: Direction["status"]): Promise<Direction[]>;
    deadEnds(topic?: string): Promise<DeadEnd[]>;
    recall(query: string, budgetTokens?: number): Promise<{ text: string; sources: string[] }>;
  };
  graph: {                                                                           // read:graph
    entity(id: string): Promise<Entity | null>;
    facts(entityId: string, asOf?: string): Promise<Fact[]>;
    neighbors(id: string, depth?: 1 | 2): Promise<{ nodes: Entity[]; links: { from: string; to: string; rel: string }[] }>;
  };
  fields: {
    suggest(entityId: string, fieldKey: string, value: unknown, sources: string[]): Promise<void>; // write:fields
  };
  commands: {
    register(cmd: { id: string; title: string; run: (args: { selection: string[] }) => Promise<void> }): Disposable; // commands
  };
  views: {
    register(view: { id: string; title: string; html: string }): Disposable;        // views: rendered in sandboxed iframe
  };
  importers: {
    register(imp: { id: string; title: string; extensions: string[];
      parse: (file: { name: string; bytes: Uint8Array }) => Promise<ImportedConversation[]> }): Disposable; // importer
  };
  mcp: {
    registerTool(tool: { name: string; description: string; inputSchema: object;
      handler: (input: unknown) => Promise<unknown> }): Disposable;                // mcp; name is prefixed "plugin_<id>_"
  };
  schedule: {
    every(minutes: number, task: () => Promise<void>): Disposable;                  // schedule, minutes >= 15
  };
  ai: {
    complete(input: { system?: string; prompt: string; maxTokens: number;
      jsonSchema?: object }): Promise<{ text: string; tokensIn: number; tokensOut: number }>; // ai
  };
  net: {
    fetch(url: string, init?: { method?: "GET" | "POST"; headers?: Record<string, string>;
      body?: string }): Promise<{ status: number; headers: Record<string, string>; body: string }>; // network
  };
  ui: {
    notify(message: string): void;              // status line, max 120 chars, no permission needed
    confirm(message: string): Promise<boolean>; // modal-free inline confirm in the banner
  };
  events: {
    on(event: "record.added" | "note.updated" | "lesson.created" | "block.sealed",
       handler: (payload: { id: string }) => void): Disposable;                    // needs matching read permission
  };
}

export interface ImportedConversation {
  externalId: string; title: string; startedAt: string | null;
  messages: { speaker: Speaker; text: string; createdAt: string | null; author?: "machine" | "quoted" }[];
}
export interface PluginStorage { get(key: string): Promise<unknown>; set(key: string, value: unknown): Promise<void>;
  delete(key: string): Promise<void>; keys(): Promise<string[]>; }
export interface PluginLogger { info(msg: string, fields?: Record<string, unknown>): void;
  warn(msg: string, fields?: Record<string, unknown>): void; error(msg: string, fields?: Record<string, unknown>): void; }
export interface Disposable { dispose(): void; }

export class CortexPluginError extends Error {
  constructor(public readonly code: string, message: string) { super(message); }
}
```

Regeln der Schnittstelle:
1. Jeder Aufruf ohne Recht wirft `CortexPluginError` mit `CX-PLUGIN-003`.
2. Alles, was ein Plugin schreibt, trägt `author = machine`, Client `plugin:<id>@<version>` im Ledger. Importierte Gespräche über Plugin-Importer setzen `author` für `user`-Nachrichten auf `human` **nur**, wenn der Mensch beim Import die Frage „Whose words are these?“ mit `Mine` beantwortet (wie Bring-in-Hub).
3. `notes.update` auf eine vom Menschen bearbeitete Note wird abgelehnt (`CX-PLUGIN-007 note is user-owned`) und als Inbox-Vorschlag gespeichert.
4. Plugin-Ansichten (`views`) bekommen nur ihr HTML in einem iframe ohne Netz; Daten erhalten sie über `postMessage` vom eigenen Plugin-Worker.
5. Semver: `apiVersion: "1"` bleibt rückwärtskompatibel; brechende Änderungen nur mit `"2"`, beide Versionen werden mindestens 12 Monate parallel unterstützt.

### 10.5 Beispiel-Plugin (wird mitgeliefert und getestet)

```ts
import type { PluginModule } from "@cortex/plugin-api";

const plugin: PluginModule = {
  async activate({ api, log }) {
    api.commands.register({
      id: "weekly-digest.run",
      title: "Write weekly digest",
      run: async () => {
        const since = new Date(Date.now() - 7 * 864e5).toISOString();
        const hits = await api.records.list({ from: since, authors: ["human"] });
        const ideas = hits.items.filter((r) => r.kind === "idea").map((r) => `- ${r.text.slice(0, 120)}`);
        await api.notes.create({ title: `Weekly digest ${since.slice(0, 10)}`,
          bodyMd: ideas.length ? ideas.join("\n") : "No new ideas this week." });
        log.info("digest written", { ideas: ideas.length });
      },
    });
  },
};
export default plugin;
```

---

## 11. Meetings (Kurzfassung §10.20)

**Warum besser als das Original:** Audio und Transkript verlassen den Mac nie, und die Entscheidungen des Meetings landen sofort im Gedächtnis, das jede KI beim nächsten Mal bekommt.

### 11.1 Ablauf

1. Start: Menüleiste `Start meeting notes`, Launcher `> meeting`, oder Mitteilung 1 min vor einem Kalendertermin mit Video-Link („Your meeting ‘Pricing review’ starts in 1 minute. Take notes?“, nur wenn `Meetings → Offer at calendar events` an).
2. **Pflicht-Hinweis vor der ersten Sekunde:** Zeile im Meeting-Fenster `Tell everyone you are recording. In many places it is required by law.` mit Schalter `I told everyone` (muss aktiv sein, sonst startet nichts). Bei jeder Aufnahme neu.
3. Aufnahme: Mikrofon (AVAudioEngine) + Systemaudio (ScreenCaptureKit, macOS 13+), beide getrennt als Spuren. Sichtbarer Hinweis: rotes Punkt-Symbol in der Menüleiste (einzige Ausnahme von „Farbe nur aus Daten“, weil Systemkonvention) und schwebende Mini-Leiste `REC 12:41 · Pause · Stop`.
4. Live-Transkript lokal mit whisper.cpp (Modell wählbar: `base` 142 MB, `small` 466 MB, `medium` 1,5 GB; Standard `small`), Segmente à 30 s mit 5 s Überlappung, Latenz-Ziel ≤ 10 s hinter Echtzeit auf M1.
5. Sprecher-Trennung lokal: Mikrofon-Spur = Mensch (`author = human`); Systemaudio-Spur per Sprecher-Embeddings geclustert zu `Speaker 1…n` (`author = quoted`). Umbenennen per Klick, Zuordnung zu Person-Entity; einmal zugeordnete Stimmen werden in späteren Meetings vorgeschlagen (Stimmprofil lokal, löschbar).
6. Stop → Job `meeting_summarize`: Zusammenfassung, Decisions (als Vorschlag in die Inbox), Tasks (als Vorschläge, §12), offene Fragen (als Directions-Vorschläge). Mit Space `all` per KI, sonst lokales Modell oder nur Transkript.
7. Ergebnis: Meeting-Entity (Typ `Meeting`) mit Transkript-Records, Zusammenfassung als Note, Verknüpfung mit Kalendertermin (§13).

### 11.2 Speicherung und Fristen

- Audio verschlüsselt (gleicher Schlüssel wie die DB) in `meetings/<id>/{mic,system}.m4a`; Standard-Aufbewahrung 30 Tage, dann gelöscht (Transkript bleibt). Optionen: `7 days`, `30 days`, `Keep`, `Delete right after transcript`.
- Transkript-Segmente sind Records mit Ledger-Einträgen; `claimed_at = sealed_at` (live).
- Audio ist nie Teil des Ledgers (zu gross); der SHA-256 der Audiodatei wird als Feld im Meeting-Eintrag versiegelt, damit die Datei später als unverändert beweisbar ist.

### 11.3 Zustände

Kein Mikrofonrecht → Anleitung zu Systemeinstellungen; kein Bildschirmaufnahme-Recht → nur Mikrofon mit Hinweis `Only your microphone is recorded`; Modell nicht geladen → `Download speech model (466 MB)`; Festplatte < 2 GB frei → Aufnahme startet nicht, Meldung mit Code.

### 11.4 Headless

CLI `cortex meeting start|stop|list`. MCP `meetings(since?)`, `meeting_summary(id)`. Starten per MCP ist **nicht** erlaubt (Aufnahme nur durch den Menschen).

---

## 12. Tasks (Kurzfassung §10.21)

**Warum besser als das Original:** Jede Aufgabe kennt das Gespräch, aus dem sie kam, und schliesst sich als datiertes Outcome, das die KI beim nächsten Mal kennt.

### 12.1 Erkennung

- Muster (Deutsch/Englisch, erweiterbar): „muss noch“, „sollte noch“, „nicht vergessen“, „bis Freitag“, „TODO“, „todo:“, „- [ ]“, „I need to“, „remind me“, „don't forget“, „by Monday“, Zusagen des Menschen („ich schicke dir morgen …“).
- Nur Passagen mit `author = human` oder Meeting-Aufgaben mit Zuordnung an den Menschen. Maschinen-Vorschläge („you should also…“) werden nur erkannt, wenn der Mensch zustimmt (`reaction = kept/followed`).
- Ergebnis: Vorschlag in Inbox (`Add task?` mit Titel, erkannter Fälligkeit, Ursprung). Nie automatisch angelegt.

### 12.2 Felder und Listen

`title`, `notes`, `due_date`, `due_time`, `remind_at`, `recurrence` (Teilmenge RRULE: `FREQ=DAILY|WEEKLY|MONTHLY;INTERVAL=n;BYDAY=MO,…`), `status` (`open`, `done`, `dropped`), `list` (`today`, `upcoming`, `someday` – berechnet: fällig ≤ heute → Today; mit Datum → Upcoming; ohne → Someday, ausser manuell `today`), `project_id`, `origin_record_id`.

### 12.3 Abläufe

- Abhaken: `status = done` + Outcome-Ledger-Eintrag („task done“) mit Verweis auf den Ursprungs-Eintrag; Animation: Haken zeichnet sich, Zeile kollabiert, kurzer Puls am Ursprungs-Punkt im Canvas.
- Erinnerung: macOS-Mitteilung (UNUserNotificationCenter) zur `remind_at`-Zeit, Text = Titel, Aktion `Done` / `Later (1h)`.
- Wiederholung: Beim Abhaken entsteht die nächste Instanz mit neuem Fälligkeitsdatum.
- Natürliche Sprache beim Erfassen: `+ call Lea friday 10:00` → Titel „call Lea“, Fälligkeit nächster Freitag 10:00.

### 12.4 Headless

MCP `tasks(list?)`, `add_task(title, due?, origin?)` (von KI: `author = machine`, landet als Vorschlag, wenn `Tasks → AI may add directly` aus ist), `complete_task(id)`. CLI `cortex task add|list|done`.

---

## 13. Kalender (Kurzfassung §1b)

**Warum besser als das Original:** Termine werden zu Ankern im Zeitstrahl, und „Was war in dem Meeting?“ beantwortet sich aus allem, was rundherum gedacht, gesagt und entschieden wurde.

1. Zugriff nur lesend über EventKit nach Erlaubnis; Auswahl der Kalender in Settings (Standard: alle ausser Geburtstage und abonnierte Feiertage).
2. Termine werden als `calendar_events` gespiegelt (Titel, Zeit, Ort, Teilnehmer-Anzahl, Teilnehmer-Namen nur lokal). Kein Ledger-Eintrag (fremde Daten, nicht Gedanke des Menschen); Notizen des Menschen zum Termin sind Records.
3. Zuordnung: Records, deren `created_at` in `[start − 15 min, end + 30 min]` liegt und deren Inhalt zum Titel/Teilnehmern passt (Ähnlichkeit ≥ 0,5 oder Erwähnung), werden dem Termin per Link `part_of` zugeordnet.
4. Darstellung: Timeline und Journal zeigen Termine als dünne Klammern über der Zeitachse; Klick öffnet „What happened“: zugeordnete Records, Meeting-Notizen, Decisions, Tasks.
5. Teilnehmernamen gehen nie an eine KI (Datenschutz-Regel für Daten anderer Personen); bei Zusammenfassungen ersetzt durch `Participant 1…n`.
6. MCP `calendar(from, to)` liefert Termine ohne Teilnehmernamen.

---

## 14. Journal (Kurzfassung §10.22)

**Warum besser als das Original:** Tagebuch, Arbeit, Lesen und KI-Gespräche stehen in einer einzigen, versiegelten Zeitlinie.

### 14.1 Tagesansicht

Aufbau von oben nach unten:
1. Datum gross (`Tuesday, 2 December 2026`), Siegel-Status des Tages (`SEALED · STAMPED` / `OPEN`).
2. Optional: Stimmung (5 Stufen als Wörter `low · flat · okay · good · great`, keine Gesichter), Ort (Stadt, grob), bis zu 6 Fotos des Tages.
3. `WROTE` – eigene Notizen und Journal-Text (frei editierbar, Text = Records, `author = human`).
4. `ASKED` – Fragen an KIs (Records `kind = question`, `speaker = user`), gruppiert nach Conversation.
5. `READ` – Highlights des Tages.
6. `DECIDED` – Decisions mit `decided_at` an diesem Tag.
7. `MEETINGS` – Kalendertermine.
8. Mini-Clock des Tages (Aktivität nach Stunde) aus Partikeln.

Navigation: `←/→` Tag, `T` heute, `⌘↑` Monatsübersicht (Calendar-Answer).

### 14.2 On this day

Zeile `ON THIS DAY` mit Einträgen von vor 1, 2 und 5 Jahren (nur wenn vorhanden), je max. 3, mit Siegel-Symbol (hohl für importierte Einträge).

### 14.3 Fotos und Ort (opt-in)

- Fotos: PhotoKit, nur nach Erlaubnis; CORTEX speichert nur lokale Kennung + verkleinerte Vorschau (512 px, verschlüsselt), nie das Original; Auswahl automatisch (Fotos mit Aufnahmedatum des Tages, max. 6, bevorzugt Favoriten) oder manuell.
- Ort: CoreLocation „ungefähr“ (≈ Stadtebene), einmal pro Stunde bei aktivem Journal-Ort, nur lokal.
- Weder Fotos noch Ort gehen je an eine KI oder in Publish.

---

## 15. Screen Memory (Kurzfassung §10.23)

**Warum besser als das Original:** Strikt opt-in, Text statt Video, sensible Apps standardmässig ausgeschlossen, automatische Löschung, nichts verlässt den Mac, auch nicht an KI-Anbieter.

### 15.1 Einschalten

Settings → Screen Memory → Schalter. Ablauf: Erklärung in drei Sätzen, macOS-Recht „Bildschirmaufnahme“, Wahl der Frist, Touch ID. In der Menüleiste erscheint ein zweites, kleines Symbol (Auge-Umriss als Linie), solange aktiv; Klick = `Pause 1 hour` / `Pause until tomorrow` / `Turn off`.

### 15.2 Aufnahme

- Intervall: alle 15 s (einstellbar 5–120 s) **und** nur, wenn sich aktives Fenster oder sichtbarer Text geändert hat (perzeptueller Hash des Fensterbilds weicht ab).
- Nur das aktive Fenster, nie der ganze Bildschirm; Bild wird nach OCR (Apple Vision, lokal) sofort verworfen, gespeichert wird nur Text + App-Bundle-ID + Fenstertitel + Zeit.
- Ausschlüsse standardmässig: Passwort-Manager (Liste bekannter Bundle-IDs + Kategorie), Banking-/Finanz-Apps (Liste + Nutzer-Ergänzung), private/inkognito Browserfenster (über Fenstertitel-Muster und Accessibility-Attribute), Systemeinstellungen, Schlüsselbund, CORTEX selbst, alle Fenster mit sichtbarem Passwortfeld (Accessibility-Rolle `AXSecureTextField`).
- Redaction (`04_import.md`) läuft vor dem Speichern.

### 15.3 Status in der Akte (Entscheidung)

Screen-Memory-Text ist **nicht Teil der Akte**: keine Records, keine Ledger-Einträge, eigene Tabelle `screen_captures`, durchsuchbar über die Suche mit Filter `source:screen`. Begründung: Er ist flüchtig (automatische Löschung) und würde sonst Tausende Tombstones erzeugen (P8). Der Mensch kann einen Fund mit `Keep this` übernehmen → wird Record (`author = quoted`, `claimed_at` = Aufnahmezeit, `sealed_at` = jetzt).

### 15.4 Löschung und Weitergabe

- Frist: `24 hours`, `7 days` (Standard), `30 days`; Löschjob stündlich, hartes Löschen inkl. FTS-Einträgen und Embeddings.
- Screen-Memory-Text geht nie an eine KI, auch nicht bei Space `all`; Recall und Research schliessen `screen_captures` aus. Nur lokale Suche und lokale Modelle.

---

## 16. Publish (Kurzfassung §10.24)

**Warum besser als das Original:** Kein Hosting-Zwang, eigene Optik, und jede Seite kann einen unabhängig prüfbaren Datums-Beweis tragen.

1. Auswahl: Notes per Mehrfachauswahl, Ordner oder Collection → `Publish…`.
2. Vorab-Prüfung (blockierend): Redaction-Funde, versiegelte Kategorien, Namen anderer Personen, Links auf nicht ausgewählte Notes. Liste mit `Remove`, `Keep anyway` (nicht möglich bei versiegelten Kategorien).
3. Optionen: Titel der Seite, Theme (`Black`, `Paper`), Startseite, `Attach proof to each page` (an/aus), `Include graph view` (Partikel-Miniatur, statisch gerendert als SVG + kleines WebGL bei Unterstützung).
4. Ausgabe in einen gewählten Ordner: `index.html`, `<slug>/index.html`, `assets/` (eigene CSS, Fonts eingebettet, kein externes Laden), `proofs/<slug>.proof.json`, `verify/` (statische Prüfseite aus `cortex-verify`, Kurzfassung §5.10). Links auf nicht veröffentlichte Notes werden zu reinem Text.
5. Proof pro Seite: Die veröffentlichte Fassung wird als Record versiegelt; die Seite zeigt unten `Sealed 4 Dec 2026 · fingerprint 8f3a…c21e · verify` und verlinkt auf die lokale Prüfseite.
6. CORTEX lädt nichts hoch. Nach Export: `Folder ready. Upload it to any static host.` + `Show in Finder`.
7. Re-Publish erkennt geänderte Seiten (Hash) und schreibt nur diese neu; `published_pages` hält Version und Proof.

---

## 17. Sync-Protokoll (Kurzfassung §10.25)

**Warum besser als das Original:** Kein Server sieht je Inhalte, der Transport ist ein beliebiger Ordner des Menschen, und jedes Gerät führt seine eigene gültige Kette, sodass Beweise geräteübergreifend gelten.

### 17.1 Modell

- **Gerätekette:** Jedes Gerät führt sein eigenes Ledger (`ledger_entries` lokal) mit eigener `device_id` (zufällig, 16 Byte, Base32). Einträge anderer Geräte werden in `sync_ledger_entries` (gleiche Struktur + `device_id`, gleiche Append-only-Trigger) und deren Blöcke in `sync_blocks` gespeichert. `Verify ledger` prüft jede Gerätekette einzeln. Abweichung von der Kurzfassung, die eine einzige Kette beschreibt: notwendig, weil zwei Geräte offline gleichzeitig schreiben können; eine einzige globale Kette würde Umschreiben erzwingen (P8). In `docs/DECISIONS.md` als eigener Eintrag.
- **Inhalte:** Records, Notes, abgeleitete Objekte und Superset-Zustände werden als Operations-Log übertragen (`op_log`: `insert`, `amend`, `tombstone`, `state_set` mit Objekt-Typ, ID, Hybrid-Logical-Clock-Zeit, Gerät).
- **Schlüssel:** `sync_key` (32 Byte, zufällig, auf dem ersten Gerät erzeugt, im Schlüsselbund); pro Gerät ein Ed25519-Signaturschlüssel. Verschlüsselung XChaCha20-Poly1305 mit 24-Byte-Zufallsnonce pro Datei; Signatur über Chiffretext + Kopf.

### 17.2 Ordner-Layout

```
<sync-folder>/cortex-sync-v1/
  devices/<device_id>/manifest.json.enc     # signed: device name, pubkey, head seq, last segment
  devices/<device_id>/segments/000001-000512.cxs
  devices/<device_id>/segments/000513-000800.cxs
  devices/<device_id>/blobs/<sha256>.enc    # attachments, audio (optional), images
  README.txt                                # plain text: "Encrypted CORTEX sync data. Do not edit."
```

Segment-Inhalt (vor Verschlüsselung, CBOR): `{v:1, device_id, from_seq, to_seq, ledger:[…], blocks:[…], ops:[…], prev_segment_hash}`. Segmente sind unveränderlich; neue Daten = neues Segment (≥ 30 s Sammelzeit oder 512 Einträge).

### 17.3 Ablauf

1. **Einrichten** auf Gerät A: Sync-Ordner wählen (iCloud Drive, NAS, USB); Warnung, wenn der Ordner nicht gewählt wurde, sondern ein Standard wäre: keiner. A erzeugt `sync_key`, schreibt eigenes Manifest.
2. **Gerät koppeln:** A zeigt nach Touch ID 120 s lang einen QR-Code und einen 12-Wort-Code (`pairing payload` = `sync_key` + Ordner-Kennung, verschlüsselt mit einem im Code enthaltenen Einmal-Schlüssel). B scannt/tippt, prüft, schreibt eigenes Manifest, A bestätigt das neue Gerät in Settings (`New device "Selin's iPhone" wants to join. Allow?`).
3. **Abgleich:** Jedes Gerät liest periodisch (60 s, sofort bei Datei-Ereignis) fremde Manifeste, lädt neue Segmente, prüft Signatur, `prev_segment_hash` und die Hash-Kette des fremden Geräts, wendet Ops an.
4. **Konflikte:** Zwei Amends desselben Objekts mit nebenläufigen HLC-Zeiten → beide bleiben als Versionen; das Objekt zeigt `2 versions` und eine Inbox-Frage. Nie stilles Überschreiben. Zustände ohne Text (Kartenposition, Spaltenbreite) → letzte HLC-Zeit gewinnt.
5. **Forget** wird als Op übertragen und auf allen Geräten ausgeführt; Blobs werden gelöscht; Segmente mit dem Inhalt werden durch Neuschreiben eines **Ersatz-Segments ohne Inhalt** ersetzt (Segment-Hash-Kette über Kopf + Ledger-Teil bleibt gültig, weil Inhalte separat gehasht sind).
6. **Gerät entfernen:** Settings → Devices → `Remove`; erzeugt neuen `sync_key`, alle verbleibenden Geräte verschlüsseln künftige Segmente damit (alte Segmente bleiben mit altem Schlüssel lesbar für verbleibende Geräte).

### 17.4 Fehler

Signatur ungültig → Segment ignoriert, Code `CX-SYNC-004`, Gerät in Settings rot. Fremde Kette gebrochen → Daten dieses Geräts werden nicht mehr übernommen, bis der Mensch entscheidet. Ordner nicht erreichbar → Warteschlange, Statuszeile `SYNC FOLDER UNAVAILABLE`.

---

## 18. iPhone-Begleiter (Phase 9)

**Warum besser als das Original:** Was unterwegs erfasst wird, ist sofort versiegelt und datiert, als wäre es am Mac geschrieben, und ohne Server landet es in derselben Akte.

| Funktion | Detail |
|---|---|
| Erfassen | Text, Sprache (On-Device-Spracherkennung bzw. whisper-Modell `base`), Fotos (mit lokaler Texterkennung), Links |
| Siegel | Eigene Gerätekette auf dem iPhone; Eintrag sofort versiegelt (`claimed_at = sealed_at`), Tagesblock um Mitternacht; Zeitstempel optional (gleiche Wege, eigener Schalter) |
| Suche | Lokale, verschlüsselte Teilkopie: alle Notes, Lessons, Decisions, Directions, Records der letzten 90 Tage (einstellbar); FTS5 lokal; Embedding-Suche nur am Mac (Anfrage über Sync nicht möglich → Hinweis) |
| Share-Sheet | „Save to CORTEX“ aus jeder App: Text, URL (→ Reader am Mac), Bild |
| Widgets | `Quick capture` (Klein), `Today: 3 tasks · 12 cards due` (Mittel), `On this day` (Mittel) |
| Sperre | Face ID / Touch ID beim Öffnen; Daten in iOS-Datenschutzklasse „Complete“ |
| Sync | Über den gleichen Sync-Ordner (iCloud-Drive-Container oder Datei-App-Ordner) |
| Nicht auf dem iPhone | KI-Verarbeitung, Recall für Agenten, MCP, Proxy, Screen Memory, Meetings-Aufnahme |

Design: gleiche Tokens (schwarz, Inter, 1-px-Linien), Partikel-Miniatur der letzten 7 Tage auf dem Startbildschirm (Metal, max. 5.000 Punkte).

---

## 19. Später – NICHT JETZT (Zukunftskonzept zu Kurzfassung §18)

> **NICHT JETZT BAUEN.** Nichts aus diesem Abschnitt gehört in Phase 1–9. Er beschreibt nur die Richtung und legt fest, welche **Vorhalte** die heutige Architektur einhalten muss, damit diese Ideen später nicht verbaut sind. Kein UI-Element, kein Endpunkt, kein Text in der App darf auf diese Funktionen hinweisen.

### 19.1 Vorhalte, die schon heute gelten

| Vorhalt | Warum | Wo umgesetzt |
|---|---|---|
| Salt pro Eintrag und Merkle-Pfade pro Eintrag | Einzelne Ideen beweisbar offenlegen, ohne Rest | `06_siegel_sicherheit.md` |
| Proof ohne Inhalt | Beweis vor Offenlegung | Kurzfassung §5.10 |
| Klare Authorship + Reaction | Wer ist Urheber einer Idee | Kurzfassung §4 |
| Directions mit erstem Ledger-Eintrag und Outcomes | Rückblick-Test, Vergütung | Kurzfassung §5.9 |
| Berechtigungen pro Client und Space | Grundlage für Freigaben | `07_mcp_cli_proxy_technik.md` |
| Lokale Abfrage-Ausführung (Recall im Dienst) | „Gelesen wird nur auf dem Gerät“ | `05_gedaechtnis_recall.md` |
| Keine Kopplung an CORTEX-Server | Später dezentrale Freigaben | P1 |

### 19.2 Freigaben für andere

- **Konzept:** Eine fremde Stelle (Forschungsteam, Firma) stellt eine Anfrage mit Zweck, Fragen und Laufzeit. Die Anfrage läuft **lokal** gegen die Akte; der Mensch sieht jede gefundene Idee einzeln und gibt sie frei oder nicht. Heraus gehen nur freigegebene Einzelideen mit Proof, nie die Akte.
- **Bausteine später:** signiertes Anfrage-Format, lokale Ausführungsumgebung ohne Netz, Freigabe-Protokoll im Ledger (`author = system`, Eintrag „idea released to X for purpose Y“).
- **Risiken:** soziale Erpressung („gib frei oder…“), Rückschluss aus vielen Einzelfreigaben. **Offen:** Wie wird die Identität der Stelle geprüft?

### 19.3 Gemeinsames Lesen vieler Akten

- **Konzept:** Mehrere Menschen stimmen zu, dass eine Frage über ihre Akten gemeinsam beantwortet wird; gute Ideen liegen oft zwischen zwei Menschen.
- **Technische Richtung:** Jede Akte beantwortet lokal, nur Embedding-nahe Kandidaten-Fingerprints werden abgeglichen (z. B. Private Set Intersection), erst bei Treffer und beidseitiger Freigabe wird Inhalt geteilt.
- **Offen:** Fairness bei Urheberschaft, wenn zwei Ideen zusammen erst die Lösung ergeben.

### 19.4 Offene Fragen (Problem-Board)

- **Konzept:** Jemand stellt ein Problem öffentlich; Menschen antworten mit datierten Ideen (Proof vorab, Inhalt später).
- **Vorhalt:** Proof-Format erlaubt „commit now, reveal later“ (heute schon).

### 19.5 Vergütung

- **Konzept:** Bewahrheitet sich eine datierte Idee und wird genutzt, wird der Mensch beteiligt.
- **Voraussetzung:** Blindtest (19.9) und Rückblick-Test (19.10) müssen zeigen, dass Akten echten Vorlauf haben. Bis dahin keine Wert-Versprechen (siehe Nicht-Ziele in `01_vision_prinzipien.md` §1.6).

### 19.6 Geteilte Schlüssel

- **Konzept:** Der Akte-Schlüssel wird per Shamir-Secret-Sharing (z. B. 3-von-5) auf Treuhänder verteilt; keine einzelne Partei kann öffnen.
- **Vorhalt:** Schlüssel ist heute schon ein einzelner, austauschbarer Datenbank-Schlüssel im Schlüsselbund mit Schlüsselwechsel-Funktion (`06_siegel_sicherheit.md`).

### 19.7 Erbe

- **Konzept:** Akte geht an Erben oder eine Stiftung; der Mensch legt vorab fest, ob Erben sie zurückziehen, lesen oder nur Proofs ausstellen dürfen.
- **Abhängigkeit:** Geteilte Schlüssel (19.6) und Eigene Bedingungen (19.8).

### 19.8 Eigene Bedingungen vorab

- **Konzept:** Eine kleine Regel-Sprache, die jede fremde Anfrage prüft, bevor irgendetwas gelesen wird.
- **Skizze:**

```yaml
# NOT NOW – illustration only
conditions:
  allow_topics: [biology, software-architecture]
  deny_requesters: [employer:*, university:current]
  deny_spaces: [Medical, Home]
  earliest_access: 2030-01-01
  power_relation_cooldown_years: 2
  every_release_requires: touch_id
```

### 19.9 Personen mit Macht über einen

Harte Regel für später: Arbeitgeber, Hochschule, Betreuer und andere Stellen mit Macht über den Menschen erhalten nie Zugriff, auch nicht bis zwei Jahre nach Ende der Beziehung. Die Regel wäre nicht abschaltbar (auch nicht durch den Menschen unter Druck).

### 19.10 Blindtest vor jedem Wert und Rückblick-Test

- **Blindtest:** Bevor die Akte für irgendetwas „wertvoll“ genannt wird, tritt sie in einem fairen Blindtest gegen billigere Quellen an (eigene Veröffentlichungen, einfach fragen, Fachliteratur, KI-generierte Ideen). Bewerter sehen die Herkunft nicht. Ergebnisse werden immer veröffentlicht, auch Niederlagen.
- **Rückblick-Test:** Für Directions mit Proof wird gemessen, ob und wie viel später die Welt dort ankam (Publikationen, Produkte). Kennzahl: Median-Vorlauf in Monaten, Anteil bestätigter Directions.
- **Vorhalt:** `directions.first_seq` und Outcomes existieren heute schon; ein späterer Test kann sie rückwirkend auswerten.

---

## Schema-Ergänzungen

```sql
-- Canvas boards (file is the truth for positions; index for search/links)
CREATE TABLE canvases(id TEXT PRIMARY KEY, name TEXT NOT NULL, file_path TEXT NOT NULL UNIQUE,
  created_at TEXT NOT NULL, updated_at TEXT NOT NULL, created_by TEXT NOT NULL CHECK(created_by IN ('ai','user')));
CREATE TABLE canvas_cards(canvas_id TEXT NOT NULL REFERENCES canvases(id) ON DELETE CASCADE, node_id TEXT NOT NULL,
  ref_type TEXT, ref_id TEXT, PRIMARY KEY(canvas_id, node_id));
-- Types and collections
CREATE TABLE entity_types(id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE, icon TEXT, color TEXT,
  is_builtin INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL);
CREATE TABLE entity_type_fields(id TEXT PRIMARY KEY, type_id TEXT NOT NULL REFERENCES entity_types(id),
  key TEXT NOT NULL, label TEXT NOT NULL, field_type TEXT NOT NULL, options JSON, required INTEGER NOT NULL DEFAULT 0,
  sort INTEGER NOT NULL, sensitive INTEGER NOT NULL DEFAULT 0, UNIQUE(type_id, key));
CREATE TABLE entity_field_values(id TEXT PRIMARY KEY, entity_id TEXT NOT NULL, field_id TEXT NOT NULL,
  value JSON NOT NULL, source TEXT NOT NULL CHECK(source IN ('user','ai','import')), confidence REAL,
  status TEXT NOT NULL CHECK(status IN ('suggested','accepted','rejected')),
  valid_from TEXT, valid_to TEXT, recorded_at TEXT NOT NULL);
CREATE TABLE collections(id TEXT PRIMARY KEY, name TEXT NOT NULL, query TEXT NOT NULL, views JSON NOT NULL, created_at TEXT NOT NULL);
-- Outliner (not "blocks": that name is the daily ledger blocks)
CREATE TABLE note_blocks(id TEXT PRIMARY KEY, note_id TEXT NOT NULL REFERENCES notes(id), parent_id TEXT,
  sort INTEGER NOT NULL, record_id TEXT, last_seq INTEGER, collapsed INTEGER NOT NULL DEFAULT 0);
-- Studio
CREATE TABLE studio_outputs(id TEXT PRIMARY KEY, format TEXT NOT NULL, selection JSON NOT NULL, selection_hash TEXT NOT NULL,
  options JSON, body JSON, file_path TEXT, model TEXT, dropped_statements INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL, version INTEGER NOT NULL DEFAULT 1);
CREATE TABLE flashcards(id TEXT PRIMARY KEY, output_id TEXT REFERENCES studio_outputs(id), card_type TEXT NOT NULL,
  front TEXT NOT NULL, back TEXT NOT NULL, ease REAL NOT NULL DEFAULT 2.5, interval_days INTEGER NOT NULL DEFAULT 0,
  reps INTEGER NOT NULL DEFAULT 0, due_on TEXT, needs_review INTEGER NOT NULL DEFAULT 0);
CREATE TABLE flashcard_reviews(id TEXT PRIMARY KEY, card_id TEXT NOT NULL REFERENCES flashcards(id), grade INTEGER NOT NULL, reviewed_at TEXT NOT NULL);
CREATE TABLE quiz_attempts(id TEXT PRIMARY KEY, output_id TEXT NOT NULL, answers JSON NOT NULL, score INTEGER NOT NULL, total INTEGER NOT NULL, created_at TEXT NOT NULL);
-- Research and Reader
CREATE TABLE research_runs(id TEXT PRIMARY KEY, question TEXT NOT NULL, depth TEXT NOT NULL, sent_queries JSON NOT NULL,
  answer JSON, note_id TEXT, created_at TEXT NOT NULL);
CREATE TABLE research_web_sources(run_id TEXT NOT NULL REFERENCES research_runs(id), idx INTEGER NOT NULL, url TEXT NOT NULL,
  title TEXT, fetched_at TEXT NOT NULL, cache_path TEXT, PRIMARY KEY(run_id, idx));
CREATE TABLE reader_items(id TEXT PRIMARY KEY, conversation_id TEXT NOT NULL, url TEXT, kind TEXT NOT NULL,
  title TEXT, saved_at TEXT NOT NULL, progress REAL NOT NULL DEFAULT 0, original_path TEXT, feed_id TEXT);
CREATE TABLE reader_highlights(id TEXT PRIMARY KEY, item_id TEXT NOT NULL REFERENCES reader_items(id), record_id TEXT NOT NULL,
  start_offset INTEGER NOT NULL, end_offset INTEGER NOT NULL, ledger_seq INTEGER NOT NULL, strength REAL NOT NULL DEFAULT 1,
  last_shown_at TEXT, created_at TEXT NOT NULL);
-- Meetings, tasks, calendar, journal
CREATE TABLE meetings(id TEXT PRIMARY KEY, entity_id TEXT, calendar_event_id TEXT, started_at TEXT NOT NULL, ended_at TEXT,
  consent_confirmed INTEGER NOT NULL, audio_sha256 TEXT, audio_path TEXT, audio_delete_after TEXT, summary_note_id TEXT);
CREATE TABLE meeting_speakers(meeting_id TEXT NOT NULL, label TEXT NOT NULL, entity_id TEXT, is_self INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY(meeting_id, label));
CREATE TABLE tasks(id TEXT PRIMARY KEY, title TEXT NOT NULL, notes TEXT, due_date TEXT, due_time TEXT, remind_at TEXT,
  recurrence TEXT, status TEXT NOT NULL CHECK(status IN ('open','done','dropped')), pinned_today INTEGER NOT NULL DEFAULT 0,
  project_id TEXT, origin_record_id TEXT, created_by TEXT NOT NULL, created_at TEXT NOT NULL, done_seq INTEGER);
CREATE TABLE calendar_events(id TEXT PRIMARY KEY, external_id TEXT NOT NULL UNIQUE, calendar TEXT, title TEXT,
  starts_at TEXT NOT NULL, ends_at TEXT NOT NULL, location TEXT, attendee_count INTEGER, attendees_local JSON);
CREATE TABLE journal_days(day TEXT PRIMARY KEY, mood TEXT CHECK(mood IN ('low','flat','okay','good','great')),
  place TEXT, photo_refs JSON);
-- Screen Memory (not part of the record)
CREATE TABLE screen_captures(id TEXT PRIMARY KEY, captured_at TEXT NOT NULL, app_bundle TEXT, window_title TEXT,
  text TEXT NOT NULL, delete_after TEXT NOT NULL, kept_record_id TEXT);
-- Publish
CREATE TABLE published_sites(id TEXT PRIMARY KEY, name TEXT NOT NULL, out_dir TEXT NOT NULL, options JSON, last_published_at TEXT);
CREATE TABLE published_pages(site_id TEXT NOT NULL, note_id TEXT NOT NULL, content_hash TEXT NOT NULL, record_id TEXT,
  version INTEGER NOT NULL, published_at TEXT NOT NULL, PRIMARY KEY(site_id, note_id, version));
-- Sync (own device chain stays in ledger_entries; other devices' chains here, append-only like ledger_entries)
CREATE TABLE sync_devices(device_id TEXT PRIMARY KEY, name TEXT NOT NULL, sign_pubkey BLOB NOT NULL, added_at TEXT NOT NULL,
  removed_at TEXT, is_self INTEGER NOT NULL DEFAULT 0, status TEXT NOT NULL);
CREATE TABLE sync_ledger_entries(device_id TEXT NOT NULL, seq INTEGER NOT NULL, entry_id TEXT, record_id TEXT, op TEXT NOT NULL,
  refers_to_seq INTEGER, author TEXT NOT NULL, reaction TEXT, content_hash TEXT NOT NULL, salt BLOB, sealed_at TEXT NOT NULL,
  claimed_at TEXT, prev_hash TEXT NOT NULL, entry_hash TEXT NOT NULL, PRIMARY KEY(device_id, seq));
CREATE TABLE sync_blocks(device_id TEXT NOT NULL, day TEXT NOT NULL, first_seq INTEGER, last_seq INTEGER, merkle_root TEXT,
  block_salt BLOB, fingerprint TEXT, status TEXT NOT NULL, PRIMARY KEY(device_id, day));
CREATE TABLE sync_state(device_id TEXT PRIMARY KEY, last_segment TEXT, last_seq INTEGER, last_applied_at TEXT);
ALTER TABLE records ADD COLUMN origin_device_id TEXT;
-- append-only triggers for sync_ledger_entries and sync_blocks identical to ledger_entries/blocks
-- Plugins
CREATE TABLE plugins(id TEXT PRIMARY KEY, version TEXT NOT NULL, manifest JSON NOT NULL, state TEXT NOT NULL
  CHECK(state IN ('installed','enabled','disabled')), granted_at TEXT, path TEXT NOT NULL);
CREATE TABLE plugin_storage(plugin_id TEXT NOT NULL, key TEXT NOT NULL, value JSON, PRIMARY KEY(plugin_id, key));
```

---

## Tests & Abnahme

1. Canvas-Datei mit `cortex`-Unterobjekten in Obsidian-kompatiblem Parser laden → gültiges JSON-Canvas, fremde Felder ignoriert.
2. Pfeil zwischen zwei Note-Karten ziehen → Link `relates_to` in `links`; Pfeil-Typ auf `contradicts` ändern → Link-Typ geändert.
3. Note-Text ändern → dieselbe Note-Karte auf zwei Boards zeigt sofort den neuen Text.
4. Karte löschen → Note existiert weiter; `Remove link everywhere` → Link gelöscht.
5. Canvas mit 5.000 Karten → Pan/Zoom p99 Frame ≤ 16,7 ms.
6. Gleichzeitige Änderung in CORTEX und extern → Konfliktdatei `*.conflict-<datum>.canvas` + Inbox-Eintrag.
7. Defekte `.canvas`-Datei → Fehlerzustand mit Zeile/Spalte, kein Absturz.
8. `Fill from question` für Demo-Projekt → ≤ 60 Karten in Phasen-Gruppen, `Undo` entfernt alle.
9. Standard-Typen nach Phase-8-Migration vorhanden (12 Typen, Felder laut §4.3).
10. Feldwert-Vorschlag mit Konfidenz 0,7 → Inbox; mit 0,85 → gesetzt `source = ai`.
11. Menschlicher Feldwert + erneuter `fill_fields` → Wert unverändert.
12. Rolle einer Person ändert sich → alter Wert mit `valid_to`, neuer aktiv, Verlauf sichtbar.
13. Filter `type:Book status:reading rating>=4` → exakt die erwarteten Entities der Fixture.
14. Board-Spalte wechseln → Feldwert geändert + Ledger-Eintrag; Kartenposition allein → kein Ledger-Eintrag.
15. Frontmatter in Obsidian ändern → Wert in CORTEX mit `source = user`.
16. Outliner: 200 Zeichen tippen ohne Pause → genau ein Ledger-Eintrag nach 2 s Leerlauf.
17. Unveränderter Block nach Blur → kein neuer Eintrag.
18. Referenzierter Block geändert → Embed zeigt neue Fassung + `edited`, alte Fassung abrufbar.
19. `note_blocks` existiert, Tabelle `blocks` unverändert (Ledger-Blöcke).
20. Studio-Mock liefert Aussage ohne gültige Quelle → Aussage entfernt, `dropped_statements = 1`.
21. SM-2: Karte mit Bewertungen Good, Good, Good → Intervalle 1, 6, 15 Tage; ease 2,5 bleibt.
22. SM-2: Bewertung Again → `reps = 0`, Intervall 1 Tag, ease sinkt, min. 1,3.
23. Quelle einer Karte vergessen → Karte gelöscht; per Amend korrigiert → `needs_review`.
24. Audio-Briefing 8 min lokal → Dauer 6:48–9:12, Kapitelmarken, Transkript mit Belegen; kein Netzverkehr.
25. Externe Stimme bei Auswahl mit Medical-Inhalt → abgelehnt mit Hinweis, nichts gesendet.
26. Quiz: falsche Option, die laut Akte wahr ist → ersetzt.
27. `No AI`-Modus → Mind Map, Zeitstrahl verfügbar; Audio-Briefing zeigt `Needs an AI model…`.
28. Research: gesendete Suchanfragen enthalten keinen Text aus Records (Netzwerk-Mitschnitt mit Canary-Text).
29. Research: Web-Satz, der Dead End empfiehlt → Markierung `CONTRADICTS A DEAD END`.
30. Research offline → nur eigene Akte, Hinweistext exakt.
31. Reader: URL speichern → Absätze als Records `author = quoted`; Highlight → Ledger-Eintrag `author = human`.
32. Daily Review mit festem Datum-Seed → deterministisch dieselben 5 Highlights.
33. Launcher öffnet ≤ 100 ms; `+ idea` speichert und versiegelt; `?` liefert Antwort mit Beleg.
34. Plugin ohne `write:notes` ruft `notes.create` → `CX-PLUGIN-003`.
35. Plugin versucht `fetch` direkt → durch CSP blockiert; `net.fetch` auf nicht gelistete Domain → abgelehnt.
36. Plugin überschreitet 64 MB → Plugin `disabled`, Hauptfenster läuft weiter.
37. Plugin-Schreibaktion → Ledger `author = machine`, Client `plugin:<id>@<version>`.
38. Beispiel-Plugin „Weekly Digest“ erzeugt Note; ohne Ideen Text `No new ideas this week.`
39. Plugin-Update mit neuem Recht `network` → erneute Bestätigung nötig, vorher deaktiviert.
40. Meeting ohne `I told everyone` → Aufnahme startet nicht.
41. Meeting: Mikrofon-Spur `author = human`, Systemaudio `quoted`; Audio nach 30 Tagen gelöscht, Hash im Ledger bleibt.
42. MCP-Versuch, ein Meeting zu starten → abgelehnt.
43. Task-Erkennung „ich muss noch die Rechnung schicken bis Freitag“ → Inbox-Vorschlag mit Fälligkeit nächster Freitag; nie automatisch angelegt.
44. Task abhaken → Outcome-Eintrag mit Verweis auf Ursprung; wöchentliche Wiederholung → nächste Instanz +7 Tage.
45. Kalender: Zusammenfassung an KI enthält `Participant 1…n`, keine Namen.
46. Journal: Fotos und Ort erscheinen nie in KI-Anfragen oder Publish-Ausgabe.
47. Screen Memory: Fenster mit `AXSecureTextField` → keine Aufnahme; Text nach Frist hart gelöscht; nie in Recall.
48. Screen Memory erzeugt keine Ledger-Einträge; `Keep this` → Record mit `claimed_at` = Aufnahmezeit.
49. Publish mit versiegelter Kategorie → blockiert ohne `Keep anyway`; Ausgabe lädt keine externen Ressourcen.
50. Publish-Proof einer Seite → statische Prüfseite zeigt grün; geändertes Zeichen → rot.
51. Sync zweier Geräte offline gleichzeitig → beide Ketten gültig, `Verify ledger` grün pro Gerät, Konflikt als `2 versions`.
52. Manipuliertes Segment (1 Byte) → Signatur ungültig, `CX-SYNC-004`, nichts übernommen.
53. Sync-Ordner enthält keinen Klartext (Suche nach Canary-Text → 0 Treffer).
54. Forget auf Gerät A → Inhalt nach Abgleich auf Gerät B gelöscht, Tombstone vorhanden.
55. iPhone-Erfassung → `claimed_at = sealed_at`, nach Sync am Mac sichtbar mit `origin_device_id`.
56. Keine UI-Texte, Routen oder MCP-Tools zu §19 vorhanden (Suche nach „share with“, „compensation“, „heir“ in `src/` → 0).
57. Phase-8/9-Abnahme: `docs/SUPERSET.md` enthält je Funktion drei Sätze „warum besser“, Vergleichs-Screenshots und Liste der Schwächen.
