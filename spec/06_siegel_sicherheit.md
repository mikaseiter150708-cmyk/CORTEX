# 06 – Siegel, Zeitstempel, Beweise, Sicherheit & Bedrohungsmodell

> Ausbau von §5.10 und §12 der Grundlage `CORTEX_Prompt.md`. Diese Datei ist der Bauauftrag für alles, was die Akte vertrauenswürdig und privat macht: Ledger, Tagesblöcke, Merkle-Bäume, öffentliche Zeitstempel, Proof-Pakete, den offenen Prüfer, Verschlüsselung, Sperre, Datenabfluss-Kontrolle, Vergessen, Backups und das Bedrohungsmodell.
>
> Verwandte Dateien (nicht hier ausgeschrieben): `03_datenmodell.md` (verbindliches DDL, hat bei DB-Fragen Vorrang), `04_import.md` (Parser, Redaction beim Import, Dedupe), `05_gedaechtnis_recall.md` (Recall-Packen, Provenance, Lessons), `07_mcp_cli_proxy_technik.md` (MCP-Tools, CLI, Proxy-URLs, Prozessarchitektur, Build/Release), `08_design_bildschirme.md` (Bildschirme, UI-Texte), `09_visualisierung_animation.md` (Kristallisation, Lichtstrahl, Proof-Falten), `02_superset_funktionen.md` (Sync, Publish, Plugins, Meetings, Screen Memory).

---

## 0. Konventionen

### 0.1 Sprache der Anforderungen
- **MUSS** / **DARF NICHT**: harte Anforderung, ein Test prüft sie (Abschnitt „Tests & Abnahme“).
- **SOLL**: Standard, Abweichung nur mit Eintrag in `docs/DECISIONS.md`.
- **Beim Bau prüfen**: Detail, das gegen die Original-Spezifikation bzw. die aktuelle Bibliotheksversion geprüft werden muss, bevor Code darauf baut. Diese Stellen sind am Ende unter „Offene Punkte“ gesammelt.

### 0.2 Byte-Notation
| Notation | Bedeutung |
|---|---|
| `‖` | Byte-Verkettung |
| `H(x)` | SHA-256 über die Bytes `x` (FIPS 180-4), Ergebnis 32 Bytes |
| `u8(n)`, `u32be(n)`, `u64be(n)` | vorzeichenlose Ganzzahl, 1/4/8 Bytes, Big-Endian |
| `i64be(n)` | vorzeichenbehaftete 64-bit-Ganzzahl, Zweierkomplement, Big-Endian |
| `lp(s)` | `u32be(len(b)) ‖ b`, wobei `b` die UTF-8-Bytes von `s` sind (bzw. die rohen Bytes, wenn `s` schon Bytes ist) |
| `opt_u64(v)` | `0x00` wenn `v` fehlt, sonst `0x01 ‖ u64be(v)` |
| `opt_i64(v)` | `0x00` wenn `v` fehlt, sonst `0x01 ‖ i64be(v)` |
| `opt_str(v)` | `0x00` wenn `v` fehlt, sonst `0x01 ‖ lp(v)` |
| `hex(x)` | Kleinbuchstaben-Hex ohne Präfix, immer 2 Zeichen pro Byte |
| `b64(x)` | Base64 Standard-Alphabet mit Padding (RFC 4648 §4) |
| `b64url(x)` | Base64url ohne Padding (RFC 4648 §5) |
| `0^32` | 32 Null-Bytes |

Alle Zeitangaben im Hash sind **Mikrosekunden seit Unix-Epoche (UTC)** als `i64`. In JSON-Dateien werden sie zusätzlich als RFC-3339-String mit `Z` und genau 6 Nachkommastellen angegeben (`2026-12-02T14:00:00.000000Z`); massgeblich für jede Prüfung ist immer die Ganzzahl.

### 0.3 Verhältnis zur Grundlage (präzisiert, nicht geändert)
Die Grundlage nennt die Formeln in Kurzform. Diese Datei legt die exakte Serialisierung fest. Drei Präzisierungen sind bewusst und werden in `docs/DECISIONS.md` übernommen:

1. **Domänen-Tags.** Jede Hash-Eingabe beginnt mit einem festen ASCII-Tag mit abschliessendem Null-Byte (`cortex:content:v2\0`, `cortex:entry:v2\0`, `cortex:fingerprint:v2\0`). Grund: Ein Wert aus einem Kontext kann nie als gültiger Wert eines anderen Kontexts durchgehen. Die Merkle-Knoten nutzen stattdessen die Präfixe `0x00`/`0x01` aus RFC 9162.
2. **`entry_hash` bindet alle Ledger-Spalten.** Die fünf Kernfelder der Grundlage (`prev_hash ‖ seq ‖ sealed_at ‖ author ‖ content_hash`) stehen unverändert vorne und in dieser Reihenfolge. Danach folgen `op`, `refers_to_seq`, `reaction`, `claimed_at`, `entry_id`. Ohne diese Erweiterung könnte jemand unbemerkt aus einem `tombstone` ein `add` machen oder eine Reaktion umdrehen.
3. **„Normalisierter Inhalt“ ist ein Umschlag (Envelope).** Der Inhalt eines Eintrags ist nicht nur der Text, sondern ein kleines, eindeutig serialisiertes Paket aus Text und Metadaten (Art, Sprecher, Quelle …), siehe §1.4. So beweist ein Proof auch, *was* der Eintrag war (Idee, Antwort, Note-Version), nicht nur seine Zeichen.

Formatversion dieser Datei: **Ledger v2, Proof-Format `cortex-proof` Version 2.** Version 1 bezeichnet den bereits existierenden Prototyp (siehe §3.5).

### 0.4 Bibliotheken (verbindlich, keine Eigenbau-Kryptografie)
| Zweck | Rust-Crate | Hinweis |
|---|---|---|
| SHA-256 | `sha2` (Feature `asm` auf aarch64/x86_64) | |
| Zufall | `rand_core::OsRng` bzw. `getrandom` | nutzt auf macOS `getentropy`/`SecRandomCopyBytes` |
| HKDF | `hkdf` + `sha2` | RFC 5869 |
| Passwort-KDF | `argon2` (Argon2id) | RFC 9106 |
| AEAD | `chacha20poly1305` (`XChaCha20Poly1305`, `aead::stream`) | Blobs, Spool, Schlüssel-Wrapping |
| Konstantzeit-Vergleich | `subtle` | Tokens, MACs |
| Geheimnisse im Speicher | `zeroize`, `secrecy` | |
| Datenbank | `rusqlite` mit Feature `bundled-sqlcipher-vendored-openssl` | SQLCipher 4.x |
| Schlüsselbund | `security-framework` | Generic Password, Access Control |
| Touch ID | `objc2-local-authentication` (oder kleines Swift-Plugin) | `LAContext` |
| ASN.1 / CMS / TSP | `der`, `x509-cert`, `cms`, `x509-tsp` | RustCrypto „formats“ |
| Signaturprüfung | `rsa`, `p256`, `p384`, `ecdsa`, `sha2` | |
| Zertifikatspfad | `rustls-webpki` (EKU `id-kp-timeStamping`, Prüfzeit = `genTime`) | beim Bau prüfen, ob beliebige EKU-OIDs unterstützt sind; sonst eigene, getestete Pfadprüfung nach RFC 5280 §6 (Teilmenge) |
| Backup-Verschlüsselung | `age` | Format `age-encryption.org/v1` |
| ZIP | `zip` | deterministisch schreiben, im Speicher lesen |
| PDF | `krilla` oder `printpdf` (beim Bau wählen) | Vektor, eingebettete Subset-Fonts |
| QR-Code | `qrcode` | |
| Zeitzonen | `chrono` + `chrono-tz` | IANA-Datenbank |
| Unicode-NFC | `unicode-normalization` | |

OpenTimestamps hat keine gepflegte Rust-Bibliothek. Das `.ots`-Format ist klein und vollständig spezifiziert; CORTEX implementiert **nur** Parsen, Serialisieren und das Anwenden der Operationen (§4.3) und testet gegen echte `.ots`-Dateien aus dem Repository `opentimestamps-client` sowie gegen den Python-Referenzclient. Keine eigene Kryptografie: alle Operationen sind Standard-Hashes.

---

## 1. Das Ledger

### 1.1 Was ins Ledger kommt
Das Ledger ist die Akte. Es enthält **jede** Aussage des Menschen und jede Maschinen-Antwort, die CORTEX aufnimmt, jede Version einer Note und jedes Ereignis, das die Lückenlosigkeit betrifft. Abgeleitetes (Facts, Lessons, Embeddings, Tags, Ordner, Zusammenfassungen) kommt **nicht** ins Ledger; es darf sich jederzeit ändern.

| Ereignis | `op` | `author` | `payload_type` (Envelope-Tag 0x01) | `refers_to_seq` |
|---|---|---|---|---|
| Record aufgenommen (Import, Watcher, Proxy, Erweiterung, Schnellerfassung) | `add` | aus Authorship: `human` / `machine` / `quoted` | `record` | – |
| Neuere Version derselben Nachricht aus einem Re-Export | `amend` | wie Original | `record` | Seq der letzten Version |
| Eintrag korrigiert (`edit_entry`, „Talk to it“: „es muss 400 heissen“) | `amend` | `human` (Mensch) bzw. `machine` (MCP/Plugin) | `record` | Seq der letzten Version |
| Note-Version gespeichert (Write, Obsidian-Datei geändert, KI-Note erzeugt/aktualisiert) | erste Version `add`, danach `amend` | `human` bzw. `machine` | `note_version` | bei `amend`: Seq der letzten Version |
| Reaktion des Menschen auf eine Maschinen-Antwort wird später erkannt oder gesetzt | `add` | `system` (erkannt) / `human` (gesetzt) | `reaction` | Seq der Maschinen-Antwort |
| Outcome einer Direction | `outcome` | `human` bzw. `machine` | `outcome` | `directions.first_seq` |
| Vergessen („Forget“) | `tombstone` | `system` | `tombstone`, Grund `forget` | Seq des vergessenen Eintrags |
| „Not mine“ | `tombstone` | `human` | `tombstone`, Grund `not_mine` | Seq jedes betroffenen Eintrags |
| Ausschlussregel rückwirkend angewendet | `tombstone` | `human` | `tombstone`, Grund `excluded` | Seq jedes betroffenen Eintrags |
| „Not mine“/Ausschluss rückgängig gemacht | `add` | `human` | `system`, Grund `tombstone_revoked` | Seq des Tombstones |
| Genesis (erster Eintrag überhaupt) | `add` | `system` | `system`, Grund `genesis` | – |
| Record Live pausiert / fortgesetzt | `add` | `system` | `system`, Grund `capture_paused` / `capture_resumed` | – |
| Ledger-Zeitzone geändert | `add` | `system` | `system`, Grund `timezone_change` | – |
| Uhr sprang zurück (§1.2) | `add` | `system` | `system`, Grund `clock_skew` | – |
| Kettenbruch anerkannt (§3.4 R3) | `add` | `system` | `system`, Grund `chain_break_acknowledged` | letzte gültige Seq |
| Wiederherstellung aus Backup | `add` | `system` | `system`, Grund `restored_from_backup` | – |
| Übernahme eines Prototyp-Ledgers v1 | `add` | `system` | `system`, Grund `v1_bridge` | – |
| MCP `remember`/`correct`/`decide`, Plugin-Schreibaktion | `add` | `machine` (Client-Name im Envelope) | `record` | – |

Regeln:
- **Dedupe vor dem Ledger.** Ein Re-Import, der laut `04_import.md` als Duplikat erkannt wird, erzeugt **keinen** Ledger-Eintrag. Nur eine inhaltlich neue Version erzeugt ein `amend`.
- **Redaction vor dem Ledger.** Versiegelt wird der Text so, wie er nach der Import-Redaction in `records.text` steht (also mit `‹secret:type›`). Entscheidet der Mensch später „behalten“, entsteht ein `amend` mit dem wiederhergestellten Text. Ein Proof kann deshalb nie versehentlich einen API-Key preisgeben, der beim Import erkannt wurde.
- **`author` aus Authorship.** Speaker `user` → `human`; `assistant` und `machine` → `machine`; `other` → `quoted`. Besteht ein Record aus gemischten Passagen (Mensch zitiert fremden Text), ist `author` die überwiegende Herkunft nach Zeichenzahl, und die Spannen stehen im Envelope-Feld 0x0C.
- **`reaction`** wird beim Import direkt im `add` gesetzt, wenn der Verlauf schon bekannt ist (ganzer Export liegt vor). Bei Live-Aufnahme ist sie im Moment des Siegelns unbekannt, deshalb ein späterer `reaction`-Eintrag.
- **`claimed_at`** ist gesetzt, wenn die Quelle ein eigenes Datum nennt, das vor `sealed_at` liegt (Importe). Bei Live-Erfassung ist `claimed_at` NULL; im UI gilt dann `claimed_at = sealed_at` und das Siegel-Symbol ist voll („verified“). Liegt das Quell-Datum weniger als 5 Minuten vor `sealed_at`, wird es als Live-Erfassung behandelt (`claimed_at` NULL).

### 1.2 Zeit: `sealed_at`, Uhr-Monotonie, Uhrsprünge
- `sealed_at` = Zeitpunkt, zu dem CORTEX den Eintrag in die Kette schreibt, aus der Systemuhr (`SystemTime::now()`), in Mikrosekunden UTC.
- **Monotonie:** `sealed_at(n) = max(now_us, sealed_at(n−1))`. Gleichstand ist erlaubt, Rückschritt nie.
- **Uhr zurückgesprungen:** Ist `now_us < sealed_at(n−1) − 2_000_000` (mehr als 2 s zurück), wird geklemmt (Regel oben), im Log `ledger.clock_back` vermerkt und – höchstens einmal pro Stunde – ein `system`-Eintrag `clock_skew` mit Text `observed_us=<now>\nhead_us=<head>` angehängt.
- **Uhr vorgesprungen:** Wird beim Stempeln erkannt: Liegt das `sealed_at` des letzten Eintrags eines Blocks mehr als 10 Minuten **nach** der `genTime` des RFC-3161-Tokens, ist die lokale Uhr vorgelaufen. Der Block bekommt im Verify den Hinweis „clock ahead“ (gelb), die Proofs zeigen dann ausdrücklich nur die externe Zeit als Beweis.
- Die Datenbankspalte `sealed_at` hat den Typ, den `03_datenmodell.md` festlegt. Für den Hash zählt ausschliesslich der `i64`-Mikrosekundenwert; eine Text-Darstellung wird verlustfrei umgerechnet (Mikrosekunden sind die feinste gespeicherte Auflösung).
- `claimed_at` ebenso in Mikrosekunden; Quellen mit Sekundenauflösung werden mit `×1_000_000` übernommen, Quellen ohne Zeitzone gelten als UTC und werden im Envelope **nicht** zusätzlich markiert (das Datum ist ohnehin „unverified“).

