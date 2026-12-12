# 24 – Prüfdatum für Hypothesen

> Nachtrag aus der Ideen-Prüfung vom 2026-12-04. Die Idee „Vorhersage-Buch“ fiel in ihrer Originalform durch (Konzept-Fit 6 und 5). In **dieser** umgebauten Form gaben beide Fable-Kritiker 8/10.
> Ergänzt `03` §11.10 (Directions), `05` (Directions-Extraktion, J9), `06` §5.7 (was ein Proof beweist), `08` §5.11 (Directions & Dead Ends) und `09` §6.17. Kein eigenes Kapitel, kein eigener Bildschirm, keine eigene Animation.

## 0. Idee in einem Satz

Eine Hypothese („Ich glaube, X passiert bis Juni“) kann ein **Prüfdatum** und ein **Kriterium** bekommen. Ihr Text wird mit dem normalen Siegel datiert. Am Stichtag fragt CORTEX nach, und der Mensch hält das Ergebnis fest. So entstehen ehrliche Zählungen und, wo die Hypothese nicht hielt, wertvolle Dead Ends mit Grund.

## 1. Was ausdrücklich **nicht** gebaut wird

- kein „Vorhersage-Buch“, kein eigener Bildschirm, keine eigene ANSWER, keine neue Signatur-Animation;
- kein Score, kein Brier-Wert, keine Kalibrierkurve, keine Prozent-Trefferquote. Grund: kleine Zahlen wären Scheingenauigkeit (Regel „keine erfundenen Zahlen“), und `01` §1.6 schliesst „Bewertung der Person“, Punkte und Streaks aus;
- keine Ranglisten, keine Wetten, kein Vergleich mit anderen;
- keine Änderung am versiegelten Format `CXE2`, an den Testvektoren (`06` §1.12) oder am Proof-Schema;
- keine Zählerkette für geteilte Nachweise;
- die Zählung geht **nie** an KIs (kein Recall, keine Note „About you“), nie in Publish, Proof oder Marktplatz.

## 2. Festlegen (versiegelt ohne Formatänderung)

- Die Festlegung ist ein **gewöhnlicher Record**: `op = add`, `author = human`, `payload_type = record`, `kind = idea`, `source_kind = manual`.
- Der Text hat feste Zeilen (die letzte ist optional):

  ```
  Prediction: <Aussage>
  Holds if: <Kriterium, ein Satz>
  Check by: YYYY-MM-DD
  Probability: NN %
  ```

- Er wird wie jeder Record im Tagesblock versiegelt. Damit ist bewiesen, dass die Vorhersage spätestens an diesem Tag so formuliert war.
- Eine geänderte Einschätzung ist ein `amend` dieses Records. Die alte Fassung bleibt sichtbar. **Gezählt wird immer die zuerst versiegelte Fassung.**

## 3. Schema (neue Migration, nächste freie Nummer; abgeleitete Spalten)

```sql
ALTER TABLE directions ADD COLUMN commit_seq  INTEGER NULL;  -- seq des Festlegungs-Records
ALTER TABLE directions ADD COLUMN resolve_by  TEXT    NULL;  -- 'YYYY-MM-DD' in der Ledger-Zeitzone
ALTER TABLE directions ADD COLUMN criterion   TEXT    NULL;
ALTER TABLE directions ADD COLUMN probability REAL    NULL CHECK (probability IS NULL OR probability BETWEEN 0.01 AND 0.99);
```

- Die Werte werden **nur** aus dem versiegelten Text geparst, nie von Hand oder von einer KI gesetzt.
- Prüfungen im Code, weil SQLite `ALTER TABLE` keine Tabellen-CHECKs nachträgt: Die Spalten sind nur bei `kind = 'hypothesis'` erlaubt, und `resolve_by` und `criterion` nur zusammen mit `commit_seq`.

## 4. Wie eine Festlegung entsteht

1. **Von Hand** im Modal „Add a direction“ (`08` §5.11): neue optionale Felder `Holds if`, `Check by`, `Probability`. Beim Speichern entsteht der Record aus §2.
2. **Vorschlag:** Der bestehende Directions-Extraktor erkennt Hypothesen bereits („ich glaube, dass …“, „my guess is …“). Bei einer Hypothese mit Zeitbezug („bis Juni“, „by Q2“) legt er eine Inbox-Karte „Add a check date?“ an, vorbefüllt und editierbar. **Übernommen wird nie automatisch.**
3. **MCP** darf nur diese Inbox-Karte vorschlagen, nie selbst festlegen.
4. Später kommt der Launcher `⌥Space` dazu, sobald es ihn gibt (Phase 8).

