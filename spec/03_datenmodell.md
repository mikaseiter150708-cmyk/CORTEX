# CORTEX – 03 Datenmodell (verbindliche Referenz)

> Diese Datei ist die **einzige verbindliche Quelle** für alles, was in der Datenbank steht: Tabellen, Spalten, Typen, Constraints, Indizes, Trigger, IDs, Zeiten, Hashes, Migrationen, Backup- und Export-Formate. Grundlage ist §3 von `../CORTEX_Prompt.md`; alle dort genannten Tabellen und Spalten sind hier enthalten (teils um Spalten ergänzt, nie umbenannt, Ausnahmen in §0.4 begründet). Andere Spec-Dateien verwenden genau diese Namen. Wo eine andere Datei eine Spalte braucht, die hier fehlt, wird sie zuerst hier per Migration ergänzt.
>
> Verweise: Pipeline und Parser `04_import.md` · Ableitungen, Prompts, Recall `05_gedaechtnis_recall.md` · Kryptografie, Schlüssel, Bedrohungsmodell `06_siegel_sicherheit.md` · MCP, CLI, Proxy, Dienst `07_mcp_cli_proxy_technik.md` · Bildschirme `08_design_bildschirme.md` · Partikel und Formen `09_visualisierung_animation.md` · Superset-Funktionen und Sync-Protokoll `02_superset_funktionen.md`.

---

## 0. Geltung und Grundsätze

### 0.1 Fünf Regeln, die jede Tabelle befolgt

1. **Original und Abgeleitetes getrennt.** Die Akte besteht aus `records` (Worte), `ledger_entries` und `blocks` (Siegel). Alles andere ist abgeleitet und darf sich ändern, löschen, neu berechnen lassen. Kein Ableitungs-Job schreibt je `records.text`, `records.hash`, `records.author` oder eine Ledger-Zeile (per Trigger erzwungen, §7.3).
2. **Nur anhängen.** Eine Änderung an Worten ist ein neuer Record (`version_of`) plus Ledger-`amend`. Löschen gibt es nur als Forget (§20).
3. **Jede Ableitung hat Belege.** Jedes abgeleitete Objekt hat ≥ 1 Zeile in `provenance` oder wird nicht gespeichert (Ausnahme: vom Menschen selbst angelegte Objekte, `created_by = 'user'`).
4. **Wer war es.** Jede schreibende Zeile trägt `created_by` (`ai`, `user`, `system`, `rules`, `plugin:<name>`, `agent:<slug>`) und, wenn eine KI beteiligt war, `run_id` → `derivation_runs`.
5. **Keine stille Zeit.** Jede Zeitangabe ist UTC-Millisekunden; wo die Ortszeit zählt, liegt der Original-Offset daneben (§3).

### 0.2 Engine und Version

| Komponente | Mindestversion | Grund |
|---|---|---|
| SQLCipher | 4.6.1 (bündelt SQLite ≥ 3.46) | `STRICT`, `unixepoch('subsec')`, FTS5 `contentless_delete`, `json_valid`, UPSERT in Triggern |
| sqlite-vec | 0.1.6 | `vec0` mit `bit[N]`-Spalten und Metadaten-Spalten |
| rusqlite | Feature `bundled-sqlcipher-vendored-openssl` | eine identische Engine auf allen Macs |

Alle normalen Tabellen sind `STRICT`. Wahrheitswerte sind `INTEGER CHECK (x IN (0,1))`, Daten ohne Uhrzeit `TEXT` im Format `YYYY-MM-DD`, Hashes `BLOB` mit fester Länge, JSON `TEXT CHECK (json_valid(x))`.

### 0.3 Dateien

Alles liegt in `CORTEX_HOME` = `~/Library/Application Support/CORTEX/` (Rechte `700`, Details `07_mcp_cli_proxy_technik.md` §1.2):

| Pfad | Inhalt |
|---|---|
| `cortex.db`, `cortex.db-wal`, `cortex.db-shm` | die SQLCipher-Datenbank dieser Datei |
| `attachments/<sha[0..2]>/<sha256>.<ext>` | Anhänge (Audio, PDF, Bilder), inhaltsadressiert, je Datei verschlüsselt (`06`) |
| `vault/` | Standard-Vault, falls der Mensch keinen eigenen wählt (§22) |
| `backups/` | eigene Backups (§21) |
| `demo/demo.db` | Demo-Akte (§16 der Grundlage), **eigene Datei**, nie mit `cortex.db` gemischt |

Die Demo-Akte hat dasselbe Schema, aber einen festen, öffentlich bekannten Schlüssel (`06`), kein Ledger-Zeitstempeln und ist mit einem Klick entfernbar (Datei löschen). Die App zeigt immer nur eine der beiden Akten; im Demo-Modus trägt jede Ansicht das Label „Demo corpus“.

### 0.4 Bewusste Abweichungen von §3 der Grundlage

| Grundlage | Hier | Warum |
|---|---|---|
| eine FTS-Tabelle `fts_records` „über records.text + notes.body“ | `fts_records` (Records) + `fts_notes` (Notes) + `fts_memory` (Lessons, Preferences, Decisions, Directions, Dead Ends, Entities) | External-Content-FTS braucht genau eine Inhaltstabelle; drei Tabellen halten Snippets schnell und den Index ohne Textkopie. Die Suche fragt alle drei parallel (§19.1). |
| `embeddings(chunk_id, model, dim, vector)` | `embedding_sets` (Modell, Dimension) + `vec0`-Tabelle `vec_chunks_g<n>` (Bit-Vektor für die Grobsuche) + `chunk_vectors` (int8 zum Nachbewerten) | Bei 1 Mio Records ist exakte float32-Suche zu langsam für 300 ms (§9). Modellwechsel = neue Generation, alte bleibt bis zum Umschalten. |
| `blocks` komplett gegen UPDATE gesperrt | Spalten sind **einmal beschreibbar**, Status nur vorwärts (`open → sealed → stamped`) | Ein Block entsteht offen und wird später versiegelt und gestempelt; alles einmal Gesetzte ist danach unveränderlich (§7.4). |
| `records.created_at` | zusätzlich `claimed_at` (laut Quelle) und `sealed_at` (Kopie aus dem Ledger); `created_at = COALESCE(claimed_at, sealed_at)` | Grundlage §4 „Ehrliche Daten bei Importen“. Ansichten nutzen `created_at`, Beweise nur `sealed_at`. |
| `ledger_entries` ohne Objekt-Bezug ausser `record_id` | zusätzlich `object_type`, `object_id`, `object_version`, `actor`, `payload_json`, `forgotten_at`, `forgotten_by_seq` | Notes, Lessons aus `correct`, Outcomes und System-Ereignisse brauchen einen Inhalt im Ledger; Forget braucht eine sichtbare Markierung. |
| `agent_permissions`, `budgets`, `tag_runs`, `exclusions` (Wunschnamen) | `agent_space_permissions`, `ai_accounts`, View `tag_runs` über `derivation_runs`, `exclusion_rules` | Namen, die `04`, `05`, `07` bereits verwenden. |

---

## 1. Verbindung, Pragmas, Zugriff

### 1.1 Öffnen

Jede Verbindung führt in dieser Reihenfolge aus (Schlüsselherkunft und Rotation: `06_siegel_sicherheit.md`):

```sql
PRAGMA key = "x'<64 hex chars, 32-byte raw key>'";
PRAGMA cipher_compatibility = 4;
PRAGMA cipher_page_size = 4096;
PRAGMA kdf_iter = 256000;            -- nur relevant für Passwort-Schlüssel, raw key ignoriert KDF
SELECT count(*) FROM sqlite_schema;  -- schlägt fehl bei falschem Schlüssel -> E_DB_KEY
PRAGMA journal_mode = WAL;
PRAGMA synchronous = FULL;           -- Ledger-Einträge dürfen bei Stromausfall nicht verloren gehen
PRAGMA foreign_keys = ON;
PRAGMA secure_delete = ON;           -- Forget überschreibt freigegebene Seiten mit Nullen
PRAGMA auto_vacuum = INCREMENTAL;    -- muss vor der ersten Tabelle gesetzt sein (Migration 0001)
PRAGMA temp_store = MEMORY;
PRAGMA cache_size = -65536;          -- 64 MiB pro Verbindung
PRAGMA busy_timeout = 10000;
PRAGMA recursive_triggers = OFF;
PRAGMA wal_autocheckpoint = 2000;    -- Seiten
```

Danach wird `sqlite-vec` per `sqlite3_auto_extension` geladen (vor dem ersten Zugriff auf `vec0`) und `PRAGMA quick_check(50)` beim App-Start einmal ausgeführt (Ergebnis ≠ `ok` → Status „Database needs repair“, Wiederherstellung aus Backup anbieten, keine Schreibzugriffe).

### 1.2 Verbindungsmodell

- **Ein Schreiber.** Alle Schreibvorgänge laufen über einen einzigen Writer-Task (tokio, `spawn_blocking`) mit einer eigenen Verbindung und einer Warteschlange. Damit gibt es nie `SQLITE_BUSY` zwischen eigenen Schreibern und die Ledger-`seq` ist ohne Lücken vergebbar.
- **Mehrere Leser.** Pool von 4 Lese-Verbindungen (`r2d2`), `PRAGMA query_only = ON`.
- **Transaktionen.** Schreiber benutzt `BEGIN IMMEDIATE`. Batch-Grenzen der Importe: `04_import.md` (max. 500 Records oder 250 ms).
- **Keine SQL-Funktionen aus Rust in Triggern/Defaults.** Trigger und CHECKs benutzen nur eingebaute Funktionen, damit die DB auch mit dem `sqlcipher`-CLI (z. B. für Reparatur und Tests) öffnet. Zeitwerte setzt immer Rust (testbare Uhr `Clock`-Trait), keine `DEFAULT`-Zeitausdrücke.

### 1.3 Fehler-Codes aus Triggern

Trigger brechen mit `RAISE(ABORT, '<CODE>: <text>')` ab. Rust mappt den Präfix auf `thiserror`-Varianten:

| Code | Bedeutung |
|---|---|
| `CORTEX_LEDGER_APPEND_ONLY` | UPDATE/DELETE auf `ledger_entries` ohne Forget-Erlaubnis |
| `CORTEX_LEDGER_SEQ` | `seq` nicht genau `max+1` |
| `CORTEX_LEDGER_PREV` | `prev_hash` passt nicht zum Vorgänger |
| `CORTEX_LEDGER_TIME` | `sealed_at` kleiner als beim Vorgänger |
| `CORTEX_BLOCK_IMMUTABLE` | verbotene Änderung an `blocks` |
| `CORTEX_RECORD_IMMUTABLE` | Änderung an geschützten Record-Spalten |
| `CORTEX_FK_FORGET_ORDER` | Record soll gelöscht werden, Ledger zeigt noch darauf |

---

## 2. ID-Schema

### 2.1 Format

Jedes Objekt hat eine **öffentliche ID** `<präfix>_<ULID>`:
- ULID nach Spezifikation: 48 Bit Millisekunden-Zeit + 80 Bit Zufall, Crockford-Base32 **in Grossbuchstaben**, 26 Zeichen, monoton innerhalb derselben Millisekunde (Zufallsteil +1, Crate `ulid` mit `Generator`).
- Präfix klein, Unterstrich als Trenner. Beispiel `rec_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD` (30 Zeichen).
- CHECK in jeder Tabelle: `CHECK (id GLOB '<präfix>_*' AND length(id) = <länge>)`.
- Der Zeitteil der ULID ist der **Moment der Anlage in CORTEX**, nie das Datum des Inhalts. Kein Code darf aus der ULID ein Datum ableiten (Lint-Test sucht nach `ulid.timestamp`).

Tabellen, die Volltext oder Vektoren tragen (`records`, `notes`, `chunks`, `entities`), haben zusätzlich eine stabile Ganzzahl `num INTEGER PRIMARY KEY` (Rowid-Alias, übersteht `VACUUM`). FTS5 und sqlite-vec referenzieren `num`.

### 2.2 Präfixe

| Präfix | Länge | Tabelle | | Präfix | Länge | Tabelle |
|---|---|---|---|---|---|---|
| `src_` | 30 | sources | | `les_` | 30 | lessons |
| `conv_` | 31 | conversations | | `pref_` | 31 | preferences |
| `rec_` | 30 | records | | `dec_` | 30 | decisions |
| `chk_` | 30 | chunks | | `dir_` | 30 | directions |
| `ent_` | 30 | entities (auch Tasks, Meetings, Artikel) | | `dead_` | 31 | dead_ends |
| `fact_` | 31 | facts | | `out_` | 30 | outcomes |
| `note_` | 31 | notes | | `link_` | 31 | links |
| `spc_` | 30 | spaces | | `prj_` | 30 | projects |
| `rcl_` | 30 | recall_log | | `job_` | 30 | jobs |
| `tbl_` | 30 | saved_tables | | `led_` | 30 | ledger_entries.entry_id |
| `run_` | 30 | derivation_runs | | `red_` | 30 | redactions |
| `fld_` | 30 | folders | | `sch_` | 30 | schemas |
| `lbl_` | 30 | schema_labels | | `tag_` | 30 | tags |
| `typ_` | 30 | entity_types (eigene) | | `fdef_` | 31 | entity_type_fields |
| `col_` | 30 | collections | | `cnv_` | 30 | canvases |
| `rdr_` | 30 | reader_items | | `hl_` | 29 | highlights |
| `card_` | 31 | review_cards | | `cal_` | 30 | calendar_events |
| `exc_` | 30 | exclusion_rules | | `agt_` | 30 | agent_clients |
| `acc_` | 30 | ai_accounts | | `plg_` | 30 | plugins |
| `dev_` | 30 | sync_devices | | `inb_` | 30 | inbox_items |
| `act_` | 30 | action_log | | `att_` | 30 | attachments |
| `std_` | 30 | studio_items | | `pub_` | 30 | publish_sites |
| `frg_` | 30 | forget_log | | `apv_` | 30 | agent_approvals |

Eingebaute Entity-Typen benutzen sprechende Schlüssel statt IDs (`person`, `project`, `tool` …, §11.2). Spaces und Projekte haben zusätzlich einen `slug` für Pfade und Frontmatter.

### 2.3 Kurzreferenzen

Für Token-sparende Ausgaben an Modelle (Recall-Paket `[src: rec_8812]`, MCP-URIs `cortex://entry/rec_8812`) gibt es **Kurzreferenzen** `<präfix>_<num>` für Tabellen mit `num`. Regeln:
- Erkennung per Regex: `^(rec|note|chk|ent)_([0-9]{1,12})$` → Kurzreferenz; `^([a-z]+)_([0-9A-HJKMNP-TV-Z]{26})$` → volle ID. Beide werden von jedem Lese-Tool akzeptiert.
- Kurzreferenzen gelten nur innerhalb dieser Datenbank; Exporte, Proofs, Frontmatter und Sync benutzen immer volle IDs.
- Kurzreferenzen vergessener Records werden nie neu vergeben (`num` ist `INTEGER PRIMARY KEY` **mit** `AUTOINCREMENT` bei `records`, damit gelöschte Nummern nicht wiederkehren).

---

## 3. Zeit und Zeitzonen

### 3.1 Speicherregeln

| Art | Spalten-Endung | Typ | Beispiel |
|---|---|---|---|
| Zeitpunkt | `*_at` | `INTEGER` Millisekunden seit 1970-01-01T00:00:00Z | `1764682983512` = 2025-12-02T13:43:03.512Z |
| Original-Offset | `*_tz_min` | `INTEGER` Minuten östlich von UTC, `CHECK (x BETWEEN -720 AND 840)` | `60` (MEZ), `120` (MESZ), `-300` (New York Winter) |
| Herkunft des Offsets | `tz_source` | `TEXT` `original` · `device` · `assumed` | siehe 3.2 |
| Kalendertag | `*_day` / `day` | `TEXT` `YYYY-MM-DD` in Ortszeit des Bezugs | `2026-03-04` |
| Unscharfe Weltzeit (Facts) | `valid_from` + `valid_from_precision` | `INTEGER` + `TEXT` `day`·`month`·`year`·`unknown` | „seit März 2026“ → `2026-03-01T00:00` Ortszeit in ms + `month` |
| Dauer | `*_ms`, `*_s` | `INTEGER` | `latency_ms = 212` |

`hour` (0–23), `weekday` (1 = Montag … 7 = Sonntag, ISO 8601) und `local_day` eines Records werden **einmal beim Speichern** aus `created_at + created_tz_min` berechnet und nie neu: der Rhythmus eines Menschen gilt in seiner damaligen Ortszeit (Clock-Ansicht zeigt 19:00 in Tokio als 19:00, nicht als 11:00 Zürcher Zeit).

### 3.2 Offsets je Quelle

| Quelle liefert | Speichern | `tz_source` |
|---|---|---|
| Zeit mit Offset (`2026-03-04T21:14:03+01:00`) | UTC + Offset aus dem String | `original` |
| UTC ohne Ortsbezug (ChatGPT `create_time` 1709583243.512, Claude-Export `...Z`, Claude Code JSONL `...Z`) | UTC; Offset = Offset der Geräte-Zeitzone (IANA, z. B. `Europe/Zurich`) **zu genau diesem Zeitpunkt** (Sommerzeit beachtet) | `device` |
| Ortszeit ohne Zone (WhatsApp `04.03.26, 21:14`, Kindle „Added on Monday, 4 March 2026 21:14:03“) | als Geräte-Zeitzone interpretiert | `assumed` |
| Live-Erfassung (Watcher, Proxy, Schnellerfassung) | jetzt, Offset jetzt | `device` |

Sonderfälle:
- **Herbst-Doppelstunde** (02:30 existiert zweimal): die **frühere** Instanz.
- **Frühlings-Lücke** (02:30 existiert nicht): um die Lückenlänge vorwärts schieben (→ 03:30).
- **Gleitkomma-Sekunden**: auf Millisekunden runden (`round half to even`), `1709583243.5125` → `1709583243512`.
- **Unplausibel** (`04_import.md` Schritt 6): `claimed_at > now + 5 min` oder `< 1990-01-01` → `claimed_at = NULL`, Rohwert in `meta.claimed_at_raw`, `created_at = sealed_at`, Warnung `W_DATE_FUTURE` bzw. `W_DATE_IMPLAUSIBLE`.

### 3.3 Drei Zeiten eines Records

| Spalte | Bedeutung | Quelle | Im UI |
|---|---|---|---|
| `claimed_at` | Datum laut Quelle | Parser | angezeigt, mit hohlem Siegel „unverified“, wenn `verified = 0` |
| `sealed_at` | Moment, ab dem CORTEX bürgt | Ledger-Eintrag | Siegel-Symbol voll |
| `created_at` | Arbeitszeit für alle Ansichten | `COALESCE(claimed_at, sealed_at)` | Sortierung, Histogramm, Clock |

**Verified-Regel:** `verified = 1` genau dann, wenn die Quelle live erfasst **und** `claimed_at ≥ sealed_at − 10 min`. Holt der Claude-Code-Watcher nach einer App-Pause eine Stunde alte Sitzungen nach, gelten diese als Import (`verified = 0`, Ledger `claimed_at` gesetzt). Bei verified Records ist Ledger-`claimed_at = sealed_at` (Grundlage: „haben beides gleich“).

### 3.4 Tag eines Ledger-Blocks

`blocks.day` ist das lokale Datum der Geräte-Zeitzone zum Zeitpunkt `sealed_at`, mit einer Monotonie-Regel: `block_day(e) = max(local_date(e.sealed_at), letzter_versiegelter_tag + 1)`. Fliegt der Mensch nach dem Versiegeln von Tag D westwärts und ist lokal wieder Tag D, gehen neue Einträge in Block D+1. Tage ohne Einträge haben keinen Block. Die Zeitzone beim Versiegeln steht in `blocks.tz_name`.

---

## 4. Text-Normalisierung und Hashes

### 4.1 `norm_seal_v1` – was gespeichert und versiegelt wird

Angewendet auf jeden Text, bevor er in `records.text`, `note_versions.body_md` oder `ledger_entries.payload_json` landet:

1. UTF-8 dekodieren; ungültige Sequenzen → `U+FFFD` (Zählung in `meta.utf8_repaired`).
2. Führendes BOM `U+FEFF` entfernen; `U+0000` entfernen.
3. Unicode **NFC** (Crate `unicode-normalization`).
4. Zeilenenden: `\r\n` → `\n`, einzelnes `\r` → `\n`. `U+2028`/`U+2029` bleiben.
5. Weissraum (Unicode `White_Space`) **am Ende des gesamten Texts** entfernen. Kein Trimmen am Anfang (Einrückung von Code), kein Zusammenziehen innen (Markdown-Zeilenumbrüche mit zwei Leerzeichen bleiben).

Eigenschaft (Test): `norm_seal_v1(norm_seal_v1(x)) == norm_seal_v1(x)` und `norm_seal_v1(records.text) == records.text` für jeden gespeicherten Record. Dateien im Vault werden mit genau einem abschliessenden `\n` geschrieben; beim Zurücklesen entfernt Schritt 5 es wieder, der Inhalt ist identisch.

### 4.2 `norm_fp_v1` – Fingerprint für Dedupe

`norm_fp_v1(x) = lowercase(collapse_ws(strip_zw(NFKC(norm_seal_v1(x)))))`:
- `strip_zw`: entfernt `U+200B`–`U+200D`, `U+2060`, `U+FEFF`, Soft Hyphen `U+00AD`.
- `collapse_ws`: jede Folge von Unicode-Weissraum (inkl. Zeilenumbrüchen) → ein Leerzeichen, dann Trim.
- `lowercase`: Unicode-Kleinschreibung (Rust `str::to_lowercase`).
Grundlage ist der Text **nach** Redaction (Platzhalter `‹secret:api_key›` eingesetzt), damit zwei Exporte desselben Secrets denselben Fingerprint haben.

### 4.3 Hashes im Überblick

| Spalte | Formel | Länge | Zweck |
|---|---|---|---|
| `records.hash` (UNIQUE) | `SHA-256(source_kind ‖ "\|" ‖ dedupe_key)` | 32 B | exakte Wiederholung derselben Quelle; `dedupe_key` je Quelle in `04_import.md` §6.1 |
| `records.text_fp` | erste 16 Byte von `SHA-256(norm_fp_v1(text))` | 16 B | gleicher Inhalt aus anderer Quelle oder anderem Export |
| `conversations.fp` | `SHA-256` über die sortierte Liste der ersten 20 `text_fp` der aktiven Nachrichten ‖ Anzahl als u32 BE | 32 B | gleiche Conversation, anderer Export |
| `ledger_entries.content_hash` | `SHA-256(salt ‖ content)` | 32 B | Siegel; `content` siehe §7.2 |
| `ledger_entries.entry_hash` | `SHA-256(prev_hash ‖ seq ‖ sealed_at ‖ author ‖ content_hash)`, Byte-Kodierung in `06` | 32 B | Kette |
| `attachments.sha256` | `SHA-256` der Klartext-Datei | 32 B | Inhaltsadresse |
| `note_versions.body_hash` | `SHA-256(norm_seal_v1(body_md))` | 32 B | Änderungserkennung Vault ↔ DB |

Alle Hashes werden als `BLOB` gespeichert, in Exporten und UI als Kleinbuchstaben-Hex. `CHECK (length(hash) = 32)` bzw. `= 16`.

### 4.4 Dedupe-Regeln mit Beispielen

Der Entscheidungsbaum steht in `04_import.md` §6.3; hier die Datenwirkung:

| # | Situation | Ergebnis in der DB |
|---|---|---|
| 1 | Derselbe ChatGPT-Export wird zweimal importiert | `records.hash` existiert → nichts geschrieben; `sources.stats.duplicates += n`; neue `conversation_versions`-Zeile nur, wenn sich `fp` geändert hat |
| 2 | Neuerer Export derselben Conversation, 40 alte + 6 neue Nachrichten | 40 Treffer über `hash` → nichts; 6 neue Records, `conversation_versions.version = 2`, `conversations.latest_version = 2` |
| 3 | Gleiche Message-ID, anderer Text (in ChatGPT bearbeitet) | neuer Record mit `version_of = <alter>`, `version_no = 2`; alter Record `is_current = 0`; Ledger `amend` mit `refers_to_seq` = Siegel des alten |
| 4 | Claude.ai live per Erweiterung 14:03:12, Export sagt 14:03:10.512, gleiche Familie, gleiche Message-UUID, gleicher `text_fp` | Duplikat; Zeile in `record_aliases(record_id, source_id, external_id)`; der zuerst versiegelte (live) Record bleibt |
| 5 | Export ohne Message-IDs (Gemini Takeout) und Live-Aufnahme: gleicher `text_fp`, gleicher `speaker`, Δ 48 s | Duplikat + Alias (Fenster ≤ 120 s) |
| 6 | Zweimal „ok“ in derselben Sekunde in derselben Conversation, beide mit eigener Message-ID | zwei Records (verschiedene `hash`); `text_fp` gleich ist erlaubt |
| 7 | `"Hello  world\r\n"` und `"Hello world"` aus zwei Exporten, keine IDs | gleicher `text_fp` (collapse_ws) → Duplikat, wenn Speaker gleich und Δ ≤ 120 s |
| 8 | Gleicher Text in zwei verschiedenen Conversations | zwei Records; kein Merge (Fingerprint-Treffer zählt nur innerhalb einer Conversation) |
| 9 | WhatsApp ohne IDs, dieselbe Nachricht „Bin gleich da“ zweimal hintereinander vom selben Absender in derselben Minute | `dedupe_key = <chat_fp>#<claimed_at>#<sender>#<sha8>#<n>` mit n = 0 und 1 → zwei Records |

Ein Duplikat wird **nie** durch einen späteren Fund ersetzt: Der zuerst versiegelte Record gewinnt; spätere Quellen ergänzen nur `record_aliases` und ggf. `meta.enriched_from` (z. B. Modellname).

---

## 5. Zentrale Wertelisten

Feste Listen sind `CHECK`-Constraints (Änderung nur per Migration mit Tabellen-Neuaufbau, §23.4). Erweiterbare Listen liegen in Nachschlagetabellen mit Fremdschlüssel (`source_kinds`, `entity_types`).

| Name | Werte | Wo |
|---|---|---|
| speaker | `user`, `assistant`, `machine`, `other` | records |
| author (Record) | `human`, `machine`, `quoted` | records, authorship_spans |
| author (Ledger) | `human`, `machine`, `quoted`, `system` | ledger_entries |
| reaction | `kept`, `rejected`, `revised`, `followed` | records, ledger_entries |
| reaction_by | `source`, `rules`, `ai`, `user` | records |
| kind | `question`, `answer`, `code`, `error`, `decision`, `idea`, `fact`, `plan`, `correction`, `praise`, `file`, `log` | records, record_annotations |
| ledger op | `add`, `amend`, `tombstone`, `outcome` | ledger_entries |
| block status | `open`, `sealed`, `stamped` | blocks |
| fact status | `active`, `superseded`, `disputed`, `retracted` | facts |
| precision | `instant`, `day`, `month`, `year`, `unknown` | facts |
| lesson severity | `low`, `med`, `high`, `critical` | lessons |
| lesson kind | `avoid`, `keep_doing` | lessons |
| object status | `active`, `archived` | lessons, preferences, decisions |
| direction kind | `hypothesis`, `idea`, `question`, `plan` | directions |
| direction status | `open`, `tested`, `held`, `failed`, `dropped` | directions |
| outcome result | `implemented`, `confirmed`, `refuted`, `dropped` | outcomes |
| link rel | `mentions`, `derived_from`, `contradicts`, `supersedes`, `relates_to`, `part_of`, `caused`, `fixed_by` | links |
| ai_access | `none`, `local_only`, `all` | spaces |
| created_by | `ai`, `user`, `system`, `rules`, `plugin:<name>`, `agent:<slug>` | fast überall; `CHECK (created_by IN ('ai','user','system','rules') OR created_by GLOB 'plugin:?*' OR created_by GLOB 'agent:?*')` |
| job status | `queued`, `running`, `paused`, `blocked`, `retry_wait`, `waiting_budget`, `waiting_approval`, `done`, `failed`, `cancelled` | jobs |

**Abbildung Speaker → Ledger-Author** (fest, in Rust und im Test): `user → human`, `assistant → machine`, `machine → machine`, `other → quoted`. Bei Notiz-Quellen mit „others' words“ ist der Speaker bereits `other` (`04_import.md` §7.1). System-Ereignisse (Import-Start, Pause von Record Live, Not mine, Ausschlussregel) haben keinen Record und `author = system`.

---

## 6. Beziehungen (ER-Diagramm)

### 6.1 Kern: Akte, Siegel, Suche

```mermaid
erDiagram
    source_kinds ||--o{ sources : "kind"
    sources ||--o{ conversations : "source_id"
    sources ||--o{ records : "source_id"
    sources ||--o{ ingest_cursors : "source_id"
    conversations ||--o{ records : "conversation_id"
    conversations ||--o{ conversation_versions : "conversation_id"
    records ||--o| records : "version_of / parent_record_id"
    records ||--o{ record_aliases : "record_id"
    records ||--o{ authorship_spans : "record_id"
    records ||--o{ redactions : "record_id"
    records ||--o{ record_attachments : "record_id"
    attachments ||--o{ record_attachments : "attachment_id"
    records ||--o{ chunks : "record_id"
    notes ||--o{ chunks : "note_id"
    chunks ||--|| vec_chunks_gN : "num = chunk_num"
    chunks ||--o{ chunk_vectors : "num"
    embedding_sets ||--o{ chunk_vectors : "set_id"
    records ||--|| fts_records : "num = rowid"
    ledger_entries ||--o| records : "record_id"
    ledger_entries ||--o| ledger_entries : "refers_to_seq / forgotten_by_seq"
    blocks ||--|{ ledger_entries : "first_seq..last_seq"
    blocks ||--o{ block_timestamps : "day"
    spaces ||--o{ records : "space_id"
    projects ||--o{ records : "project_id"
    spaces ||--o{ projects : "space_id"
    records ||--o{ record_annotations : "record_id"
    derivation_runs ||--o{ record_annotations : "run_id"
```

### 6.2 Gedächtnis

```mermaid
erDiagram
    entity_types ||--o{ entities : "type"
    entity_types ||--o{ entity_type_fields : "type_key"
    entities ||--o{ entity_aliases : "entity_id"
    entities ||--o{ entity_mentions : "entity_id"
    records ||--o{ entity_mentions : "record_id"
    entities ||--o{ entity_field_values : "entity_id"
    entity_type_fields ||--o{ entity_field_values : "field_id"
    entities ||--o{ entity_merges : "kept_id / merged_id"
    entity_merges ||--o{ entity_merge_moves : "merge_id"
    entities ||--o{ facts : "subject_entity_id"
    entities ||--o{ facts : "object_entity_id"
    facts ||--o| facts : "superseded_by"
    notes ||--o{ note_versions : "note_id"
    lessons ||--o{ lesson_events : "lesson_id"
    directions ||--o{ outcomes : "direction_id"
    directions ||--o{ dead_ends : "direction_id"
    provenance }o--|| records : "record_id"
    links }o--o{ entities : "from/to (polymorph)"
    derivation_runs ||--o{ facts : "run_id"
    derivation_runs ||--o{ lessons : "run_id"
    derivation_runs ||--o{ notes : "run_id"
    recall_log ||--o{ recall_items : "recall_id"
    agent_clients ||--o{ recall_log : "client_id"
```

### 6.3 Organisation, Superset, Betrieb

```mermaid
erDiagram
    folders ||--o{ folders : "parent_id"
    folders ||--o{ folder_membership : "folder_id"
    schemas ||--o{ schema_labels : "schema_id"
    schema_labels ||--o| tags : "label_id"
    tags ||--o{ taggings : "tag_id"
    derivation_runs ||--o{ taggings : "run_id"
    entities ||--o| tasks : "entity_id"
    entities ||--o| meetings : "entity_id"
    entities ||--o| reader_items : "entity_id"
    reader_items ||--o{ highlights : "reader_item_id"
    highlights ||--|| records : "record_id"
    review_cards ||--o{ review_log : "card_id"
    meetings ||--o| calendar_events : "calendar_event_id"
    meetings ||--o| conversations : "conversation_id"
    canvases ||--o{ canvas_cards : "canvas_id"
    agent_clients ||--o{ agent_space_permissions : "client_id"
    agent_clients ||--o{ agent_tokens : "client_id"
    agent_clients ||--o{ agent_approvals : "client_id"
    ai_accounts ||--o{ ai_usage : "account_id"
    plugins ||--o{ plugin_state : "plugin_id"
    sync_devices ||--o{ sync_state : "device_id"
    jobs ||--o{ jobs : "parent_job_id"
```

Polymorphe Bezüge (`links`, `provenance.object_*`, `taggings`, `folder_membership`, `inbox_items`, `canvas_cards`) benutzen das Paar `(object_type, object_id)` mit `object_type ∈ {record, conversation, note, entity, fact, lesson, preference, decision, direction, dead_end, outcome, task, highlight, attachment, canvas}`. Da SQLite dafür keine Fremdschlüssel kennt, sorgen `AFTER DELETE`-Trigger auf den Zieltabellen für das Aufräumen (§20.3).

---

## 7. Die Akte: Ledger und Blöcke

### 7.1 `ledger_entries`

**Zweck:** Die versiegelte, nur anhängbare Folge aller Einträge. Eine Zeile pro Record, pro menschlicher Note-Version, pro explizitem Agenten-Schreibzugriff, pro Outcome, pro Tombstone und pro System-Ereignis.

```sql
CREATE TABLE ledger_entries (
  seq              INTEGER PRIMARY KEY,           -- 1, 2, 3 … lückenlos; immer explizit gesetzt
  entry_id         TEXT    NOT NULL UNIQUE CHECK (entry_id GLOB 'led_*' AND length(entry_id) = 30),
  record_id        TEXT    NULL REFERENCES records(id),          -- NO ACTION: Forget muss erst nullen
  object_type      TEXT    NOT NULL CHECK (object_type IN
                     ('record','note_version','lesson','decision','direction','outcome','system','tombstone')),
  object_id        TEXT    NULL,                  -- z. B. note_…, les_…; NULL nach Forget
  object_version   INTEGER NULL,                  -- bei note_version: note_versions.version
  op               TEXT    NOT NULL CHECK (op IN ('add','amend','tombstone','outcome')),
  refers_to_seq    INTEGER NULL,
  author           TEXT    NOT NULL CHECK (author IN ('human','machine','quoted','system')),
  actor            TEXT    NULL,                  -- bei machine: 'agent:claude-code', 'plugin:readwise-sync', 'cortex'
  reaction         TEXT    NULL CHECK (reaction IN ('kept','rejected','revised','followed')),
  content_hash     BLOB    NOT NULL CHECK (length(content_hash) = 32),
  salt             BLOB    NULL CHECK (salt IS NULL OR length(salt) = 32),   -- NULL nur nach Forget
  payload_json     TEXT    NULL CHECK (payload_json IS NULL OR json_valid(payload_json)),
  sealed_at        INTEGER NOT NULL,
  claimed_at       INTEGER NULL,
  prev_hash        BLOB    NOT NULL CHECK (length(prev_hash) = 32),        -- Genesis: 32 Null-Bytes
  entry_hash       BLOB    NOT NULL UNIQUE CHECK (length(entry_hash) = 32),
  forgotten_at     INTEGER NULL,
  forgotten_by_seq INTEGER NULL,
  CHECK ((op = 'add' AND refers_to_seq IS NULL) OR (op <> 'add' AND refers_to_seq IS NOT NULL AND refers_to_seq < seq)),
  CHECK (reaction IS NULL OR author = 'machine'),
  CHECK (author <> 'machine' OR actor IS NOT NULL),
  CHECK (object_type <> 'record' OR record_id IS NOT NULL OR forgotten_at IS NOT NULL),
  CHECK (op <> 'tombstone' OR (object_type = 'tombstone' AND payload_json IS NOT NULL)),
  CHECK ((forgotten_at IS NULL) = (forgotten_by_seq IS NULL))
) STRICT;

CREATE INDEX idx_ledger_record   ON ledger_entries(record_id) WHERE record_id IS NOT NULL;
CREATE INDEX idx_ledger_object   ON ledger_entries(object_type, object_id) WHERE object_id IS NOT NULL;
CREATE INDEX idx_ledger_sealed   ON ledger_entries(sealed_at);
CREATE INDEX idx_ledger_refers   ON ledger_entries(refers_to_seq) WHERE refers_to_seq IS NOT NULL;
CREATE INDEX idx_ledger_author   ON ledger_entries(author, seq);
```

Spalten, die nicht selbsterklärend sind:
- `object_type`: `record` (Content = Record-Text), `note_version` (Content = `note_versions.body_md` der Version), `lesson`/`decision`/`direction` (explizite Agenten- oder Mensch-Anlage per `correct`/`decide`/UI; Content = Schnappschuss in `payload_json`), `outcome`, `system` (Ereignis), `tombstone`.
- `claimed_at`: bei Importen das Datum laut Quelle; bei verified Records gleich `sealed_at`; bei System-Einträgen `NULL`.
- `reaction`: nur gesetzt, wenn beim Siegeln bekannt mit Konfidenz ≥ 0,8 (gepufferter Export, `04_import.md` §7.3). Spätere Erkenntnisse stehen in `records.reaction`, nie hier.
- `payload_json`: kanonisches JSON (RFC 8785 JCS) für Nicht-Record-Inhalte. Beispiele unten.

**Beispielzeilen** (Hashes gekürzt):

| seq | entry_id | object_type | op | refers_to_seq | author | actor | sealed_at | claimed_at | payload_json |
|---|---|---|---|---|---|---|---|---|---|
| 1 | led_01JF0A…X1 | system | add | – | system | – | 2026-12-01T09:00:00.000Z | – | `{"event":"genesis","schema":1,"device":"dev_01JF…"}` |
| 2 | led_01JF0A…X2 | record | add | – | human | – | 2026-12-01T09:00:04.118Z | 2026-12-01T09:00:04.118Z | – |
| 3 | led_01JF0A…X3 | record | add | – | machine | agent:claude-code | 2026-12-01T09:00:11.902Z | 2026-12-01T09:00:11.902Z | – |
| 4 | led_01JF0B…A0 | system | add | – | system | – | 2026-12-01T13:12:00.000Z | – | `{"event":"record_live_paused","from":1764594720000}` |
| 5 | led_01JF0B…A1 | system | add | – | system | – | 2026-12-01T14:40:00.000Z | – | `{"event":"record_live_resumed","gap_ms":5280000}` |
| 6 | led_01JF0C…Q7 | record | add | – | human | – | 2026-12-01T15:02:31.000Z | 2024-06-04T19:14:03.000Z | – (Import aus 2024, unverified) |
| 7 | led_01JF0D…M2 | record | amend | 2 | human | – | 2026-12-01T16:20:00.000Z | 2026-12-01T16:20:00.000Z | – (neue Fassung von seq 2) |
| 8 | led_01JF0E…T9 | outcome | outcome | 112 | human | – | 2026-12-01T18:00:00.000Z | – | `{"direction":"dir_01JC…","result":"confirmed","evidence":["rec_01JF…"]}` |
| 9 | led_01JF0F…Z3 | tombstone | tombstone | 6 | human | – | 2026-12-01T19:30:00.000Z | – | `{"type":"forget","seqs":[[6,6]],"count":1,"scope":"record"}` |

**Lebenszyklus:** Nur der Writer-Task fügt an, immer in derselben Transaktion wie das Objekt, das er siegelt (Record-Insert und Ledger-Insert sind atomar). Gelesen von: Ledger-Ansicht, Verify, Proof-Export, Seals-Antwort, Sync. Geändert: nie, ausser den Forget-Spalten (§7.3). Gelöscht: nie.

**Menge:** ≈ 1,02 × Anzahl Records (Records + Versionen + Notes-Versionen + Ereignisse). Bei 1 Mio Records ≈ 1,02 Mio Zeilen × ≈ 230 B (drei Hashes 96 B, Salt 32 B, IDs, Zeiten) ≈ **235 MB** inkl. Indizes ≈ 300 MB.

### 7.2 Was in `content_hash` eingeht

| object_type | `content` (Bytes, UTF-8) |
|---|---|
| `record` | `records.text` (bereits `norm_seal_v1`) |
| `note_version` | `note_versions.body_md` der Version (bereits `norm_seal_v1`), Titel als erste Zeile `# <title>\n\n` vorangestellt |
| `lesson`, `decision`, `direction`, `outcome`, `system`, `tombstone` | `payload_json` exakt wie gespeichert (JCS) |

