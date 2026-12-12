# 01 – Vision, Personas, Prinzipien, Qualitätshandbuch, Glossar

> Teil der CORTEX-Spezifikation. Grundlage ist `../CORTEX_Prompt.md` (im Folgenden „Kurzfassung“). Diese Datei baut §0, §0b, §1 und §2 der Kurzfassung aus. Sie ist die Datei, nach der bei Widersprüchen zwischen anderen Spec-Dateien entschieden wird (siehe `00_START.md`, Vorrang Punkt 3).

---

## 0. Geltung und Lesart

### 0.1 Was diese Datei regelt

| Bereich | Abschnitt | Wofür der Bau-Agent ihn braucht |
|---|---|---|
| Vision und zwei Säulen | §1 | Um bei unklaren Details die Absicht zu kennen |
| Nicht-Ziele | §1.6 | Um Funktionen abzulehnen, die nicht hineingehören |
| Erfolgsmasse | §1.7 | Welche Zahlen die App selbst lokal misst und anzeigt |
| Personas und Szenarien | §2 | Als Vorlage für End-to-End-Tests und Demo-Abläufe |
| Produktprinzipien | §3 | Entscheidungsregeln mit erlaubt/verboten |
| Rangfolge bei Zielkonflikten | §3.13 | Was gewinnt, wenn zwei Prinzipien kollidieren |
| Arbeits- und Qualitätshandbuch | §4 | Ablauf pro Phase, Quality Gates, Definition of Done je Artefakt, Code-Stil, Fehler, Logging, Review, Kritiker |
| Glossar | §5 | Verbindliche Bedeutung aller Begriffe |

### 0.2 Verbindlichkeit

1. Die Kurzfassung ist die Wurzel. Spec-Dateien verfeinern sie, sie benennen nichts um und widersprechen ihr nicht stillschweigend.
2. Weicht eine Spec-Datei bewusst ab (weil die Kurzfassung technisch nicht sinnvoll ist, Kurzfassung §17.5), muss die Abweichung im Text als **„Abweichung von der Kurzfassung“** markiert sein und beim Bau in `docs/DECISIONS.md` als eigener Eintrag landen.
3. Bei Datenbank-Fragen gilt `03_datenmodell.md` (siehe `00_START.md`).
4. Wörter wie **muss**, **darf nicht**, **soll**, **kann** haben feste Bedeutung:
   - **muss / darf nicht**: harte Anforderung, ein Test prüft sie, ohne sie ist die Phase nicht fertig.
   - **soll**: Standard; Abweichung nur mit Eintrag in `docs/DECISIONS.md` und Begründung.
   - **kann**: optional, nur bauen, wenn die Phase sonst vollständig grün ist.
5. UI-Texte stehen in dieser Spezifikation in `Code-Schrift` oder in Anführungszeichen und werden **wörtlich** übernommen (Englisch, Gross-/Kleinschreibung exakt).

---

## 1. Vision

### 1.1 Das Problem in konkreten Zahlen

Ein typischer Mensch, der täglich mit KI arbeitet, hat nach einem Jahr:

- 1.500–6.000 Gespräche verteilt auf drei bis sechs Dienste und lokale Agenten (Chat-Webseiten, Coding-Agenten im Terminal, IDE-Assistenten).
- 50.000–300.000 einzelne Nachrichten, davon 20–40 % vom Menschen selbst geschrieben.
- Dutzende Male dieselbe Erklärung abgegeben („antworte auf Deutsch“, „wir nutzen Tauri, nicht Electron“, „frag vor langen Renders“).
- Dutzende Korrekturen, die beim nächsten Gespräch verloren sind, weil der Dienst sie nicht oder nur in einer kleinen, unsichtbaren Notiz behält.
- Keinen Beweis, wann ihm eine Idee eingefallen ist. Die Zeitstempel in den Exporten der Dienste kann jeder ändern, und sie gehören dem Dienst.

Das Wissen ist da, aber tot: verstreut, unverbunden, undatiert, fremdverwaltet.

### 1.2 Die Antwort in einem Satz

CORTEX ist eine lokale Schicht zwischen Mensch und jeder KI, die alles Gesagte **aufnimmt, versiegelt, verdichtet und zurückgibt**: als Gedächtnis für die KI und als beweisbare Akte für den Menschen.

### 1.3 Säule 1 – Das Gedächtnis für die KI

**Versprechen:** Jede angeschlossene KI bekommt vor dem Antworten in unter 300 ms die Regeln, Vorlieben, Entscheidungen, Sackgassen und den Kontext, die für genau diese Aufgabe gelten, und macht einen einmal korrigierten Fehler nicht wieder.

Was dazu gehört (Details in `05_gedaechtnis_recall.md` und `07_mcp_cli_proxy_technik.md`):

| Baustein | Aufgabe | Messgrösse |
|---|---|---|
| Lessons | Fehler → Korrektur → Regel, mit Geltungsbereich | `times_triggered`, `times_violated` pro Lesson |
| Preferences | Dauerhafte Arbeitsweise | Anteil Recalls, in denen passende Preferences enthalten sind |
| Decisions | Entscheidungen, die nicht neu aufgerollt werden | Anzahl „decision reopened“-Funde pro Woche (Ziel: sinkend) |
| Dead Ends | Verworfene Wege mit Grund | Anzahl erneut vorgeschlagener Dead Ends (Ziel: 0) |
| Recall | Hybrid-Suche, Packen ins Token-Budget | p95-Latenz < 300 ms, Precision@k |
| Zustellung | MCP, Hooks, Proxy, CLI | Anteil Sitzungen mit automatisch eingespieltem Kontext |
| Beweis der Wirkung | Lesson-Replay-Benchmark | Kennzahl `Mistakes avoided: NN %` im Today-Screen |

**Was „schlauer als je zuvor“ konkret heisst:** Dieselbe KI, mit CORTEX-Kontext, verletzt im Lesson-Replay-Benchmark (Kurzfassung §13) messbar weniger gelernte Regeln als ohne. Der Wert wird lokal berechnet, mit Datum angezeigt und nie geschönt (bei 0 Testfällen steht `Not measured yet`, nicht 0 % oder 100 %).

### 1.4 Säule 2 – Die datierte Akte des Menschen

**Versprechen:** Jeder Gedanke, der durch CORTEX geht, bekommt ein Datum, das niemand fälschen kann, auch CORTEX selbst nicht, und der Mensch kann später beweisen, dass er ihn zuerst hatte, ohne den Inhalt zu verraten.

Die Garantien, die die Akte gibt (Konstruktion in `06_siegel_sicherheit.md`):

| Garantie | Bedeutung für den Menschen | Gebrochen wäre sie, wenn … |
|---|---|---|
| Nur anhängen | Nichts verschwindet still | ein Eintrag geändert oder gelöscht werden kann, ohne dass `Verify ledger` rot wird |
| Ehrliches Datum | `sealed_at` ist der früheste Moment, für den CORTEX bürgt | ein importierter Chat von 2024 als „verified 2024“ angezeigt würde |
| Ohne Inhalt beweisbar | Proof mit Fingerprint statt Text | der Proof andere Einträge des Tages offenlegt |
| Unabhängig prüfbar | `cortex-verify` und statische Prüfseite | eine Prüfung CORTEX, ein Konto oder einen Server braucht |
| Gehört dem Menschen | Lokal, verschlüsselt, exportierbar | irgendetwas ausser dem Fingerprint ohne Einschalten das Gerät verlässt |
| Ehrliche Lücken | Pausen, „Not mine“, „Forget“ hinterlassen datierte Spuren | eine Lücke unsichtbar wäre |

### 1.5 Wie die Säulen zusammenhängen

Beide Säulen stehen auf **denselben Records**. Es gibt keinen zweiten Speicher „für die KI“:

```
                 ┌───────────────── abgeleitet, veränderbar ─────────────────┐
                 │  Notes · Facts · Lessons · Preferences · Decisions ·      │
                 │  Directions · Dead Ends · Tags · Ordner · Typen           │
                 └───────────────────────────▲───────────────────────────────┘
                                             │ provenance (jede Ableitung → Belege)
┌──────────────────────── die Akte, nur anhängbar ───────────────────────────────┐
│ Records (Text, Speaker, Authorship)  ←→  ledger_entries (Hash-Kette) → blocks │
└────────────────────────────────────────────────────────────────────────────────┘
```

Folgerungen, die überall gelten:

1. Eine Ableitung ohne `provenance`-Zeile darf nicht existieren (Ausnahme: vom Menschen selbst geschriebene Note, die selbst ein Record ist).
2. Wird ein Record vergessen („Forget“), müssen alle Ableitungen, deren **einziger** Beleg er war, mit verschwinden; Ableitungen mit weiteren Belegen verlieren nur diesen Beleg und werden zur Neuberechnung markiert.
3. Ein besseres Modell kann jederzeit alle Ableitungen aus derselben Akte neu erzeugen („Reprocess“), ohne die Akte anzufassen.

### 1.6 Nicht-Ziele (was CORTEX bewusst nicht ist)

| Nicht-Ziel | Darum | Folge für den Bau |
|---|---|---|
| Ein Cloud-Dienst | Akte gehört dem Menschen | Kein CORTEX-Server, kein Konto, keine Anmeldung, keine Telemetrie |
| Ein eigenes Sprachmodell | CORTEX macht vorhandene KIs besser | Anbieter-Abstraktion, kein Training eigener Modelle auf Nutzerdaten |
| Ein soziales Netz | Gedanken sind privat | Kein Teilen-Feed, keine Profile, keine Follower; Publish erzeugt nur statische Dateien |
| Überwachung anderer | Würde Vertrauen zerstören | Keine Funktion, die Daten fremder Geräte oder Konten einsammelt; Meetings nur mit sichtbarem Hinweis |
| Therapie, Diagnose, Bewertung der Person | Kein medizinischer oder psychologischer Dienst | Selbsterkenntnis-Ansicht spricht nur über Themen und eigene Worte, nie über Zustände („du bist depressiv“ ist verboten) |
| Produktivitäts-Druck | Ruhiges Instrument | Keine Streaks, keine Punkte, keine Push-Nachrichten ausser vom Menschen bestellten Erinnerungen |
| Wertversprechen für Daten | Kurzfassung §18 „Blindtest vor jedem Wert“ | Kein Text in der App, der die Akte „wertvoll“, „Asset“ oder „monetarisierbar“ nennt |
| Ein Ersatz für Backups | Akte ist nur so sicher wie das Gerät | Backup/Export prominent, Warnung ohne FileVault |

### 1.7 Erfolgsmasse (lokal gemessen, nie gesendet)

CORTEX misst seinen eigenen Erfolg **nur lokal** und zeigt ihn dem Menschen. Keine Zahl verlässt das Gerät.

| Kennzahl | Definition | Ziel | Wo sichtbar |
|---|---|---|---|
| Time to first nebula | Zeit von `Set Up` bis zu 1.000 sichtbaren Punkten | < 5 min auf frischem Mac mit vorhandener Claude-Code-Historie | Onboarding-Abschluss, `docs/PROGRESS.md` |
| Verified share | Anteil Einträge mit `claimed_at = sealed_at` an allen Einträgen der letzten 30 Tage | steigt mit Laufzeit; Anzeige ohne Ziel | Ledger-Ansicht Kopf |
| Recall latency p95 | aus `recall_log.latency_ms`, letzte 7 Tage | < 300 ms | Recall Log Kopf |
| Search latency p95 | eigene Messung pro Suche (Ring-Puffer 1.000 Werte im Speicher) | < 150 ms | Settings → Performance |
| Mistakes avoided | Lesson-Replay-Benchmark, letzter Lauf | steigt; Wert mit Datum und Fallzahl | Today |
| Recalls today | Anzahl `recall_log`-Zeilen heute, je Client | keine Vorgabe | Today, Menüleiste |
| Lessons applied | Summe `times_triggered` heute | keine Vorgabe | Today |
| Open inbox | offene Inbox-Punkte | < 30 (sonst Hinweis im Morning Brief) | Sidebar-Zähler |
| Frame time p99 | gemessen im Renderer, gleitend über 600 Frames | ≤ 16,7 ms (M1, Standard-Modus) | Settings → Performance, Debug-Overlay `⌥⌘P` |

Regel: Jede Kennzahl zeigt neben dem Wert die Grundgesamtheit („87 % · 46 cases · 28 Nov 2026“). Eine Zahl ohne Grundgesamtheit ist ein Fehler.

### 1.8 Der Moment, der alles erklärt

Der erste Start ist das Versprechen in 90 Sekunden. Ablauf, an dem jede Entscheidung gemessen wird:

1. Schwarzer Bildschirm, ein Punkt pulsiert, Text-Scramble dekodiert „cortex“.
2. Set-Up-Bildschirm nennt konkret, was gefunden wurde („Claude Code · 3,412 sessions · 214 MB“), und was installiert wird. Ein Knopf: `Set Up`.
3. Nach Touch ID beginnt der Import. Oben im Canvas: „Living files are loading.“
4. Das Rückenmark wächst von unten, Funken fliegen von der Quelle am Rand ein, Zähler rollen im Split-Flap-Stil.
5. Nach wenigen Minuten steht eine leuchtende Krone. Der Mensch sieht zum ersten Mal Zehntausende eigene Gedanken als Form.
6. Das lens-Panel beantwortet eine erste Frage in Klartext („Busiest at 21:00, mostly Building.“).
7. Unten links: `NO AI RUNNING NOW`. Es wurde nichts gesendet, nichts gekostet. Erst jetzt fragt CORTEX, ob und mit welchem Modell geordnet werden soll.

Akzeptanz: Ein Mensch, der den Ablauf zum ersten Mal sieht, kann danach in eigenen Worten sagen, dass seine Gespräche jetzt lokal liegen, datiert sind und von jeder KI genutzt werden können. (Wird in Phase 7 mit drei Testpersonen geprüft, siehe Tests §T-38.)

---

## 2. Zielgruppen, Personas, Szenarien

### 2.1 Zielgruppen nach Priorität

| Prio | Zielgruppe | Hauptnutzen | Erster Kontakt |
|---|---|---|---|
| 1 | Entwickler mit lokalen Coding-Agenten | Lessons und Dead Ends werden automatisch eingespielt | Claude-Code-Historie wird beim ersten Start gefunden |
| 2 | Wissensarbeiter mit viel Chat-KI (Forschung, Beratung, Schreiben) | Eigene Akte, Fragen an das eigene Wissen, Proof of first | ChatGPT-/Claude-Export über `Request an Export` |
| 3 | Studierende | Lernen aus eigenen Gesprächen, nachweisbar eigenes Denken | Export + Studio-Lernkarten |
| 4 | Creator und Gründer | Ideen datieren, Rhythmus und Richtungen sehen | Schnellerfassung, Directions |
| 5 | Datenschutz-bewusste Fachleute (Medizin, Recht, Therapie) | Alles lokal, versiegelte Kategorien | Space Medical mit `local_only` |
| 6 | Agenten selbst (headless) | Vollständige Bedienung über CLI/MCP | `cortex`-Befehl und MCP-Tools |

### 2.2 Personas

Alle Personas sind erfunden. Sie dienen als Vorlage für Demo-Abläufe und End-to-End-Tests (`tests/e2e/personas/*.spec.ts`).