### 1.3 Normalisierung
Normalisiert wird **einmal beim Schreiben**, und genau die normalisierten Bytes werden gespeichert und gehasht. Ein Prüfer hasht später die gespeicherten Bytes so, wie sie sind; er normalisiert nicht erneut (damit eine spätere Unicode-Version nie ein Ergebnis ändern kann).

Für jedes Textfeld des Envelopes (Text, Titel):
1. Ungültiges UTF-8 aus der Quelle → jede ungültige Sequenz wird durch U+FFFD ersetzt (verlustbehaftet, aber deterministisch; der Parser in `04_import.md` meldet es als Warnung).
2. Ein führendes U+FEFF (BOM) wird entfernt.
3. Zeilenenden: `\r\n` → `\n`, danach jedes verbleibende `\r` → `\n`.
4. Unicode **NFC** (Unicode Normalization Form C).
5. Sonst nichts: keine Trimmung, keine Leerzeichen-Zusammenfassung, keine Gross-/Kleinschreibung, keine Entfernung von Steuerzeichen. Die Worte des Menschen bleiben unverändert (Grundlage §5).

Beispiel (berechnet): Eingabe `Cafe` + U+0301 + ` idea:\r\nsell proofs, not data.` (Bytes `43616665cc8120696465613a0d0a73656c6c2070726f6f66732c206e6f7420646174612e`) wird zu `436166c3a920696465613a0a73656c6c2070726f6f66732c206e6f7420646174612e` (34 Bytes: `é` zusammengesetzt, `\r\n` → `\n`).

Kurzfelder (`payload_type`, `speaker`, `kind`, `source_kind`, `client`, `reason`, `result`, `op`, `author`, `reaction`, `entry_id`) sind ASCII aus festen Wertelisten; sie werden nicht normalisiert, sondern beim Schreiben gegen die Liste geprüft. Ein unbekannter Wert ist ein Programmfehler (`LedgerError::InvalidField`), kein stilles Abschneiden.

### 1.4 Der Envelope (Format `CXE2`)
Der „normalisierte Inhalt“ jedes Eintrags ist ein binärer Umschlag mit Tag-Länge-Wert-Feldern:

```
envelope  = "CXE2"                      4 Bytes ASCII (0x43 0x58 0x45 0x32)
            field*                      aufsteigend nach tag, jeder tag höchstens einmal
field     = u8(tag) ‖ u32be(len) ‖ value[len]
```

| Tag | Name | Pflicht | Wert |
|---|---|---|---|
| `0x01` | `payload_type` | ja | `record` · `note_version` · `reaction` · `outcome` · `tombstone` · `system` |
| `0x02` | `text` | ja (darf leer sein) | UTF-8, normalisiert nach §1.3 |
| `0x03` | `speaker` | bei `record` | `user` · `assistant` · `machine` · `other` |
| `0x04` | `kind` | nein | Record-Kind aus der Grundlage (`question`, `answer`, `code`, `error`, `decision`, `idea`, `fact`, `plan`, `correction`, `praise`, `file`, `log`) |
| `0x05` | `source_kind` | nein | Quellen-Kennung aus `04_import.md` (z. B. `claude_code`, `chatgpt_export`, `manual`, `proxy`, `mcp`) |
| `0x06` | `client` | bei `author = machine` aus MCP/Proxy/Plugin | z. B. `claude-code`, `cursor`, `plugin:reader-sync` |
| `0x07` | `title` | bei `note_version` | Note-Titel, normalisiert |
| `0x08` | `file_sha256` | bei Datei-Records | 32 rohe Bytes: SHA-256 der Originaldatei (PDF, Audio, Bild). Damit lässt sich später auch die Originaldatei beweisen, nicht nur ihr extrahierter Text. |
| `0x09` | `reason` | bei `tombstone`/`system` | ASCII-Code aus §1.1 (`forget`, `not_mine`, `excluded`, `genesis`, …) |
| `0x0A` | `target_entry_id` | bei `amend`/`reaction`/`outcome`/`tombstone` | `entry_id` des Ziels (geräteübergreifend stabil, ergänzt `refers_to_seq`) |
| `0x0B` | `result` | bei `outcome` | `tested` · `held` · `failed` · `dropped` (gleiche Werte wie `directions.status`) |
| `0x0C` | `authorship_spans` | nein | Folge von `u32be(start) ‖ u32be(end) ‖ u8(code)` über Byte-Offsets in `text`; `code`: 1 = human, 2 = machine, 3 = quoted. Spannen aufsteigend, lückenlos, nicht überlappend, decken `text` ganz ab. |

Regeln:
- Unbekannte Tags oder doppelte Tags oder falsche Reihenfolge → der Envelope ist ungültig. Ein Prüfer, der Version `CXE2` liest, **MUSS** ihn ablehnen (keine Vorwärtskompatibilität durch Ignorieren, sonst wären zwei verschiedene Byte-Folgen „gleich“).
- Leere optionale Felder werden weggelassen, nicht mit Länge 0 geschrieben. Ausnahme: `text` ist immer da.
- Bei `system`-Einträgen ist `text` eine Liste `key=value`-Zeilen, sortiert nach Schlüssel, getrennt durch `\n`, ohne abschliessendes `\n`. Beispiel Genesis: `app_version=1.0.0\ndevice_id=6f1c…\nledger_format=2\ntimezone=Europe/Zurich`. Werte enthalten nie Inhalte des Menschen.
- Bei `tombstone` ist `text` leer. Der Tombstone verrät nie, was vergessen wurde.
- Grösse: `text` maximal 16 MiB; grössere Quellen werden laut `04_import.md` in mehrere Records geteilt.

### 1.5 Salt-Erzeugung
- Jeder Eintrag bekommt `salt` = 32 Bytes aus dem Betriebssystem-Zufall (`OsRng.fill_bytes`). Kein eigener PRNG, kein Seed, keine Ableitung aus Inhalt oder Zeit.
- Jeder Block bekommt `block_salt` = 32 Bytes aus derselben Quelle, erzeugt im Moment des Siegelns.
- Schlägt `getrandom` fehl, bricht das Anhängen mit `LedgerError::Rng` ab (Transaktion zurückgerollt, Record bleibt unversiegelt in der Warteschlange, Fehler sichtbar). Kein Fallback.
- Ein Test prüft, dass in 100.000 erzeugten Einträgen kein Salt doppelt vorkommt und dass kein Salt aus lauter Nullen besteht.
- Zweck: Der `content_hash` steht im Proof ohne Inhalt öffentlich. Ohne Salt könnte jemand kurze Texte („ja“, „Idee: X“) durch Ausprobieren erraten. Mit 256 Bit Salt ist das unmöglich, solange der Salt geheim bleibt.

### 1.6 `content_hash`
```
content_hash = H( "cortex:content:v2" ‖ 0x00  ‖  salt[32]  ‖  envelope )
```
18 Bytes Tag, 32 Bytes Salt, dann der Envelope. Das ist die Formel der Grundlage (`SHA-256(salt ‖ normalisierter Inhalt)`) mit vorangestelltem Domänen-Tag.

### 1.7 `entry_hash`
```
entry_hash = H(
    "cortex:entry:v2" ‖ 0x00        16 Bytes
  ‖ prev_hash                       32 Bytes   (Genesis: 0^32)
  ‖ u64be(seq)                       8 Bytes
  ‖ i64be(sealed_at_us)              8 Bytes
  ‖ lp(author)                      human | machine | quoted | system
  ‖ content_hash                    32 Bytes
  ‖ lp(op)                          add | amend | tombstone | outcome
  ‖ opt_u64(refers_to_seq)
  ‖ opt_str(reaction)               kept | rejected | revised | followed
  ‖ opt_i64(claimed_at_us)
  ‖ lp(entry_id)
)
```
Nicht im Hash: `record_id` (lokale DB-Nummer, nicht geräteübergreifend stabil) und `salt` (absichtlich, siehe §1.10).

### 1.8 Die Kette: Anhängen
`seq` beginnt bei 1 und zählt lückenlos. Der erste Eintrag jedes Ledgers ist die Genesis (`system`, Grund `genesis`), `prev_hash = 0^32`.

Anhängen ist eine einzige Funktion `ledger::append(tx, AppendRequest) -> Result<LedgerEntry, LedgerError>`, die immer innerhalb der Transaktion läuft, die auch den Record bzw. die Note-Version schreibt (Atomarität: entweder Record **und** Ledger-Eintrag oder keines von beiden).

```
fn append(tx, req):
    assert tx ist BEGIN IMMEDIATE (Schreibsperre gehalten)
    head = SELECT seq, entry_hash, sealed_at FROM ledger_entries ORDER BY seq DESC LIMIT 1
    seq       = head.seq + 1                  (oder 1, wenn leer)
    prev_hash = head.entry_hash               (oder 0^32)
    now       = clock.now_us()
    sealed_at = max(now, head.sealed_at)      (+ clock_skew-Regel §1.2)
    block_day = ledger_day(sealed_at)         (§2.1)
    ensure_open_block(tx, block_day, seq)     (legt Block 'open' an, falls neu; siehe §2.3)
    env       = encode_envelope(req.payload)  (validiert, normalisiert)
    salt      = OsRng 32 Bytes
    ch        = content_hash(salt, env)
    eh        = entry_hash(prev_hash, seq, sealed_at, req.author, ch, req.op,
                           req.refers_to_seq, req.reaction, req.claimed_at, req.entry_id)
    INSERT ledger_entries(seq, entry_id, record_id, op, refers_to_seq, author, reaction,
                          content_hash, salt, sealed_at, claimed_at, prev_hash, entry_hash)
    INSERT ledger_payloads(seq, envelope)
    return entry
```

Fehlerfälle:
| Fall | Verhalten |
|---|---|
| `refers_to_seq` zeigt auf nicht existierende oder spätere Seq | `LedgerError::BadReference`, Transaktion zurück |
| `amend` auf einen Eintrag, der schon einen Nachfolger hat | `LedgerError::NotLatestVersion` (Versionen bilden eine Linie, keinen Baum); der Aufrufer muss auf die neueste Version verweisen |
| `amend`/`reaction`/`outcome` auf einen vergessenen Eintrag | `LedgerError::TargetForgotten` |
| `outcome` auf Seq, die nicht `directions.first_seq` einer Direction ist | `LedgerError::NotADirection` |
| Block des Tages ist bereits `sealed` (sollte nie passieren, weil `sealed_at` monoton ist und Siegeln unter derselben Schreibsperre läuft) | `LedgerError::DayAlreadySealed` → interner Fehler, Test MUSS rot werden, wenn es eintritt |
| DB voll / I/O-Fehler | Transaktion zurück, Record bleibt in der Ingest-Queue, Job-Retry laut `04_import.md` |

Durchsatz: Massenimporte hängen in Transaktionen zu 1.000 Einträgen an. Ziel: ≥ 20.000 Einträge/s auf einem M1 (SHA-256 ist nicht der Engpass, sondern SQLite-Inserts). Gemessen im Performance-Test.

Einziger Schreiber: SQLite serialisiert Schreiber über `BEGIN IMMEDIATE`. Der Kopf wird **innerhalb** der Transaktion gelesen. Ein Cache des Kopfes im Speicher ist erlaubt, wird aber in der Transaktion gegen die DB geprüft; bei Abweichung gilt die DB, und der Fall wird als `ledger.head_cache_stale` geloggt.

### 1.9 Regeln für `amend`, `tombstone`, `outcome`, `reaction`
- **`amend`** enthält immer den **vollständigen** neuen Text, keinen Diff. Jede Version ist damit einzeln beweisbar. `refers_to_seq` = Seq der unmittelbar vorherigen Version, Envelope-Feld `target_entry_id` = deren `entry_id`. Die Detail-Spalte zeigt die Versionen als datierte Schichten, indem sie die Linie rückwärts verfolgt.
- **`tombstone`** markiert, dass ein Eintrag nicht mehr zur Akte des Menschen zählt. Er verändert den Ziel-Eintrag nicht (Ausnahme `forget`, §1.10). Gründe: `forget` (Inhalt zerstört), `not_mine` (Inhalt bleibt verschlüsselt gespeichert, ist aber aus Gehirn, Suche, Notes und Recall verschwunden), `excluded` (wie `not_mine`, ausgelöst durch eine Ausschlussregel). Pro betroffenem Eintrag genau ein Tombstone; mehrere Tombstones auf dasselbe Ziel mit demselben Grund sind ein Fehler (`LedgerError::AlreadyTombstoned`).
- **Rückgängig** (`tombstone_revoked`) gibt es nur für `not_mine` und `excluded`. `forget` ist endgültig.
- **`outcome`**: `refers_to_seq` = `directions.first_seq`; Envelope: `result`, `text` (Beleg/Begründung in den Worten des Menschen bzw. der Maschine), `target_entry_id`. Danach wird `directions.outcome_seq` und `directions.status` gesetzt (abgeleitete Schicht, darf sich ändern). Mehrere Outcomes pro Direction sind erlaubt (Lebenslinie); der jüngste bestimmt den Status.
- **`reaction`**: `ledger_entries.reaction` ist gesetzt, `text` leer oder eine kurze Begründung, `refers_to_seq` = Maschinen-Antwort. Zählt für eine Antwort die jüngste Reaktion.

### 1.10 Forget und die Kette
Vergessen muss zwei Dinge gleichzeitig erfüllen: Der Inhalt ist wirklich weg, und die Kette bleibt prüfbar.

Darum hängt `entry_hash` nur vom `content_hash` ab, nicht vom Inhalt oder Salt. Ablauf für jeden vergessenen Eintrag (vollständiger Forget-Ablauf in §6.14):
1. `tombstone`-Eintrag mit Grund `forget` anhängen (`refers_to_seq` = Ziel).
2. `DELETE FROM ledger_payloads WHERE seq = <Ziel>` (Trigger erlaubt das nur, wenn Schritt 1 existiert).
3. `UPDATE ledger_entries SET salt = NULL WHERE seq = <Ziel>` (Trigger erlaubt nur genau diese Änderung, nur von nicht-NULL auf NULL, nur mit vorhandenem Forget-Tombstone).

Ergebnis: `content_hash`, `entry_hash`, `sealed_at`, `author`, `op` bleiben – die Kette und alle Merkle-Wurzeln bleiben gültig, die Lücke ist datiert sichtbar. Ohne Salt und Envelope lässt sich der Inhalt auch durch Raten nicht mehr bestätigen. Ein früher exportierter Proof mit Inhalt bleibt gültig (er ist in sich vollständig); das zeigt das Forget-Fenster vorher ausdrücklich an.

