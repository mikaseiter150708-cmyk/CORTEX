# 25 – Carry over (Gespräch zu einer anderen KI mitnehmen)

> Nachtrag aus der Ideen-Prüfung vom 2026-12-04. Die Idee „KI-Wechsel ohne Neuanfang“ fiel in ihrer Originalform durch (Konzept-Fit 7 und 6). In **dieser** umgebauten Form gaben beide Fable-Kritiker 8/10.
> Ergänzt `05` §1.2/§1.4 (Trigger, Abgleich), §18.1/§18.8/§18.9/§18.11 (Recall), `07` §2.9/§2.10 (Resources, Prompts), §4.3 (CLI), `04` §7.2 (Passagen-Autorschaft), §15.30 (Chrome-Erweiterung), `08` (Kontextmenü, Talk-to-it) und `02` §9 (Launcher). Es ist **kein eigenes Feature**, sondern ein neuer Recall-Modus.

## 0. Idee in einem Satz

Wer ein Gespräch mit einer KI in einer anderen weiterführen will (typisch: die eine ist am Limit), wählt dieses Gespräch in CORTEX und bekommt einen belegten Kontext-Block. Den holt sich eine MCP-KI selbst; für andere KIs wird er nach Vorschau per Klick kopiert. Eine KI fasst dabei nichts zusammen, jede Zeile hat eine Quelle.

## 1. Was ausdrücklich **nicht** gebaut wird

- kein KI-Zusammenfasser im Pfad (die Regel „kein LLM im Recall-Pfad“ aus `05` §18.1 gilt);
- kein Abschnitt GOAL, weil es dafür kein Objekt in der Akte gibt und nichts erfunden wird;
- kein automatisches Einfügen, keine Accessibility-Rechte, keine Tab-Erkennung, kein Raten des „aktuellen Gesprächs“;
- kein Roh-Transkript der fremden KI, keine Maschinen-Antwort als „Entscheidung“;
- keine Resource `…/latest`.

## 2. Schnittstelle

- **`05` §18.1:**
  - `RecallMode::CarryOver` als Unit-Variante (der Enum in `crates/cortex-core/src/recall/mod.rs` bleibt `Copy`), dazu ein neues Feld `RecallRequest.source_conversation: Option<String>` (eine `conv_`-ID).
  - Eine leere Query ist in diesem Modus erlaubt (anzupassen in `check()`, heute nur für `Brief`). Standardbudget 2.500 Tokens.
  - Die Pflichtanteil-Weiche wird angepasst.
- **`05` §18.11:** `source_conversation` gehört in den Cache-Schlüssel.
- **`recall_log`:** `mode = 'carry_over'`, `tool = 'carry_over'`. `surface` bleibt wie es ist (`mcp|api|cli|hook|proxy|app|plugin`), es gibt keinen neuen Wert.
- **`07` §2.10:** neuer Prompt `continue_from(conversation)`. **`07` §2.9:** neue Resource `cortex://carry/{conv}`.
- **`07` §4.3:** CLI `cortex carry <conv> [--copy]`. REST über das bestehende `POST /api/tools/recall`.
- Die Rechte gelten wie bei jedem Recall: Sichtbarkeits-Maske (`05` §18.4), Pseudonyme bei `remote` (§18.8), zweiter Prüfschritt (`07` §2.4) und die Freigabe-Regeln aus Spec 23.

## 3. Inhalt des Blocks

Format wie `05` §18.9 (`<cortex_memory source="carry_over" …>`), mit drei Abschnitten, die es **nur in diesem Modus** gibt, vor den bekannten:

| Abschnitt | Inhalt |
|---|---|
| `FROM` | Quelle (z. B. ChatGPT, Claude Code), Titel des Gesprächs, Zeit der letzten Nachricht |
| `LAST WORDS` | wörtlich, **nur Records mit `author = human`**: die erste Nachricht des Menschen plus die letzten N (Standard 4), gekürzt auf das Budget, jede mit Ref |
| `OPEN` | Directions mit Status `open` aus diesem Gespräch oder Projekt |

Danach folgen die bekannten Abschnitte DECISIONS, DEAD ENDS, LESSONS, PREFERENCES und CONTEXT, gefiltert auf das Gespräch und sein Projekt, wie im Brief. Jede Zeile trägt einen Ref.

Ruht das Gespräch noch nicht (`conversations.resting = 0`, also keine 10 Minuten Ruhe und kein SessionEnd, `05` §1.2), steht oben die Zeile `not yet processed – the last part is quoted, not summarised`.

## 4. Auffrischen („Refresh first“)

- Ein eigener, freiwilliger Schritt im Vorschau-Blatt.
- Er startet für dieses Gespräch J1 → J5/J6/J7/J8 mit Priorität 1, auch wenn es noch nicht ruht, im KI-Modus seines Space. Vorher kommt der Voranschlag mit Bestätigung (`02` §2.2) und danach der Abgleich nach `05` §1.4, damit eine spätere Verarbeitung keine Dubletten erzeugt.
- Ist die Quelle eine MCP-KI, schlägt CORTEX stattdessen `wrap_up_session` in der Quelle vor (kostenlos, die Quelle schreibt selbst).

## 5. Auslösen und Ziel