| Kürzel | Persona | Alter, Ort | Werkzeuge heute | Was sie nervt | Was CORTEX ändern muss |
|---|---|---|---|---|---|
| P-DEV | **Jonas Keller**, Backend-Entwickler, Freelancer | 34, Winterthur | Claude Code täglich 4–6 h, Cursor, ChatGPT im Browser | Agent wiederholt Fehler, die er schon zehnmal korrigiert hat | Lessons werden vor jeder Aktion eingespielt |
| P-RES | **Dr. Amira Haddad**, Postdoc Zellbiologie | 38, Basel | ChatGPT, Literaturverwaltung, Lesesoftware, Papiernotizbuch | Hypothesen sind nicht datiert, Kollegen „hatten die Idee auch“ | Proof of first ohne Inhalt preiszugeben |
| P-STU | **Noah Brunner**, Masterstudent Informatik | 25, Zürich | ChatGPT seit 2023, Notiz-App mit Markdown, Lernkarten-App | Kann nicht zeigen, was in der Thesis seine Gedanken waren | Origins-Ansicht trennt Mensch und Maschine |
| P-CRE | **Selin Arslan**, Video-Creatorin (3D, Kurzvideos) | 29, Bern | Claude, Blender, Ideen in vielen Apps | Ideen verloren, Rhythmus unklar | Schnellerfassung, Directions, Clock |
| P-FOU | **Marco Steiner**, Gründer eines kleinen Software-Startups | 41, St. Gallen | Claude Projects, Meetings, Aufgaben-App | Team-KI rollt Preisentscheidung immer wieder auf | Decisions, Meetings, Proxy |
| P-MED | **Dr. Lea Wyss**, Hausärztin | 47, Luzern | Fragt KI zu Fachliteratur, schreibt Fallnotizen | Angst, dass Patientendaten in fremde Clouds gehen | Medical `local_only`, versiegelte Kategorien |
| P-WRI | **Tobias Frei**, Romanautor | 52, Thun | Chat-KI zum Brainstorming, Tagebuch-App | Weiss nicht mehr, welche Motive immer wiederkehren | Journal, Selbsterkenntnis, Returns |
| P-AGT | **build-agent-7**, autonomer Agent in einer CI-Umgebung des Menschen | – | CLI, MCP | Kein Gedächtnis zwischen Läufen | Headless: `cortex recall`, `cortex add` |

### 2.3 Szenarien Schritt für Schritt

Jedes Szenario nennt Vorbedingungen, Schritte, erwartete sichtbare Reaktionen und das Erfolgskriterium. Die Szenarien werden als End-to-End-Tests gegen die Demo-Akte bzw. Fixture-Daten umgesetzt.

#### S1 – Entwickler: Die Lesson, die nie wieder verletzt wird (P-DEV)

Vorbedingung: Frischer Mac, `~/.claude/projects` enthält 3.412 Sitzungen (Fixture: 40 Sitzungen, darunter drei mit derselben Korrektur).

1. Jonas startet CORTEX, Set-Up nennt „Claude Code · found“, er drückt `Set Up`, bestätigt mit Touch ID.
2. CORTEX trägt sich nach Diff-Anzeige und Backup in die MCP-Konfiguration von Claude Code ein und installiert die vier Hooks (Kurzfassung §7.1).
3. Record Live ist an; die Historie wird importiert. Canvas: Geburt des Gehirns.
4. Jonas wählt als Ordnungsmodus seinen vorhandenen Anbieter-Key, setzt eine Monatsgrenze von 15 USD. Die Schätzung zeigt „41,230 records · ~2.1M tokens · ~6.80 USD · ~38 min“. Er bestätigt.
5. Die Lessons-Erkennung findet drei Momente, in denen er schrieb: „nein, nie Migrationen direkt gegen prod, immer erst `--dry-run`“. Ergebnis: eine Lesson, `severity = critical` (3× korrigiert), `rule = "Never run database migrations against production without a --dry-run first."`, `applies_when = "migrations, deploy, prod database"`.
6. Canvas: pinker Blitz vom jüngsten Ursprungs-Record zum Lesson-Knoten, Banner zeigt die Regel.
7. Am nächsten Tag tippt Jonas in Claude Code: „deploy the new schema“. Der Hook `UserPromptSubmit` ruft `recall` (gemessen 140 ms), der Kontext beginnt mit `LESSONS (must follow): - [critical] Never run database migrations …`.
8. Bevor der Agent `sqlx migrate run --database-url $PROD` ausführt, warnt der `PreToolUse`-Hook mit derselben Lesson. Der Agent führt zuerst `--dry-run` aus.
9. In CORTEX leuchten im Canvas die gelesenen Punkte (neuronales Feuern), das grosse Zitat „deploy the new schema“ erscheint 2 s.
10. Recall Log zeigt die Zeile mit Client `claude-code`, 1 Lesson, 3 Kontext-Auszüge, 1.420 Tokens.

Erfolg: `times_triggered` der Lesson +1, `times_violated` unverändert, Recall Log enthält den Abruf, kein Hook hat länger als 300 ms gebraucht.

#### S2 – Entwickler: Die Sackgasse wird nicht neu vorgeschlagen (P-DEV)

Vorbedingung: In einer Sitzung vom 12.09.2026 steht: „Redis Pub/Sub für die Events haben wir verworfen, weil Nachrichten bei Reconnect verloren gingen; wir nutzen NATS JetStream.“

1. Die Pipeline erzeugt einen Dead End `statement = "Redis Pub/Sub for the event bus"`, `reason = "messages lost on reconnect"` und eine Decision „Use NATS JetStream for events“.
2. Drei Monate später fragt Jonas in einer neuen Sitzung: „what's the simplest way to fan out events to workers?“
3. `recall` liefert unter `DEAD ENDS` den Eintrag und unter `DECISIONS` die Entscheidung, jeweils mit `[src: rec_…]`.
4. Die Antwort des Agenten schlägt nicht Redis Pub/Sub vor oder erwähnt es nur mit dem Hinweis auf den früheren Grund.
5. In der Directions-&-Dead-Ends-Ansicht ist der Dead End mit Datum 12 Sep 2026 und vollem Siegel (live erfasst) sichtbar.

Erfolg: Im Lesson-Replay-Fall „event bus“ schlägt das Modell mit CORTEX-Kontext Redis Pub/Sub nicht als Lösung vor; ohne Kontext darf es das.

#### S3 – Forscherin: Proof of first ohne Inhalt (P-RES)

Vorbedingung: Zeitstempel eingeschaltet (OpenTimestamps + RFC 3161), Amira nutzt seit 2026-02 die Schnellerfassung.

1. Am 14.03.2026 um 22:41 drückt Amira `⌥⌘K` und diktiert: „Hypothese: Protein X bindet nur in Gegenwart von Y an die Membran, weil …“.
2. Der Eintrag wird sofort versiegelt (`claimed_at = sealed_at`, volles Siegel). Um Mitternacht wird der Tagesblock versiegelt, der Fingerprint gestempelt; einige Stunden später wechselt der Status auf `CONFIRMED` (Lichtstrahl-Animation).
3. Im September veröffentlicht eine andere Gruppe eine ähnliche Hypothese.
4. Amira öffnet den Eintrag, wählt `Prove this idea` → Dialog mit zwei Optionen: `Include the text` / `Prove without the text`. Sie wählt ohne Text.
5. Ergebnis: `proof.zip` (< 50 KB) mit JSON, `.ots`, RFC-3161-Token, PDF-Zertifikat. Der Text selbst ist nicht enthalten, nur `content_hash` und Merkle-Pfad.
6. Später legt sie den Text offen: Sie gibt der Prüfstelle den Text und das Salt; `cortex-verify proof.zip --reveal text.txt --salt <hex>` zeigt grün und zwei Zeiten: „existed no later than 14 Mar 2026 23:00:04 UTC (RFC 3161, FreeTSA)“ und „anchored 15 Mar 2026 02:13 UTC (Bitcoin block …)“. (Basel = UTC+1, deshalb liegt das lokale Mitternachts-Siegel bei 23:00 UTC.)
7. Ändert jemand ein Zeichen im Text, zeigt `cortex-verify` rot mit `content hash mismatch`.

Erfolg: Prüfung gelingt auf einem zweiten Rechner ohne CORTEX; kein anderer Eintrag des Tages ist aus dem Proof ableitbar.

#### S4 – Forscherin: Research mit eigener Vorgeschichte (P-RES)

1. Amira öffnet Research und fragt: „Which methods exist to measure membrane binding kinetics in live cells?“
2. CORTEX zeigt vor dem Versand, was das Gerät verlässt: nur die Frage (redigiert), nicht ihre Akte. Sie bestätigt `Search the web`.
3. Antwort in zwei getrennten Spalten: `FROM YOUR RECORD` (8 eigene Einträge, darunter Reader-Highlights) und `FROM THE WEB` (6 Seiten).
4. Ein Absatz ist markiert `CONTRADICTS A DEAD END`: Eine Web-Quelle empfiehlt FRAP, Amira hatte am 02.05.2026 notiert, dass FRAP in ihrem Setup wegen Bleaching scheiterte.
5. Sie speichert die Antwort als Note; die Note trägt beide Quellenarten als Fussnoten.

Erfolg: Kein Satz der Antwort ohne Quelle; der Dead-End-Konflikt ist sichtbar. Details in `02_superset_funktionen.md` §7.

#### S5 – Student: Nachweisbar eigenes Denken in der Thesis (P-STU)

Vorbedingung: ChatGPT-Export mit 2.100 Gesprächen seit 2023.

1. Noah klickt im Menüleisten-Symbol `Request an Export` → ChatGPT. Die Export-Seite des Dienstes öffnet sich, CORTEX beobachtet `~/Downloads`.
2. Zwei Tage später landet die ZIP-Datei; CORTEX übernimmt sie automatisch, Benachrichtigung „ChatGPT export found · importing 2,100 conversations“.
3. Alle importierten Einträge zeigen ein hohles Siegel mit Tooltip „claimed 3 Nov 2023 · sealed 2 Dec 2026 · unverified“.
4. Noah öffnet die Answer **Origins** gefiltert auf Projekt „Thesis“: weisse Punkte (seine Worte), violette (Maschine), graue (Zitate); Linien zeigen, welche Maschinen-Antworten er übernommen (`kept`), verändert (`revised`) oder verworfen (`rejected`) hat.
5. Er exportiert die Origins-Ansicht als PNG und eine Tabelle „Authorship by month“ als CSV für seinen Betreuer.
6. Im Studio erstellt er aus Ordner „Thesis“ 60 Lernkarten mit Wiederholung für die Prüfung.

Erfolg: Die Zahlen der Tabelle stimmen mit einer direkten SQL-Zählung überein; Lernkarten tragen je mindestens eine Quelle.

#### S6 – Creatorin: Ideen fangen und Rhythmus sehen (P-CRE)

1. Selin hat beim Rendern eine Idee, drückt `⌥⌘K`, sagt „Idee: Auto fällt aus Frachtflugzeug, Zeitlupe, Wolken von oben“. Lokales Whisper transkribiert, Eintrag wird gespeichert und als `idea` klassifiziert.
2. Die Pipeline legt eine Direction an (`kind = idea`, `status = open`).
3. In der Answer **Clock** steht: „Busiest at 23:00, most of all Building at 00:00.“
4. Die Answer **Directions** zeigt 34 offene Video-Ideen, 9 umgesetzt (`tested`), 5 verworfen (`dropped`). Sie zieht drei Ideen in einen Canvas „Next videos“.
5. Nach Veröffentlichung eines Videos sagt sie in „Your AI“: „The cargo plane idea is done, it's online.“ → Outcome-Eintrag `tested` mit Verweis auf die Direction; die Lebenslinie Idee → Versuche → Ergebnis ist vollständig.

Erfolg: Outcome ist ein neuer Ledger-Eintrag (`op = outcome`, `refers_to_seq` = erster Eintrag der Direction), die alte Idee ist unverändert.

#### S7 – Gründer: Entscheidungen bleiben entschieden (P-FOU)

1. Marco richtet den Memory-Proxy für ein Drittanbieter-Chat-Tool ein, dessen Base-URL er auf `http://localhost:7777/v1` setzt.
2. In einem Meeting (Phase 9, mit Aufnahme-Hinweis) wird beschlossen: „Preis bleibt 29 CHF pro Monat, kein Rabatt.“ Die Meeting-Zusammenfassung schlägt die Decision vor; Marco bestätigt sie in der Inbox.
3. Zwei Wochen später fragt ein Teammitglied im Drittanbieter-Tool (über Marcos Rechner): „should we offer a launch discount?“
4. Der Proxy spielt die Decision ein (klar markierter Systemprompt-Zusatz). Die Antwort verweist auf die Entscheidung und ihre Begründung.
5. Settings → AI agents zeigt „Proxy · today 41 recalls“.

Erfolg: Proxy reicht Streaming vollständig durch, der API-Key wird nicht gespeichert (Test durchsucht DB, Logs und Konfiguration nach dem Key: 0 Treffer).

#### S8 – Ärztin: Nichts verlässt das Gerät (P-MED)

1. Lea legt beim Onboarding den Space Medical an; dessen `ai_access` ist standardmässig `local_only`.
2. Sie notiert: „Patientin M. Huber, 1971, Verdacht auf …“. Die Erkennung versiegelter Kategorien markiert den Eintrag als Gesundheitsdaten einer anderen Person.
3. Sie fragt „Your AI“ (eingestellt auf einen Cloud-Anbieter) „summarize my notes from this week“. Der zweite Prüfschritt hält den Medical-Eintrag zurück; die Antwort enthält den Hinweis „1 entry held back (sealed category)“.
4. Settings → `What can leave this Mac` zeigt für Medical: `AI providers: never · local models: yes`.
5. Lea wählt beim Eintrag `Forget`; die Vorschau listet: 1 Record, 3 Chunks, 3 Embeddings, 1 Provenance-Zeile, 2 Recall-Log-Erwähnungen. Nach Bestätigung bleibt im Ledger ein Tombstone mit Datum und Hash.

Erfolg: Ein Netzwerk-Mitschnitt während Schritt 3 enthält weder den Namen noch das Geburtsjahr; nach Schritt 5 findet eine Volltextsuche über die DB-Datei (nach Entschlüsselung) den Text nicht mehr.

#### S9 – Autor: Was immer wiederkehrt (P-WRI)

1. Tobias importiert sein Tagebuch (Day-One-JSON, 6 Jahre) und Chat-Exporte. Der Bring-in-Hub fragt bei der Tagebuch-Quelle „Whose words are these?“; er wählt `Mine`.
2. Die Answer **Returns** zeigt: Das Motiv „Leuchtturm“ kehrt in 7 Jahren 11-mal zurück, zuletzt nach 14 Monaten Pause.
3. Die Selbsterkenntnis-Ansicht zeigt einen Drift von „Familie“ zu „Verlust“ über 2024 und ein Comeback des Themas „Seefahrt“. Überschrift: „A look back at your own thinking. Not a diagnosis.“
4. Im Journal öffnet er „On this day“ und sieht Einträge von vor 1, 2 und 5 Jahren nebeneinander.

Erfolg: Jede angezeigte Aussage verlinkt auf mindestens zwei eigene Einträge; keine Formulierung bewertet die Person.

#### S10 – Agent ohne Oberfläche (P-AGT)