### 1.11 Schreibschutz per Trigger
`ledger_entries`, `ledger_payloads` und `blocks` sind per Trigger gegen alles ausser den erlaubten Übergängen gesperrt (SQL in „Schema-Ergänzungen“):

| Tabelle | INSERT | UPDATE | DELETE |
|---|---|---|---|
| `ledger_entries` | nur `seq = max(seq)+1` und `prev_hash` = `entry_hash` des Vorgängers | nur `salt` von nicht-NULL auf NULL, alle anderen Spalten gleich, Forget-Tombstone vorhanden | nie |
| `ledger_payloads` | nur für existierende Seq ohne Payload | nie | nur mit Forget-Tombstone für diese Seq |
| `blocks` | nur `status = 'open'` | `open → sealed` (setzt `last_seq`, `merkle_root`, `block_salt`, `fingerprint` von NULL) und `sealed → stamped` (setzt `timestamp_token`, `timestamp_service`, `timestamped_at` von NULL); sonst nie | nie |

Wichtig für das Bedrohungsmodell: Trigger schützen vor **Programmfehlern** und vor naiven Änderungen, nicht vor jemandem, der den Datenbankschlüssel hat und `DROP TRIGGER` ausführt. Deshalb:
- Beim Start und vor jedem Verify vergleicht CORTEX den SQL-Text jedes dieser Trigger in `sqlite_schema` mit dem einkompilierten erwarteten Text (byte-genau). Fehlt einer oder weicht er ab → roter Status „Integrity triggers were changed“, Trigger werden neu angelegt, `system`-Eintrag `triggers_restored` wird angehängt, Verify läuft sofort vollständig.
- Die eigentliche Fälschungssicherheit kommt aus der Hash-Kette und vor allem aus den **externen Zeitstempeln** (§4): Was gestempelt ist, kann niemand mehr unbemerkt ändern, auch CORTEX nicht.

### 1.12 Referenz-Implementierung und Testvektoren
Die folgende Python-Referenz ist **normativ**: Die Rust-Implementierung, `cortex-verify` und die Prüf-Webseite MÜSSEN für alle Testvektoren dieselben Bytes liefern. Sie liegt im Repository als `crates/cortex-verify/reference/ref.py` (nur Standardbibliothek, Python ≥ 3.8) und wird im CI gegen die Rust-Ausgabe verglichen.

```python
import hashlib, struct, unicodedata
H = lambda b: hashlib.sha256(b).digest()
T_CONTENT = b"cortex:content:v2\x00"
T_ENTRY   = b"cortex:entry:v2\x00"
T_FP      = b"cortex:fingerprint:v2\x00"

def lp(s):
    b = s.encode() if isinstance(s, str) else s
    return struct.pack(">I", len(b)) + b
def opt_u64(v): return b"\x00" if v is None else b"\x01" + struct.pack(">Q", v)
def opt_i64(v): return b"\x00" if v is None else b"\x01" + struct.pack(">q", v)
def opt_str(v): return b"\x00" if v is None else b"\x01" + lp(v)

def normalize(t):
    if t.startswith("﻿"): t = t[1:]
    t = t.replace("\r\n", "\n").replace("\r", "\n")
    return unicodedata.normalize("NFC", t)

def envelope(fields):                      # fields: {tag: str|bytes}
    out = b"CXE2"
    for tag in sorted(fields):
        v = fields[tag]; v = v.encode() if isinstance(v, str) else v
        out += bytes([tag]) + struct.pack(">I", len(v)) + v
    return out

def content_hash(salt, env): return H(T_CONTENT + salt + env)

def entry_hash(prev, seq, sealed_us, author, ch, op, refers, reaction, claimed, entry_id):
    return H(T_ENTRY + prev + struct.pack(">Q", seq) + struct.pack(">q", sealed_us)
             + lp(author) + ch + lp(op) + opt_u64(refers) + opt_str(reaction)
             + opt_i64(claimed) + lp(entry_id))

def leaf(e):    return H(b"\x00" + e)
def node(l, r): return H(b"\x01" + l + r)

def mth(D):                                # RFC 9162 §2.1.1
    n = len(D)
    if n == 0: return H(b"")
    if n == 1: return leaf(D[0])
    k = 1
    while k * 2 < n: k *= 2
    return node(mth(D[:k]), mth(D[k:]))

def path(m, D):                            # RFC 9162 §2.1.3.1
    n = len(D)
    if n <= 1: return []
    k = 1
    while k * 2 < n: k *= 2
    if m < k: return path(m, D[:k]) + [mth(D[k:])]
    return path(m - k, D[k:]) + [mth(D[:k])]

def verify_path(index, size, leafhash, p, root):   # RFC 9162 §2.1.3.2
    if index >= size: return False
    fn, sn, r = index, size - 1, leafhash
    for c in p:
        if sn == 0: return False
        if fn & 1 or fn == sn:
            r = node(c, r)
            if not fn & 1:
                while True:
                    fn >>= 1; sn >>= 1
                    if fn & 1 or fn == 0: break
        else:
            r = node(r, c)
        fn >>= 1; sn >>= 1
    return sn == 0 and r == root

def fingerprint(block_salt, root): return H(T_FP + block_salt + root)
```

**Testvektoren** (mit diesem Code berechnet; `content_hash` zusätzlich mit `shasum -a 256` gegengeprüft):

TV-1 Envelope und `content_hash`
- Eingabetext: `Cafe` + U+0301 + ` idea:\r\nsell proofs, not data.`
- Felder: `0x01=record`, `0x02=<normalisierter Text>`, `0x03=user`, `0x04=idea`, `0x05=manual`
- Envelope (83 Bytes): `4358453201000000067265636f72640200000022436166c3a920696465613a0a73656c6c2070726f6f66732c206e6f7420646174612e03000000047573657204000000046964656105000000066d616e75616c`
- Salt: Bytes `00 01 02 … 1f`
- `content_hash` = `96ed568a1a1be572fd683ac76164796601102a499f1671c5c2d2e8f8d672366c`
- Letztes Envelope-Byte gekippt (`0x6c` → `0x6d`): `content_hash` = `289bee9a76bc70485cf2811a6d5247575824c28f26b8e5b63e0085a2fe387ec6`

TV-2 `entry_hash`
- `prev_hash = 0^32`, `seq = 1`, `sealed_at_us = 1796220000000000` (2026-12-02T14:00:00Z), `author = human`, `content_hash` aus TV-1, `op = add`, alle optionalen Felder leer, `entry_id = 01KBF5W4R0000000000000000A`
- `entry_hash` = `f426529659598cfb0f969b37c6b7815f9d9f13f5e7ee0c535fb72d6a8449af34`
- dasselbe mit `sealed_at_us + 1`: `f4e03e5ad8f130e7456971f856ee6951a697e77d434fbf4b1ab82e9f68ba9c22`
- dasselbe mit `author = machine`: `9a513b5c5e809640ab31521296dbe4f5cad5fddb3b69f19e566fb668183802fe`

TV-3 Kette (Einträge 2–7): für `i = 2…7`: Salt = 32 × Byte `i`, Envelope `{0x01: record, 0x02: "entry i"}`, `sealed_at_us = 1796220000000000 + i·1_000_000`, `author = human`, `op = add`, `entry_id = "01KBF5W4R0000000000000" + vierstellig i` (z. B. `01KBF5W4R00000000000000002`), `prev_hash` = vorheriger `entry_hash`:

| i | `entry_hash` |
|---|---|
| 1 | `f426529659598cfb0f969b37c6b7815f9d9f13f5e7ee0c535fb72d6a8449af34` |
| 2 | `e9e71730f6a5a30e124884a1d5d01e2a304cf887581b73bdeb19d08fc3538b8c` |
| 3 | `176d109ec9e266b972ca69b0a5baba8ea54ddd975c33c43a77de44b0dff6aebc` |
| 4 | `0bafe41e25337e5b462d28ad5d6692f938d144dfeffcb67c6a9193cab2389beb` |
| 5 | `e5740a90ca662fdab229b89eb6320d53cdf49db20bd7af313a38ad9c5ef4e1ad` |
| 6 | `bff69f7f0fc31d2041dda01946134754f62c5f6905fd1aea96dee82583ec6342` |
| 7 | `245afbff6ce19e237aac43c7e814cfbb00f53180bcd67cea0a8eead43aa50b25` |

Die weiteren Vektoren (Merkle, Fingerprint, RFC-3161-Anfrage) stehen in §2.4, §2.5 und §4.4.

---

## 2. Tagesblöcke

### 2.1 Tagesgrenzen und Zeitzonen
- Jedes Ledger hat eine **Ledger-Zeitzone** (IANA-Name, z. B. `Europe/Zurich`), festgelegt bei der Genesis aus der Systemzeitzone und im Genesis-Text gespeichert (`timezone=…`). Gespeichert zusätzlich in `settings` unter `ledger.timezone`.
- `ledger_day(sealed_at_us)` = lokales Kalenderdatum von `sealed_at` in der Ledger-Zeitzone (über `chrono-tz`; UTC → lokal ist immer eindeutig, auch in der Sommerzeit-Umstellungsnacht).
- Ein Block-Tag umfasst `[00:00 lokal, 00:00 lokal des Folgetags)`, also 23, 24 oder 25 Stunden. Schaltsekunden gibt es in der Unix-Zeit nicht; sie werden ignoriert.
- **Reisen ändert die Tagesgrenze nicht.** Wer nach Tokio fliegt, siegelt weiter nach Zürich-Mitternacht, bis er die Ledger-Zeitzone ausdrücklich ändert (Settings → Ledger → Day boundary). Grund: Eine automatisch wandernde Grenze würde Tage doppelt oder halb erzeugen und Blöcke überlappen lassen.
- **Zeitzone ändern:** Es wird ein `system`-Eintrag `timezone_change` mit `from=…\nto=…\neffective_day=…` angehängt. Die neue Zone gilt ab dem **nächsten** Block-Tag nach alter Zone. Der Block, in dem die Änderung steht, wird noch nach alter Zone geschlossen. `ledger_day()` liest die gültige Zone pro Tag aus einer kleinen Tabelle der Wechsel (abgeleitet aus den `timezone_change`-Einträgen, beim Verify neu berechnet).
- Leere Tage (keine Einträge) haben **keinen** Block. Die Seals-Ansicht zeigt sie leer.

### 2.2 Zustandsautomat eines Blocks
| Zustand | Bedeutung | Wer setzt ihn | Felder gesetzt |
|---|---|---|---|
| `open` | Tag läuft, Einträge kommen dazu | `append` beim ersten Eintrag des Tages | `day`, `first_seq` |
| `sealed` | Tag geschlossen, Merkle-Wurzel und Fingerprint stehen fest, nur lokal | Seal-Job (§2.3) | + `last_seq`, `merkle_root`, `block_salt`, `fingerprint` |
| `stamped` | Mindestens ein öffentlicher Zeitstempel ist vollständig und geprüft (RFC 3161 gültig **oder** OpenTimestamps mit Bitcoin-Bestätigung) | Stamp-Job (§4) | + `timestamp_token`, `timestamp_service`, `timestamped_at` (der erste vollständige Stempel) |

Übergänge: nur `open → sealed → stamped`. Kein Rückweg, kein Überspringen. Weitere Stempel (zweiter Dienst, OTS-Upgrade, Nachstempeln) werden in `block_stamps` geführt (Schema-Ergänzungen), nicht im Block selbst. Ein OTS-Stempel im Zustand „pending“ macht einen Block **nicht** `stamped`; die UI zeigt ihn als „sealed · pending“.

Abgeleitete Anzeige-Zustände (nicht gespeichert, im Verify berechnet): `broken` (Prüfung rot), `late` (spät gesiegelt, §2.6), `clock_ahead` (§1.2), `pending` (OTS wartet), `local_only` (Stempeln aus).

### 2.3 Siegeln
**Wann:**
- Ein Timer im Hintergrund-Dienst feuert bei lokaler Mitternacht der Ledger-Zeitzone + 5 s.
- Zusätzlich beim Start des Dienstes und nach dem Aufwachen aus dem Ruhezustand (`NSWorkspace.didWakeNotification`): Alle Blöcke `open` mit `day < ledger_day(now)` werden gesiegelt (Nachsiegeln).
- Zusätzlich implizit: Kommt der erste Eintrag eines neuen Tages, wird **vorher** in derselben Transaktion geprüft, ob der Vortag noch `open` ist, und er wird zuerst gesiegelt. Damit kann nie ein Block offen bleiben, während der nächste beginnt.

**Algorithmus (unter Schreibsperre, eine Transaktion pro Block):**
```
fn seal_block(tx, day):
    b = SELECT * FROM blocks WHERE day = ?            -- muss 'open' sein
    last_seq = SELECT max(seq) FROM ledger_entries WHERE seq >= b.first_seq
               AND ledger_day(sealed_at) = day         -- über die Seq-Spanne, nicht über Datumsvergleich in SQL
    prüfe: alle seq in [b.first_seq, last_seq] haben ledger_day = day
    prüfe: seq last_seq+1 (falls vorhanden) hat ledger_day > day
    leaves = [entry_hash für seq in first_seq..=last_seq] (aufsteigend)
    root   = MTH(leaves)                                -- §2.4
    bsalt  = OsRng 32 Bytes
    fp     = fingerprint(bsalt, root)                   -- §2.5
    UPDATE blocks SET status='sealed', last_seq, merkle_root=root, block_salt=bsalt, fingerprint=fp
    enqueue job stamp_block(day) falls Stempeln eingeschaltet
    emit event 'block_sealed' (UI: Kristallisation laut 09_visualisierung_animation.md)
```
`ledger_day` wird in Rust berechnet, nicht in SQL (SQLite kennt keine IANA-Zonen). Da `sealed_at` monoton ist, sind die Einträge eines Tages immer eine zusammenhängende Seq-Spanne; eine Verletzung ist ein Fehler (`SealError::NonContiguous`) und erzeugt einen roten Verify-Befund statt eines stillen Siegels.

Fehlerfälle:
| Fall | Verhalten |
|---|---|
| Absturz mitten im Siegeln | Transaktion nicht committet → Block bleibt `open` → beim nächsten Start nachgesiegelt. Kein halber Zustand möglich. |
| Ein `open`-Block ohne Einträge (z. B. nach Absturz zwischen Block-Insert und Eintrag – kann nicht passieren, da gleiche Transaktion; trotzdem abgesichert) | Verify meldet `empty_open_block`; Reparatur: gelb, wird nicht gesiegelt, bleibt als sichtbare Anomalie |
| Systemuhr steht auf einem Datum vor dem letzten Block | Monotonie §1.2 klemmt; der neue Eintrag landet im selben Tag wie der Kopf; kein neuer Block in der Vergangenheit möglich |

