# CORTEX – Start-Prompt

> Diesen Text als ersten Auftrag in eine neue Claude-Code-Session geben, gestartet im Ordner, in dem die App entstehen soll (z. B. `CORTEX/app`). Der Ordner `CORTEX/spec/` muss daneben liegen.

---

Du baust **CORTEX**, eine Desktop-App für macOS: das persönliche, lokale Langzeitgedächtnis für jede KI und gleichzeitig die versiegelte, datierte Akte der eigenen Gedanken, dargestellt als lebender Partikel-Nebel in Gehirnform, mit spektakulären Animationen.

Die komplette Spezifikation liegt in `../spec/`. Sie ist lang (rund 175.000 Wörter), weil die App in **einem Durchgang fehlerfrei** entstehen soll. Sie ist grösser als dein Kontextfenster, deshalb liest du sie in zwei Stufen:

1. **Vor dem Start komplett lesen:** `../CORTEX_Prompt.md` (Überblick), diese Datei, `10_phasen.md`, und von `01_vision_prinzipien.md` die Prinzipien und das Qualitätshandbuch.
2. **Pro Phase:** Bevor du eine Phase beginnst, liest du genau die Spec-Dateien bzw. Abschnitte, die `10_phasen.md` für diese Phase mit **[S]** nennt, plus deren „Tests & Abnahme“. Grosse Dateien abschnittsweise lesen (Inhaltsverzeichnis/Überschriften zuerst, dann gezielt). Halte die wichtigsten Entscheidungen jeder Phase in `docs/DECISIONS.md` fest, damit sie nach einer Kontext-Zusammenfassung erhalten bleiben.

## Lesereihenfolge (Nachschlagewerk)

