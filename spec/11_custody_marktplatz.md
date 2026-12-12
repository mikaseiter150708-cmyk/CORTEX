# 11 – Custody, Freigaben und Ideen-Marktplatz

> Diese Datei macht aus CORTEX mehr als eine App: die Grundlage für ein Unternehmen, das menschliches Denken sicher verwahrt, beweisbar datiert und – nur mit Zustimmung – für Forschung und Entwicklung lesbar macht, ohne es je herzugeben. Teil A läuft komplett lokal und wird in Phase 10 gebaut. Teil B braucht Server, Verträge und eine Firma und wird in Phase 11 gebaut, erst nachdem Teil A und der Blindtest (B9) bestanden sind.
>
> Eigene Begriffe (keine fremden übernehmen): **Akte** (eine Person), **Pool** (mehrere zustimmende Akten für einen Zweck), **Open Call** (offene Ausschreibung), **Seat** (Lese-Lizenz), **Probe** (bezahlte, blind bewertete Testlesung), **Vault-Service** (geschützte Leseumgebung), **Gate** (Prüfschleuse), **Receipt** (signierte Quittung), **Steward** (unabhängiger Schlüsselhalter).

---

## Teil A – Lokal: „Custody-ready“ (Phase 10)

### A1. Aufgeteilter Schlüssel (Shamir Secret Sharing)

**Zweck:** Niemand allein kann die Akte öffnen, auch kein Dieb des Macs, und der Mensch verliert sie nie, auch wenn der Mac kaputtgeht.

**Aufbau**
- Der Datenbank-Schlüssel (`DEK`, 256 Bit, siehe `06_siegel_sicherheit.md`) wird mit einem Hauptschlüssel (`KEK`, 256 Bit) verschlüsselt. Nur der KEK wird aufgeteilt.
- Aufteilung mit Shamir Secret Sharing über GF(2^8), bewährte Bibliothek (z. B. `sharks` oder `vsss-rs` in Rust; beim Bau prüfen, keine Eigenimplementierung).
- Standard-Schema **2 von 3**: Share 1 im macOS-Schlüsselbund dieses Macs (Touch-ID-geschützt), Share 2 als **Wiederherstellungs-Kit** (PDF mit QR-Code + 24 Wörtern, zum Ausdrucken), Share 3 bei einer **Vertrauensperson** oder einem **Steward** (Teil B).
- Wählbar: 2 von 3, 3 von 5. Jeder Share trägt Version, Schema, Erzeugungsdatum, Prüfsumme (CRC-32 + 8-stelliger Fingerprint), nie den Inhalt.

**Abläufe**
| Ablauf | Schritte | Ergebnis |
|---|---|---|
| Einrichten | Settings → Security → Key split → Schema wählen → Kit drucken (Pflicht-Bestätigung „Ich habe es ausgedruckt und sicher verwahrt“, dann Test: 3 zufällige Wörter eingeben) → Vertrauensperson einladen (Share als verschlüsselte Datei + separat übermitteltes Passwort, oder QR) | Status „Split 2 of 3 · 3 shares active“ |
| Normaler Start | Share 1 aus Schlüsselbund (Touch ID) + Share 2 ist nicht nötig, weil im Alltag zusätzlich ein **Gerätekey** (Secure Enclave, nicht exportierbar) den KEK direkt entschlüsselt | Kein Mehraufwand im Alltag |
| Neuer Mac | Kit scannen (Share 2) + Vertrauensperson schickt Share 3 → KEK rekonstruiert → neuer Gerätekey | Akte vollständig wiederhergestellt |
| Share widerrufen | Neuer KEK wird erzeugt, DEK neu verpackt, alle Shares neu verteilt, alte Shares werden ungültig (Versionsnummer) | Ledger-Eintrag `op = note`, Inhalt „key reshared v3“ |
| Vertrauensperson verloren | Mit 2 verbleibenden Shares rekonstruieren, neu aufteilen | wie oben |

**Grenzen (ehrlich im UI):** Wer 2 Shares hat, kann die Akte öffnen. Das Kit gehört an einen anderen Ort als der Mac.

### A2. Geschützter Lesebereich (lokale Probe einer fremden Lesung)

**Zweck:** Schon jetzt erleben und testen, wie ein fremder Agent die Akte lesen würde, ohne sie zu bekommen. Gleichzeitig der Prototyp für den Vault-Service (B3).