### 2.4 Merkle-Baum
Exakt nach **RFC 9162 §2.1** (Certificate Transparency v2, identisch mit RFC 6962 §2.1):
- Eingabe: Liste `D[0..n)` der `entry_hash`-Werte des Blocks in Seq-Reihenfolge (32 Bytes je Blatt).
- Blatt-Hash: `H(0x00 ‖ D[i])`. Knoten-Hash: `H(0x01 ‖ links ‖ rechts)`. Die unterschiedlichen Präfixe verhindern, dass ein innerer Knoten als Blatt ausgegeben werden kann (Second-Preimage-Angriff auf Merkle-Bäume).
- **Ungerade Anzahl:** Es wird **nie** ein Knoten dupliziert (das Bitcoin-Verfahren mit Duplikation erlaubt zwei verschiedene Listen mit gleicher Wurzel, CVE-2012-2459). Stattdessen: Für `n > 1` sei `k` die grösste Zweierpotenz kleiner `n`; `MTH(D) = H(0x01 ‖ MTH(D[0:k]) ‖ MTH(D[k:n]))`.
- `MTH([])` = `H("")` = `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` (kommt nicht vor, weil leere Tage keinen Block haben; trotzdem definiert und getestet).
- Audit-Pfad (`PATH(m, D)`) nach RFC 9162 §2.1.3.1; Prüfung nach §2.1.3.2 (Funktion `verify_path` in §1.12). Der Pfad ist eine Liste von Hashes vom Blatt zur Wurzel; Länge ≤ ⌈log2 n⌉.
- `rs_merkle` wird **nicht** verwendet, weil es ungerade Ebenen anders behandelt. Die eigene Implementierung ist ~60 Zeilen, wird gegen die Referenz (§1.12) und gegen die bekannten Certificate-Transparency-Vektoren geprüft.

Testvektoren:

TV-4 Certificate-Transparency-Referenz (Blätter sind hier beliebige Bytes, nicht 32-Byte-Hashes; prüft die Baumlogik): Blätter `""`, `00`, `10`, `2021`, `3031`, `40414243`, `5051525354555657`, `606162636465666768696a6b6c6d6e6f` (Hex):
| n | MTH |
|---|---|
| 3 | `aeb6bcfe274b70a14fb067a5e5578264db0fa9b51af5e0ba159158f329e06e77` |
| 7 | `ddb89be403809e325750d3d263cd78929c2942b7942a34b77e122c9594a74c8c` |
| 8 | `5dc9da79a70659a9ad559cb701ded9a2ab9d823aad2f4960cfe370eff4604328` |

TV-5 Wurzeln über die `entry_hash`-Werte aus TV-3 (erste n Einträge):
| n | `merkle_root` |
|---|---|
| 1 | `ea844b1408fd560aea6c2f6d57505ac761e2bb5532296aa17409ca2d8af00049` |
| 2 | `f451cba99d2db450c12d189e8c2cca06c1b3ebdc77cbce9859b0d9d6103a1c4e` |
| 3 | `44d46dde03df6b5c7705844a64e724fea0f2df0462220d7ed5475ede556ee98c` |
| 4 | `f72bb9301c2e43128f3025afcb9daf5e421c879283f1814f92261148cdd170c4` |
| 5 | `d9d15bfc1c83eb88fae6ee0a6302d530c09ef07734fb650556db91630cd3f060` |
| 7 | `4e8aee430ca26a758d0c7d47ae39c252191d231d32b47fdc6f5a57c544848fca` |

TV-6 Audit-Pfad für Blatt-Index 2 (dritter Eintrag) im Baum mit n = 5:
```
[ d66dd699cfc01361283c93d8e552be55b92c7eb955c7194645cf40e751220322,
  f451cba99d2db450c12d189e8c2cca06c1b3ebdc77cbce9859b0d9d6103a1c4e,
  4c3389496f6bc6bd9c9e73b762244c391e136aa7f511286aa5838c0f4d365cab ]
```
`verify_path(2, 5, leaf(E3), pfad, root5)` = wahr; derselbe Pfad mit Index 3 = falsch. Zusätzlich MUSS ein Eigentest für jedes `n` in 1…64 und jeden Index `m < n` erzeugen und prüfen.

### 2.5 Fingerprint
```
fingerprint     = H( "cortex:fingerprint:v2" ‖ 0x00  ‖  block_salt[32]  ‖  merkle_root[32] )
stamped_digest  = H( fingerprint )        -- das, was öffentlich gestempelt wird (§4.1)
```
TV-7: `block_salt` = 32 × `0xbb`, `merkle_root` = Wurzel für n = 5 aus TV-5:
- `fingerprint` = `363f047aed82e234afa3c1db14ad7efe1e59660e64e12d95c8a5dd84de4f4b32`
- `stamped_digest` = `6a98f4cf0435eca7b92a337ca97eed7913240b55badd46e449bc34ba1791286e` (gegengeprüft: 32-Byte-Datei `fingerprint.bin` mit diesem Inhalt, `shasum -a 256 fingerprint.bin`)

Warum ein Block-Salt: Die Merkle-Wurzel ist eine Funktion aller Einträge des Tages. Ohne Salt könnte jemand, der einen Teil der Einträge kennt (z. B. aus einem früheren Proof) und den Rest rät, Wurzel-Kandidaten gegen den öffentlich gestempelten Wert testen. Mit Salt ist der Fingerprint ohne Proof-Paket nicht mit irgendetwas verknüpfbar.

Der Fingerprint ist der **einzige** Wert, der beim Stempeln das Gerät verlässt (genauer: dessen Hash bzw. bei OpenTimestamps ein mit Zufalls-Nonce gehashter Wert davon, §4.3).

### 2.6 Spätes Siegeln und Lücken
- Läuft der Dienst um Mitternacht nicht (Mac aus), werden beim nächsten Start alle offenen Vortage gesiegelt. Da die Einträge bereits mit ihrem `sealed_at` in der Kette stehen, ändert spätes Siegeln nichts an ihren Hashes; nur der **Zeitstempel** kommt später. Das ist ehrlich und wird so angezeigt: „Sealed 2 days late, stamped 3 Dec 2026“.
- Anzeige `late`: wenn `stamped`-Zeitpunkt bzw. Siegelzeitpunkt mehr als 26 h nach Tagesende liegt.
- Hat ein Tag Einträge, aber Stempeln ist aus, bleibt er für immer `sealed`. Der Mensch kann Stempeln später einschalten; dann werden auf Wunsch alle `sealed`-Blöcke nachgestempelt (mit dem heutigen Datum als Beweis, deutlich so beschriftet). Vor dem Nachstempeln zeigt die UI die Anzahl der Blöcke und dass pro Block ein Hash an die gewählten Dienste geht.

---

## 3. Verify: Ledger-Gesundheit

### 3.1 Prüfschritte
`ledger::verify(scope) -> VerifyReport` (UI: Settings → Ledger → **Verify ledger**; CLI: `cortex verify`; MCP: nicht verfügbar, nur Status-Abfrage). `scope` = alles oder ein Datumsbereich; ein Datumsbereich prüft die Kette trotzdem ab dem letzten Eintrag vor dem Bereich (Anker), damit ein Bruch an der Grenze erkannt wird.

| # | Prüfung | Rot, wenn |
|---|---|---|
| V1 | Trigger-Integrität (§1.11) | ein Trigger fehlt oder weicht ab (rot für den ganzen Lauf, Reparatur automatisch) |
| V2 | Lückenlose Seq | `seq` nicht exakt 1, 2, 3, … |
| V3 | Genesis | Seq 1 ist nicht `system`/`genesis` oder `prev_hash ≠ 0^32` |
| V4 | Verkettung | `prev_hash(n) ≠ entry_hash(n−1)` |
| V5 | Eintrags-Hash | neu berechneter `entry_hash ≠` gespeichertem |
| V6 | Inhalts-Hash | Salt und Payload vorhanden, aber `content_hash(salt, envelope) ≠` gespeichertem |
| V7 | Envelope gültig | Envelope verletzt §1.4 (Tags, Reihenfolge, Pflichtfelder, Wertelisten, Spannen) |
| V8 | Vergessen korrekt | Salt NULL ohne Forget-Tombstone; Payload fehlt ohne Forget-Tombstone; Salt vorhanden, aber Payload fehlt (oder umgekehrt) |
| V9 | Referenzen | `refers_to_seq` zeigt auf nicht existierende/spätere Seq; Tombstone doppelt; `amend` verzweigt |
| V10 | Zeit-Monotonie | `sealed_at(n) < sealed_at(n−1)` |
| V11 | Block-Abdeckung | Jeder Eintrag eines vergangenen Tages liegt in genau einem Block; Spannen der Blöcke lückenlos, nicht überlappend; `ledger_day` aller Einträge eines Blocks = `blocks.day` |
| V12 | Merkle und Fingerprint | neu berechnete Wurzel oder neu berechneter Fingerprint ≠ gespeichert |
| V13 | Zeitstempel | jedes Token in `block_stamps` mit Status `confirmed`: RFC 3161 nach §4.4 gültig für `stamped_digest`; OTS-Operationen führen vom `stamped_digest` zu den gespeicherten Bestätigungen (online-Abgleich mit Bitcoin nur auf Wunsch, Option `--online`) |
| V14 | Abgeleitete Konsistenz | Für `record`-Einträge: `records.text` des aktuellen Records ≠ Text der neuesten nicht-vergessenen Version im Ledger. Zeigt Manipulation oder Fehler in der abgeleiteten Schicht. Rot, aber eigener Typ „record diverges from ledger“ |
| V15 | Offener Tag | Kein Block eines vergangenen Tages darf `open` sein (gelb: „not sealed yet“, wird sofort nachgesiegelt) |

Gelb (Hinweis, kein Bruch): `late`, `clock_ahead`, OTS `pending` seit > 48 h, TSA-Zertifikat inzwischen abgelaufen oder widerrufen (§4.7), `local_only`.

### 3.2 Ergebnis
`VerifyReport { started_at, finished_at, entries_checked, blocks_checked, first_bad_seq, days: Vec<DayResult>, findings: Vec<Finding> }`. Pro Tag: `ok` (grün), `warning` (gelb), `broken` (rot), `forgotten_gaps` (Anzahl, informativ, grün), `unsealed` (grau, nur heute). Jeder `Finding` nennt: Prüfung (V-Nummer), Seq bzw. Tag, erwarteter und tatsächlicher Wert (Hashes in Hex, nie Inhalt), Klartext-Erklärung auf Englisch (Texte in `08_design_bildschirme.md`).

Gespeichert in `ledger_verifications` und `ledger_verify_days` (Schema-Ergänzungen). Die Seals-Ansicht färbt Tage nach dem letzten Lauf (rote Punkte = Kette verletzt, laut Grundlage §11.3).

**Ein roter Befund wird nie automatisch „geheilt“.** Er bleibt sichtbar, bis der Mensch eine Reparatur aus §3.4 wählt, und auch danach bleibt der betroffene Bereich als rot dokumentiert.

### 3.3 Laufzeit und Zeitplan
- Budget: 100.000 Einträge in < 3 s, 1.000.000 in < 30 s auf einem M1 (SHA-256 mit `asm`-Feature, Payloads in Stapeln zu 5.000 lesen). Fortschritt sichtbar, abbrechbar.
- Automatisch: nach jedem Siegeln der gerade gesiegelte Block (V11–V12) und die Kette seit dem letzten geprüften Kopf (inkrementell); wöchentlich (Sonntag, im Leerlauf) ein Volllauf; beim Start V1 und die letzten 1.000 Einträge.
- `cortex verify` Exit-Codes: `0` alles grün, `1` mindestens ein roter Befund, `2` nur gelbe Befunde, `3` Verify konnte nicht laufen (DB gesperrt, Schlüssel fehlt).

### 3.4 Reparatur-Szenarien
Grundsatz: **Nie die Vergangenheit umschreiben.** Reparatur heisst: den Zustand ehrlich dokumentieren und ab jetzt sauber weiterschreiben.

| # | Szenario | Erkennung | Reparatur |
|---|---|---|---|
| R1 | Datenbankdatei beschädigt (SQLite `database disk image is malformed`, falscher Schlüssel bei intakter Datei ausgeschlossen) | Öffnen schlägt fehl oder `PRAGMA integrity_check` ≠ `ok` | Read-only öffnen, so viel wie möglich exportieren; aus letztem Backup wiederherstellen (§6.15); Verify; Einträge nach dem Backup sind verloren, ihre schon exportierten Proofs bleiben gültig. `system`-Eintrag `restored_from_backup` mit `backup_head_seq`, `backup_head_hash` |
| R2 | Payload fehlt bei vorhandenem Forget-Tombstone, Salt noch da (Absturz mitten im Vergessen) | V8 | Forget-Schritte 2–3 nachholen (idempotent), Befund wird grün |
| R3 | Kettenbruch (V4/V5/V6 rot) durch Fehler oder Manipulation | Verify | Nichts überschreiben. Mensch sieht den Bereich, wählt „Acknowledge break“: `system`-Eintrag `chain_break_acknowledged` mit `first_bad_seq`, `last_bad_seq`, `expected`, `found` (nur Hashes). Bereich bleibt rot markiert, alle Blöcke davor und danach bleiben einzeln beweisbar, weil jeder Proof nur seinen Block braucht |
| R4 | Vergangener Tag noch `open` | V15 | sofort nachsiegeln (gelb „late“) |
| R5 | OTS bleibt > 7 Tage `pending` (Kalender verloren den Eintrag) | `block_stamps` | an zwei andere Kalender erneut senden; neues `.ots` mit späterem Datum; altes bleibt mit Status `superseded` |
| R6 | RFC-3161-Antwort ungültig oder Dienst dauerhaft weg | Stamp-Job | anderer Dienst; Fehler pro Dienst in `block_stamps.last_error` |
| R7 | TSA-Zertifikat widerrufen | Verify V13 mit Sperrinformation | gelb; Nachstempeln des alten Tokens (§4.7) |
| R8 | Uhr lief vor | §1.2 | gelb `clock_ahead`; Proofs nennen nur die externe Zeit |
| R9 | Trigger verändert | V1 | automatisch neu anlegen, `triggers_restored`, Volllauf |
| R10 | `records.text` weicht vom Ledger ab (V14) | Verify | Angebot „Restore from ledger“: der Record wird aus der neuesten Ledger-Version wiederhergestellt (abgeleitete Schicht darf sich ändern). Befund bleibt im Verlauf |
| R11 | Zwei Geräte schreiben nach einer Wiederherstellung dieselbe Kette weiter (Fork) | Sync (`02_superset_funktionen.md`) meldet zwei Einträge mit gleicher Seq und verschiedenen Hashes | Kein Zusammenführen: das zweite Gerät beginnt eine neue Kette mit eigener Genesis (Grund `genesis`, Text nennt `forked_from_seq` und `forked_from_hash`). Beide Ketten bleiben prüfbar |

