# 17 – Alle Aktivität, Gegenprüfung, Bewahrung für die Zukunft

> Nachtrag zur Kern-Versprechung „eine datierbare, digitale Akte aller eigenen Aktivität, die gegengeprüft, lizenziert und für die Zukunft bewahrt werden kann – mit Lizenzgebühren und ohne Verkauf an Trainings-Modelle“. Lizenzen und Erträge stehen in `11_custody_marktplatz.md`, Siegel in `06_siegel_sicherheit.md`. Diese Datei schliesst drei Lücken: **(A)** mehr Aktivität erfassen, **(B)** die Akte gegen unabhängige Beweise gegenprüfen, **(C)** sie so bewahren, dass sie Jahrzehnte und auch CORTEX selbst überlebt. Gehört in Phase 6 (A teilweise, B), Phase 7 (C Grundstufe), Phase 10 (C vollständig).

## Teil A – Alle Aktivität (jede Quelle einzeln, standardmässig aus)

Grundsatz: Der Mensch schaltet jede Quelle einzeln im Bring-in-Hub ein; jede ist im Ledger als Quelle sichtbar; Pausen erzeugen datierte Lücken (`gap`). Nichts läuft heimlich.

| Quelle | Was erfasst wird | Wie | Authorship |
|---|---|---|---|
| **E-Mail** | eigene gesendete Mails voll, empfangene nur Betreff/Absender/Zeit (Inhalt optional) | Apple Mail (lokale `.emlx`), IMAP (Lesezugriff, Passwort im Schlüsselbund), Gmail/Outlook-Export (mbox/pst) | gesendet = human, empfangen = quoted |
| **Kalender** | Termine, Teilnehmende (Namen redigierbar), Notizen | EventKit (macOS-Berechtigung) | system |
| **Git** | eigene Commits (Nachricht, Zeit, Dateien, Diff-Statistik), Signaturen | lokale Repos in gewählten Ordnern, Git-Hooks optional | human (bzw. machine, wenn Co-Author ein Agent ist) |
| **Dokument-Versionen** | jede gespeicherte Version von Dateien in gewählten Ordnern (Text, Markdown, Office, Pages, PDF) | FSEvents + Hash pro Version, Inhalt nur bei Text/Markdown voll, sonst extrahierter Text | human |
| **Shell-Verlauf** | eigene Terminal-Befehle (ohne Secrets) | `~/.zsh_history` / `~/.bash_history`, Redaction streng | human |
| **Browser** | besuchte Seiten (Titel, URL, Zeit), Lesezeichen, eigene Markierungen | Chrome-/Safari-Verlauf (nur nach ausdrücklicher Erlaubnis), Chrome-Erweiterung | system / quoted |
| **Design & Medien** | Exporte aus Design-Programmen, Fotos (nur Metadaten + optional eigene Beschriftung), Sprachmemos | gewählte Ordner, Fotos-Mediathek nur Metadaten | human |
| **Notizen & KI-Chats** | wie in `04_import.md` | – | – |
| **Screen Memory** | wie in `02`/`12`, ausserhalb der Akte | – | – |

- **Aktivitäts-Ansicht „Day“:** Zeitstrahl eines Tages mit allen Spuren übereinander (Mails, Commits, Dokument-Versionen, Chats, Termine), drehbar wie alle Grafiken (`16`).
- **Volumen-Regel:** Hochfrequente Quellen (Browser, Dokument-Versionen) werden zu Tages-Zusammenfassungen verdichtet; der Rohstrom bleibt nur, wenn der Mensch es wählt. Jede Quelle hat eine eigene Aufbewahrungsfrist.

## Teil B – Gegenprüfung (Cross-Check)

**Ziel:** Ein Eintrag ist nicht nur durch CORTEX datiert, sondern durch **unabhängige Spuren** bestätigt. Jeder Eintrag bekommt einen **Belegstärke-Wert** (Corroboration Score) mit sichtbarer Begründung.

### B1. Unabhängige Zeugen