- **Sandbox-Prozess** `cortex-vault` (eigener Prozess, macOS App Sandbox mit `com.apple.security.network.client = false`, kein Dateizugriff ausser einer read-only Kopie der freigegebenen Teilmenge, Speicherlimit, Zeitlimit).
- Der lesende Agent (lokales Modell oder ein API-Modell über einen **einzigen** erlaubten Kanal, der nur durch das Gate führt) bekommt nur die Tools `search`, `read_passage`, `submit_answer`.
- **Zitatgrenze (Quotation Cap):** pro Seat maximal N Zeichen wörtliches Zitat insgesamt (Standard 600) und maximal 120 Zeichen pro Zitat; Zähler sichtbar.
- **Antwortformat** (fest, alles andere wird verworfen):

```json
{
  "kind": "direction",
  "statement": "Test X in Y before Z.",
  "rationale": "Short reasoning in own words, max 400 chars.",
  "evidence_refs": ["rec_01J...", "rec_01K..."],
  "quotes": [{"record_id": "rec_01J...", "text": "max 120 chars"}],
  "first_seen": "2019-03-08",
  "confidence": 0.62
}
```

- Lokal ist der „fremde Agent“ eine Simulation: Der Mensch wählt einen Zweck („Ideen für Projekt X“), sieht, was herauskäme, und was das Gate blockiert hätte.

### A3. Gate (Prüfschleuse)

Jede Antwort, die einen Lesebereich verlässt, durchläuft in dieser Reihenfolge; scheitert ein Schritt, wird die **ganze** Antwort zurückgehalten und protokolliert:

1. **Schema-Prüfung** gegen das feste Antwortformat (A2).
2. **Zweck-Prüfung**: Antwort passt zum Zweck des Seats (Klassifizierer + Schlüsselwörter der erlaubten Themen aus den Terms, A6).
3. **Terms-Prüfung**: verbotene Themen, verbotene Empfänger, Sperrfristen.
4. **Datenschutz-Prüfung 2** (zweiter, unabhängiger Scanner wie in `06_siegel_sicherheit.md`): Namen, Kontakte, Gesundheitsangaben Dritter, versiegelte Kategorien, Secrets.
5. **Zitat-Prüfung**: jedes Zitat wörtlich im Record vorhanden, Zitatgrenze nicht überschritten, Summe über den ganzen Seat nicht überschritten.
6. **Ähnlichkeits-Prüfung**: `rationale` darf kein verkapptes Langzitat sein (Shingle-Überlappung mit der Akte < 15 %).
7. **Mensch-Freigabe** (lokal und in Phase 11 standardmässig an, abschaltbar pro Seat): Der Mensch sieht die Antwort und gibt sie mit Touch ID frei oder lehnt ab.
8. **Receipt** erzeugen (A4), Ledger-Eintrag.

### A4. Receipts (Quittungen)

Jeder Lese- und Löschvorgang erzeugt eine signierte Quittung.

```json
{
  "receipt_version": 1,
  "receipt_id": "rcp_01J...",
  "type": "read | answer_released | answer_blocked | forget | export | key_reshare",
  "actor": {"kind": "local_agent | mcp_client | seat", "name": "Claude Code", "id": "cli_..."},
  "purpose": "Ideas for project X",
  "scope": {"spaces": ["Business"], "from": "2024-01-01", "to": "2026-12-01"},
  "counts": {"passages_read": 214, "quote_chars": 312, "answers_released": 3, "answers_blocked": 1},
  "answer_hashes": ["sha256:..."],
  "created_at": "2026-12-02T16:58:12Z",
  "ledger_seq": 48211,
  "signature": {"alg": "Ed25519", "key_id": "dev_...", "sig": "base64..."}
}
```

- Signiert mit einem Geräte-Signierschlüssel (Ed25519, privat in der Secure Enclave bzw. im Schlüsselbund).
- Ansicht **Receipts** (unter More): Liste, Filter nach Akteur/Typ, Export als JSON/PDF.
- Für lokale KI-Agenten (MCP) wird pro Sitzung eine zusammengefasste Quittung erzeugt (nicht pro Tool-Aufruf), damit die Liste lesbar bleibt.
- **Lösch-Quittung**: Bei Forget enthält die Quittung Anzahl und Hashes der entfernten Objekte, nie Inhalte.

### A5. Outcomes mit Nachweis