1. Ein Agent läuft auf dem Rechner des Menschen ohne geöffnetes Fenster. Der Hintergrund-Dienst läuft.
2. `cortex recall "release checklist for the ios app" --project app-ios --json` liefert ein JSON mit `lessons`, `preferences`, `decisions`, `context`, `sources`, `latency_ms`.
3. Nach dem Lauf: `cortex add "Release 1.4.2 shipped, TestFlight build 311" --kind log --project app-ios --json` → Antwort mit `entry_id`, `seq`, `sealed_at`.
4. `cortex lessons --task "upload to TestFlight" --json` liefert die passenden Regeln.
5. Der Eintrag erscheint beim nächsten Öffnen der App mit Autor `machine` und Client `cli:build-agent-7`.

Erfolg: Kein Schritt braucht die Oberfläche; Exit-Codes sind 0; das JSON validiert gegen das veröffentlichte Schema (`07_mcp_cli_proxy_technik.md`).

#### S11 – „Das war nicht ich“ (P-STU)

1. Noahs Mitbewohner hat an Noahs Rechner in Claude.ai ein Gespräch über Steuern geführt, das live aufgezeichnet wurde.
2. Noah sagt in „Your AI“: „This conversation isn't mine.“ (oder Rechtsklick auf die Conversation → `Not mine`).
3. Die Punkte verschwinden mit kurzer Auflöse-Animation aus dem Gehirn; Suche, Notes und Recall finden das Gespräch nicht mehr.
4. Im Ledger steht ein neuer Eintrag mit Datum: „conversation marked not mine“.
5. Banner: „Marked as not yours. Undo“. Undo innerhalb der Sitzung stellt alles wieder her.

Erfolg: Nach Schritt 3 liefert `recall` keine Passage aus dem Gespräch; nach Undo wieder.

#### S12 – Pause und ehrliche Lücke (P-CRE)

1. Selin schaltet im Menüleisten-Symbol `Record Live` aus, weil sie privat chattet.
2. Das Menüleisten-Symbol wird hohl; Statuszeile `RECORD LIVE PAUSED · since 21:14`.
3. Neue Claude-Code-Sitzungen werden nicht aufgenommen.
4. Um 23:02 schaltet sie wieder ein. Ledger enthält zwei Einträge (`system`): „recording paused 21:14“ und „recording resumed 23:02“.
5. CORTEX holt die Sitzungen der Pause **nicht** nach (Pause heisst Pause). Ausnahme: Der Mensch wählt ausdrücklich `Import what happened during the pause`.

Erfolg: Keine Records mit `created_at` zwischen 21:14 und 23:02 aus Live-Quellen; die Lücke ist in Seals und Ledger sichtbar.

---

## 3. Produktprinzipien mit Entscheidungsregeln

Jedes Prinzip hat: **Kern** (ein Satz), **Entscheidungsregeln** (nummeriert, prüfbar), **Erlaubt / Verboten** (Beispiele aus dem echten Bau), **Prüfung** (wie ein Test oder Review es nachweist). Die Nummern P1–P11 entsprechen Kurzfassung §1.1–§1.11, P12–P15 den Regeln aus Kurzfassung §1b, P16–P17 den Qualitätsregeln aus Kurzfassung §0.

### 3.1 P1 – Local-first & owned

**Kern:** Die Akte liegt auf dem Gerät des Menschen, und nichts verlässt es ohne einzeln eingeschalteten Weg.

Entscheidungsregeln:
1. Jede Funktion muss ohne Internet vollständig nutzbar sein, ausser sie ist ihrem Wesen nach online (Web-Recherche, öffentlicher Zeitstempel, Cloud-KI). Diese zeigen offline einen gestalteten Offline-Zustand und stellen Aufträge in die Warteschlange.
2. Jeder ausgehende Weg (KI-Anbieter, Zeitstempel, Web-Suche, Backup-Ziel, Proxy-Weiterleitung, Browser-Erweiterung, Sync-Ordner, Publish) hat einen eigenen Schalter, ist standardmässig aus und erscheint in `What can leave this Mac` mit: Name, Status, was genau gesendet wird, an wen, zuletzt benutzt.
3. Die Erlaubnis für KI-Anbieter gilt pro Space (`none`, `local_only`, `all`) und wird **vor** dem Packen eines Kontexts geprüft, nicht danach.
4. Ein neuer ausgehender Weg darf nur gebaut werden, wenn er in `What can leave this Mac` eingetragen ist. Ein Test vergleicht die Liste der Netzwerk-Aufrufer im Code (zentraler HTTP-Client mit benanntem Zweck) mit dieser Liste.
5. Es gibt genau einen HTTP-Client im Rust-Backend (`net::Client`), der jeden Aufruf mit einem `Purpose`-Wert versieht (`AiProvider`, `Timestamp`, `WebSearch`, `Update`, `ExportRequest`, `PluginFetch`). Aufrufe ohne `Purpose` kompilieren nicht.
6. Software-Updates prüfen nur Version und Signatur; die Anfrage enthält keine Kennung des Geräts oder des Menschen.

| Erlaubt | Verboten |
|---|---|
| Update-Prüfung mit `GET /latest.json` ohne Parameter | Absturzberichte automatisch senden |
| Fingerprint an Zeitstempeldienste, nachdem der Mensch eingeschaltet hat | Fingerprint „probeweise“ senden, um die Verbindung zu testen |
| Lokales Embedding-Modell herunterladen nach Klick `Download model (274 MB)` | Modelle beim Start ungefragt herunterladen |
| Schriftarten mit der App bündeln | Schriftarten von einem CDN laden |

Prüfung: E2E-Test „airplane mode“: Netzwerk blockiert, alle Kern-Abläufe (Import, Suche, Siegel, Graph, Notes lesen, CLI) laufen; ein Netzwerk-Monitor im Test registriert 0 Verbindungen bei frischer Installation ohne eingeschaltete Wege.

### 3.2 P2 – Jede Erinnerung hat eine Quelle

**Kern:** Keine Aussage im Gedächtnis ohne Beleg auf Original-Records.

Entscheidungsregeln:
1. Jede abgeleitete Zeile (Fact, Note-Absatz, Lesson, Preference, Decision, Direction, Dead End, Typ-Feldwert, Studio-Ausgabe, Research-Satz) hat mindestens eine `provenance`-Zeile.
2. Eine KI-Ausgabe, deren Aussage sich keinem Record zuordnen lässt, wird verworfen, nicht „ohne Quelle“ gespeichert. Der Extraktions-Prompt verlangt Record-IDs; der Validator prüft, dass jede ID existiert und zur gelesenen Eingabe gehört.
3. Zitate (`quote_start`, `quote_end`) zeigen auf die genaue Stelle; ein Klick im UI springt dorthin und lässt den Punkt aufleuchten.
4. Im Recall-Format steht hinter jedem Kontext-Absatz `[src: …]`.
5. Wenn eine Quelle vergessen wird, verliert die Ableitung diese Quelle; hat sie keine mehr, wird sie gelöscht (siehe §1.5).

| Erlaubt | Verboten |
|---|---|
| Note-Satz mit Fussnote `[^rec_8812]` | Note-Zusammenfassung „aus allgemeinem Wissen ergänzt“ |
| Research-Satz mit Web-Quelle `[web:3]` | Web-Satz als eigener Eintrag ohne URL |
| Lesson aus drei Korrekturen mit drei Belegen | Lesson „der Mensch mag sicher auch …“ ohne Beleg |

Prüfung: Datenbank-Invariante als Test: `SELECT count(*) FROM lessons l WHERE NOT EXISTS (SELECT 1 FROM provenance p WHERE p.object_type='lesson' AND p.object_id=l.id)` = 0, analog für alle abgeleiteten Typen. Läuft nach jedem Pipeline-Integrationstest.

### 3.3 P3 – Der Mensch hat das letzte Wort

**Kern:** Alles, was eine KI ins Gedächtnis schreibt, ist sichtbar, änderbar, löschbar, und keine Automatik überschreibt eine Entscheidung des Menschen.

Entscheidungsregeln:
1. Jedes abgeleitete Objekt trägt `created_by` (`ai` oder `user`). Hat der Mensch ein Objekt bearbeitet, wird es `user`-geschützt: Die Pipeline darf es nicht mehr überschreiben, nur Vorschläge in der Inbox machen.
2. Jede Aktion der eigenen KI im Fenster (Talk to it) ist mit `Undo` umkehrbar; der Undo-Stapel hält mindestens 50 Schritte pro Sitzung.
3. Unsichere Entscheidungen (Konfidenz < 0,6 bei Space-Zuordnung, Widersprüche, Entity-Merges, redigierte Secrets) gehen in die Inbox, nie stillschweigend durch.
4. Es gibt kein Gedächtnis, das im UI nicht auffindbar ist. Der Memory Inspector zeigt für jede Entity alles, was eine KI über sie bekommen könnte.
5. Lehnt der Mensch einen Vorschlag ab, wird die Ablehnung gespeichert; derselbe Vorschlag (gleicher Typ, gleiche Objekte) wird nicht erneut gemacht.

| Erlaubt | Verboten |
|---|---|
| KI schlägt Ordner vor und legt ab, Mensch kann umsortieren | KI benennt einen Ordner um, den der Mensch benannt hat |
| Lesson automatisch aktiv, aber mit `Edit · Archive` in der Karte | Lessons, die nur über MCP sichtbar sind |
| Inbox-Eintrag „Is Jonas K. the same as Jonas Keller?“ | Automatischer Merge zweier Personen bei Ähnlichkeit 0,71 |

Prüfung: Test „user-owned stays“: Note bearbeiten → Pipeline erneut laufen lassen → Note-Text unverändert, Vorschlag in Inbox.

### 3.4 P4 – Erinnern ist aktiv

**Kern:** CORTEX liefert relevante Lessons und Kontext, bevor die KI handelt, ohne dass jemand fragen muss.

Entscheidungsregeln:
1. Für jeden unterstützten Agenten gibt es einen automatischen Weg: Hooks (Claude Code), MCP-Prompt `start_with_memory`, Proxy, oder als letzte Stufe `Copy Config` mit Anleitung.
2. Lessons mit `severity = critical` werden bei jedem SessionStart eines passenden Projekts mitgegeben, unabhängig vom Query-Score.
3. Ein automatischer Abruf darf die KI nie blockieren: Zeitlimit 300 ms; bei Überschreitung wird ohne Kontext weitergemacht und `recall_log` vermerkt `timeout`.
4. Aktives Erinnern ist für den Menschen sichtbar: Recall Log, Menüleisten-Zähler, Canvas-Animation.

| Erlaubt | Verboten |
|---|---|
| Hook spielt 1.400 Tokens ein | Hook wartet auf ein langsames Cloud-Modell |
| PreToolUse-Warnung bei `rm -rf` | PreToolUse blockiert ein Tool ohne passende Lesson |

Prüfung: Hook-Latenztest mit 10.000 Aufrufen gegen die Demo-Akte: p99 < 300 ms, 0 Fehler, die den Agenten anhalten.

### 3.5 P5 – Wahrheit ändert sich

**Kern:** Fakten haben Gültigkeitszeiträume; Neues ersetzt Altes nachvollziehbar.

Entscheidungsregeln:
1. Ein widersprechender Fact setzt beim alten `valid_to` und `superseded_by` und legt einen Link `supersedes` an; der alte bleibt abfragbar („What did I believe in March?“).
2. Bei unklarem Widerspruch: `status = disputed` beider Facts, Inbox-Eintrag mit beiden Belegen nebeneinander.
3. Recall liefert standardmässig nur aktuell gültige Facts; mit `as_of` (MCP/CLI) den Stand zu einem Datum.
4. Notes nennen bei geänderten Aussagen beide Stände in der Zeitlinie („until 2026-03: Electron; since 2026-03: Tauri“).

| Erlaubt | Verboten |
|---|---|
| „Wohnt in Bern (2019–2024), wohnt in Thun (seit 2024)“ | Alten Wohnort per UPDATE überschreiben |

Prüfung: Fixture mit zwei widersprüchlichen Aussagen in zeitlicher Folge → genau ein aktiver Fact, ein `superseded`, Link vorhanden.

### 3.6 P6 – Schönheit ist Funktion

**Kern:** Jede Ansicht beantwortet eine konkrete Frage in Klartext, und ihre Schönheit kommt aus den Daten.

Entscheidungsregeln:
1. Jede Form und Answer hat eine Frage (Englisch, im lens-Panel) und einen live berechneten Antwortsatz mit echten Zahlen. Ohne Daten: gestalteter Leer-Satz („Not enough entries yet to see a rhythm. 41 of 200 needed.“).
2. Farbe kommt nur aus Daten (Spaces, Kinds, Authorship, Alter). UI-Chrome ist schwarz-weiss (Kurzfassung §9.1).
3. Eine Animation braucht eine Ursache (Klick, Datenänderung, KI-Aktion, Zeit). Dekoration ohne Ursache ist verboten, ausser Grundbewegung der Partikel (Drift) und Atmen der Krone.
4. Jede Animation ist bei `Motion: Off` und macOS „Bewegung reduzieren“ durch eine Überblendung ≤ 200 ms ersetzt.

| Erlaubt | Verboten |
|---|---|
| Lesson-Knoten in `#FF3B6B`, weil Daten | Roter Fehler-Dialog mit Schatten |
| Suchlicht auf Cluster, weil die KI ihn liest | Dauerhaft kreisende Lade-Spinner |
| Wasserzeichen hinter Chord | Illustrationen, Emojis, Stockbilder |

Prüfung: Kritiker-Bogen Kriterium K3 „Frage beantwortet“; Unit-Test für jeden Antwortsatz-Generator mit Demo-Daten (exakte erwartete Zahlen).

### 3.7 P7 – Schnell

**Kern:** CORTEX fühlt sich sofort an.

Budgets (verbindlich, gemessen in Phase-Gates, Hardware-Referenz: MacBook Air M1, 16 GB, Demo-Akte 50.000 Records, sofern nicht anders genannt):

| Vorgang | Budget | Messung |
|---|---|---|
| Volltext-/Hybrid-Suche im UI | p95 < 150 ms | Rust-Benchmark + E2E-Zeitmessung |
| Recall für eine KI | p95 < 300 ms | `recall_log.latency_ms` im Benchmark |
| Hook-Ausführung gesamt | p99 < 300 ms | Hook-Benchmark |
| Hover/Picking bei 100.000 Punkten | < 2 ms | Renderer-Profiling |
| Tastendruck in der Suche bis Leuchten | < 16 ms | Performance-Marker |
| Rendering 100.000 Punkte | 60 fps, p99 Frame ≤ 16,7 ms | Frame-Zeit-Messung über 600 Frames |
| Rendering 200.000 Punkte (WebGPU) | 60 fps Ziel | wie oben, nur Warnung bei Verfehlen |
| Boot-Animation bis bedienbar | ≤ 2 s | E2E |
| App-Start kalt bis erster Frame | ≤ 1,5 s | E2E |
| Ansichtswechsel (Morph) | 1,0–1,5 s, kein leerer Frame | Video + Frame-Analyse |
| Schnellerfassung `⌥⌘K` bis Fenster sichtbar | ≤ 150 ms | E2E |
| Launcher `⌥Space` bis Fenster sichtbar | ≤ 100 ms | E2E |
| Import Claude Code | ≥ 2.000 Records/s ohne KI-Schritte | Rust-Benchmark |
| Speicher Renderer bei 100.000 Punkten | < 600 MB WebView-Prozess | Activity-Messung im Test |