| Zeuge | Was er beweist | Prüfung |
|---|---|---|
| Öffentlicher Zeitstempel (OTS/RFC 3161) | Block existierte spätestens zu Zeitpunkt T | wie in `06` |
| **DKIM-Signatur** einer gesendeten/empfangenen E-Mail | Mailserver eines Dritten hat Inhalt + Zeit signiert | DKIM-Prüfung gegen den (archivierten) öffentlichen Schlüssel; Schlüssel beim Import mit DNS-Abfrage sichern und mitstempeln |
| **Signierter Git-Commit** (GPG/SSH) und Push-Zeit auf einem fremden Server | Commit existierte; Push-Zeit vom Hoster | Signatur prüfen; Push-Zeit optional über die API des Hosters |
| **Anbieter-Export** (Claude/ChatGPT-Export) vs. **Live-Mitschnitt** | Gespräch stimmt mit der Kopie des Anbieters überein | Text-Vergleich je Nachricht, Abweichungen markiert |
| **Zweites Gerät** (Sync, `02`) | Eintrag erschien auf einem anderen eigenen Gerät mit eigener Kette | Abgleich der Geräteketten |
| **Mit-Signatur einer Person** („Witness“) | eine Vertrauensperson bestätigt per Klick, dass sie den Eintrag zum Zeitpunkt T gesehen hat | Ed25519-Signatur der Person über den Eintrags-Hash; ihr öffentlicher Schlüssel wird einmal verifiziert (QR-Treffen oder Kanal nach Wahl) |
| **Veröffentlichung** (Blog, Paper, Post) | Inhalt wurde öffentlich zu T | URL + Archiv-Snapshot (nur mit Erlaubnis) + Abgleich |
| **Kalender-Termin / Meeting-Transkript** | Gespräch fand statt | zeitliche Übereinstimmung |

### B2. Konsistenz-Prüfungen (automatisch, nachts)

- Zeitstempel-Plausibilität: `claimed_at` darf nicht nach `sealed_at` liegen; Zeitsprünge der Systemuhr werden erkannt (Vergleich mit NTP-Zeit beim Siegeln, Abweichung > 2 min → Warnung im Ledger).
- Kettenvergleich über alle Geräte und Exporte.
- Doppelte Inhalte mit widersprüchlichen Zeiten → Inbox.
- Lücken in Live-Quellen ohne `gap`-Eintrag → Warnung.

### B3. Belegstärke (Corroboration Score)

- 0 = nur lokal; 1 = lokal versiegelt; 2 = öffentlich gestempelt; 3 = + ein unabhängiger Zeuge; 4 = + zwei Zeugen verschiedener Art; 5 = + Mit-Signatur einer Person oder öffentliche Veröffentlichung.
- Anzeige: kleines Siegel-Symbol mit 0–5 Strichen; Hover zeigt die Liste der Zeugen.
- Proof-Paket (`06`) enthält auf Wunsch alle Zeugen-Belege (DKIM-Header, Commit-Signatur, Witness-Signatur), damit ein Aussenstehender die Belegstärke selbst prüfen kann.
- Lizenzen (`11`) können eine Mindest-Belegstärke verlangen (z. B. Pool nur mit Score ≥ 2).

## Teil C – Bewahrung für die Zukunft

**Ziel:** Die Akte ist in 50 Jahren noch lesbar und prüfbar – auch wenn es CORTEX, macOS oder heutige Formate nicht mehr gibt.

### C1. Offene, langlebige Formate

- **Archiv-Export** („Preservation Package“) nach dem Prinzip eines Bibliotheks-Archivpakets: Ordnerstruktur mit
  - `records/` als UTF-8-Text/JSON Lines (ein Eintrag pro Zeile, Feldbeschreibung im Paket),
  - `notes/` als Markdown,
  - `media/` in offenen Formaten (PDF/A für Dokumente, PNG/TIFF für Bilder, FLAC/WAV für Audio, Original zusätzlich),
  - `ledger/` mit allen Einträgen, Blöcken, Merkle-Daten und Zeitstempel-Belegen,
  - `witnesses/` mit DKIM-Schlüsseln, Signaturen,
  - `README.txt` in Klartext (Englisch + Deutsch), das ohne Software erklärt, wie man alles liest und prüft, inkl. der Hash-Verfahren,
  - `verify/` mit dem Quellcode des Prüfprogramms (Rust + eine minimale Python-Variante ohne Abhängigkeiten),
  - `manifest` mit SHA-256 jeder Datei (BagIt-ähnlich: `manifest-sha256.txt`, `bagit.txt`).