Geräte und Sync: **Jedes Gerät hat eine eigene Kette.** Zwei Geräte können nicht ohne Koordination an dieselbe Kette anhängen. Die Sync-Funktion (`02_superset_funktionen.md`) überträgt die Ketten anderer Geräte als eigenständige, separat prüfbare Ketten (gleiches Format, `device_id` im Genesis-Text) und führt sie nur in der Ansicht zusammen. Proofs funktionieren pro Kette.

### 3.5 Übernahme des bestehenden Prototyp-Ledgers (v1)
Im Ordner `CORTEX/crates/` existiert ein Prototyp mit eigenem Format (`docs/PROOF_FORMAT.md`, `cortex-proof/1`: kanonisches JSON statt Envelope, andere Feldreihenfolge, keine Domänen-Tags beim Content-Hash). Auf dem Rechner des Menschen kann bereits eine Akte in diesem Format liegen, auch mit echten RFC-3161-Stempeln. Diese Akte DARF NICHT verloren gehen oder ungültig werden. Darum:

1. Beim ersten Start sucht CORTEX nach einer v1-Datenbank (Pfad aus `crates/cortex-core/src/paths.rs`, Standard `~/Library/Application Support/CORTEX`). Gefunden → Verify nach v1-Regeln (Code aus dem Prototyp übernehmen, als `ledger::v1` eingefroren, eigene Tests mit den v1-Fixtures).
2. Die v1-Einträge bleiben **unverändert** in einer eigenen Tabelle `ledger_v1_entries` bzw. als unveränderte Kopie der v1-Datei (`ledger-v1.db`, verschlüsselt neu abgelegt), ihre Blöcke und Stempel ebenso.
3. Die v2-Genesis bekommt den Grund `v1_bridge` statt `genesis` mit Text `v1_head_hash=…\nv1_head_seq=…\nv1_verify=ok|broken`. Damit ist die neue Kette kryptografisch an das Ende der alten gebunden.
4. `cortex-verify` unterstützt beide Proof-Versionen lesend (`version: 1` nach `docs/PROOF_FORMAT.md`, `version: 2` nach dieser Datei).
5. Die Records der v1-Akte werden wie ein Import behandelt (abgeleitete Schicht), aber **ohne** neue Ledger-Einträge: ihre Beweise sind die v1-Einträge. Die UI zeigt für sie das volle Siegel mit dem Vermerk „sealed in CORTEX v1“.
6. Wird keine v1-Akte gefunden, entfällt alles in diesem Abschnitt.

---

## 4. Öffentliche Zeitstempel

### 4.1 Grundsatz
- Gestempelt wird pro gesiegeltem Block **ein** Wert: `stamped_digest = H(fingerprint)`. Technisch ist das der SHA-256 einer 32-Byte-Datei `fingerprint.bin`, die genau den Fingerprint enthält. Das hat einen praktischen Grund: Jeder kann den Beweis später mit Standard-Werkzeugen prüfen (`openssl ts -verify -data fingerprint.bin …`, `ots verify fingerprint.bin.ots`), ohne CORTEX und ohne eigene Rechnerei.
- Stempeln ist **standardmässig aus** (Grundlage §5.10, §12). Einschalten nur über Settings → Ledger → Public time stamps bzw. im Onboarding mit einem eigenen, ausdrücklichen Schritt, bestätigt mit Touch ID (Weg nach draussen, §6.9). Der Dialog sagt genau: „Once a day, one 32-byte code leaves this Mac. It reveals nothing about your entries. It goes to: [Dienste]. Your IP address is visible to these services.“
- Zwei unabhängige Systeme, wie in der Grundlage: **OpenTimestamps** (Bitcoin) und **RFC 3161** (klassische Zeitstempelstelle). Standard nach dem Einschalten: beide. Einzeln abwählbar; mindestens einer muss an bleiben, solange Stempeln an ist.
- Stempeln ist ein Job in der Queue (`jobs.type = 'stamp_block'`), läuft im Hintergrund-Dienst, nie im UI-Thread.

### 4.2 Dienst-Auswahl
| Dienst | Typ | Endpunkt (beim Bau prüfen) | Vorauswahl |
|---|---|---|---|
| OpenTimestamps Kalender-Pool | OTS | `https://a.pool.opentimestamps.org`, `https://b.pool.opentimestamps.org`, `https://a.pool.eternitywall.com`, `https://ots.btc.catallaxy.com` (Standardliste des offiziellen Clients) | an |
| DigiCert | RFC 3161 | `http://timestamp.digicert.com` | an |
| FreeTSA | RFC 3161 | `https://freetsa.org/tsr` | wählbar |
| Sectigo | RFC 3161 | `http://timestamp.sectigo.com` | wählbar |
| Eigener Dienst | RFC 3161 | URL + Vertrauensanker (PEM) vom Menschen | wählbar |

- Bis zu zwei RFC-3161-Dienste gleichzeitig (erhöht die Unabhängigkeit).
- Für jeden mitgelieferten RFC-3161-Dienst liegt im Programm ein **gepinnter Vertrauensanker** (Wurzelzertifikat als PEM, mit SHA-256-Fingerabdruck in einer Konstantenliste). Anker werden nie zur Laufzeit aus dem Netz geladen. Ändert ein Dienst seine Kette, kommt der neue Anker mit einem App-Update.
- Nutzungsbedingungen der Dienste vor Auslieferung prüfen und in `docs/DECISIONS.md` festhalten (beim Bau prüfen).
- HTTP ohne TLS ist für RFC 3161 zulässig (das Token ist signiert; Manipulation fällt bei der Prüfung auf). OTS-Kalender immer per HTTPS.

### 4.3 OpenTimestamps-Ablauf
Begriffe (aus dem OTS-Standard, Referenz: `python-opentimestamps`, `opentimestamps-client`): Ein **Timestamp** ist ein Baum aus Operationen, der von einer Nachricht (hier `stamped_digest`) zu einer oder mehreren **Attestations** führt. Eine **PendingAttestation** sagt „Kalender X wird das später in Bitcoin verankern“; eine **BitcoinBlockHeaderAttestation(height)** sagt „das Ergebnis der Operationen ist die Merkle-Wurzel im Kopf des Bitcoin-Blocks dieser Höhe“.

**Schritt 1 – Einreichen (sofort nach dem Siegeln, mit Jitter §4.5):**
1. `d = stamped_digest` (32 Bytes).
2. `nonce = OsRng 16 Bytes`; Operationen `append(nonce)`, dann `sha256` → `c = H(d ‖ nonce)`. Die Nonce verhindert, dass ein Kalender den gestempelten Wert mit anderen Quellen verknüpfen kann (gleiches Verfahren wie der offizielle Client).
3. An mindestens 2, höchstens 4 Kalender parallel: `POST <kalender>/digest`, Body = `c` roh (32 Bytes), Header `Accept: application/vnd.opentimestamps.v1`, `User-Agent: cortex-ots/<version>` (keine weiteren Kennungen), Timeout 20 s.
4. Antwort 200: Body ist ein serialisierter Timestamp ab `c` (Operationen bis zu einer PendingAttestation mit der Kalender-URI). Jede Antwort wird geparst; Operationen werden angewendet und MÜSSEN zur angegebenen Kommitment-Nachricht führen; die PendingAttestation-URI MUSS zum angefragten Kalender gehören (sonst verwerfen).
5. Erfolg, wenn ≥ 2 Kalender geantwortet haben (Standard des offiziellen Clients); sonst Retry nach §4.5. Die Antworten werden zu einem Baum mit Verzweigung (`fork`) zusammengeführt.
6. Ergebnis als **Detached Timestamp File** (`.ots`) serialisieren: Kopf, Version, Hash-Operation `sha256`, die 32 Bytes von `d`, dann der Operationsbaum. Gespeichert in `block_stamps` (Typ `ots`, Status `pending`, `token` = `.ots`-Bytes, `submitted_at`).

**`.ots`-Dateiformat (beim Bau Byte für Byte gegen `python-opentimestamps` prüfen):**
| Teil | Bytes |
|---|---|
| Magic | `00 4f 70 65 6e 54 69 6d 65 73 74 61 6d 70 73 00 00 50 72 6f 6f 66 00 bf 89 e2 e8 84 e8 92 94` (`\x00OpenTimestamps\x00\x00Proof\x00` + 8 Bytes) |
| Major-Version | varuint `01` |
| Datei-Hash-Operation | `08` (SHA-256) |
| Digest | 32 Bytes |
| Timestamp | rekursiv: bei mehreren Kindern jedes ausser dem letzten mit Präfix `ff`; Attestation = `00` + 8-Byte-Tag + varbytes(Nutzlast); Operation = Tag-Byte (+ varbytes-Argument bei `append` `f0` / `prepend` `f1`), gefolgt vom Kind-Timestamp |
| Unäre Operationen | `08` sha256, `02` sha1, `03` ripemd160, `67` keccak256, `f2` reverse, `f3` hexlify |
| Attestation-Tags | Pending `83 df e3 0d 2e f9 0c 8e` (Nutzlast: varbytes URI); Bitcoin `05 88 96 0d 73 d7 19 01` (Nutzlast: varuint Höhe); unbekannte Tags werden erhalten und als „unknown attestation“ angezeigt |

Parser-Grenzen (gegen bösartige Dateien): maximale Rekursionstiefe 256, maximale Argumentlänge 4.096 Bytes, maximale Dateigrösse 1 MiB, maximal 64 Attestations; Nachrichtenlänge nach jeder Operation ≤ 4.096 Bytes. Verletzung → `OtsError::Limits`.

**Schritt 2 – Upgrade (Abholen der Bitcoin-Bestätigung):**
- Job `ots_upgrade(day)`: erster Versuch 2 h nach Einreichen, danach alle 2 h, ab 24 h alle 6 h, nach 7 Tagen R5 (§3.4).
- Für jede PendingAttestation: `GET <kalender>/timestamp/<hex(kommitment)>` mit `Accept: application/vnd.opentimestamps.v1`. 404 → noch nicht verankert (normal, typischerweise einige Stunden). 200 → Body = Timestamp ab Kommitment; anwenden, prüfen (wie Schritt 1.4), in den Baum einfügen.
- Enthält der Baum eine BitcoinBlockHeaderAttestation: Bitcoin-Prüfung (Schritt 3). Erst danach Status `confirmed`.
- Die PendingAttestation bleibt im `.ots` erhalten (wie beim offiziellen Client); das ist erlaubt und schadet der Prüfung nicht.

**Schritt 3 – Bitcoin-Prüfung:**
1. Ergebnis `m` der Operationen bis zur Bitcoin-Attestation (32 Bytes).
2. Block-Kopf der Höhe `h` holen, aus **zwei unabhängigen** Quellen, die übereinstimmen müssen: Standard sind zwei Esplora-kompatible Explorer (`GET /api/block-height/<h>` → Block-Hash als Text; `GET /api/block/<hash>/header` → 80 Bytes als Hex; Anbieter z. B. `blockstream.info`, `mempool.space`; beim Bau prüfen) **oder**, falls eingerichtet, ein eigener Bitcoin-Core-Knoten per RPC (`getblockhash`, `getblockheader false`). Der Explorer erfährt dabei nur eine Blockhöhe.
3. Prüfen: `reverse(H(H(header)))` als Hex = gemeldeter Block-Hash; `header[36..68] == m` (die Merkle-Wurzel im Kopf, in der Byte-Reihenfolge, in der sie im Kopf steht; beim Bau gegen `BitcoinBlockHeaderAttestation.verify_against_blockheader` prüfen); Arbeitsnachweis: `H(H(header))` als Little-Endian-Zahl ≤ Ziel aus `nBits` (`header[72..76]`).
4. Zusätzlich 6 Bestätigungen abwarten (aktuelle Höhe ≥ `h + 5`, aus denselben Quellen), um Reorganisationen auszuschliessen.
5. Speichern in `block_stamps`: `bitcoin_height`, `bitcoin_block_hash`, `bitcoin_header` (80 Bytes), `attested_time` = Block-Zeit (`header[68..72]`, Little-Endian, Sekunden), Status `confirmed`, `confirmed_at`.
6. Wenn noch kein anderer Stempel vorhanden: `blocks.status → stamped`, `timestamp_service = 'opentimestamps'`, `timestamp_token = .ots-Bytes`, `timestamped_at = attested_time`.

Block-Zeiten in Bitcoin sind ungenau (ein Block darf bis etwa 2 Stunden von der echten Zeit abweichen). CORTEX zeigt die Block-Zeit an und rechnet für die Aussage „existierte spätestens“ konservativ **Block-Zeit + 2 h** (beim Bau gegen die OpenTimestamps-Dokumentation prüfen und in der UI-Hilfe erklären).

### 4.4 RFC-3161-Ablauf
**Anfrage (TimeStampReq, RFC 3161 §2.4.1), DER-kodiert:**
```
TimeStampReq ::= SEQUENCE {
   version        INTEGER { v1(1) },                      -- 1
   messageImprint MessageImprint,                         -- SHA-256 (2.16.840.1.101.3.4.2.1), stamped_digest
   reqPolicy      TSAPolicyId OPTIONAL,                   -- weggelassen (Standard-Policy des Dienstes)
   nonce          INTEGER OPTIONAL,                       -- 64 Bit Zufall, positiv (oberstes Bit 0)
   certReq        BOOLEAN DEFAULT FALSE,                  -- TRUE: Signer-Zertifikat im Token
   extensions     [0] IMPLICIT Extensions OPTIONAL }      -- weggelassen
```
TV-8 (ohne Nonce, zum Vergleich mit OpenSSL; `openssl ts -query -data fingerprint.bin -sha256 -cert -no_nonce` mit `fingerprint.bin` aus TV-7 erzeugt exakt diese 59 Bytes):
```
30390201013031300d0609608648016503040201050004206a98f4cf0435eca7b92a337ca97eed7913240b55badd46e449bc34ba1791286e0101ff
```
In Produktion wird immer eine Nonce gesetzt; der Test vergleicht die Struktur ohne Nonce byte-genau und mit Nonce strukturell.

**Senden:** `POST <url>`, `Content-Type: application/timestamp-query`, Body = DER, Timeout 30 s, max. Antwortgrösse 64 KiB, `User-Agent: cortex-tsp/<version>`. Erwartet: HTTP 200 und `Content-Type: application/timestamp-reply` (bei abweichendem Content-Type trotzdem parsen, aber Warnung loggen).