Salt: 32 Byte aus `getrandom`, pro Eintrag neu. Wer beim Proof den Inhalt nicht offenlegt, gibt nur `content_hash` weiter; ohne Salt ist der Inhalt nicht erratbar. Die genaue Byte-Kodierung von `seq`, `sealed_at` und `author` in `entry_hash` sowie Merkle-Bau und Fingerprint definiert `06_siegel_sicherheit.md`; das Datenmodell garantiert nur, dass alle Eingaben unverändert gespeichert bleiben.

**Was nicht ins Ledger kommt:** KI-Ableitungen (Facts, automatisch erkannte Lessons, KI-Note-Versionen, Tags, Ordner, Embeddings), Screen-Memory-Aufnahmen (§13.9), Demo-Akte. Begründung: Sie sind abgeleitet oder flüchtig; die Akte darunter bleibt beweisbar, und ein besseres Modell kann sie neu erzeugen.

### 7.3 Schutz-Trigger

```sql
-- 1) Anhängen nur in Kette
CREATE TRIGGER ledger_bi_chain BEFORE INSERT ON ledger_entries
BEGIN
  SELECT RAISE(ABORT, 'CORTEX_LEDGER_SEQ: seq must be max+1')
   WHERE NEW.seq IS NOT COALESCE((SELECT max(seq) FROM ledger_entries), 0) + 1;
  SELECT RAISE(ABORT, 'CORTEX_LEDGER_PREV: prev_hash mismatch')
   WHERE NEW.prev_hash IS NOT COALESCE((SELECT entry_hash FROM ledger_entries WHERE seq = NEW.seq - 1), zeroblob(32));
  SELECT RAISE(ABORT, 'CORTEX_LEDGER_TIME: sealed_at went backwards')
   WHERE NEW.sealed_at < COALESCE((SELECT sealed_at FROM ledger_entries WHERE seq = NEW.seq - 1), 0);
  SELECT RAISE(ABORT, 'CORTEX_LEDGER_APPEND_ONLY: new entries cannot be forgotten')
   WHERE NEW.forgotten_at IS NOT NULL OR NEW.salt IS NULL;
  SELECT RAISE(ABORT, 'CORTEX_LEDGER_APPEND_ONLY: block already sealed')
   WHERE EXISTS (SELECT 1 FROM blocks WHERE status <> 'open' AND last_seq >= NEW.seq);
END;

-- 2) Nie löschen
CREATE TRIGGER ledger_bd_never BEFORE DELETE ON ledger_entries
BEGIN
  SELECT RAISE(ABORT, 'CORTEX_LEDGER_APPEND_ONLY: delete forbidden');
END;

-- 3) Ändern nur als Forget, nur mit Erlaubnis, nur diese Spalten
CREATE TRIGGER ledger_bu_forget_only BEFORE UPDATE ON ledger_entries
WHEN NOT (
      EXISTS (SELECT 1 FROM ledger_forget_permit p WHERE p.seq = OLD.seq)
  AND OLD.forgotten_at IS NULL
  AND NEW.seq = OLD.seq AND NEW.entry_id = OLD.entry_id AND NEW.op = OLD.op
  AND NEW.object_type = OLD.object_type AND NEW.refers_to_seq IS OLD.refers_to_seq
  AND NEW.author = OLD.author AND NEW.actor IS OLD.actor AND NEW.reaction IS OLD.reaction
  AND NEW.content_hash = OLD.content_hash AND NEW.sealed_at = OLD.sealed_at
  AND NEW.prev_hash = OLD.prev_hash AND NEW.entry_hash = OLD.entry_hash
  AND NEW.salt IS NULL AND NEW.record_id IS NULL AND NEW.object_id IS NULL
  AND NEW.object_version IS NULL AND NEW.payload_json IS NULL AND NEW.claimed_at IS NULL
  AND NEW.forgotten_at IS NOT NULL
  AND NEW.forgotten_by_seq > OLD.seq
  AND EXISTS (SELECT 1 FROM ledger_entries t WHERE t.seq = NEW.forgotten_by_seq AND t.op = 'tombstone')
)
BEGIN
  SELECT RAISE(ABORT, 'CORTEX_LEDGER_APPEND_ONLY: update forbidden');
END;

-- 4) Erlaubnis-Tabelle: lebt nur innerhalb der Forget-Transaktion
CREATE TABLE ledger_forget_permit (
  seq        INTEGER PRIMARY KEY,            -- Ziel-Eintrag
  forget_id  TEXT    NOT NULL,               -- frg_…
  created_at INTEGER NOT NULL
) STRICT;
```

Die Forget-Transaktion (§20) legt Erlaubnisse an, führt die Updates aus und löscht die Erlaubnisse vor `COMMIT`. Ein Test prüft nach jedem Forget `SELECT count(*) FROM ledger_forget_permit = 0`. Ein Angreifer mit Schreibzugriff auf die entschlüsselte DB kann Trigger löschen; das erkennt nur Verify über die Hash-Kette (Bedrohungsmodell `06`). Die Trigger schützen gegen **eigene** Programmierfehler.

**Records-Schutz** (gehört logisch hierher, weil Records die versiegelten Worte sind):

```sql
CREATE TRIGGER records_bu_immutable BEFORE UPDATE ON records
WHEN NEW.text IS NOT OLD.text OR NEW.hash IS NOT OLD.hash OR NEW.author IS NOT OLD.author
  OR NEW.speaker IS NOT OLD.speaker OR NEW.claimed_at IS NOT OLD.claimed_at
  OR NEW.sealed_at IS NOT OLD.sealed_at OR NEW.created_at IS NOT OLD.created_at
  OR NEW.conversation_id IS NOT OLD.conversation_id OR NEW.source_id IS NOT OLD.source_id
  OR NEW.ledger_seq IS NOT OLD.ledger_seq OR NEW.version_of IS NOT OLD.version_of
  OR NEW.id IS NOT OLD.id OR NEW.num IS NOT OLD.num
  OR (OLD.is_current = 0 AND NEW.is_current = 1)
BEGIN
  SELECT RAISE(ABORT, 'CORTEX_RECORD_IMMUTABLE: protected column');
END;

CREATE TRIGGER records_bd_forget_order BEFORE DELETE ON records
WHEN EXISTS (SELECT 1 FROM ledger_entries WHERE record_id = OLD.id)
BEGIN
  SELECT RAISE(ABORT, 'CORTEX_FK_FORGET_ORDER: null ledger reference first');
END;
```

### 7.4 `blocks`

**Zweck:** Ein Tagespaket mit Merkle-Wurzel und Fingerprint. Es gibt höchstens einen offenen Block (den laufenden Tag).

```sql
CREATE TABLE blocks (
  day               TEXT    PRIMARY KEY CHECK (day GLOB '[0-9][0-9][0-9][0-9]-[0-1][0-9]-[0-3][0-9]'),
  first_seq         INTEGER NOT NULL,
  last_seq          INTEGER NULL,          -- gesetzt beim Versiegeln
  entry_count       INTEGER NULL,          -- last_seq - first_seq + 1
  merkle_root       BLOB    NULL CHECK (merkle_root IS NULL OR length(merkle_root) = 32),
  block_salt        BLOB    NULL CHECK (block_salt IS NULL OR length(block_salt) = 32),
  fingerprint       BLOB    NULL CHECK (fingerprint IS NULL OR length(fingerprint) = 32),
  tz_name           TEXT    NOT NULL,      -- 'Europe/Zurich'
  opened_at         INTEGER NOT NULL,
  sealed_at         INTEGER NULL,
  timestamp_token   BLOB    NULL,          -- erster bestätigter Zeitstempel (Anzeige "stamped")
  timestamp_service TEXT    NULL CHECK (timestamp_service IS NULL OR timestamp_service IN ('opentimestamps','rfc3161')),
  timestamped_at    INTEGER NULL,
  status            TEXT    NOT NULL DEFAULT 'open' CHECK (status IN ('open','sealed','stamped')),
  CHECK (status = 'open' OR (last_seq >= first_seq AND merkle_root IS NOT NULL AND block_salt IS NOT NULL
                             AND fingerprint IS NOT NULL AND sealed_at IS NOT NULL)),
  CHECK (status <> 'stamped' OR (timestamp_token IS NOT NULL AND timestamp_service IS NOT NULL AND timestamped_at IS NOT NULL))
) STRICT;

CREATE UNIQUE INDEX idx_blocks_one_open ON blocks(status) WHERE status = 'open';
CREATE INDEX idx_blocks_seq ON blocks(first_seq, last_seq);

CREATE TRIGGER blocks_bd_never BEFORE DELETE ON blocks
BEGIN SELECT RAISE(ABORT, 'CORTEX_BLOCK_IMMUTABLE: delete forbidden'); END;

CREATE TRIGGER blocks_bu_write_once BEFORE UPDATE ON blocks
WHEN NEW.day IS NOT OLD.day OR NEW.first_seq IS NOT OLD.first_seq OR NEW.tz_name IS NOT OLD.tz_name
  OR NEW.opened_at IS NOT OLD.opened_at
  OR (OLD.last_seq        IS NOT NULL AND NEW.last_seq        IS NOT OLD.last_seq)
  OR (OLD.entry_count     IS NOT NULL AND NEW.entry_count     IS NOT OLD.entry_count)
  OR (OLD.merkle_root     IS NOT NULL AND NEW.merkle_root     IS NOT OLD.merkle_root)
  OR (OLD.block_salt      IS NOT NULL AND NEW.block_salt      IS NOT OLD.block_salt)
  OR (OLD.fingerprint     IS NOT NULL AND NEW.fingerprint     IS NOT OLD.fingerprint)
  OR (OLD.sealed_at       IS NOT NULL AND NEW.sealed_at       IS NOT OLD.sealed_at)
  OR (OLD.timestamp_token IS NOT NULL AND NEW.timestamp_token IS NOT OLD.timestamp_token)
  OR (OLD.timestamp_service IS NOT NULL AND NEW.timestamp_service IS NOT OLD.timestamp_service)
  OR (OLD.timestamped_at  IS NOT NULL AND NEW.timestamped_at  IS NOT OLD.timestamped_at)
  OR (OLD.status = 'sealed'  AND NEW.status = 'open')
  OR (OLD.status = 'stamped' AND NEW.status <> 'stamped')
BEGIN SELECT RAISE(ABORT, 'CORTEX_BLOCK_IMMUTABLE: write-once column or backwards status'); END;
```

**Beispielzeile:** `('2026-12-01', 1, 214, 214, x'9f3c…', x'51ab…', x'e07d…', 'Europe/Zurich', 1764576000000, 1764630000412, x'3082…', 'rfc3161', 1764630003120, 'stamped')`.

**Lebenszyklus:** Der erste Ledger-Eintrag eines neuen Tages legt den offenen Block an (gleiche Transaktion, `first_seq = seq`). Um Mitternacht lokal (oder beim nächsten Start, falls der Dienst nicht lief) versiegelt der Job `seal_block` den offenen Block: `last_seq = max(seq)` aller Einträge mit `block_day = day`, Merkle-Wurzel, Salt, Fingerprint, `status = 'sealed'`. Der nächste Eintrag öffnet den nächsten Tag. Zeitstempel setzen `timestamp_*` und `status = 'stamped'`, sobald der erste Dienst bestätigt. Gelesen von Seals, Verify, Proof. **Forget ändert Blöcke nie**: Merkle-Blätter sind `entry_hash`-Werte, die erhalten bleiben.

**Menge:** eine Zeile pro aktivem Tag; 10 Jahre ≈ 3.650 Zeilen, < 2 MB.

### 7.5 `block_timestamps`

**Zweck:** Jeder Zeitstempel-Versuch bei jedem Dienst, inklusive „pending“ bei OpenTimestamps. `blocks.timestamp_*` spiegelt nur den ersten bestätigten.

```sql
CREATE TABLE block_timestamps (
  id              TEXT    PRIMARY KEY CHECK (id GLOB 'tsp_*'),
  day             TEXT    NOT NULL REFERENCES blocks(day) ON DELETE RESTRICT,
  service         TEXT    NOT NULL CHECK (service IN ('opentimestamps','rfc3161')),
  provider        TEXT    NOT NULL,            -- 'freetsa.org', 'digicert', 'alice.btc.calendar.opentimestamps.org'
  status          TEXT    NOT NULL CHECK (status IN ('pending','confirmed','failed')),
  token           BLOB    NULL,                -- .ots-Datei bzw. DER-TimeStampToken
  requested_at    INTEGER NOT NULL,
  confirmed_at    INTEGER NULL,
  attested_time   INTEGER NULL,                -- Zeit laut Token (genTime bzw. Bitcoin-Blockzeit)
  bitcoin_height  INTEGER NULL,
  attempts        INTEGER NOT NULL DEFAULT 1,
  error           TEXT    NULL
) STRICT;
CREATE INDEX idx_tsp_day ON block_timestamps(day, service);
CREATE INDEX idx_tsp_pending ON block_timestamps(status, requested_at) WHERE status = 'pending';
```

Beispiel: `('tsp_01JF…', '2026-12-01', 'opentimestamps', 'alice.btc.calendar.opentimestamps.org', 'pending', x'004f…', 1764630004000, NULL, NULL, NULL, 1, NULL)`; sechs Stunden später `status = 'confirmed'`, `bitcoin_height = 925113`, `token` ersetzt durch die vervollständigte `.ots`. `prefix tsp_` (30 Zeichen). Menge: ≤ 3 Zeilen pro Tag.

### 7.6 Ledger anderer Geräte (`ledger_remote_entries`, `remote_blocks`)

Bei Sync (`02_superset_funktionen.md`) führt **jedes Gerät seine eigene Kette**. Ketten anderer Geräte werden unverändert gespiegelt:

```sql
CREATE TABLE ledger_remote_entries (
  device_id  TEXT    NOT NULL REFERENCES sync_devices(id),
  seq        INTEGER NOT NULL,
  entry_json TEXT    NOT NULL CHECK (json_valid(entry_json)),   -- alle Spalten wie ledger_entries, Hashes hex
  record_id  TEXT    NULL,                                      -- lokale Record-ID, falls übernommen
  received_at INTEGER NOT NULL,
  PRIMARY KEY (device_id, seq)
) STRICT, WITHOUT ROWID;

CREATE TABLE remote_blocks (
  device_id  TEXT NOT NULL REFERENCES sync_devices(id),
  day        TEXT NOT NULL,
  block_json TEXT NOT NULL CHECK (json_valid(block_json)),
  PRIMARY KEY (device_id, day)
) STRICT, WITHOUT ROWID;
```

Ein Record, der auf Gerät B entstand, wird auf Gerät A als Record mit `meta.sealed_on = "dev_…B"` und `ledger_seq = NULL` gespeichert (einzige erlaubte Ausnahme von `ledger_seq NOT NULL`, erzwungen über `CHECK (ledger_seq IS NOT NULL OR json_extract(meta,'$.sealed_on') IS NOT NULL)`); der Beweis liegt in Bs Kette. Proofs werden auf dem Gerät erzeugt, dessen Kette den Eintrag enthält, oder aus den gespiegelten Zeilen (identische Prüfbarkeit). Dieselben Append-only-Trigger gelten für beide Tabellen (Delete verboten, Update nur bei Forget-Erlaubnis analog).

---

## 8. Quellen, Conversations, Records

### 8.1 `source_kinds`

Nachschlagetabelle, damit neue Quellen (auch aus Plugins) ohne Tabellen-Neuaufbau hinzukommen.

```sql
CREATE TABLE source_kinds (
  kind      TEXT PRIMARY KEY,             -- 'claude_code'
  family    TEXT NOT NULL,                -- Dedupe-Familie: 'anthropic', 'openai', 'google', 'codex', 'local', 'notes', 'messenger', 'files', 'capture'
  live      INTEGER NOT NULL CHECK (live IN (0,1)),   -- kann live erfassen -> verified möglich
  label     TEXT NOT NULL,                -- UI-Name 'Claude Code'
  builtin   INTEGER NOT NULL CHECK (builtin IN (0,1))
) STRICT;
```

Seed (Migration 0002): `claude_code`, `codex_cli`, `gemini_cli`, `antigravity`, `cursor`, `windsurf`, `claude_export`, `chatgpt_export`, `gemini_takeout`, `markdown_vault`, `apple_notes`, `notion`, `evernote`, `onenote`, `google_docs`, `google_keep`, `day_one`, `word`, `kindle`, `readwise`, `slack`, `whatsapp`, `telegram`, `discord`, `voice_memos`, `file_pdf`, `file_docx`, `file_txt`, `file_csv`, `file_image`, `file_audio`, `web`, `browser_ext_claude`, `browser_ext_chatgpt`, `browser_ext_gemini`, `quick_capture`, `mcp`, `proxy_anthropic`, `proxy_openai`, `meeting`, `reader`, `journal`, `plugin`, `cortex_note` (Notes, die der Mensch in CORTEX schreibt). Die vollständige Zuordnung Parser ↔ `kind` steht in `04_import.md`; dieser Seed muss jeden dort benutzten Wert enthalten (Test T-08).

### 8.2 `sources`

**Zweck:** Eine konkrete Herkunft: ein Export-Archiv, ein beobachteter Ordner, ein verbundener Client, die Schnellerfassung.

```sql
CREATE TABLE sources (
  id            TEXT    PRIMARY KEY CHECK (id GLOB 'src_*' AND length(id) = 30),
  kind          TEXT    NOT NULL REFERENCES source_kinds(kind),
  label         TEXT    NOT NULL,                 -- 'ChatGPT export, 3 Mar 2026'
  path_or_url   TEXT    NULL,                     -- '~/Downloads/chatgpt-export-2026-03-03.zip', '~/.claude/projects'
  account_hint  TEXT    NULL,                     -- E-Mail/Konto laut Export, nur lokal angezeigt
  imported_at   INTEGER NULL,                     -- erster abgeschlossener Import
  last_import_at INTEGER NULL,
  watch         INTEGER NOT NULL DEFAULT 0 CHECK (watch IN (0,1)),
  status        TEXT    NOT NULL DEFAULT 'active'
                  CHECK (status IN ('found','active','paused','later','kept_out','partial','error')),
  whose_words   TEXT    NOT NULL DEFAULT 'mine' CHECK (whose_words IN ('mine','mixed','others')),
  settings      TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(settings)),
  stats         TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(stats)),  -- {"records":18432,"duplicates":12,"excluded":4,"failed_files":0}
  error         TEXT    NULL,
  created_at    INTEGER NOT NULL
) STRICT;
CREATE INDEX idx_sources_kind ON sources(kind);
CREATE UNIQUE INDEX idx_sources_path ON sources(kind, path_or_url) WHERE path_or_url IS NOT NULL;
```

Beispiel: `('src_01JF7…', 'claude_code', 'Claude Code', '~/.claude/projects', NULL, 1764576000000, 1764682983512, 1, 'active', 'mine', '{"include_tool_results":true,"tool_result_max_chars":4000}', '{"records":41210,"duplicates":0}', NULL, 1764575990000)`.

**Lebenszyklus:** Der Bring-in-Hub legt gefundene Quellen mit `status = 'found'` an; „Bring it in“ → `active`, „Keep it out“ → `kept_out` (plus `exclusion_rules`-Zeile), „Later“ → `later`. Importer aktualisieren `stats`, `last_import_at`. Gelöscht nur per Forget „ganze Quelle“. **Menge:** 10–500 Zeilen.

### 8.3 `ingest_cursors`

Fortschritt der Live-Verfolgung pro Datei oder Datenbank (Neustart-sicher, `04_import.md` §4).

```sql
CREATE TABLE ingest_cursors (
  source_id   TEXT    NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
  locator     TEXT    NOT NULL,     -- absoluter Pfad oder 'cursor.sqlite#composerData'
  inode       INTEGER NULL,
  offset      INTEGER NOT NULL DEFAULT 0,   -- Byte-Offset der letzten vollständigen Zeile
  mtime_ms    INTEGER NULL,
  size        INTEGER NULL,
  last_key    TEXT    NULL,         -- letzte dedupe_key bei Quellen ohne Byte-Offset
  last_scan_at INTEGER NOT NULL,
  PRIMARY KEY (source_id, locator)
) STRICT, WITHOUT ROWID;
```