Erweitert `05_gedaechtnis_recall.md` (Directions/Outcomes):
- Outcome-Typen: `confirmed`, `refuted`, `partially`, `inconclusive`, `abandoned`.
- Nachweis-Typen: `publication` (DOI), `preprint` (arXiv-ID), `patent_application` (Nummer), `trial_registration` (z. B. NCT-Nummer), `regulatory_decision`, `product_release` (URL), `internal_report` (Datei-Hash), `self_report`.
- Nachweise werden beim Eintragen geprüft, wo möglich (DOI auflösen, arXiv-ID prüfen) – nur nach ausdrücklichem Ja, weil das Netz nötig ist.
- Jede Outcome ist ein neuer Ledger-Eintrag `op = outcome` mit Verweis auf den Direction-Eintrag; die Direction selbst wird nie geändert.
- Ansicht Directions zeigt pro Idee eine Lebenslinie: Idee (Datum) → Versuche → Outcome (Datum, Nachweis-Symbol).

### A6. Eigene Bedingungen (Terms)

Bevor irgendwer liest, schreibt der Mensch seine Bedingungen. Gespeichert als signiertes, versioniertes Dokument (`terms_versions`), jede Änderung ein Ledger-Eintrag.

| Feld | Bedeutung | Beispiel |
|---|---|---|
| `allowed_topics` | Themen, für die gelesen werden darf | „materials science“, „drug repurposing“ |
| `forbidden_topics` | nie | „military“, „surveillance“ |
| `forbidden_readers` | Organisationen/Kategorien, die nie lesen dürfen | „current employer“, „tobacco industry“ |
| `power_relation_block` | Personen/Organisationen mit Macht über den Menschen, gesperrt bis 2 Jahre nach Ende | Arbeitgeber, Hochschule, Betreuer |
| `earliest_licensing` | frühestes Datum für Lizenzen | 2027-06-01 |
| `embargo_days` | Einträge jünger als X Tage sind nie lesbar | 365 |
| `spaces_scope` | welche Spaces überhaupt | Business, Writing |
| `human_release_required` | jede Antwort braucht Touch-ID-Freigabe | true |
| `quote_cap_chars` | Zitatgrenze pro Seat | 600 |
| `royalty_beneficiaries` | wer Erträge bekommt (A8, B6) | 70 % ich, 30 % Stiftung X |
| `training_consent` | eigenes Modell im Vault trainieren erlaubt | false (Standard) |
| `research_consent` | Forschung über Denkprozesse erlaubt | false (Standard), pro Studie separat |

Ein Assistent hilft beim Ausfüllen mit Klartext-Erklärung pro Feld; Standardwerte sind die restriktivsten.

### A7. Prüfprotokoll für Aussenstehende

- `audit_log`: nur anhängbar, jede Zeile = ein Receipt-Hash + Zeit + Typ, Hash-Kette wie das Ledger.
- Export „Audit bundle“: nur Hashes, Typen, Zeiten, Zählwerte – kein Inhalt. Ein Prüfer kann damit nachweisen, dass Lesungen nur im erlaubten Rahmen stattfanden (Abgleich mit Receipts, die der Lesende vorlegt).
- `cortex-verify audit <bundle>` prüft die Kette.

### A8. Erbe und Vermächtnis

- **Legacy-Einstellungen:** Erben bzw. Stiftung (Name, Kontakt), Anteile, ob Erben die Akte **zurückziehen** dürfen (Standard: nein, nur weiterführen oder öffnen), ob die Akte nach dem Tod für Forschung freigegeben wird, Sperrfrist (z. B. 25 Jahre).
- **Totmannschalter:** Wenn der Mensch X Monate (Standard 12, wählbar 3–36) keine App-Öffnung mit Touch ID hatte: 3 Erinnerungen im Abstand von je 30 Tagen (Mitteilung + E-Mail, falls hinterlegt), dann wird ein **Legacy-Paket** an die Erben freigegeben: deren Share (A1) wird nutzbar (Zeitschloss), plus ein Brief des Menschen (optional, vorher geschrieben).
- Technisch lokal: Der Erben-Share liegt verschlüsselt beim Steward oder der Vertrauensperson mit einer Freigabebedingung; ohne Teil B ist das eine Anleitung + Vertrauensperson, mit Teil B übernimmt der Steward-Dienst das Zeitschloss.
- Juristische Wirksamkeit (Testament, Erbrecht CH/EU) ist **nicht** Sache der App: im UI klar sagen, dass ein Testament mit Verweis auf die Akte nötig ist; Vorlage-Text zur Besprechung mit Notar/Anwalt mitliefern.