- Kein Format, das nur CORTEX lesen kann. Die SQLite-Datenbank liegt zusätzlich bei (SQLite ist ein bewährtes Archivformat), ist aber nicht nötig.

### C2. Mehrere Kopien (3-2-1)

- Mindestens **3 Kopien, 2 verschiedene Medien, 1 an einem anderen Ort**: Mac + externe SSD (Time-Machine-unabhängig) + verschlüsselte Kopie an einem Ort nach Wahl (iCloud Drive, eigener NAS, beliebiger S3-kompatibler Speicher, oder bei einem Steward aus `11`).
- Alle externen Kopien sind Ende-zu-Ende-verschlüsselt (Schlüssel aus `11` A1, Shamir-geteilt); der Speicherort sieht nie Inhalte.
- Assistent im Bring-in-Hub-Stil: „Your record exists in 1 place. Add 2 more.“ – mit Status pro Kopie.

### C3. Fixity (Unversehrtheit über Jahre)

- Monatlich (einstellbar) prüft CORTEX jede Kopie: Manifest-Hashes neu berechnen und vergleichen; defekte Dateien aus einer gesunden Kopie wiederherstellen; Ergebnis als Ledger-Eintrag (`note`) und in Pulse (`BRAIN_HEALTH`).
- Medienalter-Warnung: externe Laufwerke älter als 5 Jahre → Hinweis zum Umkopieren.

### C4. Formatwechsel und Zukunftssicherheit

- **Re-Stamping:** Wenn ein Hash-Verfahren in Zukunft als schwach gilt, werden alle Blöcke mit dem neuen Verfahren erneut gestempelt; die Kette bleibt über einen datierten Übergangs-Eintrag verbunden (so bleibt die alte Datierung beweisbar, solange der Wechsel vor dem Bruch des alten Verfahrens passiert). Algorithmus-Agilität ist im Ledger-Format vorgesehen (Feld `hash_alg`).
- **Formatmigration:** Ein Migrationsbericht dokumentiert jede Umwandlung (alt → neu, Hash beider Versionen).
- **Überleben ohne CORTEX:** Das Preservation Package, das offene Prüfprogramm und die README reichen, um die Akte ohne die App zu lesen und alle Datierungen zu prüfen. Das wird in der Abnahme ohne CORTEX getestet.

### C5. Nachlass (verbindet mit `11` A8)

- Das Legacy-Paket für Erben enthält ein Preservation Package, nicht nur Datenbank-Zugang.
- Optional: Hinterlegung einer verschlüsselten Kopie bei einer Archiv-Institution oder einem Steward mit Sperrfrist (z. B. 25 Jahre), entschlüsselbar nur mit Erben-Shares.

## Schema-Ergänzungen