Beispiel: `('src_01JF7…', '/Users/m/.claude/projects/-Users-m-app/7c1e….jsonl', 88213412, 418233, 1764682983000, 418233, NULL, 1764682984100)`. Menge: eine Zeile pro beobachteter Datei, bei intensiver Claude-Code-Nutzung 2.000–20.000 Zeilen, < 5 MB.

### 8.4 `conversations`

```sql
CREATE TABLE conversations (
  id             TEXT    PRIMARY KEY CHECK (id GLOB 'conv_*' AND length(id) = 31),
  source_id      TEXT    NOT NULL REFERENCES sources(id) ON DELETE RESTRICT,  -- erste Quelle
  external_id    TEXT    NULL,              -- sessionId, ChatGPT conversation_id, Claude uuid, Datei-Hash
  conv_key       TEXT    NOT NULL UNIQUE,   -- '<family>:<external_id>' z. B. 'openai:6789abcd-…'
  title          TEXT    NULL,
  started_at     INTEGER NOT NULL,
  started_tz_min INTEGER NOT NULL CHECK (started_tz_min BETWEEN -720 AND 840),
  ended_at       INTEGER NOT NULL,
  project_id     TEXT    NULL REFERENCES projects(id) ON DELETE SET NULL,
  space_id       TEXT    NULL REFERENCES spaces(id)   ON DELETE SET NULL,
  model          TEXT    NULL,              -- 'claude-opus-4-5', 'gpt-4o'; bei Wechsel der zuletzt benutzte
  message_count  INTEGER NOT NULL DEFAULT 0,
  fp             BLOB    NULL CHECK (fp IS NULL OR length(fp) = 32),
  latest_version INTEGER NOT NULL DEFAULT 1,
  not_mine       INTEGER NOT NULL DEFAULT 0 CHECK (not_mine IN (0,1)),
  not_mine_at    INTEGER NULL,
  resting        INTEGER NOT NULL DEFAULT 0 CHECK (resting IN (0,1)),  -- 10 min still oder SessionEnd -> Ableitungen dürfen laufen
  meta           TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(meta)),  -- {"cwd":"/Users/m/app","git_branch":"main","absent_since_export":null}
  CHECK (ended_at >= started_at),
  CHECK ((not_mine = 1) = (not_mine_at IS NOT NULL))
) STRICT;
CREATE INDEX idx_conv_source   ON conversations(source_id, started_at);
CREATE INDEX idx_conv_project  ON conversations(project_id, ended_at DESC);
CREATE INDEX idx_conv_space    ON conversations(space_id, ended_at DESC);
CREATE INDEX idx_conv_started  ON conversations(started_at);
CREATE INDEX idx_conv_fp       ON conversations(fp) WHERE fp IS NOT NULL;
```

Beispiel: `('conv_01JF8…', 'src_01JF7…', '7c1e2b9a-…', 'anthropic:7c1e2b9a-…', 'Fix build script for notarisation', 1764680000000, 60, 1764682983512, 'prj_01JC…', 'spc_01JB…', 'claude-opus-4-5', 84, x'…', 1, 0, NULL, 0, '{"cwd":"/Users/m/cortex/app"}')`.

**Lebenszyklus:** Parser legt an bzw. erweitert `ended_at`, `message_count`; Klassifikation setzt `space_id`/`project_id` (Mehrheit der Records, ≥ 0,6). „Not mine“ setzt `not_mine = 1` und versteckt alle Records (§20.6). Menge bei 1 Mio Records: ≈ 25.000 Conversations (Ø 40 Nachrichten), ≈ 12 MB.

### 8.5 `conversation_versions`

```sql
CREATE TABLE conversation_versions (
  conversation_id TEXT    NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
  version         INTEGER NOT NULL CHECK (version >= 1),
  source_id       TEXT    NOT NULL REFERENCES sources(id),
  job_id          TEXT    NULL,
  title           TEXT    NULL,
  message_count   INTEGER NOT NULL,
  fp              BLOB    NOT NULL CHECK (length(fp) = 32),
  new_count       INTEGER NOT NULL DEFAULT 0,
  changed_count   INTEGER NOT NULL DEFAULT 0,
  absent_count    INTEGER NOT NULL DEFAULT 0,
  imported_at     INTEGER NOT NULL,
  PRIMARY KEY (conversation_id, version)
) STRICT, WITHOUT ROWID;
```

Beispiel: v1 aus dem Export vom 3. März (`message_count 40`), v2 aus dem vom 1. Juni (`message_count 46, new_count 6, changed_count 1`). Menge ≈ 1,3 Zeilen pro Conversation.

### 8.6 `records`

**Zweck:** Die kleinste Einheit der Akte, ein Punkt im Canvas.

```sql
CREATE TABLE records (
  num              INTEGER PRIMARY KEY AUTOINCREMENT,
  id               TEXT    NOT NULL UNIQUE CHECK (id GLOB 'rec_*' AND length(id) = 30),
  conversation_id  TEXT    NULL REFERENCES conversations(id) ON DELETE RESTRICT,
  source_id        TEXT    NOT NULL REFERENCES sources(id) ON DELETE RESTRICT,
  external_id      TEXT    NULL,               -- Message-ID der Quelle
  parent_record_id TEXT    NULL REFERENCES records(id) ON DELETE SET NULL,  -- Antwort auf …
  position         INTEGER NOT NULL DEFAULT 0, -- Reihenfolge in der Conversation (0-basiert, Lücken erlaubt)
  branch           TEXT    NOT NULL DEFAULT 'active' CHECK (branch IN ('active','alternate')),
  speaker          TEXT    NOT NULL CHECK (speaker IN ('user','assistant','machine','other')),
  speaker_name     TEXT    NULL,               -- 'Anna K.' (other), 'claude-opus-4-5' (assistant), 'Bash' (machine/tool)
  author           TEXT    NOT NULL CHECK (author IN ('human','machine','quoted')),
  kind             TEXT    NULL CHECK (kind IN ('question','answer','code','error','decision','idea','fact',
                                                'plan','correction','praise','file','log')),
  kind_conf        REAL    NULL CHECK (kind_conf BETWEEN 0 AND 1),
  text             TEXT    NOT NULL,           -- norm_seal_v1, redigiert
  text_format      TEXT    NOT NULL DEFAULT 'plain' CHECK (text_format IN ('plain','markdown','code','json','transcript')),
  lang             TEXT    NULL,               -- BCP-47 'de', 'en'
  claimed_at       INTEGER NULL,
  sealed_at        INTEGER NOT NULL,
  created_at       INTEGER NOT NULL,           -- COALESCE(claimed_at, sealed_at)
  created_tz_min   INTEGER NOT NULL CHECK (created_tz_min BETWEEN -720 AND 840),
  tz_source        TEXT    NOT NULL CHECK (tz_source IN ('original','device','assumed')),
  local_day        TEXT    NOT NULL,           -- 'YYYY-MM-DD' aus created_at + Offset
  hour             INTEGER NOT NULL CHECK (hour BETWEEN 0 AND 23),
  weekday          INTEGER NOT NULL CHECK (weekday BETWEEN 1 AND 7),
  verified         INTEGER NOT NULL CHECK (verified IN (0,1)),
  space_id         TEXT    NULL REFERENCES spaces(id)   ON DELETE SET NULL,
  space_conf       REAL    NULL CHECK (space_conf BETWEEN 0 AND 1),
  project_id       TEXT    NULL REFERENCES projects(id) ON DELETE SET NULL,
  importance       REAL    NULL CHECK (importance BETWEEN 0 AND 1),
  token_count      INTEGER NOT NULL CHECK (token_count >= 0),   -- cl100k-Zählung, siehe 04
  char_count       INTEGER NOT NULL CHECK (char_count >= 0),
  hash             BLOB    NOT NULL UNIQUE CHECK (length(hash) = 32),
  text_fp          BLOB    NOT NULL CHECK (length(text_fp) = 16),
  redacted         INTEGER NOT NULL DEFAULT 0 CHECK (redacted IN (0,1)),
  hidden           INTEGER NOT NULL DEFAULT 0 CHECK (hidden IN (0,1)),
  hidden_reason    TEXT    NULL CHECK (hidden_reason IN ('not_mine','exclusion','user')),
  sealed_category  TEXT    NULL CHECK (sealed_category IN ('health','third_party','user_sealed')),
  is_current       INTEGER NOT NULL DEFAULT 1 CHECK (is_current IN (0,1)),
  version_of       TEXT    NULL REFERENCES records(id) ON DELETE SET NULL,
  version_no       INTEGER NOT NULL DEFAULT 1 CHECK (version_no >= 1),
  reaction         TEXT    NULL CHECK (reaction IN ('kept','rejected','revised','followed')),
  reaction_conf    REAL    NULL CHECK (reaction_conf BETWEEN 0 AND 1),
  reaction_by      TEXT    NULL CHECK (reaction_by IN ('source','rules','ai','user')),
  ledger_seq       INTEGER NULL,               -- Siegel (add bzw. amend); NULL nur bei Sync-Fremdgerät
  meta             TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(meta)),
  CHECK (created_at = COALESCE(claimed_at, sealed_at)),
  CHECK ((hidden = 1) = (hidden_reason IS NOT NULL)),
  CHECK (reaction IS NULL OR (author = 'machine' AND speaker = 'assistant')),
  CHECK ((reaction IS NULL) = (reaction_by IS NULL)),
  CHECK ((version_of IS NULL) = (version_no = 1)),
  CHECK (ledger_seq IS NOT NULL OR json_extract(meta, '$.sealed_on') IS NOT NULL)
) STRICT;

CREATE INDEX idx_rec_conv_pos      ON records(conversation_id, position);
CREATE INDEX idx_rec_created       ON records(created_at);
CREATE INDEX idx_rec_space_created ON records(space_id, created_at);
CREATE INDEX idx_rec_proj_created  ON records(project_id, created_at) WHERE project_id IS NOT NULL;
CREATE INDEX idx_rec_source        ON records(source_id, created_at);
CREATE INDEX idx_rec_kind_created  ON records(kind, created_at) WHERE kind IS NOT NULL;
CREATE INDEX idx_rec_unclassified  ON records(num) WHERE kind IS NULL;
CREATE INDEX idx_rec_conv_fp       ON records(conversation_id, text_fp);
CREATE INDEX idx_rec_external      ON records(source_id, external_id) WHERE external_id IS NOT NULL;
CREATE INDEX idx_rec_parent        ON records(parent_record_id) WHERE parent_record_id IS NOT NULL;
CREATE INDEX idx_rec_version_of    ON records(version_of) WHERE version_of IS NOT NULL;
CREATE INDEX idx_rec_hidden        ON records(hidden_reason) WHERE hidden = 1;
CREATE INDEX idx_rec_ledger        ON records(ledger_seq);
CREATE INDEX idx_rec_day           ON records(local_day);
```

**Sichtbar** heisst im ganzen Dokument: `is_current = 1 AND hidden = 0`. Nur sichtbare Records erscheinen in FTS, Vektor-Suche, Canvas, Zählern und werden an KIs gegeben; `sealed_category IS NOT NULL` erscheint lokal, geht aber nie an eine KI (Prüfschritt `06`).

**Beispielzeilen:**

| num | id | speaker | author | kind | text (Auszug) | claimed_at | sealed_at | verified | space | hour/weekday | reaction |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 8812 | rec_01JF8Z…CD | user | human | correction | „Nein, vor langen Renders immer erst fragen. Das habe ich schon gesagt.“ | 2026-11-28 20:14:03Z | = claimed | 1 | Building | 21 / 5 | – |
| 8813 | rec_01JF8Z…CE | assistant | machine | answer | „Verstanden. Ich frage künftig vor jedem Render über 2 Minuten nach …“ | 2026-11-28 20:14:09Z | = claimed | 1 | Building | 21 / 5 | followed (rules, 0,8) |
| 8814 | rec_01JF8Z…CF | machine | machine | log | „Bash: blender -b scene.blend -a … ‹secret:api_key› …“ | 2026-11-28 20:15:40Z | = claimed | 1 | Building | 21 / 5 | – |
| 9001 | rec_01JF9A…11 | other | quoted | – | „Kannst du mir die Rechnung bis Freitag schicken?“ (WhatsApp, speaker_name „Anna K.“) | 2024-06-04 17:14:00Z | 2026-12-01 15:02:31Z | 0 | Business | 19 / 2 | – |

**Lebenszyklus:** Insert nur durch Importer und Schreib-Tools (`04`, `07`), zusammen mit Redaction, Spans und Ledger in einer Transaktion. Danach dürfen nur abgeleitete Spalten geändert werden (`kind*`, `space*`, `project_id`, `importance`, `lang`, `reaction*`, `hidden*`, `sealed_category`, `is_current 1→0`, `meta`, `token_count`), alles andere sperrt `records_bu_immutable` (§7.3). Gelöscht nur per Forget.

**Menge:** Zeile ohne Text ≈ 330 B (IDs als Text, Hash, Fingerprint, Zeiten), Text Ø 750 B (Tool-Ausgaben sind auf 4.000 Zeichen gekürzt, `04`). Bei 1 Mio Records: Tabelle ≈ **1,1 GB**, 14 Indizes ≈ **0,45 GB**.

### 8.7 `record_aliases`

Weitere Fundstellen desselben Records (Re-Export, Live + Export).

```sql
CREATE TABLE record_aliases (
  record_id   TEXT    NOT NULL REFERENCES records(id) ON DELETE CASCADE,
  source_id   TEXT    NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
  external_id TEXT    NOT NULL DEFAULT '',
  claimed_at  INTEGER NULL,
  seen_at     INTEGER NOT NULL,
  PRIMARY KEY (record_id, source_id, external_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX idx_alias_source ON record_aliases(source_id, external_id);
```

Menge: 0,1–1 Zeile pro Record je nach Export-Gewohnheit; 1 Mio Records → ≤ 1 Mio Zeilen, ≈ 90 MB.

### 8.8 `authorship_spans`

```sql
CREATE TABLE authorship_spans (
  record_id  TEXT    NOT NULL REFERENCES records(id) ON DELETE CASCADE,
  start_char INTEGER NOT NULL CHECK (start_char >= 0),
  end_char   INTEGER NOT NULL,
  author     TEXT    NOT NULL CHECK (author IN ('human','machine','quoted')),
  reason     TEXT    NOT NULL CHECK (reason IN ('blockquote','pasted_log','pasted_ai_answer','quotation','pasted_email','user','ai')),
  source_record_id TEXT NULL REFERENCES records(id) ON DELETE SET NULL,   -- bei pasted_ai_answer
  created_by TEXT    NOT NULL CHECK (created_by IN ('rules','ai','user')),
  PRIMARY KEY (record_id, start_char),
  CHECK (end_char > start_char)
) STRICT, WITHOUT ROWID;
```

Offsets sind **Zeichen** (Unicode-Skalarwerte) im gespeicherten `records.text`, halboffen `[start_char, end_char)`. Spans eines Records überlappen nie (Rust prüft vor Insert). Beispiel: Record mit 1.200 Zeichen, Zeilen 3–9 sind `> `-Zitat → `(rec_…, 140, 610, 'quoted', 'blockquote', NULL, 'rules')`. Menge: ≈ 3 % der User-Records haben Spans; 1 Mio → ≈ 15.000 Zeilen.

### 8.9 `redactions`

```sql
CREATE TABLE redactions (
  id           TEXT    PRIMARY KEY CHECK (id GLOB 'red_*' AND length(id) = 30),
  record_id    TEXT    NOT NULL REFERENCES records(id) ON DELETE CASCADE,
  start_char   INTEGER NOT NULL,           -- Position des Platzhalters im gespeicherten Text
  end_char     INTEGER NOT NULL,
  secret_type  TEXT    NOT NULL CHECK (secret_type IN ('api_key','token','password','private_key','iban',
                                                         'credit_card','phone','email','jwt','connection_string','other')),
  placeholder  TEXT    NOT NULL,           -- '‹secret:api_key›'
  secret_value TEXT    NULL,               -- Original, nur lokal; NULL nach "remove"
  detector     TEXT    NOT NULL,           -- 'regex:anthropic_key', 'regex:iban', 'entropy:4.6'
  decision     TEXT    NOT NULL DEFAULT 'pending' CHECK (decision IN ('pending','kept','removed')),
  decided_at   INTEGER NULL,
  created_at   INTEGER NOT NULL,
  CHECK (decision <> 'removed' OR secret_value IS NULL)
) STRICT;
CREATE INDEX idx_red_record ON redactions(record_id);
CREATE INDEX idx_red_pending ON redactions(created_at) WHERE decision = 'pending';
```

Das Secret steht **nie** in `records.text`, FTS, Chunks oder Ledger; der Platzhalter ist versiegelt. „behalten“ (`kept`) bewahrt `secret_value` lokal (in der Detail-Spalte per Klick sichtbar, nie an KIs), „entfernen“ (`removed`) setzt `secret_value = NULL` und überschreibt die Seite (`secure_delete`). Das Siegel bleibt in beiden Fällen gültig. Beispiel: `('red_01JF…', 'rec_01JF8Z…CF', 37, 53, 'api_key', '‹secret:api_key›', 'sk-ant-api03-…', 'regex:anthropic_key', 'pending', NULL, 1764360940000)`. Menge: 0,2–1 % der Records.

### 8.10 `attachments` und `record_attachments`

```sql
CREATE TABLE attachments (
  id          TEXT    PRIMARY KEY CHECK (id GLOB 'att_*' AND length(id) = 30),
  sha256      BLOB    NOT NULL UNIQUE CHECK (length(sha256) = 32),
  mime        TEXT    NOT NULL,                 -- 'audio/m4a', 'application/pdf', 'image/heic'
  bytes       INTEGER NOT NULL CHECK (bytes >= 0),
  rel_path    TEXT    NOT NULL,                 -- 'attachments/9f/9f3c….m4a'
  original_name TEXT  NULL,
  encryption  TEXT    NOT NULL DEFAULT 'aes-256-gcm-v1',   -- Details 06
  wrapped_key BLOB    NULL,                     -- Dateischlüssel, mit DB-Schlüssel verpackt; NULL nach Forget
  page_count  INTEGER NULL,
  duration_ms INTEGER NULL,
  created_at  INTEGER NOT NULL
) STRICT;

CREATE TABLE record_attachments (
  record_id     TEXT    NOT NULL REFERENCES records(id) ON DELETE CASCADE,
  attachment_id TEXT    NOT NULL REFERENCES attachments(id) ON DELETE RESTRICT,
  role          TEXT    NOT NULL CHECK (role IN ('original','audio','image','page','thumbnail')),
  page          INTEGER NULL,          -- PDF-Seite (1-basiert) für diesen Abschnitt
  time_from_ms  INTEGER NULL,          -- Audio-Ausschnitt eines Transkript-Records
  time_to_ms    INTEGER NULL,
  PRIMARY KEY (record_id, attachment_id, role)
) STRICT, WITHOUT ROWID;
CREATE INDEX idx_recatt_att ON record_attachments(attachment_id);
```

Verwaiste Anhänge (keine `record_attachments`-Zeile mehr) löscht der Job `gc_attachments` nach 24 h inklusive Datei. Menge: abhängig von Sprachmemos/PDFs; typisch 2.000 Anhänge, 1–20 GB auf der Platte, < 1 MB in der DB.

### 8.11 `record_annotations`

Die abgeleiteten Einstufungen eines Records mit Herkunft (`05_gedaechtnis_recall.md` §3). Der aktuell gültige Stand wird in `records.kind/kind_conf/space_id/space_conf/project_id/importance/lang` gespiegelt, weil alle Ansichten darauf filtern.

```sql
CREATE TABLE record_annotations (
  record_id  TEXT    NOT NULL REFERENCES records(id) ON DELETE CASCADE,
  field      TEXT    NOT NULL CHECK (field IN ('kind','space','project','importance','lang','sealed_category')),
  value      TEXT    NULL,                    -- 'correction', 'spc_…', '0.82'
  confidence REAL    NULL CHECK (confidence BETWEEN 0 AND 1),
  run_id     TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,
  created_by TEXT    NOT NULL,
  created_at INTEGER NOT NULL,
  is_current INTEGER NOT NULL DEFAULT 1 CHECK (is_current IN (0,1)),
  PRIMARY KEY (record_id, field, created_at)
) STRICT, WITHOUT ROWID;
CREATE INDEX idx_ann_current ON record_annotations(field, value) WHERE is_current = 1;
CREATE INDEX idx_ann_run ON record_annotations(run_id);
```

