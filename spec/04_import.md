# 04 – Import (Ingestion)

> Teil der CORTEX-Spezifikation. Baut §4 der Grundlage (`CORTEX_Prompt.md`) vollständig aus. Begriffe, Tabellen und Namen aus der Grundlage gelten unverändert. Verwandte Dateien: `01_vision_prinzipien.md` (Prinzipien), `03_datenmodell.md` (vollständiges Schema), `05_gedaechtnis_recall.md` (alles nach dem Import: Klassifikation, Extraktion, Lessons), `06_siegel_sicherheit.md` (Ledger, Blöcke, Forget, Versiegelte Kategorien), `07_mcp_cli_proxy_technik.md` (MCP, CLI, Proxy, lokale API, Erweiterungs-Pairing), `08_design_bildschirme.md` (Gestaltung der hier genannten Bildschirme), `09_visualisierung_animation.md` (Einflug-Animation „Living files are loading.“).
>
> Diese Datei beschreibt **was** beim Import passiert und **wie genau**. Wo ein Fremdformat nicht sicher dokumentiert ist, steht **„beim Bau verifizieren“** und eine robuste Erkennung, die bei Formatänderungen nicht still falsche Daten erzeugt, sondern den Fall sichtbar macht.

---

## 0. Ziele und harte Regeln der Ingestion

1. **Aufzeichnen kostet keine KI.** Jeder Schritt in dieser Datei läuft ohne Sprachmodell. Einzige optionale Ausnahme: Embeddings (lokal über Ollama oder per API, nur wenn eingeschaltet) und Whisper/OCR (lokal). Import, Redaction, Dedupe, Siegel, Volltextsuche und Graph-Punkte funktionieren auf einem Mac ohne Netz und ohne Modell.
2. **Die Akte zuerst.** Ein Record ist erst dann „da“, wenn er redigiert, gespeichert **und** im Ledger versiegelt ist. Alles Weitere (Chunks, Embeddings, Klassifikation, Extraktion) ist abgeleitet und darf später, mehrfach oder nie laufen.
3. **Nichts verlässt das Gerät.** Kein Parser macht Netzwerkzugriffe, ausser den ausdrücklich genannten (Notion-API, Readwise-API, OneNote/Graph, Webseiten-Abruf, Embedding-API). Jeder dieser Wege erscheint in „What can leave this Mac“ (§12 der Grundlage) und ist standardmässig aus.
4. **Tolerant lesen, ehrlich melden.** Unbekannte Felder werden ignoriert, unbekannte Zeilentypen gezählt (`source.stats.unknown_types`), kaputte Zeilen übersprungen und gezählt. Ein Import endet nie still mit 0 Records: Wenn eine Datei erkannt, aber nichts gelesen wurde, bekommt die Quelle den Zustand `error` mit Code `E_FORMAT_EMPTY` (siehe §18).
5. **Die Worte des Menschen werden nie verändert.** Erlaubt sind nur: Unicode-NFC, Zeilenenden auf `\n`, Entfernen von `\0` und unpaarigen Surrogaten, Kürzen überlanger Maschinen-Ausgaben (mit sichtbarem Hinweis) und das Ersetzen von Secrets durch `‹secret:type›`. Alles andere (Formatierungs-Bereinigung, Markdown-Konvertierung aus HTML) passiert nur bei Quellen, deren Original kein Klartext ist (HTML, ENEX, DOCX, PDF), und das Original bleibt als Anhang verlinkt.
6. **Idempotent.** Jeder Import darf beliebig oft laufen, abbrechen und neu starten. Das Ergebnis ist bit-gleich zu einem einzigen, ununterbrochenen Lauf (Ausnahme: `sealed_at`-Zeitpunkte).
7. **Reihenfolge der Zeit.** Innerhalb einer Quelle wird so importiert, dass ältere Einträge vor neueren versiegelt werden (Dateien nach Änderungsdatum, Exporte nach `claimed_at` sortiert, soweit ohne vollständiges Laden möglich). Das Gehirn „wächst“ so in der richtigen Reihenfolge (siehe `09_visualisierung_animation.md`).

---

## 1. Architektur

### 1.1 Module (Rust, im Kern-Crate, heute `crates/cortex-core/src/ingest/`)

```
ingest/
  mod.rs            -- RecordIn, store(), source_id(), project_id() (existiert aus Phase 1)
  pipeline.rs       -- Stufen S0–S13, Batch-Transaktionen
  queue.rs          -- Job-Queue, Worker, Leases, Backoff
  model.rs          -- NormConversation, NormMessage, NormAttachment (Zwischenmodell)
  normalize.rs      -- Text- und Zeit-Normalisierung
  exclude.rs        -- Ausschlussregeln (Parser + Auswertung)
  dedupe.rs         -- Hashes, Re-Export-Erkennung, Aliase
  authorship.rs     -- human/machine/quoted + Spans
  reaction.rs       -- kept/rejected/revised/followed
  redact.rs         -- (heute crate-root redact.rs, wird hierher verschoben)
  chunk.rs          -- Chunking
  embed.rs          -- Embedding-Jobs
  preclass.rs       -- regelbasierte Vor-Klassifikation (Kind)
  discover.rs       -- Quellen finden (Bring-in-Hub)
  watch.rs          -- Live-Beobachtung (notify/FSEvents, Polling)
  downloads.rs      -- Downloads-Watcher für Request an Export
  archive.rs        -- sichere ZIP-/TAR-Entpackung
  sources/
    claude_code.rs  codex_cli.rs  gemini_cli.rs  antigravity.rs  cursor.rs  windsurf.rs
    claude_export.rs  chatgpt_export.rs  gemini_takeout.rs
    markdown.rs (inkl. Obsidian)  apple_notes.rs  notion.rs  evernote.rs  onenote.rs
    google_docs.rs  google_keep.rs  day_one.rs  docx.rs
    kindle.rs  readwise.rs
    slack.rs  whatsapp.rs  telegram.rs  discord.rs
    voice_memos.rs  pdf.rs  image_ocr.rs  csv.rs  text.rs  web.rs
    browser_ext.rs  quick_capture.rs  mcp_remember.rs  proxy.rs
```

Zwei kleine Hilfsprogramme (Swift, im App-Bundle unter `Contents/Helpers/`) kapseln macOS-Frameworks und sprechen JSON über stdin/stdout:

| Helper | Aufgabe | Eingabe | Ausgabe |
|---|---|---|---|
| `cortex-vision` | OCR (Vision `VNRecognizeTextRequest`, `.accurate`), PDF-Text mit Seiten (PDFKit), PDF-Seiten rendern für OCR | `{"op":"ocr","path":"…","langs":["de-DE","en-US"]}` | `{"ok":true,"blocks":[{"text":"…","conf":0.93,"bbox":[x,y,w,h],"page":1}]}` |
| `cortex-notes` | Apple Notes über JXA/AppleScript lesen | `{"op":"list","since":"2026-01-01T00:00:00Z"}` | `{"ok":true,"notes":[…]}` |

Helper-Aufrufe haben ein Timeout von 120 s pro Datei (OCR) bzw. 300 s (Notes-Liste), bei Überschreitung `E_HELPER_TIMEOUT` (transient, Retry).

### 1.2 Der Importer-Vertrag

```rust
pub enum LiveMode {
    None,                                  // einmaliger Import (Exporte, Dateien)
    FsWatch { paths: Vec<PathBuf>, recursive: bool },
    Poll { every: Duration },              // Apple Notes, Notion-API, Readwise-API, Cursor-DB
    Push,                                  // Proxy, Erweiterung, MCP, Schnellerfassung
}

pub struct Detection {
    pub kind: SourceKind,                  // z. B. SourceKind::ChatgptExport
    pub confidence: f32,                   // 0..1; ≥ 0.9 = automatisch, 0.5–0.9 = nachfragen
    pub label: String,                     // "ChatGPT export (1,284 conversations)"
    pub estimate: Option<Estimate>,        // Records, Bytes, Dauer
}

pub trait Importer: Send + Sync {
    fn kind(&self) -> SourceKind;
    fn parser_version(&self) -> u32;                         // in records.meta.pv
    fn discover(&self, env: &Env) -> Vec<Candidate>;         // Bring-in-Hub
    fn sniff(&self, s: &Sniff) -> Option<Detection>;         // Datei/Ordner erkennen
    fn live(&self) -> LiveMode;
    fn parse(&self, input: &Input, cx: &mut ParseCx) -> Result<(), IngestError>;
}
```

`ParseCx` bietet `cx.conversation(NormConversation)`, `cx.message(NormMessage)`, `cx.attachment(…)`, `cx.checkpoint(Value)`, `cx.progress(done, total)`, `cx.is_cancelled()`, `cx.warn(code, detail)`. Ein Parser schreibt **nie** direkt in die Datenbank. Er erzeugt nur das Zwischenmodell; die Pipeline (S3–S13) ist für alle Quellen identisch.

`Sniff` enthält: Pfad, Dateiname, Grösse, die ersten 64 KiB, bei ZIP die Liste der Einträge (Namen + Grössen, ohne zu entpacken), bei Ordnern die ersten 500 Einträge rekursiv bis Tiefe 3. Erkennung immer nach **Inhalt**, nie nur nach Dateiname.

### 1.3 Zwischenmodell

```rust
pub struct NormConversation {
    pub external_id: String,               // stabile ID der Quelle, sonst abgeleitet (§6.2)
    pub title: Option<String>,
    pub started_at: Option<Ts>, pub ended_at: Option<Ts>,
    pub project_hint: Option<ProjectHint>, // Pfad, Projektname, Notion-Workspace, Slack-Channel …
    pub model: Option<String>,
    pub participants: Vec<Participant>,    // Messenger: alle Personen, is_self markiert
    pub url: Option<String>,               // https://chatgpt.com/c/<id> etc., nur Metadaten
    pub meta: serde_json::Value,
}

pub struct NormMessage {
    pub external_id: Option<String>,       // Nachrichten-ID der Quelle
    pub part: u16,                         // Teil-Index, wenn eine Quellnachricht mehrere Records ergibt
    pub parent_external_id: Option<String>,
    pub speaker: Speaker,                  // user | assistant | machine | other
    pub author_hint: Option<Author>,       // human | machine | quoted | system
    pub display_name: Option<String>,      // Messenger-Absender, Autor eines Zitats
    pub claimed_at: Option<Ts>,            // Zeit laut Quelle
    pub text: String,
    pub kind_hint: Option<Kind>,           // z. B. error bei tool_result.is_error
    pub branch: Branch,                    // Active | Inactive{sibling_of, reason}
    pub reaction_hint: Option<ReactionHint>, // z. B. Thumbs-Feedback aus dem Export
    pub attachments: Vec<NormAttachment>,
    pub location: Option<SourceLocation>,  // Seite, Zeile, Kindle-Position, Heading-Pfad
    pub meta: serde_json::Value,
}
```

`Ts` ist intern `DateTime<Utc>` plus optionaler Original-Offset (`meta.tz = "+01:00"` oder IANA-Name, falls bekannt). Gespeichert wird ausschliesslich RFC 3339 UTC mit Millisekunden (`2026-03-03T20:14:05.000Z`), wie `time::now()` aus Phase 1.

---

## 2. Gemeinsame Pipeline – Schritt für Schritt

Die Pipeline hat 14 Stufen. S0–S2 sind quellenspezifisch, S3–S13 für alle gleich. Die Stufen S3–S9 laufen **in einer SQLite-Transaktion pro Batch**; S10–S13 sind eigene, nachgelagerte Jobs.

```
S0 Discover ─ S1 Acquire ─ S2 Parse ─┬─ S3 Normalize ─ S4 Exclude ─ S5 Dedupe/Re-Export
                                     │   ─ S6 Authorship+Reaction ─ S7 Redaction
                                     │   ─ S8 Record write (+FTS) ─ S9 Ledger entry   [1 Tx pro Batch]
                                     └─ S10 Chunk ─ S11 Embed ─ S12 Pre-classify ─ S13 Handoff §5   [eigene Jobs]
```

### S0 – Discover
- Läuft beim ersten Start (Onboarding), bei jedem App-Start (leichtgewichtig, < 300 ms Budget, nur `stat`-Aufrufe) und auf Knopf „Scan again“ im Bring-in-Hub.
- Jeder Importer liefert `Candidate { kind, path_or_url, label, estimate, needs: Vec<Permission> }`.
- Kandidaten werden in `sources` mit `status = 'discovered'` angelegt, **ohne** etwas zu lesen. Bereits bekannte (gleiches `kind` + `path_or_url`) werden nur aktualisiert (`last_scan_at`).
- Schätzung: Anzahl Dateien und Bytes per `stat`; Records geschätzt mit quellenspezifischen Faktoren (Tabelle in §17.3).

### S1 – Acquire
- **Datei/Ordner**: wird gelesen, wo sie liegt. CORTEX verschiebt, löscht oder verändert nie Dateien des Menschen.
- **Archive** (`.zip`, `.tar`, `.tgz`): Entpacken in `<CORTEX_HOME>/imports/<job_id>/` (Rechte 700) mit `archive.rs`:
  - Pfade mit `..`, absolute Pfade, Laufwerksbuchstaben und Symlinks werden abgelehnt (Eintrag übersprungen, `cx.warn("W_ARCHIVE_UNSAFE_PATH")`).
  - Grenzen: unkomprimiert gesamt ≤ 20 GiB, Einzeldatei ≤ 4 GiB, Kompressionsrate pro Eintrag ≤ 200:1 ab 10 MiB, ≤ 200.000 Einträge. Überschreitung → `E_ARCHIVE_LIMIT` (permanent).
  - Verschachtelte ZIPs (Notion: `Export-….zip` enthält `…-Part-1.zip`) werden bis Tiefe 3 rekursiv entpackt.
  - Dateinamen-Kodierung: ZIP-Flag Bit 11 (UTF-8) beachten; ohne Flag CP437 versuchen, bei ungültigem Ergebnis UTF-8-lossy.
  - Nach Abschluss des Jobs (Erfolg **oder** endgültiger Fehler) wird der Entpack-Ordner gelöscht. Bei Pause bleibt er bestehen (Fortsetzen ohne erneutes Entpacken), bei App-Neustart wird geprüft, ob `imports/<job_id>/.complete` existiert, sonst neu entpackt.
- **Datenbanken fremder Apps** (Cursor, Windsurf, Apple Notes, Voice Memos): **nie** direkt öffnen, während die App schreibt. Stattdessen Kopie der `.vscdb`/`.sqlite` plus `-wal` und `-shm` in `imports/<job_id>/` (atomar: erst alle drei per `clonefile`/Copy, dann prüfen, dass die Grösse der Hauptdatei sich während des Kopierens nicht verändert hat, sonst bis zu 3× wiederholen), dann mit `?mode=ro` öffnen.
- **APIs** (Notion, Readwise, OneNote): Token aus dem macOS-Schlüsselbund (Service `ch.cortex.source.<kind>`), Requests mit `User-Agent: CORTEX/<version>`, Timeout 30 s, Rate-Limits respektieren (`Retry-After`).

### S2 – Parse
- Streaming, wo die Datei gross sein kann (JSONL zeilenweise, ChatGPT-`conversations.json` als Array-Stream, XML mit Pull-Parser `quick-xml`). Speicherziel: ein Parser hält nie mehr als **eine Conversation** plus 64 MiB Puffer im RAM.
- Ein Parser darf eine Conversation **gepuffert** ausgeben (alle Nachrichten, dann Flush), wenn Branch- oder Reaction-Ableitung den ganzen Verlauf braucht (ChatGPT, Claude-Export, Messenger). Live-Quellen geben Nachrichten einzeln aus.
- Kaputte Einheit (JSON-Zeile, Notiz, Nachricht) → überspringen, `cx.warn("W_PARSE_UNIT", detail)`, Zähler `stats.skipped`. Sind > 20 % der Einheiten einer Datei kaputt und mindestens 50 → Datei als `E_FORMAT_DRIFT` markieren (Hinweis im Hub: „This file looks different from what CORTEX expects. Imported X of Y items.“).

### S3 – Normalize
Für jede `NormMessage`:
1. Text: `\r\n` und `\r` → `\n`; Unicode NFC (`cortex_verify::seal::normalize_text`, identisch zum Siegel); `\u{0}` entfernen; unpaarige Surrogate → `\u{FFFD}`; BOM am Textanfang entfernen. Führende/abschliessende Leerzeichen des **gesamten** Texts werden getrimmt, innere Leerzeichen und Einrückungen nie.
2. Eingebettete Binärdaten (`data:image/…;base64,…` > 256 Zeichen, Base64-Blöcke > 4 KiB ohne Leerzeichen) → durch `[binary data: image/png, 182 KB]` ersetzen; das Original wird, wenn es ein Bild ist, als Anhang gespeichert.
3. Länge: `speaker = machine` → max. 2.000 Zeichen (`MACHINE_MAX_CHARS`), sonst max. 60.000 Zeichen (`MAX_CHARS`); Überschuss wird abgeschnitten mit Zeile `… [cut, N characters in the original]`, `records.truncated = 1`. Ausnahme: Dateien (Markdown, PDF, DOCX) werden nicht abgeschnitten, sondern in mehrere Records aufgeteilt (§2.1).
4. Leerer Text nach Normalisierung (nur Whitespace) → Message verwerfen, ausser sie hat Anhänge (dann Text `[attachment: <name>]`).
5. Zeit: `claimed_at` in UTC; fehlt sie, erbt die Message die Zeit der vorherigen Message derselben Conversation + 1 ms (Reihenfolge bleibt), fehlt auch die, `conversation.started_at`, sonst Datei-`mtime`, sonst `NULL` (dann gilt `sealed_at` als einzige Zeit; UI zeigt „date unknown“).
6. Plausibilität: `claimed_at` > jetzt + 5 min → `meta.claimed_at_raw` behalten, `claimed_at = NULL`, Warnung `W_DATE_FUTURE`. `claimed_at` < 1990-01-01 → ebenso, `W_DATE_IMPLAUSIBLE`.
7. `hour`, `weekday` aus der **lokalen** Zeit von `claimed_at` (bzw. `sealed_at`, falls `NULL`), wie `time::hour_weekday`.

### S4 – Exclude
Ausschlussregeln (§10) werden **vor** jedem Speichern ausgewertet. Eine Message, die von einer Regel mit Aktion `keep_out` getroffen wird, wird nicht gespeichert, nicht versiegelt, nicht gezählt ausser in `exclusion_rules.hits` und `sources.stats.excluded`. Aktion `hide` speichert und versiegelt, setzt aber `records.hidden = 1` (wie „Not mine“, §11).

### S5 – Dedupe und Re-Export
Siehe §6 für alle Regeln. Ergebnis pro Message: `New`, `Duplicate(record_id)` (nichts tun ausser Alias anlegen), `NewVersion(of_record_id)` (Text hat sich geändert → neuer Record + Ledger-`amend`).

### S6 – Authorship und Reaction
Siehe §7. Ergebnis: `author` pro Record, optional `authorship_spans`, optional `reaction` (+ Konfidenz).

### S7 – Redaction
Siehe §9. Redaction läuft auf dem normalisierten Text **vor** S8: Das Secret erreicht weder `records.text` noch FTS noch Ledger noch Chunks. Fundstellen gehen in `redactions` (verschlüsselte DB).

### S8 – Record schreiben
- `INSERT INTO records(...)`; FTS-Trigger füllt `fts_records`.
- Conversation anlegen/aktualisieren (`started_at = min`, `ended_at = max`, `title` nur setzen, wenn leer oder wenn die Quelle einen expliziten Titel liefert; Titeländerungen → `conversation_versions`).
- Anhänge: Datei-Kopie nach `<CORTEX_HOME>/attachments/<sha256[0..2]>/<sha256>.<ext>` (inhaltsadressiert, dedupliziert), Zeile in `attachments`.
- `token_count`: schnelle Schätzung `ceil(chars / 4)` beim Schreiben; exakte Zählung erst in S10.

### S9 – Ledger-Eintrag
- Genau ein `ledger_entries`-Eintrag pro neuem Record, `op = 'add'` (oder `'amend'` mit `refers_to_seq` bei `NewVersion`), `author` = Record-Author, `claimed_at` = Record-`claimed_at`, `sealed_at` = jetzt. Inhalt: `ledger::record_content(...)` (Phase 1). Details der Kette in `06_siegel_sicherheit.md`.
- `reaction` im Ledger wird nur gefüllt, wenn sie zum Siegelzeitpunkt bereits feststeht (gepufferte Exporte mit Feedback oder Branch-Information, §7.3). Spätere Ableitungen leben nur in `records.reaction` (abgeleitete Schicht).
- `records.ledger_seq` wird gesetzt.
- System-Einträge der Ingestion (op `note` bzw. `gap`, author `system`): Beginn und Ende jedes Imports (`{"event":"import_started","source":"chatgpt_export","job":812}`), Record-Live-Pausen (`gap`), „Not mine“, neue Ausschlussregeln. Diese haben `record_id = NULL`.

**Batch-Grenzen**: Eine Transaktion umfasst höchstens 500 Records **oder** 250 ms Arbeit, je nachdem was zuerst eintritt, und endet immer an einer Conversation-Grenze, wenn die Conversation gepuffert ist. Der Checkpoint des Jobs (`jobs.checkpoint`) wird **in derselben Transaktion** geschrieben. Damit ist ein Abbruch an jeder Stelle sicher: Entweder ist der Batch komplett mit Checkpoint da, oder gar nicht.

### S10 – Chunks (Job `chunk`)
Siehe §5. Läuft für jeden neuen Record ohne `chunks`, Priorität 40.

### S11 – Embeddings (Job `embed`)
- Nur wenn ein Embedding-Anbieter eingerichtet ist (Settings → Models → Embeddings). Sonst bleiben Chunks `embed_status = 'pending'` und der Job wartet im Zustand `blocked` mit Grund `no_embedding_provider`; die Suche arbeitet dann nur mit FTS5 (siehe `05_gedaechtnis_recall.md`).
- Batches von 64 Chunks; Ollama `POST /api/embed` mit `{"model":"nomic-embed-text","input":[…]}`; bei `nomic-embed-text` wird `search_document: ` vorangestellt (bei Anfragen `search_query: `), bei `bge-m3` nichts.
- Vor dem Text kommt ein **Kontext-Kopf** (nur für das Embedding, nicht gespeichert, ≤ 40 Tokens): `"{conversation.title} · {speaker} · {project}\n"`.
- Welche Chunks eingebettet werden: `speaker IN ('user','assistant','other')` immer; `speaker = 'machine'` nur bei `kind = 'error'` oder wenn Setting `embed_machine_output = true` (Standard `false`, spart bei Claude-Code-Historien ~55 % der Chunks).
- Remote-Embedding-APIs: nur für Records aus Spaces mit `ai_access = 'all'` und nach dem zweiten Prüfschritt aus §12 der Grundlage (`06_siegel_sicherheit.md`). Records ohne Space (*Unsorted*) gelten bis zur Klassifikation als `local_only`.
- Speicherung: `embeddings(chunk_id, model, dim, vector)`, Vektor als Little-Endian `f32`; optionale Quantisierung `int8` (Setting `embedding_storage = 'f32' | 'int8'`, Standard `f32` unter 300.000 Chunks, danach Vorschlag zu `int8`, §17).

### S12 – Vor-Klassifikation (Job `preclass`, ohne KI)
Regelbasiertes `kind` für jeden Record, damit Ansichten sofort Farben/Formen haben, bevor §5 läuft:

| Bedingung (erste zutreffende gewinnt) | `kind` |
|---|---|
| `kind_hint` gesetzt (Parser) | `kind_hint` |
| `speaker = machine` und Text enthält `error`, `Error:`, `Traceback`, `panicked at`, `FAILED`, `exit code [1-9]` in den ersten 400 Zeichen | `error` |
| `speaker = machine` | `log` |
| ≥ 50 % der Zeilen in einem Codeblock (```` ``` ````) oder Datei-Endung Code | `code` |
| `speaker = user` und beginnt mit `nein`, `no`, `nicht so`, `falsch`, `wrong`, `that's not`, `stop`, `wtf`, `[Request interrupted` (Gross/Klein egal, ≤ 12 Zeichen vom Anfang) | `correction` |
| `speaker = user` und beginnt mit oder besteht aus `perfekt`, `perfect`, `genau so`, `exactly`, `great`, `super`, `danke`, `thanks` und ist ≤ 120 Zeichen | `praise` |
| Text endet (nach Trim) mit `?` oder beginnt mit einem Fragewort (`wie`, `was`, `warum`, `wann`, `wo`, `how`, `what`, `why`, `when`, `where`, `can`, `could`, `kannst`) | `question` |
| `speaker = assistant` | `answer` |
| Quelle ist Datei/Notiz | `file` |
| sonst | `idea` bei `author = human` und ≤ 600 Zeichen, sonst `plan` |

Die KI-Klassifikation (§5.1 der Grundlage, `05_gedaechtnis_recall.md`) überschreibt diese Werte später mit Konfidenz; die Vorbelegung bekommt `meta.kind_by = "rules"`.

### S13 – Handoff an die Gedächtnis-Bildung
Nach Abschluss jeder Conversation (gepuffert) bzw. nach 10 Minuten Ruhe in einer Live-Conversation (keine neue Nachricht) wird ein Job `extract_conversation` (Priorität 20) für §5 eingereiht – nur wenn der KI-Modus nicht „No AI“ ist oder lokale Verfahren dafür existieren. Diese Datei endet an dieser Stelle; alles Weitere steht in `05_gedaechtnis_recall.md`.

### 2.1 Datei-Quellen: ein Dokument, mehrere Records
Dokumente (Markdown, PDF, DOCX, Notizen, Webseiten) werden **nicht** als ein Riesen-Record gespeichert, sondern pro Abschnitt:
- Markdown/Notizen/HTML: ein Record pro Überschrift der Ebene 1–3 mit ihrem Inhalt bis zur nächsten gleich- oder höherrangigen Überschrift. Abschnitte < 200 Zeichen werden mit dem Folgeabschnitt zusammengelegt. Abschnitte > 12.000 Zeichen werden an Absatzgrenzen geteilt.
- PDF: ein Record pro Seite, zusammengelegt bis ~2.000 Zeichen, nie über 4 Seiten; `location = {page_from, page_to}`.
- DOCX: wie Markdown nach Überschriften-Styles (`Heading1`…`Heading3`, lokalisierte Namen über `w:styleId` aufgelöst).
- Das Dokument selbst ist eine `conversation` (`external_id` = stabile Dokument-ID, §6.2), die Abschnitte sind ihre Records in Reihenfolge (`meta.section_path = ["Projekt X","Stand"]`).
- Wird ein Dokument geändert, werden nur geänderte Abschnitte als `NewVersion` gespeichert (Abschnitts-Schlüssel = Überschriften-Pfad + Vorkommens-Index; Vergleich über Text-Hash).

---

## 3. Job-Queue

### 3.1 Speicherung
Alle Arbeit läuft über die Tabelle `jobs` (Grundlage §3, ergänzt um die Spalten in „Schema-Ergänzungen“). Es gibt keinen Zustand nur im RAM: Was nicht in `jobs` steht, existiert nach einem Neustart nicht.

| Spalte | Bedeutung |
|---|---|
| `type` | `scan`, `import_source`, `import_file`, `import_export`, `live_tail`, `chunk`, `embed`, `preclass`, `transcribe`, `ocr`, `reembed`, `apply_exclusion`, `not_mine`, `extract_conversation` (→ §5) |
| `priority` | 0–100, höher = zuerst |
| `status` | `queued`, `running`, `paused`, `blocked`, `retry_wait`, `done`, `failed`, `cancelled` |
| `payload` | JSON, typabhängig (z. B. `{"source_id":4,"path":"…/conversations.json"}`) |
| `checkpoint` | JSON, vom Importer geschrieben (z. B. `{"file_index":12,"byte_offset":88213,"last_conv":"c_7f2"}`) |
| `progress` | 0.0–1.0 |
| `progress_detail` | `{"done":4210,"total":18000,"unit":"records","rate":3120.5,"eta_s":5,"current":"Fix build script"}` |
| `attempts` / `max_attempts` | Zähler / Standard 6 |
| `next_run_at` | für `retry_wait` und geplante Jobs |
| `lease_owner`, `lease_until` | Worker-Lease (Prozess-ID + Startzeit), verlängert alle 10 s |
| `error_kind`, `error` | `transient` / `permanent` / `needs_user` + Klartext + Code (§18) |
| `dedupe_key` | verhindert doppelte Jobs, z. B. `chunk:rec:88123`, `import_file:4:/path` (UNIQUE solange `status` nicht `done/failed/cancelled`) |
| `parent_job_id` | `import_source` → viele `import_file` |

### 3.2 Prioritäten

| Priorität | Jobs | Begründung |
|---|---|---|
| 100 | Push-Quellen (Proxy, Erweiterung, MCP `remember`, Schnellerfassung), `live_tail` | Wird gerade geschrieben; jede Verzögerung ist sichtbar und gefährdet „verified“ |
| 90 | `not_mine`, `apply_exclusion` (Ausblenden) | Datenschutz-Wunsch des Menschen sofort umsetzen |
| 80 | vom Menschen gestartete Imports (Bring it in, Drag & Drop, `cortex import`) | Er wartet darauf |
| 60 | Backlog-Imports beim Onboarding / nach „Record Live an“ | gross, aber erwartet |
| 50 | `transcribe`, `ocr` | CPU-schwer, nicht dringend |
| 40 | `chunk` | Voraussetzung für Embeddings |
| 35 | `preclass` | billig |
| 30 | `embed` | teuer, verbessert Suche |
| 20 | `extract_conversation` (§5) | braucht KI-Budget |
| 10 | `reembed` (Modellwechsel), Neu-Verarbeitung | Wartung |

Gleiche Priorität → älteres `created_at` zuerst. **Alterung**: Ein Job, der länger als 30 min wartet, steigt alle 30 min um 5 Punkte, maximal bis 79 (kann nie Live-Aufnahme überholen).

### 3.3 Worker
- **Ein Schreib-Worker** (SQLite hat einen Schreiber). Er führt S3–S9 aus und nimmt Batches aus einem begrenzten Kanal (`tokio::sync::mpsc`, Kapazität 4 Batches = Rückstau bremst die Parser).
- **Parser-Worker**: `min(4, num_cpus - 1)`, jeder bearbeitet einen `import_file`-Job (S1–S2). Bei Live-Jobs reserviert der Pool immer einen Platz (ein Backlog kann Live nie aushungern).
- **CPU-Worker** für `transcribe`/`ocr`: 1 gleichzeitig (Whisper nutzt selbst mehrere Threads), mit `nice`-Priorität niedrig (`setpriority(PRIO_PROCESS, 0, 10)` für den Helper-Prozess).
- **Embed-Worker**: 1, Batches à 64, mit adaptiver Drosselung: Wenn die App im Vordergrund ist und der Mensch interagiert (letzte Eingabe < 5 s), max. 1 Batch/s.
- **Energie**: Auf Akku unter 20 % pausieren `embed`, `transcribe`, `ocr`, `reembed` automatisch (`blocked`, Grund `low_battery`); Live-Aufnahme läuft immer weiter.

### 3.4 Pause, Fortsetzen, Abbrechen
- **Global pausieren** (Menüleiste „Pause processing“ oder `cortex jobs pause`): Setting `jobs.paused = true`; laufende Jobs beenden ihren aktuellen Batch (≤ 250 ms), schreiben den Checkpoint und gehen auf `paused`. **Ausnahme**: Priorität 100 läuft weiter, denn Pause der Verarbeitung ist nicht Pause der Aufzeichnung (die heisst Record Live aus, §12).
- **Pro Quelle pausieren** (Bring-in-Hub): alle Jobs mit `payload.source_id = X` → `paused`.
- **Fortsetzen**: `paused` → `queued`; der Importer bekommt `checkpoint` und springt dorthin (Byte-Offset, Datei-Index, letzte Conversation-ID).
- **Abbrechen** (Cancel): Job → `cancelled`. Bereits gespeicherte Records bleiben (sie sind versiegelt). Der Hub fragt: „Keep the 4,210 entries already brought in?“ – „Keep“ (Standard) oder „Hide them“ (→ `not_mine`-artiges Ausblenden mit Undo). Echtes Löschen nur über Forget (`06_siegel_sicherheit.md`).

### 3.5 Neustart-Sicherheit
Beim Start des Hintergrund-Dienstes:
1. Alle Jobs mit `status = 'running'` und `lease_until < now` → `queued` (`attempts` unverändert, denn ein Absturz ist kein Fehler des Jobs). Hat derselbe Job dreimal hintereinander ohne Fortschritt (Checkpoint unverändert) einen Absturz erlebt → `failed` mit `E_CRASH_LOOP` und Hinweis im Hub; die Quelle wird nicht automatisch neu versucht.
2. Entpack-Ordner ohne `.complete` und ohne zugehörigen aktiven Job → löschen.
3. Live-Cursor (`ingest_cursors`) prüfen: Datei kleiner als `offset` → Datei wurde neu geschrieben → Offset 0, Dedupe verhindert Doppelte. Datei-Inode geändert → ebenso.
4. Für jede Quelle mit `watch = 1` und Record Live an: einmal `live_tail` für alles seit dem letzten Cursor (holt nach, was während der Ausfallzeit geschrieben wurde; diese Records sind `claimed_at` aus der Quelle, `sealed_at` jetzt → je nach Abstand verified oder nicht, §8).

### 3.6 Fehler, Retry, Backoff
- Fehlerklassen: **transient** (I/O `EBUSY`/`EAGAIN`, `SQLITE_BUSY` nach 10 s Timeout, Netzwerk, HTTP 408/429/5xx, Helper-Timeout, Ollama nicht erreichbar), **permanent** (Format, Entschlüsselung, Archiv-Grenze, HTTP 400/404), **needs_user** (HTTP 401/403, fehlende Festplattenvollzugriff-Berechtigung, Automation-Berechtigung verweigert, Passwort-geschütztes ZIP, Identität „wer bin ich“ im Messenger fehlt).
- Transient: `retry_wait` mit `next_run_at = now + min(30 min, 5 s × 2^(attempts-1)) × (1 ± 0,2 Jitter)`; also 5 s, 10 s, 20 s, 40 s, 80 s, 160 s. Bei HTTP 429 mit `Retry-After` gilt dieser Wert (max. 1 h). Nach `max_attempts` → `failed`.
- Permanent: sofort `failed`, kein Retry, Fehler im Hub mit „Show details“ (Datei, Zeile/Eintrag, Code, Klartext) und „Try again“ (setzt `attempts = 0`).
- Needs_user: `blocked`, Hub zeigt eine konkrete Handlung („Grant Full Disk Access“ öffnet `x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles`; „Enter Readwise token“ öffnet das Feld). Nach der Handlung automatisch `queued`.
- Ein fehlgeschlagener Unter-Job (`import_file`) lässt den Eltern-Job (`import_source`) weiterlaufen; der Eltern-Job endet mit Status `done` und `progress_detail.partial = {"failed_files": 2}` → Quelle im Hub `partial`.

---

## 4. Fortschritt und Ereignisse
- Der Dienst sendet Tauri-Events (bzw. SSE auf der lokalen API für CLI/andere Clients, `07_mcp_cli_proxy_technik.md`), gedrosselt auf **4 Hz pro Job**:
  - `ingest://progress` `{job_id, source_id, type, progress, done, total, unit, rate, eta_s, current}`
  - `ingest://record` `{record_id, source_kind, speaker, author, claimed_at, space_id, project_id, verified}` – max. 200/s; bei mehr wird gesammelt (`ingest://records_batch` mit bis zu 2.000 IDs), damit die Einflug-Animation (`09_visualisierung_animation.md`) jeden Punkt einzeln zeigen kann, ohne die Brücke zu überfluten.
  - `ingest://state` `{source_id, status, error?}` bei jedem Zustandswechsel einer Quelle.
- ETA: gleitender Durchschnitt der Rate über die letzten 20 s; erst nach 3 s Laufzeit angezeigt; bei Embeddings separat („Search by meaning: 41 % · about 2 h“).
- `rate` und `total` sind ehrlich: Ist `total` unbekannt (Streaming ohne Vorab-Zählung), zeigt die UI „4,210 entries so far“ statt eines Prozentwerts.

---

## 5. Chunking-Regeln

Chunks sind die Einheit für Embeddings (Grundlage: 300–800 Tokens, überlappend). Tokens werden mit dem Tokenizer des gewählten Embedding-Modells gezählt; ist keiner verfügbar, mit `tiktoken` `cl100k_base` (`tiktoken-rs`), und zur Laufzeit mit Faktor 1,0 übernommen.

| Parameter | Wert |
|---|---|
| Ziel-Grösse | 512 Tokens |
| Minimum | 300 Tokens (ausser der Record selbst ist kürzer) |
| Maximum | 800 Tokens (hart) |
| Überlappung | 64 Tokens (vom Ende des vorigen Chunks, an Satzgrenze ausgerichtet, max. 96) |
| Record ≤ 800 Tokens | genau **ein** Chunk = ganzer Record, keine Überlappung |
| Mindestlänge für Embedding | 4 Tokens; kürzere Records (`ok`, `ja`) bekommen einen Chunk, aber `embed_status = 'skipped_short'` |

**Trennhierarchie** (erste Ebene, die Teile ≤ 800 Tokens ergibt, gewinnt; Teile < 300 werden mit dem Nachbarn verschmolzen, solange ≤ 800):
1. Markdown-Überschriften (`^#{1,6} `)
2. Fenced Code Blocks als unteilbare Einheiten (bis 800 Tokens); längere Codeblöcke an Leerzeilen, dann an Zeilen, die mit `fn `, `def `, `class `, `function `, `pub `, `export ` beginnen
3. Absätze (Leerzeile)
4. Listen-Elemente (`^\s*([-*+]|\d+\.) `)
5. Sätze (Unicode-Satzsegmentierung, `unicode-segmentation`)
6. Harter Schnitt nach 800 Tokens an der letzten Wortgrenze

Jeder Chunk speichert `start_char`/`end_char` im Record-Text (für Hervorhebung der Fundstelle) und `idx` (0-basiert). Platzhalter `‹secret:type›` und `[binary data: …]` bleiben im Chunk-Text, werden nie getrennt (gelten als ein Wort).

**Beispiel**: Ein Assistant-Record mit 2.150 Tokens (Einleitung 120, Codeblock 900, Erklärung 1.130):
- Ebene 1 (keine Überschriften) → Ebene 2: Codeblock 900 > 800 → an Leerzeilen in 480 + 420 geteilt.
- Ergebnis: Chunk 0 = Einleitung 120 + Code-Teil 1 480 = 600; Chunk 1 = Code-Teil 2 420 (+ 64 Überlappung) = 484; Chunk 2–3 = Erklärung an Absätzen 560 + 570 (+ Überlappung). Vier Chunks, alle 300–800.

**Neu-Chunking**: Bei Wechsel des Embedding-Modells mit anderem Tokenizer wird nicht neu gechunkt, solange alle Chunks ≤ 1,15 × 800 Tokens im neuen Tokenizer bleiben; sonst Job `rechunk` (Priorität 10) für die betroffenen Records.

---

## 6. Dedupe und Re-Export-Erkennung

### 6.1 Drei Hash-Ebenen

| Hash | Berechnung | Zweck |
|---|---|---|
| `records.hash` (UNIQUE, besteht) | `SHA-256(source_kind ‖ "|" ‖ dedupe_key)` | exakte Wiederholung derselben Quelle (Re-Import, Live-Tail nach Neustart) |
| `records.text_fp` (neu) | `SHA-256(lowercase(collapse_ws(text_nach_S3_vor_S7)))` als 16-Byte-Präfix | gleicher Inhalt aus anderer Quelle / anderem Export |
| `conversations.fp` (neu) | `SHA-256` über die sortierte Liste der ersten 20 `text_fp` der aktiven Nachrichten + Anzahl | gleiche Conversation, anderer Export |

`dedupe_key` je Quelle:

| Quelle | `dedupe_key` |
|---|---|
| Claude Code | `<uuid>#<part>` (wie Phase 1) |
| Codex CLI | `<session_id>#<line_no>#<part>`; ab Format mit Item-IDs: `<session_id>#<item.id>#<part>` |
| Claude.ai-Export | `<message.uuid>#<part>` |
| ChatGPT-Export | `<conversation_id>#<node_id>#<part>` |
| Gemini Takeout | `<time>#<sha8(title)>` |
| Markdown/Obsidian | `<vault_id>#<relative_path>#<section_key>#<sha8(text)>` |
| Messenger | `<chat_id>#<message_id>`; WhatsApp (keine IDs): `<chat_fp>#<claimed_at>#<sender>#<sha8(text)>#<n>` (n = Vorkommen derselben Kombination) |
| Dateien | `<file_sha256>#<section_key>` |
| Push-Quellen | `<client>#<client_message_id>` oder `<now>#<random48>` (wie `add_manual`) |

`collapse_ws`: alle Whitespace-Folgen → ein Leerzeichen, Trim. Redigierte Texte werden vor S7 gehasht, damit zwei Exporte desselben Secrets denselben `text_fp` haben; der Hash selbst verrät das Secret nicht praktikabel, liegt aber trotzdem nur in der verschlüsselten DB.

### 6.2 Stabile Conversation-IDs
- Quellen mit IDs (Claude Code `sessionId`, ChatGPT `conversation_id`/`id`, Claude.ai `uuid`, Telegram `chat.id`, Slack Channel-ID, Notion Page-ID, Evernote: keine!) → direkt.
- Ohne IDs: Evernote `sha256(title ‖ created)`, WhatsApp `sha256(sortierte Teilnehmernamen ‖ erste Nachricht claimed_at ‖ erste 200 Zeichen)`, Kindle `sha256(Buchtitel-Zeile)`, Dateien `sha256(absoluter Pfad bei Erstimport)` + Rename-Verfolgung (§15.10).

### 6.3 Entscheidungsbaum pro Message

```
hash existiert?                         → Duplicate (nichts tun)
sonst: gibt es in derselben Conversation (gleiche external_id der Conversation, beliebige Quelle
       gleicher Familie, z. B. chatgpt_export + browser_ext:chatgpt) einen Record mit gleicher
       external_id der Message?
   ja, gleicher text_fp                 → Duplicate + record_aliases(record_id, source_id, external_id)
   ja, anderer text_fp                  → NewVersion(of=alter Record): neuer Record, Ledger amend,
                                          records.version_of = alt, alter Record is_current = 0
   nein: gibt es in dieser Conversation einen Record mit gleichem text_fp, gleichem speaker
         und |claimed_at Δ| ≤ 120 s?
       ja                               → Duplicate + Alias (Export ohne Message-IDs vs. Live-Aufnahme)
       nein                             → New
```

Quellen-Familien für die Kreuzprüfung: `{claude_code}`, `{claude_export, browser_ext:claude, proxy:anthropic}`, `{chatgpt_export, browser_ext:chatgpt, proxy:openai}`, `{gemini_takeout, browser_ext:gemini, gemini_cli}`, `{codex_cli}`. Zwischen Familien wird nur über `text_fp` + Zeitfenster geprüft, nie über IDs.

**Welcher Record gewinnt bei Duplikaten aus zwei Quellen?** Immer der **zuerst versiegelte**. Ein Live-Record (verified) wird nie durch einen späteren Export-Record ersetzt; der Export liefert nur einen Alias (und ggf. fehlende Metadaten wie `model`, die in `records.meta.enriched_from` ergänzt werden, nie im Text).

### 6.4 Re-Exporte (Grundlage: „Die neueste Version zählt, die ältere bleibt als Version erhalten.“)
- Ein Export wird als Re-Export erkannt, wenn ≥ 50 % seiner Conversations schon über `external_id` (bzw. `fp`) bekannt sind. Der Hub zeigt dann: „This looks like a newer copy of your ChatGPT export from 3 March 2026. 1,284 conversations known, 37 new, 112 changed.“ und importiert ohne weitere Frage nur Neues und Geändertes.
- Pro Conversation und Export entsteht eine Zeile in `conversation_versions` (Titel, Anzahl Nachrichten, `fp`, Job).
- **Neue Nachrichten** am Ende → `New`.
- **Geänderte Nachrichten** (gleiche ID, anderer Text; bei ChatGPT z. B. bearbeitete Nachrichten, die in älteren Exporten anders aussahen) → `NewVersion`; die UI zeigt den aktuellen Text, ein „2 versions“-Hinweis öffnet die datierten Schichten.
- **Fehlende Nachrichten** (im neuen Export nicht mehr vorhanden, z. B. im Dienst gelöscht) → nichts löschen. Record bekommt `meta.absent_since_export = "<job_id>"`; UI-Hinweis „Removed at the source“. Zählt weiter in Suche und Graph, weil es Teil der Akte ist.
- **Geänderter Titel** → `conversations.title` = neuester, alter Titel in `conversation_versions`.
- **Gelöschte ganze Conversation** → `conversations.meta.absent_since_export`, sonst unverändert.

---

## 7. Authorship und Reaction

### 7.1 Authorship-Grundregeln

| Situation | `speaker` | `author` |
|---|---|---|
| Nachricht, die der Mensch selbst getippt/gesprochen hat | `user` | `human` |
| Antwort eines KI-Modells | `assistant` | `machine` |
| Tool-Aufruf, Tool-Ergebnis, Log, System-Hinweis, injizierter Kontext (`<system-reminder>`, `<environment_context>`, Hook-Ausgaben, Kompaktierungs-Zusammenfassungen) | `machine` | `machine` |
| Nachricht einer anderen Person (Messenger, Kommentar in DOCX, Ko-Autor in Notion) | `other` | `quoted` |
| Highlight aus Buch/Artikel, Webseite, fremdes PDF | `other` | `quoted` |
| Eigene Notiz zu einem Highlight | `user` | `human` |
| Notiz-Quelle, bei der der Mensch im Hub „mine“ gewählt hat | `user` | `human` |
| … „mixed“ gewählt | `user` | `human` + Spans für erkannte Zitate (§7.2) |
| … „others' words“ gewählt | `other` | `quoted` |
| System-Einträge der Ingestion (Import-Start, Gap, Not mine) | – (kein Record) | `system` (nur Ledger) |
| MCP `remember`, Agent-Schreibzugriffe | `assistant` | `machine` (+ `meta.client`) |

Die KI kann nie `human` erzeugen: Push-Endpunkte, die von Agenten genutzt werden (MCP, Proxy-Antworten), setzen `author = machine` serverseitig fest, unabhängig vom Payload.

### 7.2 Passagen innerhalb eines Records (`authorship_spans`)
Ein Record hat einen Haupt-`author`. Zusätzlich können Spans abweichende Autorschaft markieren (`start`, `end` in Zeichen-Offsets des gespeicherten Texts). Erkannt (ohne KI) in `user`-Records:

| Muster | Span-Author | `reason` |
|---|---|---|
| Zeilen, die mit `> ` beginnen (Markdown-Zitat), zusammenhängend | `quoted` | `blockquote` |
| Fenced Code Block mit ≥ 15 Zeilen, der wie Log/Stacktrace aussieht (≥ 30 % Zeilen beginnen mit Zeitstempel `\d{2}:\d{2}:\d{2}`, `at `, `File "`, `  |`, `ERROR`, `WARN`) | `machine` | `pasted_log` |
| Text ≥ 600 Zeichen, der zu ≥ 80 % (5-Gramm-Shingles) mit einem früheren `assistant`-Record derselben Conversation übereinstimmt | `machine` | `pasted_ai_answer` (und Reaction-Signal `revised`/`kept` für den Quell-Record) |
| Zwischen `"""`/`„…“`/`"…"` eingeschlossene Passage ≥ 200 Zeichen | `quoted` | `quotation` |
| Eingefügte E-Mail (Zeilen `From:`/`Von:` + `Subject:`/`Betreff:` am Anfang) | `quoted` | `pasted_email` |

Spans werden beim Import geschrieben (S6), dürfen von §5 und vom Menschen ergänzt werden (`created_by = 'user'|'ai'|'rules'`). Die Origins-Ansicht (`09_visualisierung_animation.md`) färbt Spans getrennt.

### 7.3 Reaction-Ableitung
Reaction gilt nur für Records mit `author = machine` und `speaker = assistant`. Werte: `kept`, `rejected`, `revised`, `followed`, sonst `NULL` (unbekannt – die Normalität, kein Fehler). Gespeichert in `records.reaction` + `records.reaction_conf` (0–1) + `records.reaction_by` (`source`, `rules`, `ai`, `user`).

**Signale mit fester Konfidenz** (stärkstes gewinnt; bei Gleichstand das zeitlich nächste):

| Signal | Reaction | Konfidenz |
|---|---|---|
| Quelle liefert explizites Feedback (ChatGPT `message_feedback.json` thumbsUp/thumbsDown, Claude-Export-Feedback falls vorhanden) | kept / rejected | 1,0 |
| Mensch setzt Reaction im UI | beliebig | 1,0 (`reaction_by = 'user'`) |
| ChatGPT: Antwort liegt auf inaktivem Zweig, weil neu generiert wurde (Geschwister mit gleichem Parent, aktiver Zweig nimmt das andere) | rejected | 0,9 |
| ChatGPT: User-Nachricht wurde bearbeitet (Geschwister-User-Nachricht auf aktivem Pfad) → die Antwort auf die alte Fassung | rejected | 0,7 |
| Claude Code: auf `tool_use` der Antwort folgt `tool_result` mit Ablehnung (`toolDenialKind` gesetzt oder Text beginnt mit `The user doesn't want to proceed`) | rejected | 0,9 |
| Claude Code: `[Request interrupted by user` direkt nach der Antwort | rejected | 0,7 |
| Nächste User-Nachricht (≤ 30 min, gleiche Conversation) beginnt mit Korrektur-Muster (Tabelle S12 `correction`) | rejected | 0,75 |
| Nächste User-Nachricht enthält ≥ 40 % der 5-Gramm-Shingles der Antwort, aber ≥ 15 % eigenen Text | revised | 0,8 |
| Code-Block (≥ 3 Zeilen) der Antwort erscheint später (≤ 7 Tage) wörtlich (whitespace-normalisiert) in einem `Write`/`Edit`-Tool-Input, einer Datei-Quelle oder einer User-Nachricht | kept | 0,85 |
| Antwort enthält nummerierte Schritte oder ≥ 3 Imperativ-Zeilen, und nächste User-Nachricht meldet Umsetzung (`done`, `erledigt`, `hab ich gemacht`, `did that`, `it works now`, `läuft jetzt`, `worked`) | followed | 0,8 |
| Nächste User-Nachricht ist `praise` (S12) | kept | 0,7 |
| Claude Code: nächste User-Nachricht ist Zustimmung (`ja`, `yes`, `go`, `mach`, `do it`, `ok`, `passt`) auf einen Plan ohne Tool-Ausführung | followed | 0,7 |

- Gepufferte Exporte: Reaction wird **vor** dem Siegeln berechnet; mit Konfidenz ≥ 0,8 wandert sie zusätzlich in `ledger_entries.reaction`.
- Live-Quellen: Ein Job `derive_reactions` (Priorität 35) läuft 30 min nach der letzten Nachricht einer Conversation und schreibt nur `records.reaction`.
- Sprachen der Muster: Deutsch und Englisch zum Start, als Datei `ingest/patterns/<lang>.toml` erweiterbar; Spracherkennung per `whatlang` auf der User-Nachricht.
- Die KI-gestützte Verfeinerung (z. B. „hat die Antwort sinngemäss umgesetzt“) gehört in `05_gedaechtnis_recall.md` und setzt `reaction_by = 'ai'`, nie über einen Wert mit `reaction_by = 'source' | 'user'`.

---

## 8. Ehrliche Datierung: `claimed_at` vs. `sealed_at`

### 8.1 Definitionen
- `claimed_at`: Zeitpunkt laut Quelle (Export-Zeitstempel, Datei-Metadaten, Nachrichtenzeit). In `records.created_at` (Phase-1-Name, bleibt) **und** `ledger_entries.claimed_at`. Kann `NULL` sein.
- `sealed_at`: Zeitpunkt, an dem der Ledger-Eintrag geschrieben wurde. Nur in `ledger_entries.sealed_at`. Ab diesem Moment bürgt CORTEX (und nach dem Tagesblock + Zeitstempel ein öffentlicher Dienst, `06_siegel_sicherheit.md`).
- `verified` (neue Spalte `records.verified`, abgeleitet, aber beim Schreiben einmalig gesetzt und danach nie geändert):

```
verified = capture_mode == 'live'
           AND claimed_at IS NOT NULL
           AND abs(sealed_at - claimed_at) <= 300 s
```

`capture_mode` ist `live` nur für: Claude-Code-/Codex-/Gemini-CLI-Watcher bei laufendem Record Live (Datei-Ereignis innerhalb der Sitzung), Proxy, Chrome-Erweiterung, Schnellerfassung, MCP `remember`, `cortex add`, Sprachmemo-Watcher (Datei neu erstellt, während der Watcher lief), Obsidian/Markdown-Watcher (Änderung während der Watcher lief). Alles andere ist `import`.

Folge: Derselbe Claude-Code-Parser erzeugt beim Erst-Import der Historie `verified = 0` und ab dann für neue Nachrichten `verified = 1`. Holt der Dienst nach einem Ausfall von 2 h Nachrichten nach, sind diese `verified = 0` (Abstand > 300 s) – ehrlich, weil CORTEX sie nicht im Moment gesehen hat.

### 8.2 Anzeige (Regeln für `08_design_bildschirme.md`)
- Siegel-Symbol **voll** = `verified = 1`; **hohl** = `verified = 0`.
- Bei `verified = 0` zeigt die Detail-Spalte beide Zeiten: `Claimed 14 Mar 2024, 21:14 · unverified` und `Sealed 2 Dec 2026, 16:40`. Tooltip: „The export says this was written on 14 March 2024. CORTEX can only vouch for it from 2 December 2026, when it was first sealed.“
- Bei `claimed_at = NULL`: „Date unknown · sealed 2 Dec 2026“.
- Zeitliche Ansichten (Clock, Calendar, Timeline …) verwenden `claimed_at` (das „gelebte“ Datum); die Seals-Ansicht und Proofs verwenden ausschliesslich `sealed_at`.
- Proofs für unverifizierte Einträge sagen im Zertifikat wörtlich: „Existed no later than <sealed_at>. Claimed date <claimed_at> is not proven.“

### 8.3 Onboarding-Botschaft
Nach dem ersten Import zeigt der Abschluss-Screen die Zahl: „12,480 entries brought in. 0 are proven from their original date – your record starts proving today. Everything you write from now on is sealed the moment it happens.“ (englische UI-Texte; exakte Gestaltung `08_design_bildschirme.md`).

### 8.4 Zeitzonen
- Quellen mit Offset (`2026-03-03T21:14:05+01:00`) → UTC + `meta.tz = "+01:00"`.
- Quellen ohne Zone (WhatsApp, Kindle, Telegram `date`, Day One hat `timeZone`): Zone = Day-One-Feld, sonst Zeitzone des Macs **zum Zeitpunkt des Imports** (`meta.tz_assumed = "Europe/Zurich"`). Bei Telegram wird `date_unixtime` bevorzugt (eindeutig).
- Sommerzeit-Lücken (lokale Zeit existiert nicht) → +1 h verschieben; doppelte Stunde → frühere Interpretation; beide mit `meta.tz_ambiguous = true`.

---

## 9. Redaction

### 9.1 Ablauf
1. S7 wendet alle aktiven Regeln in fester Reihenfolge an (Tabelle 9.2, von oben nach unten; spezifische vor generischen). Ein bereits ersetzter Bereich (`‹…›`) wird von späteren Regeln nicht mehr angefasst.
2. Jeder Fund wird durch `‹secret:<type>›` ersetzt. Typen: `private_key`, `api_key`, `token`, `password`, `connection_string`, `iban`, `card`, `phone`, `gov_id`, `crypto_key`.
3. Pro Fund eine Zeile in `redactions`: `record_id`, `type`, `value` (Klartext, nur in der verschlüsselten DB), `masked` (erste 4 + `…` + letzte 4 Zeichen, bei Länge < 12 nur `…` + letzte 2), `start`/`end` (Position des Platzhalters im gespeicherten Text), `rule_id`, `decision = NULL`.
4. Allowlist: Ist `SHA-256(value)` in `redaction_allowlist`, wird nicht ersetzt (der Mensch hat „Not a secret“ gesagt).
5. Der Platzhalter ist Teil des versiegelten Texts. Das Secret selbst ist **nie** im Ledger, in FTS, in Chunks, Embeddings, Notes, Logs oder Crash-Reports.

### 9.2 Muster (Rust-`regex`-Syntax, ohne Lookaround; Validierung per Funktion)

| # | Typ | Regex | Validierung |
|---|---|---|---|
| 1 | `private_key` | `-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY(?: BLOCK)?-----[\s\S]*?-----END (?:[A-Z0-9]+ )*PRIVATE KEY(?: BLOCK)?-----` | – (deckt RSA, EC, OPENSSH, ENCRYPTED, PGP PRIVATE KEY BLOCK) |
| 2 | `crypto_key` | `\b(?:xprv|tprv)[1-9A-HJ-NP-Za-km-z]{100,112}\b` | Base58-Zeichensatz |
| 3 | `crypto_key` | `(?i)\b(?:seed|mnemonic|recovery)(?: phrase)?\s*[:=]\s*((?:[a-z]{3,8}\s+){11,23}[a-z]{3,8})\b` (Gruppe 1) | 12/15/18/21/24 Wörter, ≥ 90 % in BIP-39-Wortliste |
| 4 | `api_key` | `\bsk-ant-[A-Za-z0-9_\-]{20,}` | – (Anthropic) |
| 5 | `api_key` | `\bsk-(?:proj-|svcacct-|admin-)?[A-Za-z0-9_\-]{32,}` | – (OpenAI) |
| 6 | `token` | `\b(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{40,})` | – (GitHub) |
| 7 | `token` | `\bglpat-[A-Za-z0-9_\-]{20,}` | – (GitLab) |
| 8 | `api_key` | `\b(?:AKIA|ASIA)[0-9A-Z]{16}\b` | – (AWS Key-ID) |
| 9 | `api_key` | `(?i)aws_secret_access_key\s*[:=]\s*["']?([A-Za-z0-9/+]{40})\b` (Gruppe 1) | – |
| 10 | `api_key` | `\bAIza[0-9A-Za-z_\-]{35}\b` | – (Google API) |
| 11 | `token` | `\bya29\.[0-9A-Za-z_\-]{20,}` | – (Google OAuth) |
| 12 | `token` | `\bxox[baprse]-[A-Za-z0-9-]{10,}` | – (Slack) |
| 13 | `api_key` | `\b(?:sk|rk|pk)_(?:live|test)_[A-Za-z0-9]{20,}` | – (Stripe; `pk_` ist öffentlich, wird trotzdem ersetzt, Typ `api_key`) |
| 14 | `api_key` | `\bSG\.[A-Za-z0-9_\-]{22}\.[A-Za-z0-9_\-]{43}\b` | – (SendGrid) |
| 15 | `token` | `\bnpm_[A-Za-z0-9]{36}\b` | – |
| 16 | `token` | `\bhf_[A-Za-z0-9]{34,}\b` | – (Hugging Face) |
| 17 | `token` | `\b\d{8,10}:[A-Za-z0-9_\-]{35}\b` | – (Telegram-Bot) |
| 18 | `token` | `\b[MN][A-Za-z\d_\-]{23,25}\.[A-Za-z\d_\-]{6}\.[A-Za-z\d_\-]{27,38}\b` | – (Discord-Bot) |
| 19 | `token` | `\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}` | – (JWT) |
| 20 | `token` | `(?i)\b(?:authorization|proxy-authorization)\s*:\s*(?:bearer|basic|token)\s+([A-Za-z0-9._~+/=\-]{16,})` (Gruppe 1) | – |
| 21 | `token` | `(?i)\bbearer\s+([A-Za-z0-9._~+/\-]{24,}=*)` (Gruppe 1) | `high_entropy` |
| 22 | `connection_string` | `\b[a-z][a-z0-9+.\-]{1,20}://[^\s:/@]{1,64}:([^\s@/]{3,128})@[^\s/]+` (Gruppe 1 = Passwort) | Passwort ≠ `password`, ≠ `****`, ≠ `${…}` |
| 23 | `api_key` | `(?i)\bAccountKey=([A-Za-z0-9+/]{60,}={0,2})` (Gruppe 1) | – (Azure Storage) |
| 24 | `password` | `(?i)\b(?:password|passwort|kennwort|passwd|pwd|secret|api[_-]?key|access[_-]?token|auth[_-]?token|client[_-]?secret|private[_-]?key)\b["']?\s*[:=]\s*["']?([^\s"',;‹›]{8,})` (Gruppe 1) | `not_placeholder` (Phase 1) |
| 25 | `password` | `^(?:export\s+)?[A-Z][A-Z0-9_]*(?:KEY|TOKEN|SECRET|PASSWORD|PASS|PWD)\s*=\s*["']?([^\s"'#]{8,})` (Mehrzeilen-Modus, Gruppe 1, `.env`-Zeilen) | `not_placeholder` |
| 26 | `iban` | `\b[A-Z]{2}\d{2}(?: ?[A-Z0-9]{4}){3,7}(?: ?[A-Z0-9]{1,3})?\b` | `iban_ok` (Länge 15–34, Mod-97 = 1) |
| 27 | `card` | `\b(?:\d[ -]?){13,19}\b` | `luhn_ok` + erste Ziffer 2–6 + nicht alle Ziffern gleich |
| 28 | `gov_id` | `\b756[.\s]?\d{4}[.\s]?\d{4}[.\s]?\d{2}\b` | EAN-13-Prüfziffer (Schweizer AHV-Nr.) |
| 29 | `gov_id` | `\b\d{3}-\d{2}-\d{4}\b` | nur wenn im Umkreis von 40 Zeichen `SSN`/`social security` steht |
| 30 | `phone` | `\+\d{1,3}[ \-]?(?:\(\d{1,4}\)[ \-]?)?\d{2,4}(?:[ \-]?\d{2,4}){2,4}\b` | 8–15 Ziffern gesamt |
| 31 | `phone` | `\b0(?:7[5-9]|[1-9]\d)[ \-/]?\d{3}[ \-]?\d{2}[ \-]?\d{2}\b` | CH-Format, nur wenn Locale `de-CH`/`fr-CH`/`it-CH` oder im Umkreis `Tel`, `Telefon`, `phone`, `Natel`, `Handy`, `mobile` |
| 32 | `phone` | `\b0\d{2,4}[ \-/]?\d{3,8}\b` | DE/AT-Format, nur mit Kontextwort wie #31 (sonst zu viele Fehltreffer bei Zahlen) |
| 33 | `token` | `\b[A-Za-z0-9+/_\-]{32,}={0,2}` | `high_entropy` (§9.3) |

Nicht redigiert (bewusst): E-Mail-Adressen, Namen, Postadressen, öffentliche SSH-Schlüssel (`ssh-ed25519 AAAA…`), Git-Commit-Hashes, UUIDs. Namen und Kontaktdaten **anderer** werden nicht beim Import ersetzt, sondern vor jedem KI-Versand zurückgehalten (Grundlage §12, `06_siegel_sicherheit.md`), weil der Mensch sie in seiner eigenen Akte lesen können muss.

### 9.3 Entropie-Regel (`high_entropy`)
Ein Kandidat aus Regel 21/33 ist ein Secret, wenn **alle** Bedingungen gelten:
1. Länge 32–200 Zeichen.
2. Enthält Grossbuchstaben **und** Kleinbuchstaben **und** Ziffern.
3. Shannon-Entropie pro Zeichen `H = −Σ p·log2(p)` > **4,5** Bit (bei Länge 32 ist das Maximum 5,0; zufällige Base64-Strings dieser Länge liegen bei 4,6–4,9, englische Wörter/CamelCase-Bezeichner bei 3,5–4,2).
4. Nicht nur Hex-Ziffern (Hashes, Commit-IDs).
5. Kein UUID-Muster (`[0-9a-f]{8}-…`), kein Pfad (≤ 2 `/`), kein URL-Pfad-Segment einer erkannten URL (`https?://\S+` wird vorher maskiert, ausser Query-Parametern namens `key`, `token`, `sig`, `signature`, `access_token`, `api_key` – deren Werte werden geprüft).
6. Nicht Teil eines Base64-Datenblocks (vorher durch S3.2 ersetzt).
7. Nicht in `redaction_allowlist`.

Erwartete Fehlerquote (Abnahme, Testfälle 24–27): < 1 Fehltreffer pro 10.000 normale Records im Demo-Korpus, 0 übersehene Secrets aus der Fixture `secrets_positive.txt`.

### 9.4 UI-Ablauf
- **Inbox → „Secrets found“** (eine Karte pro Typ, gruppiert): „23 API keys, 4 passwords, 1 IBAN were replaced before anything was stored.“
- Pro Fund eine Zeile: Typ, `masked`, Quelle + Conversation-Titel, Datum, Kontext ±40 Zeichen (mit Platzhalter), drei Knöpfe:
  - **Keep** (`decision = 'keep'`): Wert bleibt in `redactions.value`, wird **lokal** beim Anzeigen per Klick „Reveal“ (Touch ID) eingeblendet. Geht nie an eine KI. Standard, wenn der Mensch nichts tut (nach 30 Tagen wird die Karte still als „kept“ archiviert).
  - **Remove** (`decision = 'remove'`): `redactions.value = NULL` sofort und endgültig. Der Platzhalter bleibt im Text. Bestätigung: „The secret will be gone for good. The entry keeps the ‹secret› marker.“
  - **Not a secret**: `SHA-256(value)` → `redaction_allowlist`; der Record bekommt einen Ledger-`amend` mit dem Originaltext (der Wert ist dann sichtbar und für die KI verfügbar, wenn der Space es erlaubt); künftige Vorkommen werden nicht mehr ersetzt. Bestätigung mit Hinweis „This value will be sealed in your record and can reach AI providers in spaces that allow it.“
- Mehrfachauswahl: „Remove all 23 API keys“ (ein Klick + Bestätigung), „Keep all“.
- Settings → Privacy → Redaction: Regeln einzeln an/aus (Ausnahme 1–19: nur mit Warnung abschaltbar), eigene Regeln (Regex + Typ + Testfeld mit Live-Vorschau gegen 200 zufällige eigene Records, zeigt Treffer vorher an), Entropie-Schwelle 4,2–5,0 (Standard 4,5).
- Änderungen an Regeln wirken nur auf **neue** Records. Knopf „Scan existing entries“ prüft alte Records erneut: neue Funde werden nicht im versiegelten Text ersetzt (unmöglich), sondern als `redactions`-Zeilen mit `start/end` der Fundstelle im Klartext angelegt und der Record bekommt `redacted = 1` + `meta.post_redaction = true`; dadurch wird die Stelle vor jedem KI-Versand, in Suchergebnissen-Snippets und Exporten maskiert, und die Inbox bietet „Forget this entry“ an (echtes Entfernen nur über Forget mit Tombstone, `06_siegel_sicherheit.md`).

---

## 10. Ausschlussregeln

### 10.1 Syntax
Eine Regel ist eine Zeile. Eine Zeile besteht aus einer optionalen **Aktion** und einem oder mehreren **Bedingungen**, getrennt durch Leerzeichen. Alle Bedingungen einer Zeile müssen zutreffen (UND). Mehrere Regeln wirken unabhängig (ODER). `#` am Zeilenanfang = Kommentar.

```
rule      := [action ":"] condition (" " condition)*
action    := "keep-out" | "hide" | "seal-only"          ; Standard: keep-out
condition := ["-"] field op value                         ; "-" = Negation
field     := source | path | project | conversation | title | speaker | sender | chat
           | folder | tag | text | app | before | after | lang
op        := ":"  (gleich / Glob)  |  "~"  (Regex)
value     := bare | "\"quoted value\"" | "/regex/flags"
```

| Feld | Bedeutung | Werte / Beispiele |
|---|---|---|
| `source` | Quellen-Art | `claude_code`, `chatgpt_export`, `whatsapp`, `obsidian`, … (Liste §15) |
| `path` | Datei-/Projektpfad, Glob (`*`, `**`, `?`) | `path:~/work/client-x/**` |
| `project` | Projektname (nach Ableitung) | `project:"Secret Pitch"` |
| `conversation` | externe ID | `conversation:6650a1f2-…` |
| `title` | Conversation-/Notiz-Titel, Glob | `title:"Bewerbung*"` |
| `speaker` | `user`, `assistant`, `machine`, `other` | `speaker:machine` |
| `sender` | Anzeigename im Messenger | `sender:"Anna K."` |
| `chat` | Chat-/Channel-Name | `chat:"Familie"` |
| `folder` | Ordner in Vault/Notiz-App/Notion | `folder:Journal/Private/**` |
| `tag` | Tag (Obsidian, Evernote, Keep-Label, Day-One-Tag) | `tag:#private` |
| `text` | Regex über den normalisierten Text | `text~/(?i)\bkündigung\b/` |
| `app` | Proxy-/Erweiterungs-Client | `app:cursor` |
| `before` / `after` | `claimed_at`-Grenze (ISO-Datum) | `before:2020-01-01` |
| `lang` | erkannte Sprache (ISO 639-1) | `lang:fr` |

Aktionen:
- `keep-out` – wird nie gespeichert, nie versiegelt (S4). Nur ein Zähler.
- `hide` – wird gespeichert und versiegelt (beweisbar), ist aber aus Graph, Suche, Notes, Recall und KI-Versand ausgeblendet (`records.hidden = 1`). Sinnvoll für „gehört in die Akte, aber nicht ins Gedächtnis“.
- `seal-only` – wird gespeichert, versiegelt, sichtbar und durchsuchbar, aber **nie** an eine KI gesendet (auch nicht lokal), nie eingebettet, nie extrahiert (`records.ai_excluded = 1`).

### 10.2 Beispiele

```
# Firmenkunde bleibt komplett draussen
source:claude_code path:~/work/client-x/**

# Ganzer Messenger: meine eigenen WhatsApp-Nachrichten nie in die Akte
source:whatsapp

# Familienchat in Telegram: aufbewahren, aber nicht ins Gedächtnis
hide: source:telegram chat:"Familie"

# Tagebuch-Ordner im Vault: beweisbar, nie zu einer KI
seal-only: source:obsidian folder:Journal/**

# Tool-Ausgaben eines Projekts verwerfen, Gespräch behalten
keep-out: project:"Render Farm" speaker:machine

# Alles mit Tag #private, ausser es ist auch #share
tag:#private -tag:#share

# Nachrichten mit Gesundheitsbegriffen nur versiegeln
seal-only: text~/(?i)\b(diagnose|befund|therapie|medikament)\b/
```

### 10.3 Verhalten
- Regeln werden beim Speichern geparst; Syntaxfehler werden im Editor mit Spalte angezeigt („Unknown field `foldr` at column 1. Did you mean `folder`?“). Ungültige Regex → Fehler, Regel nicht gespeichert.
- Vorschau vor dem Speichern: „This rule matches 1,204 existing entries in 37 conversations and will apply to everything new.“ (Zählung über die bestehenden Records, < 2 s bei 1 Mio Records durch indizierte Felder; `text~` zählt auf einer Stichprobe von 50.000 und hochgerechnet, als „about“ gekennzeichnet.)
- Rückwirkung auf Bestehendes (Frage beim Speichern, Standard „Hide them“):
  - `keep-out` auf Bestehendes kann nichts ungeschehen machen, was versiegelt ist. Optionen: „Hide them“ (wie `hide`) oder „Forget them“ (Forget-Ablauf mit Tombstones, `06_siegel_sicherheit.md`).
  - `hide`/`seal-only` → Job `apply_exclusion` (Priorität 90) setzt die Flags, entfernt FTS-Einträge (bei `hide`), Chunks/Embeddings (bei beiden), und reiht Neu-Ableitung der betroffenen Notes/Facts/Lessons ein (`05_gedaechtnis_recall.md`).
- Jede neue, geänderte oder gelöschte Regel = Ledger-Eintrag `op = 'note'`, `author = 'system'`, Inhalt `{"event":"exclusion_rule","action":"keep-out","rule_sha":"…"}` – der Regeltext selbst wird gehasht, nicht im Klartext ins Ledger geschrieben (er kann selbst sensibel sein, z. B. einen Kundennamen enthalten). Der Klartext liegt in `exclusion_rules`.
- Regeln deaktivieren: `enabled = 0`; ausgeblendete Records werden auf Wunsch wieder eingeblendet („Bring these 1,204 entries back“). `keep-out`-Lücken bleiben Lücken (die Daten wurden nie gespeichert); ein erneuter Import der Quelle holt sie nach (dann mit `sealed_at` = jetzt).
- Gesprochene Befehle aus der Grundlage §10.12e („Keep my messages out of my record“) erzeugen genau solche Regeln, angezeigt zur Bestätigung im Klartext.
- Gleichwertige UI ohne Syntax: Kontextmenü auf Quelle/Ordner/Chat/Projekt → „Keep out from now on“, „Hide from memory“, „Never send to AI“ erzeugt die Regelzeile.

---

## 11. „Not mine“

- Auslöser: Kontextmenü auf einer Conversation („This isn't mine“), Talk-to-it („This conversation isn't mine“), MCP `mark_not_mine(conversation)`, CLI `cortex not-mine <conversation_id>`.
- Wirkung (Job `not_mine`, Priorität 90, < 2 s für eine Conversation mit 2.000 Records):
  1. `conversations.not_mine = 1`, alle Records `hidden = 1`.
  2. FTS-Einträge der Records löschen (`INSERT INTO fts_records(fts_records, rowid, text) VALUES('delete', …)`).
  3. Chunks + Embeddings löschen.
  4. Provenance-Prüfung: Alle Notes/Facts/Lessons/Preferences/Decisions/Directions/Dead Ends, deren **einzige** Belege aus dieser Conversation stammen → `status = 'retracted'` bzw. archiviert; solche mit weiteren Belegen → Neu-Ableitung einreihen (`05_gedaechtnis_recall.md`).
  5. Ledger: `op = 'note'`, `author = 'system'`, `{"event":"not_mine","conversation":"<sha256 der external_id>","records":214}`. Die Einträge der Records selbst bleiben unverändert (Kette gültig).
  6. Canvas: Die Punkte verglühen (Animation in `09_visualisierung_animation.md`).
- Der Text bleibt in der verschlüsselten DB (sonst wäre es Forget). Die Detail-Ansicht der Conversation zeigt „Marked as not yours on 2 Dec 2026“ und zwei Knöpfe: **Undo** (alles rückgängig: Flags zurück, Re-Index, Neu-Ableitung, Ledger-Note `not_mine_undone`) und **Forget it entirely** (Forget-Ablauf).
- Wiederkehrend: Kommt später dieselbe Conversation (Re-Export, Live-Tail) mit neuen Nachrichten, erben diese `hidden = 1`.
- Variante pro Record („This message isn't mine“, z. B. jemand anderes hat einen Satz in die eigene Session getippt): gleiche Schritte für einen Record, Ledger-Note mit Record-`seq` statt Conversation.

---

## 12. Record Live

### 12.1 Verhalten
- Schalter im Menüleisten-Symbol („Record Live“), im Bring-in-Hub-Kopf und per `cortex live on|off`. Zustand in `settings['record_live'] = {"on":true,"since":"2026-12-02T15:40:00.000Z"}`.
- **An** bedeutet: (1) Für jede lokale KI-Agenten-Quelle mit Zustand `watching` oder `discovered` + Zustimmung wird die vorhandene Historie importiert (Backlog, Priorität 60, `verified = 0`). (2) Watcher starten für alle Live-fähigen Quellen (Tabelle 15.0). (3) Push-Endpunkte (Proxy, Erweiterung) nehmen an – sofern einzeln eingeschaltet.
- **Aus** bedeutet: Watcher stoppen, Push-Endpunkte antworten `409 {"error":"record_live_off"}` (Proxy leitet trotzdem weiter, speichert aber nichts; die Erweiterung zeigt „Paused“). Schnellerfassung und MCP `remember` funktionieren weiter, weil sie ausdrückliche Einzelhandlungen sind.
- Beim ersten Einschalten (Onboarding) wird für jede gefundene Agenten-Quelle einzeln gezeigt, was passieren wird („Claude Code · 1,140 sessions · about 48,000 entries · 6 min“).

### 12.2 Pause als datierte Lücke
- Ausschalten schreibt sofort einen Ledger-Eintrag `op = 'gap'`, `author = 'system'`, Inhalt `{"event":"record_live_off","reason":"user"}` und eine Zeile `live_gaps(started_at, ended_at = NULL, reason = 'user')`.
- Wiedereinschalten schreibt `{"event":"record_live_on","gap_started":"…","gap_seconds":5412}` und schliesst die `live_gaps`-Zeile.
- Weitere Gründe für Lücken, automatisch erkannt: `service_down` (Dienst lief nicht; beim Start erkannt, wenn der letzte Heartbeat in `settings['heartbeat']` > 120 s alt ist und Record Live an war; die Lücke reicht vom letzten Heartbeat bis zum Start), `sleep` (Mac schlief – **keine** Lücke, weil keine Aufzeichnung verpasst wird; Watcher holen nach), `low_disk` (< 1 GiB frei: Aufnahme pausiert, Lücke, Warnung).
- Heartbeat: alle 60 s `settings['heartbeat'] = now` (kein Ledger-Eintrag).
- Nach einer `service_down`-Lücke holt `live_tail` alle Dateien nach; die nachgeholten Records sind `verified = 0` (§8.1). Die Lücke im Ledger bleibt trotzdem stehen, denn sie dokumentiert, dass CORTEX in dieser Zeit nicht zugesehen hat.
- Lücken erscheinen in der Seals-Ansicht und im Ledger als graue Bänder mit Dauer.

### 12.3 Watcher-Technik
- `notify` (FSEvents auf macOS) mit Debounce 500 ms pro Datei; Ereignisse `Create`, `Modify(Data)`, `Rename`, `Remove`.
- Für JSONL-Dateien: inkrementelles Lesen ab `ingest_cursors.offset` (Phase 1), nur vollständige Zeilen (endet mit `\n`), unvollständige Zeile bleibt für den nächsten Durchgang.
- FSEvents kann Ereignisse zusammenfassen oder verlieren (z. B. bei `kFSEventStreamEventFlagMustScanSubDirs`): Bei diesem Flag und zusätzlich alle 5 min wird ein **Abgleich-Scan** gemacht (`stat` aller beobachteten Dateien, Vergleich mit `ingest_cursors.size/mtime`).
- Watcher-Grenze: max. 64 beobachtete Wurzeln; für Claude Code genügt eine Wurzel (`~/.claude/projects`, rekursiv).
- Polling-Quellen (Cursor-DB, Apple Notes, Notion-API, Readwise-API): Intervall in Tabelle 15.0, plus sofortiger Durchlauf, wenn die zugehörige App den Fokus verliert (`NSWorkspace.didDeactivateApplicationNotification` für `com.todesktop.230313mzl4w4u92` = Cursor, `com.apple.Notes` = Notizen; Bundle-IDs beim Bau verifizieren).

---

## 13. Bring-in-Hub

### 13.1 Inhalt
Eine Seite (Sidebar „Bring in“, Gestaltung `08_design_bildschirme.md`) mit drei Bereichen:
1. **Found on this Mac** – alle `sources` aus S0, gruppiert: *AI agents*, *Notes & vaults*, *Exports in Downloads*, *Messengers*, *Voice & files*.
2. **Request an export** – Dienste ohne lokale Daten (ChatGPT, Claude, Gemini, Notion, Google Keep, Telegram, WhatsApp, Slack, Discord, Day One, Evernote, Readwise), §14.
3. **Add anything** – Drop-Zone + „Choose files…“ + URL-Feld + „Connect an account“ (Notion, Readwise, OneNote).

Pro Quelle eine Zeile: Symbol (monochrom), Name („Claude Code“), Fundort (gekürzt, `~/.claude/projects`), Schätzung („1,140 sessions · ~48k entries · 6 min“), Zustand, Aktionen.

### 13.2 Zustände (`sources.status`)

| Zustand | Bedeutung | Sichtbare Aktionen | Übergänge |
|---|---|---|---|
| `discovered` | gefunden, nichts gelesen, keine Entscheidung | **Bring it in · Keep it out · Later** | → `awaiting_authorship`, `queued`, `kept_out`, `later` |
| `awaiting_authorship` | Notiz-/Datei-Quelle: Frage „Whose words are these?“ offen | **Mine · Mixed · Someone else's** | → `queued` |
| `needs_identity` | Messenger: „Which of these is you?“ offen (Liste der Teilnehmer mit Nachrichtenzahl) | Auswahl + **Continue** | → `queued` |
| `needs_permission` | Berechtigung fehlt (Festplattenvollzugriff, Automation, API-Token) | **Grant access** (öffnet die passende Systemeinstellung) / **Enter token** | → vorheriger Zustand |
| `not_readable` | erkannt, aber nicht lesbar (verschlüsselt, unbekanntes Format, App-Version zu neu) | **Show why** · **Use an export instead** (Link zu §14) | → `discovered` bei Re-Scan |
| `later` | zurückgestellt bis `later_until` (Standard +7 Tage) | **Bring it in** · **Keep it out** | → `discovered` nach Ablauf (erneute dezente Nachfrage im Morning Brief, max. 2× insgesamt, danach bleibt sie still in der Liste) |
| `kept_out` | bewusst ausgeschlossen (entspricht `sources.excluded = 1` + Regel `keep-out: source:<kind> path:<pfad>`) | **Bring it in after all** | → `queued` |
| `queued` | Import-Job wartet | **Pause** · **Cancel** | → `importing` |
| `importing` | Job läuft, Fortschritt sichtbar | **Pause** · **Cancel** | → `watching`, `up_to_date`, `partial`, `error`, `paused` |
| `paused` | Import pausiert (Checkpoint vorhanden) | **Resume** · **Cancel** | → `queued` |
| `watching` | Backlog fertig, Live-Beobachtung aktiv | **Stop watching** · **Import again** · **Pause** | → `up_to_date` (Stop), `paused` |
| `up_to_date` | einmaliger Import fertig, keine Live-Beobachtung | **Import again** · **Watch for changes** (wo möglich) | → `queued`, `watching` |
| `partial` | fertig mit übersprungenen Teilen | **Show what was skipped** · **Try again** | → `queued` |
| `error` | endgültiger Fehler (§18-Code + Klartext) | **Show details** · **Try again** | → `queued` |
| `export_requested` | Export bei einem Dienst angefordert, warte auf Datei | **I have the file** (Dateiauswahl) · **Cancel request** | → `importing` (Datei erkannt), `discovered` (Abbruch), `request_expired` |
| `request_expired` | 14 Tage keine passende Datei | **Request again** · **Dismiss** | → `export_requested` |
| `missing` | Pfad existiert nicht mehr (Vault verschoben, App deinstalliert) | **Locate…** · **Remove from list** | → `watching`/`up_to_date` (neuer Pfad, gleiche Quelle; Records bleiben) |

„Remove from list“ löscht nur die Quellen-Zeile aus der Ansicht (`sources.status = 'removed'`), nie Records.

### 13.3 Die Authorship-Frage
Für Notiz-Quellen (Obsidian, Markdown, Apple Notes, Notion, Evernote, OneNote, Google Docs, Keep, Day One, Word, PDF-Ordner, CSV):

> **Whose words are these?**
> ○ Mine – I wrote these myself
> ○ Mixed – my notes with quotes and pasted text
> ○ Someone else's – documents, articles, other people's notes

- `mine` → `author = human`, Spans nur für eindeutige Zitate (`>`-Blöcke).
- `mixed` → `author = human`, alle Span-Regeln aus §7.2 aktiv, zusätzlich: Abschnitte, die eine Quellenangabe enthalten (`Source:`, `Quelle:`, `via `, eine einzelne URL-Zeile am Anfang) → `quoted`.
- `someone_else` → `speaker = other`, `author = quoted`.
- Gespeichert in `sources.authorship_default`; änderbar in den Quellen-Einstellungen. Eine Änderung schreibt die Autorschaft der bestehenden Records **nicht** um (versiegelt), sondern setzt `records.author_override` (abgeleitet), sichtbar als „Author changed by you on …“; Ledger-Note `{"event":"authorship_override","source":…,"to":"quoted","records":812}`.
- Pro Ordner/Notizbuch überschreibbar (Baum mit Dropdown).

### 13.4 Erstes Öffnen
Onboarding (Grundlage §4, letzter Absatz) zeigt den Hub als Schritt 2 nach „Set Up“: alle Funde, vorausgewählt sind **nur** lokale KI-Agenten (Claude Code, Codex, Gemini CLI, …). Notiz-Apps und Messenger sind nie vorausgewählt. Knopf „Bring in 3 sources“ zeigt vorher die Summe: „~61,000 entries · about 9 minutes · nothing leaves this Mac“.

---

## 14. Request an Export und Downloads-Watcher

### 14.1 Ablauf
1. Mensch klickt „Request an export“ → Dienst wählen.
2. CORTEX öffnet die Export-Seite im Standard-Browser (`open <url>`) und zeigt daneben ein kleines Schritt-Panel (Tabelle 14.2). Quelle → `export_requested`, Zeile in `export_requests(service, requested_at, status = 'waiting')`.
3. Der Downloads-Watcher ist ab jetzt für diesen Dienst scharf (bis Ablauf nach 14 Tagen).
4. Kommt eine passende Datei an → macOS-Mitteilung „Your ChatGPT export arrived. Bringing it in.“ und automatischer Import (die Anforderung gilt als Zustimmung). Kommt eine passende Datei **ohne** offene Anforderung an → Mitteilung mit Knöpfen „Bring it in“ / „Not now“ (nichts passiert ohne Klick).
5. Die Originaldatei bleibt in Downloads. Nach erfolgreichem Import fragt der Hub einmalig: „Delete the export file from Downloads? It contains all your conversations unencrypted.“ (**Delete** verschiebt in den Papierkorb, nicht endgültig; **Keep**).

### 14.2 Dienste

| Dienst | Export-Seite (öffnen) | Schritte (im Panel) | Wartezeit typisch | Erkennung der Datei (Inhalt) |
|---|---|---|---|---|
| ChatGPT | `https://chatgpt.com/#settings/DataControls` | Settings → Data controls → Export data → Confirm → E-Mail-Link öffnen (gültig 24 h) | Minuten bis Stunden | ZIP enthält `conversations.json` **und** (`chat.html` oder `user.json`); erstes Element von `conversations.json` hat `mapping` |
| Claude | `https://claude.ai/settings/data-privacy-controls` | Settings → Privacy → Export data → E-Mail-Link | Minuten bis 24 h | ZIP enthält `conversations.json`, erstes Element hat `chat_messages`; optional `projects.json`, `users.json`, `memories.json` |
| Gemini | `https://takeout.google.com/` | „Deselect all“ → nur **My Activity** → „All activity data included“ → nur **Gemini Apps** → Format **JSON** → Export | Minuten bis Tage | ZIP/Ordner mit `Takeout/My Activity/Gemini Apps/MyActivity.json` (oder `.html`; Ordnernamen lokalisiert, z. B. `Meine Aktivitäten` – Erkennung über Dateistruktur + `header`-Feld, beim Bau verifizieren) |
| Google Keep | `https://takeout.google.com/` | nur **Keep** | Minuten | `Takeout/Keep/*.json` mit `textContent` oder `listContent` |
| Notion | `https://www.notion.so/` (Settings → Export all workspace content) | Format „Markdown & CSV“, „Include subpages“ an | Minuten, Link per E-Mail | ZIP mit `.md`-Dateien, deren Namen auf ` <32 hex>.md` enden |
| Telegram | Telegram Desktop öffnen (`tg://settings` – beim Bau verifizieren) | Settings → Advanced → Export Telegram data → Format „Machine-readable JSON“ | sofort bis Stunden | Ordner `DataExport_YYYY-MM-DD` mit `result.json` |
| WhatsApp | Anleitung (nur am Telefon möglich) | Chat → ⋯ → More → Export chat → Without/With media → an den Mac senden (AirDrop) | sofort | `_chat.txt` in ZIP oder `WhatsApp Chat with *.txt` / `WhatsApp Chat - *.zip` |
| Slack | `https://<workspace>.slack.com/services/export` | nur Workspace-Admins | Minuten | ZIP mit `users.json`, `channels.json` und Ordnern mit `YYYY-MM-DD.json` |
| Discord | Discord → User Settings → Data & Privacy → Request all of my data | bis zu 30 Tage | Tage | ZIP mit `messages/` bzw. `Messages/` und `account/user.json` (beim Bau verifizieren) |
| Day One | Day One → File → Export → JSON | – | sofort | ZIP mit `*.json`, Top-Level `metadata.version` + `entries[]` |
| Evernote | Evernote → Notebook → Export → ENEX | – | sofort | XML mit Wurzel `<en-export` |
| Readwise | `https://readwise.io/access_token` | Token kopieren → in CORTEX einfügen (kein Datei-Export nötig) | sofort | – (API) |

### 14.3 Downloads-Watcher
- Beobachtet `~/Downloads` (nicht rekursiv, plus eine Ebene für entpackte Ordner) und zusätzlich vom Menschen genannte Ordner. Läuft nur, solange mindestens eine Anforderung offen ist **oder** Setting `watch_downloads = true` (Standard `false`; im Onboarding angeboten).
- Ignoriert: `*.crdownload`, `*.download` (Safari-Bündel), `*.part`, `*.partial`, `*.tmp`, `.DS_Store`, Dateien > 50 GiB.
- „Fertig“ = Grösse 3 s lang unverändert **und** Datei lässt sich exklusiv lesend öffnen. Dann Sniff (§1.2). Bei ZIPs nur das Inhaltsverzeichnis lesen (kein Entpacken), um zu erkennen.
- Pro Datei wird `SHA-256` der ersten + letzten 1 MiB + Grösse gemerkt (`seen_downloads`), damit dieselbe Datei nicht zweimal gemeldet wird (auch nach Umbenennen).
- Passwortgeschützte ZIPs → `needs_user` („This archive is password-protected. Open it in Finder first, then drop the folder here.“). CORTEX fragt nie selbst nach dem Passwort.
- Datenschutz: Der Watcher liest nur Dateien, die per Endung/Magic-Bytes Kandidaten sind (`PK\x03\x04`, `{`, `[`, `<?xml`, Text-UTF-8 mit Endung `.txt`/`.enex`/`.csv`/`.json`/`.md`); alle anderen werden nicht geöffnet.

---

## 15. Quellen im Einzelnen

### 15.0 Übersicht

| # | `sources.kind` | Fundort (Standard) | Live | Wie live | Conversation = | Phase |
|---|---|---|---|---|---|---|
| 1 | `claude_code` | `~/.claude/projects/**/*.jsonl` | ja | FSEvents, Byte-Offset | Session (`sessionId`) | 1 |
| 2 | `codex_cli` | `~/.codex/sessions/**/rollout-*.jsonl` | ja | FSEvents, Byte-Offset | Session-Datei | 3 |
| 3 | `gemini_cli` | `~/.gemini/tmp/<hash>/chats/*.json`, `…/logs.json` | ja | FSEvents, ganze Datei neu (klein) | Session | 3 |
| 4 | `antigravity` | `~/.gemini/antigravity/` (beim Bau verifizieren) | teilweise | FSEvents auf lesbare Teile | Conversation-ID | 3 |
| 5 | `cursor` | `~/Library/Application Support/Cursor/User/{globalStorage,workspaceStorage}/**/state.vscdb` | ja | Polling 60 s + App-Deaktivierung | Composer/Chat-Tab | 3 |
| 6 | `windsurf` | `~/Library/Application Support/Windsurf/…`, `~/.codeium/windsurf/` | teilweise | Polling 120 s | Cascade-Trajektorie | 3 |
| 7 | `claude_export` | ZIP (Downloads) | nein | – | `uuid` | 3 |
| 8 | `chatgpt_export` | ZIP (Downloads) | nein | – | `conversation_id` | 3 |
| 9 | `gemini_takeout` | Takeout-ZIP | nein | – | Zeitfenster-Gruppe | 3 |
| 10 | `obsidian` / `markdown` | gewählter Ordner (Vault: enthält `.obsidian/`) | ja | FSEvents | Datei | 3 |
| 11 | `apple_notes` | Notizen-App | ja | Polling 10 min + App-Deaktivierung | Notiz | 7 |
| 12 | `notion` | Export-ZIP oder API | API: ja | Polling 30 min | Seite | 7 |
| 13 | `evernote` | `.enex` | nein | – | Notiz | 7 |
| 14 | `onenote` | Graph-API oder Export-Dateien | API: ja | Polling 60 min | Seite | 8 |
| 15 | `google_docs` | Takeout `Drive/` oder Einzeldateien | nein | – | Dokument | 7 |
| 16 | `google_keep` | Takeout `Keep/` | nein | – | Notiz | 7 |
| 17 | `day_one` | JSON-Export-ZIP | nein | – | Tag (Datum) | 7 |
| 18 | `docx` | Datei/Ordner | Ordner: ja | FSEvents | Dokument | 3 |
| 19 | `kindle` | `My Clippings.txt` (Kindle per USB: `/Volumes/Kindle/documents/`) | USB: ja | Volume-Mount-Ereignis | Buch | 7 |
| 20 | `readwise` | API / CSV | API: ja | Polling 6 h | Buch/Artikel | 7 |
| 21 | `slack` | Export-ZIP | nein | – | Channel/DM | 7 |
| 22 | `whatsapp` | Chat-Export | nein | – | Chat | 7 |
| 23 | `telegram` | `result.json` | nein | – | Chat | 7 |
| 24 | `discord` | Daten-Paket / DiscordChatExporter-JSON | nein | – | Channel | 7 |
| 25 | `voice_memos` | Sprachmemos-Container | ja | FSEvents | Aufnahme | 6 |
| 26 | `pdf` | Datei/Ordner | Ordner: ja | FSEvents | Datei | 3 |
| 27 | `image` | Datei/Ordner | Ordner: ja | FSEvents | Datei | 3 |
| 28 | `csv` | Datei | nein | – | Datei | 3 |
| 29 | `text` | `.txt`, `.rtf`, `.html` | Ordner: ja | FSEvents | Datei | 3 |
| 30 | `web` | URL | nein | – | Seite | 3 |
| 31 | `browser_ext` | Chrome-Erweiterung | ja | Push | Chat-URL | 7 |
| 32 | `manual` | Schnellerfassung, `cortex add` | ja | Push | – / Tagesnotiz | 1 |
| 33 | `mcp` | MCP `remember` u. a. | ja | Push | Client-Session | 4 |
| 34 | `proxy` | Memory-Proxy | ja | Push | Request-Kette | 6 |

Jeder Parser hat Fixtures unter `tests/fixtures/ingest/<kind>/` (Liste in „Tests & Abnahme“). Alle Fixtures sind **erfunden** (fiktive Person „Lena Hart“, fiktive Projekte „Atlas“, „Tidepool“), nie echte Daten.

### 15.1 Claude Code (`claude_code`)
**Fundort**: `$CLAUDE_CONFIG_DIR/projects` falls gesetzt, sonst `~/.claude/projects`. Struktur:
```
projects/
  <cwd-kodiert>/                 z. B. -Users-lena-code-atlas (alle "/" und "." und " " → "-", verlustbehaftet)
    <session-uuid>.jsonl          Hauptverlauf
    <session-uuid>/subagents/agent-<id>.jsonl (+ .meta.json, .prefix.json)
    <session-uuid>/tool-results/  ausgelagerte grosse Tool-Ausgaben (nicht importieren)
    <session-uuid>.desktop-released.json, custom-title.json (Metadaten, nicht importieren)
    memory/*.md                   Auto-Memory (Frontmatter name/description/metadata)
```
**Format** (Stand Phase 1 auf echter Installation geprüft; undokumentiert und häufig erweitert): eine JSON-Zeile pro Ereignis, Feld `type`. Relevante Typen:

| `type` | Verwendung |
|---|---|
| `user` | `message.role = "user"`, `message.content` = String oder Array aus `text` / `image` / `tool_result {tool_use_id, content, is_error}` |
| `assistant` | `message.content` Array aus `text` / `thinking` / `tool_use {id, name, input}`; `message.model`; ein API-Turn kann über mehrere Zeilen verteilt sein (gleiche `message.id`, verschiedene `uuid`) |
| `system` | `subtype` z. B. `compact_boundary`, `api_error`, `informational`, `stop_hook_summary` → nur `compact_boundary` als `machine`/`log`-Marker, Rest überspringen |
| `custom-title`, `agent-name`, (ältere Versionen) `summary` | Conversation-Titel (`customTitle` > `summary` > erste User-Nachricht) |
| alle anderen (`attachment`, `api-request*`, `file-history-*`, `queue-operation`, `last-prompt`, `mode`, `data-flow-*`, …) | überspringen, nur zählen |

Gemeinsame Felder: `uuid`, `parentUuid`, `sessionId`, `timestamp` (RFC 3339), `cwd`, `gitBranch`, `isSidechain`, `isMeta`, `isCompactSummary`, `agentId`, `version`, `entrypoint`, `toolDenialKind` (bei abgelehnten Tool-Aufrufen).

**Mapping**: wie Phase-1-Code (`ingest/claude_code.rs`), ergänzt um:
- `isCompactSummary = true` → `machine`/`log` (Zusammenfassung von Claude, nicht vom Menschen).
- `isMeta = true` → überspringen (Phase 1).
- Texte, die mit `<system-reminder>`, `<task-notification>`, `<local-command-stdout>`, `<local-command-stderr>`, `<command-name>`, `<command-message>`, `<command-args>`, `Caveat: The messages below` beginnen → `machine`/`log`; **Ausnahme**: `<command-name>/xyz</command-name>` + `<command-args>…</command-args>` → zusätzlich ein `user`/`human`-Record mit Text `/xyz …args` (der Mensch hat den Befehl getippt).
- `thinking`-Blöcke → nicht importieren (Setting `import_thinking`, Standard `false`; wenn an: `machine`/`log`, `meta.thinking = true`).
- `image` → Text `[image]`, Bild-Daten aus `source.data` (Base64) als Anhang, wenn ≤ 10 MiB.
- Sub-Agenten (`subagents/`-Dateien oder `isSidechain`): eigene Conversation mit `meta.parent_session`, alle Records `machine` (der „user“ eines Sub-Agenten ist der Haupt-Agent).
- `toolDenialKind` gesetzt → Reaction-Signal (§7.3).
- `relocated.relocatedCwd` → Projekt-Ableitung aus dem neuen Pfad.

**Projekt**: aus `cwd` (nie aus dem kodierten Ordnernamen): `project_name(cwd)` = Git-Wurzel (nächster Ordner mit `.git`, falls zur Importzeit noch existent) → deren Ordnername; sonst Regeln aus Phase 1 (bekannte Container-Ordner per Setting `project_containers = ["Documents/Code", …]`, Home → „Home“, `/tmp` → „Scratch“). Der in Phase 1 fest verdrahtete Container-Name wird zu diesem Setting.

**Memory-Dateien** (`<projekt>/memory/*.md`, auch `~/.claude/CLAUDE.md` und `<cwd>/CLAUDE.md`): als Markdown-Records (`author = human`, weil vom Menschen bestätigte Notizen – Setting pro Quelle änderbar auf `mixed`), `kind = 'fact'`, `meta.claude_memory = {name, description, type}` aus dem Frontmatter. Zusätzlich Hinweis an §5: diese Dateien sind hochwertige Kandidaten für Preferences/Lessons (`05_gedaechtnis_recall.md`). Live beobachtet; Änderungen → `NewVersion` je Abschnitt.

**Randfälle**: Datei wird während des Lesens rotiert/gekürzt → Offset > Grösse → 0 (Phase 1). Zeile > 32 MiB (riesige Tool-Ausgabe) → Zeile überspringen, `W_LINE_TOO_LONG`. Unbekannte `type`-Werte → Zähler. `timestamp` fehlt → Zeit der vorigen Zeile.

### 15.2 OpenAI Codex CLI (`codex_cli`)
**Fundort**: `$CODEX_HOME` sonst `~/.codex`; Sitzungen in `sessions/YYYY/MM/DD/rollout-<YYYY-MM-DDThh-mm-ss>-<uuid>.jsonl`; ältere Versionen `sessions/rollout-*.json` (eine JSON-Datei mit `session` + `items`); Befehlsverlauf `history.jsonl` (`{"session_id","ts","text"}`). **Beim Bau verifizieren** (Format wechselt zwischen Versionen); Erkennung: Pfadmuster + erste Zeile enthält `"type":"session_meta"` oder Top-Level-Objekt mit `items`.

**Format (aktuell, JSONL)**: jede Zeile `{"timestamp": "...", "type": T, "payload": {...}}`:

| `type` / `payload.type` | Verwendung |
|---|---|
| `session_meta` | `payload.id`, `payload.cwd`, `payload.cli_version`, `payload.git.{branch,commit_hash,repository_url}`, `payload.instructions` (nicht importieren) |
| `turn_context` | `payload.cwd`, `payload.model` → Conversation-Modell |
| `response_item` / `message`, `role = user`, `content[].type = input_text` | User-Text; Texte, die mit `<environment_context>`, `<user_instructions>`, `<permissions instructions>` o. ä. beginnen → `machine`/`log` |
| `response_item` / `message`, `role = assistant`, `content[].type = output_text` | `assistant`/`machine`/`answer` |
| `response_item` / `function_call` (`name`, `arguments` JSON-String, `call_id`), `local_shell_call`, `custom_tool_call` | `machine`, Text `<name>: <command oder Kurzform>` (wie Claude Code) |
| `response_item` / `function_call_output` (`call_id`, `output`) | `machine`/`log` bzw. `error`, wenn `output` JSON mit `metadata.exit_code ≠ 0` |
| `response_item` / `reasoning` | überspringen (wie `thinking`) |
| `event_msg` (`user_message`, `agent_message`, `token_count`, …) | **nicht** importieren (Duplikate der `response_item`s); nur verwenden, wenn eine Datei keine `response_item`-Nachrichten enthält (ältere Varianten) |

**Mapping**: Conversation = `session_meta.payload.id` (sonst UUID aus Dateiname), Projekt aus `cwd` wie 15.1, `dedupe_key` = `<session>#<zeilennr>#<part>` (Zeilennummern sind in append-only Dateien stabil). Live: FSEvents auf `sessions/`, inkrementell per Byte-Offset. `history.jsonl` nur als Fallback für Sessions ohne Rollout-Datei (`user`/`human`, `claimed_at = ts`).

### 15.3 Gemini CLI (`gemini_cli`)
**Fundort**: `~/.gemini/tmp/<project_hash>/` mit `chats/session-*.json` (automatisch gespeicherte Sitzungen, neuere Versionen), `logs.json` (Liste der User-Eingaben) und `checkpoint-<tag>.json` (`/chat save`). **Beim Bau verifizieren.** `<project_hash>` = SHA-256 des Projekt-Pfads; Zuordnung zu einem Projekt: Hash aller bekannten `cwd`-Pfade (aus Claude Code, Codex, Vaults, Settings) berechnen und vergleichen; sonst Projekt `Gemini <hash[0..8]>` mit Hinweis in der Inbox („Which folder is this?“).

**Format** (erwartet): Session-JSON `{"sessionId","projectHash","startTime","lastUpdated","messages":[{"id","timestamp","type":"user"|"gemini"|"info"|"error","content","toolCalls":[{"id","name","args","result","status"}],"thoughts","model"}]}`; Checkpoint = Array von `{"role":"user"|"model","parts":[{"text"}|{"functionCall"}|{"functionResponse"}]}` ohne Zeitstempel (→ `claimed_at` = Datei-`mtime` für alle, `W_NO_TIMESTAMPS`).

**Mapping**: `user` → `user`/`human`; `gemini` → `assistant`/`machine`; `toolCalls` → je ein `machine`-Record; `info`/`error` → `machine`/`log`/`error`. Live: Datei wird bei jeder Nachricht komplett neu geschrieben → bei Änderung ganze Datei lesen, Dedupe über `<sessionId>#<message.id>`.

### 15.4 Google Antigravity (`antigravity`)
**Status: Format beim Bau verifizieren.** Antigravity (Agent-IDE von Google, seit Ende 2025) speichert nach bisherigem Kenntnisstand unter `~/.gemini/antigravity/`: Gesprächsverläufe als Protobuf-Dateien (`conversations/<uuid>.pb`) und vom Agenten erzeugte Markdown-Artefakte (`brain/<uuid>/*.md`, z. B. Aufgabenliste, Plan, Walkthrough), dazu eine VS-Code-typische `state.vscdb` unter `~/Library/Application Support/Antigravity/User/`.
- **Erkennung**: Ordner existiert → Kandidat. Für jede `.pb`-Datei: Versuch, mit einem generischen Protobuf-Decoder (ohne Schema, `wire-type`-Walk) UTF-8-Strings > 20 Zeichen zu finden. Gelingt das bei < 50 % der Dateien (z. B. weil verschlüsselt) → Teilquelle „conversations“ `not_readable` mit Text „Antigravity stores its chats in a format CORTEX can't read yet. Your agent's plans and walkthroughs are brought in.“
- **Brain-Artefakte**: immer lesbar → je Datei eine Conversation (`external_id = <uuid>/<dateiname>`), Records nach §2.1, `speaker = assistant`, `author = machine`, `kind = plan`. Live per FSEvents.
- **Vom Agenten nutzbar**: Antigravity kann MCP-Server einbinden; ist CORTEX dort verbunden (`07_mcp_cli_proxy_technik.md`), landen Gesprächsinhalte über `remember` und Hooks ohnehin in der Akte. Der Hub weist darauf hin.

### 15.5 Cursor (`cursor`)
**Fundort**: `~/Library/Application Support/Cursor/User/globalStorage/state.vscdb` und `…/User/workspaceStorage/<hash>/state.vscdb` + `workspace.json` (`{"folder":"file:///Users/lena/code/atlas"}` → Projekt). **Beim Bau verifizieren**, Cursor ändert die Schlüssel regelmässig.
- SQLite (Kopie, §S1). Tabellen `ItemTable(key, value)` und `cursorDiskKV(key, value)`.
- **Composer/Agent** (neuere Versionen): `cursorDiskKV` Schlüssel `composerData:<composerId>` → JSON mit `composerId`, `name`, `createdAt` (ms), `lastUpdatedAt`, und entweder `conversation` (Array von Bubbles, ältere) oder `fullConversationHeadersOnly` (`[{bubbleId, type}]`) plus je Bubble ein Schlüssel `bubbleId:<composerId>:<bubbleId>` → JSON mit `type` (1 = user, 2 = AI), `text`, `richText`, `codeBlocks`, `toolFormerData` (Tool-Aufrufe), `createdAt`/`timingInfo`.
- **Alter Chat**: `ItemTable` Schlüssel `workbench.panel.aichat.view.aichat.chatdata` → `{"tabs":[{"tabId","chatTitle","bubbles":[{"type":"user"|"ai","text","rawText","modelType"}]}]}`.
- **Robuste Erkennung**: Statt fester Schlüssel werden alle Werte gescannt, deren Schlüssel `composer`, `bubble` oder `aichat` enthält und deren JSON ein Array/Objekt mit Feldern `text` und `type` enthält; die bekannten Formen oben werden bevorzugt, Unbekanntes als `W_FORMAT_VARIANT` gezählt.
- **Mapping**: `type 1/user` → `user`/`human`; `type 2/ai` → `assistant`/`machine`; `toolFormerData` → `machine`. Zeitstempel: Bubble-`createdAt`, sonst `timingInfo.clientStartTime`, sonst Composer-`createdAt` + Reihenfolge. Projekt: über Workspace-DB, in der die `composerId` referenziert wird (`composer.composerData` in `ItemTable` der Workspace-DB listet die IDs).
- **Live**: Polling 60 s (nur wenn `state.vscdb` oder `-wal` neuere `mtime` hat) + sofort, wenn Cursor den Fokus verliert. `dedupe_key = <composerId>#<bubbleId>`.

### 15.6 Windsurf (`windsurf`)
**Status: weitgehend beim Bau verifizieren.** Windsurf (Codeium) speichert Cascade-Verläufe nach bisherigem Kenntnisstand als Protobuf unter `~/.codeium/windsurf/cascade/*.pb` (vermutlich nicht offen lesbar) und Memories/Regeln als Markdown unter `~/.codeium/windsurf/memories/` (`global_rules.md`); VS-Code-typische `state.vscdb` unter `~/Library/Application Support/Windsurf/User/`.
- Lesbar und sicher: `memories/*.md`, `global_rules.md`, projektbezogene `.windsurfrules` / `.windsurf/rules/*.md` in bekannten Projektordnern → Markdown-Records, `author = human` (vom Menschen geschriebene Regeln), `kind = fact`, Hinweis an §5 (Preferences-Kandidaten).
- Cascade-Verläufe: gleicher generischer Protobuf-Versuch wie 15.4; sonst `not_readable` mit Hinweis auf Windsurfs eigene Export-Funktion für einzelne Unterhaltungen (Markdown) → diese Dateien werden als `markdown`-Chat erkannt (Überschriften/Präfixe `## User` / `## Cascade` o. ä., Erkennung per Muster, Sprecherwechsel an diesen Überschriften).

### 15.7 Claude.ai-Export (`claude_export`)
**Erkennung**: §14.2. Dateien: `conversations.json`, optional `projects.json`, `users.json`, `memories.json`.

**`conversations.json`** (Array; Felder beim Bau gegen einen frischen Export verifizieren):
```json
{
  "uuid": "6c1f0a52-1b7e-4a6a-9d55-2f1e7b0c9a11",
  "name": "Tidepool pricing page",
  "summary": "",
  "created_at": "2025-06-11T18:02:41.512345Z",
  "updated_at": "2025-06-11T18:40:09.001Z",
  "account": {"uuid": "…"},
  "chat_messages": [
    {
      "uuid": "b0a7…", "parent_message_uuid": "00000000-0000-4000-8000-000000000000",
      "sender": "human", "text": "Draft three price tiers …",
      "content": [{"type": "text", "text": "Draft three price tiers …",
                   "start_timestamp": "…", "stop_timestamp": "…", "citations": []}],
      "created_at": "2025-06-11T18:02:41.900Z", "updated_at": "…",
      "attachments": [{"file_name": "notes.txt", "file_size": 812, "file_type": "text/plain",
                       "extracted_content": "…"}],
      "files": [{"file_name": "screenshot.png"}]
    }
  ]
}
```
**Mapping**:
- `sender = human` → `user`/`human`; `assistant` → `assistant`/`machine`.
- Text: `content[]` bevorzugt (Typen `text` → Text; `tool_use` → eigener `machine`-Record `<name>: <input-Kurzform>`; `tool_result` → `machine`/`log`; `thinking` → überspringen); sonst `text`.
- `attachments[].extracted_content` → eigener Record `speaker = user`, `author = quoted` (eingefügtes Dokument; immer `quoted`, der Mensch kann pro Anhang auf `human` umstellen), `kind = file`, `meta.file_name`. `files[]` ohne Inhalt → nur `meta.files`.
- Verzweigungen: Wenn `parent_message_uuid` vorhanden ist und mehrere Nachrichten denselben Parent haben → aktiver Pfad = Kette, die bei der zeitlich letzten Blatt-Nachricht endet; andere Zweige → `branch = Inactive` (gespeichert, `records.meta.branch = "inactive"`, in Ansichten gedimmt, in Recall nur auf Nachfrage), Reaction-Regeln wie ChatGPT (§7.3). Ohne `parent_message_uuid` → lineare Reihenfolge.
- `projects.json` (`uuid`, `name`, `description`, `prompt_template`, `docs[] {uuid, filename, content, created_at}`) → Project anlegen (Name), `prompt_template` als Record `user`/`human`/`plan` (vom Menschen geschriebene Projekt-Anweisung), `docs` als Datei-Conversation mit Authorship-Frage („Project knowledge: whose words?“, Standard `mixed`). Zuordnung Conversation → Projekt: falls `conversations[].project_uuid` o. ä. existiert, sonst keine (beim Bau prüfen).
- `memories.json` (falls vorhanden) → je Memory-Text ein Record `assistant`/`machine`/`fact` mit `meta.claude_memory = true` (von Claude formuliert), Hinweis an §5.
- `users.json` → nichts importieren (enthält E-Mail); nur `account.uuid` merken, um mehrere Konten zu unterscheiden (`conversations.meta.account`).

### 15.8 ChatGPT-Export (`chatgpt_export`)
**Erkennung**: §14.2. Dateien: `conversations.json` (gross, bis mehrere GB), `message_feedback.json`, `shared_conversations.json`, `user.json`, `chat.html`, Bilder (`file-*.png/jpg/webp`, `dalle-generations/`), Audio (`*.wav` bei Voice). Ab einer gewissen Grösse teilt OpenAI auf mehrere `conversations-00x.json` auf (beim Bau verifizieren; Parser akzeptiert `conversations*.json`).

**Struktur einer Conversation**:
```json
{
  "title": "Atlas sync bug",
  "create_time": 1718128961.51, "update_time": 1718130409.0,
  "conversation_id": "66689a41-7c1c-8000-a2b1-9f3d0c1e2f44", "id": "66689a41-…",
  "current_node": "n5",
  "default_model_slug": "gpt-4o", "gizmo_id": null, "is_archived": false,
  "mapping": {
    "root": {"id": "root", "message": null, "parent": null, "children": ["n1"]},
    "n1": {"id": "n1", "parent": "root", "children": ["n2"],
           "message": {"id": "n1", "author": {"role": "system"}, "content": {"content_type": "text", "parts": [""]},
                       "metadata": {"is_visually_hidden_from_conversation": true}}},
    "n2": {"id": "n2", "parent": "n1", "children": ["n3a", "n3b"],
           "message": {"id": "n2", "author": {"role": "user"}, "create_time": 1718128961.6,
                       "content": {"content_type": "text", "parts": ["Why does sync drop the last row?"]}}},
    "n3a": {"id": "n3a", "parent": "n2", "children": [], "message": {"author": {"role": "assistant"}, "…": "first answer"}},
    "n3b": {"id": "n3b", "parent": "n2", "children": ["n4"], "message": {"author": {"role": "assistant"}, "…": "regenerated"}},
    "n4": {"…": "user follow-up"}, "n5": {"…": "assistant"}
  }
}
```
**Aktiven Pfad rekonstruieren**:
1. Start bei `current_node`; fehlt er oder zeigt er ins Leere → Blatt mit der grössten `message.create_time` (bei Gleichstand: tiefster Knoten).
2. Über `parent` bis zur Wurzel laufen (Zyklus-Schutz: max. 100.000 Schritte, besuchte Menge; Zyklus → `E_FORMAT_CYCLE` für diese Conversation, Rest der Datei läuft weiter).
3. Umdrehen → Reihenfolge des aktiven Pfads.
4. Alle anderen Knoten = inaktive Zweige. Für jeden inaktiven Knoten: `branch = Inactive { sibling_of: <aktiver Geschwisterknoten>, reason }` mit `reason = regenerated` (Rolle assistant, Geschwister ebenfalls assistant) oder `edited` (Rolle user). Inaktive Zweige werden **gespeichert** (sie sind Teil des Denkens: verworfene Antworten), Reihenfolge nach `create_time`.

**Nachrichten filtern/abbilden**:

| `author.role` / `content.content_type` | Ergebnis |
|---|---|
| `system`, oder `metadata.is_visually_hidden_from_conversation = true` | überspringen |
| `user` + `text` | `user`/`human` |
| `user` + `multimodal_text` | Text aus `parts[]` (Strings), Bilder (`{"content_type":"image_asset_pointer","asset_pointer":"file-service://file-abc"}`) → `[image]` + Anhang, wenn `file-abc*` im ZIP liegt |
| `user` + `user_editable_context` (Custom Instructions) | ein Record pro Conversation höchstens, `user`/`human`/`plan`, `meta.custom_instructions = true`, Dedupe über Text-Hash (erscheint in vielen Conversations gleich) |
| `assistant` + `text` | `assistant`/`machine`/`answer`; `metadata.model_slug` → `meta.model` |
| `assistant` + `code` (Recipient `python`, `browser` …) | `machine`/`code` |
| `tool` + `execution_output`, `tether_browsing_display`, `tether_quote`, `system_error` | `machine`/`log` bzw. `error` |
| `assistant` + `thoughts`, `reasoning_recap` | überspringen (Setting `import_thinking`) |
| `assistant`/`tool` + `multimodal_text` mit DALL·E-Bild | `[image generated]` + Anhang |
| unbekannter `content_type` | Text aus `parts` (nur Strings), `W_CONTENT_TYPE` zählen |

**Weitere Dateien**: `message_feedback.json` (`[{"conversation_id","message_id"? ,"rating":"thumbsUp"|"thumbsDown","content"}]`, Feldnamen beim Bau verifizieren) → Reaction (§7.3, Konfidenz 1,0). `shared_conversations.json` → `meta.shared = true`. ChatGPT-Memories sind nach bisherigem Stand nicht im Export → Hub-Hinweis „Copy your ChatGPT memories from Settings → Personalization → Memory and paste them here“ mit Textfeld → je Zeile ein Record `assistant`/`machine`/`fact`, `meta.chatgpt_memory = true`, `capture_mode = import`.

**Zeit**: `create_time` ist Unix-Sekunden als Float → ms-genau UTC. Fehlt sie (häufig bei System/Tool) → Regel S3.5.

**Streaming**: `conversations.json` ist ein Top-Level-Array; Parser liest mit `serde_json::Deserializer::from_reader` + eigenem `SeqAccess`-Visitor Element für Element (RAM ≈ grösste einzelne Conversation). Fortschritt: Byte-Position im Reader / Dateigrösse.

### 15.9 Gemini / Google Takeout (`gemini_takeout`)
**Format** (JSON-Variante, beim Bau verifizieren): `MyActivity.json` = Array von
```json
{"header": "Gemini Apps", "title": "Prompted Plan a 3-day trip to Lyon",
 "time": "2025-04-02T07:41:12.345Z", "products": ["Gemini Apps"],
 "activityControls": ["Gemini Apps Activity"],
 "safeHtmlItem": [{"html": "<p>Here is a 3-day plan …</p>"}],
 "attachedFiles": ["photo.jpg"], "subtitles": [{"name": "…"}]}
```
- `title`: Präfix ist lokalisiert („Prompted “, „Eingegebener Prompt: “ o. ä.). Erkennung: Liste bekannter Präfixe in `ingest/patterns/takeout_prefixes.toml`; zusätzlich automatisch lernen: Das häufigste gemeinsame Präfix (≥ 60 % der Einträge, ≤ 40 Zeichen, endet auf Leerzeichen oder `:`) wird abgeschnitten. Einträge ohne Prompt (z. B. „Used Gemini Apps“, Feedback, Gems-Erstellung) → `machine`/`log` oder überspringen, wenn kein `safeHtmlItem`.
- Prompt → `user`/`human`; `safeHtmlItem[].html` → HTML → Markdown (`html2md`-Konvertierung, Links behalten) → `assistant`/`machine`.
- **Gruppierung** (Takeout kennt keine Gespräche): Einträge nach `time` sortieren; neue Conversation, wenn Abstand > 30 min zur vorigen Anfrage. Titel = erster Prompt (90 Zeichen). `external_id = gemini_takeout:<time des ersten Eintrags>`.
- HTML-Variante (`MyActivity.html`): Struktur `div.outer-cell` → `div.content-cell` mit Prompt-Text, Datum als lokalisierter String (Parser für en/de-Datumsformate, sonst `W_DATE_UNPARSED` + `claimed_at = NULL`). Hinweis im Hub: „JSON gives better dates – request the export again with JSON.“

### 15.10 Markdown-Ordner und Obsidian (`markdown`, `obsidian`)
**Erkennung**: Ordner mit ≥ 5 `.md`-Dateien. Vault = enthält `.obsidian/` (dann `kind = obsidian`). Discover sucht Vaults über `~/Library/Application Support/obsidian/obsidian.json` (`{"vaults":{"<id>":{"path":"…","ts":…,"open":true}}}`) sowie in `~/Documents` und iCloud-Obsidian-Container (`~/Library/Mobile Documents/iCloud~md~obsidian/Documents/*`).

**Ignoriert**: `.obsidian/`, `.trash/`, `.git/`, `node_modules/`, Ordner aus Obsidian-Setting „Excluded files“ (`.obsidian/app.json` → `userIgnoreFilters`), der CORTEX-eigene Notes-Ordner (`<vault>/CORTEX/` bzw. konfigurierter Vault-Ordner der Notes, sonst Endlosschleife: eigene Notes werden über `03_datenmodell.md`/`notes` geführt, nicht als Records importiert).

**Pro Datei**:
- **Frontmatter** (YAML zwischen `---` am Dateianfang; Parser `serde_yaml`, Fehler → Frontmatter als Text behandeln, `W_FRONTMATTER`): `tags` (Liste oder kommagetrennter String), `aliases`, `created`/`date`/`creation date` → `claimed_at` (falls parsebar), `updated`, `title`, alle anderen Felder → `conversations.meta.frontmatter` (für Collections, Grundlage §10.16).
- **Titel** = `title` aus Frontmatter, sonst Dateiname ohne `.md`.
- **Zeit**: Frontmatter-Datum > Daily-Note-Datum aus Dateinamen > Datei-`birthtime` > `mtime`.
- **Abschnitte** nach §2.1.
- **Wikilinks**: `[[Ziel]]`, `[[Ziel|Anzeige]]`, `[[Ziel#Überschrift]]`, `[[Ziel#^blockid]]`, Embeds `![[Datei.png]]`, `![[Notiz#Abschnitt]]`. Regex: `!?\[\[([^\]|#^]+)(#\^?[^\]|]+)?(\|[^\]]+)?\]\]`. Nicht innerhalb von Code (Fenced/Inline). Jeder Link → `links(from_type='record', from_id, to_type='file_ref', to_id=<ziel-conversation oder pending>, rel='mentions', created_by='user')`. Ziel-Auflösung wie Obsidian: exakter Pfad → Dateiname eindeutig im Vault → kürzester Pfad. Unaufgelöst → `meta.unresolved_links[]`, nach jedem Import erneut auflösen.
- **Markdown-Links** auf `.md`-Dateien (`[Text](Ordner/Datei.md)`, URL-kodiert) → ebenso.
- **Tags**: Frontmatter + Inline `#tag`, `#tag/unter`. Regex: `(?:^|[\s(])#([\p{L}\p{N}_\-/]*[\p{L}_\-/][\p{L}\p{N}_\-/]*)` – nicht in Code, nicht in URLs, nicht reine Zahlen (`#123`), nicht Überschriften (`# ` mit Leerzeichen). Gespeichert in `records.meta.tags` und als `links(rel='tagged')` zu einer Tag-Entity (Typ `tag`, `03_datenmodell.md`).
- **Block-IDs** `^abc123` am Zeilenende → `meta.block_ids`, damit `[[Note#^abc123]]` auf den richtigen Record zeigt.
- **Aufgaben** `- [ ]` / `- [x]` → `meta.tasks` (Vorschläge für Tasks, Grundlage §10.21).
- **Anhänge** (Bilder, PDFs im Vault) → eigene Datei-Records über die Bild-/PDF-Parser, verlinkt.
- **`.canvas`-Dateien** → nicht als Records, sondern an die Canvas-Funktion (`02_superset_funktionen.md`); Text-Karten (`nodes[].type = "text"`) zusätzlich als Records.

**Daily Notes**: `.obsidian/daily-notes.json` (`{"folder":"Journal","format":"YYYY-MM-DD","template":"…"}`, Standardformat `YYYY-MM-DD`) bzw. Plugin „Periodic Notes“ (`.obsidian/plugins/periodic-notes/data.json`, `daily.{folder,format}`). Moment.js-Format → chrono-Format übersetzen (`YYYY`→`%Y`, `MM`→`%m`, `DD`→`%d`, `ddd`→`%a`, `dddd`→`%A`, `MMMM`→`%B`, `[text]`→wörtlich). Dateien, deren Name zum Format passt → `claimed_at` = dieser Tag 12:00 lokal (wenn kein genaueres Datum), `conversations.meta.daily_note = "2026-03-03"`. Die Schnellerfassung (`note …`) hängt an genau diese Datei an (Grundlage §10.12).

**Authorship**: Hub-Frage §13.3 (Standard-Vorschlag bei Obsidian: „Mine“).

**Live**: FSEvents rekursiv. `Create/Modify` → Datei neu parsen, Abschnitte diffen (§2.1), nur Geänderte als `NewVersion`, Neue als `New`; entfernte Abschnitte → `meta.removed_in_file_at`. **Rename/Move**: FSEvents liefert Rename-Paare nicht zuverlässig → Erkennung: innerhalb von 2 s verschwindet Pfad A und erscheint Pfad B mit gleichem Inode **oder** gleichem Inhalts-Hash → `conversations.meta.path` aktualisieren, `external_id` bleibt (Ledger-Note `{"event":"file_moved"}`). **Delete** → nichts löschen, `meta.deleted_in_vault_at`.
**Änderungen durch CORTEX selbst** (Write-Editor, Schnellerfassung) werden im Watcher am Hash erkannt und nicht doppelt importiert (der Write-Pfad legt den Record selbst an, `02_superset_funktionen.md`).

**Randfälle**: Dateien > 5 MiB → nur die ersten 5 MiB, `W_FILE_TOO_LARGE`. Nicht-UTF-8 → `chardetng` erkennen, konvertieren, `meta.encoding`. Symlinks im Vault → nicht folgen (Schleifen). Konflikt-Dateien von Sync-Diensten (`* (conflicted copy).md`, `*.sync-conflict-*.md`) → normal importieren, `meta.sync_conflict = true`.

### 15.11 Apple Notes (`apple_notes`)
- **Weg 1 (Standard)**: Helper `cortex-notes` über JXA (`Application("Notes")`): pro Notiz `id()` (z. B. `x-coredata://…/ICNote/p123`), `name()`, `body()` (HTML), `creationDate()`, `modificationDate()`, `container().name()` (Ordner), Account-Name. Erfordert Automation-Berechtigung („CORTEX wants to control Notes“) → sonst `needs_permission`. Passwortgeschützte Notizen liefern keinen Inhalt → übersprungen, gezählt („3 locked notes were skipped“).
- **Weg 2 (Fallback, beim Bau verifizieren)**: Kopie von `~/Library/Group Containers/group.com.apple.notes/NoteStore.sqlite` (erfordert Festplattenvollzugriff), `ZICCLOUDSYNCINGOBJECT` (Titel, Daten, Ordner) + `ZICNOTEDATA.ZDATA` (gzip-komprimiertes Protobuf; Text in Feld 2 → 3 → 2). Nur nutzen, wenn Weg 1 verweigert ist und der Mensch Festplattenvollzugriff gibt.
- **Mapping**: Notiz = Conversation; HTML → Markdown (Überschriften, Listen, Checklisten → `- [ ]`, Tabellen → Markdown-Tabellen, Bilder → `[image]` + Anhang, wenn über Weg 2 erreichbar); Abschnitte nach §2.1. Ordner → `meta.folder` (Ausschlussregeln `folder:`). Apple-Datum (Weg 2: Sekunden seit 2001-01-01) → UTC.
- **Live**: Polling 10 min, nur Notizen mit `modificationDate > letzter Lauf`; sofort beim Verlassen der Notizen-App. Gelöschte Notizen (im Ordner „Recently Deleted“) → `meta.deleted_at_source`.
- **Authorship**: Hub-Frage (Standard „Mine“).

### 15.12 Notion (`notion`)
- **Export-ZIP** („Markdown & CSV“): verschachtelte ZIPs entpacken (§S1). Dateinamen `Seite <32hex>.md`, Unterseiten in gleichnamigem Ordner. Page-ID = die 32 Hex-Zeichen (→ `external_id`). Links zwischen Seiten sind relative, URL-kodierte Pfade (`[Plan](Atlas%20abc…%2FPlan%20def….md)`) → auflösen über die Hex-ID am Namensende. Datenbanken: `<Name> <hex>.csv` (sichtbare Spalten) und `<Name> <hex>_all.csv` (alle) → je Zeile ein Record wie CSV (§15.28) **und** die zugehörigen Seiten-`.md` als Dokumente; Datenbank-Eigenschaften stehen bei Seiten auch als `Key: Value`-Zeilen unter dem Titel → in `meta.properties` übernehmen und aus dem Text entfernen. Datum: Notion exportiert kein Erstellungsdatum in Markdown, ausser als Eigenschaft (`Created`, `Erstellt`) → sonst `claimed_at = NULL` (ehrlich „date unknown“), `meta.mtime_in_zip` nur informativ.
- **API** (Phase 7, optional): Integration-Token (`secret_…`/`ntn_…`) im Schlüsselbund; `POST https://api.notion.com/v1/search` (Header `Notion-Version: 2022-06-28`, beim Bau aktuelle Version prüfen), dann pro Seite `GET /v1/blocks/{id}/children` rekursiv (Paginierung `start_cursor`, 3 Requests/s Grenze, 429 → `Retry-After`). `created_time`, `last_edited_time`, `created_by.id`, `last_edited_by.id` → `claimed_at` und Authorship: Blöcke anderer Nutzer (≠ eigene User-ID aus `GET /v1/users/me`) → `quoted`. Live: Polling 30 min über `search` sortiert nach `last_edited_time`.
- **Randfälle**: Seiten ohne Titel („Untitled“) → Titel = erste Zeile. Exporte > 5 GiB in Teilen (`Part-1`, `Part-2`) → alle Teile müssen vorliegen; fehlt einer → `partial` mit Hinweis.

### 15.13 Evernote (`evernote`)
**Format** `.enex` (XML, Pull-Parser):
```xml
<en-export export-date="20260303T201405Z" application="Evernote" version="10.x">
  <note>
    <title>Atlas kickoff</title>
    <created>20240115T091200Z</created><updated>20240116T101500Z</updated>
    <tag>work</tag><tag>atlas</tag>
    <note-attributes><author>Lena Hart</author><source-url>https://…</source-url></note-attributes>
    <content><![CDATA[<?xml version="1.0"?><!DOCTYPE en-note SYSTEM "http://xml.evernote.com/pub/enml2.dtd"><en-note><div>…</div><en-todo checked="true"/>Done<en-media hash="5d41402abc4b2a76b9719d911017c592" type="image/png"/></en-note>]]></content>
    <resource><data encoding="base64">…</data><mime>image/png</mime><resource-attributes><file-name>board.png</file-name></resource-attributes></resource>
  </note>
</en-export>
```
- ENML (`en-note`) → Markdown; `<en-todo checked="true"/>` → `- [x]`; `<en-media hash=…>` → Anhang aus `<resource>`, dessen MD5 der Daten = `hash`; `<en-crypt>` → `[encrypted text]` (nicht entschlüsseln).
- Zeitformat `YYYYMMDDTHHMMSSZ` → UTC. `external_id = sha256(title ‖ created)`.
- `note-attributes/source-url` vorhanden **oder** `source = web.clip*` → Web-Clip → `author = quoted` unabhängig von der Hub-Wahl (Artikel anderer).
- Tags → `meta.tags`; Notizbuch: ENEX enthält es nicht, Dateiname der `.enex` (Export pro Notizbuch) → `meta.folder`.
- Base64-Ressourcen > 50 MiB → nicht dekodieren, `W_RESOURCE_TOO_LARGE`.

### 15.14 OneNote (`onenote`)
- **Kein offenes lokales Format auf dem Mac.** Zwei Wege:
  1. **Microsoft Graph** (Phase 8, beim Bau verifizieren): OAuth 2.0 Device-Code-Flow mit eigener App-Registrierung (Scope `Notes.Read`), `GET https://graph.microsoft.com/v1.0/me/onenote/pages?$select=id,title,createdDateTime,lastModifiedDateTime,parentSection&$top=100`, Inhalt `GET /me/onenote/pages/{id}/content` (HTML). Token-Refresh im Schlüsselbund. Live: Polling 60 min (`lastModifiedDateTime`). Throttling 429 beachten.
  2. **Export-Dateien**: Seiten, die der Mensch als `.docx`, `.pdf` oder `.html` exportiert hat → normale Datei-Parser; `.onepkg`/`.one` → `not_readable` mit Hinweis.
- HTML → Markdown wie Apple Notes; `data-tag="to-do"` → Aufgabe; Bilder per `GET` der `src`-URL (nur mit Token, nur Graph-Host).

### 15.15 Google Docs (`google_docs`)
- Takeout „Drive“ liefert Docs standardmässig als `.docx` (Exportformat in Takeout wählbar; Empfehlung im Hub: DOCX) → DOCX-Parser (§15.18) mit `source = google_docs`, Ordnerstruktur aus dem Takeout-Pfad → `meta.folder`. Einzeldateien „Download → Markdown (.md)“ → Markdown-Parser.
- Kommentare und Vorschläge sind in DOCX enthalten (`word/comments.xml`), Autoren ≠ eigener Name → `quoted`.
- Eigener Name: einmalig in Settings → Identity („Names you write under“, Liste, z. B. `Lena Hart`, `lena.hart`); wird für DOCX/Docs/PDF-Autoren-Abgleich verwendet (lokal, nie gesendet).

### 15.16 Google Keep (`google_keep`)
**Format** (Takeout `Keep/<Titel>.json`, recht stabil):
```json
{"color": "DEFAULT", "isTrashed": false, "isPinned": true, "isArchived": false,
 "title": "Atlas ideas", "textContent": "Offline mode first\nShare sheet",
 "textContentHtml": "<p dir=\"ltr\">…</p>",
 "listContent": [{"text": "Buy filament", "isChecked": false}],
 "labels": [{"name": "ideas"}], "attachments": [{"filePath": "1a2b.png", "mimetype": "image/png"}],
 "annotations": [{"url": "https://…", "title": "…", "source": "WEBLINK"}],
 "sharees": [{"isOwner": true, "type": "WRITER", "email": "…"}],
 "userEditedTimestampUsec": 1709489645000000, "createdTimestampUsec": 1709400000000000}
```
- Text = `textContent` oder Liste als `- [ ]`/`- [x]`; `isTrashed = true` → überspringen (Setting); `labels` → Tags; `createdTimestampUsec` (Mikrosekunden) → `claimed_at`; `sharees` mit mehr als dem Eigentümer → `meta.shared`, E-Mails **nicht** übernehmen. Anhänge aus demselben Ordner.

### 15.17 Day One (`day_one`)
**Format**: ZIP mit `<Journal>.json`, `photos/<md5>.<ext>`, `audios/`, `videos/`, `pdfs/`:
```json
{"metadata": {"version": "1.0"},
 "entries": [{"uuid": "A1B2…", "creationDate": "2025-09-14T19:22:03Z", "modifiedDate": "…",
              "timeZone": "Europe/Zurich", "text": "Long walk.\n\n![](dayone-moment://C3D4…)",
              "starred": false, "tags": ["walk"], "isAllDay": false,
              "location": {"localityName": "Zurich", "country": "Switzerland", "latitude": 47.37, "longitude": 8.54},
              "weather": {"temperatureCelsius": 14, "conditionsDescription": "Cloudy"},
              "photos": [{"identifier": "C3D4…", "md5": "9e10…", "type": "jpeg"}]}]}
```
- Eintrag = Record(s) nach §2.1, `author = human` (Tagebuch), Conversation = Kalendertag (lokal in `timeZone`) des Journals → Journal-Ansicht (Grundlage §10.22). `dayone-moment://<identifier>` → Foto `photos/<md5>.<type>` als Anhang, Text-Platzhalter `[photo]`. Ort/Wetter → `meta` (nur lokal; Ort ist sensibel → Feld `meta.location` wird nie an KI gesendet). Escapes von Day One (`\.` , `\-`) entfernen.

### 15.18 Word (`docx`)
- ZIP; `word/document.xml` mit Pull-Parser: Absätze `w:p`, Runs `w:r/w:t`, Tabs/Umbrüche, Tabellen `w:tbl` → Markdown-Tabellen, Listen über `w:numPr`. Überschriften über `w:pStyle` → `word/styles.xml` (`w:style/w:name` = `heading 1`…, auch lokalisierte IDs wie `berschrift1`).
- `docProps/core.xml`: `dcterms:created` → `claimed_at`, `dc:creator`, `cp:lastModifiedBy` → Authorship-Abgleich mit Identity (§15.15): Ersteller fremd → Vorschlag `quoted`.
- Änderungsverfolgung: `w:ins` (Autor fremd → Span `quoted`), `w:del` → nicht importieren. Kommentare (`word/comments.xml`) → eigene Records, Autor fremd → `other`/`quoted`, eigen → `user`/`human`, `meta.anchor_text`.
- `.doc` (alt) → `textutil -convert txt -stdout <datei>` (macOS-Bordmittel), ohne Struktur. `.rtf` → ebenso. `.pages` → ZIP, `QuickLook/Preview.pdf` falls vorhanden → PDF-Parser, sonst `not_readable` („Export from Pages as Word or PDF“) – beim Bau verifizieren.

### 15.19 Kindle (`kindle`)
**Format** `My Clippings.txt` (UTF-8 mit BOM), Einträge getrennt durch Zeile `==========`:
```
Deep Work (Cal Newport)
- Your Highlight on page 41 | Location 612-615 | Added on Monday, 3 March 2025 21:14:05

Clarity about what matters provides clarity about what does not.
==========
Deep Work (Cal Newport)
- Your Note on page 41 | Location 615 | Added on Monday, 3 March 2025 21:15:10

Use this for the Atlas focus blocks.
==========
```
- Zeile 1: Titel + Autor in letzter Klammer. Zeile 2: Metazeile, **lokalisiert** (de: `- Ihre Markierung auf Seite 41 | Position 612-615 | Hinzugefügt am Montag, 3. März 2025 21:14:05`). Muster-Datei `ingest/patterns/kindle.toml` mit en/de/fr/es/it/nl/pt/ja für Typ-Wörter (Highlight/Markierung/…, Note/Notiz, Bookmark/Lesezeichen), „page“, „Location/Position“ und Datumsformate; unbekannte Sprache → Typ aus der Leerzeile-Struktur ableiten (Lesezeichen haben leeren Text), Datum `NULL`.
- Highlight → `other`/`quoted`, `meta.book`, `meta.location`. Note → `user`/`human`, verknüpft mit dem Highlight, dessen Positionsbereich die Note-Position enthält (`links rel='relates_to'`). Bookmark → überspringen.
- **Erweiterte Highlights**: Kindle schreibt bei Erweiterung ein neues Highlight, das alte bleibt → bei überlappendem Positionsbereich im selben Buch und Text-Präfix-Gleichheit nur das **längere** behalten (das kürzere wird nicht importiert bzw. bei Re-Import als `NewVersion` behandelt).
- Conversation = Buch. Live: Mount von `/Volumes/Kindle` (DiskArbitration-Ereignis) → Datei lesen, Dedupe über `<buch>#<location>#<typ>#<sha8(text)>`.

### 15.20 Readwise (`readwise`)
- **API**: `GET https://readwise.io/api/v2/export/?updatedAfter=<iso>&pageCursor=<c>` mit Header `Authorization: Token <token>`; Antwort `{"count","nextPageCursor","results":[{"user_book_id","title","author","category","source","source_url","unique_url","book_tags","document_note","highlights":[{"id","text","note","location","location_type","highlighted_at","created_at","updated_at","url","color","tags":[{"name"}],"is_favorite","is_discard"}]}]}`. `updatedAfter` = letzter erfolgreicher Lauf (Cursor in `sources.settings.readwise_cursor`). Rate-Limit beachten (429 + `Retry-After`).
- **CSV** (Export „CSV“): Spalten `Highlight, Book Title, Book Author, Amazon Book ID, Note, Color, Tags, Location Type, Location, Highlighted at, Document tags`.
- Mapping wie Kindle: Highlight `quoted`, Note/`document_note` `human`; `is_discard = true` → überspringen. Conversation = `user_book_id`. Dedupe: Highlight-`id`. Kindle-Highlights, die zusätzlich über Readwise kommen → Kreuz-Dedupe über `text_fp` + Buchtitel (Familie `{kindle, readwise}`).

### 15.21 Slack (`slack`)
**Format** (Export-ZIP): `users.json` (`[{"id":"U0…","name","real_name","profile":{"display_name","email"}}]`), `channels.json`/`groups.json`/`dms.json`/`mpims.json`, je Channel ein Ordner mit `YYYY-MM-DD.json` = Array von Nachrichten `{"type":"message","subtype"?, "user":"U0…","text","ts":"1709489645.000200","thread_ts"?, "reply_count"?, "reactions":[{"name","users","count"}], "files":[…], "edited":{…}}`.
- **Identität**: Hub-Zustand `needs_identity` mit Liste der Nutzer (Anzeigename + Anzahl Nachrichten) → „Which one is you?“ (`sources.self_identity = {"slack_user_id":"U0…"}`).
- Eigene Nachrichten → `user`/`human`; andere → `other`/`quoted` mit `display_name`; Bots (`subtype = bot_message` oder `bot_id`) → `machine`. `subtype` `channel_join`, `channel_leave`, `channel_topic` … → überspringen.
- Text-Markup: `<@U0…>` → `@Anzeigename`, `<#C0…|name>` → `#name`, `<https://x|label>` → `[label](https://x)`, `&amp;`/`&lt;`/`&gt;` dekodieren.
- `ts` → `claimed_at` (Sekunden.Mikro), `dedupe_key = <channel>#<ts>`. Threads: `thread_ts ≠ ts` → `parent_external_id`. Conversation = Channel (nicht Tag); Projekt-Hinweis = Channel-Name.
- Datenschutz: Namen anderer werden vor KI-Versand zurückgehalten (Grundlage §12); E-Mails aus `users.json` werden nie gespeichert.

### 15.22 WhatsApp (`whatsapp`)
**Format**: `_chat.txt` (iOS, in ZIP mit Medien) oder `WhatsApp Chat with <Name>.txt` (Android). Zeilenformate (Auswahl, alle in `ingest/patterns/whatsapp.toml`):

| Plattform/Locale | Beispiel |
|---|---|
| iOS de | `[03.03.25, 21:14:05] Lena Hart: Bin unterwegs` |
| iOS en-US | `[3/3/25, 9:14:05 PM] Lena Hart: On my way` (vor `PM` steht oft U+202F) |
| Android de | `03.03.25, 21:14 - Lena Hart: Bin unterwegs` |
| Android en-US | `3/3/25, 9:14 PM - Lena Hart: On my way` |
| Android en-GB | `03/03/2025, 21:14 - Lena Hart: On my way` |

- Allgemeiner Regex (nach Entfernen von U+200E/U+200F am Zeilenanfang und Ersetzen von U+202F/U+00A0 durch Leerzeichen): `^\[?(\d{1,4}[./-]\d{1,2}[./-]\d{1,4}),? (\d{1,2}:\d{2}(?::\d{2})?(?: ?[AaPp]\.? ?[Mm]\.?)?)\]?(?: -|:)? ([^:]{1,80}?): (.*)$`. Zeilen ohne Treffer gehören zur vorigen Nachricht (Mehrzeiler). Treffer ohne `Name:`-Teil → Systemnachricht (Verschlüsselungshinweis, „X added Y“) → überspringen.
- **Datumsreihenfolge**: über alle Zeilen prüfen: erstes Feld > 12 kommt vor → Tag zuerst; zweites Feld > 12 → Monat zuerst; beides nie → Locale des Macs, bei Konflikt Frage im Hub („Is 03/04/25 the 3rd of April or March 4th?“). Zweistellige Jahre → 2000+.
- Medien: `<attached: 00000012-PHOTO-2025-03-03-21-14-05.jpg>` / `IMG-20250303-WA0001.jpg (file attached)` → Anhang aus ZIP; `<Media omitted>`, `image omitted`, `<Medien ausgeschlossen>` → `[media omitted]`. „This message was deleted“/„Diese Nachricht wurde gelöscht“ → überspringen.
- **Identität**: `needs_identity` mit Teilnehmerliste. Eigene → `user`/`human`; andere → `other`/`quoted`.
- Keine Message-IDs → `dedupe_key` nach §6.1; Re-Export desselben Chats (überlappende Zeiträume) → Dedupe greift.
- Grundlage-Hinweis: gerade hier ist die Ausschlussregel `source:whatsapp` (§10.2) und „Keep my messages out of my record“ vorgesehen.

### 15.23 Telegram (`telegram`)
**Format** `result.json` (Telegram Desktop, „Machine-readable JSON“). Vollexport: `{"personal_information":{"user_id":12345,"first_name",…},"chats":{"list":[Chat…]}}`; Einzel-Chat-Export: Top-Level = `Chat`. `Chat = {"name","type":"personal_chat"|"private_group"|"private_supergroup"|"public_channel"|"saved_messages"|"bot_chat","id","messages":[…]}`; Nachricht `{"id","type":"message"|"service","date":"2025-03-03T21:14:05","date_unixtime":"1741032845","edited","from","from_id":"user12345","text": "…" | ["Teil", {"type":"link","text":"https://…"}, …],"text_entities":[…],"reply_to_message_id","forwarded_from","photo","file","media_type","sticker_emoji"}`.
- Text: String direkt, Array → Teile verketten (`text` der Objekte). `type = service` → überspringen.
- Identität: Vollexport → `from_id == "user" + personal_information.user_id`; Einzelexport → `needs_identity`. `saved_messages` → alles `human`.
- `forwarded_from` gesetzt → `quoted` (auch bei eigenen Nachrichten). Bots → `machine`. Zeit: `date_unixtime` bevorzugt. Medien: relative Pfade (`photos/…`) im Export-Ordner → Anhänge; „(File not included…)“ → `[media not exported]`.

### 15.24 Discord (`discord`)
- **Offizielles Daten-Paket** (beim Bau verifizieren, zwei bekannte Varianten): `messages/index.json` (Channel-ID → Name) und je Channel `messages/c<ID>/channel.json` (`{"id","type","name","guild":{"id","name"},"recipients":[…]}`) + `messages.csv` (`ID,Timestamp,Contents,Attachments`) **oder** `messages.json` (`[{"ID","Timestamp","Contents","Attachments"}]`); neuere Pakete mit Grossbuchstaben (`Messages/`). Enthält **nur eigene Nachrichten** → alle `user`/`human`, keine Identitätsfrage. Conversation = Channel.
- **DiscordChatExporter-JSON** (Drittwerkzeug, vom Menschen erzeugt): `{"guild":{"id","name"},"channel":{"id","type","name","category"},"messages":[{"id","type","timestamp","timestampEdited","content","author":{"id","name","nickname","isBot"},"attachments":[…],"reference":{"messageId"}}]}` → `needs_identity` (Autorenliste); andere `quoted`, Bots `machine`.

### 15.25 Sprachmemos (`voice_memos`)
- **Fundort** (beim Bau verifizieren): macOS 14+: `~/Library/Group Containers/group.com.apple.VoiceMemos.shared/Recordings/` mit `*.m4a` und `CloudRecordings.db` (Tabelle `ZCLOUDRECORDING`: `ZCUSTOMLABEL`/`ZENCRYPTEDTITLE` Titel, `ZDATE` Sekunden seit 2001-01-01, `ZDURATION`, `ZPATH`, `ZUNIQUEID`); ältere: `~/Library/Application Support/com.apple.voicememos/Recordings/`. Erfordert Festplattenvollzugriff → sonst `needs_permission`. Alternativ: beliebiger vom Menschen gewählter Audio-Ordner.
- **Ablauf** pro Aufnahme (Job `transcribe`, Priorität 50): Dekodieren (Symphonia für AAC/M4A/MP3/WAV/FLAC; sonst `afconvert` als Fallback) → 16 kHz mono f32 → whisper.cpp (Modell nach Setting: `ggml-base` schnell, `ggml-large-v3-turbo` Standard auf ≥ 16 GB RAM, Metal an; Sprache `auto` oder fest) → Segmente mit Zeitmarken.
- **Records**: Segmente zu Absätzen zusammenfassen: neuer Record bei Pause ≥ 1,5 s **oder** nach 60 s Sprechzeit. `speaker = user`, `author = human` (eigene Memos; Setting pro Quelle, z. B. für aufgenommene Vorträge `quoted`), `claimed_at` = Aufnahmebeginn + Segment-Offset, `meta.audio = {attachment_id, start_ms, end_ms}` → Klick spielt genau diese Stelle. Audio wird **nicht** kopiert, sondern per Pfad + SHA-256 verlinkt (Setting „Keep a copy of audio“ = kopiert nach `attachments/`).
- `verified = 1` nur, wenn der Watcher die Datei innerhalb von 300 s nach ihrem `birthtime` gesehen hat (dann `claimed_at = birthtime`); die Transkription darf später kommen – der Ledger-Eintrag der **Audiodatei** (Hash der Datei, `op = add`, `author = human`, Inhalt `{"type":"audio","sha256":…}`) wird sofort geschrieben, der Text-Record mit `refers_to_seq` auf diesen Eintrag. So ist die Aufnahme sofort beweisbar, auch wenn Whisper eine Stunde braucht.
- **Randfälle**: Stille/kein Text → ein Record `[no speech]`; Whisper-Halluzinationen bei Stille („Thank you for watching“) → Segmente mit `no_speech_prob > 0,6` verwerfen; Aufnahmen > 3 h → in 30-min-Stücken verarbeiten (Checkpoint pro Stück).

### 15.26 PDF (`pdf`)
- Text mit Seiten über `cortex-vision` (PDFKit) – liefert pro Seite Text; Fallback ohne Helper: `pdfium-render` (beim Bau entscheiden, `docs/DECISIONS.md`).
- Seite mit < 20 sichtbaren Zeichen bei vorhandenem Bildinhalt → OCR dieser Seite (gerendert mit 200 dpi) → `meta.ocr = true`, `meta.ocr_conf`.
- Metadaten: `/Title`, `/Author`, `/CreationDate` (`D:20240115091200+01'00'`) → `claimed_at`, Authorship-Vorschlag über Identity (§15.15), sonst Hub-Wahl der Quelle (Standard für Einzeldateien aus Downloads: „Someone else's“).
- Records pro Seite(n) nach §2.1, `location.page_from/page_to` → Belege zeigen „p. 12“.
- Verschlüsselte PDFs (Passwort zum Öffnen) → `needs_user`; nur Rechte-Einschränkungen (Kopierschutz) → trotzdem lesen (lokal, eigener Besitz), `meta.restricted = true`.
- Kopfzeilen/Fusszeilen, die auf ≥ 60 % der Seiten identisch sind (erste/letzte Zeile), werden aus dem Record-Text entfernt (Original bleibt die Datei).

### 15.27 Bilder und OCR (`image`)
- Formate: PNG, JPEG, HEIC, TIFF, WebP, GIF (erstes Bild). `cortex-vision` mit `VNRecognizeTextRequest` (`recognitionLevel = .accurate`, `usesLanguageCorrection = true`, Sprachen aus Settings, Standard `["de-DE","en-US"]`).
- Blöcke mit Konfidenz < 0,3 verwerfen; Rest in Lesereihenfolge (oben → unten, links → rechts, Spalten-Erkennung über bbox-Cluster) zu einem Record. Kein Text (< 3 Zeichen) → Record `[image without text]` mit Anhang (das Bild ist trotzdem Teil der Akte und versiegelt).
- `claimed_at`: EXIF `DateTimeOriginal` + `OffsetTimeOriginal`, sonst `birthtime`. GPS-EXIF → `meta.location` (nie an KI).
- Screenshots (Dateiname `Screenshot …`/`Bildschirmfoto …` oder EXIF `UserComment = Screenshot`) → `kind = file`, `author = quoted` als Vorschlag (zeigen meist fremde Inhalte).

### 15.28 CSV (`csv`)
- Kodierung: BOM (UTF-8/UTF-16LE/BE) → entsprechend; sonst UTF-8, bei Fehler Windows-1252.
- Trennzeichen: Kandidaten `,` `;` `\t` `|`; gewählt wird das mit der konstantesten Feldanzahl > 1 über die ersten 50 Zeilen (Quote-aware, `csv`-Crate). Kopfzeile: erste Zeile, wenn ihre Felder nicht-numerisch und eindeutig sind.
- Assistent (UI) mit Vorschau der ersten 20 Zeilen: Spalten für **Text** (Pflicht, mehrere erlaubt → zusammengesetzt als `Spalte: Wert`-Zeilen), **Zeit** (Vorschlag: Spaltenname enthält `date|time|created|timestamp|datum|zeit` und ≥ 90 % der Werte parsebar), **Sprecher/Autor** (optional, Werte-Zuordnung auf `user/assistant/other`), **Gruppierung** (optional → Conversation, sonst eine Conversation pro Datei).
- Ein Record pro Zeile; leere Zeilen überspringen; `dedupe_key = <file_sha>#<zeilennr>` und zusätzlich `text_fp` (Re-Import einer erweiterten CSV erkennt alte Zeilen).
- Zeilen > 60.000 Zeichen → abschneiden (S3.3). > 1 Mio Zeilen → Hinweis vor Start mit Schätzung.

### 15.29 Webseiten (`web`)
- Auslöser: URL im Hub, `cortex import https://…`, Erweiterung „Save page“, Reader (Grundlage §10.19).
- Abruf: `reqwest`, `User-Agent: CORTEX/<version> (+local)`, Timeout 20 s, max. 10 MiB, max. 5 Redirects, nur `http(s)`, keine Cookies, kein JavaScript. Private/lokale Ziele (`127.0.0.0/8`, `10.0.0.0/8`, `192.168.0.0/16`, `169.254.0.0/16`, `::1`, `fc00::/7`) nur, wenn der Mensch die URL selbst eingegeben hat. Dieser Abruf ist ein „Weg nach draussen“ (die URL geht an den Server) und wird in „What can leave this Mac“ als „Fetching pages you save“ geführt.
- Extraktion: Readability-Algorithmus (`readability`-Crate oder Mozilla Readability im Web-Worker der App; Entscheidung in `docs/DECISIONS.md`) → Titel, Byline, Haupttext → Markdown. Fallback bei < 200 Zeichen Ergebnis: `<main>`/`<article>`, sonst Body-Text.
- Metadaten: `<link rel="canonical">` (→ `external_id` = normalisierte kanonische URL ohne `utm_*`, `fbclid`, `gclid`), `article:published_time` / JSON-LD `datePublished` → `meta.published_at` (**nicht** `claimed_at`; `claimed_at` = Abrufzeit, denn erfasst hat der Mensch die Seite jetzt, und das ist `verified`), `og:site_name`, `author`.
- `author = quoted`, `speaker = other`. HTML-Snapshot (bereinigt, ohne Skripte) als Anhang für spätere Neu-Extraktion.
- Paywall/Login-Seite (Text < 200 Zeichen und Begriffe `subscribe`, `sign in`, `log in`, `Anmelden`) → `W_PAYWALL`, trotzdem speichern, Hinweis „Only a preview could be read. Save it with the browser extension to keep what you see.“

### 15.30 Chrome-Erweiterung (`browser_ext`)
- Manifest V3, Content-Scripts standardmässig nur für `https://claude.ai/*`; `chatgpt.com` und `gemini.google.com` als `optional_host_permissions`, freigeschaltet erst nach Klick „Allow on this site“ (`chrome.permissions.request`), wie in der Grundlage verlangt. Pairing und Token: `07_mcp_cli_proxy_technik.md`.
- Erfassung über `MutationObserver` am DOM (keine Netzwerk-Interception, keine Cookies). Selektoren pro Seite in versionierten „Selector Packs“ (`extension/selectors/<site>.json`), damit Änderungen der Seiten ohne neue Erweiterungs-Version per Update behoben werden können. Eine Nachricht gilt als fertig, wenn ihr Text 2 s unverändert ist **und** der Streaming-Indikator fehlt.
- Senden an `POST http://127.0.0.1:<port>/v1/ingest/browser` mit `Authorization: Bearer <token>`:
```json
{"site": "claude.ai", "conversation_id": "6c1f0a52-…", "url": "https://claude.ai/chat/6c1f0a52-…",
 "title": "Tidepool pricing page",
 "messages": [{"index": 4, "role": "user", "text": "Make the middle tier cheaper", "observed_at": "2026-12-02T15:40:12.120Z",
               "client_message_id": "dom:4:9f2c…"}]}
```
- Mapping: `role user` → `user`/`human`, `assistant` → `assistant`/`machine`; `claimed_at = observed_at`, `capture_mode = live` → `verified`. `dedupe_key = <site>#<conversation_id>#<index>#<sha8(text)>`; Familie mit dem jeweiligen Export (§6.3), damit ein späterer Export nichts doppelt anlegt.
- Bearbeitete/neu generierte Antworten im Browser → gleicher Index, anderer Text → `NewVersion`.
- Wenn Record Live aus: Erweiterung puffert **nicht** (Pause heisst Pause), zeigt „Paused“.
- Antwort des Endpunkts: `202 {"accepted":3,"duplicates":1}`; `401` → Erweiterung zeigt „Pair again“; `409 record_live_off`.

### 15.31 Schnellerfassung (`manual`)
- Eingabe über `⌥⌘K`-Panel, Launcher, Menüleiste, `cortex add "…"`. Ablauf und Befehle (`note …`, `new note Titel`) in `08_design_bildschirme.md` / Grundlage §10.12; hier nur Ingestion:
  - Ein Record `user`/`human`, `capture_mode = live`, `claimed_at = sealed_at = now` → `verified`, Ledger sofort (`add_manual`, Phase 1). Ziel: Ledger-Eintrag < 50 ms nach Enter.
  - Sprache: Audio wird lokal aufgenommen, sofort als Audio-Eintrag versiegelt (wie 15.25), dann transkribiert (Priorität 100, Modell `ggml-base` für Geschwindigkeit, Ziel < 3 s für 15 s Audio auf M1).
  - `note …` → Text wird zusätzlich an die Tagesnotiz-Datei angehängt; der Vault-Watcher erkennt die Änderung am Hash als eigene und legt keinen zweiten Record an.
  - Redaction läuft auch hier (S7), Ausschlussregeln nicht (ausdrückliche Einzelhandlung).

### 15.32 MCP `remember` (`mcp`)
- Spezifikation des Tools in `07_mcp_cli_proxy_technik.md`. Ingestion: Record `speaker = assistant`, `author = machine` (fest, §7.1), `meta.client = "claude-code"` (aus der MCP-Client-Info), `kind` aus Parameter (validiert gegen die Kind-Liste), Space/Project aus Parametern, wenn der Client für diesen Space Schreibrecht hat, sonst `NULL` + Inbox-Hinweis.
- Conversation = `mcp:<client>:<session>` (Session-ID aus der MCP-Verbindung), damit alle Erinnerungen einer Agenten-Sitzung beisammen liegen.
- Rate-Limit: 60 `remember`/min pro Client (Schutz vor Schleifen), darüber `429` mit Text „CORTEX is receiving too many memories from this agent; try again in a minute.“; Texte > 20.000 Zeichen → abgelehnt (`invalid_params`).
- Duplikate (gleicher `text_fp` vom selben Client in 24 h) → kein neuer Record, Antwort verweist auf den bestehenden (`{"record_id":…, "duplicate":true}`).

### 15.33 Memory-Proxy (`proxy`)
- Spezifikation in `07_mcp_cli_proxy_technik.md` (Grundlage §8). Ingestion:
  - Pro Request: neue User-Nachricht(en) = die Nachrichten im Request, die nicht schon als Records in der Kette existieren (Proxy-Clients schicken jedes Mal den ganzen Verlauf). Erkennung: Kette = `proxy:<app>:<fp der ersten User-Nachricht + System-Prompt-Hash>`; Nachrichten werden über `text_fp` + Position dedupliziert, nur neue am Ende gespeichert.
  - System-Prompts der App → **nicht** als Record (nicht vom Menschen, oft riesig, oft proprietär); nur `sha256` in `conversations.meta.system_prompt_sha`.
  - Antwort (nach vollständigem Stream) → `assistant`/`machine`, `meta.model` aus der Antwort.
  - Tool-Definitionen/Tool-Aufrufe im Request → `machine` (gekürzt).
  - Der von CORTEX eingespielte `<cortex_memory>`-Block wird vor dem Speichern aus der gespeicherten Nachricht **entfernt** (er ist kein Wort des Menschen), stattdessen `recall_log`-Verweis in `meta.recall_id`.
  - `capture_mode = live`, `verified`. App-Erkennung (`meta.app`) über eigenen Pfad-Präfix pro App (`/apps/<name>/v1/...`) oder `User-Agent`; Schalter pro App (Grundlage §8).
  - API-Keys aus Headern werden nie gespeichert; Redaction zusätzlich auf allen Texten.

---

## 16. Erster Import (Onboarding) und Schnittstellen

- Reihenfolge nach „Set Up“: S0 für alle Importer (< 2 s) → Hub (§13.4) → „Bring in“ → Jobs mit Priorität 60, **Live zuerst**: Watcher starten, bevor der Backlog läuft (was ab jetzt passiert, ist sofort `verified`).
- Der Backlog läuft quellenweise nach Grösse aufsteigend (kleine Quellen sind schnell „fertig“ und zeigen Erfolg), innerhalb einer Quelle zeitlich aufsteigend (§0.7).
- Während des Imports: Canvas-Status „Living files are loading.“, Punkte fliegen einzeln ein (`ingest://record`-Events, `09_visualisierung_animation.md`); Chunk/Embed-Jobs starten erst, wenn der Backlog der Quelle fertig ist (sonst konkurrieren sie um den Schreiber).
- Abschluss-Screen mit echten Zahlen (§8.3) und, falls Embeddings fehlen: „Search by meaning is off. Turn on local embeddings (Ollama, ~270 MB download) for better recall.“ – der Download ist ein Weg nach draussen und braucht ein Ja.
- **CLI** (`07_mcp_cli_proxy_technik.md`): `cortex import <pfad|url|kind>` (erkennt per Sniff; `--as chatgpt_export` erzwingt), `cortex import status [job]`, `cortex jobs list|pause|resume|cancel <id>`, `cortex sources [--json]`, `cortex live on|off`, `cortex exclude add "<regel>"` / `list` / `remove <id>`, `cortex not-mine <conversation>`, `cortex redactions list|keep|remove <id>`. Alle mit `--json`.
- **MCP**: `import(path)`, `import_status(job)`, `add_exclusion(rule)`, `mark_not_mine(conversation)` rufen exakt dieselben Funktionen; Schreibaktionen von Agenten verlangen die Freigabe aus `07_mcp_cli_proxy_technik.md`, `add_exclusion` zeigt dem Menschen die Regel zur Bestätigung, bevor sie wirkt.

---

## 17. Performance, Speicher, 1 Million Records

### 17.1 Ziele (gemessen auf Apple M1, 16 GB, SSD; Release-Build; Benchmarks in `benches/ingest.rs`, Teil der Abnahme)

| Messgrösse | Ziel |
|---|---|
| Claude-Code-JSONL, Backlog (S1–S9 inkl. Redaction + Ledger + FTS) | ≥ 5.000 Records/s |
| ChatGPT `conversations.json` 1 GB | ≤ 6 min, Spitzen-RAM ≤ 400 MB |
| Markdown-Vault 10.000 Dateien / 40.000 Abschnitte | ≤ 60 s |
| Live: Zeile geschrieben → Record versiegelt → `ingest://record` | p50 ≤ 300 ms, p99 ≤ 1,5 s (inkl. 500 ms Debounce) |
| Schnellerfassung Enter → Ledger | ≤ 50 ms |
| Chunking | ≥ 20.000 Records/s |
| Embeddings lokal (`nomic-embed-text`, Ollama, Metal) | ≥ 80 Chunks/s (Messung + ehrliche ETA) |
| OCR (Vision, accurate) | ≥ 2 Bilder/s |
| Whisper `large-v3-turbo` | ≥ 8× Echtzeit; `base` ≥ 30× |
| Redaction-Overhead | ≤ 15 % der S3–S9-Zeit |
| App-UI während Backlog | 60 fps bleibt erhalten (Arbeit nur im Dienst, Events gedrosselt) |

Mittel dafür: vorbereitete Statements (`prepare_cached`), Batches à 500, eine Transaktion pro Batch, FTS-Trigger bleibt (externer Content), `PRAGMA synchronous = NORMAL` (WAL), Redaction-Vorfilter mit `RegexSet` (nur Regeln anwenden, deren Muster im Text vorkommen), JSON-Vorfilter per Substring (wie Phase 1) vor `serde_json`.

### 17.2 Speicherbedarf (Schätzung pro Record, für Anzeige vor dem Import)

| Teil | pro Record (Ø 600 Zeichen Text) | 1 Mio Records |
|---|---|---|
| `records` (Text + Spalten + Indizes) | ~1,1 KB | ~1,1 GB |
| `fts_records` | ~0,6 KB | ~0,6 GB |
| `ledger_entries` | ~0,25 KB | ~0,25 GB |
| `chunks` (1,15 Chunks/Record, Text dupliziert) | ~0,75 KB | ~0,75 GB |
| `embeddings` 768-dim f32 (nur ~60 % der Chunks, §S11) | ~2,1 KB | ~2,1 GB |
| … mit `int8` | ~0,55 KB | ~0,55 GB |
| Summe (f32 / int8) | ~4,8 / ~3,3 KB | **~4,8 / ~3,3 GB** |

Anhänge (Bilder, Audio-Kopien) kommen dazu und werden getrennt angezeigt. Vor jedem Import > 100.000 Records wird freier Speicher geprüft: benötigt × 1,5 + 2 GiB Reserve, sonst `needs_user` („Not enough free disk space: needs about 6.1 GB, 3.2 GB free.“).

### 17.3 Schätzfaktoren (S0)

| Quelle | Records pro Einheit |
|---|---|
| Claude Code | 42 Records pro 100 KB JSONL (nach Filter) |
| Codex CLI | 30 pro 100 KB |
| ChatGPT/Claude-Export | 1 Record pro 1,6 KB `conversations.json` |
| Markdown | 4 Abschnitte pro Datei |
| WhatsApp | 1 pro 70 Bytes |
| PDF | 0,6 pro Seite |

Faktoren werden nach jedem Import mit dem echten Ergebnis nachgeführt (`settings['estimate_factors']`, gleitender Mittelwert).

### 17.4 Verhalten bei 1 Million Records
- Import-Durchsatz bleibt konstant (nur Anhängen, B-Tree-Indizes auf monoton wachsenden Schlüsseln); Dedupe-Lookup über `records.hash` UNIQUE-Index (O(log n)).
- WAL: `wal_autocheckpoint = 4000` Seiten während Backlogs, danach Standard; nach jedem Backlog `PRAGMA wal_checkpoint(TRUNCATE)`.
- FTS: nach Backlogs > 100.000 Records im Leerlauf `INSERT INTO fts_records(fts_records) VALUES('optimize')` (Job, Priorität 10).
- `ANALYZE` nach jedem Backlog > 50.000 Records.
- Embeddings: ab 300.000 Chunks Vorschlag `int8`; Vektor-Suche in `05_gedaechtnis_recall.md`.
- UI: Listen virtualisiert, Zählungen über `records_stats`-Index (Phase 1), Visualisierung mit LOD (`09_visualisierung_animation.md`).
- Speicher des Dienstes während Import: ≤ 600 MB RSS unabhängig von der Akte-Grösse.
- Abnahme: Testfall 44 (synthetischer Korpus 1 Mio Records).

---

## 18. Fehler- und Warnungskatalog

| Code | Klasse | Bedeutung | Text im Hub (UI, Englisch) |
|---|---|---|---|
| `E_FORMAT_UNKNOWN` | permanent | Sniff fand keinen Parser | „CORTEX doesn't recognise this file yet.“ |
| `E_FORMAT_EMPTY` | permanent | erkannt, aber 0 Einheiten gelesen | „This looks like a {kind} file, but nothing could be read from it.“ |
| `E_FORMAT_DRIFT` | permanent (Teil) | > 20 % Einheiten kaputt | „This file looks different from what CORTEX expects. Imported {n} of {m}.“ |
| `E_FORMAT_CYCLE` | permanent (Conversation) | Zyklus im ChatGPT-`mapping` | „One conversation is damaged and was skipped.“ |
| `E_ARCHIVE_LIMIT` | permanent | ZIP-Grenzen (§S1) | „This archive is too large or unsafe to open.“ |
| `E_ARCHIVE_PASSWORD` | needs_user | passwortgeschützt | „This archive is password-protected. Open it in Finder first.“ |
| `E_PERMISSION_FDA` | needs_user | Festplattenvollzugriff fehlt | „CORTEX needs Full Disk Access to read {app}.“ |
| `E_PERMISSION_AUTOMATION` | needs_user | Automation verweigert | „Allow CORTEX to read Notes in System Settings → Privacy → Automation.“ |
| `E_AUTH` | needs_user | API 401/403 | „The {service} token stopped working. Enter a new one.“ |
| `E_IDENTITY` | needs_user | „wer bin ich“ fehlt | „Which of these people is you?“ |
| `E_NETWORK` | transient | Netzwerk | „Couldn't reach {host}. Trying again in {t}.“ |
| `E_RATE_LIMIT` | transient | 429 | „{service} asked CORTEX to slow down. Continuing at {time}.“ |
| `E_DB_BUSY` | transient | SQLite busy > 10 s | (nur Log) |
| `E_HELPER_TIMEOUT` | transient | Swift-Helper | „Reading {file} took too long. Trying again.“ |
| `E_DISK_FULL` | needs_user | < Reserve | „Not enough free disk space.“ |
| `E_CRASH_LOOP` | permanent | 3 Abstürze ohne Fortschritt | „Importing {file} keeps failing. It was set aside.“ |
| `E_NOT_READABLE` | permanent | Quelle verschlüsselt/unlesbar | „{app} stores this in a format CORTEX can't read yet.“ |
| `W_PARSE_UNIT`, `W_LINE_TOO_LONG`, `W_FILE_TOO_LARGE`, `W_FRONTMATTER`, `W_DATE_FUTURE`, `W_DATE_IMPLAUSIBLE`, `W_DATE_UNPARSED`, `W_NO_TIMESTAMPS`, `W_CONTENT_TYPE`, `W_FORMAT_VARIANT`, `W_ARCHIVE_UNSAFE_PATH`, `W_RESOURCE_TOO_LARGE`, `W_PAYWALL` | Warnung | einzelne Einheit betroffen | gesammelt unter „Show what was skipped“ mit Anzahl pro Code |

Jeder Fehler hat zusätzlich `detail` (Datei, Zeile/Eintrag-ID, technische Meldung) – sichtbar unter „Show details“, nie mit Inhalt aus der Akte im Log (Logs enthalten Pfade und IDs, keine Texte).

---

## Schema-Ergänzungen

Migration `004_ingest.sql`. Spalten, die der Phase-1-Code bereits angelegt hat (`records.external_id`, `records.author`, `records.reaction`, `records.truncated`, `records.ledger_seq`, `conversations.not_mine`, `sources.excluded`, Tabellen `ingest_cursors`, `redactions`), werden **nicht** erneut angelegt; die Migration prüft vorher mit `pragma_table_info`.

```sql
-- jobs: queue state
ALTER TABLE jobs ADD COLUMN checkpoint TEXT NOT NULL DEFAULT '{}';
ALTER TABLE jobs ADD COLUMN progress_detail TEXT NOT NULL DEFAULT '{}';
ALTER TABLE jobs ADD COLUMN attempts INTEGER NOT NULL DEFAULT 0;
ALTER TABLE jobs ADD COLUMN max_attempts INTEGER NOT NULL DEFAULT 6;
ALTER TABLE jobs ADD COLUMN next_run_at TEXT;
ALTER TABLE jobs ADD COLUMN lease_owner TEXT;
ALTER TABLE jobs ADD COLUMN lease_until TEXT;
ALTER TABLE jobs ADD COLUMN error_kind TEXT CHECK(error_kind IN ('transient','permanent','needs_user'));
ALTER TABLE jobs ADD COLUMN error_code TEXT;
ALTER TABLE jobs ADD COLUMN dedupe_key TEXT;
ALTER TABLE jobs ADD COLUMN parent_job_id INTEGER REFERENCES jobs(id);
ALTER TABLE jobs ADD COLUMN source_id INTEGER REFERENCES sources(id);
CREATE UNIQUE INDEX jobs_dedupe_active ON jobs(dedupe_key)
  WHERE dedupe_key IS NOT NULL AND status NOT IN ('done','failed','cancelled');
CREATE INDEX jobs_pick ON jobs(status, priority DESC, created_at);

-- sources: hub state
ALTER TABLE sources ADD COLUMN status TEXT NOT NULL DEFAULT 'discovered'
  CHECK(status IN ('discovered','awaiting_authorship','needs_identity','needs_permission','not_readable','later',
                   'kept_out','queued','importing','paused','watching','up_to_date','partial','error',
                   'export_requested','request_expired','missing','removed'));
ALTER TABLE sources ADD COLUMN discovered_at TEXT;
ALTER TABLE sources ADD COLUMN last_scan_at TEXT;
ALTER TABLE sources ADD COLUMN later_until TEXT;
ALTER TABLE sources ADD COLUMN authorship_default TEXT CHECK(authorship_default IN ('mine','mixed','someone_else'));
ALTER TABLE sources ADD COLUMN self_identity TEXT NOT NULL DEFAULT '{}';     -- {"slack_user_id":"U0…"} etc.
ALTER TABLE sources ADD COLUMN parser_version INTEGER;
ALTER TABLE sources ADD COLUMN stats TEXT NOT NULL DEFAULT '{}';             -- added, skipped, excluded, unknown_types, warnings
ALTER TABLE sources ADD COLUMN last_error_code TEXT;

-- ingest_cursors: file identity for rename/rewrite detection
ALTER TABLE ingest_cursors ADD COLUMN inode INTEGER;
ALTER TABLE ingest_cursors ADD COLUMN sha256 TEXT;                           -- whole-file sources
ALTER TABLE ingest_cursors ADD COLUMN last_imported_at TEXT;

-- records: derived ingestion columns (sealed words stay locked by records_words_immutable)
ALTER TABLE records ADD COLUMN text_fp BLOB;                                 -- 16-byte content fingerprint
ALTER TABLE records ADD COLUMN verified INTEGER NOT NULL DEFAULT 0;
ALTER TABLE records ADD COLUMN capture_mode TEXT NOT NULL DEFAULT 'import' CHECK(capture_mode IN ('live','import'));
ALTER TABLE records ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0;            -- not mine / hide rule
ALTER TABLE records ADD COLUMN ai_excluded INTEGER NOT NULL DEFAULT 0;       -- seal-only rule
ALTER TABLE records ADD COLUMN version_of INTEGER REFERENCES records(id);
ALTER TABLE records ADD COLUMN is_current INTEGER NOT NULL DEFAULT 1;
ALTER TABLE records ADD COLUMN branch TEXT NOT NULL DEFAULT 'active' CHECK(branch IN ('active','inactive'));
ALTER TABLE records ADD COLUMN reaction_conf REAL;
ALTER TABLE records ADD COLUMN reaction_by TEXT CHECK(reaction_by IN ('source','rules','ai','user'));
ALTER TABLE records ADD COLUMN author_override TEXT CHECK(author_override IN ('human','machine','quoted'));
ALTER TABLE records ADD COLUMN lang TEXT;
CREATE INDEX records_text_fp ON records(conversation_id, text_fp);
CREATE INDEX records_hidden ON records(hidden) WHERE hidden = 1;
CREATE INDEX records_ext ON records(source_id, external_id);

-- conversations
ALTER TABLE conversations ADD COLUMN fp BLOB;
ALTER TABLE conversations ADD COLUMN url TEXT;
CREATE INDEX conversations_fp ON conversations(fp);

CREATE TABLE conversation_versions(
  id INTEGER PRIMARY KEY,
  conversation_id INTEGER NOT NULL REFERENCES conversations(id),
  job_id INTEGER REFERENCES jobs(id),
  title TEXT, message_count INTEGER NOT NULL, fp BLOB, seen_at TEXT NOT NULL
);

-- same content seen again from another source/export
CREATE TABLE record_aliases(
  record_id INTEGER NOT NULL REFERENCES records(id) ON DELETE CASCADE,
  source_id INTEGER NOT NULL REFERENCES sources(id),
  external_id TEXT NOT NULL,
  seen_at TEXT NOT NULL,
  PRIMARY KEY(source_id, external_id)
);

-- passages with a different author inside one record
CREATE TABLE authorship_spans(
  id INTEGER PRIMARY KEY,
  record_id INTEGER NOT NULL REFERENCES records(id) ON DELETE CASCADE,
  start INTEGER NOT NULL, "end" INTEGER NOT NULL,
  author TEXT NOT NULL CHECK(author IN ('human','machine','quoted')),
  reason TEXT NOT NULL,
  created_by TEXT NOT NULL DEFAULT 'rules' CHECK(created_by IN ('rules','ai','user')),
  created_at TEXT NOT NULL
);
CREATE INDEX authorship_spans_record ON authorship_spans(record_id);

-- chunks: positions and embedding state
ALTER TABLE chunks ADD COLUMN start_char INTEGER;
ALTER TABLE chunks ADD COLUMN end_char INTEGER;
ALTER TABLE chunks ADD COLUMN embed_status TEXT NOT NULL DEFAULT 'pending'
  CHECK(embed_status IN ('pending','done','skipped_short','skipped_machine','blocked','failed'));
CREATE INDEX chunks_embed ON chunks(embed_status) WHERE embed_status = 'pending';
ALTER TABLE embeddings ADD COLUMN quant TEXT NOT NULL DEFAULT 'f32' CHECK(quant IN ('f32','int8'));

-- redaction details and allowlist
ALTER TABLE redactions ADD COLUMN masked TEXT;
ALTER TABLE redactions ADD COLUMN start INTEGER;
ALTER TABLE redactions ADD COLUMN "end" INTEGER;
ALTER TABLE redactions ADD COLUMN rule_id TEXT;
ALTER TABLE redactions ADD COLUMN decided_at TEXT;
ALTER TABLE redactions ADD COLUMN post_scan INTEGER NOT NULL DEFAULT 0;      -- found by "Scan existing entries"
CREATE TABLE redaction_allowlist(value_sha256 BLOB PRIMARY KEY, type TEXT NOT NULL, created_at TEXT NOT NULL);
CREATE TABLE redaction_rules(                                                  -- user-defined rules
  id TEXT PRIMARY KEY, type TEXT NOT NULL, pattern TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 1,
  builtin INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL
);

-- exclusion rules
CREATE TABLE exclusion_rules(
  id INTEGER PRIMARY KEY,
  rule_text TEXT NOT NULL,
  parsed TEXT NOT NULL,                       -- JSON AST
  action TEXT NOT NULL CHECK(action IN ('keep-out','hide','seal-only')),
  enabled INTEGER NOT NULL DEFAULT 1,
  hits INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL,
  created_by TEXT NOT NULL CHECK(created_by IN ('user','ai','system')),
  ledger_seq INTEGER
);

-- Record Live gaps
CREATE TABLE live_gaps(
  id INTEGER PRIMARY KEY,
  started_at TEXT NOT NULL, ended_at TEXT,
  reason TEXT NOT NULL CHECK(reason IN ('user','service_down','low_disk')),
  start_seq INTEGER, end_seq INTEGER
);

-- Request an export
CREATE TABLE export_requests(
  id INTEGER PRIMARY KEY,
  service TEXT NOT NULL,
  requested_at TEXT NOT NULL,
  status TEXT NOT NULL CHECK(status IN ('waiting','matched','expired','cancelled')),
  matched_path TEXT, matched_at TEXT,
  job_id INTEGER REFERENCES jobs(id)
);
CREATE TABLE seen_downloads(fingerprint BLOB PRIMARY KEY, path TEXT NOT NULL, kind TEXT, seen_at TEXT NOT NULL);

-- attachments (images, audio, original files), content-addressed
CREATE TABLE attachments(
  id INTEGER PRIMARY KEY,
  record_id INTEGER REFERENCES records(id) ON DELETE SET NULL,
  conversation_id INTEGER REFERENCES conversations(id),
  kind TEXT NOT NULL CHECK(kind IN ('image','audio','pdf','html','file')),
  sha256 TEXT NOT NULL,
  stored_path TEXT,                          -- under <CORTEX_HOME>/attachments, NULL if linked only
  original_path TEXT,
  mime TEXT, bytes INTEGER,
  ledger_seq INTEGER,                         -- audio sealed before transcription (§15.25)
  meta TEXT NOT NULL DEFAULT '{}',
  created_at TEXT NOT NULL
);
CREATE INDEX attachments_sha ON attachments(sha256);
CREATE INDEX attachments_record ON attachments(record_id);
```

Settings-Schlüssel (in `settings`, kein Schema): `record_live`, `heartbeat`, `jobs.paused`, `watch_downloads`, `import_thinking`, `embed_machine_output`, `embedding_storage`, `project_containers`, `identity_names`, `estimate_factors`, `redaction.entropy_threshold`, `ocr.languages`, `whisper.model`.

---

## Tests & Abnahme

### Fixtures (anlegen unter `crates/cortex-core/tests/fixtures/ingest/`, alle Inhalte erfunden)

| Pfad | Inhalt |
|---|---|
| `claude_code/projects/-Users-lena-code-atlas/s1.jsonl` | 12 Zeilen: 3 `user` (String, Array mit `text`+`image`, `tool_result` mit `is_error`), 4 `assistant` (`text`, `thinking`, `tool_use` Bash, `tool_use` Write mit Codeblock), 1 `system` `compact_boundary`, 1 `custom-title`, 1 `attachment`, 1 `queue-operation`, 1 `isCompactSummary`; `cwd` = `/Users/lena/code/atlas` |
| `claude_code/projects/…/s2_partial.jsonl` | 2 vollständige Zeilen + 1 Zeile ohne `\n` |
| `claude_code/projects/…/s3/subagents/agent-a1.jsonl` | Sub-Agent mit 2 `user` + 2 `assistant` |
| `claude_code/projects/…/s4_denied.jsonl` | Antwort mit `tool_use`, gefolgt von `tool_result` mit `toolDenialKind` |
| `claude_code/projects/…/s5_command.jsonl` | `user` mit `<command-name>/review</command-name><command-args>auth</command-args>` |
| `claude_code/projects/…/memory/MEMORY.md`, `memory/pricing.md` | Frontmatter `name`/`description`/`metadata.type` |
| `codex_cli/sessions/2026/03/03/rollout-2026-03-03T21-14-05-<uuid>.jsonl` | `session_meta`, `turn_context`, `response_item` user mit `<environment_context>` + echter Text, assistant `output_text`, `function_call`/`function_call_output` (exit_code 1), `reasoning`, doppelte `event_msg` |
| `gemini_cli/tmp/<sha256("/Users/lena/code/atlas")>/chats/session-1.json` | 4 Nachrichten (`user`, `gemini` mit `toolCalls`, `info`, `error`) |
| `cursor/make_fixture.rs` (Testcode) | erzeugt `state.vscdb` mit `cursorDiskKV`: `composerData:c1` (Headers-Variante) + 4 `bubbleId:c1:*`, und `ItemTable` mit altem `aichat`-Format; `workspace.json` |
| `antigravity/brain/7e1…/task.md`, `plan.md`; `conversations/7e1….pb` (512 Zufallsbytes) | |
| `claude_export/data.zip` | `conversations.json` (3 Conversations, eine mit Verzweigung über `parent_message_uuid`, eine mit `attachments.extracted_content`, eine mit `tool_use`), `projects.json` (1 Projekt mit `prompt_template` + 1 Doc), `users.json`, `memories.json` |
| `chatgpt_export/v1.zip` | `conversations.json` mit 4 Conversations: (a) Mapping wie Beispiel §15.8 mit `n3a`/`n3b`; (b) bearbeitete User-Nachricht; (c) `user_editable_context` in 2 Conversations gleich; (d) `multimodal_text` mit Bild `file-abc` (Bild im ZIP); `message_feedback.json` mit thumbsUp auf (a)/n5 |
| `chatgpt_export/v2.zip` | wie v1, aber (a) +1 neue Nachricht, 1 geänderter Text bei gleicher ID, 1 Nachricht entfernt, Titel geändert; plus 1 neue Conversation |
| `chatgpt_export/cycle.json` | 2 Conversations, eine mit Zyklus `n2.parent = n4` |
| `gemini_takeout/Takeout/My Activity/Gemini Apps/MyActivity.json` | 9 Einträge: 6 mit Präfix „Prompted “, 3 mit „Eingegebener Prompt: “; Abstände so, dass 3 Gruppen entstehen; 1 Eintrag ohne `safeHtmlItem` |
| `obsidian/vault/` | `.obsidian/daily-notes.json` (`format: "YYYY-MM-DD"`, `folder: "Journal"`), `.obsidian/app.json` mit `userIgnoreFilters: ["Archive/"]`, 8 Notizen: Frontmatter-Varianten (Liste/String-Tags, `created`), Wikilinks aller 5 Formen, Tags in Text/Code/URL/`#123`/Überschrift, Block-ID, Aufgaben, `Journal/2026-03-03.md`, `Archive/old.md`, kaputtes Frontmatter, eine Latin-1-Datei |
| `evernote/notebook.enex` | 3 Notizen: mit `en-todo`, mit `en-media` + passender `resource` (MD5 stimmt), Web-Clip mit `source-url`, `en-crypt` |
| `google_keep/Takeout/Keep/*.json` | Text-Notiz, Listen-Notiz, gelöschte Notiz (`isTrashed`), Notiz mit 2 `sharees` |
| `day_one/export.zip` | `Journal.json` mit 3 Einträgen (2 am selben Tag in `Europe/Zurich`, einer kurz vor Mitternacht UTC → lokal anderer Tag), 1 Foto `photos/<md5>.jpeg` |
| `redaction/secrets_positive.txt` | ≥ 45 Zeilen, je ein synthetisches Secret pro Regel 1–33 (gültige Prüfsummen für IBAN/Karte/AHV), erwarteter Typ als Kommentar `# expect: api_key` |
| `redaction/secrets_negative.txt` | ≥ 60 Zeilen: Git-Hashes, SHA-256, UUIDs, Pfade, CamelCase-Bezeichner ≥ 32 Zeichen, Versionsnummern, `password: process.env.X`, `password: ********`, Zahlen wie `18,932`, Uhrzeiten, Postleitzahlen, ISBN, Base64-Bild-Data-URI |
| `whatsapp/ios_de/_chat.txt` (+ 1 Bild im ZIP) | 25 Zeilen inkl. LRM-Marken, Mehrzeiler, Systemzeile, `<attached: …>`, gelöschte Nachricht |
| `whatsapp/android_en_us.txt` | 20 Zeilen mit U+202F vor `PM` |
| `whatsapp/ambiguous.txt` | nur Daten mit Tag und Monat ≤ 12 |
| `telegram/full/result.json` | `personal_information.user_id = 1001`, 2 Chats (persönlich mit Weiterleitung und Text-Array; `saved_messages`), Service-Nachricht |
| `slack/export.zip` | `users.json` (3 Nutzer, 1 Bot), `channels.json`, `general/2026-03-03.json` mit Mentions, Channel-Link, URL-Label, Thread, `channel_join` |
| `discord/package/messages/c123/{channel.json,messages.csv}` + `index.json` | 5 eigene Nachrichten |
| `kindle/My Clippings.txt` | BOM, en + de Metazeilen, erweitertes Highlight (überlappend), Note, Bookmark |
| `readwise/export.csv` | 6 Zeilen, eine davon Duplikat eines Kindle-Highlights |
| `docx/tracked.docx` | Überschriften 1–2, Tabelle, `w:ins`/`w:del` von „Max Muster“, Kommentar von „Max Muster“, `dc:creator = Lena Hart` |
| `pdf/text.pdf` (3 Seiten mit wiederholter Kopfzeile), `pdf/scanned.pdf` (1 Bild-Seite mit Text) | |
| `image/whiteboard.png` (gerenderter Text „Atlas v2 launch 14 April“), `image/blank.png` | |
| `csv/semicolon_cp1252.csv` | `;`-getrennt, Windows-1252 mit Umlauten, Datumsspalte `Datum` (`03.03.2026`) |
| `web/article.html` (vom Test-HTTP-Server ausgeliefert) | `canonical` mit `utm_source`, `article:published_time`, Werbe-Boilerplate |
| `archive/zipslip.zip`, `archive/bomb.zip` (generiert im Test) | `../../evil.txt`; 1 Eintrag 10 MiB → 4 GiB |
| `voice/memo.m4a` | 8 s gesprochener Satz (Text-zu-Sprache erzeugt, CC0) |

Tests, die macOS-Helper brauchen (`cortex-vision`, `cortex-notes`, Whisper), sind mit `#[cfg(target_os = "macos")]` + `#[ignore]`-frei markiert und laufen in der macOS-CI; alle anderen laufen überall.

### Testfälle

| # | Eingabe | Erwartetes Ergebnis |
|---|---|---|
| 1 | `claude_code/…/s1.jsonl` importieren | 3 `user`-Records davon 1 `human`-Text mit `[image]`, 1 `machine`/`error` (tool_result), 2 `assistant`-`answer`, 2 `machine`-Tool-Records, 1 `machine`-Log für `compact_boundary`, 1 `machine` für `isCompactSummary`; `thinking`, `attachment`, `queue-operation` nicht importiert; `stats.unknown_types` zählt sie; Conversation-Titel = `customTitle`; Projekt `atlas` |
| 2 | `s2_partial.jsonl` importieren, dann `\n` anhängen und Watcher-Ereignis auslösen | erst 2 Records, danach 3; `ingest_cursors.offset` = Dateigrösse |
| 3 | `subagents/agent-a1.jsonl` | eigene Conversation mit `meta.parent_session`, alle 4 Records `speaker = machine` |
| 4 | `s4_denied.jsonl` | Assistant-Record `reaction = rejected`, `reaction_conf = 0.9`, `reaction_by = 'rules'` |
| 5 | `s5_command.jsonl` | ein `user`/`human`-Record mit Text `/review auth` und ein `machine`/`log`-Record |
| 6 | `memory/*.md` | Records `kind = fact`, `author = human`, `meta.claude_memory.name` gesetzt; Datei ändern → nur geänderter Abschnitt als `NewVersion` + Ledger `amend` |
| 7 | Codex-Rollout | `<environment_context>`-Text → `machine`; echter User-Text → `human`; `function_call_output` mit exit_code 1 → `kind = error`; keine Duplikate aus `event_msg`; `reasoning` fehlt |
| 8 | Gemini-CLI-Session | Projekt = `atlas` (Hash-Abgleich); `gemini` → `assistant`; `toolCalls` → `machine`; `error` → `kind = error` |
| 9 | Cursor-Fixture-DB | 4 Bubbles korrekt (`type 1` → `user`, `2` → `assistant`), alte `aichat`-Tabs ebenso importiert; Projekt aus `workspace.json`; zweiter Lauf ohne Änderung → 0 neue Records |
| 10 | Antigravity-Fixture | `brain`-Markdown → Records `assistant`/`machine`/`plan`; `.pb` → Teilquelle `not_readable` mit `E_NOT_READABLE`, Hauptquelle `partial` |
| 11 | `claude_export/data.zip` | 3 Conversations; inaktiver Zweig mit `branch = inactive`; Anhang-Inhalt als `quoted`-Record; `tool_use` als `machine`; Projekt aus `projects.json` angelegt, `prompt_template` als `human`/`plan`; `users.json`-E-Mail nirgends in der DB (`SELECT … LIKE '%@%'` über `records`, `conversations.meta`) |
| 12 | `chatgpt_export/v1.zip` (a) | aktiver Pfad = n2, n3b, n4, n5 in dieser Reihenfolge; n1 (system, hidden) fehlt; n3a gespeichert mit `branch = inactive`, `reaction = rejected` (0,9) **und** `ledger_entries.reaction = 'rejected'`; n5 `reaction = kept` (1,0, `source`) |
| 13 | `v1.zip` (b), (c), (d) | (b) Antwort auf alte User-Fassung `rejected` 0,7; (c) Custom-Instructions-Record genau 1×; (d) Bild als Anhang mit `sha256`, Text enthält `[image]` |
| 14 | `chatgpt_export/cycle.json` | eine Conversation `E_FORMAT_CYCLE` in `stats.warnings`, die andere vollständig importiert; Quelle `partial` |
| 15 | `v1.zip`, dann `v2.zip` | Hub erkennt Re-Export; +1 Record neu; geänderte Nachricht → neuer Record mit `version_of`, alter `is_current = 0`, Ledger `op = 'amend'` mit `refers_to_seq`; entfernte Nachricht bleibt, `meta.absent_since_export` gesetzt; Titel neu, alter in `conversation_versions`; neue Conversation importiert; Gesamtzahl Ledger-Einträge = v1 + 3 (+ System-Notes) |
| 16 | Browser-Erweiterungs-Payload für Conversation (a) mit 2 Nachrichten (live), danach `v1.zip` | die 2 Records bleiben (verified), Export erzeugt für sie nur `record_aliases`, keine neuen Records; übrige Nachrichten neu mit `verified = 0` |
| 17 | Gemini-Takeout-JSON | Präfixe beider Sprachen entfernt; 3 Conversations nach 30-min-Regel; Eintrag ohne `safeHtmlItem` → nur User-Record; HTML-Antwort als Markdown mit Link |
| 18 | `obsidian/vault/` | `Archive/old.md` ignoriert; alle 5 Wikilink-Formen als `links` (aufgelöst oder `unresolved_links`); Tags nur aus Text/Frontmatter, nicht aus Code, URL, `#123`, Überschrift; `Journal/2026-03-03.md` → `claimed_at` 2026-03-03 12:00 lokal, `meta.daily_note`; kaputtes Frontmatter → `W_FRONTMATTER`, Datei trotzdem importiert; Latin-1-Datei korrekt mit `meta.encoding` |
| 19 | Vault-Datei umbenennen (gleicher Inhalt, neuer Pfad) | gleiche Conversation (`external_id` unverändert), `meta.path` neu, Ledger-Note `file_moved`, 0 neue Records |
| 20 | Einen Abschnitt einer Vault-Notiz ändern | genau 1 `NewVersion` (Ledger `amend`), andere Abschnitte unverändert; Änderung durch CORTEX-Write-Pfad (gleicher Hash) → 0 neue Records |
| 21 | `evernote/notebook.enex` | `- [x] Done`; Anhang mit MD5 = `hash`; Web-Clip `author = quoted` trotz Quelle „mine“; `en-crypt` → `[encrypted text]` |
| 22 | Keep-Takeout | Liste als Checkboxen; gelöschte Notiz fehlt; E-Mails der `sharees` nirgends gespeichert; `claimed_at` aus Mikrosekunden korrekt |
| 23 | Day-One-Export | 2 Conversations (Tage in `Europe/Zurich`, nicht UTC); Foto-Anhang verknüpft; `meta.location` vorhanden und in Recall-/KI-Payload-Test nicht enthalten |
| 24 | `secrets_positive.txt` Zeile für Zeile durch `redact()` | jede Zeile genau 1 Fund mit dem erwarteten Typ; Text enthält `‹secret:<type>›`; 0 übersehen |
| 25 | `secrets_negative.txt` | 0 Funde |
| 26 | Entropie-Grenzfälle: `aB3dE5fG7hJ9kL1mN3pQ5rS7tU9vW1xY3z` (zufällig, 34 Z.) vs. `ThisIsAVeryLongCamelCaseIdentifierName` vs. 40-stelliger Hex-Hash | erster ersetzt, zweiter und dritter nicht |
| 27 | Record mit `sk-ant-…` importieren, dann FTS-Suche nach dem Wert, Ledger-Inhalt (`record_content_by_id`), `chunks.text`, Export-JSON durchsuchen | Wert in keiner dieser Stellen, nur in `redactions.value`; `redactions.masked` = erste 4 + `…` + letzte 4 |
| 28 | Fund auf „Not a secret“ setzen, gleichen Wert erneut importieren | `redaction_allowlist` enthält Hash; Record hat Ledger-`amend` mit Klartext; neuer Import ersetzt nicht mehr. „Remove“ bei anderem Fund → `value IS NULL` |
| 29 | WhatsApp `ios_de`, `android_en_us` | Hub `needs_identity` mit Teilnehmern + Zählern; nach Wahl: eigene `human`, andere `other`/`quoted`; Mehrzeiler zusammengefügt; Systemzeile und gelöschte Nachricht fehlen; Bild als Anhang; `PM`-Zeiten korrekt (21:14) |
| 30 | `whatsapp/ambiguous.txt` | Job `blocked`/`needs_user` mit Frage zur Datumsreihenfolge; nach Antwort „day first“ korrekte Daten |
| 31 | Telegram-Vollexport | Identität automatisch (`user1001`); weitergeleitete eigene Nachricht `quoted`; Text-Array korrekt verkettet; `saved_messages` alle `human`; Service-Nachricht fehlt; Zeit aus `date_unixtime` |
| 32 | Slack-Export | `needs_identity`; `<@U02>` → `@Anna`, `<#C01|general>` → `#general`, `<https://x.test|Spec>` → `[Spec](https://x.test)`; Bot → `machine`; `channel_join` fehlt; Thread-Antwort hat `parent_external_id` |
| 33 | Discord-Paket | 5 Records `human`, keine Identitätsfrage, Conversation-Name aus `index.json` |
| 34 | Kindle-Clippings | BOM entfernt; de- und en-Metazeilen erkannt; vom erweiterten Highlight nur das längere; Note als `human` mit `relates_to`-Link zum Highlight; Bookmark fehlt |
| 35 | Readwise-CSV nach Kindle-Import | Duplikat-Highlight → nur `record_aliases`, kein neuer Record |
| 36 | `docx/tracked.docx` | Abschnitte nach Überschriften; Tabelle als Markdown; `w:del`-Text fehlt; `w:ins` von fremdem Autor als `quoted`-Span; Kommentar als eigener `other`/`quoted`-Record; `claimed_at` = `dcterms:created` |
| 37 | `pdf/text.pdf`, `pdf/scanned.pdf` (macOS) | Kopfzeile entfernt; `location.page_from/to` korrekt; gescannte Seite → `meta.ocr = true`, Text enthält „Atlas“ |
| 38 | `image/whiteboard.png`, `image/blank.png` (macOS) | erster Record enthält „Atlas v2 launch 14 April“; zweiter `[image without text]` mit Anhang, beide versiegelt |
| 39 | `csv/semicolon_cp1252.csv` | Trennzeichen `;`, Umlaute korrekt, Zeitspalte vorgeschlagen und `claimed_at` = 2026-03-03; Re-Import derselben Datei + 1 neue Zeile → 1 neuer Record |
| 40 | Webseite vom Test-Server | `external_id` ohne `utm_source`; `meta.published_at` gesetzt; `claimed_at` = Abrufzeit, `verified = 1`; `author = quoted`; Boilerplate entfernt; HTML-Snapshot als Anhang |
| 41 | Regelparser: `foldr:Journal/**`, `text~/[/`, `hide: source:telegram chat:"Familie"`, `tag:#private -tag:#share` | 1: Fehler „Unknown field `foldr` at column 1. Did you mean `folder`?“; 2: Regex-Fehler; 3 und 4: gültige AST mit Aktion/Negation |
| 42 | Regel `source:claude_code path:/Users/lena/code/client-x/**` aktiv, dann Import einer Session mit diesem `cwd` | 0 Records, 0 Ledger-Einträge für deren Inhalt, `exclusion_rules.hits` > 0; `seal-only`-Regel → Records vorhanden, `ai_excluded = 1`, keine Chunks/Embeddings; `hide`-Regel → `hidden = 1`, FTS findet sie nicht |
| 43 | „Not mine“ auf Conversation mit 50 Records, dann Undo | nach Not mine: FTS 0 Treffer, Chunks/Embeddings weg, Ledger-Note `not_mine`, Ledger-Einträge der Records unverändert, `ledger verify` grün; nach Undo: FTS-Treffer wieder da, Ledger-Note `not_mine_undone` |
| 44 | Synthetischer Korpus 1.000.000 Records (Generator aus §16 der Grundlage, Claude-Code-Format) | Import ≥ 5.000 Records/s im Mittel, RSS des Dienstes ≤ 600 MB, DB-Grösse ohne Embeddings ≤ 2,2 GB, Dedupe-Lookup p99 < 1 ms, zweiter Import desselben Korpus 0 neue Records in ≤ 1/3 der Zeit |
| 45 | Crash-Test: Import von `v1.zip`, Prozess nach Batch 3 per Fehlerinjektion (`CORTEX_TEST_PANIC_AFTER_BATCH=3`) beenden, Dienst neu starten | Job wird fortgesetzt (Checkpoint), Endergebnis: gleiche Menge `records.hash` und gleiche Anzahl `add`-Einträge wie ein ungestörter Lauf; keine Duplikate; `ledger verify` grün |
| 46 | Transienter Fehler (Mock-HTTP gibt 503) 7× | `next_run_at`-Abstände ≈ 5, 10, 20, 40, 80, 160 s (±20 %); nach 6 Versuchen `failed`; mit `Retry-After: 30` bei 429 genau 30 s |
| 47 | Fehlerinjektion: Parser stürzt bei Datei X 3× ohne Fortschritt ab | Job `failed`, `E_CRASH_LOOP`, andere Dateien der Quelle importiert, Quelle `partial` |
| 48 | Record Live aus, 10 s warten, an | Ledger: `gap`-Eintrag `record_live_off`, dann `record_live_on` mit `gap_seconds ≈ 10`; `live_gaps`-Zeile geschlossen; Proxy-Ingest während „aus“ → `409 record_live_off`, nichts gespeichert |
| 49 | Verifikationsregel: (a) Watcher-Zeile mit `timestamp` = jetzt, (b) Backlog-Zeile von 2024, (c) Zeile mit `timestamp` = jetzt − 10 min bei laufendem Watcher, (d) Datum in 2099 | (a) `verified = 1`; (b) 0; (c) 0; (d) `claimed_at = NULL`, `meta.claimed_at_raw`, `W_DATE_FUTURE` |
| 50 | `archive/zipslip.zip`, `archive/bomb.zip` | Zip-Slip-Eintrag übersprungen + `W_ARCHIVE_UNSAFE_PATH`, keine Datei ausserhalb von `imports/<job>/`; Bomb → `E_ARCHIVE_LIMIT` vor dem Schreiben von > 10 MiB |
| 51 | Downloads-Watcher (Testordner): `x.zip.crdownload` erscheint, wird nach 2 s zu `x.zip` umbenannt (ChatGPT-Fixture); danach Kopie unter anderem Namen | `.crdownload` ignoriert; `x.zip` nach 3 s Stabilität erkannt als `chatgpt_export`, bei offener `export_requests`-Zeile automatisch importiert (`status = matched`); Kopie nicht erneut gemeldet (`seen_downloads`) |
| 52 | Chunking des Beispiels aus §5 (2.150 Tokens) | 4 Chunks, alle 300–800 Tokens, kein Chunk schneidet innerhalb einer Codezeile, Überlappung 64 ± 32 Tokens, `start_char/end_char` decken den ganzen Text ab |
| 53 | `voice/memo.m4a` via Watcher (macOS) | Audio-Ledger-Eintrag sofort (< 1 s) mit `sha256`; Text-Record danach mit `refers_to_seq` auf den Audio-Eintrag, `meta.audio.start_ms/end_ms`; Text enthält den gesprochenen Satz (WER ≤ 15 %) |
| 54 | MCP `remember` mit Payload `{"text":"…","author":"human"}` 61× in 1 min | Records `author = machine`, `meta.client` gesetzt; 61. Aufruf `429`; gleicher Text zweimal → zweite Antwort `duplicate: true` |
| 55 | Proxy-Request mit System-Prompt, 3 Verlauf-Nachrichten (2 schon bekannt) und eingespieltem `<cortex_memory>`-Block | nur 1 neuer User-Record + 1 Assistant-Record; kein System-Prompt-Text in `records`; `<cortex_memory>` nicht im gespeicherten Text; `meta.recall_id` gesetzt; Authorization-Header nirgends gespeichert |
| 56 | Bring-in-Hub-Zustandsmaschine (Unit-Test über alle Übergänge der Tabelle §13.2) | jeder erlaubte Übergang gelingt, jeder nicht aufgeführte wird mit Fehler abgelehnt; „Remove from list“ löscht keine Records |
| 57 | Pre-Klassifikation: `nein, nicht so`, `perfekt!`, `Wie geht das?`, Tool-Ausgabe mit `Traceback` | `correction`, `praise`, `question`, `error`, `meta.kind_by = 'rules'` |
| 58 | Global „Pause processing“ während Backlog + gleichzeitig Live-Zeile | Backlog-Job `paused` innerhalb von 250 ms, Live-Record trotzdem versiegelt; „Resume“ setzt am Checkpoint fort |

### Abnahme dieses Teils
1. Alle Testfälle oben grün (macOS-CI inkl. Helper-Tests), `cargo clippy -- -D warnings` sauber.
2. Echter Import auf der Entwicklungsmaschine: Claude-Code-Historie (Backlog + 1 h Live), ein echter ChatGPT- **oder** Claude-Export, ein Obsidian-Vault; Ergebnis in `docs/PROGRESS.md` mit Zahlen (Records, Dauer, Records/s, übersprungen pro Code). Keine echten Inhalte in Logs, Tests oder Dokumentation.
3. Stichprobe: 50 zufällige importierte Records gegen das Original verglichen (Speaker, Author, Zeit, Text) – 50/50 korrekt; 20 zufällige Redaction-Funde – ≥ 19 echte Secrets.
4. `ledger verify` nach allen Imports grün; Manipulation eines importierten Records in der DB → rot.
5. Bring-in-Hub zeigt jeden Zustand aus §13.2 mindestens einmal in Screenshots (Demo-Akte), Kritiker ≥ 8/10 (`08_design_bildschirme.md`).
6. Formate mit „beim Bau verifizieren“ wurden gegen eine echte, aktuelle Datei geprüft; Abweichungen und die gewählte Lösung stehen in `docs/DECISIONS.md`, die Fixtures wurden angepasst.
