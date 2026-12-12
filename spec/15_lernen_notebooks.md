# 15 – Learn (Anki-Klasse) und Notebooks (NotebookLM-Klasse)

> Positionierung in einem Satz: **CORTEX bringt Obsidian, ein datiertes KI-Gedächtnis, Anki, NotebookLM und jede KI in einer App zusammen.** Diese Datei schliesst die zwei Lücken, die dafür noch fehlen: ein vollwertiges Lernsystem mit Wiederholung auf Anki-Niveau (Bereich **Learn** der Sidebar) und **Notebooks** – kuratierte Quellen-Sammlungen mit belegten Antworten, Audio-Übersichten und Lernmaterial. Gehört in Phase 8 (ersetzt dort die knappen Punkte „Lernkarten mit Wiederholung“ und „Studio“ aus `02_superset_funktionen.md`, wo sie sich überschneiden, gilt diese Datei). Daten: `03_datenmodell.md`, Recall: `05_gedaechtnis_recall.md`, Design: `08_design_bildschirme.md`, Animation: `09_visualisierung_animation.md`.

## Teil A – Learn: Wiederholung auf Anki-Niveau

### A1. Grundsätze

- Mindestens alles, was ein Mensch in Anki täglich braucht, muss gehen: Decks, Kartentypen, Wiederholung nach Algorithmus, Statistiken, Import/Export, Bilder, Audio, Formeln, Tastatur-Bedienung.
- Besser als Anki, weil: Karten entstehen auf Wunsch **aus der eigenen Akte** (Notes, Lessons, Highlights, Gespräche), jede Karte verweist auf ihre Quelle, das Gehirn zeigt, was man vergisst, und Lessons (Fehler, die die KI gemacht hat) können auch für den Menschen Karten werden.
- Nie automatisch Karten anlegen ohne Bestätigung: die KI schlägt vor, der Mensch nimmt an (einzeln oder als Stapel).

### A2. Datenmodell

| Begriff | Bedeutung |
|---|---|
| **Deck** | Sammlung von Karten, verschachtelbar (`Uni::Bio::Zellen`) |
| **Note Type** | Vorlage mit Feldern und Karten-Vorlagen (wie in Anki) |
| **Card Note** | ein Datensatz mit Feldern (Vorder-/Rückseite, Lückentext …); heisst intern `card_notes`, um nicht mit CORTEX-Notes zu kollidieren |
| **Card** | eine abfragbare Karte, aus einer Card Note erzeugt (z. B. 3 Lücken = 3 Karten) |
| **Review** | ein Abfrage-Ereignis mit Bewertung |

Standard-Note-Types: `Basic`, `Basic (and reversed)`, `Basic (type the answer)`, `Cloze` (`{{c1::…}}`, auch verschachtelt c1/c2 auf einer Note), `Image Occlusion` (Rechtecke/Ellipsen/Polygone über einem Bild, „hide one / hide all“), `Definition` (Begriff ↔ Definition aus Entities), `Lesson` (Situation → richtiges Verhalten, aus CORTEX-Lessons). Eigene Note Types mit Feldern und HTML/CSS-Vorlagen (Anki-kompatible Template-Syntax `{{Field}}`, `{{#Field}}…{{/Field}}`, `{{FrontSide}}`, `{{cloze:Text}}`, `{{type:Field}}`).

### A3. Planer (Scheduler)

- **FSRS** (Free Spaced Repetition Scheduler, aktuelle Version beim Bau prüfen; offene Implementierung, z. B. Rust-Crate `fsrs`) als Standard, mit Ziel-Erinnerungsrate (Standard 90 %, wählbar 70–97 %).
- Bewertungen: **Again · Hard · Good · Easy** (Tasten 1–4, Leertaste = Good), Anzeige der nächsten Abstände über den Knöpfen.
- Zustände: New → Learning → Review → Relearning; Lernschritte (Standard 1 min, 10 min), Neue Karten pro Tag (Standard 20), Wiederholungen pro Tag (Standard 200), Tageswechsel (Standard 04:00 lokal).
- **Optimierung**: Parameter werden aus der eigenen Review-Historie optimiert (ab 1.000 Reviews, monatlich, mit Vorher/Nachher-Kennzahl), ehrlich angezeigt.
- Zusätzlich auswählbar: SM-2 (Anki-Klassik) für Menschen, die das gewohnt sind.
- Funktionen: Begraben (Bury) von Geschwister-Karten, Aussetzen (Suspend), Markieren, Notiz zur Karte, „Leech“-Erkennung (≥ 8 Fehlversuche → markiert + Vorschlag, die Karte umzuschreiben), Filter-Decks (Suche → temporärer Stapel, z. B. „alles fällige zu Projekt X“), Lernen vor Termin („Cram“) ohne Planer-Wirkung.
- Suche mit Anki-ähnlicher Syntax (`deck:Bio tag:prüfung is:due prop:ivl>30 "Mitochondrium"`), zusätzlich semantisch über CORTEX.