**Antwort prüfen (alle Punkte MÜSSEN erfüllt sein, sonst `failed` mit Grund):**
1. `TimeStampResp.status.status` ∈ {`granted` (0), `grantedWithMods` (1)}; sonst Fehler mit `statusString`/`failInfo` (z. B. `badAlg`, `badRequest`, `systemFailure`).
2. `timeStampToken` vorhanden; ContentInfo vom Typ `id-signedData`; `eContentType` = `id-ct-TSTInfo` (1.2.840.113549.1.9.16.1.4).
3. `TSTInfo.version` = 1; `messageImprint` (Algorithmus und Hash) = Anfrage; `nonce` = Anfrage; bei `grantedWithMods` zusätzlich prüfen, dass Imprint und Nonce trotzdem unverändert sind.
4. Genau ein `SignerInfo`. Signierte Attribute enthalten `contentType` = `id-ct-TSTInfo` und `messageDigest` = Hash des eContent mit dem `digestAlgorithm` des SignerInfo; Signatur über die DER-kodierten signierten Attribute (SET OF, nicht `[0] IMPLICIT`) mit dem Schlüssel des Signer-Zertifikats. Unterstützt: RSA PKCS#1 v1.5 und RSA-PSS mit SHA-256/384/512, ECDSA P-256/P-384. Alles andere → `failed: unsupported algorithm`.
5. `signingCertificate` (ESSCertID, RFC 2634) oder `signingCertificateV2` (ESSCertIDv2, RFC 5035) vorhanden und passt zum verwendeten Signer-Zertifikat.
6. Signer-Zertifikat: Extended Key Usage enthält **nur** `id-kp-timeStamping` (1.3.6.1.5.5.7.3.8) und ist als kritisch markiert (RFC 3161 §2.3); gültig zum Zeitpunkt `genTime`.
7. Zertifikatspfad vom Signer über mitgelieferte Zwischenzertifikate zu einem der **gepinnten** Anker des Dienstes (§4.2), geprüft zum Zeitpunkt `genTime`. Ein im Token mitgeliefertes Wurzelzertifikat wird nie als Anker akzeptiert.
8. Plausibilität: `genTime` ≥ `sealed_at` des letzten Eintrags des Blocks − 10 min (sonst `clock_ahead`, §1.2) und ≤ lokale Zeit + 10 min (sonst Warnung „TSA clock or local clock off“).
9. Policy-OID und `accuracy` werden gespeichert und angezeigt, aber nicht bewertet.

**Speichern:** `block_stamps` mit Typ `rfc3161`, `service_id`, `token` = vollständige **TimeStampResp** in DER (nicht nur das Token; so funktioniert `openssl ts -verify -in` direkt), `attested_time` = `genTime`, `tsa_chain_pem` = Signer + Zwischenzertifikate, Status `confirmed`. Danach Block `stamped` (wenn noch nicht).

**Gegenprobe im Test:** Jede Rust-Prüfung wird in der Testsuite zusätzlich mit `openssl ts -verify -data fingerprint.bin -in token.tsr -CAfile anchor.pem -untrusted chain.pem` gegengeprüft (OpenSSL ist auf dem Build-Rechner vorhanden; im Test MUSS dieselbe Entscheidung herauskommen). Feste Fixtures: echte, einmalig beim Bau erzeugte Antworten von FreeTSA und DigiCert für TV-7 (`tests/fixtures/tsa/*.tsr`), dazu manipulierte Kopien (Byte in TSTInfo gekippt, Signatur gekippt, falsche Nonce, fremder Imprint, abgelaufenes Zertifikat aus einer selbst erzeugten Test-CA).

### 4.5 Offline-Verhalten, Retry, Jitter
- **Jitter:** Der Stempel-Job startet nicht exakt um Mitternacht, sondern zufällig 1–30 min nach dem Siegeln. Sonst verrät die Uhrzeit der Anfragen die Zeitzone und den Tagesrhythmus.
- **Offline:** Kein Netz → Block bleibt `sealed`, UI zeigt „Sealed · waiting for network“. Retry-Folge pro Dienst: 1 min, 5 min, 15 min, 1 h, danach alle 6 h, unbegrenzt. Netzwerkwechsel (`NWPathMonitor` → „satisfied“) löst einen sofortigen Versuch aus.
- **Später gestempelt = späteres Datum.** Ein Block, der erst nach 5 Tagen Netz bekommt, trägt den Beweis von Tag 5. Die UI sagt das wörtlich: „Sealed on 2 Dec, publicly stamped on 7 Dec. The proof shows 7 Dec.“
- **Teil-Erfolg:** Dienste sind unabhängig. Fällt einer aus, zählt der andere.
- **Dauerfehler eines Dienstes** (z. B. 10 Fehlschläge in Folge über ≥ 3 Tage): Hinweis in Settings mit Vorschlag, einen anderen Dienst zu wählen. Nie still einen neuen Dienst einschalten (jeder Dienst ist ein Weg nach draussen).
- **Leere Tage verraten Inaktivität.** Optionaler Schalter „Stamp every day“ (Standard aus): An Tagen ohne Block wird ein zufälliger 32-Byte-Wert gestempelt (Tarnverkehr), damit Dienste nicht sehen, an welchen Tagen der Mensch aktiv war. Diese Stempel werden lokal nicht als Block geführt, nur gezählt.

### 4.6 Speicherung und Status
- `block_stamps` (Schema-Ergänzungen) hält jeden Stempel jedes Dienstes mit Status `requested → pending → confirmed` oder `failed`, `superseded`. RFC 3161 springt direkt von `requested` auf `confirmed` oder `failed`.
- `blocks.timestamp_token`, `timestamp_service`, `timestamped_at` enthalten den **ersten** vollständigen Stempel (wie die Grundlage es vorsieht) und ändern sich danach nie mehr.
- Für die Anzeige zählt pro Block: frühester bestätigter Zeitpunkt über alle Dienste (RFC-3161-`genTime` bzw. Bitcoin-Block-Zeit + 2 h).
- Animationen beim Wechsel (Lichtstrahl, Split-Flap „CONFIRMED“) laut `09_visualisierung_animation.md`; der Stamp-Job sendet dafür das Ereignis `block_stamp_confirmed { day, service }`.

### 4.7 Langzeit-Gültigkeit und Nachstempeln
- RFC-3161-Tokens bleiben gültig, solange das Signer-Zertifikat zum `genTime` gültig und nicht vor `genTime` widerrufen war. Beim Stempeln wird, wenn der Dienst sie anbietet, eine OCSP-Antwort bzw. CRL für das Signer-Zertifikat abgeholt und mit gespeichert (`block_stamps.revocation_info`; beim Bau prüfen, welche Dienste OCSP-URLs im Zertifikat führen).
- **Nachstempeln (Archiv-Zeitstempel, Idee wie RFC 4998):** Ein Job prüft monatlich, ob ein gespeichertes TSA-Zertifikat in < 180 Tagen abläuft oder ob ein verwendeter Algorithmus als schwach gilt (Konfigurationsliste). Dann wird `H(stamped_digest ‖ H(alte TimeStampResp))` neu gestempelt (`block_stamps.kind = 'renewal'`, `renews_stamp_id`). So bleibt ein alter Beweis auch nach Ablauf der Zertifikatskette prüfbar. Bitcoin-Stempel brauchen das nicht.
- Proof-Pakete enthalten alle Stempel eines Blocks einschliesslich Nachstempelungen.

---

## 5. Das Proof-Paket („Proof of first“)

### 5.1 Varianten
| Variante | Enthält Inhalt? | Beweist | Wann |
|---|---|---|---|
| **reveal** | ja: Envelope + Salt | „Genau dieser Text (mit Art, Sprecher, Quelle) existierte spätestens zum Zeitpunkt T.“ | Standard |
| **sealed** | nein: nur `content_hash` | „Ein Eintrag mit diesem Fingerabdruck existierte spätestens zu T.“ Der Inhalt kann später offengelegt werden. | „Prove without revealing“ |
| **reveal file** | nur Envelope + Salt eines schon verteilten sealed-Proofs | macht einen sealed-Proof nachträglich zu einem reveal-Proof | „Reveal later“ |

Erzeugt über: Detail-Spalte → Prove; Directions → „Prove this idea“ (beweist `directions.first_seq`); MCP `prove(entry_id, reveal_content?)`; CLI `cortex prove <entry_id> [--sealed] [--out <pfad>]`. Animation „Proof exportieren“ laut `09_visualisierung_animation.md`.

**Vorbedingungen und Fehlerfälle:**
| Fall | Verhalten |
|---|---|
| Block des Eintrags noch `open` | Fehler `proof_not_ready`: „This entry is sealed tonight at 00:00 (in 5 h 12 min). The proof will be ready then.“ Auf Wunsch wird ein Auftrag gemerkt; nach Siegeln + Stempeln erscheint eine Mitteilung |
| Block `sealed`, Stempeln aus | Proof wird erzeugt, enthält keine Stempel; `cortex-verify` meldet `INCOMPLETE: no public time stamp`. Die UI sagt vorher deutlich, dass dieser Proof nur lokal ist |
| OTS noch `pending`, RFC 3161 vorhanden | Proof enthält beide; OTS als pending. Später erneut exportieren liefert das bestätigte `.ots` |
| Eintrag vergessen | nur `sealed`-Variante möglich, mit Hinweis, dass der Inhalt nicht mehr offengelegt werden kann |
| Eintrag in einem Block mit rotem Verify-Befund | Export verweigert: „This day failed verification. A proof would not hold.“ |
| Eintrag hat `claimed_at` (Import) | Proof zeigt `claimed_at` als „claimed by the export, not proven“ |

### 5.2 Dateilayout von `proof.zip`
Dateiname: `cortex-proof-<YYYY-MM-DD>-<letzte 8 Zeichen der entry_id>.zip` (Datum = Block-Tag).

```
cortex-proof-2026-12-02-0000000A.zip
├── proof.json                      Manifest, Schema §5.3 (Pflicht)
├── block/
│   ├── fingerprint.bin             32 Bytes: der Fingerprint (Pflicht)
│   ├── fingerprint.bin.ots         OpenTimestamps-Datei (wenn vorhanden)
│   ├── tsa-<service_id>.tsr        RFC-3161-TimeStampResp, DER (je Dienst, wenn vorhanden)
│   ├── tsa-<service_id>-chain.pem  Signer + Zwischenzertifikate (je Dienst)
│   ├── tsa-<service_id>-anchor.pem gepinnter Anker, nur zur Information (der Prüfer nutzt eigene Anker)
│   ├── tsa-<service_id>-renewal-<n>.tsr  Nachstempelungen (wenn vorhanden)
│   └── bitcoin-<height>.hdr        80 Bytes Block-Kopf (wenn OTS bestätigt)
├── certificate.pdf                 Zertifikat im CORTEX-Look (§5.5)
├── verify.py                       Minimal-Prüfer, nur Python-Standardbibliothek (§5.6)
└── README.txt                      Anleitung zur Prüfung von Hand (§5.6)
```
Regeln:
- **Deterministisch:** Einträge in obiger Reihenfolge, Zeitstempel aller ZIP-Einträge `1980-01-01 00:00:00`, keine Extra-Felder, Kompression Deflate (Stufe 9) für Text, Stored für `.bin`/`.hdr`/`.tsr`/`.ots`/`.pdf`. Zweimal exportiert (gleicher Stand) → bytegleiche ZIP-Datei; ein Test prüft das.
- **Grösse:** typisch < 50 KB (Grundlage). Budget: PDF ≤ 30 KB, Rest ≤ 15 KB. Ein Test prüft < 60 KB für einen Eintrag mit 2.000 Zeichen.
- Keine weiteren Dateien. Keine Pfade mit `..`, keine absoluten Pfade, keine Symlinks.
- Alle Dateien ausser `proof.json` sind in `proof.json.files` mit SHA-256 aufgeführt.

### 5.3 `proof.json` (JSON Schema)
Kodierung UTF-8 ohne BOM, Objekt-Schlüssel in der unten angegebenen Reihenfolge, 2 Leerzeichen Einzug. Hashes als Kleinbuchstaben-Hex, Binärdaten als `b64`. Das JSON ist **Beschreibung**, die Prüfung rechnet alles selbst nach; kein Wert im JSON wird ungeprüft geglaubt.

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "$id": "https://cortex.local/schemas/cortex-proof-2.json",
  "type": "object",
  "required": ["format", "version", "variant", "created_at", "created_by", "entry", "merkle", "block", "timestamps", "files"],
  "additionalProperties": false,
  "properties": {
    "format":     { "const": "cortex-proof" },
    "version":    { "const": 2 },
    "variant":    { "enum": ["reveal", "sealed"] },
    "created_at": { "type": "string", "format": "date-time" },
    "created_by": { "type": "string", "description": "z. B. CORTEX 1.0.0 (macOS)" },
    "entry": {
      "type": "object",
      "required": ["entry_id", "seq", "op", "author", "sealed_at_us", "sealed_at", "prev_hash", "content_hash", "entry_hash"],
      "additionalProperties": false,
      "properties": {
        "entry_id":      { "type": "string", "minLength": 1, "maxLength": 64 },
        "seq":           { "type": "integer", "minimum": 1 },
        "op":            { "enum": ["add", "amend", "tombstone", "outcome"] },
        "author":        { "enum": ["human", "machine", "quoted", "system"] },
        "reaction":      { "enum": ["kept", "rejected", "revised", "followed", null] },
        "refers_to_seq": { "type": ["integer", "null"], "minimum": 1 },
        "sealed_at_us":  { "type": "integer" },
        "sealed_at":     { "type": "string", "format": "date-time" },
        "claimed_at_us": { "type": ["integer", "null"] },
        "claimed_at":    { "type": ["string", "null"], "format": "date-time" },
        "prev_hash":     { "$ref": "#/$defs/h32" },
        "content_hash":  { "$ref": "#/$defs/h32" },
        "entry_hash":    { "$ref": "#/$defs/h32" },
        "salt":          { "$ref": "#/$defs/h32", "description": "nur variant=reveal" },
        "envelope_b64":  { "type": "string", "description": "nur variant=reveal" },
        "content": {
          "type": "object",
          "description": "nur variant=reveal; lesbare Kopie der Envelope-Felder, wird gegen envelope_b64 geprüft",
          "additionalProperties": false,
          "properties": {
            "payload_type": { "type": "string" }, "text": { "type": "string" },
            "speaker": { "type": "string" }, "kind": { "type": "string" },
            "source_kind": { "type": "string" }, "client": { "type": "string" },
            "title": { "type": "string" }, "file_sha256": { "$ref": "#/$defs/h32" },
            "reason": { "type": "string" }, "target_entry_id": { "type": "string" },
            "result": { "type": "string" },
            "authorship_spans": { "type": "array", "items": { "type": "array", "prefixItems": [
              { "type": "integer" }, { "type": "integer" }, { "enum": ["human", "machine", "quoted"] } ] } }
          }
        }
      }
    },
    "merkle": {
      "type": "object",
      "required": ["algorithm", "tree_size", "leaf_index", "audit_path", "root"],
      "additionalProperties": false,
      "properties": {
        "algorithm":  { "const": "rfc9162-sha256" },
        "tree_size":  { "type": "integer", "minimum": 1 },
        "leaf_index": { "type": "integer", "minimum": 0 },
        "audit_path": { "type": "array", "items": { "$ref": "#/$defs/h32" }, "maxItems": 64 },
        "root":       { "$ref": "#/$defs/h32" }
      }
    },
    "block": {
      "type": "object",
      "required": ["day", "timezone", "first_seq", "last_seq", "block_salt", "fingerprint", "stamped_digest"],
      "additionalProperties": false,
      "properties": {
        "day":            { "type": "string", "format": "date" },
        "timezone":       { "type": "string" },
        "first_seq":      { "type": "integer", "minimum": 1 },
        "last_seq":       { "type": "integer", "minimum": 1 },
        "block_salt":     { "$ref": "#/$defs/h32" },
        "fingerprint":    { "$ref": "#/$defs/h32" },
        "stamped_digest": { "$ref": "#/$defs/h32" }
      }
    },
    "timestamps": {
      "type": "array",
      "items": {
        "type": "object",
        "required": ["type", "service", "file", "status"],
        "additionalProperties": false,
        "properties": {
          "type":        { "enum": ["opentimestamps", "rfc3161", "rfc3161-renewal"] },
          "service":     { "type": "string" },
          "file":        { "type": "string" },
          "chain_file":  { "type": "string" },
          "status":      { "enum": ["pending", "confirmed"] },
          "attested_time": { "type": ["string", "null"], "format": "date-time" },
          "bitcoin":     { "type": "object", "properties": {
                             "height": { "type": "integer" }, "block_hash": { "type": "string" },
                             "header_file": { "type": "string" } } },
          "renews":      { "type": "string", "description": "Dateiname des erneuerten Tokens" }
        }
      }
    },
    "files": {
      "type": "object",
      "description": "Dateiname -> SHA-256 jeder anderen Datei im Paket",
      "additionalProperties": { "$ref": "#/$defs/h32" }
    }
  },
  "$defs": { "h32": { "type": "string", "pattern": "^[0-9a-f]{64}$" } }
}
```
Zusätzliche Regeln, die das Schema nicht ausdrücken kann: `variant = reveal` ⇔ `salt`, `envelope_b64` und `content` vorhanden; `block.first_seq ≤ entry.seq ≤ block.last_seq`; `merkle.tree_size = last_seq − first_seq + 1`; `merkle.leaf_index = seq − first_seq`.

**`reveal`-Datei** (`cortex-reveal-<entry_id>.json`):
```json
{ "format": "cortex-reveal", "version": 2, "entry_id": "…", "content_hash": "…",
  "salt": "…", "envelope_b64": "…" }