### A9. Lokaler Blindtest (persönlicher Wert-Beweis)

Vorstufe von B9, nur für den Menschen selbst:
1. Der Mensch nennt eine Frage, für die er gute Ideen braucht.
2. CORTEX erzeugt Ideen aus vier Quellen: (a) aus der eigenen Akte, (b) nur aus öffentlichem Web-Wissen, (c) von einem Modell ohne Akte, (d) aus den eigenen veröffentlichten Texten (falls vorhanden).
3. Alle Ideen in dieselbe Form gebracht, Quelle verborgen, gemischt.
4. Der Mensch (oder eine Person seines Vertrauens) bewertet blind nach Neuheit, Machbarkeit, Nützlichkeit (1–5).
5. Auflösung: welche Quelle gewinnt. Ergebnis als Eintrag gespeichert. Über viele Runden entsteht eine persönliche Statistik.

---

## Teil B – Plattform: Ideen-Marktplatz (Phase 11)

> Ziel: Forschungslabore, Firmen und Stiftungen können – nur mit Zustimmung – in Akten nach Ideen suchen lassen, ohne die Akten zu bekommen. Wenn eine Idee sich bewahrheitet, wird der Mensch bezahlt. Das ist das Geschäftsmodell, das CORTEX vom Werkzeug zur Firma macht.

### B1. Rollen

| Rolle | Wer | Darf |
|---|---|---|
| Originator | Mensch mit Akte | Terms festlegen, Seats annehmen/ablehnen, Antworten freigeben, Erträge erhalten |
| Licensee | Labor, Firma, Uni | Seats kaufen, Proben bestellen, Open Calls ausschreiben, Outcomes melden |
| Sponsor | Organisation mit einem Problem | Open Call finanzieren |
| Steward | unabhängige Stelle (Treuhänder, Notar, Stiftung) | einen Schlüssel-Share halten, Zeitschlösser ausführen |
| Auditor | unabhängige Prüfstelle | Audit-Bundles und Plattform-Logs prüfen, nie Inhalte |
| CORTEX (Firma) | Betreiber | Plattform betreiben, hält höchstens einen Share, nie genug zum Öffnen |

### B2. Produkte

| Produkt | Was | Bezahlung |
|---|---|---|
| **Seat** | Lese-Lizenz auf **eine** Akte oder **einen** Pool für **einen** Zweck, befristet (Standard 30 Tage) | Vorauszahlung + Meilensteine + Royalty |
| **Pool** | mehrere zustimmende Akten, zum Zeitpunkt der Ankündigung eingefroren (nur Einträge mit `sealed_at` vor Ankündigung zählen) | wie Seat, Erträge anteilig nach Beitrag |
| **Open Call** | Sponsor nennt ein testbares Problem; jeder darf mit einer datierten Idee antworten; Antworten werden anonymisiert und blind bewertet; Datum entscheidet bei gleichen Ideen | Preisgeld/Meilenstein an Autor der bestätigten Idee |
| **Probe** | bezahlte Testlesung vor einem Seat, Ergebnisse blind bewertet gegen billigere Quellen | Festpreis |

### B3. Vault-Service (Lesen in geschützter Umgebung)

**Grundsatz:** Die Akte verlässt nie die geschützte Umgebung. Gelesen wird nur in einer **Confidential-Computing-Umgebung mit Attestierung** (z. B. AWS Nitro Enclaves, Azure Confidential VMs mit AMD SEV-SNP oder Intel TDX; beim Bau Anbieter wählen und gegen aktuelle Doku prüfen).

Ablauf einer Lesung:
1. Licensee kauft Seat, Zweck und Erfolgskriterium werden **vorher** festgeschrieben (B5).
2. Originator sieht Anfrage in der App (Zweck, Licensee, Dauer, Preis, Zitatgrenze) und nimmt mit Touch ID an oder lehnt ab. Terms-Prüfung automatisch vorher.
3. Die App lädt die **freigegebene Teilmenge** (nur erlaubte Spaces/Zeiträume, ohne versiegelte Kategorien, nach Redaction) verschlüsselt hoch, verschlüsselt mit einem Schlüssel, den nur die attestierte Enclave öffnen kann (Remote Attestation: App prüft den Messwert/Hash des Enclave-Images gegen die veröffentlichte, reproduzierbar gebaute Version, bevor sie den Schlüssel freigibt).
4. Der Agent des Licensee läuft **in** der Enclave, ohne Netz, nur mit `search`, `read_passage`, `submit_answer`.
5. Jede Antwort durchläuft das Gate (A3) in der Enclave; bei `human_release_required` geht sie zur Freigabe an die App des Originators.
6. Freigegebene Antworten gehen an den Licensee, Receipts an beide, Audit-Log beim Auditor.
7. Seat-Ende: Enclave-Speicher wird verworfen; Lösch-Receipt.

