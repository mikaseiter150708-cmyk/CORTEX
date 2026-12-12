# 12 – Pulse: Live-Dashboard der KI-Nutzung

> Nachtrag nach einer weiteren Referenz. Neue Ansicht **Pulse**: ein dichtes, lebendes Instrumenten-Dashboard, das zeigt, wie der Mensch und seine KI-Agenten arbeiten – Tokens, Kosten, Energie, Wasser, Gedächtnis-Wirkung – im CORTEX-Look. Gehört in Phase 5 (Ansicht + Kacheln) und Phase 6 (Energie/Wasser, Effekt-Hero). Design-Tokens und Komponenten aus `08_design_bildschirme.md`, Partikel-Engine aus `09_visualisierung_animation.md`, Daten aus `03_datenmodell.md` (`ai_usage`, `recall_log`, `tool_calls`, `jobs`).

## 1. Platz in der App

- Navigation: eigener Eintrag **Pulse** in der Sidebar zwischen *Numbers* und *Timeline* (Kürzel `⌘5`). Zusätzlich als Vollbild-Modus „Wall“ (`⇧⌘P`) für einen zweiten Bildschirm.
- Aufbau von oben nach unten:
  1. **Hero-Band** (oberes Drittel): eine grosse Partikel-Szene, die den aktuellen Zustand zeigt (siehe §4).
  2. **Kachel-Raster** (Rest): 12-Spalten-Raster, Kacheln 1×1, 2×1, 2×2 Rastereinheiten, 1-px-Linien als Trenner, kein Abstand zwischen Kacheln (wie ein Instrumentenpult).
  3. **Ticker** unten: Mono-Zeile mit den letzten Ereignissen („16:58:12 · Claude Code · recall · 214 entries · 182 ms“).

## 2. Kacheln (alle mit Versal-Titel oben links in Mono, z. B. `TOKENS_TODAY`)

| Kachel | Inhalt | Darstellung |
|---|---|---|
| `TOKENS_TODAY` | Ein-/Ausgabe-Tokens heute, je Anbieter | grosse Zahl + Sparkline 24 h |
| `SPEND_MONTH` | Ausgaben im Monat in CHF/USD, Budget-Grenze | grosse Zahl wie „$42.88“ (Split-Flap bei Änderung) + dünner Balken bis zur Grenze |
| `SPEND_BY_AGENT` | Kosten je Agent (Claude Code, Desktop, Proxy-Apps, CORTEX selbst) | Liste mit Mono-Zahlen rechtsbündig |
| `CONTEXT_SAVED` | Tokens, die durch Recall statt Neu-Erklären gespart wurden (Schätzung: Länge der eingespielten Kontexte vs. typische Wiederholungs-Erklärung) | grosse Zahl + Hinweis „estimate“ |
| `MISTAKES_AVOIDED` | Lesson-Replay-Rate und heute eingespielte Lessons | Donut in % (wie „85 %“) |
| `RECALL_LATENCY` | p50/p95 der Recall-Zeit | Histogramm-Balken |
| `CACHE_HIT` | Prompt-/LLM-Cache-Trefferquote | Donut |
| `INGEST_RATE` | Records pro Minute, Live | Balken der letzten 60 Minuten |
| `ACTIVITY_HEATMAP` | Aktivität Stunde × Wochentag | Punkt-Matrix (Dot-Matrix), Helligkeit = Menge, Palettenfarbe |
| `SESSIONS_LIVE` | laufende Agenten-Sitzungen mit Dauer | Mono-Liste mit blinkendem Statuspunkt |
| `TOOLS_TOP` | meistgenutzte MCP-Tools heute | horizontale Balken |
| `MODELS` | Anteil der Modelle | gestapelter Balken |
| `ENERGY_EST` | geschätzte Energie der KI-Nutzung (Wh) heute/Monat | grosse Zahl + „≈ X Smartphone-Ladungen“ |
| `WATER_EST` | geschätzter Wasserverbrauch der Rechenzentren (ml/l) | grosse Zahl + Vergleich („≈ X Gläser“) |
| `CO2_EST` | geschätzte CO₂-Äquivalente | grosse Zahl |
| `LEDGER` | Einträge heute, Blockstatus, letzter Zeitstempel | Mono + Siegel-Symbol |
| `MEMORY_GROWTH` | Notes/Lessons/Facts über 30 Tage | Flächen-Sparkline |
| `BRAIN_HEALTH` | Abdeckung Tags %, Review %, offene Inbox | drei kleine Balken |