Entscheidungsregeln:
1. Ein Budget-Verstoss ist ein roter Test, kein Hinweis.
2. Performance wird nie durch Weglassen der Flüssigkeit erkauft: Der Qualitätsregler senkt erst Bloom, dann Partikelzahl (LOD), nie die Bildrate (Kurzfassung §9.3d).
3. Teure Arbeit (Layouts, UMAP, Embeddings) läuft in Workern bzw. Jobs, nie im UI-Thread oder im Tokio-Runtime-Thread (SQLite über `spawn_blocking` bzw. dedizierten DB-Thread).

### 3.8 P8 – Nur anhängen, nie umschreiben

**Kern:** Die Akte wächst nur am Ende; jede Änderung ist ein neuer datierter Eintrag.

Entscheidungsregeln:
1. `ledger_entries` und `blocks` sind per Trigger gegen UPDATE und DELETE gesperrt. Kein Codepfad versucht es; ein Test versucht es absichtlich und erwartet einen Fehler.
2. Bearbeiten eines Records oder einer Note erzeugt `op = amend` mit `refers_to_seq`; die alte Fassung bleibt lesbar (Detail-Spalte: Versionen als datierte Schichten).
3. Löschen heisst Tombstone. „Forget“ ist die einzige Funktion, die Inhalt wirklich entfernt, und hinterlässt Hash, Datum, Tombstone.
4. Abgeleitete Schichten dürfen sich ändern; ihre Änderungen sind aber nachvollziehbar (Note-Verlauf als Diff).
5. Systemereignisse, die die Lückenlosigkeit betreffen (Pause, Resume, Import-Start, Forget, Not mine, Ausschlussregel, Schlüsselwechsel), werden als `author = system`-Einträge festgehalten.

| Erlaubt | Verboten |
|---|---|
| „400 statt 4.000“ als Amend mit Verweis | Tippfehler-Korrektur direkt in `records.text` |
| Note-Inhalt in `notes.body_md` ändern (abgeleitet), dazu Amend-Eintrag für die Datei-Version | `ledger_entries` in einer Migration umschreiben |

Prüfung: Manipulationstests aus `06_siegel_sicherheit.md`; zusätzlich Code-Suche im Gate: kein `UPDATE ledger_entries`/`DELETE FROM ledger_entries`/`UPDATE blocks` ausserhalb von Tests.

### 3.9 P9 – Wer hat was gesagt

**Kern:** Jede Passage ist `human`, `machine` oder `quoted`, und bei Maschinen-Antworten zählt die Reaktion des Menschen.

Entscheidungsregeln:
1. Kein Eintrag ohne `author`. Unklar → `quoted` (vorsichtigste Annahme), nie `human`.
2. Schreib-Tools von KIs (MCP, CLI ohne interaktiven Menschen, Proxy, Plugins) erzeugen immer `author = machine` mit Client-Namen. Kein API-Parameter kann `human` setzen. Nur Eingaben über die Oberfläche, die Schnellerfassung oder das iPhone mit entsperrtem Gerät gelten als `human`.
3. Reaktionen (`kept`, `rejected`, `revised`, `followed`) werden als eigene, spätere Information gespeichert und verändern den Maschinen-Eintrag nicht.
4. Fremde Worte in importierten Messengern, E-Mails, Reader-Artikeln und Meetings sind `quoted`.

| Erlaubt | Verboten |
|---|---|
| CLI-Befehl `cortex add` im Terminal des Menschen mit `--as-me` nach Touch-ID-Bestätigung → `human` | `cortex add --author human` ohne Bestätigung |
| Meeting: eigene Stimme `human`, andere `quoted` | Meeting-Transkript pauschal `human` |

Prüfung: MCP-Test ruft `remember` mit manipuliertem Feld `author: "human"` → gespeichert wird `machine`.

### 3.10 P10 – Sackgassen sind Gold

**Kern:** Verworfenes ist genauso wichtig wie Erreichtes.

Entscheidungsregeln:
1. Dead Ends werden nie automatisch archiviert oder durch Konsolidierung geschwächt (anders als schwache Lessons).
2. Recall enthält Dead Ends zum Thema als Pflichtanteil, wenn die Query-Ähnlichkeit ≥ 0,55 ist.
3. Jeder Dead End braucht einen Grund; ohne erkennbaren Grund wird er als Direction mit `status = dropped` gespeichert, nicht als Dead End.
4. Research und Studio markieren Widersprüche zu Dead Ends sichtbar.

### 3.11 P11 – Headless first

**Kern:** Alles, was die Oberfläche kann, geht auch per CLI, MCP und lokaler API.

Entscheidungsregeln:
1. Jede neue UI-Aktion bekommt im selben Commit einen API-Endpunkt und, wenn sinnvoll, einen CLI-Befehl und ein MCP-Tool. Ausnahmen (rein visuelle Dinge wie Kamera drehen) stehen in einer Ausnahmeliste in `docs/HEADLESS_EXCEPTIONS.md`.
2. Die Oberfläche benutzt dieselbe lokale API wie CLI und MCP (Architektur-Entscheidung in `docs/PLAN.md`: ein Dienst `cortexd` als einziger Schreiber).
3. `--json`-Ausgaben sind stabil und versioniert (`"schema": "cortex.recall.v1"`).
4. Fenster-Steuerung (`show_view`, `highlight`, `read_window`) ist ebenfalls headless erreichbar.

Prüfung: Paritätstest: Eine Liste aller UI-Aktionen (aus der Command Palette generiert) wird gegen die API-Routen abgeglichen; jede Aktion ohne Route und ohne Ausnahme-Eintrag lässt den Test scheitern.

### 3.12 P12–P17 – Superset- und Qualitätsprinzipien

| Nr. | Prinzip | Entscheidungsregel | Prüfung |
|---|---|---|---|
| P12 | Ein Datenmodell | Canvas, Collections, Tasks, Journal, Reader, Meetings speichern keine eigenen Kopien von Text; sie referenzieren Records/Notes/Entities. Eigene Tabellen nur für Ansichts- und Zustandsdaten (siehe `02_superset_funktionen.md`) | Test: Text einer Note ändern → in Canvas-Karte, Collection und Suche sofort gleich |
| P13 | Alles importierbar, nichts eingesperrt | Jedes Objekt ist als Markdown, JSON oder CSV exportierbar; Komplett-Export reproduziert die Akte auf einem neuen Gerät mit gültigem Ledger | Roundtrip-Test Export → Import auf leerem Profil → `Verify ledger` grün, gleiche Zählungen |
| P13b | Erst Tiefe, dann Breite | Superset-Phasen 8–9 beginnen erst, wenn Phase 1–7 alle Gates erfüllt | Phasen-Reihenfolge in `10_phasen.md` |
| P14 | Besser als das Original | Vor dem Bau jeder Superset-Funktion drei Sätze „warum besser“ in `docs/SUPERSET.md`; gelingen sie nicht, wird die Funktion gestrichen und das in `docs/DECISIONS.md` vermerkt | Review-Checkliste R-40 |
| P15 | Ehrlichkeit vor Glanz | Keine Zahl ohne Grundgesamtheit, kein „fertig“ ohne Beweis, keine erfundenen Daten in echten Ansichten | Kritiker-Kriterium K7 |
| P16 | Nichts Halbfertiges | Kein grauer Platzhalter, kein Lorem Ipsum; Demo-Daten nur als markierte „Demo corpus“ | Visueller Regressionstest + Suche nach `lorem`, `TODO`, `placeholder` in `src/` und Build-Ausgabe |
| P17 | Eigene Identität | Eigener Name, eigenes Logo, eigene Texte, eigene Klänge; keine fremden Marken, Icons oder Texte; Namen anderer Tools nur dort, wo eine Quelle oder ein Ziel bezeichnet wird (z. B. „Claude Code · found“) | Asset-Liste mit Herkunft in `docs/ASSETS.md`, Review |

### 3.13 Rangfolge bei Zielkonflikten

Wenn zwei Prinzipien kollidieren, gewinnt das höhere. Die Entscheidung kommt in `docs/DECISIONS.md`.

| Rang | Prinzipien | Kurzform |
|---|---|---|
| 1 | P1 Local-first, Sicherheit (`06_siegel_sicherheit.md`), versiegelte Kategorien | Privatsphäre |
| 2 | P8 Nur anhängen | Unveränderliche Akte |
| 3 | P2 Quelle, P9 Authorship, P15 Ehrlichkeit | Wahrhaftigkeit |
| 4 | P3 Letztes Wort | Kontrolle |
| 5 | P4, P5, P10 | Gedächtnisqualität |
| 6 | P7 Schnell | Tempo |
| 7 | P6 Schönheit, P16 | Erlebnis |
| 8 | P12–P14 Superset | Breite |

P11 (Headless) ist eine Architekturregel und kollidiert nicht; sie gilt immer.

Beispiele für Konflikte und Lösung:

| Konflikt | Entscheidung |
|---|---|
| Recall wäre mit Cloud-Reranker 40 ms schneller und besser, aber der Space ist `local_only` | Lokaler Reranker oder keiner (Rang 1 vor 5 und 6) |
| Animation der Kristallisation braucht 2,5 s, blockiert aber das Siegel nicht | Erlaubt, solange Siegel davon unabhängig im Dienst geschieht (kein Konflikt) |
| Forget soll Inhalt entfernen, Ledger darf nicht geändert werden | Inhalt liegt nur in `records`; Ledger behält Hash + Tombstone (in der Kurzfassung so gelöst) |
| Eine schöne Answer bräuchte geschätzte Zahlen, weil die echte Zählung 2 s dauert | Echte Zahl, mit Ladezustand und Caching; nie geschätzte Zahl ohne Kennzeichnung (Rang 3 vor 7) |
| Mensch will Notiz löschen, Ledger nur anhängen | Tombstone; Inhalt bleibt bis „Forget“ lesbar in der Historie, das UI erklärt das in einem Satz |
| Plugin will Netzzugriff für Vorschau-Bilder | Nur mit deklariertem Recht und Domain-Liste, sichtbar in `What can leave this Mac` |

---

## 4. Arbeits- und Qualitätshandbuch („One-Shot, null Fehler“)

Dieser Abschnitt baut Kurzfassung §0b und §17 zu einem vollständigen Handbuch aus. Er gilt für jede Zeile Code, jedes Asset und jedes Dokument.

### 4.1 Arbeitsschleife pro Aufgabe

Jede Aufgabe aus `10_phasen.md` läuft durch dieselben neun Schritte. Ein Schritt wird nie übersprungen.

| # | Schritt | Ergebnis | Abbruchkriterium |
|---|---|---|---|
| 1 | Spec-Abschnitte lesen, Akzeptanztests der Datei heraussuchen | Liste der betroffenen Tests `T-…` | – |
| 2 | Testfälle zuerst schreiben (bei allem, was kaputtgehen kann) | rote Tests | Test ist grün, bevor Code existiert → Test ist falsch |
| 3 | Minimaler Code bis grün | grüne Tests | – |
| 4 | Randfälle ergänzen (leer, riesig, Unicode, Emoji, RTL-Text, Offline, Abbruch, Neustart) | zusätzliche Tests | – |
| 5 | UI-Zustände gestalten (Laden, Leer, Fehler, Offline, viele Daten, lange Texte) | Screenshots aller Zustände | Ein Zustand fehlt → zurück zu 5 |
| 6 | Quality Gate lokal (`scripts/gate.sh`) | Exit-Code 0 | – |
| 7 | Selbst-Review mit Checkliste §4.11 | Funde behoben | Funde → zurück zu 3 |
| 8 | Abhaken in `10_phasen.md`-Kopie `docs/CHECKLIST.md` | Haken mit Datum | – |
| 9 | Commit (§4.14) | ein Commit pro Aufgabe | – |

Am Ende jeder Phase zusätzlich: vollständige Regression (alle Tests aller Phasen), visuelle Regression, Performance-Budgets, Screenshots + Videos, Kritiker (§4.12), Bericht in `docs/PROGRESS.md` (§4.13).

### 4.2 Wann fragen, wann selbst entscheiden

Nachfragen ist **nur** erlaubt bei diesen Blockern (Kurzfassung §0b.1, §17.3–4):

| Blocker-Typ | Beispiel | Was der Agent bis zur Antwort tut |
|---|---|---|
| Fehlende Zugangsdaten | Apple-Developer-Zertifikat für Notarisierung | Baut unsigniert, schreibt Anleitung, arbeitet weiter |
| Kosten über gesetzter Grenze | Extraktion über echte Akte kostet geschätzt 23 USD bei Grenze 15 USD | Läuft auf Demo-Akte weiter |
| Echte Daten nach draussen | Erster Versand echter Records an einen Cloud-Anbieter | Nutzt lokale Modelle oder Demo-Akte |
| Langer Lauf über echte Daten | Embeddings über 300.000 echte Records (~2 h) | Nennt Dauer und Kosten, wartet; arbeitet an anderem weiter |

Alles andere entscheidet der Agent selbst nach §3 und schreibt einen Eintrag in `docs/DECISIONS.md`:

```markdown
## D-017 · 2026-12-04 · Outliner blocks are stored in note_blocks, not blocks
Context: `blocks` already names the daily ledger blocks (Kurzfassung §3).
Options: (a) rename ledger blocks, (b) prefix outliner table.
Decision: (b) `note_blocks`. Reason: P8, ledger names stay stable.
Principles: P8 > P16.  Affects: 02_superset_funktionen.md §5, 03_datenmodell.md.
Reversible: yes, until Phase 8 migration ships.
```

Pflichtfelder: Nummer `D-NNN` fortlaufend, Datum, Titel, Context, Options (mindestens zwei), Decision, Reason mit Prinzip-Nummer, Affects, Reversible.

### 4.3 Quality Gates (exakte Befehle)

`scripts/gate.sh` führt alle Prüfungen in dieser Reihenfolge aus und bricht beim ersten Fehler ab. Exit-Code 0 ist die einzige Form von „grün“.

```bash
#!/usr/bin/env bash
set -euo pipefail
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test  --workspace --all-features
cargo deny check                       # licenses, advisories, duplicate versions
( cd app && npm ci --ignore-scripts )
( cd app && npx tsc --noEmit )
( cd app && npx eslint . --max-warnings 0 )
( cd app && npx prettier --check . )
( cd app && npx vitest run --coverage )
( cd app && npm run e2e )              # WebDriver against the real Tauri build
( cd app && npm run visual )           # visual regression of the main views
cargo bench --bench budgets -- --quick # fails if a budget from §3.7 is broken
scripts/forbidden.sh                   # forbidden patterns, see below
```

`scripts/forbidden.sh` sucht in Produktionscode (nicht in `tests/`, `benches/`, `*.test.ts`) und schlägt fehl bei:

| Muster | Sprache | Grund |
|---|---|---|
| `.unwrap()`, `.expect(` | Rust | Kurzfassung §0b.4 |
| `panic!(`, `todo!(`, `unimplemented!(`, `dbg!(` | Rust | keine Abstürze/Reste |
| `unsafe ` ausserhalb `crates/*/src/ffi/` | Rust | Sicherheit |
| `println!(`, `eprintln!(` ausserhalb `crates/cortex/src/cli/output.rs` | Rust | Logging über `tracing` |
| `UPDATE ledger_entries`, `DELETE FROM ledger_entries`, `UPDATE blocks`, `DELETE FROM blocks` | SQL in Rust | P8 |
| `: any`, `as any`, `<any>`, `@ts-ignore`, `@ts-expect-error` ohne Begründungskommentar | TS | strict |
| `catch {}`, `catch (e) {}`, `.catch(() => {})` | TS | keine stillen Fehler |
| `console.log` | TS | Logging über `log.*` |
| `TODO`, `FIXME`, `XXX`, `lorem`, `placeholder` (Text, nicht HTML-Attribut) | alle | Kurzfassung §0b.4, P16 |
| Hex-Farben ausserhalb `src/design/tokens.css` und `src/design/palettes.ts` | TS/CSS | Tokens |

