# 22 – Eingebaute KI (offline)

> Nachtrag, Wunsch des Menschen (2026-12-04): **CORTEX bringt eine eigene KI mit.** Sie läuft direkt auf dem Mac, ohne Ollama, ohne Abo, ohne Internet, und ist sofort nach der Installation nutzbar.
> Dieser Nachtrag ergänzt `05` §2 (Modi, Provider, Versand-Gate, Budget), `06` („What can leave this Mac“), `08` §5.34 (Onboarding) und `20` (RAM). Wo er etwas anderes sagt, gilt er vor diesen Stellen. Spec 20 bleibt über allem.

## 0. Grundsätze

1. **Kein neuer Modus, ein neuer Antrieb.** `settings.memory.mode` bleibt `api | local | no_ai`. Neu ist `settings.memory.local_engine ∈ {builtin, ollama}`, Standard `builtin`. Damit gelten alle Regeln für `local` unverändert auch für die eingebaute KI:
   - Space-Obergrenze `ai_access` (`local_only` erlaubt sie, `none` nicht);
   - Versand-Gate §2.5 in derselben Reihenfolge;
   - Zeitbudget `free_local`;
   - Drosselung bei Akku und CPU-Last;
   - Durchsatz-Benchmark §2.4.
2. **Nichts verlässt den Mac.** Text, Prompts und Antworten bleiben auf dem Gerät. Der einzige Weg nach draussen ist der einmalige Modell-Download, und den startet nur der Mensch (§3).
3. **Kein eigenes Training.** CORTEX nutzt ein offenes, frei lizenziertes Modell. Ein Feinschliff auf CORTEX-Aufgaben (§9) ist ausdrücklich ein späteres Thema und nicht Teil dieses Nachtrags.
4. **Ehrlich über Qualität.** Die eingebaute KI ist kleiner als Claude, GPT oder Gemini. Wo sie eine Aufgabe nachweislich schlechter löst als die Schwelle in §6, nimmt CORTEX für diese Aufgabe den No-AI-Weg aus `05` §2.2 und sagt das in der UI. Es wird nie stillschweigend schlechte Ware geliefert.
5. **Wenig RAM bleibt Pflicht.** Das Modell ist nur geladen, solange ein Job läuft (§5).

## 1. Was der Mensch sieht

- **Onboarding** (`08` §5.34, Schritt 2): Die Auswahl heisst neu `Use my AI subscription · Built-in AI (offline) · No AI`.
  - „Built-in AI“ ist vorausgewählt und markiert „Recommended“, wenn kein Abo oder Key gefunden wurde.
  - Darunter steht in einer Zeile `mono-s`: „Runs on this Mac. Nothing leaves it. One download of {size}.“
  - Knöpfe: Primary „Download now“, Ghost „Later“. Bei „Later“ läuft CORTEX bis zum Download im No-AI-Weg.
- **Settings → AI → Local engine:**
  - Segment `Built-in · Ollama`.
  - Unter „Built-in“: Modellname, Grösse, Lizenz (Link), Version, gemessene Geschwindigkeit („≈ 38 words/s on this Mac“).
  - Knöpfe: „Change model“ (Liste aus dem Katalog, §2), „Remove model“ (gibt Speicherplatz frei, mit Bestätigung).
  - Qualitätszeile pro Aufgabe aus §6, z. B. „Lessons: full · Notes: draft quality · Ask: full“.
- **Download-Fortschritt** erscheint als Job in Activity (`08` §5.37) mit Grösse, Tempo und Restzeit. Er ist pausierbar und wird nach Abbruch, Ruhezustand oder Neustart fortgesetzt.
- **Statuszeile unten links** (`01` §2): „Built-in AI · organising 42 / 310“ bzw. wie bisher „No AI running now“.
- **Intel-Macs:** „Built-in AI“ wird nicht angeboten (zu langsam). Der Hinweis lautet: „Built-in AI needs Apple silicon. Use a subscription, Ollama or No AI.“

## 2. Modellwahl und Katalog

