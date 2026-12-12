# CORTEX

*Deine private Akte, versiegelt im Moment des Schreibens.* — [English](README.md)

CORTEX ist eine lokale Schicht zwischen dir und jeder KI, mit der du arbeitest. Es nimmt auf, was
gesagt und geschrieben wurde (KI-Gespräche, Notizen, Dateien), **versiegelt** jeden Eintrag im
Moment des Schreibens und gibt ihn zweifach zurück:

- **als Gedächtnis für deine KI** – Lessons, Fakten, Vorlieben, Entscheidungen und Sackgassen
  erreichen Claude Code und andere Agenten, bevor sie antworten (MCP-Server, Hooks, Recall). Ein
  einmal korrigierter Fehler passiert nicht wieder.
- **als datierte Akte für dich** – jeder Eintrag liegt in einer Hash-Kette, jeder Tag wird zu einem
  Block versiegelt und von öffentlichen Zeitstempeldiensten gestempelt. Jeden Eintrag kannst du
  einer fremden Person mit einer kleinen Beweisdatei belegen, die ohne CORTEX prüfbar ist.

Alles bleibt auf deinem Mac. Die Akte ist verschlüsselt (SQLCipher, Schlüssel im Schlüsselbund),
der Dienst hört nur auf `127.0.0.1`, und nichts verlässt den Mac, solange du es nicht unter
**Settings → What can leave this Mac** einschaltest.

## Installieren

`CORTEX_<version>_aarch64.dmg` laden, öffnen, CORTEX in „Programme“ ziehen, starten. Solange die App
nicht von Apple notarisiert ist, fragt macOS einmal nach: siehe **[docs/INSTALL.md](docs/INSTALL.md)**
(„Trotzdem öffnen“). Der erste Start richtet den Hintergrunddienst und eine leere Akte ein, dann
folgen Startfilm, Anmeldung und ein kurzes Onboarding (Quellen, KI-Modus, Start).

**Die `.dmg`, die Tester heute bekommen, ist der unsignierte Test-Build** (Settings → About sagt es).
Er funktioniert vollständig; dein Passwort bei der ersten Anmeldung bindet diese Kopie der App an
deine Akte. Was er weniger schützt als der signierte Build, steht in
[docs/INSTALL.md](docs/INSTALL.md) („Was der unsignierte Test-Build weniger schützt“) und in
[docs/SECURITY.md](docs/SECURITY.md).

Voraussetzungen: ein Mac mit Apple Silicon (M1 oder neuer), macOS 13 Ventura oder neuer.

### Windows

`CORTEX_<version>_x64-setup.exe` laden und starten. Es installiert nur für deinen Windows-Benutzer
(ohne Administrator) und bringt die WebView2-Laufzeit mit, falls Windows sie noch nicht hat. Solange
das Installationsprogramm nicht signiert ist, fragt Windows SmartScreen einmal nach: siehe
**[docs/INSTALL.md](docs/INSTALL.md)** („Weitere Informationen → Trotzdem ausführen“).

Voraussetzungen: Windows 10 oder 11, 64 Bit (x64). Unter Windows liegt die Akte in
`%APPDATA%\CORTEX`, nur dein Windows-Benutzer kann sie öffnen, und ihren Schlüssel verwahrt die
Windows-Anmeldeinformationsverwaltung. Angemeldet wird mit deinem CORTEX-Passwort (kein Touch ID;
Windows Hello ist in dieser Version nicht dabei). Das Symbol im Infobereich ersetzt das Symbol in der
Menüleiste. Die eingebaute KI wird unter Windows noch nicht angeboten. Was anders ist als auf dem Mac
und was fehlt, steht in [docs/reviews/phase7_w.md](docs/reviews/phase7_w.md).

## Kommandozeile

Die App legt den Befehl `cortex` an (Spec 07 §4). Einige Befehle:

| Befehl | Tut |
|---|---|
| `cortex status` | Dienst, Zahlen, Ledger-Kopf, letzter Block |
| `cortex add "Text"` | neuer Eintrag, sofort versiegelt |
| `cortex recall <Aufgabe>` | das Gedächtnis, das deine KI für eine Aufgabe bekommt |
| `cortex verify` | prüft die ganze Kette, Tag für Tag |
| `cortex prove <seq>` | Beweisdatei für einen Eintrag (`cortex-verify` prüft sie überall) |
| `cortex export --format zip` | das Bewahrungspaket: alles in offenen Formaten, ohne CORTEX prüfbar |
| `cortex backup --to /Volumes/Platte` | verschlüsselte Sicherung (Passphrase) |
| `cortex restore <Datei> --home <Ordner>` | Sicherung in einen leeren Ordner zurückholen |
| `cortex doctor [--fix]` | prüft die Installation und repariert, was ohne Rückfrage geht |
| `cortex logs` | Logzeilen (nie Inhalte) |

## Deine Daten ausserhalb von CORTEX

`cortex export --format zip` schreibt ein BagIt-Paket: Einträge als JSON Lines, Notizen als
Markdown, das ganze Ledger mit jedem versiegelten Eintrag und Tagesblock, die öffentlichen
Zeitstempel, eine README auf Englisch und Deutsch und ein Prüfprogramm in reinem Python 3:

```sh
python3 data/verify/verify_archive.py      # im entpackten Paket
```

Es rechnet jeden Hash nach und meldet OK/FAIL je Prüfung – auch in fünfzig Jahren auf einem
Rechner, der CORTEX nie gesehen hat.

## Selbst bauen

```sh
scripts/gate.sh                 # Qualitäts-Gate: fmt, clippy, Tests, Web-Prüfungen
scripts/bundle.sh aarch64       # CORTEX.app + ad-hoc signierte .dmg (arm64) in target/aarch64-apple-darwin/release/bundle
scripts/ship_check.sh           # Export, Backup, Restore, Doctor auf einer Wegwerf-Akte
scripts/release.sh --check      # was ein signiertes, notarisiertes Release noch braucht
```

Windows (x64): `scripts/build-sidecars-windows.sh`, dann in `app/` `npx tauri build --bundles nsis
--config src-tauri/tauri.win-bundle.conf.json` auf einem Windows-Rechner mit den C++-Werkzeugen von
Visual Studio und Strawberry Perl; `.github/workflows/windows.yml` tut genau das, testet und prüft das
Installationsprogramm im Rauchtest.

Werkzeuge: Rust (stable, siehe `rust-toolchain.toml`), Node 22. Die Spezifikation liegt in `spec/`,
Entscheidungen in `docs/DECISIONS.md`, der Stand in `docs/PROGRESS.md`, Releases in `docs/RELEASE.md`.

## Datenschutz

Keine Telemetrie, kein Konto. Logs enthalten nie, was du geschrieben hast (Felder wie `text`,
`prompt`, `query` werden durch Länge und Hash ersetzt). Absturzberichte bleiben in
`~/Library/Logs/CORTEX/` und werden nie gesendet. CORTEX verkauft nichts und sendet nichts zum
Trainieren.