Regel: Eine Annotation mit `created_by = 'user'` bleibt `is_current = 1`, bis der Mensch selbst sie ändert; spätere KI-Läufe schreiben ihre Zeile mit `is_current = 0` daneben (sichtbar als „AI would say: Money, 0.71“). Unter 0,6 Konfidenz wird `space` nicht gespiegelt (Record bleibt *Unsorted*). Menge: ≈ 4 Zeilen pro Record, 1 Mio → 4 Mio Zeilen, ≈ 400 MB; Konsolidierung löscht nicht-aktuelle KI-Zeilen älter als 180 Tage, wenn eine neuere aktuelle existiert (→ ≈ 250 MB).

---

## 9. Volltext und Vektoren

### 9.1 `chunks`

```sql
CREATE TABLE chunks (
  num          INTEGER PRIMARY KEY,
  id           TEXT    NOT NULL UNIQUE CHECK (id GLOB 'chk_*' AND length(id) = 30),
  owner_type   TEXT    NOT NULL CHECK (owner_type IN ('record','note','lesson','preference','decision','direction','dead_end')),
  owner_id     TEXT    NOT NULL,
  record_id    TEXT    NULL REFERENCES records(id) ON DELETE CASCADE,  -- gesetzt wenn owner_type='record'
  note_id      TEXT    NULL REFERENCES notes(id)   ON DELETE CASCADE,  -- gesetzt wenn owner_type='note'
  note_version INTEGER NULL,
  idx          INTEGER NOT NULL CHECK (idx >= 0),
  start_char   INTEGER NOT NULL,
  end_char     INTEGER NOT NULL,
  text         TEXT    NULL,        -- NULL bei Records: substr(records.text, start_char+1, end_char-start_char)
  token_count  INTEGER NOT NULL,
  embed_status TEXT    NOT NULL DEFAULT 'pending' CHECK (embed_status IN ('pending','done','skipped','failed')),
  embedded_set INTEGER NULL REFERENCES embedding_sets(id),
  space_id     TEXT    NULL,        -- Kopie für Filter in der Vektor-Suche
  CHECK ((owner_type = 'record') = (record_id IS NOT NULL)),
  CHECK ((owner_type = 'note')   = (note_id IS NOT NULL)),
  CHECK (owner_type = 'record' OR text IS NOT NULL),
  CHECK (end_char > start_char),
  UNIQUE (owner_type, owner_id, idx)
) STRICT;
CREATE INDEX idx_chunks_record  ON chunks(record_id) WHERE record_id IS NOT NULL;
CREATE INDEX idx_chunks_note    ON chunks(note_id) WHERE note_id IS NOT NULL;
CREATE INDEX idx_chunks_pending ON chunks(num) WHERE embed_status = 'pending';
```

Records-Text ist unveränderlich, darum speichern Record-Chunks keinen Text (spart ≈ 1 GB bei 1 Mio Records). Notes, Lessons usw. ändern sich; ihre Chunks tragen Text und werden bei jeder neuen Version neu erzeugt (alte Chunks gelöscht). Regeln für Grösse (300–800 Tokens, Überlappung 64) in `04_import.md` §5. Menge: Ø 1,3 Chunks pro Record → 1,3 Mio Zeilen × ≈ 110 B ≈ **145 MB**.

### 9.2 FTS5-Tabellen

```sql
-- Records: Inhalt aus einer View, damit nur sichtbare Records indexiert und 'rebuild' korrekt ist
CREATE VIEW records_fts_src AS
  SELECT num, text FROM records WHERE is_current = 1 AND hidden = 0;

CREATE VIRTUAL TABLE fts_records USING fts5(
  text,
  content = 'records_fts_src',
  content_rowid = 'num',
  tokenize = "unicode61 remove_diacritics 2 tokenchars '_'",
  prefix = '2 3'
);

CREATE TRIGGER records_fts_ai AFTER INSERT ON records
WHEN NEW.is_current = 1 AND NEW.hidden = 0
BEGIN
  INSERT INTO fts_records(rowid, text) VALUES (NEW.num, NEW.text);
END;

CREATE TRIGGER records_fts_ad AFTER DELETE ON records
WHEN OLD.is_current = 1 AND OLD.hidden = 0
BEGIN
  INSERT INTO fts_records(fts_records, rowid, text) VALUES ('delete', OLD.num, OLD.text);
END;

CREATE TRIGGER records_fts_au AFTER UPDATE OF is_current, hidden ON records
WHEN (OLD.is_current = 1 AND OLD.hidden = 0) <> (NEW.is_current = 1 AND NEW.hidden = 0)
BEGIN
  INSERT INTO fts_records(fts_records, rowid, text)
    SELECT 'delete', OLD.num, OLD.text WHERE OLD.is_current = 1 AND OLD.hidden = 0;
  INSERT INTO fts_records(rowid, text)
    SELECT NEW.num, NEW.text WHERE NEW.is_current = 1 AND NEW.hidden = 0;
END;

-- Notes: Titel stärker gewichtet (bm25(fts_notes, 5.0, 1.0))
CREATE VIRTUAL TABLE fts_notes USING fts5(
  title, body_md,
  content = 'notes', content_rowid = 'num',
  tokenize = "unicode61 remove_diacritics 2 tokenchars '_'", prefix = '2 3'
);
CREATE TRIGGER notes_fts_ai AFTER INSERT ON notes BEGIN
  INSERT INTO fts_notes(rowid, title, body_md) VALUES (NEW.num, NEW.title, NEW.body_md);
END;
CREATE TRIGGER notes_fts_ad AFTER DELETE ON notes BEGIN
  INSERT INTO fts_notes(fts_notes, rowid, title, body_md) VALUES ('delete', OLD.num, OLD.title, OLD.body_md);
END;
CREATE TRIGGER notes_fts_au AFTER UPDATE OF title, body_md ON notes BEGIN
  INSERT INTO fts_notes(fts_notes, rowid, title, body_md) VALUES ('delete', OLD.num, OLD.title, OLD.body_md);
  INSERT INTO fts_notes(rowid, title, body_md) VALUES (NEW.num, NEW.title, NEW.body_md);
END;

-- Kleines Gedächtnis (Lessons, Preferences, Decisions, Directions, Dead Ends, Entities): mit eigener Textkopie
CREATE VIRTUAL TABLE fts_memory USING fts5(
  obj_type UNINDEXED, obj_id UNINDEXED, title, body,
  tokenize = "unicode61 remove_diacritics 2 tokenchars '_'", prefix = '2 3'
);
```

`fts_memory` wird von Triggern auf `lessons` (`title`, `rule || ' ' || applies_when || ' ' || mistake || ' ' || correction`), `preferences` (`statement`), `decisions` (`title`, `decision || ' ' || reasoning`), `directions` (`statement`), `dead_ends` (`statement || ' ' || reason`) und `entities` (`name`, `aliases`-Liste + `summary`) gepflegt; je drei Trigger (AI/AD/AU) nach dem Muster oben, Schlüssel `(obj_type, obj_id)`. Die Trigger löschen über `DELETE FROM fts_memory WHERE obj_type = ? AND obj_id = ?` (≤ 100.000 Zeilen, ohne Index akzeptabel, weil nur bei Änderungen).

**Grössen bei 1 Mio Records:** `fts_records` (detail=full, Präfix 2/3) ≈ 45 % des Textvolumens ≈ **340 MB**; `fts_notes` ≈ 25 MB; `fts_memory` ≈ 15 MB. `INSERT INTO fts_records(fts_records) VALUES('optimize')` läuft im Konsolidierungs-Job einmal pro Woche.

### 9.3 Embedding-Generationen

```sql
CREATE TABLE embedding_sets (
  id           INTEGER PRIMARY KEY,             -- Generation 1, 2, …
  provider     TEXT    NOT NULL,                -- 'ollama', 'openai', 'voyage'
  model        TEXT    NOT NULL,                -- 'nomic-embed-text', 'bge-m3'
  dim          INTEGER NOT NULL CHECK (dim IN (256,384,512,768,1024,1536,3072)),
  doc_prefix   TEXT    NULL,                    -- 'search_document: ' (nomic)
  query_prefix TEXT    NULL,                    -- 'search_query: '
  vec_table    TEXT    NOT NULL UNIQUE,         -- 'vec_chunks_g1'
  status       TEXT    NOT NULL CHECK (status IN ('building','active','retired')),
  chunk_count  INTEGER NOT NULL DEFAULT 0,
  created_at   INTEGER NOT NULL,
  activated_at INTEGER NULL
) STRICT;
CREATE UNIQUE INDEX idx_embset_active ON embedding_sets(status) WHERE status = 'active';
```

Pro Generation entsteht eine `vec0`-Tabelle für die Grobsuche (Binär-Quantisierung, Hamming-Distanz) und Zeilen in `chunk_vectors` (int8, zum Nachbewerten):

```sql
CREATE VIRTUAL TABLE vec_chunks_g1 USING vec0(
  chunk_num  INTEGER PRIMARY KEY,
  emb        bit[768],
  owner_type text,          -- Metadaten-Spalte: 'record' | 'note' | …
  space_key  text           -- '' = Unsorted, sonst spc_…
);

CREATE TABLE chunk_vectors (
  set_id    INTEGER NOT NULL REFERENCES embedding_sets(id) ON DELETE CASCADE,
  chunk_num INTEGER NOT NULL REFERENCES chunks(num) ON DELETE CASCADE,
  v_i8      BLOB    NOT NULL,        -- dim Bytes, skalar quantisiert aus dem L2-normierten float-Vektor
  scale     REAL    NOT NULL,        -- Faktor für Rückrechnung (max |x| / 127)
  PRIMARY KEY (set_id, chunk_num)
) STRICT, WITHOUT ROWID;
```

Ablauf einer Vektor-Anfrage: Query-Vektor normieren → `vec_quantize_binary` → `SELECT chunk_num, distance FROM vec_chunks_g1 WHERE emb MATCH ? AND k = 256 AND owner_type = 'record'` → Rust lädt die 256 `v_i8` und rechnet Kosinus exakt nach → nicht erlaubte Spaces (Client-Rechte, `ai_access`) werden **vor** dem Ranking entfernt (k verdoppelt sich bis 1.024, falls danach < 50 übrig) → Top-50 an die Fusion (`05`).

Löschen hält beide Strukturen synchron: `chunk_vectors` per FK-Cascade, die `vec0`-Zeile per Trigger, den der Embedding-Job beim Aktivieren einer Generation neu anlegt:

```sql
CREATE TRIGGER chunks_ad_vec_g1 AFTER DELETE ON chunks
BEGIN DELETE FROM vec_chunks_g1 WHERE chunk_num = OLD.num; END;
```

**Modellwechsel:** Neue Generation `building` → Job `reembed` füllt sie im Hintergrund → bei 100 % in einer Transaktion: alte `retired`, neue `active`, Trigger getauscht → nach 7 Tagen `DROP TABLE vec_chunks_g<alt>` und Löschen der alten `chunk_vectors`. Bis zum Umschalten sucht Recall in der alten Generation.

**Grössen bei 1 Mio Records (1,3 Mio Chunks, 768 dim):** `vec0`-Bit ≈ 96 B/Chunk ≈ 130 MB; `chunk_vectors` ≈ 790 B/Chunk ≈ **1,0 GB**. Grobsuche über 1,3 Mio Bitvektoren ≈ 25–40 ms auf M1, Nachbewerten von 256 Vektoren < 1 ms.

### 9.4 `entity_embeddings`

Für Entity-Resolution (`05` §6): ein Vektor pro Entity, ohne Quantisierung (wenige Zeilen).

```sql
CREATE TABLE entity_embeddings (
  entity_id TEXT    NOT NULL REFERENCES entities(id) ON DELETE CASCADE,
  set_id    INTEGER NOT NULL REFERENCES embedding_sets(id) ON DELETE CASCADE,
  v_f32     BLOB    NOT NULL,     -- dim × 4 Bytes, little endian, L2-normiert
  input_hash BLOB   NOT NULL CHECK (length(input_hash) = 16),  -- ändert sich der Kontext, neu berechnen
  PRIMARY KEY (entity_id, set_id)
) STRICT, WITHOUT ROWID;
```

Menge: 1 Mio Records → ≈ 60.000 Entities × 3 KB ≈ 180 MB. Nächste-Nachbarn-Suche gleichen Typs geschieht in Rust über einen beim Start geladenen Speicher-Index (≤ 60.000 × 768 float = 184 MB; über 100.000 Entities: int8 wie Chunks).

---

## 10. Spaces und Projekte

### 10.1 `spaces`

```sql
CREATE TABLE spaces (
  id          TEXT    PRIMARY KEY CHECK (id GLOB 'spc_*' AND length(id) = 30),
  name        TEXT    NOT NULL UNIQUE COLLATE NOCASE,
  slug        TEXT    NOT NULL UNIQUE,                 -- 'business'
  color       TEXT    NOT NULL CHECK (color GLOB '#[0-9A-F][0-9A-F][0-9A-F][0-9A-F][0-9A-F][0-9A-F]'),
  icon        TEXT    NULL,                            -- Name aus dem eigenen Icon-Satz (08)
  ai_access   TEXT    NOT NULL DEFAULT 'all' CHECK (ai_access IN ('none','local_only','all')),
  sealed      INTEGER NOT NULL DEFAULT 0 CHECK (sealed IN (0,1)),  -- ganze Space = versiegelte Kategorie
  description TEXT    NULL,
  sort        INTEGER NOT NULL DEFAULT 0,
  created_by  TEXT    NOT NULL,
  created_at  INTEGER NOT NULL
) STRICT;
```

Regeln: Ein Space mit Name `Medical` (ohne Gross-/Kleinschreibung) bekommt beim Anlegen `ai_access = 'local_only'` (Rust, Test T-31). Records ohne Space heissen im UI *Unsorted* und haben `space_id IS NULL`; es gibt keine Zeile „Unsorted“. Farben aus der Palette der Grundlage §9.2 (`#7B5CFF`, `#B266FF`, `#FF4FD8`, `#E6E6F0`, `#9A8CFF`, `#4CFF9A`, `#FF6B9E`), Reihenfolge der Vergabe in `08`. Beispiel: `('spc_01JB…', 'Business', 'business', '#7B5CFF', 'briefcase', 'all', 0, NULL, 1, 'ai', 1764575990000)`. Menge: 3–20.

### 10.2 `projects`

```sql
CREATE TABLE projects (
  id          TEXT    PRIMARY KEY CHECK (id GLOB 'prj_*' AND length(id) = 30),
  name        TEXT    NOT NULL,
  slug        TEXT    NOT NULL UNIQUE,
  space_id    TEXT    NULL REFERENCES spaces(id) ON DELETE SET NULL,
  status      TEXT    NOT NULL DEFAULT 'active' CHECK (status IN ('active','paused','done','dropped')),
  description TEXT    NULL,
  path        TEXT    NULL UNIQUE,            -- Projektordner (Claude Code cwd), z. B. '/Users/m/cortex/app'
  entity_id   TEXT    NULL REFERENCES entities(id) ON DELETE SET NULL,   -- Entity vom Typ project
  first_active INTEGER NULL,
  last_active INTEGER NULL,
  created_by  TEXT    NOT NULL,
  created_at  INTEGER NOT NULL
) STRICT;
CREATE INDEX idx_proj_space ON projects(space_id, last_active DESC);
```

`last_active` pflegt ein Trigger `AFTER INSERT ON records` (`UPDATE projects SET last_active = max(coalesce(last_active,0), NEW.created_at) WHERE id = NEW.project_id`) sowie die Klassifikation bei Zuordnungsänderung. Menge: 20–400.

---

## 11. Abgeleitetes Gedächtnis

Alle Tabellen dieses Abschnitts sind abgeleitet. Gemeinsame Spalten: `created_by` (§5), `run_id TEXT NULL REFERENCES derivation_runs(id) ON DELETE SET NULL`, `created_at`, `updated_at`. Jede Änderung einer Zeile in `entities`, `facts`, `lessons`, `preferences`, `decisions`, `directions`, `dead_ends` schreibt per Trigger den alten Stand nach `object_history` (§11.17). Wo der Mensch entschieden hat, steht zusätzlich eine Zeile in `human_overrides` (§11.18).

### 11.1 `derivation_runs`

**Zweck:** Ein Lauf eines Ableitungs-Schritts (Agent, Modell, Prompt, Schema), auf den jedes Ergebnis zeigt (`05` §1.3).

```sql
CREATE TABLE derivation_runs (
  id             TEXT    PRIMARY KEY CHECK (id GLOB 'run_*' AND length(id) = 30),
  step           TEXT    NOT NULL,     -- 'classify','extract_conv','detect_lessons','write_notes','run_schema','assign_folders',…
  agent          TEXT    NOT NULL,     -- 'cortex.lessons@1.4.0', 'plugin:readwise-sync@0.3.1'
  mode           TEXT    NOT NULL CHECK (mode IN ('api','local','no_ai')),
  provider       TEXT    NULL,         -- 'anthropic','openai','google','ollama'
  model          TEXT    NULL,
  prompt_version TEXT    NULL,         -- 'lesson_extract.v3'
  schema_version TEXT    NULL,         -- 'lesson.v2'
  schema_id      TEXT    NULL REFERENCES schemas(id) ON DELETE SET NULL,   -- nur bei run_schema
  scope_json     TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(scope_json)),  -- {"space":"spc_…","from":…,"to":…}
  estimate_json  TEXT    NULL CHECK (estimate_json IS NULL OR json_valid(estimate_json)),
  approved_at    INTEGER NULL,         -- Ja des Menschen (bei Läufen mit Schätzung)
  started_at     INTEGER NOT NULL,
  finished_at    INTEGER NULL,
  input_count    INTEGER NOT NULL DEFAULT 0,
  output_count   INTEGER NOT NULL DEFAULT 0,
  tokens_in      INTEGER NOT NULL DEFAULT 0,
  tokens_cached  INTEGER NOT NULL DEFAULT 0,
  tokens_out     INTEGER NOT NULL DEFAULT 0,
  cost_usd       REAL    NOT NULL DEFAULT 0,
  status         TEXT    NOT NULL CHECK (status IN ('running','ok','partial','failed','cancelled')),
  job_id         TEXT    NULL
) STRICT;
CREATE INDEX idx_runs_step ON derivation_runs(step, started_at DESC);

CREATE VIEW tag_runs AS
  SELECT id, schema_id, scope_json, estimate_json, approved_at, started_at, finished_at,
         input_count, output_count, cost_usd, status, model
  FROM derivation_runs WHERE step = 'run_schema';
```

Beispiel: siehe JSON in `05` §1.3. Menge: bei 1 Mio Records ≈ 60.000 Läufe (Micro-Batches), ≈ 25 MB; Läufe ohne verbleibende Ergebnisse und älter als 1 Jahr fasst die Konsolidierung zu Tages-Sammelzeilen zusammen.

### 11.2 `entity_types`, `entity_type_fields`

```sql
CREATE TABLE entity_types (
  key        TEXT    PRIMARY KEY,   -- eingebaut: 'person','project','company','tool','file','place','concept',
                                    -- 'book','film','meeting','idea','task','article'; eigene: 'typ_<ULID>'
  label      TEXT    NOT NULL,      -- 'Person'
  plural     TEXT    NOT NULL,      -- 'People'
  icon       TEXT    NULL,
  builtin    INTEGER NOT NULL CHECK (builtin IN (0,1)),
  extension_table TEXT NULL CHECK (extension_table IN ('tasks','meetings','reader_items')),
  created_by TEXT    NOT NULL,
  created_at INTEGER NOT NULL
) STRICT;

CREATE TABLE entity_type_fields (
  id         TEXT    PRIMARY KEY CHECK (id GLOB 'fdef_*' AND length(id) = 31),
  type_key   TEXT    NOT NULL REFERENCES entity_types(key) ON DELETE CASCADE,
  field_key  TEXT    NOT NULL CHECK (field_key GLOB '[a-z]*' AND field_key NOT GLOB '*[^a-z0-9_]*'),
  label      TEXT    NOT NULL,
  data_type  TEXT    NOT NULL CHECK (data_type IN ('text','number','date','datetime','bool','select',
                                                     'multi_select','entity_ref','url','rating','duration')),
  options    TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(options)),  -- {"choices":["to read","reading","read"]} / {"ref_type":"person"}
  storage    TEXT    NOT NULL DEFAULT 'eav' CHECK (storage = 'eav' OR storage GLOB 'column:*'),  -- 'column:tasks.due_at'
  sort       INTEGER NOT NULL DEFAULT 0,
  ai_fill    INTEGER NOT NULL DEFAULT 1 CHECK (ai_fill IN (0,1)),   -- KI darf Werte vorschlagen
  created_by TEXT    NOT NULL,
  UNIQUE (type_key, field_key)
) STRICT;
```