- **Kein Modellname aus dem Gedächtnis.** Der Bau-Chat wählt die Modelle zum Bauzeitpunkt durch Messung. Kandidaten sind aktuelle offene Instruct-Modelle, die Deutsch und Englisch gut können, JSON zuverlässig ausgeben und eine Lizenz haben, die Nutzung und Weitergabe per Download erlaubt (z. B. Apache-2.0 oder MIT; jede andere Lizenz wird in `DECISIONS.md` begründet).
- **Drei Stufen nach Arbeitsspeicher** (`sysctl hw.memsize`):

  | Mac-RAM | Modellgrösse (Richtwert) | Datei, 4-Bit-quantisiert |
  |---|---|---|
  | 8 GB | 3–4 Mrd. Parameter | ≈ 2–2,5 GB |
  | 16–24 GB | 7–9 Mrd. | ≈ 4,5–5,5 GB |
  | ≥ 32 GB | 12–15 Mrd. | ≈ 8–9 GB |

  Ein Modell bedient `tier_extract` und `tier_light` zugleich (wie Ollama bis 16 GB in `05` §2.4). Der Mensch kann eine Stufe tiefer wählen, aber nie eine höhere, als sein RAM nach §5 trägt.
- **Katalog** `crates/cortex-core/assets/models/builtin_catalog.json`: pro Eintrag Name, Version, Lizenz und Lizenz-URL, Datei-URL (fest auf eine Revision gepinnt), SHA-256, Grösse, Kontextlänge, Mindest-RAM, Sprachen sowie Messwerte aus §6. Der Katalog kommt mit App-Updates und wird nicht live aus dem Netz geladen.
- **Format und Laufzeit:** GGUF mit llama.cpp (Metal) ist der Standard. MLX darf als Alternative gemessen werden. Entschieden wird nach Tempo, RAM und JSON-Treue auf den Referenzgeräten, festgehalten in `DECISIONS.md`.

## 3. Download

- Er läuft nur nach einem Klick des Menschen auf „Download now“ oder „Change model“. Er steht in „What can leave this Mac“ (`06`) als Zeile „Model download“ mit Ziel-Host und letzter Nutzung. Es gibt nie einen Hintergrund-Download und kein automatisches Update des Modells.
- Er wird vom Dienst ausgeführt (nicht vom Modell-Prozess): HTTP-Range-fähig und fortsetzbar. Zuerst wird in `models/<name>.part` geschrieben, dann wird die SHA-256 geprüft, erst danach wird die Datei umbenannt. Stimmt der Hash nicht, wird die Datei gelöscht und gemeldet.
- Ablage in `<home>/models/` über `paths.rs`; in der Entwicklung `.dev-home/models/`. Das v1-Verzeichnis wird nie angefasst. Die Modelldatei ist nicht verschlüsselt, denn sie enthält nichts vom Menschen. Sie ist von Time Machine ausgeschlossen (`NSURLIsExcludedFromBackupKey`).
- Vor dem Download wird freier Plattenplatz geprüft (Modellgrösse + 1 GB). Reicht er nicht, erscheint „Not enough disk space ({free} free, {need} needed)“.

## 4. Laufzeit: der Hilfsprozess `cortex-llm`

- Ein eigener kleiner Rust-Prozess `cortex-llm` (llama.cpp über eine gepflegte Rust-Anbindung, Metal an). Er wird im App-Bundle mitgeliefert und vom Dienst **bei Bedarf** gestartet.
- Er spricht nur über einen **Unix-Socket** mit dem Dienst (gleiches Muster wie die `cortex mcp`-Brücke). Er öffnet keinen TCP-Port und macht selbst keine Netzwerk-Aufrufe. Unter macOS läuft er mit einem Sandbox-Profil ohne Netzwerkrecht.
- Im Dienst ist er ein neuer Provider `BuiltinProvider` neben `Ollama` in `crates/cortex-core/src/llm/` (Datei `builtin.rs`). Er implementiert dieselbe Provider-Schnittstelle:
  - JSON-Ausgabe über eine Grammatik, die aus dem JSON-Schema erzeugt wird. So kann das Modell kein ungültiges JSON schreiben.
  - `count_tokens` mit dem echten Tokenizer des Modells.
  - Streaming für Ask (`05` §19).
  - `temperature 0` für alle Gedächtnis-Schritte.
- Parallelität 1, Kontext 8192 Tokens (grosse Stufe 16384). Die Fenstergrössen aus `05` §2.2 für „Lokal“ gelten unverändert.
- **Lebenszyklus:** Start beim ersten Request eines Jobs. Ende 60 s nach dem letzten Request (wie das Embedding-Modell in `20`). Ende sofort bei Speicherdruck `warn` oder höher, beim Beenden der App oder bei Sperre im Strict-Modus. Bei Absturz gibt es einen neuen Versuch mit Wartezeit (1 s, 5 s, 30 s); danach fällt der Schritt auf No AI zurück und erscheint in Activity als Fehler mit „Retry“.