```sql
CREATE TABLE witnesses (
  id TEXT PRIMARY KEY,
  ledger_seq INTEGER NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('public_timestamp','dkim','git_signature','git_push','provider_export','second_device','person_signature','publication','calendar')),
  evidence_ref TEXT NOT NULL,          -- Datei im Archiv / Header / Signatur
  verified_at TEXT,
  valid INTEGER CHECK (valid IN (0,1)),
  details_json TEXT
);
CREATE INDEX witnesses_seq ON witnesses(ledger_seq);
CREATE TABLE corroboration (
  ledger_seq INTEGER PRIMARY KEY,
  score INTEGER NOT NULL CHECK (score BETWEEN 0 AND 5),
  computed_at TEXT NOT NULL
);
CREATE TABLE witness_people (
  id TEXT PRIMARY KEY, display_name TEXT NOT NULL, public_key TEXT NOT NULL,
  verified_via TEXT NOT NULL, added_at TEXT NOT NULL
);
CREATE TABLE preservation_copies (
  id TEXT PRIMARY KEY,
  kind TEXT NOT NULL CHECK (kind IN ('local','external_drive','icloud','nas','s3','steward','institution')),
  label TEXT NOT NULL, location_hint TEXT,
  last_full_copy_at TEXT, last_fixity_at TEXT, fixity_ok INTEGER, media_born_at TEXT
);
CREATE TABLE fixity_runs (
  id TEXT PRIMARY KEY, copy_id TEXT NOT NULL REFERENCES preservation_copies(id),
  started_at TEXT NOT NULL, finished_at TEXT, files_checked INTEGER, files_bad INTEGER, repaired INTEGER
);
CREATE TABLE activity_sources_policy (
  source_kind TEXT PRIMARY KEY,
  enabled INTEGER NOT NULL DEFAULT 0,
  keep_raw INTEGER NOT NULL DEFAULT 0,
  retention_days INTEGER                -- NULL = für immer
);
-- Ledger: Algorithmus-Agilität
ALTER TABLE ledger_entries ADD COLUMN hash_alg TEXT NOT NULL DEFAULT 'sha256';
ALTER TABLE blocks ADD COLUMN hash_alg TEXT NOT NULL DEFAULT 'sha256';
```

## Tests & Abnahme

1. Jede neue Quelle ist standardmässig aus; Einschalten erzeugt Ledger-Eintrag; Pause erzeugt `gap`.
2. Apple-Mail-Import: gesendete Mail = human, empfangene = quoted; Inhalt empfangener Mails nur bei Schalter an.
3. DKIM-Prüfung einer echten Test-Mail (eigene Testdomain) → `valid = 1`; ein Zeichen im Body geändert → `valid = 0`.
4. Signierter Git-Commit → Zeuge `git_signature` gültig; unsignierter → kein Zeuge.
5. Anbieter-Export vs. Live-Mitschnitt mit einer geänderten Nachricht → Abweichung in der Inbox.
6. Witness-Signatur einer Vertrauensperson wird gegen ihren registrierten Schlüssel geprüft.
7. Belegstärke steigt korrekt: lokal 1 → gestempelt 2 → + DKIM 3 → + Commit 4 → + Witness 5.
8. Systemuhr 10 min vorgestellt beim Siegeln → Warnung im Ledger.
9. Proof-Paket mit Zeugen ist ohne CORTEX prüfbar (Python-Prüfer ohne Abhängigkeiten).
10. Preservation Package: `manifest-sha256.txt` stimmt für jede Datei; README erklärt Prüfung ohne Software.
11. Preservation Package auf einem Rechner ohne CORTEX: Python-Prüfer bestätigt alle Blöcke und Zeitstempel.
12. 3-2-1-Assistent zeigt korrekten Status; externe Kopie ist verschlüsselt (Zufallsdaten-Test, kein Klartext findbar).
13. Fixity: eine Datei in Kopie 2 manipuliert → erkannt, aus Kopie 1 wiederhergestellt, Ledger-Eintrag.
14. Medienalter > 5 Jahre → Hinweis.
15. Re-Stamping mit simuliertem neuem Hash-Verfahren: Übergangs-Eintrag verbindet Ketten, alte Datierung bleibt prüfbar.
16. Day-Ansicht zeigt alle aktivierten Quellen eines Tages, drehbar, korrekt zeitlich ausgerichtet.
17. Browser-Verlauf nur nach ausdrücklicher Erlaubnis; ohne Erlaubnis keine Leseversuche (Dateizugriffs-Log).
18. Shell-Verlauf: Zeile mit API-Key wird redigiert, bevor sie gespeichert wird.
19. Lizenz mit Mindest-Belegstärke 2 schliesst Einträge mit Score < 2 aus.
20. Legacy-Paket enthält ein vollständiges Preservation Package.