### A4. Karten aus der Akte erzeugen

| Quelle | Was entsteht | Regel |
|---|---|---|
| Note (Hub-Note) | Basic/Cloze-Karten zu den Kernaussagen | jede Karte mit Beleg-Zitat und Link |
| Lesson | Karte „Situation → Regel“ | nur auf Wunsch (Schalter „learn my lessons“) |
| Reader-Highlight | Cloze aus dem markierten Satz | Highlight-Quelle bleibt verlinkt |
| Entity (Person, Begriff) | Definition-Karte | aus Facts mit höchster Konfidenz |
| Notebook (Teil B) | Lernstapel zum Notebook | wie NotebookLM-Lernkarten, aber planbar |
| PDF/Vorlesung | Karten pro Abschnitt, Bilder als Image Occlusion | Seitenzahl im Beleg |
| Gespräch | Karten aus „Erklär mir …“-Antworten der KI | Autor `machine` sichtbar markiert |

- Qualitätsregeln für erzeugte Karten (im Prompt und programmatisch geprüft): eine Information pro Karte, Frage eindeutig beantwortbar, keine Ja/Nein-Fragen, Antwort ≤ 25 Wörter (ausser Liste), keine Hinweise in der Frage, die die Antwort verraten, Duplikat-Prüfung (Embedding-Ähnlichkeit > 0,92 → zusammenführen vorschlagen).
- Vorschau-Stapel: Vorschläge erscheinen in **Review** (Sidebar), annehmen mit `A`, verwerfen mit `X`, bearbeiten mit `E`.

### A5. Abfrage-Bildschirm

- Vollflächig, ruhig: Karte zentriert auf Schwarz (bzw. Theme), Text 22–28 px, Bilder bis 70 % Höhe, Formeln mit KaTeX, Code mit Syntax-Hervorhebung, Audio-Feld mit Play-Taste (`R` = wiederholen).
- Oben dünne Fortschrittslinie (heute fällig / erledigt), unten die vier Knöpfe mit nächsten Abständen in Mono.
- Unter der Antwort: Quelle der Karte als kleiner Chip („from: Note · Cell biology · 12 Mar 2026“), Klick öffnet sie in der Detail-Spalte.
- **Animation:** Umdrehen der Karte als kurzer Partikel-Zerfall der Vorderseite (200 ms) und Aufbau der Rückseite; richtige Antwort → ganz kurzer, ruhiger Lichtpuls am Rand in Palettenfarbe; im Gehirn (wenn sichtbar) leuchtet der zugehörige Punkt.
- Tastatur komplett: Leertaste umdrehen, 1–4 bewerten, `U` rückgängig, `E` bearbeiten, `@` aussetzen, `-` begraben, `*` markieren, `Esc` beenden.

### A6. Statistiken (im CORTEX-Look)

- Heute: gelernt, Zeit, Erinnerungsrate.
- **Vergessens-Karte im Gehirn**: In der Anatomy-Ansicht können Punkte nach „Wissens-Stabilität“ eingefärbt werden (FSRS-Stabilität der verknüpften Karten); Regionen, die man vergisst, werden dunkel – ein Blick zeigt, wo das Wissen bröckelt.
- Diagramme: Fälligkeiten der nächsten 30 Tage, Review-Kalender (Heatmap wie Calendar-Antwort), Intervall-Verteilung, Erinnerungsrate je Deck, Lernzeit pro Tag, Streak (ohne Druck-Mechaniken, keine roten Warnungen).
- Klartext-Antwort wie bei den ANSWERS, z. B. „You remember 91 % of what you review. Weakest deck: Organic chemistry (78 %).“

### A7. Kompatibilität

- **Import** `.apkg` und `.colpkg` (Anki-Paketformat: SQLite-Sammlung + Medien; Format beim Bau gegen aktuelle Anki-Version prüfen, ältere Schemas unterstützen), inklusive Review-Historie, Planer-Zustand, Medien, Note Types.
- **Export** `.apkg` (pro Deck) – damit kann man jederzeit zurück zu Anki oder auf AnkiMobile/AnkiDroid lernen.
- **CSV/TSV**-Import mit Feld-Zuordnung.
- **AnkiConnect-kompatible lokale API** (auf `127.0.0.1`, mit Token): die wichtigsten Aktionen (`deckNames`, `addNote`, `findCards`, `cardsInfo`, `guiBrowse` …) beantworten, damit vorhandene Werkzeuge und Browser-Erweiterungen, die mit Anki sprechen, auch mit CORTEX funktionieren. Liste der unterstützten Aktionen dokumentieren.
- Kein Sync mit AnkiWeb (fremder Dienst); Lernen unterwegs über den iPhone-Begleiter (Phase 9) bzw. Export.
- MCP-Tools: `make_cards(source, deck, count?)`, `due_cards(deck?)`, `review_stats(period)` – damit eine KI z. B. sagen kann „du vergisst gerade X, soll ich dir dazu Karten machen?“.