## 5. RAM (Spec 20 gilt)

- Neue Zeile in der Budget-Tabelle von `20` §2: **„Eingebaute KI arbeitet: + Modelldatei + ≤ 350 MB (Kontext-Cache und Puffer), 60 s nach Job-Ende zurück auf den Ruhewert.“** Ohne laufenden Job belegt die eingebaute KI **0 MB**, weil kein Prozess läuft.
- Die Modelldatei wird per `mmap` geladen, damit macOS sie unter Druck verwerfen kann, statt zu swappen. Mit Metal wird ohne Kopie auf die GPU gemappt, wo die Laufzeit das kann.
- **Vor dem Laden** prüft der Dienst den freien Speicher (`host_statistics64`: frei + entfernbar). Nötig sind Modellgrösse + 1,5 GB. Fehlt das, wartet der Job mit Status „Waiting for memory“ und versucht es alle 2 min wieder. Er lädt nie bei Druck `warn` oder `critical`.
- Wenn der Mensch das CORTEX-Fenster nutzt, während die KI arbeitet, muss das Fenster flüssig bleiben (60 fps im Gehirn in Ruhe, gemessen). Sonst wird die KI gedrosselt (Pause zwischen Requests), bis das gilt.
- `ramcheck` bekommt das Szenario `builtin_job`: Spitze ≤ Modelldatei + 350 MB über dem Ruhewert; 70 s nach Ende wieder auf dem Ruhewert und kein `cortex-llm`-Prozess mehr.

## 6. Qualität: messen statt hoffen

- Eval-Satz unter `crates/cortex-core/tests/eval/builtin/`. Pro Aufgabe gibt es feste Fälle aus der Demo-Akte mit erwarteter Ausgabe:
  - Klassifizieren 200 Fälle;
  - Entitäten und Fakten 120;
  - Lessons aus Korrekturen 80;
  - Preferences und Decisions 60;
  - Notes 30 (Bewertung durch einen Kritiker);
  - Ask mit Zitaten 40.
- Das Referenzmodell ist das aktuelle `tier_extract` des API-Modus. Gemessen werden F1, JSON-Gültigkeit, Zitat-Treue (`05` §3.3) und Laufzeit.
- **Schwelle pro Aufgabe:** Die eingebaute KI muss ≥ 85 % des F1-Werts der Referenz erreichen, JSON-Gültigkeit ≥ 99 % und Zitat-Treue 100 %. Die Zitat-Prüfung im Code verwirft erfundene Belege ohnehin.
  - Erreicht eine Stufe die Schwelle bei einer Aufgabe nicht, nimmt CORTEX dort den No-AI-Weg aus `05` §2.2. Settings zeigt dann „{Task}: No-AI method (built-in model not good enough yet)“.
  - Notes dürfen mit „draft quality“ laufen, wenn der Kritiker ≥ 6/10 gibt. Sie tragen dann die Markierung „Draft by built-in AI“ und eine Schaltfläche „Rewrite with {Anbieter}“, falls ein API-Zugang da ist.
- Die Messwerte stehen im Katalog (§2) und in `docs/BUILTIN_AI.md`. Die Website und die App behaupten nichts, was nicht gemessen ist.

## 7. Datenschutz und Sicherheit

- Das Versand-Gate aus `05` §2.5 läuft mit Ziel `local`, Pseudonymisierung standardmässig aus (wie Ollama). Versiegelte Kategorien mit „on-device only, no model“ bleiben auch für die eingebaute KI gesperrt.
- `cortex-llm` bekommt nur den fertigen Prompt über den Socket, nie Datenbankzugriff oder Dateipfade der Akte.
- Keine Protokolle mit Prompt- oder Antworttext, weder vom Hilfsprozess noch von der Laufzeit (Logging der Bibliothek abgeschaltet). Ein Test durchsucht die Logs auf Marker-Wörter.
- Der Hilfsprozess wird mit der App signiert und notarisiert (`07`). Der Dienst prüft vor dem Start die Signatur des Binarys.

## 8. Einstellungen und Schema