**Schlüssel:** Der Upload-Schlüssel ist 2-von-3 geteilt zwischen Originator-Gerät, Steward und Enclave-Schlüsseldienst; CORTEX allein kann nichts öffnen.

### B4. Plattform-Architektur

| Dienst | Aufgabe | Technik (Vorschlag) |
|---|---|---|
| `api` | Konten (Licensees, Sponsoren), Seats, Calls, Zahlungen | Rust (axum) oder TypeScript, Postgres |
| `vault-runner` | startet attestierte Enclaves pro Seat | Nitro Enclaves / Confidential VMs, reproduzierbare Images |
| `gate` | Prüfschleuse in der Enclave | gleiche Codebasis wie lokal (A3) |
| `steward-bridge` | Kommunikation mit Stewards, Zeitschlösser | signierte Nachrichten, HSM beim Steward |
| `ledger-anchor` | Plattform-Ereignisse in Hash-Kette + OpenTimestamps/RFC 3161 | wie lokal |
| `payouts` | Auszahlungen | Zahlungsanbieter mit Marktplatz-Funktion (z. B. Stripe Connect), KYC beim Anbieter |
| `auditor-portal` | Zugang für Prüfer, nur Hashes/Zähler | read-only |
| `console` | Web-Oberfläche für Licensees/Sponsoren im CORTEX-Look | React, gleiches Design-System wie `08_design_bildschirme.md` |
| `headless` | Licensees verbinden Agenten per API/MCP/CLI ohne Oberfläche | MCP-Server + REST, siehe `07_mcp_cli_proxy_technik.md` |

Die Desktop-App spricht nur über ein eigenes, abschaltbares Modul „Marketplace“ mit der Plattform (Route in „What can leave this Mac“, standardmässig aus).

### B5. Wann gilt eine Idee als bestätigt?

- Vor Seat-Beginn wird ein **Erfolgskriterium** festgeschrieben: was getestet wird, welche Messgrösse, welcher Schwellwert, welches externe Dokument als Nachweis gilt (Veröffentlichung, Patentanmeldung, Studienregistrierung, Behördenentscheid, Produkt).
- Licensee muss **alle** Outcomes melden, auch Fehlschläge (vertraglich, mit Frist). Fehlende Meldungen sperren neue Seats.
- Gleiche Idee von mehreren Menschen: Das früheste `sealed_at` (verified) gewinnt; bei weniger als 24 h Abstand wird geteilt.

### B6. Geld

**Flüsse:** Seat-Gebühr (Vorauszahlung) → Anteil an Originator(s) sofort; Meilensteine bei Fortschritt; Royalty auf Erträge aus der bestätigten Idee.

**Aufteilung (Startwerte, mit ersten Kunden verhandeln, nie unter Kosten):**
| Posten | Originator | Plattform | Steward/Auditor |
|---|---|---|---|
| Seat-Gebühr | 50 % | 45 % | 5 % (Auditor nie aus Lizenzen bezahlt → aus Plattform-Anteil separat) |
| Meilenstein | 70 % | 30 % | – |
| Royalty | 80 % | 20 % | – |

Pool: Originator-Anteil verteilt nach Beitrag (Anzahl Belege der freigegebenen Antworten, die aus der jeweiligen Akte stammen, gewichtet nach Zitat-/Beleg-Anteil).

**Ledger der Erträge** (`royalty_ledger`): jede Gutschrift/Auszahlung als datierter, signierter Eintrag; Begünstigte laut Terms (A6) inkl. Spenden an Stiftungen; Auszahlung ab Mindestbetrag; Steuerbelege exportierbar. Rechte an künftigen Zahlungen dürfen nie verkauft werden.

### B7. Recht und Vertrauen (vor dem ersten echten Datensatz)