| # | Datei | Inhalt |
|---|---|---|
| 1 | `../CORTEX_Prompt.md` | Kurzfassung: Überblick über alles, gemeinsame Begriffe |
| 2 | `01_vision_prinzipien.md` | Warum, für wen, Prinzipien, Arbeits- und Qualitätshandbuch (One-Shot-Regeln) |
| 3 | `03_datenmodell.md` | **Verbindliches** Datenmodell, komplettes DDL |
| 4 | `04_import.md` | Jede Quelle, Pipeline, Job-Queue, Redaction |
| 5 | `05_gedaechtnis_recall.md` | Gedächtnis-Pipeline mit LLM-Prompts, Recall-Engine, Evaluation |
| 6 | `06_siegel_sicherheit.md` | Ledger, Merkle, Zeitstempel, Proofs, Sicherheit, Bedrohungsmodell |
| 7 | `07_mcp_cli_proxy_technik.md` | MCP-Tools, Hooks, CLI, Proxy, REST-API, Technik-Stack, Build, Release |
| 8 | `08_design_bildschirme.md` | Design-Tokens, Komponenten, jeder Bildschirm, UI-Texte, Tastenkürzel |
| 9 | `09_visualisierung_animation.md` | Partikel-Engine, alle Formen und Antworten, alle Animationen |
| 10 | `02_superset_funktionen.md` | Canvas, Collections, Studio, Research, Reader, Meetings … (Phase 8–9) |
| 11 | `11_custody_marktplatz.md` | Aufgeteilter Schlüssel, Gate, Receipts, Terms, Erbe, Blindtest (Phase 10); Ideen-Marktplatz (Phase 11) |
| 12 | `03b_schema_ergaenzungen.md` | Alle Schema-Ergänzungen aus den anderen Dateien, gesammelt |
| 13 | `10_phasen.md` | Bauphasen 0–11 als abhakbare Aufgabenlisten mit Abnahmekriterien |
| 14 | `12_pulse_dashboard.md` | Nachtrag: Ansicht Pulse (Live-Dashboard der KI-Nutzung, Kacheln, Energie-/Wasser-/CO₂-Schätzungen, Hero-Szenen) für Phase 5 und 6 |
| 15 | `13_council_agenten.md` | Nachtrag: Council (eine Frage an mehrere Modelle mit gemeinsamem Recall, Kreuzprüfung, Herkunft je Satz, lernender Modell-Router) und die Ansichten Constellation, Pipeline (Phase 6), Candidates, Hypothesen-Baum, Scoreboard (Phase 8), Globus (Phase 11) |
| 16 | `14_code_swarm_themes.md` | Nachtrag: Code Swarm (Datei-Schwarm einer Coding-Sitzung) und Agent Ops (Rollen-Dashboard) in Phase 6, Themes Blueprint und CRT in Phase 5, Session Spectrum und CRT-Start in Phase 8 |
| 17 | `15_lernen_notebooks.md` | Nachtrag: **Learn** (Wiederholung auf Anki-Niveau: FSRS, Kartentypen inkl. Cloze und Image Occlusion, `.apkg`-Import/-Export, AnkiConnect-kompatible API, Karten aus der Akte) und **Notebooks** (NotebookLM-Klasse: quellengebundener Chat, Audio-Übersicht, Mind Map, Quiz, Vergleich, Lücken), beides Phase 8 |
| 18 | `16_3d_drehen_hyperreal.md` | Nachtrag, verbindlich: **jede Grafik frei drehbar** (Orbit, Zoom auf den Cursor, Trägheit, Orientierungs-Würfel, Tastatur, feste Blickwinkel), auch flache Ansichten; **Gehirn und Nervensystem hyperrealistisch** aus einem lizenzierten Atlas (Blender-Skript, Ebenen „Tissue“ und „Mind“ mit Mischregler, Schnitt-Ebene, Explosionsansicht); Phase 2 (Kamera, Anatomie-Grundlage), Phase 5/6 (Feinschliff, alle Ansichten drehbar) |
| 19 | `17_aktivitaet_gegenpruefung_bewahrung.md` | Nachtrag: **weitere Aktivitätsquellen** (E-Mail, Kalender, Git, Dokument-Versionen, Shell, Browser, Medien-Metadaten, jede einzeln opt-in) mit Day-Ansicht; **Gegenprüfung** mit unabhängigen Zeugen (DKIM, signierte Commits, Anbieter-Export vs. Live, zweites Gerät, Witness-Signatur, Veröffentlichung) und Belegstärke 0–5; **Bewahrung** (Preservation Package in offenen Formaten mit Prüfprogramm, 3-2-1-Kopien verschlüsselt, monatliche Fixity, Re-Stamping mit `hash_alg`); Phasen 6, 7, 9, 10 |
| 20 | `18_promo_videos.md` | Nachtrag: **Phase 12 – Launch-Filme** (startet erst nach Abnahme von Phase 7, nichts davon vorziehen): das **Promo Studio** (`promo/`, CLI `cortex promo …`: Drehbuch → Beat-Analyse → Bild-für-Bild-Aufnahme der echten App im Aufnahme-Modus mit der Demo-Akte → Kinetic-Typo → automatische Prüfung → Kritiker) und **8 Video-Stile A–H**. Alles aus der echten App, nichts nachgebaut; eigene oder lizenzierte Musik; **Videos werden nie automatisch veröffentlicht** |
| 21 | `19_range_polymath.md` | Nachtrag: **Range** – Wissensgebiete pro Eintrag (`fields`, `record_fields`), **Brücken** und **Transfers** zwischen Gebieten, die neuen ANSWERS **Range** (Treemap), **Bridges** (Linienbündel), **Fields × Time**, **Transfers** und **Lineage** (Phase 5), die Kennzahlen `RANGE`/`BRIDGES`/`TRANSFERS`, „from another field“-Einträge im Recall und die MCP-Tools `bridges` und `range` (Phase 6) sowie Promo-Stil **I „Polymath“** (Phase 12) |
| 22 | `20_wenig_ram.md` | Nachtrag, **verbindlich ab sofort und rückwirkend**: CORTEX belegt sehr wenig Arbeitsspeicher und behält trotzdem alle Funktionen und den ganzen Look. Budgets über alle Prozesse (Hintergrund ≤ 45 MB, Fenster offen in Ruhe ≤ 220 MB, Volllast ≤ 300 MB), Messwerkzeug `scripts/ramcheck.mjs` im Gate, Fenster zu = WebView weg, ein einziger Grafik-Kontext, Modelle nur bei Bedarf, Look-Vergleich per SSIM und Kritiker |
| 23 | `21_startfilm_anmeldung.md` | Nachtrag: **Startfilm und Anmeldung** beim Kaltstart. Echte Code-Zeilen von CORTEX zeichnen ein Gehirn (Atlas-Vorlage, am Ende nur Knoten), das Gehirn lebt, aus Gedanken-Funken formt sich das Anmeldefenster mit der Website-Wortmarke „cortex“, Anmeldung lokal mit Benutzername + Passwort oder Touch ID (kein Konto, kein Server), dann „Welcome, {Name}“ in Code, dann startet die App. Vor der Anmeldung nichts aus der Akte sichtbar; RAM nach Spec 20 |
| 24 | `22_eingebaute_ki.md` | Nachtrag: **Eingebaute KI (offline)**. Neuer Antrieb `memory.local_engine = builtin` für den bestehenden Modus `local` (neben Ollama): offenes Modell, per Messung gewählt, nach RAM gestuft, einmaliger Download nur nach Klick, Hilfsprozess `cortex-llm` nur über Unix-Socket und ohne Netz, nur während Jobs geladen (Spec 20), Qualitäts-Eval pro Aufgabe mit Rückfall auf No AI. Onboarding: `Use my AI subscription · Built-in AI (offline) · No AI` |
| 25 | `23_cli_freigabe_sicherheit.md` | Sicherheits-Nachtrag, **verbindlich ab sofort und vor jeder weiteren Arbeit**: Socket und 600er-Dateien beweisen nur „derselbe Benutzer“, nicht „der Mensch“. Der Dienst erkennt jeden Aufrufer selbst (Peer-PID, Vorfahren, Code-Signatur) als `app`, `cli:human`, `cli:<agent>` oder `cli:unknown`; Agenten mit Shell brauchen dieselbe Freigabe wie über MCP; `x-cortex-tty` wird ignoriert; `allow` nur mit `la_proof`; `api.token` nicht mehr auf der Platte |
| 26 | `24_pruefdatum_hypothesen.md` | Nachtrag: **Prüfdatum für Hypothesen** (aus der Ideen-Prüfung, beide Kritiker 8/10 in dieser Form). Festlegung als gewöhnlicher, versiegelter Record mit festen Zeilen, abgeleitete Spalten an `directions`, Auflösung als normales Outcome, nur ehrliche Zählungen, nie an KIs, keine Formatänderung. Phase 5 und 9 |
| 27 | `25_carry_over.md` | Nachtrag: **Carry over** (aus der Ideen-Prüfung, beide Kritiker 8/10 in dieser Form). Neuer Recall-Modus `CarryOver` mit `source_conversation`, Prompt `continue_from`, Resource `cortex://carry/{conv}`, CLI `cortex carry`, kein LLM im Pfad, Vorschau-Pflicht, Copy standardmässig aus, Echo-Regel für eingefügte `<cortex_memory>`-Blöcke. Phase 4, 7, 8 |