## Teil B – Notebooks (NotebookLM-Klasse)

### B1. Was ein Notebook ist

Eine **kuratierte Sammlung von Quellen** zu einem Thema: ausgewählte Notes, Gespräche, Ordner, PDFs, Webseiten, YouTube-Transkripte (über die offizielle Untertitel-Datei, falls verfügbar), Audio. Ein Notebook ist eine Ansicht auf die Akte plus zusätzliche Dateien; nichts wird doppelt gespeichert.

### B2. Funktionen

| Funktion | Beschreibung |
|---|---|
| **Fragen nur an diese Quellen** | Chat, der ausschliesslich aus den Notebook-Quellen antwortet; jede Aussage mit Fussnote; Klick springt zur Stelle (PDF-Seite, Zeitmarke im Audio) |
| **Quellen-Leitfaden** | automatische Zusammenfassung pro Quelle, Kernbegriffe, vorgeschlagene Fragen |
| **Audio-Übersicht** | gesprochenes Gespräch zweier Stimmen über das Notebook (Länge 3/8/15 min, Ton: locker/sachlich/kritisch, Sprache wählbar); Skript wird zuerst als Text erzeugt, jede Aussage mit Quelle, dann vertont (lokale Stimme oder ElevenLabs mit eigenem Key); Transkript mit Quellen-Links neben dem Player; „Unterbrechen und fragen“ während der Wiedergabe |
| **Video-/Folien-Übersicht** | Präsentations-Gliederung + automatisch erzeugte Folien im CORTEX-Look (Text, Diagramme aus den Daten, keine KI-Bilder) |
| **Mind Map** | radiale Karte der Themen des Notebooks im Partikel-Look, Knoten anklickbar → Frage dazu |
| **Lernkarten & Quiz** | erzeugt Karten direkt in Learn (Teil A) und ein Quiz (Multiple Choice, offene Fragen) mit Auswertung und Quellen zu jeder Antwort |
| **Lernleitfaden / FAQ / Zeitstrahl / Briefing** | je als Note speicherbar |
| **Vergleich** | zwei Quellen nebeneinander: Übereinstimmungen, Widersprüche (mit Zitaten) |
| **Was fehlt?** | Lücken: Fragen, die die Quellen nicht beantworten, mit Vorschlag für Research (Web) |
| **Teilen** | Notebook als statische Seite (Publish) oder als Export-Paket; Audio als MP3 |

### B3. Besser als das Original, weil

- die Quellen auch **das eigene Leben** sein können (eigene Gespräche, Notizen, Entscheidungen), nicht nur hochgeladene Dateien,
- das Notebook die eigenen **Lessons und Dead Ends** kennt und bei Widersprüchen darauf hinweist,
- Lernkarten in einen **echten Planer** (FSRS) gehen statt einmaliger Abfrage,
- alles lokal und mit jeder KI läuft, und jede Aussage **datiert und belegt** ist.

## Schema-Ergänzungen