Coverage-Mindestwerte (Zeilen): `cortex-core` Ledger/Crypto 95 %, Parser 90 %, Recall 85 %, Rest Rust 75 %; Frontend-Logik (`src/**/logic/`, Stores) 80 %; reine Darstellungs-Komponenten ohne Mindestwert, dafür visuelle Regression.

### 4.4 Definition of Done je Artefakt-Typ

Ein Artefakt ist fertig, wenn **alle** Punkte seiner Zeile erfüllt sind, zusätzlich zum Gate §4.3.

| Artefakt | Definition of Done |
|---|---|
| **Rust-Modul** | Öffentliche API dokumentiert (`///` mit Beispiel, das als Doctest läuft); eigener Fehler-Typ (`thiserror`); Unit-Tests für jeden öffentlichen Pfad inkl. Fehlerpfade; keine `pub` Felder ohne Grund; `#![deny(missing_docs)]` im Crate |
| **DB-Migration** | Vorwärts-Migration mit fortlaufender Nummer; Test „leere DB → alle Migrationen“ und „DB vom Stand der letzten Phase → neue Migration“ mit Fixture; Daten bleiben erhalten (Zählungen vorher = nachher); Trigger für Append-only-Tabellen getestet; keine Migration ändert `ledger_entries`-Inhalte |
| **Importer/Parser** | Fixture mit echten (erfundenen, aber formatgetreuen) Beispieldateien inkl. kaputter Datei, leerer Datei, riesiger Datei (generiert, ≥ 100 MB), Unicode/Emoji, verzweigter Struktur; Snapshot-Test der erzeugten Records; Dedupe-Test (zweimal importieren → gleiche Zählung); Re-Export-Test; Authorship-Test; claimed_at/sealed_at-Test; Fortsetzen nach Abbruch bei 50 % |
| **Job-Typ** | Idempotent (zweimal ausführen = einmal); Fortschritt in Prozent und Einheiten; Pause/Fortsetzen getestet; Fehler landet in `jobs.error` mit Fehlercode; Abbruch hinterlässt keinen halben Zustand (Transaktion oder Kompensation) |
| **API-Endpunkt (lokal)** | Request/Response-Schema als JSON-Schema in `docs/api/`; Auth-Token geprüft (Test ohne Token → 401); Fehler als `{ "error": { "code", "message", "hint" } }`; Latenztest |
| **MCP-Tool** | JSON-Schema mit Beschreibung, die ein Modell ohne weitere Doku versteht; Integrationstest über echten MCP-Client (stdio und HTTP); Berechtigungs-Test (Space `none` → keine Passage); Schreib-Tools setzen `author = machine` |
| **CLI-Befehl** | `--help` mit Beispiel; `--json` mit Schema-Version; Exit-Codes (0 ok, 1 Benutzerfehler, 2 Dienst nicht erreichbar, 3 Berechtigung, 4 Prüfung fehlgeschlagen, 70 interner Fehler); funktioniert ohne geöffnete App |
| **React-Ansicht** | Alle Zustände (Laden, Leer, Fehler, Offline, viele Daten, lange Texte, fremde Schriften) als Storybook-ähnliche Fixture-Seiten in `src/dev/states/` und als visuelle Regression; Tastatur-bedienbar mit sichtbarem Fokus; Kontrast ≥ 4,5:1 für Text ≥ 11 px (Versal-Labels 9–10 px: ≥ 7:1, da klein); keine Konsolenfehler; UI-Texte exakt nach `08_design_bildschirme.md` |
| **Animation** | Ursache definiert; Dauer und Kurve aus Tokens; Varianten für `Motion: Full/Calm/Off`; über `cortex demo <name>` auslösbar; Video aufgenommen; Frame-Zeiten gemessen; im Director registriert (Priorität, abbrechbar) |
| **Answer/Form** | Frage + Antwortsatz-Generator mit Unit-Test (Demo-Daten → exakter Satz); Leer-Zustand; Legende; Export CSV/PNG/SVG; Kritiker ≥ 8 |
| **Hook-Skript** | Laufzeit p99 < 300 ms; bei jedem Fehler Exit 0 ohne Ausgabe auf stdout (still durchlassen); Test mit gestopptem Dienst |
| **Kryptografie-Komponente** | Nur bewährte Bibliotheken; Testvektoren aus Standards (RFC 6962, RFC 3161); Manipulationstests, die rot werden müssen; Property-Tests (`proptest`, ≥ 10.000 Fälle); Review-Punkt „konstante Zeit, wo nötig“ |
| **Setting** | Standardwert dokumentiert; in `settings`-Tabelle mit Schlüssel aus `08_design_bildschirme.md`; Wirkung sofort ohne Neustart (oder UI sagt „applies after restart“); Test für Standard und Änderung |
| **Plugin-API-Fläche** | TypeScript-Typen veröffentlicht; Rechte-Prüfung getestet; Beispiel-Plugin nutzt sie |
| **Dokument** (`docs/*.md`) | Stimmt mit Code überein (Beispiele werden in Tests ausgeführt, wo möglich); Datum; keine Platzhalter |
| **Asset** (Mesh, Font, Klang, Icon) | Herkunft und Lizenz in `docs/ASSETS.md`; selbst erstellt oder frei lizenziert mit Lizenztext; keine fremden Marken |

### 4.5 Code-Stil Rust

**Werkzeuge und Einstellungen**

```toml
# rustfmt.toml
edition = "2021"
max_width = 100
imports_granularity = "Module"
group_imports = "StdExternalCrate"
```

```toml
# Cargo.toml [workspace.lints]
[workspace.lints.rust]
unsafe_code = "deny"
missing_docs = "warn"
[workspace.lints.clippy]
unwrap_used = "deny"
expect_used = "deny"
panic = "deny"
todo = "deny"
dbg_macro = "deny"
print_stdout = "deny"
pedantic = { level = "warn", priority = -1 }
module_name_repetitions = "allow"
missing_errors_doc = "allow"
```

In Test-Modulen (`#[cfg(test)]`) sind `unwrap`/`expect` per `#[allow]` am Modul erlaubt.

**Regeln**
1. **Fehler:** Bibliotheks-Crates (`cortex-core`) definieren pro Modul ein `enum …Error` mit `thiserror`. `anyhow` nur in Binaries (`cortexd`, `cortex`) an der obersten Ebene. Jeder Fehler hat einen stabilen Code (§4.7).
2. **Kein Panik-Pfad:** Indexzugriffe über `.get()`; Arithmetik auf Benutzerdaten mit `checked_*`/`saturating_*`; Konvertierungen mit `TryFrom`.
3. **Async:** tokio; keine blockierenden Aufrufe im Runtime-Thread. SQLite-Zugriffe laufen über einen dedizierten Datenbank-Thread mit Kanal (ein Schreiber) oder `spawn_blocking` für Leser.
4. **Transaktionen:** Jeder Vorgang, der mehrere Tabellen ändert (Record + Ledger + FTS), läuft in genau einer Transaktion. Ledger-Eintrag und Record werden atomar geschrieben oder gar nicht.
5. **Typen statt Strings:** IDs als Newtypes (`RecordId`, `NoteId`, `Seq`); Enums für `speaker`, `kind`, `author`, `op`, `status` mit `serde(rename_all = "snake_case")` und `FromStr`, identisch zu den Werten in der Kurzfassung.
6. **Zeit:** intern immer UTC; lokale Zeit nur für Anzeige und Tagesgrenze der Blöcke (Zeitzone zum Siegelzeitpunkt wird mitgespeichert, Details in `06_siegel_sicherheit.md`).
7. **Geheimnisse:** Typ `Secret<T>` (z. B. aus `secrecy`), `Debug` gibt `‹redacted›` aus; Schlüssel nach Gebrauch mit `zeroize` gelöscht.
8. **Serialisierung für Hashes:** Nie `serde_json::to_string` direkt hashen; immer die kanonische Serialisierung aus `06_siegel_sicherheit.md`.
9. **Module:** max. ca. 500 Zeilen pro Datei; ein Modul = eine Verantwortung; `mod.rs` nur mit Re-Exports.
10. **Abhängigkeiten:** Neue Crates nur mit Begründung im Commit; `cargo deny` erlaubt nur MIT, Apache-2.0, BSD-2/3, ISC, Zlib, Unicode-DFS, MPL-2.0 (Datei-Ebene).

### 4.6 Code-Stil TypeScript / React

**tsconfig (Pflichtflags)**

```json
{
  "compilerOptions": {
    "strict": true,
    "noUncheckedIndexedAccess": true,
    "exactOptionalPropertyTypes": true,
    "noImplicitOverride": true,
    "noFallthroughCasesInSwitch": true,
    "noPropertyAccessFromIndexSignature": true,
    "useUnknownInCatchVariables": true,
    "verbatimModuleSyntax": true,
    "isolatedModules": true,
    "target": "ES2022",
    "module": "ESNext",
    "moduleResolution": "Bundler",
    "jsx": "react-jsx"
  }
}
```

**ESLint:** `@typescript-eslint/strict-type-checked`, `react-hooks/recommended` (exhaustive-deps als Fehler), `jsx-a11y/strict`, eigene Regel `no-restricted-syntax` gegen Farb-Literale in TSX.

**Regeln**
1. Kein `any`; fremde Daten (API-Antworten, Worker-Nachrichten, Plugin-Nachrichten, `localStorage`) kommen als `unknown` an und werden mit einem Schema (`zod`) validiert, bevor sie typisiert weitergegeben werden.
2. Alle Aufrufe an den Dienst laufen durch einen generierten, typisierten Client `src/api/client.ts` (generiert aus den JSON-Schemas in `docs/api/`). Keine direkten `fetch`- oder `invoke`-Aufrufe in Komponenten.
3. State: Zustand-Stores pro Bereich (`useCanvasStore`, `useLensStore`, `useSelectionStore`, `useJobsStore`, …); keine globalen Singletons ausserhalb von Stores; Selektoren statt ganzer Store-Objekte in Komponenten.
4. Komponenten: Funktionskomponenten, eine pro Datei, Dateiname `PascalCase.tsx`, CSS Module `PascalCase.module.css` daneben. Logik ohne JSX in `logic/*.ts` (testbar ohne DOM).
5. Styling nur mit CSS-Variablen aus `src/design/tokens.css`; Radius immer 0; keine Schatten.
6. Animationen nur über den Director (`src/motion/director.ts`) oder Framer-Motion-Varianten aus `src/motion/variants.ts`; keine verstreuten `setTimeout`-Animationen.
7. Fehlerbehandlung: jede Ansicht in einer `ViewErrorBoundary`, die den gestalteten Fehlerzustand zeigt (flackernde Linie + Statuszeile, Kurzfassung §9.3d) und den Fehler mit Code loggt.
8. `window.onunhandledrejection` und `window.onerror` loggen und lassen im E2E-Modus den Test scheitern.
9. Keine Abhängigkeit auf UI-Kits; erlaubte Frontend-Bibliotheken: react, zustand, framer-motion, gsap, three oder regl, d3-Module, umap-js, zod, CodeMirror 6 (Editor), date-fns. Weitere nur mit DECISIONS-Eintrag.
10. Texte: alle UI-Strings in `src/i18n/en.ts` (auch wenn nur Englisch), damit Tests und Kritiker sie prüfen können.

### 4.7 Fehlerbehandlung

**Fehlercodes:** Jeder Fehler, der den Menschen, einen Client oder das Log erreicht, hat einen stabilen Code `CX-<AREA>-<NNN>`.

| Area | Bereich | Beispiel |
|---|---|---|
| `DB` | Datenbank, Migrationen | `CX-DB-003` database locked by another process |
| `LEDGER` | Kette, Blöcke | `CX-LEDGER-001` chain broken at seq 18233 |
| `STAMP` | Zeitstempel | `CX-STAMP-004` timestamp service unreachable |
| `INGEST` | Import, Parser | `CX-INGEST-012` export file is not valid JSON |
| `REDACT` | Redaction | `CX-REDACT-002` redaction rules failed to load |
| `AI` | Anbieter, Budget | `CX-AI-007` monthly budget reached |
| `RECALL` | Recall | `CX-RECALL-001` recall timed out |
| `MCP` | MCP-Server | `CX-MCP-005` client not approved |
| `PROXY` | Proxy | `CX-PROXY-002` upstream returned 529 |
| `SYNC` | Sync | `CX-SYNC-009` device key unknown |
| `PLUGIN` | Plugins | `CX-PLUGIN-003` permission denied: network |
| `UI` | Frontend | `CX-UI-001` view failed to render |
| `SEC` | Sicherheit | `CX-SEC-002` vault folder is inside a cloud folder |

Die vollständige Liste lebt in `crates/cortex-core/src/error_codes.rs` und wird als `docs/ERROR_CODES.md` generiert (Code, Englische Meldung, Hinweis, betroffene Funktion). Ein Test stellt sicher, dass kein Code doppelt vergeben ist.

**Regeln**
1. **Keine stillen Fehler.** Jeder `Err` wird entweder behandelt (mit sichtbarer Folge oder Log auf `warn`) oder weitergereicht.
2. **Klassen und Reaktion:**

| Klasse | Beispiel | Reaktion |
|---|---|---|
| Vorübergehend | Netzwerk, Rate-Limit, gesperrte DB | Wiederholen mit exponentiellem Backoff 1 s, 2 s, 4 s, 8 s, 16 s, ±20 % Jitter, max. 5 Versuche; danach Job `failed` mit Code, Wiederaufnahme per Knopf |
| Benutzerdaten fehlerhaft | Kaputte Export-Datei | Teil-Import bis zur fehlerhaften Stelle, Bericht mit Zeilen/Positionen, kein Absturz |
| Konfiguration | Kein Key, Budget erreicht | Gestalteter Zustand mit genau einer Handlung („Set a monthly limit“) |
| Integrität | Kette gebrochen, Migration inkonsistent | Sofort anhalten (keine weiteren Schreibvorgänge ins Ledger), roter Zustand in Seals, Anleitung; nie automatisch „reparieren“ |
| Programmierfehler | unerwarteter Zustand | Log `error` mit Code und Kontext-IDs, gestalteter Fehlerzustand, Test schreiben |

3. **UI-Darstellung:** kein rotes Popup; betroffene Linie flackert (≤ 400 ms), Statuszeile unten zeigt Meldung in Versalien-Mono, z. B. `TIMESTAMP SERVICE UNREACHABLE · WILL RETRY 23:14 · CX-STAMP-004`. Bei Integritätsfehlern zusätzlich ein dauerhafter Hinweis in der Sidebar, bis gelöst.
4. **Meldungstexte:** Was passiert ist · was CORTEX tut · was der Mensch tun kann. Englisch, ohne Schuldzuweisung, ohne Ausrufezeichen. Beispiel: „The ChatGPT export stops after conversation 1,204. The first 1,204 are in. Try exporting again if you need the rest.“
5. **Panics** (sollten nie auftreten): Panic-Hook schreibt Backtrace in `logs/crash-<datum>.log` (lokal), der Dienst startet über launchd neu; beim nächsten Öffnen erscheint `CORTEX restarted after a crash. Details stay on this Mac. Open log`.
6. **Hooks und Proxy:** Fehler dürfen den Agenten bzw. die App des Menschen nie blockieren; Proxy reicht bei CORTEX-Fehlern unverändert durch (fail-open für Recall, fail-closed für versiegelte Kategorien: Wenn die Prüfung versiegelter Kategorien fehlschlägt, wird **kein** Kontext eingespielt).