- **Charter** (öffentlich): Akten werden nie besessen, kopiert, verkauft oder von Dritten zum Training genutzt; Maschinenworte markiert; Zugang nur per Lizenz; externer Audit vor der ersten Lizenz; Blindtest vor jedem Preis.
- **Verträge**: Originator-Vereinbarung, Licensee-Vertrag (Zweckbindung, Outcome-Meldepflicht, Training verboten, Strafe bei Verstoss), Steward-Vertrag, Auditor-Vertrag. Entwürfe als Vorlage, **Prüfung durch Anwälte zwingend** (CH: nDSG, OR; EU: DSGVO, AI Act Art. 50/53 Kennzeichnung; USA je nach Licensee).
- **Kryptografie-Review** durch unabhängige Fachleute vor dem ersten echten Datensatz.
- **Datenschutz**: Rechtsgrundlage Einwilligung, jederzeit widerrufbar für künftige Seats, Auskunft/Löschung, Auftragsverarbeitung mit Confidential-Computing-Anbieter, Datenschutz-Folgenabschätzung.
- **Ethik**: Forschung über Akten (B8) nur mit Einzelzustimmung und Ethikkommission.

### B8. Forschungsprogramm (eigene Abteilung)

- Studien nur mit separater Zustimmung pro Studie, Methode wird **vorher** veröffentlicht, alle Ergebnisse danach, auch Fehlschläge.
- Erste Studien: (1) Blindtest B9; (2) Rückblick: Wie oft kam ein Fachgebiet später dort an, wohin ein datierter Eintrag zeigte, und wie viel später; (3) Wie entstehen, teilen und sterben Ideen in einem Feld, gelesen bevor jemand wusste, welche sich bewahrheiten.
- Namen verlassen nie die geschützte Umgebung; Teilnehmende werden an Erträgen beteiligt.

### B9. Der Beweis-Test (vor jedem Preis)

- Vorher versiegelt: Fragen, Bewertungsregeln, Gewinnkriterium, Reihenfolge der Vergleiche.
- Quellen pro Person: (1) datierte Akte, (2) eigene Veröffentlichungen, (3) einfach fragen, (4) Fachliteratur, (5) Ideen-generierende Modelle.
- Alle Ideen in dieselbe Form, Quelle verborgen, blinde Jury aus Fachleuten.
- Zusätzlich: Wird die Idee später von anderen bestätigt (externe Arbeiten)?
- Gewinn = Akte schlägt die Rivalen in fester Reihenfolge über einer vorher festgelegten Marge. Ergebnis wird **immer** veröffentlicht, auch eine Niederlage.

### B10. Go-to-Market (Reihenfolge)

1. **App gratis, lokal, ohne Konto** (Phasen 1–10) → Nutzerbasis von Menschen, die täglich mit KI denken.
2. **Warteliste + Community** (Discord, Demo-Filme im Referenz-Stil, TikTok/Instagram/YouTube Shorts).
3. **Forschende zuerst**: Akten von Menschen, die täglich mit KI forschen, sind am wertvollsten.
4. **Blindtest B9** mit 20–50 Freiwilligen, Ergebnis veröffentlichen.
5. **Erste Open Calls** mit Stiftungen (niedrige Hürde, kein Zugriff auf Akten nötig, nur Antworten).
6. **Erste Seats** mit 1–3 Laboren, Probe vorher.
7. **Pools** sobald genug Akten zugestimmt haben.

**Kennzahlen:** aktive Akten, verifizierte Einträge pro Tag, Anteil Nutzer mit Zeitstempel an, verbundene KI-Agenten, vermiedene Fehler (Lesson-Replay), Blindtest-Gewinnrate, bestätigte Ideen, ausbezahlte Beträge an Menschen.

---

## Schema-Ergänzungen