Eingebaute Felder (Seed): `book`: author (entity_ref person), year (number), status (select: to read/reading/read), rating (rating 1–5); `person`: role (text), org (entity_ref company), email (text, nie an KI), last_contact (date); `task`: status, due, bucket → `column:tasks.*`; `meeting`: starts, ends, attendees → `column:meetings.*`; `article`: url, site, saved → `column:reader_items.*`. Menge: ≤ 50 Typen, ≤ 500 Felder.

### 11.3 `entities`, `entity_aliases`, `entity_mentions`, `entity_field_values`

```sql
CREATE TABLE entities (
  num           INTEGER PRIMARY KEY,
  id            TEXT    NOT NULL UNIQUE CHECK (id GLOB 'ent_*' AND length(id) = 30),
  type          TEXT    NOT NULL REFERENCES entity_types(key),
  name          TEXT    NOT NULL,
  name_norm     TEXT    NOT NULL,          -- norm_fp_v1(name)
  aliases       TEXT    NOT NULL DEFAULT '[]' CHECK (json_valid(aliases)),  -- Cache aus entity_aliases (Trigger)
  summary       TEXT    NULL,
  first_seen    INTEGER NULL,              -- created_at des ersten Mention-Records
  last_seen     INTEGER NULL,
  mention_count INTEGER NOT NULL DEFAULT 0,
  hub_score     REAL    NOT NULL DEFAULT 0 CHECK (hub_score BETWEEN 0 AND 1),
  space_id      TEXT    NULL REFERENCES spaces(id) ON DELETE SET NULL,
  status        TEXT    NOT NULL DEFAULT 'active' CHECK (status IN ('active','merged','archived')),
  merged_into   TEXT    NULL REFERENCES entities(id),
  is_self       INTEGER NOT NULL DEFAULT 0 CHECK (is_self IN (0,1)),   -- der Mensch selbst ('user' in Facts)
  created_by    TEXT    NOT NULL,
  run_id        TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,
  created_at    INTEGER NOT NULL,
  updated_at    INTEGER NOT NULL,
  CHECK ((status = 'merged') = (merged_into IS NOT NULL))
) STRICT;
CREATE UNIQUE INDEX idx_ent_self ON entities(is_self) WHERE is_self = 1;
CREATE INDEX idx_ent_type_name ON entities(type, name_norm);
CREATE INDEX idx_ent_hub ON entities(hub_score DESC) WHERE status = 'active';
CREATE INDEX idx_ent_last_seen ON entities(last_seen DESC) WHERE status = 'active';

CREATE TABLE entity_aliases (
  entity_id  TEXT NOT NULL REFERENCES entities(id) ON DELETE CASCADE,
  alias      TEXT NOT NULL,
  alias_norm TEXT NOT NULL,
  origin     TEXT NOT NULL CHECK (origin IN ('extracted','user','merge','import')),
  PRIMARY KEY (entity_id, alias_norm)
) STRICT, WITHOUT ROWID;
CREATE INDEX idx_alias_norm ON entity_aliases(alias_norm);

CREATE TABLE entity_mentions (
  entity_id  TEXT    NOT NULL REFERENCES entities(id) ON DELETE CASCADE,
  record_id  TEXT    NOT NULL REFERENCES records(id)  ON DELETE CASCADE,
  start_char INTEGER NULL,
  end_char   INTEGER NULL,
  confidence REAL    NOT NULL DEFAULT 1,
  created_at INTEGER NOT NULL,              -- = records.created_at (für Zeitlinien ohne Join)
  PRIMARY KEY (entity_id, record_id, start_char)
) STRICT, WITHOUT ROWID;
CREATE INDEX idx_mention_record ON entity_mentions(record_id);
CREATE INDEX idx_mention_ent_time ON entity_mentions(entity_id, created_at);

CREATE TABLE entity_field_values (
  entity_id  TEXT    NOT NULL REFERENCES entities(id) ON DELETE CASCADE,
  field_id   TEXT    NOT NULL REFERENCES entity_type_fields(id) ON DELETE CASCADE,
  value_json TEXT    NOT NULL CHECK (json_valid(value_json)),   -- "Ursula K. Le Guin" | 1969 | ["sci-fi"] | {"ref":"ent_…"}
  set_by     TEXT    NOT NULL CHECK (set_by IN ('ai','user','import')),
  confidence REAL    NULL,
  updated_at INTEGER NOT NULL,
  PRIMARY KEY (entity_id, field_id)
) STRICT, WITHOUT ROWID;
```

`entities.aliases`, `mention_count`, `first_seen`, `last_seen` werden per Trigger auf `entity_aliases`/`entity_mentions` gepflegt (`json_group_array` bzw. Zähler ±1). KI-Feldwerte mit `set_by = 'ai'` brauchen Provenance (`object_type = 'entity_field'`, `object_id = entity_id || '#' || field_key`).

Beispiel: `entities('ent_01JC…', 'tool', 'Tauri', 'tauri', '["tauri 2","tauri v2"]', 'Rust desktop framework the user chose over Electron in March 2026.', 1764…, 1764…, 412, 0.71, 'spc_…Building', 'active', NULL, 0, 'ai', 'run_…', …)`.

**Menge bei 1 Mio Records:** ≈ 60.000 Entities (≈ 25 MB), 150.000 Aliases (≈ 10 MB), ≈ 3 Mio Mentions (≈ 270 MB), Feldwerte ≈ 50.000 (≈ 8 MB).

### 11.4 `entity_merges`, `entity_merge_moves`

```sql
CREATE TABLE entity_merges (
  id         INTEGER PRIMARY KEY,
  kept_id    TEXT    NOT NULL REFERENCES entities(id),
  merged_id  TEXT    NOT NULL REFERENCES entities(id),
  score      REAL    NULL,
  method     TEXT    NOT NULL CHECK (method IN ('auto','llm','user')),
  run_id     TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,
  created_at INTEGER NOT NULL,
  undone_at  INTEGER NULL,
  CHECK (kept_id <> merged_id)
) STRICT;
CREATE TABLE entity_merge_moves (
  merge_id    INTEGER NOT NULL REFERENCES entity_merges(id) ON DELETE CASCADE,
  table_name  TEXT    NOT NULL CHECK (table_name IN ('facts.subject','facts.object','links.from','links.to',
                                        'provenance','entity_mentions','entity_aliases','entity_field_values','taggings','folder_membership')),
  row_key     TEXT    NOT NULL,      -- Primärschlüssel der umgehängten Zeile als JSON
  PRIMARY KEY (merge_id, table_name, row_key)
) STRICT, WITHOUT ROWID;
```

Undo eines Merges hängt exakt die protokollierten Zeilen zurück, setzt `merged.status = 'active'`, `undone_at = now` und schreibt `human_overrides` (`distinct`), damit das Paar nie wieder vorgeschlagen wird.

### 11.5 `facts` (bi-temporal)

```sql
CREATE TABLE facts (
  id                   TEXT    PRIMARY KEY CHECK (id GLOB 'fact_*' AND length(id) = 31),
  subject_entity_id    TEXT    NOT NULL REFERENCES entities(id) ON DELETE CASCADE,
  predicate            TEXT    NOT NULL CHECK (predicate GLOB '[a-z]*' AND predicate NOT GLOB '*[^a-z_]*'),  -- 'prefers','works_at'
  object_text          TEXT    NOT NULL,
  object_entity_id     TEXT    NULL REFERENCES entities(id) ON DELETE SET NULL,
  negated              INTEGER NOT NULL DEFAULT 0 CHECK (negated IN (0,1)),     -- "nutzt Cinema 4D nicht mehr"
  valid_from           INTEGER NULL,            -- Weltzeit Beginn (NULL = unbekannt)
  valid_from_precision TEXT    NOT NULL DEFAULT 'unknown' CHECK (valid_from_precision IN ('instant','day','month','year','unknown')),
  valid_to             INTEGER NULL,            -- Weltzeit Ende, exklusiv (NULL = gilt noch)
  valid_to_precision   TEXT    NOT NULL DEFAULT 'unknown' CHECK (valid_to_precision IN ('instant','day','month','year','unknown')),
  recorded_at          INTEGER NOT NULL,        -- Wissenszeit: wann CORTEX es erfuhr (= created_at des Beleg-Records)
  invalidated_at       INTEGER NULL,            -- Wissenszeit Ende: ab wann CORTEX es nicht mehr glaubt (retracted)
  confidence           REAL    NOT NULL CHECK (confidence BETWEEN 0 AND 1),
  status               TEXT    NOT NULL DEFAULT 'active' CHECK (status IN ('active','superseded','disputed','retracted')),
  superseded_by        TEXT    NULL REFERENCES facts(id) ON DELETE SET NULL,
  asserted_by          TEXT    NOT NULL DEFAULT 'user' CHECK (asserted_by IN ('user','assistant','other','document')),
  temporal_cue         TEXT    NULL,            -- 'since','until','now','no_longer','in', … (05 §5.3)
  strength             REAL    NOT NULL DEFAULT 0.5 CHECK (strength BETWEEN 0 AND 1),
  created_by           TEXT    NOT NULL CHECK (created_by IN ('ai','user')),
  run_id               TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,
  created_at           INTEGER NOT NULL,
  updated_at           INTEGER NOT NULL,
  CHECK (valid_to IS NULL OR valid_from IS NULL OR valid_to >= valid_from),
  CHECK ((status = 'superseded') = (superseded_by IS NOT NULL)),
  CHECK ((status = 'retracted') = (invalidated_at IS NOT NULL)),
  CHECK (superseded_by IS NULL OR superseded_by <> id)
) STRICT;
CREATE INDEX idx_facts_subj_pred ON facts(subject_entity_id, predicate, valid_from);
CREATE INDEX idx_facts_object    ON facts(object_entity_id) WHERE object_entity_id IS NOT NULL;
CREATE INDEX idx_facts_active    ON facts(subject_entity_id, predicate) WHERE status = 'active';
CREATE INDEX idx_facts_disputed  ON facts(created_at) WHERE status = 'disputed';
CREATE INDEX idx_facts_recorded  ON facts(recorded_at);
```

Zustandsmaschine (Durchsetzung in Rust, Abfragen in §15):

| von → nach | Auslöser | Feldwirkung |
|---|---|---|
| (neu) → `active` | Extraktion ohne Konflikt | `recorded_at = created_at des Belegs` |
| `active` → `superseded` | neuer Fact ersetzt ihn (`newer_replaces_older` ≥ 0,8) | `valid_to = neuer.valid_from` (falls bekannt, sonst `neuer.recorded_at`), `superseded_by = neuer.id`, Link `supersedes` neuer → alter |
| `active` → `disputed` (beide) | Urteil unklar | Inbox-Eintrag `fact_dispute` |
| `disputed` → `active`/`superseded`/`retracted` | Mensch entscheidet | `created_by = 'user'` am Gewinner, `human_overrides` |
| `active` → `retracted` | war nie wahr (`older_still_true_newer_wrong` oder Mensch) | `invalidated_at = now`; bleibt im Memory Inspector sichtbar |

Menge bei 1 Mio Records: ≈ 150.000 Facts × ≈ 320 B ≈ **50 MB** + Indizes 25 MB.

### 11.6 `predicate_overrides`

```sql
CREATE TABLE predicate_overrides (
  subject_entity_id TEXT NOT NULL REFERENCES entities(id) ON DELETE CASCADE,
  predicate         TEXT NOT NULL,
  multi_valued      INTEGER NOT NULL CHECK (multi_valued IN (0,1)),   -- 'uses' für Firma X: mehrere gleichzeitig wahr
  created_by        TEXT NOT NULL,
  created_at        INTEGER NOT NULL,
  PRIMARY KEY (subject_entity_id, predicate)
) STRICT, WITHOUT ROWID;
```

### 11.7 `notes`, `note_versions`

```sql
CREATE TABLE notes (
  num             INTEGER PRIMARY KEY,
  id              TEXT    NOT NULL UNIQUE CHECK (id GLOB 'note_*' AND length(id) = 31),
  title           TEXT    NOT NULL,
  slug            TEXT    NOT NULL UNIQUE,         -- 'tauri-vs-electron'
  body_md         TEXT    NOT NULL,                -- aktuelle Version (norm_seal_v1)
  summary         TEXT    NULL,                    -- 1–2 Sätze, oberster Absatz
  space_id        TEXT    NULL REFERENCES spaces(id)   ON DELETE SET NULL,
  project_id      TEXT    NULL REFERENCES projects(id) ON DELETE SET NULL,
  entity_id       TEXT    NULL REFERENCES entities(id) ON DELETE SET NULL,   -- Note über eine Entity
  origin          TEXT    NOT NULL CHECK (origin IN ('generated','human','imported','agent_memory','daily')),
  daily_date      TEXT    NULL UNIQUE,             -- 'YYYY-MM-DD' bei Tagesnotizen
  created_at      INTEGER NOT NULL,
  updated_at      INTEGER NOT NULL,
  hub_score       REAL    NOT NULL DEFAULT 0 CHECK (hub_score BETWEEN 0 AND 1),
  pinned          INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0,1)),
  stale           INTEGER NOT NULL DEFAULT 0 CHECK (stale IN (0,1)),   -- seit letzter Version neues Material
  current_version INTEGER NOT NULL DEFAULT 1,
  created_by      TEXT    NOT NULL,
  run_id          TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,
  file_path       TEXT    NULL UNIQUE,             -- relativ zum Vault: 'Cortex/Building/tauri-vs-electron.md'
  file_hash       BLOB    NULL,                    -- body_hash der zuletzt geschriebenen/gelesenen Datei
  file_mtime_ms   INTEGER NULL,
  strength        REAL    NOT NULL DEFAULT 0.5 CHECK (strength BETWEEN 0 AND 1),
  CHECK ((origin = 'daily') = (daily_date IS NOT NULL))
) STRICT;
CREATE INDEX idx_notes_space   ON notes(space_id, updated_at DESC);
CREATE INDEX idx_notes_project ON notes(project_id, updated_at DESC);
CREATE INDEX idx_notes_hub     ON notes(hub_score DESC);
CREATE INDEX idx_notes_stale   ON notes(updated_at) WHERE stale = 1;
CREATE INDEX idx_notes_entity  ON notes(entity_id) WHERE entity_id IS NOT NULL;

CREATE TABLE note_versions (
  note_id    TEXT    NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
  version    INTEGER NOT NULL CHECK (version >= 1),
  title      TEXT    NOT NULL,
  body_md    TEXT    NOT NULL,
  body_hash  BLOB    NOT NULL CHECK (length(body_hash) = 32),
  author     TEXT    NOT NULL CHECK (author IN ('human','machine')),
  actor      TEXT    NULL,           -- 'cortex.notes@2.1.0', 'agent:claude-code', 'obsidian' (Datei-Änderung)
  run_id     TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,
  via        TEXT    NOT NULL CHECK (via IN ('editor','vault_file','pipeline','mcp','import','merge_conflict')),
  diff_added INTEGER NOT NULL DEFAULT 0,      -- Zeilen
  diff_removed INTEGER NOT NULL DEFAULT 0,
  ledger_seq INTEGER NULL,           -- gesetzt bei author = human oder via = mcp
  created_at INTEGER NOT NULL,
  PRIMARY KEY (note_id, version)
) STRICT, WITHOUT ROWID;
```

**Regeln:** Jede gespeicherte Änderung erzeugt eine neue `note_versions`-Zeile und spiegelt sie in `notes.body_md`. Menschliche Versionen (Editor oder Vault-Datei) und MCP-Schreibzugriffe werden versiegelt (`ledger_entries.object_type = 'note_version'`, erste Version `add`, weitere `amend` mit `refers_to_seq` = Siegel der letzten versiegelten Version). Pipeline-Versionen werden nicht versiegelt. KI-Notes liegen im Vault unter `Cortex/…` (§22.1); Notes des Menschen bleiben an ihrem Ort, die KI ändert diese Dateien nie (Tags und Links der KI stehen nur in der DB). Ein Note-Body verweist auf Belege per Fussnote `[^1]: [[rec_01JF8Z…CD]]`; jede Fussnote hat eine `provenance`-Zeile.

Beispiel: `notes('note_01JD…', 'Tauri vs Electron', 'tauri-vs-electron', '…', 'Chose Tauri in March 2026 for size and Rust backend.', 'spc_…', 'prj_…', 'ent_…', 'generated', NULL, …, 0.64, 0, 1, 7, 'ai', 'run_…', 'Cortex/Building/tauri-vs-electron.md', x'…', …, 0.72)`.

**Menge bei 1 Mio Records:** ≈ 8.000 Notes (Ø 6 KB) ≈ 55 MB; Ø 6 Versionen ≈ 48.000 Versionen ≈ **300 MB**. Die Konsolidierung darf Pipeline-Versionen älter als 90 Tage ausdünnen (behält jede 5. und jede versiegelte), nie menschliche.

### 11.8 `lessons`, `lesson_events`

```sql
CREATE TABLE lessons (
  id                TEXT    PRIMARY KEY CHECK (id GLOB 'les_*' AND length(id) = 30),
  title             TEXT    NOT NULL,                     -- 'Ask before long renders'
  kind              TEXT    NOT NULL DEFAULT 'avoid' CHECK (kind IN ('avoid','keep_doing')),
  mistake           TEXT    NOT NULL DEFAULT '',
  correction        TEXT    NOT NULL DEFAULT '',
  rule              TEXT    NOT NULL,                     -- eine imperative Regel
  applies_when      TEXT    NOT NULL DEFAULT '',
  never_when        TEXT    NOT NULL DEFAULT '',
  examples          TEXT    NOT NULL DEFAULT '[]' CHECK (json_valid(examples)),  -- [{"bad":"…","good":"…","record":"rec_…"}]
  tool_patterns     TEXT    NOT NULL DEFAULT '[]' CHECK (json_valid(tool_patterns)), -- ["Bash:rm -rf *","Bash:blender -b *"] für PreToolUse
  severity          TEXT    NOT NULL CHECK (severity IN ('low','med','high','critical')),
  confidence        REAL    NOT NULL CHECK (confidence BETWEEN 0 AND 1),
  times_corrected   INTEGER NOT NULL DEFAULT 1,           -- wie oft der Mensch es korrigieren musste
  times_triggered   INTEGER NOT NULL DEFAULT 0,
  times_violated    INTEGER NOT NULL DEFAULT 0,
  last_triggered_at INTEGER NULL,
  last_corrected_at INTEGER NULL,
  space_id          TEXT    NULL REFERENCES spaces(id)   ON DELETE SET NULL,   -- NULL = global
  project_id        TEXT    NULL REFERENCES projects(id) ON DELETE SET NULL,
  strength          REAL    NOT NULL DEFAULT 0.6 CHECK (strength BETWEEN 0 AND 1),
  status            TEXT    NOT NULL DEFAULT 'active' CHECK (status IN ('active','archived')),
  merged_into       TEXT    NULL REFERENCES lessons(id),
  created_at        INTEGER NOT NULL,
  updated_at        INTEGER NOT NULL,
  created_by        TEXT    NOT NULL,
  run_id            TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,
  ledger_seq        INTEGER NULL,           -- nur bei expliziter Anlage (correct/UI)
  CHECK (merged_into IS NULL OR status = 'archived')
) STRICT;
CREATE INDEX idx_les_active ON lessons(severity, strength DESC) WHERE status = 'active';
CREATE INDEX idx_les_project ON lessons(project_id) WHERE status = 'active';
CREATE INDEX idx_les_space ON lessons(space_id) WHERE status = 'active';

CREATE TABLE lesson_events (
  id         INTEGER PRIMARY KEY,
  lesson_id  TEXT    NOT NULL REFERENCES lessons(id) ON DELETE CASCADE,
  event      TEXT    NOT NULL CHECK (event IN ('created','corrected_again','triggered','violated','confirmed',
                                               'merged','edited','archived','restored')),
  recall_id  TEXT    NULL REFERENCES recall_log(id) ON DELETE SET NULL,
  record_id  TEXT    NULL REFERENCES records(id)    ON DELETE SET NULL,
  client     TEXT    NULL,             -- 'claude-code'
  at         INTEGER NOT NULL
) STRICT;
CREATE INDEX idx_lesev_lesson ON lesson_events(lesson_id, at DESC);
CREATE INDEX idx_lesev_violated ON lesson_events(at) WHERE event = 'violated';
```