### 4.8 Logging

1. Rust: `tracing` mit `tracing-subscriber`, Ausgabe als JSON-Zeilen in `~/Library/Application Support/CORTEX/logs/cortexd-YYYY-MM-DD.jsonl`, Rotation täglich, Aufbewahrung 14 Tage oder 200 MB gesamt (das Kleinere gewinnt). Datei-Rechte 600.
2. Frontend: `src/log.ts` mit `log.debug/info/warn/error(code, message, fields)`; sendet gebündelt (alle 2 s oder 50 Einträge) an den Dienst, der sie in dieselbe Datei mit `"origin":"ui"` schreibt.
3. Pflichtfelder pro Zeile:

```json
{"ts":"2026-12-04T21:14:03.118Z","level":"warn","origin":"cortexd","target":"ingest::chatgpt",
 "code":"CX-INGEST-012","msg":"export truncated","job_id":"job_01J…","source_id":"src_…",
 "count":1204,"duration_ms":8123}
```

4. **Nie geloggt werden:** Text von Records, Notes, Prompts, Antworten; Secrets, Keys, Tokens (auch nicht gekürzt); Namen von Personen; Dateiinhalte; vollständige Pfade unterhalb des Home-Ordners (ersetzt durch `~/…`). Erlaubt sind IDs, Zählungen, Dauern, Hash-Präfixe (8 Hex-Zeichen), Fehlercodes.
5. Ein `tracing`-Layer `RedactingLayer` prüft jedes Feld gegen die Redaction-Regeln (`04_import.md`) und ersetzt Funde durch `‹secret:type›`; ein Test loggt absichtlich einen API-Key und erwartet ihn nicht in der Datei.
6. Level: `error` = Funktion fehlgeschlagen; `warn` = Funktion eingeschränkt; `info` = Lebenszyklus (Start, Import fertig, Block versiegelt) max. ~1 Zeile pro Sekunde im Normalbetrieb; `debug`/`trace` nur mit `CORTEX_LOG=debug`.
7. Settings → Performance → `Open logs` öffnet den Ordner im Finder. Kein Upload, keine Telemetrie.

### 4.9 Teststrategie

| Ebene | Werkzeug | Inhalt | Ort |
|---|---|---|---|
| Unit Rust | `cargo test`, `proptest`, `insta` (Snapshots) | Parser, Ledger, Merkle, Redaction, Recall-Scoring | `crates/*/src/**` |
| Integration Rust | `cargo test` mit temporärer SQLCipher-DB | Pipeline Import → Siegel → Suche; MCP über stdio/HTTP | `crates/*/tests/` |
| Unit Frontend | `vitest` | Stores, Layout-Funktionen, Antwortsatz-Generatoren | `app/src/**/*.test.ts` |
| E2E | WebDriver (`tauri-driver`) + Playwright-kompatible Test-API | Personas-Szenarien §2.3, alle Abläufe der Phase | `app/tests/e2e/` |
| Visuelle Regression | Screenshot-Vergleich, Toleranz ≤ 0,3 % Pixel mit Delta > 16/255; Partikel-Ansichten mit festem Seed und angehaltener Zeit (`?freeze=1`) | Hauptansichten, alle Zustände | `app/tests/visual/` |
| Performance | `criterion` (Rust), Frame-Zeit-Harness (WebView) | Budgets §3.7 | `benches/`, `app/tests/perf/` |
| Manipulation | eigene Suite | Byte ändern in Eintrag/Salt/Block/Token/Proof → rot | `crates/cortex-core/tests/tamper.rs` |
| Evaluation | Lesson-Replay, Precision@k, LongMemEval | `05_gedaechtnis_recall.md` | `eval/` |

Regeln:
1. Fixtures sind erfunden, aber formatgetreu; keine echten Daten des Menschen im Repository. Ein Test prüft, dass `tests/fixtures/` keine Strings aus einer Sperrliste (echte E-Mail-Domains des Entwicklers, echte Pfade) enthält.
2. Zeit ist in Tests injizierbar (`Clock`-Trait); keine Tests, die von der echten Uhrzeit oder Zeitzone abhängen, ausser ausdrücklich (Mitternachts-Siegel in Zeitzonen UTC−10, UTC, UTC+5:45, UTC+14).
3. Zufall mit festem Seed in Tests; Salts in Tests deterministisch über Test-RNG, in Produktion über OS-CSPRNG.
4. Flaky Tests werden nicht wiederholt, bis sie grün sind. Ein flackernder Test ist ein Fehler, der zuerst analysiert wird.
5. Jeder gefundene Fehler bekommt zuerst einen roten Test, dann den Fix (Kurzfassung §0b.4).

### 4.10 Zustände, die jede Ansicht gestaltet haben muss

| Zustand | Auslöser im Test | Anforderung |
|---|---|---|
| Laden | Dienst antwortet nach 2 s | Kein Spinner; Text-Scramble der Überschrift, Linie zeichnet sich, Partikel sammeln sich |
| Leer | frische Akte ohne Daten | Ein Satz, was hier erscheinen wird, und eine Handlung (`Bring in your history`) |
| Fehler | Dienst liefert Fehlercode | Flackernde Linie, Statuszeile mit Code, Handlung |
| Offline | Netzwerk blockiert | Nur bei Online-Funktionen sichtbar, mit Warteschlangen-Hinweis |
| Sehr viele Daten | 200.000 Records, 5.000 Notes, 40.000 Entities | Virtualisierte Listen, LOD im Canvas, Zähler gekürzt (`48.2k`) mit exaktem Wert im Tooltip |
| Sehr lange Texte | Titel 400 Zeichen, Record 200.000 Zeichen | Titel einzeilig mit Ellipse + voller Titel im Tooltip; Records virtualisiert gerendert |
| Fremde Schriften | Arabisch (RTL), Chinesisch, Hindi, Emoji-Ketten | Korrekte Richtung, keine Tofu-Kästchen (System-Fallback-Fonts), keine abgeschnittenen Zeichen |
| Keine Berechtigung | Space `none`, Agent nicht freigegeben | Erklärung in einem Satz + Schalter-Verweis |
| Demo | Demo corpus aktiv | Dauerhafter Hinweis `DEMO CORPUS` in der Statuszeile, `Remove demo corpus` im Settings-Drawer |

### 4.11 Review-Checkliste (Selbst-Review vor jedem Abschluss)

Der Agent liest den vollständigen Diff der Phase (`git diff <phase-start>..HEAD`) und hakt jeden Punkt ab; Funde werden behoben, dann läuft das Gate erneut.

**Korrektheit**
- R-01 Jeder neue Codepfad hat einen Test, auch der Fehlerpfad.
- R-02 Randfälle: leer, eins, sehr viele, Duplikate, Unicode, Zeitzonenwechsel, Sommerzeit-Umstellung, Schaltjahr (29.02.), Mitternacht.
- R-03 Nebenläufigkeit: zwei Importe gleichzeitig, Import während Siegel, App und CLI gleichzeitig.
- R-04 Neustart mitten im Vorgang: Jobs setzen korrekt fort, keine doppelten Records.
- R-05 Idempotenz von Importen, Jobs, Hooks.

**Daten und Akte**
- R-10 Kein Weg ändert `ledger_entries`/`blocks`.
- R-11 Record und Ledger-Eintrag atomar.
- R-12 `claimed_at`/`sealed_at` korrekt gesetzt und angezeigt.
- R-13 Jede Ableitung hat Provenance.
- R-14 Forget entfernt Inhalt aus allen Tabellen, Dateien, Indizes, Embeddings, Logs, Caches.
- R-15 Migration verlustfrei, getestet von altem Stand.

**Sicherheit und Privatsphäre**
- R-20 Kein neuer Netzwerkweg ohne Eintrag in `What can leave this Mac`.
- R-21 Space-Berechtigung vor dem Packen geprüft.
- R-22 Versiegelte Kategorien zweifach geprüft vor jedem KI-Versand.
- R-23 Keine Secrets in Logs, Fehlermeldungen, Crash-Logs, Screenshots der Tests.
- R-24 Lokale Server nur auf `127.0.0.1`, Token geprüft, Token nie in URLs.
- R-25 Eingaben von aussen (Dateien, MCP, Plugins, Web-Seiten) validiert; keine Pfad-Traversal (`..`), keine SQL-Verkettung (nur Parameter), kein HTML aus Fremdquellen ungefiltert gerendert (Sanitizer).

**Performance**
- R-30 Budgets §3.7 gemessen, Zahlen im Bericht.
- R-31 Keine N+1-Abfragen; Indizes für neue Filter.
- R-32 Kein blockierender Aufruf im UI-Thread oder Tokio-Thread.

**Produkt und Design**
- R-40 Superset-Funktion: drei Sätze „besser als das Original“ vorhanden und wahr.
- R-41 Alle Zustände §4.10 gestaltet.
- R-42 UI-Texte wörtlich nach Spec, Englisch, keine Tippfehler.
- R-43 Tastatur-Bedienung und Fokus-Ringe.
- R-44 Motion Full/Calm/Off und „Bewegung reduzieren“.
- R-45 Headless-Parität (P11).

**Ehrlichkeit**
- R-50 Bericht nennt, was nicht geprüft ist.
- R-51 Keine Zahl ohne Grundgesamtheit, keine geschönten Benchmarks.

### 4.12 Kritiker-Protokoll

**Wer:** Ein frisch gestarteter Subagent ohne Zugriff auf den Code, den Chatverlauf oder die Meinung des Bau-Agenten.

**Was er bekommt (und nur das):**
1. Die Screenshots (PNG, 2× Auflösung) und Videos (MP4, 60 fps) der Phase, benannt `<ansicht>__<zustand>.png`.
2. Die betroffenen Spec-Abschnitte als Text (Dateiname + Überschrift).
3. Diesen Bewertungsbogen.

**Auftrag (wörtlich als Prompt):**

```text
You are a strict, independent design and product critic. You see screenshots and videos of a
desktop app called CORTEX and the parts of its specification they must meet. You did not build
it. Judge only what you see against the specification. Score each criterion 0-10 using the
anchors. For every score below 9, name the exact screenshot and what is wrong, and what would
make it a 10. Do not be kind. Answer only with the JSON format given.
```

**Bewertungsbogen**

| Nr. | Kriterium | Gewicht | Anker 4 | Anker 7 | Anker 10 |
|---|---|---|---|---|---|
| K1 | Treue zur Spec (Layout, Zonen, Texte, Tokens) | 20 % | Mehrere Zonen/Texte fehlen oder falsch | Kleine Abweichungen in Abständen oder Texten | Nicht von der Spec unterscheidbar |
| K2 | Optische Qualität (Typo, Linien, Dichte, Farbe nur aus Daten) | 20 % | Wirkt wie Prototyp, Standard-Look | Sauber, aber ohne Eigenheit | Wirkt wie ein wissenschaftliches Instrument, posten-würdig |
| K3 | Frage beantwortet (Klartext stimmt zur Ansicht, Zahlen plausibel) | 15 % | Kein Antwortsatz oder sinnlos | Satz vorhanden, Bezug schwach | Satz präzise, man lernt etwas |
| K4 | Bewegung (Physik, Choreografie, keine leeren Frames) | 15 % | Sprünge, linear, Ruckler | Flüssig, aber generisch | Lebendig, Ursache → Wirkung, nie störend |
| K5 | Zustände (Laden, Leer, Fehler, viele Daten, lange Texte) | 10 % | Zustände fehlen oder kaputt | Vorhanden, teils roh | Jeder Zustand gestaltet |
| K6 | Lesbarkeit und Zugänglichkeit (Kontrast, Fokus, Grössen) | 10 % | Unlesbar oder abgeschnitten | Lesbar mit Mühe | Klar trotz kleiner Typo |
| K7 | Ehrlichkeit (keine Fake-Daten in echten Ansichten, Siegel-Status korrekt sichtbar) | 10 % | Platzhalter, unklare Zahlen | Kleinere Unklarheiten | Alles nachvollziehbar und ehrlich |

**Ausgabeformat:**

```json
{
  "phase": 2,
  "scores": {"K1": 8, "K2": 9, "K3": 7, "K4": 8, "K5": 9, "K6": 8, "K7": 10},
  "weighted": 8.35,
  "findings": [
    {"criterion": "K3", "file": "clock__default.png",
     "problem": "Answer sentence says 'Busiest at 19:00' but the brightest wedge is 21:00.",
     "fix": "Compute peak from the same bins the chart draws."}
  ],
  "verdict": "pass"
}
```

**Bestehensregel:** `weighted ≥ 8.0` **und** kein Kriterium < 6. Sonst `verdict = "fail"`.

**Ablauf bei Nicht-Bestehen:**
1. Jeden Fund mit Score-Einfluss als Aufgabe in `docs/CHECKLIST.md` eintragen.
2. Beheben, neue Screenshots, **neuer** Kritiker-Subagent (nie derselbe, damit er nicht nach seinen alten Funden urteilt).
3. Nach drei erfolglosen Runden derselben Phase: Spec-Abschnitt neu lesen, Ansatz grundsätzlich ändern (z. B. anderes Layout-Verfahren), in `docs/DECISIONS.md` begründen. Die Phase bleibt offen, bis bestanden.
4. Alle Bewertungen (JSON) werden in `docs/critic/phase-<n>-round-<m>.json` abgelegt; der Bericht nennt die finale Punktzahl.

### 4.13 Berichte: PROGRESS.md

Pro Phase ein Abschnitt, nie rückwirkend geschönt:

```markdown
## Phase 2 – Der Nebel · closed 2026-12-09
Proven:
- 1,284 Rust tests, 612 vitest, 48 e2e, 31 visual – all green (gate run 2026-12-09 18:02)
- 100k points: 60 fps, p99 frame 14.1 ms (M1 Air, Standard). 200k WebGPU: 58 fps (warning)
- Critic round 2: weighted 8.45 (K1 9, K2 9, K3 8, K4 8, K5 8, K6 8, K7 9)
Known gaps:
- 3D depth of field costs 2.3 ms; auto-off below 55 fps (see D-021)
Not verified:
- Intel Mac rendering (no device available)
```

### 4.14 Commits und Ordnung im Repository

1. Ein Commit pro abgeschlossener Aufgabe, Nachricht im Format `<bereich>: <was> (<Aufgaben-Kürzel>)`, z. B. `ledger: seal daily blocks at local midnight (P1-L2)`.
2. Kein Commit mit rotem Gate. Keine Commits von generierten Riesendateien (Fixtures > 5 MB werden im Test erzeugt).
3. `docs/` enthält nur: `PLAN.md`, `DECISIONS.md`, `PROGRESS.md`, `CHECKLIST.md`, `SUPERSET.md`, `ASSETS.md`, `ERROR_CODES.md`, `HEADLESS_EXCEPTIONS.md`, `ARCHITECTURE.md`, `PROOF_FORMAT.md`, `README.de.md`, `api/`, `critic/`, `screenshots/`.

### 4.15 Schlussabnahme (erweitert)

Zusätzlich zu Kurzfassung §0b.9, auf einem frischen macOS-Benutzerkonto, in dieser Reihenfolge, als Video aufgezeichnet:

| # | Schritt | Erwartung |
|---|---|---|
| 1 | `.dmg` öffnen, App in Programme ziehen, starten | Ohne Notarisierung: Anleitung greift, Start < 10 s nach Freigabe |
| 2 | Set Up | Liste nennt gefundene Agenten beim Namen; Touch ID; keine weiteren Fragen |
| 3 | Record Live an, Claude-Code-Historie importiert | Gehirn wächst sichtbar; Time to first nebula < 5 min |
| 4 | Frage in `Ask the corpus` | Antwort mit Belegen; Klick auf Beleg lässt Punkt leuchten |
| 5 | Claude Code verbinden, Sitzung mit bekannter Lesson | Lesson eingespielt und befolgt; Recall Log zeigt den Abruf |
| 6 | Eintrag stempeln, Proof exportieren | `proof.zip` < 50 KB |
| 7 | `cortex-verify` auf zweitem Rechner | grün; nach Änderung eines Zeichens rot |
| 8 | Alle Ansichten durchklicken (Liste aus Command Palette) | 0 Konsolenfehler, 0 unbehandelte Rejections, 0 Panics im Log |
| 9 | Netzwerk aus, App neu starten | Alles Lokale funktioniert, Statuszeile ehrlich |
| 10 | Demo-Film 9:16 und 16:9 | Aufgenommen, Kritiker ≥ 8 |
| 11 | `What can leave this Mac` | Nur eingeschaltete Wege aktiv; Netzwerk-Mitschnitt der ganzen Abnahme stimmt damit überein |
| 12 | Komplett-Export, Import auf zweitem Konto | `Verify ledger` grün, gleiche Zählungen |

---

## 5. Glossar

Verbindliche Bedeutungen. Begriffe aus Kurzfassung §2 sind unverändert übernommen und präzisiert; UI-Bezeichnungen stehen in `Code-Schrift`. Die Spalte „Mehr“ nennt die Datei mit den Details.

### 5.1 Datenmodell und Akte

| Begriff | Bedeutung | Mehr |
|---|---|---|
| **Source** | Herkunft von Einträgen: ein Export, ein Ordner, ein Agent, die Schnellerfassung, ein MCP-Client, der Proxy, ein Plugin | 04 |
| **Conversation** | Ein Gespräch bzw. eine Sitzung aus einer Source; bei Dateien das Dokument | 03, 04 |
| **Record** | Kleinste Einheit: eine Nachricht oder ein Datei-Abschnitt; jeder Record ist ein Punkt im Canvas | 03 |
| **Speaker** | Wer im Gespräch spricht: `user`, `assistant`, `machine` (Tool-Ausgaben, Logs), `other` | 03 |
| **Kind** | Art eines Records: question, answer, code, error, decision, idea, fact, plan, correction, praise, file, log | 05 |
| **Chunk** | Teilstück eines langen Records (300–800 Tokens, überlappend) für Embeddings | 05 |
| **Embedding** | Zahlenvektor eines Chunks für Bedeutungs-Nähe; Modellwechsel heisst Re-Embedding | 05 |
| **Entity** | Ding mit Identität (Person, Projekt, Firma, Tool, Datei, Ort, Konzept, …), über Records hinweg erkannt | 05 |
| **Typ** | Art einer Entity mit Feldern (Person, Book, Meeting, …); Grundlage der Collections | 02 |
| **Fact** | Atomare Aussage Subjekt – Relation – Objekt mit Gültigkeit, Konfidenz, Quellen, Status `active/superseded/disputed/retracted` | 05 |
| **Bi-temporal** | Zwei Zeitachsen: `valid_from/valid_to` (gilt in der Welt) und `recorded_at` (CORTEX erfuhr es) | 03 |
| **Note** | Verdichtete Wissensseite in Markdown mit `[[Links]]`, Obsidian-kompatibel, mit Fussnoten-Belegen | 05 |
| **Lesson** | Gelernte Regel: mistake → correction → rule → applies_when → never_when → examples, mit Schwere `low/med/high/critical`; wichtigstes Objekt | 05 |
| **Keep doing** | Lesson aus positiver Bestätigung („genau so“) | 05 |
| **Preference** | Dauerhafte Vorliebe/Arbeitsweise mit Geltungsbereich `global/space/project` | 05 |
| **Decision** | Getroffene Entscheidung mit Begründung, Alternativen, Datum | 05 |
| **Direction** | Idee, Hypothese, offene Frage oder Plan, die es wert wäre, getestet zu werden; Status `open/tested/held/failed/dropped` | 05 |
| **Dead End** | Verworfene Idee oder gescheiterter Versuch mit Grund | 05 |
| **Outcome** | Was aus einer Direction wurde, als neuer datierter Eintrag (`op = outcome`) | 05, 06 |
| **Unconnected thoughts** | Von der Konsolidierung gefundene Paare ferner Einträge, die zusammen eine neue Idee ergeben | 05 |
| **Space** | Grosser Lebens-/Themenbereich mit Farbe und KI-Zugriff `none/local_only/all` | 03 |
| **Unsorted** | Records ohne Space (Konfidenz < 0,6) | 05 |
| **Project** | Konkretes Vorhaben in oder quer zu Spaces | 03 |
| **Folder / Ordner** | Von Agenten vorgeschlagene, nach echter Arbeit benannte Ablage; im UI `FOLDERS` | 05 |
| **Tagging schema** | Liste von Labels mit Beschreibung, die über die Akte laufen kann; Abdeckung in Prozent | 05 |
| **Layer** | Abstraktionsebene Record → Fact → Note → Lesson/Preference/Decision | 03 |
| **Hub** | Note/Entity mit sehr vielen Verbindungen; `hub_score` bestimmt die Grösse | 09 |
| **Link** | Gerichtete, typisierte Kante (mentions, derived_from, contradicts, supersedes, relates_to, part_of, caused, fixed_by) | 03 |
| **Provenance** | Beleg-Zeile: welches Objekt aus welchem Record (mit Zitatstelle) stammt | 03 |
| **Strength** | Stärke einer Erinnerung; steigt bei hilfreichem Abruf, sinkt langsam (nie bei critical Lessons) | 05 |
| **Authorship** | Markierung jeder Passage `human/machine/quoted` | 04 |
| **Reaction** | Reaktion des Menschen auf eine Maschinen-Antwort: `kept/rejected/revised/followed` | 04 |
| **Inbox** | Ort für alles, was eine menschliche Entscheidung braucht | 08 |

### 5.2 Siegel und Beweise

| Begriff | Bedeutung | Mehr |
|---|---|---|
| **Ledger** | Die versiegelte Akte: nur anhängbare Folge aller Einträge mit Hash-Kette | 06 |
| **Ledger entry** | Ein Eintrag mit `seq`, `op` (`add/amend/tombstone/outcome`), `author`, Hashes, Salt | 06 |
| **Amend** | Neuer Eintrag, der einen älteren ersetzt und auf ihn zeigt | 06 |
| **Tombstone** | Datierter Platzhalter für gelöschten Inhalt; Hash bleibt | 06 |
| **Forget** | Einzige echte Löschung: Inhalt überall weg, Tombstone bleibt | 06 |
| **Not mine** | Markierung einer Conversation als von jemand anderem; verschwindet aus Graph, Suche, Notes; Ledger-Notiz bleibt | 04 |
| **Exclusion rule** | Dauerhafte Ausschlussregel (Quelle, Ordner, Projekt, Schlagwort) | 04 |
| **Salt** | Zufällige 32 Bytes pro Eintrag, damit der Hash nichts über den Inhalt verrät | 06 |
| **content_hash / entry_hash** | Hash des gesalzenen Inhalts / Hash des Kettenglieds | 06 |
| **Block** | Alle Einträge eines lokalen Tages, versiegelt mit Merkle-Baum; Status `open/sealed/stamped` | 06 |
| **Merkle root / Merkle path** | Wurzel des Baums über die Einträge eines Blocks / Weg vom Eintrag zur Wurzel | 06 |
| **Fingerprint** | `SHA-256(block_salt ‖ merkle_root)`; das Einzige, was je zum Stempeln das Gerät verlässt | 06 |
| **Timestamp** | Öffentlicher Zeitstempel des Fingerprints (OpenTimestamps, RFC 3161); standardmässig aus | 06 |
| **Pending / Confirmed** | OpenTimestamps-Beweis noch nicht / schon im öffentlichen Blockverlauf verankert | 06 |
| **claimed_at** | Datum laut Quelle (Export); angezeigt, aber „unverified“ | 04, 06 |
| **sealed_at** | Moment, ab dem CORTEX bürgt | 06 |
| **Verified / Unverified** | `claimed_at = sealed_at` (volles Siegel-Symbol) / früheres behauptetes Datum (hohles Siegel-Symbol) | 06, 08 |
| **Proof** | `proof.zip` mit JSON, `.ots`, RFC-3161-Token, PDF-Zertifikat; mit oder ohne Inhalt | 06 |
| **Proof of first** | Nachweis, dass ein Text spätestens zu einem Zeitpunkt existierte | 06 |
| **cortex-verify** | Eigenständiger, offen dokumentierter Prüfer für Proofs, ohne CORTEX | 06, 07 |
| **Verify ledger** | Prüfung der ganzen Kette und aller Blöcke, grün/rot pro Tag | 06 |
| **Sealed category** | Gesundheitsdaten, Daten anderer Personen, als „sealed“ markierte Inhalte; verlassen nie das Gerät | 06 |
| **Redaction** | Ersetzen von Secrets durch `‹secret:type›` vor Speicherung abgeleiteter Daten und vor jedem Versand | 04 |
| **What can leave this Mac** | Liste aller ausgehenden Wege mit Status | 06, 08 |

### 5.3 KI-Anbindung

| Begriff | Bedeutung | Mehr |
|---|---|---|
| **Recall** | Abruf des besten Kontexts innerhalb eines Token-Budgets (Standard 2.000) in < 300 ms | 05 |
| **Recall Log** | Protokoll jeder Abfrage: Client, Anfrage, Rückgabe, Tokens, Latenz, hilfreich ja/nein | 05, 08 |
| **Pflichtanteil** | Lessons, Preferences, Decisions, Dead Ends, die vor anderem Kontext gepackt werden | 05 |
| **RRF** | Reciprocal Rank Fusion: Zusammenführen der Ranglisten von BM25, Vektor, Graph, Zeit | 05 |
| **MCP** | Model Context Protocol; CORTEX ist MCP-Server (stdio und Streamable HTTP auf localhost) | 07 |
| **Hook** | Skript, das ein Agent bei Ereignissen ausführt (SessionStart, UserPromptSubmit, PreToolUse, Stop/SessionEnd) | 07 |
| **Memory-Proxy** | Lokaler Dienst auf `localhost:7777`, der Anbieter-APIs nachbildet und Recall einspielt | 07 |
| **Agent approval** | Freigabe per Touch ID, bevor Passagen an den Dienst eines neu verbundenen Agenten gehen | 07 |
| **Budget-Wächter** | Begrenzung und Anzeige des KI-Verbrauchs; Pay-as-you-go nur mit Monatsgrenze | 05 |
| **Ordnungsmodus** | Wie verdichtet wird: eigener Anbieter-Key/Abo, lokal (Ollama), `No AI` | 05 |
| **Reprocess** | Neu-Verarbeitung der Akte mit einem anderen Modell, ohne die Akte zu ändern | 05 |
| **Consolidation („Schlaf“)** | Nächtliche Pflege: Duplikate, veraltete Fakten, Hubs, schwache Lessons, Brücken | 05 |
| **Morning Brief** | Today-Ansicht mit Neuem, Lessons, Widersprüchen, Rückblicken | 08 |
| **Lesson-Replay-Benchmark** | Test: Situation vor einem echten Fehler, mit und ohne CORTEX-Kontext | 05 |
| **Mistakes avoided** | Kennzahl aus dem Lesson-Replay-Benchmark, mit Fallzahl und Datum | 05, 08 |
| **LongMemEval** | Öffentlicher Benchmark für Langzeitgedächtnis; CORTEX veröffentlicht ehrlich | 05 |
| **Headless** | Bedienung ohne Oberfläche per CLI, MCP, lokaler API | 07 |
| **cortexd** | Hintergrund-Dienst, einziger Schreiber der Datenbank | 07 |

### 5.4 Oberfläche und Bewegung

| Begriff | Bedeutung | Mehr |
|---|---|---|
| **Brain / Anatomy** | Startansicht: Akte als Gehirn aus Partikeln; Krone = Notes, Hirnstamm und Rückenmark = Originale | 09 |
| **lens** | Schwebendes Steuer-Panel und zugleich das Ende des ARRANGEMENT-Sliders (KI-Sicht nach Bedeutung) | 08, 09 |
| **ARRANGEMENT** | Slider zwischen Anatomy (echte Struktur) und lens (Bedeutungsnähe) | 09 |
| **FORM** | Grundform der Darstellung: Grid, Ribbon, Wheel, Spheres, Shells, Clusters, Folders | 09 |
| **ANSWERS** | Ansichten, die eine Frage beantworten (Stream, Flow, Chord, Clock, Calendar, Returns, Lifelines, Balance, Waves, Columns, Bars, Ranks, Quiet, Strata, Seals, Origins, Directions) | 09 |
| **Antwortsatz** | Live aus Daten berechneter Klartext-Satz zu einer Ansicht | 09 |
| **Table builder** | Zwei Eigenschaften auf Achsen, dritte als Filter, sechs Formen | 08 |
| **Saved table** | Gespeicherte Ansichts-Konfiguration | 03, 08 |
| **Theme / Palette** | 6 Fenster-Themes, 7 Daten-Paletten | 08 |
| **Canvas (Zone C)** | Die Hauptfläche mit den Partikeln | 08 |
| **Canvas (Superset)** | Unendliche Fläche mit Karten im `.canvas`-Format; im UI stets `Canvas board` genannt, wenn Verwechslung droht | 02 |
| **Your AI / Talk to it** | Eigene KI, die per Satz das Fenster steuert; jede Aktion mit Undo | 08 |
| **Ask the corpus** | Chat-Panel, antwortet nur aus dem Gedächtnis (Schalter `+ world knowledge`) | 08 |
| **Memory Inspector** | Alles, was eine KI über eine Entity bekommen könnte | 08 |
| **Command Palette** | `⌘K`, jede Aktion, Ansicht, Note | 08 |
| **Quick Capture / Schnellerfassung** | `⌥⌘K` aus jeder App: Text oder Sprache | 08 |
| **Launcher** | `⌥Space`: suchen, fragen, erfassen, Befehle aus jeder App | 02 |
| **Record Live** | Schalter für automatische Aufnahme lokaler Agenten; Pause erzeugt datierte Lücke | 04 |
| **Bring-in-Hub** | Seite aller gefundenen Quellen mit `Bring it in · Keep it out · Later` | 04, 08 |
| **Request an Export** | Öffnet die Export-Seite eines Dienstes, übernimmt die Datei aus Downloads | 04 |
| **Set Up** | Einmaliger Einrichtungsbildschirm beim ersten Start | 07, 08 |
| **Director** | Frontend-Modul, das grosse Animationen orchestriert (Warteschlange, Priorität, Abbruch) | 09 |
| **Suchlicht** | Keilförmiger Lichtkegel auf einen fokussierten Cluster | 09 |
| **Text-Scramble / Split-Flap** | Zeichen-Dekodier-Effekt für Texte / Klappanzeigen-Effekt für Zahlen | 09 |
| **Curl-Noise** | Wirbelfreies Strömungsfeld für natürliche Partikelbewegung | 09 |
| **Motion: Full / Calm / Off** | Eigener Bewegungs-Schalter, zusätzlich zu macOS „Bewegung reduzieren“ | 09 |
| **Demo corpus** | Erzeugte fiktive Akte (~50.000 Records, 9 Monate), klar markiert, mit einem Klick entfernbar | 05 |
| **Tutorial mode** | Talk-to-it-Sätze Schritt 1–6 auf der Demo-Akte | 08 |
| **Selbsterkenntnis** | Drifts, Brüche, Comebacks im eigenen Denken; kein psychologischer Dienst | 08 |
| **Drift / Break / Comeback** | Langsamer Themenwechsel / plötzlicher Wechsel / Rückkehr nach langer Pause | 05 |