```sql
CREATE TABLE decks (
  id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE, parent_id TEXT REFERENCES decks(id),
  config_json TEXT NOT NULL DEFAULT '{}', created_at TEXT NOT NULL
);
CREATE TABLE note_types (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, fields_json TEXT NOT NULL,
  templates_json TEXT NOT NULL, css TEXT NOT NULL DEFAULT '', kind TEXT NOT NULL DEFAULT 'standard'
);
CREATE TABLE card_notes (
  id TEXT PRIMARY KEY, note_type_id TEXT NOT NULL REFERENCES note_types(id),
  deck_id TEXT NOT NULL REFERENCES decks(id), fields_json TEXT NOT NULL, tags TEXT NOT NULL DEFAULT '',
  source_type TEXT, source_id TEXT, created_by TEXT NOT NULL CHECK (created_by IN ('user','ai','import')),
  created_at TEXT NOT NULL, updated_at TEXT NOT NULL
);
CREATE TABLE cards (
  id TEXT PRIMARY KEY, card_note_id TEXT NOT NULL REFERENCES card_notes(id) ON DELETE CASCADE,
  ord INTEGER NOT NULL, state TEXT NOT NULL CHECK (state IN ('new','learning','review','relearning')),
  due TEXT, stability REAL, difficulty REAL, reps INTEGER NOT NULL DEFAULT 0, lapses INTEGER NOT NULL DEFAULT 0,
  suspended INTEGER NOT NULL DEFAULT 0, buried_until TEXT, flagged INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX cards_due ON cards(state, due) WHERE suspended = 0;
CREATE TABLE reviews (
  id TEXT PRIMARY KEY, card_id TEXT NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
  rating INTEGER NOT NULL CHECK (rating BETWEEN 1 AND 4), reviewed_at TEXT NOT NULL,
  elapsed_days REAL, scheduled_days REAL, duration_ms INTEGER, state_before TEXT NOT NULL
);
CREATE TABLE fsrs_params (
  deck_id TEXT PRIMARY KEY REFERENCES decks(id), params_json TEXT NOT NULL,
  desired_retention REAL NOT NULL DEFAULT 0.9, optimized_at TEXT, review_count INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE notebooks (
  id TEXT PRIMARY KEY, title TEXT NOT NULL, description TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL
);
CREATE TABLE notebook_sources (
  notebook_id TEXT NOT NULL REFERENCES notebooks(id) ON DELETE CASCADE,
  source_type TEXT NOT NULL,            -- note | conversation | folder | file | web | audio
  source_id TEXT NOT NULL, added_at TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 1,
  PRIMARY KEY (notebook_id, source_type, source_id)
);
CREATE TABLE notebook_outputs (
  id TEXT PRIMARY KEY, notebook_id TEXT NOT NULL REFERENCES notebooks(id) ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK (kind IN ('audio','slides','mindmap','quiz','guide','faq','timeline','briefing','compare','gaps')),
  content_ref TEXT NOT NULL, created_at TEXT NOT NULL
);
```

## Tests & Abnahme

1. `.apkg` mit 5.000 Karten, Medien und Review-Historie importieren → Anzahl Karten, Medien, Reviews stimmen; fällige Karten heute entsprechen Anki ±1 %.
2. Export `.apkg` eines Decks → in aktueller Anki-Version ohne Fehler importierbar (manueller Abnahmetest, dokumentiert).
3. Cloze mit c1 und c2 in einer Note → 2 Karten; verschachtelte Lücken korrekt.
4. Image Occlusion „hide one“ → pro Maske eine Karte, nur die Maske der Karte verdeckt beim Umdrehen aufgelöst.
5. FSRS: gleiche Review-Folge wie Referenzimplementierung → gleiche Intervalle (Testvektoren der Bibliothek).
6. Optimierung ab 1.000 Reviews ändert Parameter, Vorher/Nachher-Kennzahl wird angezeigt.
7. Tageswechsel 04:00 lokal: Karte fällig „morgen“ erscheint nicht um 23:00.
8. Leech nach 8 Fehlversuchen markiert und Umschreib-Vorschlag erscheint.
9. Filter-Deck aus Suche `deck:Bio is:due` enthält genau die fälligen Bio-Karten.
10. KI-Karten aus einer Note: jede Karte hat Beleg-Zitat, wörtlich in der Quelle vorhanden.
11. Qualitätsregeln: Ja/Nein-Frage wird verworfen; Antwort > 25 Wörter wird gekürzt oder verworfen.
12. Duplikat (Ähnlichkeit > 0,92) → Zusammenführen-Vorschlag statt neuer Karte.
13. Keine KI-Karte wird ohne Annahme fällig.
14. Abfrage komplett per Tastatur bedienbar; `U` macht letzte Bewertung rückgängig.
15. Vergessens-Färbung im Gehirn entspricht den FSRS-Stabilitäten (Stichprobe von 20 Punkten).
16. AnkiConnect-kompatible API: `deckNames`, `addNote`, `findCards` liefern Anki-kompatible Antworten.
17. MCP `due_cards` und `make_cards` funktionieren, `make_cards` legt nur Vorschläge an.
18. Notebook-Chat antwortet nur aus aktivierten Quellen; Quelle deaktivieren → nicht mehr zitiert.
19. Audio-Übersicht: Skript hat zu jeder Aussage eine Quelle; Transkript-Links springen an die richtige Stelle.
20. Vergleich zweier Quellen zeigt Widersprüche mit wörtlichen Zitaten aus beiden.
21. „Was fehlt?“ schlägt Research nur nach Zustimmung vor (Netz).
22. Notebook-Mind-Map: Klick auf Knoten stellt eine Frage im Notebook-Chat.
23. Quiz-Auswertung zeigt zu jeder Antwort die Quelle.
24. Lernstatistiken in Calm/Off ohne Animation, Zahlen identisch.
25. Learn-Abfrage hält 60 fps inklusive Umdreh-Animation.