Jede Kachel: Klick öffnet die Detailansicht (z. B. Recall Log, Settings → Budget); Hover zeigt Quelle und Berechnung der Zahl.

## 3. Energie, Wasser, CO₂ – nur ehrliche Schätzungen

- Berechnung pro Anfrage: `energy_wh = tokens_total / 1000 × factor_wh_per_1k_tokens[model_class]`; Wasser und CO₂ analog mit `factor_ml_per_wh` und `factor_g_co2_per_wh`.
- Alle Faktoren liegen in `pricing_energy.json` mit **Quellenangabe und Datum** je Wert (z. B. veröffentlichte Hersteller-Messungen pro Anfrage, IEA-Berichte). Keine Zahl ohne Quelle. Fehlt eine belastbare Quelle für eine Modellklasse, zeigt die Kachel „no reliable estimate“ statt einer erfundenen Zahl.
- Überall sichtbar als **„≈ estimate“** gekennzeichnet; Klick zeigt Formel, Faktoren und Quellen.
- Lokale Modelle (Ollama): Energie aus gemessener Laufzeit × Leistungsaufnahme (macOS `powermetrics` nur mit Erlaubnis, sonst Standardwert je Chip), Wasser = 0.
- Vergleichswerte (Smartphone-Ladung ≈ 15 Wh, Glas Wasser = 250 ml) ebenfalls in der Datei, mit Quelle.

## 4. Hero-Band: Partikel-Szenen (umschaltbar, Standard „Auto“)

Alle Szenen nutzen die GPU-Partikel aus `09_visualisierung_animation.md`, reagieren live auf die Daten und folgen Motion Full/Calm/Off.

| Szene | Aussehen | Datenbindung |
|---|---|---|
| **Core** | ein Torus/Ring aus tausenden Punkten um einen weich glühenden Kern (Palettenfarbe, z. B. Pink/Magenta) | Kern-Helligkeit = Tokens pro Minute; Ringdichte = laufende Sitzungen; bei Recall schiessen Punkte vom Ring in den Kern |
| **Flow** | breite, geschwungene Bänder aus Partikeln, die diagonal fliessen (Zebra-Streifen) | Fliessgeschwindigkeit = Ingest-Rate; Bandbreite = Speicherwachstum |
| **Beams** | senkrechte, leuchtende Lichtstrahlen mit weichem Glow, die auf- und abschwellen | ein Strahl pro aktivem Agent, Höhe = dessen Tokens der letzten 5 Minuten |
| **Terrain** | 3D-Punktraster-Landschaft (Wireframe aus Punkten), langsamer Kameraflug, Boxed Labels an Gipfeln | Höhe = Aktivität pro Tag der letzten 90 Tage (x = Tag, y = Space), Gipfel beschriftet mit dem Hauptthema |
| **Burst** | Sternförmiger Lichtausbruch in der Mitte, kurz | wird ausgelöst bei einem Ereignis (neue Lesson, Block gestempelt, Budget erreicht) |
| **Clock** | grosses, fein gezeichnetes Zifferblatt mit Text in Versalien in der Mitte | Zeiger = jetzt; Bogen zeigt heutige Aktivität |

„Auto“ wechselt alle 45 s mit dem Morph-System zwischen Core, Flow, Beams und Terrain; Burst überlagert bei Ereignissen.

## 5. Look

- Gleiche Tokens wie die App; Kacheln besonders dicht: Titel 9 px Mono Versalien, Zahlen in JetBrains Mono, grosse Zahlen 28–40 px tabular.
- Dot-Matrix-Kacheln: Zellen als kleine quadratische Punkte (3×3 px, 1 px Abstand), Helligkeit in 6 Stufen der Palettenfarbe.
- Neue Werte erscheinen mit Split-Flap oder Text-Scramble; Sparklines zeichnen sich nach rechts weiter.
- Wall-Modus: Cursor nach 3 s ausgeblendet, Bildschirm bleibt wach (nur solange Pulse offen ist).