### 5.5 Superset

| Begriff | Bedeutung | Mehr |
|---|---|---|
| **Collection** | Gefilterte Ansicht auf Entities eines oder mehrerer Typen als Table, Board, Calendar, Gallery, List | 02 |
| **Outliner mode** | Editor-Modus mit adressierbaren Blöcken (`note_blocks`) | 02 |
| **Block reference** | Verweis `((blk_…))` bzw. `[[Note#^id]]` auf einen Outliner-Block | 02 |
| **Studio** | Erzeugt aus einer Auswahl Audio-Briefing, Mind Map, Lernkarten, Quiz, Zeitstrahl, Bericht, Präsentations-Gliederung | 02 |
| **Research** | Frage an eigene Akte und Web, Quellenarten getrennt | 02 |
| **Reader / Daily Review** | Speichern, Lesen, Markieren; tägliche Wiederholung alter Highlights | 02 |
| **Meetings** | Lokale Aufnahme mit Hinweis, Transkript, Zusammenfassung, Entscheidungen, Aufgaben | 02 |
| **Tasks** | Aus Gesprächen erkannte Aufgaben (als Vorschlag) mit Ursprung | 02 |
| **Journal** | Tagesansicht mit optional Stimmung, Fotos, Ort; „On this day“ | 02 |
| **Screen Memory** | Optionale lokale Texterkennung des aktiven Fensters, standardmässig aus | 02 |
| **Publish** | Export ausgewählter Notes als statische Seite, optional mit Proof pro Seite | 02 |
| **Sync** | Ende-zu-Ende-verschlüsselte Synchronisation über einen selbst gewählten Ordner | 02 |
| **Companion** | iPhone-Begleiter (Phase 9) | 02 |
| **Plugin** | TypeScript-Erweiterung in einer Sandbox mit deklarierten Rechten | 02 |

---

## 6. Schema-Ergänzungen

Diese Datei führt **keine neuen Tabellen** ein. Sie legt folgende Schlüssel in der bestehenden Tabelle `settings(key, value JSON)` fest, die von mehreren Bereichen gelesen werden:

```sql
-- Settings keys introduced by 01_vision_prinzipien.md (values are JSON)
INSERT INTO settings(key, value) VALUES
  ('metrics.search_latency_window', '1000'),          -- ring buffer size for p95 (in memory)
  ('metrics.show_population', 'true'),                -- always show sample size next to a metric
  ('log.retention_days', '14'),
  ('log.max_total_mb', '200'),
  ('undo.max_steps_per_session', '50'),
  ('inbox.brief_warning_threshold', '30'),
  ('recall.hook_timeout_ms', '300'),
  ('suggestions.remember_rejections', 'true');        -- P3 rule 5
```

Zusätzlich verlangt P3 Regel 5 eine Speicherung abgelehnter Vorschläge. Falls `03_datenmodell.md` dafür keine Tabelle vorsieht:

```sql
CREATE TABLE IF NOT EXISTS rejected_suggestions (
  id            TEXT PRIMARY KEY,
  kind          TEXT NOT NULL,            -- 'space_assignment' | 'entity_merge' | 'folder' | 'type' | 'task' | 'field_value' | ...
  subject_key   TEXT NOT NULL,            -- canonical key of the suggestion, e.g. 'entity_merge:ent_12|ent_98'
  rejected_at   TEXT NOT NULL,            -- RFC 3339 UTC
  rejected_by   TEXT NOT NULL DEFAULT 'user',
  UNIQUE(kind, subject_key)
);
```

---

## Tests & Abnahme

Jeder Test hat eine Kennung `T-01 …`; Zuordnung zu Phasen über `10_phasen.md`. „Demo-Akte“ = Generator mit Seed 42.

1. **T-01 Offline-Kern:** Frische Installation, Netzwerk blockiert, Claude-Code-Fixture importieren, suchen, Tagesblock versiegeln, Note lesen, `cortex status` → alles funktioniert; Netzwerk-Monitor zählt 0 Verbindungsversuche.
2. **T-02 Netzwerk nur mit Purpose:** Kompilier-Test: Ein Aufruf von `net::Client::send` ohne `Purpose` kompiliert nicht (trybuild-Test).
3. **T-03 Ausgehende Wege vollständig:** Liste aller `Purpose`-Werte im Code = Liste der Einträge in `What can leave this Mac` → Test grün; ein zusätzlicher Purpose ohne Eintrag → Test rot.
4. **T-04 Standard aus:** Frische Installation → `What can leave this Mac` zeigt jeden Weg mit Status `off`.
5. **T-05 Provenance-Invariante:** Nach Pipeline-Lauf über Demo-Akte: für Facts, Notes, Lessons, Preferences, Decisions, Directions, Dead Ends liefert die Abfrage „ohne Provenance“ 0 Zeilen.
6. **T-06 Beleg ohne Record verworfen:** Extraktions-Mock gibt eine Lesson mit nicht existierender Record-ID zurück → Lesson wird nicht gespeichert, Log `warn` mit Code `CX-AI-…`.
7. **T-07 Forget kaskadiert:** Record mit einziger Provenance einer Lesson vergessen → Lesson gelöscht; Record mit einer von drei Provenances → Lesson bleibt mit 2 Belegen und Markierung „needs recompute“.
8. **T-08 Menschlich bearbeitet bleibt:** Note durch Mensch bearbeiten, Pipeline „Bring my notes up to date“ ausführen → Note-Text unverändert, ein Inbox-Vorschlag entsteht.
9. **T-09 Abgelehnter Vorschlag kommt nicht wieder:** Entity-Merge ablehnen, Konsolidierung laufen lassen → kein neuer Merge-Vorschlag für dasselbe Paar.
10. **T-10 Undo-Tiefe:** 50 Talk-to-it-Aktionen nacheinander, 50× Undo → Ausgangszustand exakt (Zählungen und Ordner gleich).
11. **T-11 Critical Lesson bei SessionStart:** Projekt mit einer critical Lesson ohne Bezug zum Prompt → SessionStart-Kontext enthält sie.
12. **T-12 Hook fail-open:** Dienst gestoppt, Hook ausführen → Exit-Code 0, leere stdout, Dauer < 300 ms.
13. **T-13 Hook-Latenz:** 10.000 Hook-Aufrufe gegen Demo-Akte → p99 < 300 ms.
14. **T-14 Bi-temporal:** Fixture „wohnt in Bern“ (2019) und „wohnt in Thun“ (2024) → ein aktiver Fact, ein superseded mit `valid_to`, Link `supersedes`; `recall … as_of=2022-01-01` liefert Bern.
15. **T-15 Antwortsatz exakt:** Clock auf Demo-Akte → Satz entspricht exakt der aus SQL berechneten Spitzenstunde und dem stärksten Space dieser Stunde.
16. **T-16 Leer-Satz:** Clock bei 41 Records → „Not enough entries yet to see a rhythm. 41 of 200 needed.“
17. **T-17 Motion Off:** `Motion: Off` → Ansichtswechsel ist eine Überblendung ≤ 200 ms; Video-Analyse findet keine Partikel-Bewegung ausser Überblendung.
18. **T-18 Suchbudget:** 1.000 zufällige Suchanfragen auf Demo-Akte → p95 < 150 ms.
19. **T-19 Recall-Budget:** 1.000 Recalls → p95 < 300 ms.
20. **T-20 Renderbudget:** 100.000 Punkte, 600 Frames Anatomy mit Drift → p99 Frame ≤ 16,7 ms auf Referenz-Hardware.
21. **T-21 Append-only:** `UPDATE ledger_entries SET content_hash = …` per SQL → Fehler vom Trigger; ebenso DELETE und Änderungen an `blocks`.
22. **T-22 Amend statt Überschreiben:** „400 statt 4.000“ korrigieren → neuer Ledger-Eintrag `op = amend` mit `refers_to_seq`; alter Text in Versionen sichtbar; `records.text` des Originals unverändert.
23. **T-23 Systemereignisse im Ledger:** Record Live aus/an → zwei `author = system`-Einträge mit korrekten Zeiten (Szenario S12).
24. **T-24 Pause wird nicht nachgeholt:** Während Pause entstandene Claude-Code-Sitzung → nach Resume nicht importiert; nach `Import what happened during the pause` importiert mit `sealed_at` = Importzeit.
25. **T-25 Authorship-Schutz MCP:** `remember` mit `author: "human"` → gespeichert `machine` mit Client-Name.
26. **T-26 Authorship-Schutz CLI:** `cortex add "x" --as-me` ohne Touch-ID-Bestätigung (simuliert abgelehnt) → Exit-Code 3, nichts gespeichert; mit Bestätigung → `author = human`.
27. **T-27 Unklare Authorship:** Import einer Notiz-Quelle mit Antwort „mixed“ ohne erkennbare Zuordnung → Passagen `quoted`, nie `human`.
28. **T-28 Dead End im Recall:** Szenario S2 → Recall zur Frage „fan out events to workers“ enthält den Dead End unter `DEAD ENDS`.
29. **T-29 Dead End nie archiviert:** Konsolidierung über 365 simulierte Tage ohne Abruf → Dead End weiterhin `active`, Stärke unverändert.
30. **T-30 Headless-Parität:** Liste aller Command-Palette-Aktionen gegen API-Routen + `docs/HEADLESS_EXCEPTIONS.md` → keine Lücke.
31. **T-31 JSON-Schema-Version:** `cortex recall "x" --json` → enthält `"schema": "cortex.recall.v1"` und validiert gegen das veröffentlichte Schema.
32. **T-32 Verbotene Muster:** `scripts/forbidden.sh` auf einem Testbranch mit eingefügtem `.unwrap()` in `cortex-core/src` → Exit ≠ 0; ohne → 0.
33. **T-33 Gate-Reihenfolge:** `scripts/gate.sh` mit absichtlich rotem `vitest` → bricht ab, nachfolgende Schritte laufen nicht, Exit ≠ 0.
34. **T-34 Fehlercodes eindeutig:** Test über `error_codes.rs` → keine doppelten Codes; jeder Code hat englische Meldung und Hinweis.
35. **T-35 Fehlerdarstellung:** Zeitstempeldienst nicht erreichbar → keine modale Meldung; Statuszeile zeigt `TIMESTAMP SERVICE UNREACHABLE · WILL RETRY … · CX-STAMP-004`; Linie flackert ≤ 400 ms.
36. **T-36 Backoff:** Mock-Anbieter liefert 5× HTTP 429 → Wiederholungen nach ca. 1, 2, 4, 8, 16 s (±20 %), dann Job `failed` mit Code; `Resume` startet neu.
37. **T-37 Integritätsstopp:** Ein Byte in `ledger_entries` (Testkopie) ändern, Dienst starten → keine neuen Ledger-Schreibvorgänge, Seals zeigt den Tag rot, Sidebar-Hinweis sichtbar.
38. **T-38 Erster-Start-Verständnis:** Drei Testpersonen sehen den Ablauf §1.8 → mindestens zwei beschreiben ungefragt „lokal“, „datiert“ und „für jede KI nutzbar“ (Protokoll in `docs/PROGRESS.md`).
39. **T-39 Log ohne Inhalte:** Import einer Fixture mit Text „SECRET_CANARY_7731“ und API-Key `sk-test-…` sowie Fehler erzwingen → Logdateien enthalten weder Canary noch Key noch Home-Pfad im Klartext.
40. **T-40 Log-Rotation:** Uhr 20 Tage vorstellen, Logs schreiben → nur 14 Tagesdateien vorhanden; Gesamtgrösse ≤ 200 MB.
41. **T-41 Crash-Neustart:** Panik im Dienst per Test-Befehl auslösen → launchd startet neu, Crash-Log lokal, nächstes Öffnen zeigt `CORTEX restarted after a crash. Details stay on this Mac. Open log`.
42. **T-42 Unbehandelte Rejection:** Im E2E-Modus absichtlich eine Promise ohne `catch` verwerfen → E2E-Test schlägt fehl (Beweis, dass der Wächter greift).
43. **T-43 Zustände vollständig:** Für jede Ansicht existieren Screenshots der Zustände aus §4.10; ein Skript vergleicht die Liste der Ansichten mit `src/dev/states/` → keine Lücke.
44. **T-44 Fremde Schriften:** Records in Arabisch, Chinesisch, Hindi und Emoji-Ketten → Detail-Spalte und Tooltip ohne Tofu, Arabisch rechtsbündig; visuelle Regression grün.
45. **T-45 Lange Titel:** Note-Titel mit 400 Zeichen → einzeilig mit Ellipse, voller Titel im Tooltip, keine Layout-Verschiebung.
46. **T-46 Demo-Kennzeichnung:** Demo corpus aktiv → Statuszeile zeigt `DEMO CORPUS`; `Remove demo corpus` entfernt alle Demo-Records, Ledger-Einträge der Demo liegen in einer getrennten Demo-Akte und berühren das echte Ledger nicht.
47. **T-47 Kennzahl mit Grundgesamtheit:** Today zeigt `Mistakes avoided` → Text enthält Prozent, Fallzahl und Datum; bei 0 Fällen `Not measured yet`.
48. **T-48 Kritiker-Regel:** Kritiker-JSON mit `weighted = 8.2` und `K6 = 5` → Auswertungsskript meldet `fail`.
49. **T-49 Kritiker-Unabhängigkeit:** Kritiker-Aufruf enthält nur Bilder, Videos, Spec-Ausschnitte und Bogen (Prüfung des Prompt-Inhalts im Skript: keine Code-Dateien, kein Bau-Kommentar).
50. **T-50 DECISIONS-Format:** Linter für `docs/DECISIONS.md` → jeder Eintrag hat Nummer, Datum, Context, mindestens zwei Options, Decision, Reason mit Prinzip-Nummer, Affects, Reversible.
51. **T-51 Keine Wert-Sprache:** Suche in `src/i18n/en.ts` nach „valuable“, „asset“, „monetize“, „worth money“ → 0 Treffer.
52. **T-52 Keine Diagnose-Sprache:** Selbsterkenntnis-Generator über Demo-Akte → Ausgabe enthält keine Wörter aus der Sperrliste (depressed, anxious, disorder, diagnosis, burnout, …) als Aussage über die Person.
53. **T-53 Szenarien S1–S12:** Jedes Szenario aus §2.3 läuft als E2E-Test gegen Fixtures bzw. Demo-Akte und erfüllt sein Erfolgskriterium.
54. **T-54 Roundtrip-Export:** Komplett-Export → Import auf leerem Profil → `Verify ledger` grün; Zählungen von Records, Notes, Lessons, Ledger-Einträgen identisch.
55. **T-55 Schlussabnahme:** Alle zwölf Schritte aus §4.15 auf frischem Benutzerkonto grün, Video liegt in `docs/screenshots/final/`.