```

**Was das Paket über andere Einträge verrät:** nur `tree_size` (Anzahl der Einträge an diesem Tag), `leaf_index` (Position) und Geschwister-Hashes (gesalzen, ohne Aussage). Das steht so in der README und im Export-Dialog.

### 5.4 PDF-Zertifikat, README, verify.py
- `certificate.pdf` (A4, Vektor, Inter + JetBrains Mono als Subset): Titel „Proof of first“, Block-Tag, `sealed_at`, alle bestätigten Stempel (Dienst, Zeit, Bitcoin-Höhe), Fingerprint und `content_hash` in 4er-Gruppen, Textauszug (nur reveal) bzw. „Content sealed“, `claimed_at` als „not proven“, QR-Code nur mit der URL der Prüf-Webseite (nie Daten in der URL), Satz: „This page is a summary. The proof is the files in this package.“
- `README.txt`: Prüfung von Hand mit `shasum -a 256`, `openssl ts -verify -data block/fingerprint.bin -in block/tsa-*.tsr -CAfile <Anker> -untrusted <Kette>`, `ots verify block/fingerprint.bin.ots`, `python3 verify.py`.
- `verify.py`: die Referenz aus §1.12 plus Paketprüfung (Content, Entry, Merkle, Fingerprint); Stempel prüft es über `openssl`/`ots`, falls installiert.

### 5.5 `cortex-verify` (eigenständiges CLI)
Eigenes Crate `crates/cortex-verify`, keine DB, Netz nur mit `--online`. Aufruf: `cortex-verify <proof.zip> [--reveal <datei>] [--text <datei>] [--online] [--bitcoin-node <url>] [--ca <pem>] [--json]`.

Prüfschritte in Reihenfolge: P1 Paket (ZIP im Speicher, max. 10 MiB entpackt, keine `..`/absoluten Pfade, Datei-Hashes = `files`), P2 Version, P3 Content (reveal), P4 `entry_hash`, P5 Merkle-Pfad, P6 Fingerprint, P7 `stamped_digest`, P8 RFC 3161 (§4.4 Punkte 1–7, eigene gepinnte Anker), P9 OTS (Operationen; Bitcoin online aus zwei Quellen, offline nur Arbeitsnachweis des mitgelieferten Kopfs, als SKIP markiert).

Ausgabe (Text, ohne Emojis), je Zeile `OK | FAIL | SKIP | PENDING`, Schluss: `VALID  This entry existed no later than <Zeit>.` Exit-Codes: `0` gültig, `1` ungültig, `2` unvollständig (pending/offline/kein Stempel), `3` Datei unlesbar/Bedienfehler, `4` Version nicht unterstützt. `--json`: `{ "result", "checks":[{"id","status","detail"}], "existed_no_later_than", "attestations":[…] }`. Liest Version 1 (Prototyp) und 2.

### 5.6 Statische Prüf-Webseite
Eine HTML-Datei, offline lauffähig, auch in der App unter Help → Proof verifier. Alles im Browser: ZIP lesen, SHA-256 per WebCrypto, CMS/TSP-Prüfung mit einer eingebetteten, versionsgenau gepinnten Bibliothek (z. B. PKI.js; beim Bau prüfen). CSP: `connect-src` nur für die zwei Bitcoin-Explorer, erst nach Klick. Nichts wird hochgeladen. Gleiche Testvektoren wie §1.12.

### 5.7 Was ein Proof beweist und was nicht
Beweist: Existenz spätestens zum frühesten bestätigten Stempel. Beweist nicht: `claimed_at`, Urheberschaft gegenüber Dritten, Exklusivität (wer viele Vorhersagen stempelt und nur die richtige zeigt, ist nicht erkennbar; `tree_size` gibt nur einen Hinweis).

---

## 6. Sicherheit & Datenschutz (Kernregeln)

- **Datenordner** `~/Library/Application Support/CORTEX` Modus `700`, Dateien `600`, umask `077`, beim Start geprüft (Eigentümer, kein Symlink, keine ACLs), `.metadata_never_index` angelegt.
- **Schlüssel:** Master-Key MK (32 B Zufall) im Schlüsselbund (`kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`, Data-Protection-Keychain mit Access Group; Fallback Legacy-ACL bei unsignierten Builds). Daraus per HKDF-SHA256: `K_db` (info `cortex/db/<epoch>`), `K_blob`, `K_spool`. Optional eigenes Passwort (Argon2id t=3, p=4, m=64 MiB, Salt 16 B) und Recovery-Key (256 Bit, einmal angezeigt) als zusätzliche Wrappings (XChaCha20-Poly1305). Modus „Strict“: MK-Item mit `.userPresence`; ohne Entsperrung schreibt der Dienst neue Einträge nur verschlüsselt in einen Spool.
- **SQLCipher 4:** Raw-Key `PRAGMA key = "x'<64 hex>'"` als erstes Statement, `cipher_page_size=4096`, HMAC-SHA512, `temp_store=MEMORY`, `secure_delete=ON`, `auto_vacuum=INCREMENTAL`, WAL; nach Forget `wal_checkpoint(TRUNCATE)`. Blobs einzeln mit eigenem Schlüssel (Crypto-Shredding).
- **Touch-ID-Sperre:** Zustände `locked → authenticating → unlocked`, plus `unavailable` (eigenes Passwort) und `cooldown` (5 Fehlversuche, exponentiell bis 15 min). Policy `.deviceOwnerAuthentication`. Sperren bei Bildschirmsperre, Ruhezustand, Benutzerwechsel, Leerlauf (15 min), `⌘⇧L`; beim Sperren werden UI-Zustand und GPU-Puffer geleert. LAError: `userCancel`/`systemCancel`/`appCancel` → gesperrt bleiben; `invalidContext` → neuer Kontext; `passcodeNotSet` → eigenes Passwort verlangen.
- **Setup-Checks:** FileVault (`fdesetup status`), Cloud-Ordner (`~/Library/Mobile Documents`, `~/Library/CloudStorage`, `isUbiquitousItem`, realpath) → warnen, nur auf Wunsch bleiben; Time Machine nur auf Wunsch ausschliessen.
- **What can leave this Mac** (alle standardmässig aus, Einschalten mit Touch ID, Liste mit Status, Ziel-Host, letzter Nutzung): KI-Anbieter (Ordnen, Chat, Embeddings), Research-Websuche, Zeitstempel, Bitcoin-Explorer, Backup-Ziel, Sync-Ordner, Memory-Proxy, MCP-Agenten und Hooks, Chrome-Erweiterung (Panel), Studio-Stimme, Web-Import per URL, Plugins mit Netz, Updater, Modell-Downloads. Ollama zählt nur auf `127.0.0.1`/`::1` als lokal.
- **Egress-Guard (zweite Prüfung):** Jede ausgehende KI-Nutzlast geht durch `egress::guard`: Route an? Space-Zugriff (`none`/`local_only`/`all`) und Client-Recht? Versiegelte Kategorie (Gesundheit, Daten anderer, „sealed“, vererbt über Provenance) → Segment zurückhalten; Secrets erneut erkennen; Namen anderer → `‹person:N›` (lokal zurückübersetzt), Kontakte → `‹email›`/`‹phone›`; Schlusscheck des ganzen Bodys gegen Shingle-Hashes versiegelter Texte. Unklar → ganze Anfrage blockieren (fail closed). Protokoll in `egress_log` ohne Inhalt.
- **Freigabe pro Agent:** Identität = eigenes Token je Agent. Zustände `unknown → pending_approval → approved | denied → revoked`. Erste Lese-Anfrage wartet bis 55 s auf Touch ID; Hooks warten nie (leer zurück). Schreiben nur nach Client-Recht, immer `author = machine`.
- **Tokens/lokale Server:** 32 B Zufall, `b64url`, Präfix `cx_mcp_`/`cx_px_`/`cx_ext_` (Redaction erkennt sie), gespeichert nur als SHA-256, Vergleich mit `subtle`, nur `127.0.0.1`, Host-Header-Prüfung (DNS-Rebinding), Origin nur aus Allowlist, Größenlimits; Provider-API-Keys im Proxy nie gespeichert oder geloggt. Socket `0600`, `getpeereid` = eigener uid.
- **Forget:** Trockenlauf zeigt alles Betroffene (Records, Chunks, Embeddings, FTS, Provenance, abgeleitete Notes/Lessons, Vault-Dateien, Blobs, Recall Log, Jobs, Undo, Chats, Studio-Ausgaben, Backups/Sync als Warnung) → Touch ID → eine Transaktion inkl. Ledger-Schritte §1.10 → Checkpoint, Blob-Schlüssel löschen, Abschlussprüfung (Kennung nirgends mehr auffindbar). Optional „Deep forget“: `PRAGMA rekey` mit neuer Epoche.
- **Backup:** `age`-verschlüsselt (Passphrase/scrypt oder Recovery-Key), Inhalt DB-Export über Zwischen-Schlüssel (nie Klartext auf Platte), Vault, Manifest; Wiederherstellung = Verify + neuer MK + `restored_from_backup`.
- **Keine Telemetrie, kein Training:** HTTP nur über `net::Client::for_route(Route)`; CI-Lint verbietet andere Clients und Telemetrie-Crates; Webview-CSP ohne Fremdquellen, Fonts lokal; Anbieter-Optionen gegen Speicherung/Training setzen (z. B. OpenAI `store:false`; beim Bau prüfen).
- **Logging ohne Inhalte:** nur IDs, Zähler, Dauer, Fehlercodes; keine Texte, Anfragen, Titel, Pfade; Fehler externer Bibliotheken werden gefiltert; 7 Tage Rotation.

---

## 7. Bedrohungsmodell (STRIDE)

Angreifer: A1 Dieb (Mac aus), A2 Person am entsperrten Mac, A3 Schadsoftware als Benutzer, A4 Schadsoftware mit Root, A5 anderes lokales Konto, A6 Webseite (DNS-Rebinding/CSRF), A7 bösartiger Agent/Prompt-Injection, A8 KI-Anbieter, A9 Netzwerk-Angreifer, A10 Zeitstempeldienst/Kalender, A11 der Mensch selbst (Rückdatieren), A12 bösartige Import-Datei, A13 bösartiges Plugin, A14 Lieferkette/Updater, A15 bösartiges proof.zip, A16 Backup-/Cloud-Anbieter.

| Kat. | Angreifer | Angriff | Gegenmassnahme | Restrisiko |
|---|---|---|---|---|
| S | A3/A5 | gibt sich als Agent aus | Token je Agent, Touch-ID-Freigabe | A3 kann Token aus Agent-Config lesen |
| S | A6 | Webseite ruft localhost | Token, Host/Origin-Prüfung | keins bekannt |
| T | A3/A4 | ändert Ledger in der DB | Hash-Kette, Trigger-Check, Verify | ungestempelte Tage voll umschreibbar |
| T | A11 | datiert zurück | externe Stempel; `sealed_at` nur lokal | Mehrfach-Vorhersagen nicht erkennbar |
| T | A10 | falscher Stempel | zwei unabhängige Systeme, gepinnte Anker | beide Systeme kompromittiert |
| R | A7 | Agent leugnet Schreibzugriff | `author=machine` + `client` im Envelope | – |
| I | A1 | liest Platte | SQLCipher, Keychain ThisDeviceOnly, FileVault-Check | Vault-Markdown im Klartext |
| I | A2 | öffnet App | Touch-ID-Sperre | Standard-Modus: Schutz nur UI-seitig |
| I | A8 | erhält Kontext | Space-Regeln, Egress-Guard, Pseudonyme | Erkennung nie vollständig |
| I | A9 | liest Stempel-Verkehr | nur Hash + Nonce, Jitter | IP und Aktivitätstage sichtbar |
| I | A16 | liest Backup | `age`-Verschlüsselung | schwache Passphrase |
| D | A12/A15 | Zip-Bombe, Rekursion | Größen-/Tiefenlimits | – |
| E | A13 | Plugin will Netz/Schreiben | Sandbox, Rechte, Ledger-Eintrag | Nutzer gibt zu viel frei |
| E | A14 | manipuliertes Update | signierte Updates (07), Updater aus | kompromittierter Signierschlüssel |
| E | A4 | Root liest Speicher | keine (ausserhalb des Modells) | vollständig |

---

## Offene Punkte (beim Bau prüfen)
- `.ots`-Bytes, Kalender-API und Bitcoin-Merkle-Byte-Reihenfolge gegen `python-opentimestamps`; Fixture `hello-world.txt.ots` aus `opentimestamps-client`.
- TSA-Endpunkte, Anker, Nutzungsbedingungen; `rustls-webpki` mit EKU `timeStamping`.
- Keychain-Zugriff des Hintergrund-Dienstes bei `.userPresence` (Strict) und bei unsignierten Builds.
- Ob `sqlite-vec` gelöschte Vektoren physisch entfernt; ob `.metadata_never_index` wirkt.
- Bitcoin-Zeit-Toleranz (+2 h) gegen OTS-Doku.
- Prozessarchitektur (ein oder zwei Prozesse) aus `07_mcp_cli_proxy_technik.md` übernehmen.

## Schema-Ergänzungen

```sql
CREATE TABLE ledger_payloads (seq INTEGER PRIMARY KEY REFERENCES ledger_entries(seq), envelope BLOB NOT NULL);