Severity-Regel (`05` §4): `times_corrected ≥ 3` → `critical`; critical-Lessons verlieren nie Stärke (§11.16). Zähler `times_*` und `last_*` pflegt ein Trigger `AFTER INSERT ON lesson_events`. Beispiel: `('les_01JF…', 'Ask before long renders', 'avoid', 'Started a 40-min Cycles render without asking.', 'User: "vor langen Renders immer erst fragen".', 'Before any render or job expected to run longer than 2 minutes, ask the user first.', 'rendering, baking, simulations, batch exports', 'user explicitly said "render now"', '[…]', '["Bash:blender -b *"]', 'critical', 0.93, 3, 41, 0, …, NULL, 'prj_…', 1.0, 'active', NULL, …, 'ai', 'run_…', NULL)`. Menge: 200–3.000 Lessons, Events ≈ 50 pro Lesson und Jahr → < 20 MB.

### 11.9 `preferences`, `decisions`

```sql
CREATE TABLE preferences (
  id         TEXT    PRIMARY KEY CHECK (id GLOB 'pref_*' AND length(id) = 31),
  statement  TEXT    NOT NULL,                 -- 'Answer in German.'
  scope      TEXT    NOT NULL CHECK (scope IN ('global','space','project')),
  scope_id   TEXT    NULL,                     -- spc_… / prj_…
  strength   REAL    NOT NULL DEFAULT 0.6 CHECK (strength BETWEEN 0 AND 1),
  confidence REAL    NOT NULL CHECK (confidence BETWEEN 0 AND 1),
  status     TEXT    NOT NULL DEFAULT 'active' CHECK (status IN ('active','archived')),
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
  created_by TEXT    NOT NULL,
  run_id     TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,
  CHECK ((scope = 'global') = (scope_id IS NULL))
) STRICT;
CREATE INDEX idx_pref_scope ON preferences(scope, scope_id) WHERE status = 'active';

CREATE TABLE decisions (
  id           TEXT    PRIMARY KEY CHECK (id GLOB 'dec_*' AND length(id) = 30),
  title        TEXT    NOT NULL,              -- 'Desktop framework'
  decision     TEXT    NOT NULL,              -- 'Use Tauri 2, not Electron.'
  reasoning    TEXT    NOT NULL DEFAULT '',
  alternatives TEXT    NOT NULL DEFAULT '[]' CHECK (json_valid(alternatives)),  -- [{"option":"Electron","why_not":"bundle size 180 MB"}]
  decided_at   INTEGER NOT NULL,
  decided_at_precision TEXT NOT NULL DEFAULT 'day' CHECK (decided_at_precision IN ('instant','day','month','year')),
  scope        TEXT    NOT NULL CHECK (scope IN ('global','space','project')),
  scope_id     TEXT    NULL,
  status       TEXT    NOT NULL DEFAULT 'active' CHECK (status IN ('active','revisited','reversed','archived')),
  revisited_at INTEGER NULL,
  superseded_by TEXT   NULL REFERENCES decisions(id),
  created_at   INTEGER NOT NULL, updated_at INTEGER NOT NULL,
  created_by   TEXT    NOT NULL,
  run_id       TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,
  ledger_seq   INTEGER NULL                   -- bei decide()/UI
) STRICT;
CREATE INDEX idx_dec_scope ON decisions(scope, scope_id, decided_at DESC) WHERE status = 'active';
```

Menge: Preferences 50–500, Decisions 200–5.000; < 5 MB.

### 11.10 `directions`, `dead_ends`, `outcomes`

```sql
CREATE TABLE directions (
  id          TEXT    PRIMARY KEY CHECK (id GLOB 'dir_*' AND length(id) = 30),
  statement   TEXT    NOT NULL,            -- 'A local proxy could give every app memory without code.'
  kind        TEXT    NOT NULL CHECK (kind IN ('hypothesis','idea','question','plan')),
  space_id    TEXT    NULL REFERENCES spaces(id)   ON DELETE SET NULL,
  project_id  TEXT    NULL REFERENCES projects(id) ON DELETE SET NULL,
  first_seq   INTEGER NOT NULL,            -- Ledger-seq des ersten Belegs (Datum des ersten Auftauchens)
  first_record_id TEXT NULL REFERENCES records(id) ON DELETE SET NULL,
  status      TEXT    NOT NULL DEFAULT 'open' CHECK (status IN ('open','tested','held','failed','dropped')),
  outcome_seq INTEGER NULL,                -- Ledger-seq des letzten Outcomes
  last_seen   INTEGER NULL,                -- letzte Erwähnung (für "forgotten ideas")
  strength    REAL    NOT NULL DEFAULT 0.5,
  created_at  INTEGER NOT NULL, updated_at INTEGER NOT NULL,
  created_by  TEXT    NOT NULL,
  run_id      TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,
  CHECK ((status = 'open') = (outcome_seq IS NULL))
) STRICT;
CREATE INDEX idx_dir_status ON directions(status, last_seen DESC);
CREATE INDEX idx_dir_first ON directions(first_seq);

CREATE TABLE dead_ends (
  id           TEXT    PRIMARY KEY CHECK (id GLOB 'dead_*' AND length(id) = 31),
  statement    TEXT    NOT NULL,           -- 'Electron for the desktop app'
  reason       TEXT    NOT NULL,           -- 'Bundle 180 MB, memory 600 MB idle; rejected 2026-03-04.'
  direction_id TEXT    NULL REFERENCES directions(id) ON DELETE SET NULL,
  space_id     TEXT    NULL REFERENCES spaces(id)   ON DELETE SET NULL,
  project_id   TEXT    NULL REFERENCES projects(id) ON DELETE SET NULL,
  first_seq    INTEGER NOT NULL,
  created_at   INTEGER NOT NULL, updated_at INTEGER NOT NULL,
  created_by   TEXT    NOT NULL,
  run_id       TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL
) STRICT;
CREATE INDEX idx_dead_project ON dead_ends(project_id);

CREATE TABLE outcomes (
  id           TEXT    PRIMARY KEY CHECK (id GLOB 'out_*' AND length(id) = 30),
  direction_id TEXT    NOT NULL REFERENCES directions(id) ON DELETE CASCADE,
  result       TEXT    NOT NULL CHECK (result IN ('implemented','confirmed','refuted','dropped')),
  evidence     TEXT    NOT NULL DEFAULT '[]' CHECK (json_valid(evidence)),   -- ["rec_…"]
  note         TEXT    NULL,
  ledger_seq   INTEGER NOT NULL,           -- jedes Outcome ist ein versiegelter op='outcome'
  detected_by  TEXT    NOT NULL CHECK (detected_by IN ('user','ai','agent')),
  created_at   INTEGER NOT NULL
) STRICT;
CREATE INDEX idx_out_direction ON outcomes(direction_id, created_at);
```

Abbildung Outcome → Direction-Status: `implemented → tested`, `confirmed → held`, `refuted → failed`, `dropped → dropped`. Outcomes ändern die alte Idee nicht; nur `directions.status/outcome_seq` (abgeleitet) werden nachgeführt, die Lebenslinie entsteht aus `first_seq` + allen `outcomes`. Menge: Directions 1.000–20.000, Dead Ends 500–10.000, Outcomes ≈ 20 % der Directions; zusammen < 15 MB.

### 11.11 `links`

```sql
CREATE TABLE links (
  id         TEXT    PRIMARY KEY CHECK (id GLOB 'link_*' AND length(id) = 31),
  from_type  TEXT    NOT NULL,
  from_id    TEXT    NOT NULL,
  to_type    TEXT    NOT NULL,
  to_id      TEXT    NOT NULL,
  rel        TEXT    NOT NULL CHECK (rel IN ('mentions','derived_from','contradicts','supersedes','relates_to',
                                             'part_of','caused','fixed_by')),
  weight     REAL    NOT NULL DEFAULT 1 CHECK (weight > 0),
  origin     TEXT    NOT NULL DEFAULT 'derived' CHECK (origin IN ('derived','wikilink','canvas','user','bridge')),
  meta       TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(meta)),    -- {"canvas":"cnv_…"} / {"bridge_score":0.81}
  created_at INTEGER NOT NULL,
  created_by TEXT    NOT NULL,
  run_id     TEXT    NULL REFERENCES derivation_runs(id) ON DELETE SET NULL,
  UNIQUE (from_type, from_id, to_type, to_id, rel),
  CHECK (NOT (from_type = to_type AND from_id = to_id))
) STRICT;
CREATE INDEX idx_links_to ON links(to_type, to_id, rel);
```

Wikilinks `[[Titel]]` in Notes erzeugen `relates_to` mit `origin = 'wikilink'` (bei jedem Speichern neu berechnet), Pfeile im Canvas `origin = 'canvas'`. `mentions` zwischen Record und Entity werden **nicht** als Link gespeichert (dafür gibt es `entity_mentions`), damit `links` klein bleibt. Menge bei 1 Mio Records: ≈ 400.000 Links ≈ 90 MB.

### 11.12 `provenance`

```sql
CREATE TABLE provenance (
  id          INTEGER PRIMARY KEY,
  object_type TEXT    NOT NULL CHECK (object_type IN ('fact','note','lesson','preference','decision','direction',
                                                       'dead_end','outcome','entity','entity_field','tagging',
                                                       'folder_membership','task','studio_item','link')),
  object_id   TEXT    NOT NULL,
  record_id   TEXT    NOT NULL REFERENCES records(id) ON DELETE CASCADE,
  quote_start INTEGER NULL,       -- Zeichen-Offset in records.text
  quote_end   INTEGER NULL,
  weight      REAL    NOT NULL DEFAULT 1,
  footnote    TEXT    NULL,       -- '1' bei Notes: Fussnoten-Label
  created_at  INTEGER NOT NULL,
  UNIQUE (object_type, object_id, record_id, quote_start),
  CHECK ((quote_start IS NULL) = (quote_end IS NULL)),
  CHECK (quote_end IS NULL OR quote_end > quote_start)
) STRICT;
CREATE INDEX idx_prov_object ON provenance(object_type, object_id);
CREATE INDEX idx_prov_record ON provenance(record_id);
```

Menge bei 1 Mio Records: ≈ 2 Mio Zeilen × ≈ 85 B ≈ **170 MB** + Indizes 120 MB.

### 11.13 `recall_log`, `recall_items`

```sql
CREATE TABLE recall_log (
  id          TEXT    PRIMARY KEY CHECK (id GLOB 'rcl_*' AND length(id) = 30),
  client      TEXT    NOT NULL,          -- 'claude-code', 'cursor', 'proxy:cursor', 'cortex-ui', 'cli'
  client_id   TEXT    NULL REFERENCES agent_clients(id) ON DELETE SET NULL,
  channel     TEXT    NOT NULL CHECK (channel IN ('mcp','hook','proxy','cli','ui','api')),
  tool        TEXT    NOT NULL,          -- 'recall','lessons_for','search','ask','hook:UserPromptSubmit'
  query       TEXT    NULL,              -- leer bei Forget-Scrub
  task        TEXT    NULL,
  project_id  TEXT    NULL REFERENCES projects(id) ON DELETE SET NULL,
  budget_tokens INTEGER NULL,
  returned    TEXT    NOT NULL DEFAULT '[]' CHECK (json_valid(returned)),  -- [{"t":"lesson","id":"les_…","sec":"LESSONS","score":0.92,"tok":31}]
  packed_text TEXT    NULL,              -- exakt gelieferter Text (Transparenz), max 64 KB
  tokens      INTEGER NOT NULL DEFAULT 0,
  withheld_count INTEGER NOT NULL DEFAULT 0,
  latency_ms  INTEGER NOT NULL,
  created_at  INTEGER NOT NULL,
  helpful     INTEGER NULL CHECK (helpful IN (0,1))
) STRICT;
CREATE INDEX idx_rcl_created ON recall_log(created_at DESC);
CREATE INDEX idx_rcl_client  ON recall_log(client, created_at DESC);

CREATE TABLE recall_items (
  recall_id   TEXT    NOT NULL REFERENCES recall_log(id) ON DELETE CASCADE,
  rank        INTEGER NOT NULL,
  object_type TEXT    NOT NULL,
  object_id   TEXT    NOT NULL,
  section     TEXT    NOT NULL CHECK (section IN ('LESSONS','PREFERENCES','DECISIONS','DEAD_ENDS','CONTEXT','EVIDENCE')),
  score       REAL    NOT NULL,
  tokens      INTEGER NOT NULL,
  PRIMARY KEY (recall_id, rank)
) STRICT, WITHOUT ROWID;
CREATE INDEX idx_rcli_object ON recall_items(object_type, object_id);
```

`returned` ist die kompakte Kopie für die Recall-Log-Ansicht; `recall_items` dient Zählungen („Lesson X wurde 41× eingespielt“) und dem Forget-Scrub. Aufbewahrung: `packed_text` 90 Tage (Setting `recall.keep_text_days`), Zeilen 2 Jahre. Menge: 200–2.000 Abrufe/Tag; 1 Jahr ≈ 400.000 Zeilen ≈ 300 MB mit Text, Items ≈ 8 Mio Zeilen ≈ 450 MB. Die Konsolidierung verdichtet Items älter als 1 Jahr zu Monatszählern in `memory_strength` (§11.16).

### 11.14 `llm_cache`, `llm_cache_inputs`

```sql
CREATE TABLE llm_cache (
  key           BLOB    PRIMARY KEY CHECK (length(key) = 32),   -- sha256(step ‖ prompt_version ‖ schema_version ‖ model ‖ input_hash)
  step          TEXT    NOT NULL,
  model         TEXT    NOT NULL,
  response_json TEXT    NOT NULL CHECK (json_valid(response_json)),
  created_at    INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE TABLE llm_cache_inputs (
  key       BLOB NOT NULL REFERENCES llm_cache(key) ON DELETE CASCADE,
  record_id TEXT NOT NULL REFERENCES records(id) ON DELETE CASCADE,
  PRIMARY KEY (key, record_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX idx_llmin_record ON llm_cache_inputs(record_id);
-- Forget: Cache-Antworten, deren Eingabe einen vergessenen Record enthielt, verschwinden mit
CREATE TRIGGER llm_cache_inputs_ad AFTER DELETE ON llm_cache_inputs
BEGIN DELETE FROM llm_cache WHERE key = OLD.key; END;
```

Menge: ≈ 1 Zeile pro Conversation und Schritt; 1 Mio Records → ≈ 150.000 Zeilen ≈ 400 MB. Einträge älter als 180 Tage ohne Treffer löscht die Konsolidierung.

### 11.15 `human_overrides`

```sql
CREATE TABLE human_overrides (
  id          INTEGER PRIMARY KEY,
  object_type TEXT    NOT NULL,
  object_id   TEXT    NOT NULL,
  field       TEXT    NOT NULL,        -- 'space', 'status', 'distinct_from', 'deleted', 'rule'
  value       TEXT    NULL,            -- 'spc_…', 'retracted', 'ent_…'
  created_at  INTEGER NOT NULL,
  UNIQUE (object_type, object_id, field, value)
) STRICT;
CREATE INDEX idx_ho_object ON human_overrides(object_type, object_id);
```

Jeder Ableitungs-Job prüft vor dem Schreiben gegen diese Tabelle; ein gelöschtes KI-Objekt (`field = 'deleted'`) wird mit identischem Inhalt (Fingerprint in `value`) nie neu angelegt.

### 11.16 `memory_strength`

```sql
CREATE TABLE memory_strength (
  object_type     TEXT    NOT NULL,
  object_id       TEXT    NOT NULL,
  recalls_total   INTEGER NOT NULL DEFAULT 0,
  helpful_total   INTEGER NOT NULL DEFAULT 0,
  unhelpful_total INTEGER NOT NULL DEFAULT 0,
  monthly         TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(monthly)),  -- {"2026-11":41,"2026-12":3}
  last_recalled_at INTEGER NULL,
  last_decay_at   INTEGER NOT NULL,
  PRIMARY KEY (object_type, object_id)
) STRICT, WITHOUT ROWID;
```

Die Stärke selbst steht als `strength` in der Objekt-Tabelle (Index-fähig). Formel (`05` §5.8): `strength ← min(1, strength + 0,05)` bei hilfreichem Abruf, `+0,08` bei Bestätigung durch den Menschen; täglich `strength ← strength × 0,5^(Δt / 180 Tage)`, Untergrenze 0,05; Lessons mit `severity = 'critical'` werden nie abgeschwächt (CHECK in Rust, Test T-27).

### 11.17 `object_history`

```sql
CREATE TABLE object_history (
  id          INTEGER PRIMARY KEY,
  object_type TEXT    NOT NULL,
  object_id   TEXT    NOT NULL,
  changed_at  INTEGER NOT NULL,     -- Zeitpunkt der Änderung (= updated_at der neuen Fassung)
  op          TEXT    NOT NULL CHECK (op IN ('update','delete')),
  old_json    TEXT    NOT NULL CHECK (json_valid(old_json))   -- komplette alte Zeile
) STRICT;
CREATE INDEX idx_hist_object ON object_history(object_type, object_id, changed_at);

-- Muster (ebenso für entities, lessons, preferences, decisions, directions, dead_ends):
CREATE TRIGGER facts_au_history AFTER UPDATE ON facts
BEGIN
  INSERT INTO object_history(object_type, object_id, changed_at, op, old_json)
  VALUES ('fact', OLD.id, NEW.updated_at, 'update', json_object(
    'id',OLD.id,'subject_entity_id',OLD.subject_entity_id,'predicate',OLD.predicate,
    'object_text',OLD.object_text,'object_entity_id',OLD.object_entity_id,'negated',OLD.negated,
    'valid_from',OLD.valid_from,'valid_from_precision',OLD.valid_from_precision,
    'valid_to',OLD.valid_to,'valid_to_precision',OLD.valid_to_precision,
    'recorded_at',OLD.recorded_at,'invalidated_at',OLD.invalidated_at,'confidence',OLD.confidence,
    'status',OLD.status,'superseded_by',OLD.superseded_by,'created_by',OLD.created_by,
    'updated_at',OLD.updated_at));
END;
CREATE TRIGGER facts_ad_history AFTER DELETE ON facts
BEGIN
  INSERT INTO object_history(object_type, object_id, changed_at, op, old_json)
  VALUES ('fact', OLD.id, (SELECT coalesce(max(changed_at), OLD.updated_at) FROM object_history), 'delete',
          json_object('id', OLD.id, 'status', OLD.status));
END;
```

`object_history` liefert die Wissenszeit-Abfragen (§15.3) und den sichtbaren Verlauf in der Detail-Spalte. Forget löscht die History der betroffenen Objekte mit (§20). Menge: ≈ 1,5 Zeilen pro abgeleitetem Objekt und Jahr; < 100 MB.

---

## 12.–14. Organisation, Superset, Betrieb (Kurzreferenz)

> Diese Tabellen folgen denselben Konventionen (STRICT, Präfix-IDs, `created_by`, `run_id`, Zeiten in ms). Das vollständige DDL wird in Migration 0006–0008 nach diesem Muster ergänzt; Spalten unten sind verbindlich.