## Vorrang bei Widersprüchen

1. `03_datenmodell.md` gilt für alles, was die Datenbank betrifft. Abschnitte „Schema-Ergänzungen“ in anderen Dateien sind dort bereits eingepflegt oder werden von dir zuerst eingepflegt (Migration), bevor du die Funktion baust.
2. Sonst gilt die **detailliertere** Spec-Datei vor der Kurzfassung.
3. Widersprechen sich zwei Spec-Dateien, entscheide nach den Prinzipien in `01_vision_prinzipien.md` und halte die Entscheidung in `docs/DECISIONS.md` fest.

## Bereits entschiedene Abstimmungen zwischen den Dateien

Diese Punkte wurden beim Zusammenführen entschieden. Sie gelten vor allem anderen:

| Thema | Entscheidung |
|---|---|
| Themes und Paletten | Namen aus `08_design_bildschirme.md` gelten: Themes u. a. **Original**, **Pine**, **Ember**; Paletten **Default, Lava, Ocean, Forest, Aurora, Mono, Sunset**. Ältere Namen in der Kurzfassung (Black, Violet Nebula, Spectrum …) sind überholt. |
| Navigation | `08`: **Brain · Navigator · Numbers · Timeline · You · Lab · Review · Files · Learn · + Add**. Ersetzt „Brain · Notes · Write · Add · More“ überall. |
| Zwei Slider | Beide existieren: **ARRANGEMENT „Anatomy ↔ lens“** im lens-Panel (Struktur ↔ Bedeutung) und **FORM „Anatomy ↔ Layout“** im VIEW-Drawer (Gehirnform ↔ gewählte Form). `09` implementiert beide. |
| `records.hash` | Wie in `03`: aus Quelle + Dedupe-Schlüssel; die Text-/Zeit-Regel der Kurzfassung lebt als `text_fp` (120-s-Fenster) weiter. |
| Volltextsuche | Drei FTS-Tabellen (`fts_records`, `fts_notes`, `fts_memory`) wie in `03`. |
| Ledger-Operationen | Erlaubt: `add`, `amend`, `tombstone`, `outcome`, `note`, `gap`. Die genaue Byte-Kodierung steht in `06`; der hashbare Inhalt in `03`. Bei Abweichung gilt `06` für die Kodierung, `03` für die Felder; Test-Vektoren aus `06` müssen danach weiter stimmen. |
| Client im Siegel | Der Name/ID des schreibenden Clients (Agent, Plugin) gehört zum versiegelten `author`-Feld. |
| `reaction` im Ledger | Nur wenn beim Siegeln bekannt; spätere Reaktionen sind abgeleitete Annotationen, kein Ledger-Eintrag. |
| Sync | Jedes Gerät führt eine eigene Kette (`02`); `cortex verify` prüft alle Geräteketten. |
| Screen Memory | Liegt ausserhalb der Akte: keine Records, keine Ledger-Einträge, eigene Löschfristen. |
| Outliner | Tabelle heisst `note_blocks` (`blocks` = Tagessiegel). |
| `03` Abschnitte 12–14 | Dort nur als Spaltentabellen; in Phase 0 vollständiges DDL daraus und aus `03b` erzeugen. |
| Doppelte Tabellen (`folders`, `inbox_items`, `undo_log`, `tag_runs` …) | In Phase 0 zu je einer Tabelle zusammenführen; Name und Felder aus `03`, fehlende Felder aus `05`/`07` ergänzen. |
| Vorhandener Prototyp | Auf dem Entwicklungs-Mac liegt bereits eine Akte im Format v1 (`~/Library/Application Support/CORTEX`). Nie überschreiben; Übernahme nur über die Brücke aus `06` (`v1_bridge`) und erst nach Backup. |
| Updater | Prüft nach Set Up auf Updates, mit sichtbarem, abwählbarem Haken. |
| Rendering-Basis | WebGL2 ist Pflicht-Basis; WebGPU und 120 Hz nur, wo nachweislich verfügbar. |
| `--text-label` | Neuer Token (0.48 Deckkraft) für Versal-Labels wegen Kontrast; `--text-3` nur für Dekoratives. |
| Lernkarten und Studio | `15_lernen_notebooks.md` gilt vor `02` (§6 Studio, Lernkarten) und vor `03` (`review_cards`, `review_log`, `studio_items`): Karten leben in `decks`/`note_types`/`card_notes`/`cards`/`reviews`/`fsrs_params`, Studio-Ausgaben in `notebooks`/`notebook_sources`/`notebook_outputs` (Migration `V0011`). Eine Ad-hoc-Auswahl ist ein temporäres Notebook. Daily Review des Readers läuft über Learn. |
| Drehen und Anatomie | `16_3d_drehen_hyperreal.md` gilt vor `09` für Kamera/Drehen und für alles, was Gehirn oder Nervensystem darstellt: die Anatomy-Form ist echte Atlas-Anatomie (Z-Anatomy, CC BY-SA 4.0, `assets/anatomy/` mit eigener LICENSE), nicht mehr die stilisierte SDF-Form aus `09` §5.1; die übrigen Formen bleiben abstrakt. Tabellen `anatomy_regions`, `anatomy_assignment`, `camera_bookmarks` (Migration `V0012`). |
| Algorithmus-Agilität | `ledger_entries.hash_alg` und `blocks.hash_alg` (Standard `sha256`, Migration `V0013`) gehören zum Versiegelten und sind nach dem Einfügen unveränderlich; die Byte-Kodierung aus `06` und ihre Test-Vektoren gelten unverändert für `sha256`. Ein Wechsel geschieht nur über Re-Stamping mit datiertem Übergangs-Eintrag (`17` C4). |
| Promo-Videos | `18_promo_videos.md` beschreibt die letzte Phase 12 (`10_phasen.md`). Sie beginnt erst nach Abnahme von Phase 7 und wird nicht vorgezogen. Aufgenommen wird nur die laufende App auf der Demo-Akte, nie die echte Akte (sie ist während der Aufnahme gesperrt). Die Videos bleiben Dateien in `promo/out/`; hochgeladen oder gepostet wird nie automatisch, nur nach ausdrücklichem OK des Menschen pro Video und Plattform. |
| Range und Brücken | `19_range_polymath.md` ergänzt `05` und `09`: Gebiete (`fields`) sind unabhängig von Spaces und Ordnern. Die Tabelle `bridges` aus `03`/`05` wird erweitert statt doppelt angelegt (`object_type`, `object_id`, `fields_json`, `strength`, `first_at`; Migration `V0017`, dort auch `fields`, `record_fields`, `transfers`); Zeiten wie überall als INTEGER UTC ms. Breite wird gezeigt, nie benotet. Promo-Stil I gehört zu Phase 12 und wird wie diese nicht vorgezogen. |
| Arbeitsspeicher | `20_wenig_ram.md` gilt vor den älteren Speicherzahlen in `04` (Import), `07` (Dienst < 400 MB), `09` (drei Undo-Kopien auf der GPU, Such-Worker 30–60 MB) und `16` (GPU ≤ 600 MB). Gespart wird an der Technik, nie an Funktionen, Partikelzahl im Standard oder Look; jede Phase muss die RAM-Budgets halten (Gate). |
| Start und Sperre | `21_startfilm_anmeldung.md` ersetzt beim Kaltstart die Boot-Signatur aus `09` §9.1 (ab Akt E werden deren Teile wiederverwendet) und gibt dem Sperrbildschirm aus `08` §5.38 sein Aussehen. Schlüssel, Passwort-Wrapping, Strict-Modus und Abklingzeit bleiben wie in `06`. Die Wortmarke folgt der Website (`cor` 700, `tex` 400). Die Touch-ID-Sperre aus Phase 7 wird mit diesem Block vorgezogen. |
| Eingebaute KI | `22_eingebaute_ki.md` ergänzt `05` §2: Modus bleibt `api | local | no_ai`, neu ist nur der lokale Antrieb `builtin` (Standard) neben `ollama`; alle Regeln für `local` (Space-Obergrenze, Versand-Gate, `free_local`, Drosselung) gelten unverändert. `08` §5.34 Schritt 2 heisst neu `Use my AI subscription · Built-in AI (offline) · No AI`. In `20` §2 kommt die Zeile „Eingebaute KI arbeitet“ dazu. |
| Sicherheit CLI/Socket | `23_cli_freigabe_sicherheit.md` gilt vor `07` §2.3, §2.4, §4.1 und §7: Die Klasse eines Aufrufers bestimmt der Dienst, nie ein Header oder der Client; `client = cli` ist nicht mehr automatisch freigegeben. |
| Hypothesen und Carry over | `24` und `25` ändern weder `CXE2` noch Proof-Schema noch `recall_log.surface`; sie ergänzen `03` §11.10, `05` (J9-Ausnahme, Recall-Modus), `07` §2.9/§2.10/§4.3, `04` §7.2 (Echo-Regel für alle Importer) und `08` §5.11. |
| Positionierung | CORTEX bringt Obsidian, ein datiertes KI-Gedächtnis, Anki, NotebookLM und jede KI in einer App zusammen. |