Settings-Schlüssel (keine neue Tabelle):

- `memory.local_engine` (`builtin|ollama`, Standard `builtin`)
- `memory.builtin.model` (Katalog-Name)
- `memory.builtin.tier` (`small|medium|large`, Standard nach RAM)
- `memory.builtin.quality` (Messwerte pro Aufgabe, JSON)
- `memory.local_bench` (wie bisher)

Das Konto in `ai_accounts` bekommt `billing = free_local` und `provider_kind = builtin`; der CHECK-Constraint wird per Migration erweitert (nächste freie Nummer). Neue Dateien:

- `crates/cortex-llm/` (Hilfsprozess)
- `crates/cortex-core/src/llm/builtin.rs`
- `crates/cortex-core/src/models.rs` (Katalog, Download, Prüfung)
- `crates/cortex-core/assets/models/builtin_catalog.json`
- `docs/BUILTIN_AI.md`

## 9. Später (nicht jetzt bauen)

Ein Feinschliff (LoRA) des gewählten Modells auf CORTEX-Aufgaben. Er beginnt erst, wenn es genug freigegebene, echte Beispiele gibt, und nur mit ausdrücklicher Zustimmung des Menschen pro Datensatz. Bis dahin wird nichts aus Akten zum Trainieren verwendet.

## 10. Abnahmetests

1. **Frischer Apple-Silicon-Mac ohne Abo:**
   - Onboarding empfiehlt „Built-in AI“.
   - Der Download läuft mit Fortschritt, lässt sich unterbrechen und fortsetzen, und die SHA-256 wird geprüft.
   - Danach organisiert CORTEX die Demo-Akte ohne Internet. Im Test wird das Netzwerk nach dem Download abgeschaltet.
2. **Kein Download ohne Klick:** Ohne Zustimmung findet kein einziger Netzwerk-Request zum Modell-Host statt (Netzwerk-Mitschnitt). Ein falscher Hash führt zu Löschen und Meldung.
3. **Kein Netz für `cortex-llm`:** Der Prozess öffnet keinen Socket ausser dem Unix-Socket (`lsof` im Test), und ein Netzwerkversuch scheitert an der Sandbox.
4. **Space-Regeln:** `local_only` läuft über die eingebaute KI, `none` nicht. Bei gemischten Spaces gilt der strengste Modus (Test analog `05` Test 2).
5. **JSON:** 1.000 Gedächtnis-Aufrufe ergeben 0 ungültige JSON-Ausgaben (Grammatik).
6. **Qualität:** Der Eval-Satz läuft im Gate. Werte und Schwellen stehen in `docs/BUILTIN_AI.md`, und Aufgaben unter der Schwelle nehmen nachweislich den No-AI-Weg mit UI-Hinweis.
7. **RAM ohne Job:** Ohne Job läuft kein `cortex-llm`. Das Hintergrund-Budget von 45 MB aus `20` bleibt.
8. **RAM mit Job:** Szenario `builtin_job` hält Modelldatei + 350 MB. 70 s nach Ende ist der Prozess weg und der Ruhewert erreicht.
9. **Speicherdruck:** Bei simuliertem `warn` beendet sich `cortex-llm` in ≤ 2 s. Bei zu wenig freiem RAM wartet der Job mit „Waiting for memory“.
10. **Fenster bleibt flüssig:** Während ein Job läuft, hält das Gehirn in Ruhe 60 fps auf dem M1 8 GB. Sonst greift die Drosselung messbar.
11. **Akku und CPU:** Unter 30 % Akku ohne Netzteil oder bei fremder CPU-Last über 70 % pausiert der Job (wie `05` §2.4).
12. **Keine Texte in Logs:** Marker-Wörter aus den Prompts tauchen in keinem Log, Crash-Bericht oder Temp-File auf.
13. **Intel:** „Built-in AI“ wird nicht angeboten, mit dem Hinweis aus §1.
14. **Ollama bleibt:** Mit `local_engine = ollama` verhält sich alles wie vorher, und alle bestehenden Ollama-Tests sind grün.
15. **Modell entfernen** gibt den Platz frei. Danach läuft CORTEX im No-AI-Weg weiter, bis wieder ein Modell da ist.
16. **Lizenz:** Settings → About → Licenses zeigt Modell- und Laufzeit-Lizenz mit dem nötigen Hinweis.