| Tabelle | Pflichtspalten | Zweck |
|---|---|---|
| `folders` | `id fld_`, `name`, `parent_id`, `space_id`, `origin ('ai','user','merge')`, `entry_count`, `color`, `sort`, `merged_into` | Auto-Ordner der Sidebar (FOLDERS) |
| `folder_membership` | `folder_id`, `object_type`, `object_id`, `created_by`, `run_id`, `confidence`; PK (folder_id, object_type, object_id) | Zuordnung, Undo über `action_log` |
| `schemas`, `schema_labels` | `id sch_`, `name`, `description`, `created_by` · `id lbl_`, `schema_id`, `label`, `description`, `sort` | Tagging-Schemas |
| `tags`, `taggings` | `id tag_`, `name UNIQUE NOCASE`, `label_id NULL` · `tag_id`, `object_type`, `object_id`, `run_id`, `confidence`, `created_by` | freie Tags und Schema-Labels |
| `collections` | `id col_`, `name`, `type_key`, `filter_json`, `view ('table','board','calendar','gallery','list')`, `view_config` | Collections (Ansichten auf Entities) |
| `tasks` | `entity_id PK → entities`, `status ('suggested','open','done','dropped')`, `bucket ('today','upcoming','someday')`, `due_at`, `due_tz_min`, `remind_at`, `done_at`, `origin_record_id` | Erweiterung des Typs `task` |
| `meetings` | `entity_id PK`, `conversation_id`, `calendar_event_id`, `audio_attachment_id`, `started_at`, `ended_at`, `consent_reminder_at`, `status` | Erweiterung des Typs `meeting` |
| `reader_items`, `highlights` | `entity_id PK`, `url`, `site`, `saved_at`, `read_at`, `progress`, `attachment_id` · `id hl_`, `reader_item_id`, `record_id` (Highlight = Record), `anchor_json`, `note_record_id` | Reader |
| `review_cards`, `review_log` | `id card_`, `kind`, `object_type`, `object_id`, `front`, `back`, `due_at`, `interval_days`, `ease`, `reps`, `lapses` · `card_id`, `grade`, `at` | Daily Review, Lernkarten |
| `calendar_events` | `id cal_`, `ek_identifier UNIQUE`, `title`, `starts_at`, `ends_at`, `tz_min`, `attendees_json` | EventKit-Cache |
| `journal_days` | `day PK`, `mood (-2..2)`, `location_text`, `photos_json`, `daily_note_id` | Journal |
| `canvases`, `canvas_cards` | `id cnv_`, `name`, `file_path UNIQUE` · `canvas_id`, `card_key`, `object_type`, `object_id` | Index der `.canvas`-Dateien (Datei ist führend) |
| `screen_captures` (+ `fts_screen`) | `id`, `captured_at`, `app_bundle`, `window_title`, `text`, `text_fp`, `expires_at` | Screen Memory, **nicht** versiegelt, Retention-Löschung |
| `studio_items`, `publish_sites` | `id std_`, `kind`, `selection_json`, `attachment_id` · `id pub_`, `note_ids_json`, `with_proofs` | Studio, Publish |
| `exclusion_rules` | `id exc_`, `kind`, `pattern`, `action ('keep_out','hide')`, `scope`, `retroactive`, `hits`, `ledger_seq` | Ausschlüsse (`04` §10) |
| `inbox_items` | `id inb_`, `kind`, `object_type`, `object_id`, `payload_json`, `status ('open','resolved','dismissed','snoozed')`, `priority` | Inbox |
| `action_log` | `id act_`, `actor`, `command`, `params_json`, `inverse_json`, `banner_text`, `created_at`, `undone_at` | Undo für Talk-to-it und UI |
| `jobs` | Grundlage §3 + `dedupe_key` (UNIQUE solange aktiv), `checkpoint`, `progress_detail`, `attempts`, `max_attempts`, `next_run_at`, `lease_owner`, `lease_until`, `error_kind`, `parent_job_id`, Status §5 | Job-Queue (`04` §8) |
| `settings` | `key PK`, `value JSON`, `updated_at` | Einstellungen |
| `saved_tables` | Grundlage §3 + `updated_at` | Saved Tables |
| `agent_clients`, `agent_space_permissions`, `agent_tokens`, `agent_approvals` | Spalten laut `07` §2.2–2.4 (approval, fingerprint, locality; access `none/read/write`; token_hash) | Agenten-Freigaben |
| `ai_accounts`, `ai_usage` | `id acc_`, `provider`, `billing ('metered','quota','free_local')`, `monthly_cap` · `account_id`, `at`, `step`, `tokens_in/out`, `cost_usd` | Budget-Wächter (`05` §2) |
| `plugins`, `plugin_state` | `id plg_`, `manifest_json`, `granted_json`, `enabled` · `plugin_id`, `key`, `value` | Plugin-API |
| `sync_devices`, `sync_state` | `id dev_`, `public_key`, `revoked` · `device_id`, `last_pushed_seq`, `last_pulled_seq`, `cursor_json` | Sync (`02`) |
| `forget_log` | `id frg_`, `scope`, `counts_json`, `tombstone_seq`, `created_at` (kein Inhalt) | Nachweis von Forgets |
| `space_stats`, `activity_buckets` | `space_key PK`, `record_count`, `note_count` · PK (`local_day`, `hour`, `space_key`, `speaker`, `kind_key`, `author`), `n` | Zähler-Caches per Trigger (nur sichtbare Records) |

---

## 15. Bi-temporale Abfragen

**Was galt am 1.3.2026 (nach heutigem Wissen)?**
```sql
SELECT f.* FROM facts f
WHERE f.subject_entity_id = :ent AND f.status IN ('active','superseded')
  AND (f.valid_from IS NULL OR f.valid_from <= :t)          -- :t = 2026-03-01T00:00 lokal in ms
  AND (f.valid_to   IS NULL OR f.valid_to   >  :t);
```
Beispiel: A „user prefers Electron“ `valid_from 2025-11 (month)`, `valid_to 2026-03-04`, `superseded`; B „user prefers Tauri“ `valid_from 2026-03-04`. Am 1.3.2026 → A; am 5.3.2026 → B.

**Was glaubte CORTEX am Stichtag K über die Zeit T?** Zustand zu K = aktuelle Zeile, ausser es gibt eine History-Zeile mit `changed_at > K`; dann gilt die früheste solche `old_json`:
```sql
WITH cand AS (SELECT * FROM facts WHERE subject_entity_id = :ent AND recorded_at <= :k),
asof AS (
  SELECT c.id, coalesce((SELECT h.old_json FROM object_history h
                         WHERE h.object_type='fact' AND h.object_id=c.id AND h.changed_at > :k
                         ORDER BY h.changed_at LIMIT 1), json_object('valid_from',c.valid_from,'valid_to',c.valid_to,
                         'status',c.status,'invalidated_at',c.invalidated_at,'object_text',c.object_text)) AS j
  FROM cand c)
SELECT id, json_extract(j,'$.object_text') FROM asof
WHERE json_extract(j,'$.status') <> 'retracted'
  AND coalesce(json_extract(j,'$.valid_from'), 0) <= :t
  AND (json_extract(j,'$.valid_to') IS NULL OR json_extract(j,'$.valid_to') > :t);
```
Ziel < 20 ms (Index `idx_facts_subj_pred`, `idx_hist_object`).

## 16. Provenance und Authorship

```sql
-- Belege einer Note mit Zitat
SELECT p.footnote, r.id, substr(r.text, p.quote_start+1, p.quote_end-p.quote_start) AS quote, r.created_at, r.verified
FROM provenance p JOIN records r ON r.id = p.record_id
WHERE p.object_type='note' AND p.object_id=:note ORDER BY p.footnote;          -- < 10 ms

-- Was hat der Mensch aus KI-Antworten gemacht (pro Projekt)?
SELECT reaction, count(*) FROM records
WHERE project_id=:p AND speaker='assistant' AND is_current=1 AND hidden=0 GROUP BY reaction;  -- < 40 ms
```

## 19. Häufige Abfragen (Ziel bei 1 Mio Records, M1)

| # | Abfrage | Ziel | Index |
|---|---|---|---|
| 19.1 | Suche: `SELECT r.id, snippet(fts_records,0,'','','…',12), bm25(fts_records) FROM fts_records JOIN records r ON r.num=fts_records.rowid WHERE fts_records MATCH :q AND (:space IS NULL OR r.space_id=:space) ORDER BY bm25(fts_records) LIMIT 50` (+ `fts_notes`, `fts_memory` parallel) | < 150 ms | FTS5, `records.num` |
| 19.2 | Timeline Projekt: `… WHERE project_id=:p AND created_at BETWEEN :a AND :b AND is_current=1 AND hidden=0 ORDER BY created_at` | < 50 ms | `idx_rec_proj_created` |
| 19.3 | Hubs: `SELECT id,title,hub_score FROM notes ORDER BY hub_score DESC LIMIT 30` | < 5 ms | `idx_notes_hub` |
| 19.4 | Lessons für Task: `fts_memory MATCH :task AND obj_type='lesson'` ∪ aktive Lessons mit `project_id=:p` oder global, sortiert `severity='critical' DESC, strength DESC` | < 30 ms | `idx_les_active`, `idx_les_project` |
| 19.5 | SPACES-Tabelle (`6111 · 23076`): `SELECT s.name, st.note_count, st.record_count FROM spaces s JOIN space_stats st ON st.space_key=s.id ORDER BY s.sort` + Zeile `space_key=''` | < 5 ms | PK `space_stats` |
| 19.6 | Histogramm: `SELECT local_day, sum(n) FROM activity_buckets WHERE local_day BETWEEN :a AND :b GROUP BY local_day` | < 20 ms | PK `activity_buckets` |
| 19.7 | Clock: `SELECT hour, space_key, sum(n) FROM activity_buckets GROUP BY 1,2` | < 30 ms | dito |
| 19.8 | first_mention: `… WHERE fts_records MATCH :q ORDER BY r.created_at LIMIT 1` | < 150 ms | FTS5 |
| 19.9 | Graph 2 Hops: rekursive CTE über `links` (from/to) mit `LIMIT 200` | < 40 ms | UNIQUE `links`, `idx_links_to` |

## 20. Forget auf Datenebene

Eine Transaktion (`BEGIN IMMEDIATE`), vorher Vorschau mit allen Zählungen und Touch ID (`06`):
1. Zielmenge bestimmen (Records inkl. aller Versionen über `version_of`, bei Quelle/Conversation alle Records).
2. Tombstone anhängen (`op='tombstone'`, `payload_json={"type":"forget","seqs":[[a,b],…],"count":n,"scope":"…"}`), `forget_log`-Zeile.
3. `ledger_forget_permit` für alle Ziel-seqs, dann `UPDATE ledger_entries SET salt=NULL, record_id=NULL, object_id=NULL, object_version=NULL, payload_json=NULL, claimed_at=NULL, forgotten_at=:now, forgotten_by_seq=:tomb`; Permits löschen.
4. `DELETE FROM records` (Cascade: chunks → chunk_vectors/vec0-Trigger, aliases, spans, redactions, record_attachments, annotations, mentions, provenance, llm_cache_inputs → llm_cache; FTS-Trigger).
5. Abgeleitete Objekte ohne verbleibende Provenance löschen (inkl. `object_history`), Notes mit entfernten Belegen `stale=1` + Job `write_notes`; `recall_log.query/packed_text/returned` der betroffenen Abrufe leeren, `recall_items` löschen.
6. Verwaiste Anhänge: `wrapped_key=NULL`, Datei löschen (Krypto-Löschung).
7. Nach COMMIT: `PRAGMA wal_checkpoint(TRUNCATE)`, `PRAGMA incremental_vacuum`; Hinweis, welche Backups den Inhalt noch enthalten.
**Bleibt:** Ledger-Zeile mit `content_hash`, `entry_hash`, `sealed_at`, Block unverändert, Tombstone, `forget_log` ohne Inhalt.

**Not mine** ist kein Forget: `conversations.not_mine=1`, Records `hidden=1, hidden_reason='not_mine'` (fallen aus FTS, Vektor-Suche, Zählern), Ledger-System-Eintrag `{"event":"not_mine","conversation":"conv_…"}`; per Undo umkehrbar.

## 21. Backup und Restore

`cortex-backup-YYYYMMDD-HHMMSS.cortexbak` = ZIP (ohne Kompression für die DB): `manifest.json` (`format:"cortex.backup/1"`, `schema_version`, `app_version`, `created_at`, KDF-Parameter, SHA-256 jeder Datei), `db/cortex.db` (per `sqlcipher_export` mit Schlüssel aus Backup-Passwort neu verschlüsselt, `06`), `attachments/`, `vault/` (falls im CORTEX-Ordner). Restore: Manifest und Hashes prüfen → Schema-Version ≤ eigene → Migrationen vorwärts → `Verify ledger` → erst dann aktivieren.

## 22. Export-Formate

**Vault:** `Cortex/<Space>/<Projekt>/<slug>.md` für KI-Notes, `Cortex/Lessons/<slug>.md`, Tagesnotizen nach Obsidian-Daily-Notes-Einstellung. Frontmatter:
```yaml
---
cortex_id: note_01JD8K2M3V6W9X2Y5Z7A8B9CDE
type: note            # note | lesson | daily
space: building
project: cortex-app
created: 2026-03-04T21:14:03+01:00
updated: 2026-11-28T20:20:00+01:00
created_by: ai
sources: [rec_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD]
tags: [tauri, desktop]
cortex_version: 7
---
```
**JSON:** NDJSON pro Tabelle (`records.ndjson`, …), jede Zeile `{"$type":"record","$schema":"cortex.export/1", …Spalten, Hashes hex, Zeiten ISO 8601 mit Offset}`. **CSV:** RFC 4180, UTF-8 mit BOM, CRLF, `records.csv` mit `id,created_at,local_day,speaker,author,kind,space,project,conversation,verified,text`.

## 23. Migrationen

Eigenes System: `migrations/V0001__core.sql … V0008__superset.sql` (per `include_str!`), Tabelle `schema_migrations(version INTEGER PK, name, checksum BLOB, applied_at, duration_ms, app_version)`, `PRAGMA user_version` gespiegelt. Nur vorwärts, jede Migration in einer Transaktion, vorher automatisches Backup. Geänderte Checksumme einer angewendeten Migration → Start verweigert (`E_MIGRATION_TAMPERED`). **23.4** CHECK-Änderungen: neue Tabelle anlegen, kopieren, alte löschen, umbenennen; für `ledger_entries`/`blocks` verboten (nur neue Spalten per `ALTER TABLE ADD COLUMN`). Tests: leer → neueste; Fixture-DB jeder veröffentlichten Version → neueste; Ledger-Verify vor/nach identisch.

---

## Tests & Abnahme

1. Neue DB öffnen → `PRAGMA journal_mode` = `wal`, `foreign_keys` = 1, `secure_delete` = 1, `auto_vacuum` = 2.
2. Falscher Schlüssel → Fehler `E_DB_KEY`, keine Datei verändert.
3. `migrate()` auf leerer DB → `user_version` = höchste Migration, alle Tabellen dieses Dokuments vorhanden.
4. Migration zweimal ausführen → keine Änderung, kein Fehler.
5. Checksumme einer angewendeten Migration ändern → Start bricht mit `E_MIGRATION_TAMPERED` ab.
6. ID-Generator: 10.000 IDs in derselben ms → streng aufsteigend, alle 30 Zeichen, Muster `rec_[0-9A-HJKMNP-TV-Z]{26}`.
7. Insert Record mit `id = 'rec_123'` → CHECK-Fehler.
8. Jeder in `04_import.md` benutzte Quell-`kind` existiert in `source_kinds`.
9. `norm_seal_v1("a\r\nb\r  ")` = `"a\nb"`; `norm_seal_v1` idempotent für 1.000 Zufallstexte inkl. Emojis und Kombinationszeichen.
10. `"é"` und `"é"` → gleicher `text_fp`.
11. `text_fp("Hello  world\r\n")` = `text_fp("hello world")`.
12. Gleicher ChatGPT-Export zweimal → Records-Zahl unverändert, `stats.duplicates` = Anzahl Nachrichten.
13. Re-Export mit 6 neuen Nachrichten → 6 neue Records, `conversation_versions.version = 2`.
14. Gleiche Message-ID, anderer Text → neuer Record `version_of` gesetzt, alter `is_current = 0`, Ledger `amend` mit `refers_to_seq`.
15. Live 14:03:12 und Export 14:03:10.512 gleicher Text → ein Record, eine `record_aliases`-Zeile.
16. WhatsApp: zwei identische Nachrichten in derselben Minute → zwei Records.
17. ChatGPT `create_time 1709583243.5125` → `claimed_at = 1709583243512`.
18. WhatsApp-Zeit 2026-10-25 02:30 (Europe/Zurich, doppelt) → frühere Instanz, Offset +120.
19. `claimed_at` = jetzt + 1 Tag → `claimed_at NULL`, `meta.claimed_at_raw` gesetzt, `created_at = sealed_at`.
20. Record 19:00 Ortszeit Tokio (+540) → `hour = 19`, `local_day` in Tokio-Datum.
21. Watcher holt 1 h alte Session nach → `verified = 0`, Ledger `claimed_at ≠ sealed_at`.
22. Ledger-Insert mit `seq = max+2` → `CORTEX_LEDGER_SEQ`.
23. Ledger-Insert mit falschem `prev_hash` → `CORTEX_LEDGER_PREV`.
24. Ledger-Insert mit `sealed_at` kleiner als Vorgänger → `CORTEX_LEDGER_TIME`.
25. `DELETE FROM ledger_entries WHERE seq = 5` → `CORTEX_LEDGER_APPEND_ONLY`.
26. `UPDATE ledger_entries SET content_hash = …` ohne Permit → Abbruch; mit Permit, aber `content_hash` geändert → Abbruch.
27. Forget eines Records → Ledger-Zeile hat `salt/record_id/payload_json NULL`, `forgotten_by_seq` = Tombstone, Hashes unverändert, `Verify ledger` grün, `ledger_forget_permit` leer.
28. Nach Forget: `fts_records MATCH '<einzigartiges Wort>'` = 0 Treffer, `chunk_vectors`/`vec0`/`provenance`/`llm_cache` ohne Bezug.
29. Fact nur aus vergessenem Record → gelöscht; Note mit diesem Beleg → `stale = 1`.
30. `UPDATE records SET text = 'x'` → `CORTEX_RECORD_IMMUTABLE`; `UPDATE records SET kind='idea'` → erlaubt.
31. Space „medical“ anlegen → `ai_access = 'local_only'`.
32. `UPDATE blocks SET merkle_root = …` auf versiegeltem Block → `CORTEX_BLOCK_IMMUTABLE`; Status `stamped → sealed` → Abbruch.
33. Zweiter offener Block → UNIQUE-Fehler `idx_blocks_one_open`.
34. Zeitzone springt nach Versiegeln von Tag D zurück auf D → neuer Eintrag landet in Block D+1.
35. Record `hidden = 1` setzen → verschwindet aus `fts_records`, `space_stats.record_count` −1; Undo stellt beides wieder her.
36. Redaction „remove“ → `secret_value NULL`, `records.text` unverändert, Siegel gültig.
37. Fact-Abfrage „1.3.2026“ im Electron/Tauri-Beispiel → Electron; „5.3.2026“ → Tauri.
38. Wissenszeit-Abfrage mit K vor dem Supersede → A ohne `valid_to`.
39. Fact `status='superseded'` ohne `superseded_by` → CHECK-Fehler.
40. Lesson `critical` nach 365 Tagen Decay → `strength` unverändert.
41. Entity-Merge + Undo → alle in `entity_merge_moves` protokollierten Zeilen wieder am Original, `human_overrides` „distinct“.
42. Modellwechsel: neue Generation aktiv, alte Tabelle besteht 7 Tage, Recall läuft während des Baus weiter.
43. Suche 19.1 auf 1 Mio synthetischen Records → p95 < 150 ms; SPACES-Tabelle < 5 ms; Histogramm < 20 ms.
44. Vektor-Grobsuche + Nachbewerten auf 1,3 Mio Chunks → p95 < 60 ms, Recall@10 ≥ 0,95 gegen exakte float-Suche.
45. Backup → Restore auf leerem `CORTEX_HOME` → gleiche Zeilenzahlen, gleiche Ledger-Hashes, Verify grün.
46. Backup mit manipulierter Datei → Restore bricht bei Hash-Prüfung ab.
47. Vault-Export → jede KI-Note hat gültiges Frontmatter mit `cortex_id`; Datei in Obsidian ändern → neue `note_versions`-Zeile `author='human'`, Ledger `amend`.
48. CSV-Export mit Text mit Komma, Anführungszeichen, Zeilenumbruch, Emoji → in Excel/Numbers korrekt, Rundreise ohne Verlust.
49. JSON-Export → jede Zeile validiert gegen `cortex.export/1`.
50. Demo-Akte entfernen → `demo/demo.db` gelöscht, `cortex.db` unverändert (Hash der Datei gleich).