```sql
-- Teil A
CREATE TABLE key_split (
  version INTEGER PRIMARY KEY,
  scheme TEXT NOT NULL CHECK (scheme IN ('2of3','3of5')),
  created_at TEXT NOT NULL,
  revoked_at TEXT
);
CREATE TABLE key_shares (
  id TEXT PRIMARY KEY,
  split_version INTEGER NOT NULL REFERENCES key_split(version),
  holder_kind TEXT NOT NULL CHECK (holder_kind IN ('keychain','kit','trusted_person','steward','heir')),
  holder_label TEXT NOT NULL,
  fingerprint TEXT NOT NULL,
  created_at TEXT NOT NULL,
  revoked_at TEXT
);
CREATE TABLE terms_versions (
  version INTEGER PRIMARY KEY,
  terms_json TEXT NOT NULL,
  signature TEXT NOT NULL,
  created_at TEXT NOT NULL,
  ledger_seq INTEGER NOT NULL
);
CREATE TABLE receipts (
  id TEXT PRIMARY KEY,
  type TEXT NOT NULL,
  actor_kind TEXT NOT NULL,
  actor_name TEXT NOT NULL,
  purpose TEXT,
  body_json TEXT NOT NULL,
  signature TEXT NOT NULL,
  created_at TEXT NOT NULL,
  ledger_seq INTEGER
);
CREATE TABLE audit_log (
  seq INTEGER PRIMARY KEY,
  receipt_id TEXT NOT NULL REFERENCES receipts(id),
  type TEXT NOT NULL,
  created_at TEXT NOT NULL,
  prev_hash TEXT NOT NULL,
  entry_hash TEXT NOT NULL
);
CREATE TABLE gate_decisions (
  id TEXT PRIMARY KEY,
  seat_id TEXT,
  answer_hash TEXT NOT NULL,
  step_failed TEXT,
  released INTEGER NOT NULL CHECK (released IN (0,1)),
  human_released_at TEXT,
  created_at TEXT NOT NULL
);
CREATE TABLE outcome_evidence (
  id TEXT PRIMARY KEY,
  outcome_seq INTEGER NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('publication','preprint','patent_application','trial_registration','regulatory_decision','product_release','internal_report','self_report')),
  reference TEXT NOT NULL,
  verified_at TEXT
);
CREATE TABLE legacy_settings (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  inactivity_months INTEGER NOT NULL DEFAULT 12 CHECK (inactivity_months BETWEEN 3 AND 36),
  heirs_json TEXT NOT NULL DEFAULT '[]',
  heirs_may_withdraw INTEGER NOT NULL DEFAULT 0,
  research_after_death INTEGER NOT NULL DEFAULT 0,
  embargo_years INTEGER NOT NULL DEFAULT 25,
  letter_ref TEXT,
  last_alive_at TEXT NOT NULL
);
CREATE TABLE blind_tests (
  id TEXT PRIMARY KEY,
  question TEXT NOT NULL,
  sealed_rules_hash TEXT NOT NULL,
  created_at TEXT NOT NULL,
  resolved_at TEXT,
  result_json TEXT
);
CREATE TABLE blind_test_items (
  id TEXT PRIMARY KEY,
  test_id TEXT NOT NULL REFERENCES blind_tests(id),
  source TEXT NOT NULL CHECK (source IN ('record','web','model','own_publications')),
  text TEXT NOT NULL,
  score_novelty INTEGER, score_feasibility INTEGER, score_usefulness INTEGER
);
-- Teil B (lokale Spiegel der Plattform-Objekte)
CREATE TABLE seats (
  id TEXT PRIMARY KEY,
  kind TEXT NOT NULL CHECK (kind IN ('seat','probe','pool','open_call')),
  licensee TEXT NOT NULL,
  purpose TEXT NOT NULL,
  success_criterion TEXT NOT NULL,
  status TEXT NOT NULL CHECK (status IN ('requested','accepted','declined','running','ended','revoked')),
  quote_cap_chars INTEGER NOT NULL DEFAULT 600,
  starts_at TEXT, ends_at TEXT,
  created_at TEXT NOT NULL
);
CREATE TABLE royalty_ledger (
  seq INTEGER PRIMARY KEY,
  seat_id TEXT REFERENCES seats(id),
  kind TEXT NOT NULL CHECK (kind IN ('fee_share','milestone','royalty','payout','donation')),
  amount_minor INTEGER NOT NULL,
  currency TEXT NOT NULL,
  beneficiary TEXT NOT NULL,
  created_at TEXT NOT NULL,
  prev_hash TEXT NOT NULL,
  entry_hash TEXT NOT NULL,
  signature TEXT NOT NULL
);
```

---

## Tests & Abnahme