## 5. Auflösen

- Am Stichtag (Ledger-Zeitzone) entsteht eine Inbox-Karte „Did it hold?“ mit Aussage, Kriterium und Datum der Festlegung. Antworten: `Held · Failed · Void` plus ein optionaler Satz in eigenen Worten.
- Es gelten **nur die vier bestehenden Ergebniswerte** des Envelopes (`tested · held · failed · dropped`). „Void“ wird als `dropped` gespeichert und in der Zählung als „void“ geführt. Neue Werte gibt es nicht.
- Die Auflösung ist ein normales `op = outcome` mit `refers_to_seq` (`06` §1.9).
- `failed` erzeugt zusätzlich ein Dead End (`dead_ends`) mit `direction_id` = diese Hypothese und dem Satz des Menschen als `reason` (fehlt er: „Did not hold by {date}: {criterion}“). Dead Ends gehen wie bisher über den bestehenden Kanal an die KIs (P10 „Sackgassen sind Gold“).
- **J9-Ausnahme:** Directions mit `commit_seq` bekommen **nie** ein automatisches Outcome, auch nicht ab `confidence ≥ 0.8` (`05` J9). Stattdessen kommt immer die Inbox-Frage. In die Zählung gehen nur Outcomes mit `detected_by = user`.

## 6. Anzeigen

- **`08` §5.11 Directions & Dead Ends:**
  - Filter `Due` (Stichtag in ≤ 14 Tagen oder überfällig);
  - pro festgelegter Hypothese eine Zeile `Check by {date} · Holds if …`;
  - in der Lebenslinie ein dünner 1-px-Bogen, der sich bis zum Stichtag schliesst (nur datengebunden, `09` Leitsatz 2).
- **Zählung** ganz oben im Filter `Due`, immer mit Grundgesamtheit: `12 checked · 7 held · 3 failed · 2 void · 9 open`. Eine Zahl ohne Grundgesamtheit ist ein Fehler.
- **`09` §6.17:** Die Antwort wird ergänzt: „{o} ideas are open. {h} came true; the oldest is from {date}. {d} are due this month.“
- Keine dauerhaften „Staub“-Partikel bei `failed`. Erlaubt sind nur kurze Funken vom Direction-Punkt zum neuen Dead-End-Punkt, wie die bestehenden Übergänge.
- **Proof einer einzelnen Vorhersage** (bestehender Proof-Export): Er trägt zusätzlich den Satz aus `06` §5.7 sinngemäss: „This proves the prediction existed by {date}. It does not prove how many other predictions exist.“

## 7. Phasen

- **Phase 5** (mit den Directions-ANSWERS): Spalten, Parser, Modal-Felder, Inbox-Vorschlag, J9-Ausnahme, Filter `Due`, Zählung, Satz in `09` §6.17.
- **Phase 9** (mit Journal/Tasks): Zeile `DUE TODAY` im Journal und macOS-Erinnerung am Stichtag. Sie gilt als vom Menschen bestellt, weil er das Datum selbst gesetzt hat.
- Nichts davon wird vorgezogen.

## 8. Abnahmetests

1. Der Festlegungs-Record besteht `cortex verify`, und alle Testvektoren aus `06` §1.12 bleiben byte-gleich.
2. Jede der vier Spalten steht wörtlich im versiegelten Text (Zitat-Test). Ein Text ohne `Check by` erzeugt keine Spalten.
3. Ein J9-Fixture mit `confidence = 0.95` gegen eine festgelegte Hypothese erzeugt **kein** automatisches Outcome, sondern eine Inbox-Frage.
4. Ein Property-Test über 500 Recalls findet nie eine Zählzeile oder Trefferquote im Recall-Text.
5. Nach einem `amend` zählt weiter die erste Fassung.
6. Die Zählung stimmt mit einer SQL-Referenzabfrage überein. Eine Anzeige ohne Grundgesamtheit lässt den Test scheitern.
7. Zwei Geräte zeigen nach dem Sync dieselbe Zählung.
8. `failed` erzeugt genau ein Dead End mit `direction_id` dieser Hypothese und dem Satz des Menschen als `reason`.
9. Der Extraktor legt nur Inbox-Karten an; ohne Klick entsteht kein Festlegungs-Record.
10. RAM-Budgets aus Spec 20 unverändert.