## 6. Datenquellen und Speicher

- Alles kommt aus vorhandenen Tabellen: `ai_usage` (Tokens, Kosten, Modell, Agent), `recall_log` / `recall_items` (Latenz, eingespielte Lessons), `tool_calls`, `jobs` (Ingest), `ledger_entries` / `blocks`, `eval_runs` (Lesson-Replay).
- Neu: Aggregat-Tabelle für schnelle Kacheln (minütlich gefüllt, 13 Monate behalten):

```sql
CREATE TABLE pulse_minutely (
  minute TEXT PRIMARY KEY,            -- UTC, 'YYYY-MM-DDTHH:MM'
  tokens_in INTEGER NOT NULL DEFAULT 0,
  tokens_out INTEGER NOT NULL DEFAULT 0,
  cost_minor INTEGER NOT NULL DEFAULT 0,
  energy_mwh INTEGER NOT NULL DEFAULT 0,
  water_ul INTEGER NOT NULL DEFAULT 0,
  co2_mg INTEGER NOT NULL DEFAULT 0,
  recalls INTEGER NOT NULL DEFAULT 0,
  recall_p95_ms INTEGER,
  records_ingested INTEGER NOT NULL DEFAULT 0,
  sessions_live INTEGER NOT NULL DEFAULT 0
);
```

- Proxy- und MCP-Aufrufe liefern Token-Zahlen aus den Antworten der Anbieter (usage-Felder); fehlen sie, wird mit einem Tokenizer geschätzt und als „estimated“ markiert.
- Pulse sendet nichts nach draussen; es ist reine Anzeige lokaler Daten.

## 7. CLI und MCP

- `cortex pulse` → Text-Übersicht der Kacheln; `cortex pulse --json`.
- MCP-Tool `usage_summary(period)` → Tokens, Kosten, Schätzungen mit Quellenhinweis.

## Tests & Abnahme

1. Pulse öffnet in < 400 ms mit 13 Monaten Daten (1 Mio Records, Demo-Akte).
2. Hero-Szenen halten 60 fps auf M1 bei gleichzeitig 18 aktiven Kacheln.
3. `SPEND_MONTH` stimmt auf den Rappen/Cent mit der Summe aus `ai_usage` überein.
4. Kostenänderung löst Split-Flap aus; bei Motion Off nur Überblendung.
5. Jede Energie-/Wasser-/CO₂-Zahl trägt „≈ estimate“; Klick zeigt Formel, Faktoren und Quellen.
6. Faktor ohne Quelle in `pricing_energy.json` → Kachel zeigt „no reliable estimate“, kein Zahlenwert.
7. Lokales Modell: Wasser = 0, Energie aus Laufzeit.
8. `ACTIVITY_HEATMAP` stimmt mit SQL-Referenzabfrage (Stunde × Wochentag) überein.
9. `MISTAKES_AVOIDED` zeigt den Wert des letzten `eval_runs`-Laufs, mit Datum im Tooltip.
10. `CONTEXT_SAVED` ist als Schätzung markiert und erklärt die Berechnung.
11. Neue Lesson → Burst-Szene + Ticker-Zeile innerhalb 1 s.
12. Block gestempelt → Burst + `LEDGER`-Kachel aktualisiert.
13. Budget-Grenze erreicht → `SPEND_MONTH`-Balken voll, Statuszeile erklärt Pause.
14. Wall-Modus: Cursor nach 3 s weg, Esc beendet, Bildschirm schläft nach Verlassen wieder normal.
15. Auto-Szenenwechsel alle 45 s mit Morph, nie leerer Frame.
16. Terrain-Gipfel-Labels entsprechen dem häufigsten Space des Tages.
17. Netzwerk-Mitschnitt während Pulse offen: keine Verbindung nach draussen.
18. `cortex pulse --json` liefert dieselben Zahlen wie die Kacheln.
19. MCP `usage_summary` liefert Quellenhinweise zu allen Schätzungen.
20. VoiceOver liest jede Kachel als Titel + Wert + „estimate“, wo zutreffend.