**Teil A**
1. Key split 2 von 3 einrichten → 3 Shares mit gleicher `split_version`, Fingerprints unterschiedlich.
2. Rekonstruktion mit Share 2 + 3 auf leerem Testkonto → Akte öffnet, Verify grün.
3. Rekonstruktion mit nur einem Share → klare Fehlermeldung, kein Teilwissen über den KEK ableitbar (Test mit Bibliotheks-Testvektoren).
4. Share widerrufen → alter Share scheitert bei Rekonstruktion („share version outdated“).
5. Kit-Bestätigung: falsche Prüfwörter → Einrichtung nicht abgeschlossen.
6. Sandbox `cortex-vault` versucht Netzverbindung → blockiert, Fehler geloggt, Antwort verworfen.
7. Sandbox versucht Datei ausserhalb der Kopie zu lesen → blockiert.
8. Antwort mit zusätzlichem Feld → Gate Schritt 1 lehnt ab, Receipt `answer_blocked`.
9. Antwort zu verbotenem Thema → Schritt 3 lehnt ab.
10. Antwort mit Telefonnummer einer Drittperson → Schritt 4 lehnt ab.
11. Zitat, das nicht wörtlich im Record steht → Schritt 5 lehnt ab.
12. Summe der Zitate über Grenze → Schritt 5 lehnt ab, Zähler zeigt Grenze.
13. `rationale` mit 40 % Shingle-Überlappung → Schritt 6 lehnt ab.
14. Human release abgelehnt → nichts verlässt, Receipt `answer_blocked` mit `step_failed = human`.
15. Jede Lesung erzeugt Receipt mit gültiger Ed25519-Signatur.
16. Ein Byte im Receipt geändert → Signaturprüfung rot.
17. Audit-Kette: Zeile entfernt → `cortex-verify audit` rot.
18. Audit-Bundle enthält keine Klartext-Inhalte (Scan auf Wörter der Akte → 0 Treffer).
19. Forget erzeugt Lösch-Receipt mit Anzahl und Hashes, ohne Inhalte.
20. Outcome mit DOI → nach Ja wird DOI aufgelöst, `verified_at` gesetzt.
21. Outcome ändert die Direction nicht (Hash des Direction-Eintrags unverändert).
22. Terms-Änderung → neue Version, Ledger-Eintrag, alte Version weiterhin lesbar.
23. Standard-Terms sind die restriktivsten (alle Consents false, human release true).
24. `power_relation_block` sperrt Licensee mit passendem Namen bis Enddatum + 2 Jahre.
25. Embargo: Eintrag jünger als `embargo_days` erscheint in keiner Lesung.
26. Totmannschalter mit Testuhr: nach Ablauf 3 Erinnerungen im 30-Tage-Abstand, dann Legacy-Freigabe.
27. Öffnen mit Touch ID setzt `last_alive_at` zurück, laufende Erinnerungen werden gestoppt.
28. `heirs_may_withdraw = 0` → Erben-Konto hat keinen Rückzugs-Befehl.
29. Lokaler Blindtest mischt Quellen, Quelle erst nach Bewertung sichtbar.
30. Blindtest-Regeln werden vor der Bewertung versiegelt (Hash im Ledger vor erstem Score).

**Teil B**
31. Seat ohne Erfolgskriterium kann nicht gestartet werden.
32. Originator lehnt Seat ab → keine Daten verlassen das Gerät (Netzwerk-Mitschnitt leer bis auf Ablehnung).
33. Upload nur nach erfolgreicher Attestierung; manipuliertes Enclave-Image → Schlüssel wird nicht freigegeben.
34. Hochgeladene Teilmenge enthält keine Einträge aus versiegelten Kategorien oder ausserhalb `spaces_scope`.
35. Pool: Eintrag mit `sealed_at` nach Ankündigung wird nicht berücksichtigt.
36. Open Call: zwei gleiche Ideen, Abstand > 24 h → frühere gewinnt; < 24 h → geteilt.
37. Licensee meldet Outcome nicht innerhalb der Frist → neue Seats gesperrt.
38. Royalty-Verteilung im Pool entspricht Beleg-Anteilen (Rechenbeispiel mit 3 Akten).
39. Royalty-Ledger: Eintrag entfernt → Kette rot.
40. Auditor-Portal liefert nur Hashes/Zähler (Schema-Test).
41. Seat-Ende → Enclave verworfen, Lösch-Receipt bei beiden Parteien.
42. Plattform-Modul „Marketplace“ ist standardmässig aus; ohne Einschalten keine Verbindung zur Plattform.
43. Beweis-Test: Regeln vor dem Öffnen einer Akte versiegelt; Veröffentlichung erfolgt auch bei Niederlage (Prozess-Test mit Probe-Daten).