## Wie du arbeitest

1. Stufe 1 lesen (siehe oben). Dann `docs/PLAN.md` schreiben: Architektur in einer Seite, Reihenfolge, Risiken, echte offene Fragen (nur solche, die du nicht selbst entscheiden kannst). Kurz zeigen, dann ohne weitere Rückfragen bauen.
2. Die Phasen aus `10_phasen.md` der Reihe nach abarbeiten. Jede Aufgabe abhaken, jede Phase erst abschliessen, wenn **alle** Prüfungen aus `01_vision_prinzipien.md` (Definition of Done) und alle Tests aus den „Tests & Abnahme“-Abschnitten der betroffenen Dateien grün sind.
3. Nach jeder Phase: App starten, Screenshots und Animations-Videos aufnehmen, unabhängigen Kritiker-Subagenten bewerten lassen (er bekommt nur Bilder/Videos und die betroffenen Spec-Abschnitte), unter 8/10 nachbessern. Kurzer Bericht in `docs/PROGRESS.md`.
4. Nachfragen nur bei echten Blockern: fehlende Zugangsdaten, Kosten über der gesetzten Grenze, alles, was echte Daten des Menschen nach draussen schicken würde, oder lange Läufe über echte Daten (vorher Dauer und Kosten nennen).
5. Ehrlich bleiben: Nie „fertig“ melden, was nicht bewiesen ist.

## Ziel

Eine signierbare `.dmg`, die auf einem frischen Mac in unter 5 Minuten bis zum ersten wachsenden Gehirn läuft, jede angeschlossene KI messbar weniger Fehler wiederholen lässt, jeden Gedanken beweisbar datiert und so gut aussieht und sich bewegt, dass man sie filmen und posten will.

Beginne jetzt mit Stufe 1 des Lesens.