- **Wahl des Gesprächs:** immer ausdrücklich. Die Vorschlagsliste zeigt die 5 Gespräche mit dem jüngsten `human`-Record, ohne Sub-Agenten-Gespräche und ohne `not_mine`. Es wird nie automatisch gewählt.
- **Phase 4:** Prompt, Resource, CLI, Kontextmenü „Carry over…“ an einem Gespräch (Liste, Lebenslinie, Detail), Talk-to-it („carry this over to Claude“).
- **Phase 8:** Launcher `> carry over` (`02` §9).
- **MCP-Ziel:** Die Ziel-KI holt sich `cortex://carry/{conv}` oder nutzt `continue_from`. Es gelten deren Space-Rechte und Lokalität.
- **Ziel ohne MCP** (ChatGPT, Gemini im Browser): Vorschau-Blatt, Pflicht. Es zeigt **genau** den Text, der kopiert wird. „Copy“ nur per Klick, als verborgener Pasteboard-Typ (`org.nspasteboard.ConcealedType`), damit Zwischenablage-Manager ihn nicht speichern.
  - Die Einstellung „Carry over: allow copy“ ist **standardmässig aus**. Beim ersten Klick erscheint eine kurze Erklärung mit Einschalten.
  - Der Block wird für Kopie-Ziele **immer als `Remote`** gebaut, also mit Pseudonymen, ohne `local_only`, ohne versiegelte Kategorien und ohne `not_mine`, ausser das Ziel ist ausdrücklich als lokal bestätigt.
- **Nach Phase 7:** Knopf „Insert“ im Panel der Chrome-Erweiterung (Ausbaustufe `/api/ext/memory`). Auch dort gibt es vorher eine Vorschau.

## 6. Echo-Regel (wichtig)

Ein eingefügter Block kommt über Exporte, die Erweiterung oder Watcher wieder in die Akte, als Teil einer Nachricht des Menschen. Damit er sich nicht selbst bestätigt:

- **Neue Regel in `04` §7.2** (`authorship_spans`) für **alle** Importer und die Erweiterung, nicht nur den Proxy: Ein `<cortex_memory …>`-Block innerhalb einer User-Nachricht ist ein Span `author = machine`, Grund `cortex_memory_echo`, mit `meta.recall_id`, falls erkennbar.
- Solche Spans sind von allen Ableitungen ausgeschlossen: Lessons, Preferences, Decisions, Facts, Directions und Bestätigungen.

## 7. Aussehen

- Das Vorschau-Blatt ist schwarz mit 1-px-Linien, Versal-Labels in Mono (`FROM`, `LAST WORDS`, `OPEN` …), die Refs als Chips. Unten: „Refresh first“ (Ghost), „Copy“ (Primary, nur wenn erlaubt), „Cancel“.
- Im Gehirn (nur bei offenem Fenster, ab Phase 7) läuft ein kurzer Signalzug vom Ast der Quelle über die zitierten Knoten zum Ast des Ziels. Er nutzt das bestehende „KI denkt“-Leuchten (`09` §9.7), es gibt keine neue Engine-Schicht.

## 8. Website

Der Satz zu ChatGPT und Gemini wird ehrlich ergänzt, sobald Carry over gebaut ist: „…through MCP, hooks, a local proxy – or one paste.“ Vorher wird nichts versprochen.

## 9. Phasen

- **Phase 4** (läuft): Modus, Felder, Prompt, Resource, CLI, Kontextmenü, Talk-to-it, Vorschau-Blatt, Copy-Einstellung, Echo-Regel.
- **Phase 7:** Chrome-Erweiterung als Quelle, Signalzug im Gehirn.
- **Phase 8:** Launcher-Befehl.
- **Nach Phase 7:** „Insert“ im Erweiterungs-Panel.

## 10. Abnahmetests

1. Carry over eines Gesprächs aus einem `local_only`-Space an ein Cloud-Ziel ergibt einen leeren Block mit `hidden`.
2. Ein nicht ruhendes Gespräch zeigt die Marke `not yet processed` und macht 0 LLM-Aufrufe (Mock zählt).
3. „Refresh first“ legt genau J1/J5/J6/J7/J8 an. Eine spätere normale Verarbeitung erzeugt keine Dubletten.
4. Ein eingefügter Block, der über ein Erweiterungs-Fixture und einen ChatGPT-Export zurückkommt, erzeugt 0 neue Lessons, Decisions, Preferences und Facts.
5. Sub-Agenten-Gespräche und `not_mine` fehlen in der Vorschlagsliste.
6. Der Text im Vorschau-Blatt ist byte-gleich mit dem Eintrag in `recall_log` und mit dem kopierten Text.
7. Copy ist ohne eingeschaltete Einstellung nicht möglich. Kopiert wird als verborgener Pasteboard-Typ.
8. p95 < 300 ms (ohne Refresh).
9. Jede Zeile trägt einen Ref. `LAST WORDS` enthält nur `human`-Records.
10. Vertragstests für Prompt `continue_from` und Resource `cortex://carry/{conv}` sowie `as_str`-Tests sind grün.
11. Ein Agent ohne Freigabe (Spec 23) bekommt über CLI oder MCP keinen Block.
12. RAM-Budgets aus Spec 20 unverändert.