CREATE TABLE block_stamps (
  id INTEGER PRIMARY KEY, day DATE NOT NULL REFERENCES blocks(day),
  service_type TEXT NOT NULL CHECK (service_type IN ('ots','rfc3161')), service_id TEXT NOT NULL,
  kind TEXT NOT NULL DEFAULT 'initial' CHECK (kind IN ('initial','renewal','resubmit')),
  renews_stamp_id INTEGER REFERENCES block_stamps(id),
  request_digest BLOB NOT NULL, nonce BLOB, token BLOB,
  status TEXT NOT NULL CHECK (status IN ('requested','pending','confirmed','failed','superseded')),
  submitted_at INTEGER, confirmed_at INTEGER, attested_time INTEGER,
  bitcoin_height INTEGER, bitcoin_block_hash TEXT, bitcoin_header BLOB,
  tsa_chain_pem TEXT, revocation_info BLOB,
  attempts INTEGER NOT NULL DEFAULT 0, next_attempt_at INTEGER, last_error TEXT);

CREATE TABLE ledger_verifications (id INTEGER PRIMARY KEY, started_at INTEGER NOT NULL, finished_at INTEGER,
  scope TEXT NOT NULL, result TEXT CHECK (result IN ('ok','warning','broken','error')), first_bad_seq INTEGER,
  entries_checked INTEGER, findings JSON);
CREATE TABLE ledger_verify_days (verification_id INTEGER REFERENCES ledger_verifications(id), day DATE,
  status TEXT CHECK (status IN ('ok','warning','broken','unsealed')), detail JSON, PRIMARY KEY (verification_id, day));

CREATE TABLE client_tokens (id INTEGER PRIMARY KEY,
  client_kind TEXT CHECK (client_kind IN ('mcp_http','mcp_stdio','proxy','extension','hook','cli')),
  label TEXT NOT NULL, token_sha256 BLOB NOT NULL UNIQUE, created_at INTEGER NOT NULL,
  last_used_at INTEGER, revoked_at INTEGER, expires_at INTEGER, is_local_model INTEGER NOT NULL DEFAULT 0);
CREATE TABLE agent_grants (id INTEGER PRIMARY KEY, client_token_id INTEGER NOT NULL REFERENCES client_tokens(id),
  state TEXT NOT NULL CHECK (state IN ('pending_approval','approved','denied','revoked')),
  space_id INTEGER REFERENCES spaces(id), permission TEXT CHECK (permission IN ('none','read','write')),
  approved_at INTEGER, approved_via TEXT, service_label TEXT);

CREATE TABLE egress_routes (route TEXT PRIMARY KEY, enabled INTEGER NOT NULL DEFAULT 0, enabled_at INTEGER, config JSON);
CREATE TABLE egress_log (id INTEGER PRIMARY KEY, route TEXT NOT NULL, destination_host TEXT, client_token_id INTEGER,
  bytes INTEGER, segments INTEGER, withheld INTEGER, outcome TEXT CHECK (outcome IN ('sent','blocked','failed')), created_at INTEGER NOT NULL);
CREATE TABLE sealed_markers (object_type TEXT NOT NULL, object_id TEXT NOT NULL,
  category TEXT CHECK (category IN ('health','other_person','user_sealed')), source TEXT CHECK (source IN ('auto','user','inherited')),
  created_at INTEGER NOT NULL, PRIMARY KEY (object_type, object_id, category));
CREATE TABLE sealed_shingles (h INTEGER PRIMARY KEY) WITHOUT ROWID;
CREATE TABLE blob_keys (blob_id TEXT PRIMARY KEY, key BLOB NOT NULL);
CREATE TABLE forget_operations (id INTEGER PRIMARY KEY, requested_at INTEGER, executed_at INTEGER, scope JSON, counts JSON,
  status TEXT CHECK (status IN ('planned','done','failed')));

-- Schreibschutz (Auszug, vollständig wie §1.11)
CREATE TRIGGER ledger_no_delete BEFORE DELETE ON ledger_entries BEGIN SELECT RAISE(ABORT,'ledger is append-only'); END;
CREATE TRIGGER ledger_update_only_forget BEFORE UPDATE ON ledger_entries
WHEN NOT (NEW.salt IS NULL AND OLD.salt IS NOT NULL
  AND NEW.seq IS OLD.seq AND NEW.entry_id IS OLD.entry_id AND NEW.record_id IS OLD.record_id AND NEW.op IS OLD.op
  AND NEW.refers_to_seq IS OLD.refers_to_seq AND NEW.author IS OLD.author AND NEW.reaction IS OLD.reaction
  AND NEW.content_hash IS OLD.content_hash AND NEW.sealed_at IS OLD.sealed_at AND NEW.claimed_at IS OLD.claimed_at
  AND NEW.prev_hash IS OLD.prev_hash AND NEW.entry_hash IS OLD.entry_hash
  AND EXISTS (SELECT 1 FROM ledger_entries t WHERE t.op='tombstone' AND t.refers_to_seq=OLD.seq))
BEGIN SELECT RAISE(ABORT,'ledger: illegal update'); END;
CREATE TRIGGER payload_no_update BEFORE UPDATE ON ledger_payloads BEGIN SELECT RAISE(ABORT,'payload immutable'); END;
CREATE TRIGGER payload_delete_only_forget BEFORE DELETE ON ledger_payloads
WHEN NOT EXISTS (SELECT 1 FROM ledger_entries t WHERE t.op='tombstone' AND t.refers_to_seq=OLD.seq)
BEGIN SELECT RAISE(ABORT,'payload: delete needs forget tombstone'); END;
CREATE TRIGGER blocks_no_delete BEFORE DELETE ON blocks BEGIN SELECT RAISE(ABORT,'blocks are append-only'); END;
CREATE TRIGGER blocks_transitions BEFORE UPDATE ON blocks
WHEN NOT (NEW.day IS OLD.day AND NEW.first_seq IS OLD.first_seq AND (
   (OLD.status='open' AND NEW.status='sealed' AND OLD.merkle_root IS NULL AND NEW.merkle_root IS NOT NULL
    AND NEW.fingerprint IS NOT NULL AND NEW.block_salt IS NOT NULL AND NEW.last_seq IS NOT NULL
    AND NEW.timestamp_token IS NULL)
OR (OLD.status='sealed' AND NEW.status='stamped' AND NEW.last_seq IS OLD.last_seq AND NEW.merkle_root IS OLD.merkle_root
    AND NEW.block_salt IS OLD.block_salt AND NEW.fingerprint IS OLD.fingerprint
    AND OLD.timestamp_token IS NULL AND NEW.timestamp_token IS NOT NULL AND NEW.timestamped_at IS NOT NULL)))
BEGIN SELECT RAISE(ABORT,'blocks: illegal transition'); END;
```
Hinweis: Die Tombstone-Bedingung im Trigger prüft nur „Tombstone existiert“; den Grund `forget` prüft der Rust-Code und Verify V8 (der Grund steckt im Envelope). Settings-Schlüssel: `ledger.timezone`, `stamping.enabled`, `stamping.services`, `stamping.cover_traffic`, `security.lock_mode` (`standard|strict`), `security.idle_lock_minutes`, `security.agents_read_while_locked`.

## Tests & Abnahme

Alle Tests laufen in `cargo test` bzw. E2E; Manipulationstests MÜSSEN rot werden (Verify meldet `broken` bzw. `cortex-verify` Exit 1).

1. TV-1: Envelope-Bytes und `content_hash` exakt wie angegeben (Rust, Python, Web).
2. TV-2: drei `entry_hash`-Werte exakt.
3. TV-3: Kette 1–7 exakt.
4. TV-4: CT-Merkle-Wurzeln n = 3, 7, 8 exakt.
5. TV-5/TV-6: Wurzeln und Audit-Pfad exakt; Pfad mit falschem Index scheitert.
6. Merkle-Eigentest n = 1…64, alle Indizes gültig; jeder Pfad mit einem gekippten Bit ungültig.
7. TV-7: Fingerprint und `stamped_digest` exakt.
8. TV-8: TimeStampReq ohne Nonce bytegleich mit OpenSSL.
9. Normalisierung: BOM, CRLF, CR, NFD→NFC; idempotent.
10. Envelope mit unbekanntem Tag / doppeltem Tag / falscher Reihenfolge wird abgelehnt.
11. 100.000 Salts: keine Dublette, kein Null-Salt.
12. Manipulation: ein Byte in `ledger_payloads.envelope` ändern (Trigger per Test-Hook umgangen) → V6 rot.
13. Manipulation: `ledger_entries.author` human→machine → V5 rot.
14. Manipulation: `op` tombstone→add → V5 rot.
15. Manipulation: `sealed_at` um 1 µs → V5 rot.
16. Manipulation: Eintrag löschen → V2 rot.
17. Manipulation: zwei Einträge tauschen → V4 rot.
18. Manipulation: `merkle_root` eines Blocks ändern → V12 rot.
19. Manipulation: `block_salt` ändern → V12 rot.
20. Manipulation: Trigger droppen → V1 rot, Trigger wiederhergestellt, `triggers_restored` angehängt.
21. Manipulation: `records.text` ändern → V14 rot.
22. Trigger: UPDATE auf `entry_hash` wird mit ABORT abgewiesen.
23. Trigger: DELETE auf `ledger_entries` / `blocks` abgewiesen.
24. Trigger: Salt auf NULL ohne Tombstone abgewiesen, mit Tombstone erlaubt.
25. Trigger: Block `open→stamped` und `stamped→sealed` abgewiesen.
26. Append ist atomar: Absturz-Simulation nach Record-Insert → weder Record noch Eintrag.
27. Uhr 1 h zurück → `sealed_at` geklemmt, `clock_skew`-Eintrag.
28. Tagesgrenze Europe/Zurich, DST-Umstellung (23 h / 25 h) korrekt; Eintrag 23:59:59.999999 gehört zum alten Tag.
29. Reisen: Systemzeitzone ändern ändert die Block-Grenze nicht.
30. Nachsiegeln nach 3 Tagen Pause: drei Blöcke, je `late`.
31. Forget: Payload weg, Salt NULL, Kette grün, Lücke sichtbar; Kennung in FTS, Embeddings, Blobs, Logs, Vault nicht mehr auffindbar.
32. Forget-Absturz zwischen Schritt 1 und 3 → R2 repariert idempotent.
33. RFC 3161: echte Fixture gültig; gleiche Entscheidung wie `openssl ts -verify`.
34. RFC 3161: gekipptes Byte in TSTInfo → ungültig.
35. RFC 3161: falsche Nonce → ungültig.
36. RFC 3161: fremder Imprint → ungültig.
37. RFC 3161: Zertifikat ohne kritische EKU / abgelaufen zum genTime / mitgelieferte Wurzel als Anker → ungültig.
38. OTS: `hello-world.txt.ots`-Fixture parst und führt zur Bitcoin-Attestation; Serialisieren bytegleich.
39. OTS: Bitcoin-Kopf mit falscher Merkle-Wurzel oder abweichende zweite Quelle → ungültig.
40. OTS-Parser: Rekursionstiefe 10.000 / 2-MiB-Datei → `Limits`, kein Absturz.
41. Offline: Block bleibt `sealed`, Retry-Folge eingehalten, nach Netzrückkehr `stamped` mit späterem Datum.
42. Stempeln aus: kein einziger ausgehender Request (Netz-Mock zählt 0).
43. proof.zip zweimal exportiert → bytegleich; < 60 KB.
44. `cortex-verify` reveal-Proof → Exit 0; ein Buchstabe im Text geändert → Exit 1.
45. sealed-Proof → Exit 0 ohne Inhalt; mit falscher reveal-Datei → Exit 1.
46. `cortex-verify` mit Zip-Slip-Pfad / Zip-Bombe → Exit 3, nichts auf Platte geschrieben.
47. Proof mit pending OTS und ohne RFC 3161 → Exit 2.
48. `verify.py` und Prüf-Webseite liefern für dieselben Pakete dieselben Ergebnisse wie `cortex-verify`.
49. v1-Prototyp-Proof wird von `cortex-verify` geprüft; v2-Genesis `v1_bridge` enthält den v1-Kopf.
50. Datenordner mit Modus 755 → beim Start auf 700 korrigiert, Warnung.
51. SQLCipher: DB-Datei enthält keinen Klartext einer Kanarie (Byte-Suche); falscher Schlüssel → Öffnen scheitert.
52. Touch-ID-Sperre: Bildschirmsperre → `locked`; `userCancel` → bleibt gesperrt; 5 falsche Passwörter → `cooldown`.
53. Agent ohne Freigabe: Lese-Tool wartet, Timeout → `approval_pending`; Hook antwortet < 300 ms leer.
54. HTTP-Server: falsches Token 401, fremder Host-Header 421/403, fremder Origin 403, Bind nur 127.0.0.1.
55. Egress: Kanarie in Space `local_only` / versiegelter Note / Secret erreicht den Mock-Anbieter nie; Namen anderer erscheinen nur als `‹person:N›`.
56. Egress: Guard-Fehler → nichts gesendet (fail closed).
57. Logs und Crash-Logs nach vollem E2E-Lauf enthalten keine Kanarie.
58. Backup: Wiederherstellung auf frischem Konto, Verify grün, `restored_from_backup`; falsche Passphrase scheitert; manipuliertes Backup scheitert.
59. Abnahme (Grundlage §0b): echter Block gestempelt, Proof exportiert, mit `cortex-verify` auf einem zweiten Rechner gültig.

