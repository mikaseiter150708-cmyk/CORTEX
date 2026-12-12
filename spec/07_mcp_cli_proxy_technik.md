# 07 – MCP-Server, Hooks, Kommandozeile, Memory-Proxy, lokale API, Technik-Stack

> Teil der CORTEX-Bauspezifikation. Grundlage und verbindlich: `CORTEX_Prompt.md` §7, §7.0, §7.1, §8, §14.
> Nachbardateien (nur verweisen, nicht doppeln): `01_vision_prinzipien.md`, `02_superset_funktionen.md`,
> `03_datenmodell.md`, `04_import.md`, `05_gedaechtnis_recall.md`, `06_siegel_sicherheit.md`,
> `08_design_bildschirme.md`, `09_visualisierung_animation.md`.
>
> Markierung **[prüfen]** = beim Bau gegen die dann aktuelle offizielle Doku prüfen (MCP-Spezifikation,
> Claude-Code-Doku, Client-Config-Formate, Apple-Tools). Alles ohne diese Markierung ist verbindlich.

---

## 0. Geltungsbereich und Grundsätze

Diese Datei beschreibt alle **Türen** in CORTEX, durch die ein anderes Programm hineinkommt, und die
Technik, mit der die App gebaut, signiert, ausgeliefert und aktualisiert wird:

| Tür | Wer benutzt sie | Abschnitt |
|---|---|---|
| MCP (stdio + Streamable HTTP) | Claude Code, Claude Desktop, Codex, Gemini CLI, Antigravity, Cursor, Windsurf, VS Code, beliebige MCP-Clients | §2 |
| Claude-Code-Hooks | Claude Code (automatisches Erinnern ohne Tool-Aufruf) | §3 |
| `cortex`-Kommandozeile | Mensch im Terminal, Skripte, Agenten mit Shell | §4 |
| Hintergrund-Dienst + IPC | App, CLI, MCP-Brücke, Hooks, Proxy | §1, §5 |
| Memory-Proxy | jede App mit änderbarer Base-URL (Anthropic Messages, OpenAI Chat Completions) | §6 |
| Lokale REST-API | App-Oberfläche, Browser-Erweiterung, eigene Skripte | §7 |
| Technik-Stack, Build, Auslieferung | Bau | §8 |

Grundsätze, die für jede Tür gelten (aus §1 der Grundlage abgeleitet):

1. **Ein Werkzeug, vier Türen.** Jede Fähigkeit existiert genau einmal als Eintrag in der
   `ToolRegistry` (Crate `cortex-tools`, §8.3). MCP-Tool, REST-Endpunkt `POST /api/tools/{name}`,
   CLI-Befehl und Talk-to-it-Befehl der eigenen KI rufen denselben Handler mit demselben
   JSON-Input auf. Es gibt keine Fähigkeit, die nur eine Tür hat („Headless first“, §1.11).
2. **Nur 127.0.0.1.** Kein Socket hört je auf `0.0.0.0` oder `::`. Der Bind auf eine andere Adresse
   ist im Code nicht konfigurierbar (Konstante, Test 1 in „Tests & Abnahme“).
3. **Jeder Weg nach draussen ist aus**, bis der Mensch ihn einschaltet (§12 der Grundlage). Der
   MCP-Server ist ein Weg nach draussen, weil das, was ein Agent liest, an dessen Cloud-Anbieter geht.
   Darum: Freigabe pro Agent per Touch ID (§2.3) vor dem ersten Lesen.
4. **Maschine bleibt Maschine.** Jeder Schreibzugriff über MCP, API, Proxy oder Hook erzeugt Records
   mit `author = machine` und dem Namen des Clients. Kein Parameter irgendeiner Tür kann
   `author = human` setzen. Einzige Ausnahme: die eigene Oberfläche und die CLI, wenn sie im
   Terminal des Menschen interaktiv läuft (TTY + gleiche Benutzer-ID, §4.1), schreiben als `human`.
5. **Fail-open für Hilfen, fail-closed für Daten.** Ist CORTEX langsam oder kaputt, läuft die KI
   ohne Gedächtnis weiter (Hooks, Proxy). Ist eine Berechtigung unklar, geht **nichts** hinaus.
6. **Schnell.** Recall < 300 ms (p95) über jede Tür, Hook-Gesamtlaufzeit < 300 ms (p95),
   Proxy-Zusatzlatenz bis zum ersten weitergeleiteten Byte < 350 ms (p95).

### 0.1 Konventionen

- **Objekt-Referenzen (`ObjectRef`)** sind Strings `<präfix>_<id>`. Präfixe:
  `rec` Record, `conv` Conversation, `src` Source, `note` Note, `les` Lesson, `pref` Preference,
  `dec` Decision, `dir` Direction, `dead` Dead End, `ent` Entity, `fact` Fact, `proj` Project,
  `space` Space, `folder` Ordner, `schema` Tagging-Schema, `run` Schema-Lauf, `job` Job,
  `recall` Recall-Log-Eintrag, `seq` Ledger-Eintrag (Sequenznummer), `blk` Block, `act` Undo-Aktion.
  Regex: `^(rec|conv|src|note|les|pref|dec|dir|dead|ent|fact|proj|space|folder|schema|run|job|recall|seq|blk|act)_[0-9]+$`.
  Interne Tabellen behalten ganzzahlige IDs (`03_datenmodell.md`); das Präfix existiert nur an den
  Türen. Tools akzeptieren zusätzlich eine nackte Zahl, wenn der Typ eindeutig ist (z. B. `prove`
  nimmt `seq_812` oder `812`).
- **Zeit**: RFC 3339 mit Offset (`2026-12-02T19:04:11+01:00`) in jeder Ausgabe. Eingaben akzeptieren
  zusätzlich Datum (`2026-03-01`), Monat (`2026-03`) und natürliche Ausdrücke
  (`"last spring"`, `"October"`, `"yesterday"`); diese werden mit der Zeitzone des Macs aufgelöst
  und in der Antwort als `resolved_period` zurückgemeldet.
- **Authorship in Ausgaben**: Jede Passage aus der Akte trägt `author` (`human|machine|quoted|system`)
  und, bei Maschinen-Passagen, `reaction` (`kept|rejected|revised|followed|null`). In Text-Ausgaben
  wird das als Präfix `[you]`, `[ai:<model>]`, `[quoted]` geschrieben (Grundlage §7: „immer mit
  getrennten Worten von Mensch und Maschine“).
- **Siegelstatus** in Ausgaben: `seal: "verified" | "claimed" | "stamped" | "pending"` plus
  `sealed_at`, `claimed_at` (Bedeutung in `06_siegel_sicherheit.md`).
- **Token-Zählung**: Budgets werden mit dem `o200k_base`-Tokenizer von `tiktoken-rs` gezählt (gute
  Näherung für alle grossen Modelle, ±10 %); 5 % Sicherheitsabstand werden immer freigelassen.
- **Sprache**: Alle Tool-Beschreibungen, Fehlermeldungen und Ausgaben auf Englisch (internationales
  Produkt, Grundlage §0). Diese Spezifikation erklärt sie auf Deutsch.

### 0.2 Einheitliches Fehlerformat

Alle Türen benutzen dieselben Fehlercodes. MCP liefert sie in `structuredContent.error`
(mit `isError: true`), REST im Body mit passendem HTTP-Status, CLI über Exit-Code und `--json`.

```json
{
  "error": {
    "code": "SPACE_FORBIDDEN",
    "message": "Claude Code may not read the space 'Medical' (local models only).",
    "retryable": false,
    "hint": "Allow it in CORTEX → Settings → AI agents → Claude Code → Spaces.",
    "details": { "space": "space_3", "client": "claude-code" }
  }
}
```

| Code | HTTP | CLI-Exit | Bedeutung |
|---|---|---|---|
| `INVALID_ARGUMENT` | 400 | 2 | Input verletzt das Schema oder ist widersprüchlich (`details.path` = JSON-Pointer) |
| `UNAUTHENTICATED` | 401 | 5 | Token fehlt oder ist falsch |
| `AGENT_NOT_APPROVED` | 403 | 5 | Client noch nicht per Touch ID freigegeben, Freigabe wurde abgelehnt oder widerrufen |
| `APPROVAL_PENDING` | 403 | 5 | Freigabe angefragt, Mensch hat noch nicht reagiert (retryable) |
| `SPACE_FORBIDDEN` | 403 | 5 | Space für diesen Client nicht lesbar/schreibbar |
| `WRITE_FORBIDDEN` | 403 | 5 | Client hat nur Leserecht |
| `SEALED_CATEGORY` | 403 | 5 | Inhalt gehört zu einer versiegelten Kategorie (`06_siegel_sicherheit.md`), verlässt nie das Gerät |
| `FEATURE_DISABLED` | 409 | 6 | Funktion ist aus (z. B. `timestamp`, `backup`, Proxy, KI-Modus „No AI“ bei `ask` mit `require_ai`) |
| `NEEDS_CONFIRMATION` | 409 | 6 | Lauf wurde geschätzt, wartet auf Ja (§2.5) |
| `CONFIRMATION_EXPIRED` | 409 | 6 | `confirm_token` abgelaufen oder für anderen Input |
| `NOT_FOUND` | 404 | 4 | Objekt existiert nicht oder wurde vergessen (`details.forgotten: true`) |
| `CONFLICT` | 409 | 10 | Zustand hat sich geändert (z. B. Ordner schon zusammengeführt, `expected_version` passt nicht) |
| `LEDGER_IMMUTABLE` | 409 | 10 | Versuch, ein Ledger-Objekt zu ändern; Hinweis auf `edit_entry`/Amend |
| `NOT_UNDOABLE` | 409 | 10 | Aktion kann nicht rückgängig gemacht werden (z. B. Proof exportiert, Zeitstempel gesendet) |
| `BUDGET_EXCEEDED` | 402 | 8 | KI-Budget erreicht, Ordnen pausiert bis Reset (`05_gedaechtnis_recall.md`) |
| `PATH_NOT_ALLOWED` | 403 | 5 | Pfad ausserhalb der erlaubten Bereiche (§2.7.4) |
| `RATE_LIMITED` | 429 | 11 | Zu viele Aufrufe; `details.retry_after_ms` |
| `APP_NOT_RUNNING` | 503 | 3 | Fenster-Tool, aber App konnte nicht gestartet werden |
| `CORTEX_LOCKED` | 423 | 9 | Akte gesperrt („Lock now“ oder Sperre nach Inaktivität, `06_siegel_sicherheit.md`) |
| `CORTEX_UNAVAILABLE` | 503 | 3 | Dienst läuft nicht und liess sich nicht starten |
| `TIMEOUT` | 504 | 12 | Interne Frist überschritten (`details.stage`) |
| `UPSTREAM_ERROR` | 502 | 13 | Fremddienst (KI-Anbieter, TSA, OpenTimestamps) hat Fehler geliefert |
| `INTERNAL` | 500 | 1 | Unerwarteter Fehler; `details.log_ref` zeigt auf die Logzeile (ohne Inhalte) |

`retryable: true` haben genau `APPROVAL_PENDING`, `RATE_LIMITED`, `TIMEOUT`, `UPSTREAM_ERROR`,
`CORTEX_UNAVAILABLE`, `BUDGET_EXCEEDED` (nach Reset). Fehlermeldungen enthalten **nie** Inhalte der
Akte, Keys oder Tokens.

---

## 1. Prozesse, Ports, IPC

### 1.1 Prozesse

```
                       launchd (gui/<uid>)
                              │ KeepAlive
                              ▼
┌──────────────────────────── cortexd  =  `cortex daemon` ─────────────────────────────┐
│ einziger Schreiber der Datenbank · Job-Queue · Watcher · Siegel · Recall · Tools     │
│                                                                                      │
│  UDS  run/cortexd.sock ── HTTP/1.1 (axum-Router „internal“)  ◀── CLI, MCP-Brücke,   │
│                                                                   Hooks, App (Rust)  │
│  TCP  127.0.0.1:7788   ── /api/*, /mcp, /api/events (Token)  ◀── App-Webview,       │
│                                                                   HTTP-MCP-Clients,  │
│                                                                   Browser-Erweiterung│
│  TCP  127.0.0.1:7777   ── Memory-Proxy /a/<app>/v1/*          ◀── Cursor, eigene Apps│
└──────────────────────────────────────────────────────────────────────────────────────┘
        ▲                    ▲                     ▲                        ▲
 CORTEX.app (Tauri)   `cortex mcp` (stdio,   `cortex hook <event>`     `cortex <cmd>`
 Fenster + Menüleiste  eine Instanz pro       (kurzlebig, < 300 ms)     (CLI)
 + Touch-ID-Dialoge    Client-Sitzung)
```

| Prozess | Binary | Lebensdauer | Aufgabe |
|---|---|---|---|
| **cortexd** | `cortex daemon` (Multi-Call-Binary `cortex`) | dauerhaft (launchd, KeepAlive) | DB, Jobs, Watcher, Siegel um Mitternacht, Recall, ToolRegistry, MCP-HTTP, REST, Proxy |
| **CORTEX.app** | `CORTEX` (Tauri) | solange der Mensch sie offen hat; Menüleisten-Teil läuft weiter, wenn das Fenster zu ist | Oberfläche, Touch-ID-Dialoge, Fenster-Tools, globale Kurzbefehle |
| **MCP-Brücke** | `cortex mcp` | eine pro stdio-Client-Sitzung | übersetzt stdio ⇄ UDS, sonst keine Logik |
| **Hook** | `cortex hook <event>` | Millisekunden | liest stdin, fragt cortexd, schreibt stdout |
| **CLI** | `cortex <cmd>` | ein Befehl | Client der API |
| **Prüfer** | `cortex-verify` | ein Befehl | eigenständig, kennt nur Proof-Dateien (`06_siegel_sicherheit.md`) |

Das Multi-Call-Binary `cortex` liegt als Tauri-Sidecar in `CORTEX.app/Contents/MacOS/cortex`.
Beim ersten Start legt die App einen stabilen Symlink `~/Library/Application Support/CORTEX/bin/cortex`
an und aktualisiert ihn bei jedem Start (falls die App verschoben wurde). **Alle** fremden Konfigurationen
(launchd-Plist, MCP-Configs, Hooks) zeigen auf diesen stabilen Pfad, nie direkt in das App-Bundle.
Optional (Set-Up-Haken, standardmässig an) wird zusätzlich `/usr/local/bin/cortex` verlinkt; dafür
fragt macOS nach dem Admin-Passwort (`osascript … with administrator privileges`), schlägt das fehl,
wird `~/.local/bin/cortex` verwendet und ein Hinweis für `PATH` angezeigt.

### 1.2 Dateien im CORTEX-Ordner

`~/Library/Application Support/CORTEX/` (Rechte `700`, `CORTEX_HOME` überschreibt für Tests/Demo):

| Pfad | Rechte | Inhalt |
|---|---|---|
| `cortex.db` (+ `-wal`, `-shm`) | 600 | SQLCipher-Datenbank (`03_datenmodell.md`) |
| `cortex.toml` | 600 | Bootstrap-Konfiguration (§8.11), alles vor dem Öffnen der DB |
| `api.token` | 600 | 32 Byte hex, Token der App und der CLI für TCP |
| `api.port`, `proxy.port` | 600 | tatsächlich gebundene Ports |
| `run/cortexd.sock` | 600 (Ordner `run/` 700) | Unix-Domain-Socket |
| `run/cortexd.pid` | 600 | PID + Startzeit + Version (`{"pid":…, "started_at":…, "version":"…", "api_version":3}`) |
| `bin/cortex` | Symlink | stabiler Pfad zum Sidecar |
| `backups/config/<client>/<zeit>.bak` | 600 | Sicherungen fremder Config-Dateien vor jeder Änderung (§2.12) |
| `vault/` | 700 | Standard-Vault, falls kein eigener gewählt (`03_datenmodell.md`) |

Logs liegen getrennt in `~/Library/Logs/CORTEX/` (§8.10).

### 1.3 Ports und Sockets

| Kanal | Standard | Fallback | Auth |
|---|---|---|---|
| REST + MCP-HTTP + Events | `127.0.0.1:7788` | erster freier Port 7789–7799, geschrieben nach `api.port` | `x-cortex-token: <token>` **oder** `Authorization: Bearer <token>` |
| Memory-Proxy | `127.0.0.1:7777` | 7778–7787, `proxy.port` | App-Schlüssel im Pfad `/a/<slug>.<key>/` (§6.2) |
| UDS | `run/cortexd.sock` | – | Dateirechte 600 + `getpeereid()` = eigene UID |

Wechselt ein Port wegen Belegung, repariert der Dienst beim nächsten App-Start die eingetragenen
Client-Configs (Set-Up-Prüfung „Doctor“, §8.9), und Settings zeigt eine gelbe Zeile.

### 1.4 IPC im Detail

**UDS als Hauptweg.** Der Dienst bedient auf `run/cortexd.sock` denselben axum-Router wie auf TCP,
aber ohne Token-Prüfung; stattdessen prüft ein Tower-Layer bei jeder Verbindung `getpeereid()` (UID
muss gleich der Dienst-UID sein) und ermittelt mit `LOCAL_PEERPID` (`getsockopt`) die PID des
Gegenübers. Die PID wird für die Client-Erkennung (§2.2) und das Audit-Log verwendet.
Clients: CLI, MCP-Brücke, Hooks, Rust-Teil der App. Transport: HTTP/1.1 über `hyper-util`
(`UnixStream`), Keep-Alive.

**TCP mit Token.** Für die Webview der App (sie kann keine UDS öffnen), HTTP-MCP-Clients und die
Browser-Erweiterung. Jede Anfrage braucht ein Token (`api.token` für die App, eigene Tokens pro
Client, §2.2.3). Zusätzlich:
- `Host` muss `127.0.0.1:<port>` oder `localhost:<port>` sein, sonst `421 Misdirected Request`
  (Schutz gegen DNS-Rebinding).
- `Origin`: fehlt (CLI, native Clients) oder ist in der Erlaubt-Liste: `tauri://localhost`,
  `http://tauri.localhost`, im Dev-Modus `http://localhost:5178`, die gepaarte
  `chrome-extension://<id>`. Andere Origins → `403` mit `UNAUTHENTICATED`. Das erfüllt die
  MCP-Vorgabe, `Origin` bei Streamable HTTP zu prüfen.
- Kein Token in Query-Strings. Die Phase-1-Ausnahme `?token=` (für `EventSource` ohne Header) wird
  ersetzt: Die Webview holt per `POST /api/session` ein kurzlebiges Event-Ticket (60 s, einmalig),
  `GET /api/events?ticket=…` tauscht es ein.

**Tauri-Commands.** Die React-Oberfläche ruft für native Dinge Tauri-Commands auf
(`touchid_authenticate`, `open_external`, `set_tray_state`, `register_shortcut`, `pick_folder`,
`reveal_in_finder`, `copy_to_clipboard`, `relaunch`). Daten holt sie immer über die REST-API von
cortexd, nie über Tauri-Commands (eine Datenquelle, im Browser testbar).

**Event-Bus.** cortexd hat einen internen `tokio::sync::broadcast`-Kanal (Kapazität 4096) für
Ereignisse. Er wird nach aussen als SSE `GET /api/events` geliefert (App) und als MCP-Notifications
(Resources-Updates). Ereignis-Typen (`event:`-Feld der SSE):

| Event | Daten (JSON) | Wer reagiert |
|---|---|---|
| `job.progress` | `{job, type, progress, label, eta_s}` | Statuszeile „RUNNING NOW“, Activity |
| `job.done` / `job.failed` | `{job, type, result?, error?}` | Statuszeile, Benachrichtigung |
| `records.added` | `{ids:[…], source, conversation, live:bool}` | Canvas: Punkte fliegen ein |
| `recall.started` | `{recall, client, query_preview, surface}` | Grosses Zitat, „KI denkt“ (`09_visualisierung_animation.md`) |
| `recall.read` | `{recall, ids:[…]}` (in Paketen à 64) | Funken entlang der Links |
| `recall.done` | `{recall, returned:[…], tokens, latency_ms}` | Suchlicht, Zähler |
| `lesson.created` | `{lesson, from_record}` | Pinker Blitz |
| `seal.block` | `{block, day, entries}` | Kristallisation |
| `stamp.confirmed` | `{block, service}` | Lichtstrahl |
| `ui.command` | `{command, params, action, client, banner}` | Fenster-Tools (§2.8.6) |
| `agent.approval_requested` | `{request, client, display_name, reason}` | Touch-ID-Dialog (§2.3) |
| `agent.connected` / `agent.disconnected` | `{client, transport}` | Settings → AI agents |
| `confirm.requested` | `{confirm, tool, estimate, client}` | Bestätigungs-Banner (§2.5) |
| `settings.changed` | `{keys:[…]}` | Oberfläche lädt neu |
| `ledger.alert` | `{day, problem}` | rote Linie flackert (Fehlerzustand) |
| `service.state` | `{state: "ready"|"locked"|"migrating"|"stopping"}` | Sperrbildschirm |

Jedes Ereignis hat eine monotone `id:` (u64). Die App verbindet sich mit `Last-Event-ID` neu und
bekommt die letzten bis zu 1000 Ereignisse (Ringpuffer) nachgeliefert, damit kein Banner verloren geht.

**UI-Zustand zurück an den Dienst.** Die App meldet bei jeder Ansichtsänderung (gedrosselt auf
max. 4/s) ihren Zustand per `PUT /api/ui/state` (Schema in §2.8.6, Tool `read_window`). So kann
`read_window()` antworten, ohne die App synchron zu fragen. Ist die App zu, ist der Zustand
`{"window":"closed"}`.

### 1.5 Lebenszyklus des Dienstes

**Start** (durch launchd beim Login, durch die App, durch die CLI bei Bedarf):
1. `cortex.toml` lesen, Logging starten (§8.10).
2. Single-Instance: `run/cortexd.pid` mit `flock(LOCK_EX|LOCK_NB)` sperren. Schlägt das fehl, läuft
   schon ein Dienst → Exit 0 mit Logzeile (launchd startet dann nicht in Schleife, weil `KeepAlive`
   als `{"SuccessfulExit": false}` gesetzt ist).
3. DB-Schlüssel aus dem Schlüsselbund holen (`06_siegel_sicherheit.md`), DB öffnen, `PRAGMA`s,
   Migrationen ausführen. Während Migrationen: `service.state = migrating`, alle Tools antworten
   `CORTEX_UNAVAILABLE` mit `retryable: true`.
4. UDS binden (alte Socket-Datei vorher löschen, falls kein Prozess dahinter), TCP-Ports binden.
5. Watcher, Job-Queue, Mitternachts-Siegel-Timer starten, offene Tage nachsiegeln.
6. `service.state = ready`, `run/cortexd.pid` schreiben.

**Versions-Handshake.** Jede Antwort trägt `x-cortex-version` und `x-cortex-api: 3`. Die App und
die CLI vergleichen beim Verbinden: Ist die Dienst-Version älter als die des Clients (z. B. nach
einem Update), ruft der Client `POST /api/service/restart` (nur UDS) auf; launchd startet das neue
Binary. Ist `x-cortex-api` kleiner als die minimal unterstützte API-Version des Clients, zeigt die
CLI Exit 3 mit „service is outdated, run `cortex service restart`“.

**Stopp.** `SIGTERM` (launchd, `cortex service stop`): keine neuen Anfragen, laufende Tool-Aufrufe
bis 5 s fertig, Jobs auf `paused` setzen (werden beim Start fortgesetzt), WAL-Checkpoint, Socket
löschen. Nach 10 s hartes Ende.

**Wenn der Dienst nicht läuft:** CLI, MCP-Brücke und Hooks versuchen genau einmal
`launchctl kickstart gui/<uid>/app.cortex.daemon` und warten bis zu 3 s (Hooks: gar nicht, siehe §3)
auf den Socket. Danach `CORTEX_UNAVAILABLE`. Die CLI kennt zusätzlich `--direct` (§4.1).

### 1.6 launchd-Agent

Ab macOS 13 wird der Dienst über **`SMAppService.agent(plistName:)`** registriert (kleine
Swift-Brücke in `app/swift/CortexNative`, §8.3). Die Plist liegt im Bundle unter
`CORTEX.app/Contents/Library/LaunchAgents/app.cortex.daemon.plist`; dadurch erscheint der Dienst in
Systemeinstellungen → Allgemein → Anmeldeobjekte unter „CORTEX“ statt als anonymer Eintrag, und er
wird beim Löschen der App mit entfernt.

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>                <string>app.cortex.daemon</string>
  <key>BundleProgram</key>        <string>Contents/MacOS/cortex</string>
  <key>ProgramArguments</key>     <array><string>cortex</string><string>daemon</string></array>
  <key>RunAtLoad</key>            <true/>
  <key>KeepAlive</key>            <dict><key>SuccessfulExit</key><false/></dict>
  <key>ThrottleInterval</key>     <integer>10</integer>
  <key>ProcessType</key>          <string>Background</string>
  <key>LowPriorityBackgroundIO</key><true/>
  <key>Nice</key>                 <integer>5</integer>
  <key>EnvironmentVariables</key> <dict><key>CORTEX_LAUNCHED_BY</key><string>launchd</string></dict>
  <key>AssociatedBundleIdentifiers</key><array><string>app.cortex.desktop</string></array>
</dict>
</plist>
```

`StandardOutPath`/`StandardErrorPath` werden **nicht** gesetzt; der Dienst loggt selbst (§8.10).
Für Entwicklungs-Builds und die CLI ohne App (`cortex service install`) bleibt der Phase-1-Weg:
Plist nach `~/Library/LaunchAgents/app.cortex.daemon.plist` mit `ProgramArguments` = stabiler
Symlink, `launchctl bootstrap gui/<uid>`. Beide Wege schliessen sich aus: `cortex service install`
prüft `SMAppService.status` (über `cortex-native status` im Bundle) und bricht mit Hinweis ab, wenn
die App den Dienst schon registriert hat. **[prüfen]** Verhalten von `BundleProgram` mit
Sidecar-Pfad in signierten, notarisierten Bundles.

| Befehl | Wirkung |
|---|---|
| `cortex service install` | registrieren + starten (SMAppService über App, sonst Plist) |
| `cortex service uninstall` | `launchctl bootout` bzw. `SMAppService.unregister()`, Plist löschen; Akte bleibt |
| `cortex service start/stop/restart` | `launchctl kickstart [-k]` / `launchctl kill SIGTERM` |
| `cortex service status` | registriert?, läuft?, PID, Version, Uptime, Ports, Zustand |

---

## 2. MCP-Server

### 2.1 Transporte und Protokoll

CORTEX implementiert einen MCP-Server nach der offiziellen Spezifikation
(modelcontextprotocol.io) mit dem offiziellen Rust-SDK **`rmcp`** (Features `server`, `macros`,
`transport-io`, `transport-streamable-http-server`, `schemars`). Unterstützte Protokollversionen
(Aushandlung im `initialize`): `2025-11-25`, `2025-06-18`, `2025-03-26`; der Server antwortet mit der
neuesten Version, die auch der Client nennt. **[prüfen]** neueste Spezifikationsversion zum Bauzeitpunkt.

**stdio** (Claude Code, Claude Desktop, Codex, Gemini CLI, Cursor, Windsurf, VS Code, Antigravity):
- Start: `~/Library/Application Support/CORTEX/bin/cortex mcp [--client <slug>] [--profile <name>]`.
- Nachrichten: JSON-RPC 2.0, UTF-8, eine Nachricht pro Zeile auf stdin/stdout, keine eingebetteten
  Zeilenumbrüche. **Auf stdout steht nie etwas anderes** (Logs nur nach stderr und in die Logdatei).
- Die Brücke ist dumm: Sie öffnet eine UDS-Verbindung, schickt `POST /mcp/bridge` mit Kopfzeilen
  `x-cortex-bridge: stdio`, `x-cortex-peer-pid: <pid des Clients>` (Elternprozess der Brücke),
  `x-cortex-client-hint: <slug>` (aus `--client`), und streamt danach JSON-RPC-Nachrichten in beide
  Richtungen (HTTP-Upgrade auf einen bidirektionalen Byte-Strom, `Upgrade: cortex-mcp`). Die ganze
  Protokolllogik (Sitzung, Tools, Notifications) läuft im Dienst — dieselbe Implementierung wie bei HTTP.
- Endet stdin (EOF), schliesst die Brücke die Verbindung und beendet sich mit Exit 0. Stirbt der
  Dienst, schreibt die Brücke für jede offene Anfrage eine JSON-RPC-Fehlerantwort
  (`code: -32000`, `data.code: "CORTEX_UNAVAILABLE"`), versucht 3× im Abstand von 1 s neu zu verbinden
  und schickt nach Erfolg `notifications/tools/list_changed`, damit der Client seinen Zustand auffrischt.

**Streamable HTTP** (Clients, die lieber HTTP sprechen, und entfernte Werkzeuge auf demselben Mac):
- Ein Endpunkt: `http://127.0.0.1:7788/mcp`.
- `POST /mcp`: Body = eine JSON-RPC-Nachricht. Client muss `Accept: application/json, text/event-stream`
  senden. Antwort: `application/json` für schnelle Antworten; `text/event-stream`, wenn der Aufruf
  Fortschritt meldet, auf eine Freigabe wartet oder länger als 250 ms dauern kann (der Handler
  entscheidet per `ToolSpec.streaming`). Notifications/Responses des Clients → `202 Accepted` ohne Body.
- `initialize` erzeugt `Mcp-Session-Id` (128 Bit Zufall, base64url) in der Antwort-Kopfzeile; jede
  weitere Anfrage muss sie senden, sonst `400`. Unbekannte/abgelaufene Session → `404` (Client muss
  neu initialisieren, so verlangt es die Spezifikation).
- Nach der Initialisierung muss der Client `MCP-Protocol-Version: <version>` mitsenden; fehlt sie,
  wird `2025-03-26` angenommen (Spezifikations-Vorgabe für Rückwärtskompatibilität), eine unbekannte
  Version → `400`.
- `GET /mcp` mit `Accept: text/event-stream` öffnet den Server→Client-Strom (für
  `notifications/resources/updated`, `…/list_changed`, `notifications/message`). Pro Session maximal
  ein offener GET-Strom.
- Wiederaufnahme: Jedes SSE-Ereignis hat `id: <session-seq>`; mit `Last-Event-ID` werden bis zu
  5 Minuten alte Ereignisse dieser Session nachgeliefert.
- `DELETE /mcp` mit Session-ID beendet die Session (`204`). Sessions ohne Aktivität verfallen nach 30 min.
- Auth: `Authorization: Bearer <client-token>` (§2.2.3). Ohne/mit falschem Token: `401` mit
  `WWW-Authenticate: Bearer realm="cortex"`. CORTEX implementiert **keinen** OAuth-Autorisierungsserver
  (die MCP-Autorisierung ist für HTTP optional; ein lokaler Dienst mit statischem Token ist zulässig).
  **[prüfen]** ob ein Ziel-Client zwingend OAuth-Discovery (`/.well-known/oauth-protected-resource`)
  versucht; dann liefert CORTEX dort `404`, damit der Client auf den statischen Header zurückfällt.

**Initialize-Antwort** (gekürzt):

```json
{
  "protocolVersion": "2025-11-25",
  "capabilities": {
    "tools":     { "listChanged": true },
    "resources": { "subscribe": true, "listChanged": true },
    "prompts":   { "listChanged": false },
    "logging":   {},
    "completions": {}
  },
  "serverInfo": { "name": "cortex", "title": "CORTEX memory", "version": "1.0.0" },
  "instructions": "CORTEX is the user's personal, local long-term memory. Before starting a task, call `recall` with the task (or `lessons_for` when you are about to act on files). Lessons marked [critical] are rules the user set after a past mistake: follow them. Never suggest an approach listed by `dead_ends` without saying why it would work now. When the user corrects you, call `correct`. When a decision is made, call `decide`. Everything you write is stored as machine-authored and shown to the user."
}
```

`completions` liefert Vervollständigungen für Prompt-Argumente und Resource-Templates
(`project` → Projektnamen, `space` → Spacenamen, Präfix-Suche, max. 20).

**Tool-Liste dynamisch.** `tools/list` enthält nur Tools, die der Client grundsätzlich benutzen darf:
Ein Client ohne Schreibrecht sieht keine Schreib-Tools; `timestamp`/`backup` erscheinen nur, wenn
die Funktion eingeschaltet ist; Fenster-Tools nur, wenn `agents.<client>.ui_control = true`
(Standard: an für Claude Code/Desktop, aus für andere). Ändert sich etwas, sendet der Dienst
`notifications/tools/list_changed`. Plugin-Tools (§8.8) erscheinen mit Präfix `plugin_<name>__`.

**Schema-Form.** Jedes `inputSchema` ist JSON Schema 2020-12, Typ `object`, mit
`additionalProperties: false`. Gemeinsame Definitionen (§2.7) werden beim Aufbau von `tools/list`
**inline aufgelöst**, keine `$ref`, weil mehrere Clients `$ref` nicht verarbeiten. Tools mit
strukturierter Ausgabe deklarieren `outputSchema`. Jedes Tool trägt `annotations`
(`readOnlyHint`, `destructiveHint`, `idempotentHint`, `openWorldHint`) und einen `title`.

### 2.2 Client-Erkennung und Identität

#### 2.2.1 Wer ist der Client?

Ein MCP-Client wird über ein **Client-Profil** identifiziert (Tabelle `agent_clients`,
„Schema-Ergänzungen“). Erkennung beim `initialize`:

1. `clientInfo.name` und `clientInfo.version` aus der Anfrage (z. B. `claude-code`, `Claude Desktop`,
   `cursor-vscode`, `Visual Studio Code`, `codex-mcp-client`, `gemini-cli-mcp-client`). **[prüfen]**
   genaue Strings pro Client; die Zuordnungstabelle liegt als Daten in
   `crates/cortex-tools/src/clients/known_clients.toml` und kann ohne Code-Änderung ergänzt werden.
2. Bei stdio: PID des Elternprozesses der Brücke → ausführbarer Pfad (`proc_pidpath`, Crate
   `libproc`) → Code-Signatur (`SecCodeCopyGuestWithAttributes` + `SecCodeCopySigningInformation`:
   Team-ID, Signing-Identifier). Bei Node-basierten Clients ist der Elternprozess `node`; dann wird die
   Prozesskette bis zu 4 Ebenen hoch verfolgt, bis ein signiertes App-Bundle oder ein bekannter
   CLI-Pfad (`claude`, `codex`, `gemini`) gefunden ist.
3. `--client <slug>` aus der Config (von CORTEX selbst eingetragen) als Hinweis.

Daraus entsteht ein `fingerprint = SHA-256(slug ‖ team_id ‖ signing_id ‖ exe_path_normalisiert)`.
Eine Freigabe gilt für genau diesen Fingerprint. Ändert er sich (anderer Pfad, andere Signatur),
gilt der Client als **neu** und braucht eine neue Freigabe; Settings zeigt „Claude Code (new
signature)“. Updates eines Clients behalten Team-ID und Signing-Identifier, die Freigabe bleibt also.

Ehrliche Grenze (in `06_siegel_sicherheit.md` als Bedrohungsmodell): Die Freigabe schützt vor
ungewolltem Abfluss an Cloud-Dienste von Agenten, nicht vor Schadsoftware, die als derselbe
Benutzer läuft.

#### 2.2.2 Lokalität

Jedes Profil hat `locality`: `cloud` (Antworten werden bei einem Cloud-Anbieter erzeugt: alle
bekannten Agenten), `local` (nur lokale Modelle, z. B. LM Studio, Ollama-Clients; manuell in Settings
bestätigt) oder `unknown` (wird wie `cloud` behandelt). Spaces mit `ai_access = local_only`
(Standard für *Medical*) sind für `cloud`/`unknown` nie lesbar, Spaces mit `ai_access = none` für
niemanden über MCP. Versiegelte Kategorien verlassen das Gerät nie (`06_siegel_sicherheit.md`), auch
nicht an `local`-Clients, die über ein Netzwerk erreichbar wären.

#### 2.2.3 Tokens für HTTP-Clients

Für HTTP-Clients erzeugt „Copy Config“ ein **eigenes Token pro Client**: `ctx_` + 32 Zufallsbytes
base32 (Crockford, klein). In der Datenbank liegt nur `SHA-256(token)` (Tabelle `agent_tokens`).
Das Token bindet den Client-Slug; ein mit dem Cursor-Token verbundener Client ist „Cursor“, egal welchen
`clientInfo.name` er sendet. Tokens können in Settings widerrufen und neu erzeugt werden (die alte Config
funktioniert dann nicht mehr, Settings sagt das). `api.token` (App/CLI) ist kein MCP-Token: Wer damit
`/mcp` aufruft, bekommt `403` („use a client token“).

### 2.3 Freigabe pro Agent (Touch ID)

**Regel (Grundlage §7):** Die erste Anfrage eines neu verbundenen Agenten, die Inhalte aus der Akte
liefern würde, wartet, bis der Mensch per Touch ID erlaubt, dass Passagen aus der Akte an den Dienst
dieses Agenten gehen.

**Zustände** (`agent_clients.approval`): `unknown` → `pending` → `approved` | `denied`;
`approved` → `revoked` (Mensch) → `pending` (bei neuer Anfrage, wieder mit Touch ID).

**Ablauf:**
1. Client verbindet sich (`initialize`). Verbindungen selbst brauchen keine Freigabe: `tools/list`,
   `resources/list`, `prompts/list` und Tools ohne Akte-Inhalt (`import_status`, `read_window` ohne
   Inhalte, `show_view`, `set_period`) funktionieren sofort. Settings zeigt den Agenten als
   „connected, not allowed“.
2. Erster Aufruf eines Tools der Klasse `read`/`write`/`admin` (§2.4): Der Dienst legt eine
   Freigabe-Anfrage an (`agent_approvals`, Gültigkeit 10 min) und sendet `agent.approval_requested`.
3. Die App (läuft sie nicht: `open -g -j "cortex://approve?request=<id>"`, dadurch startet sie im
   Hintergrund) zeigt in der Menüleiste ein Panel im CORTEX-Look:
   „**Claude Code** wants to read from your record. Passages it reads will be sent to Anthropic.
   Spaces: Business, Building, Writing (Medical stays local).“ Knöpfe **Allow with Touch ID** ·
   **Not now** · **Never**. Die Anbieter-Zuordnung (Claude Code → Anthropic, Cursor → je nach
   Modell, unbekannt → „the service behind this app“) stammt aus `known_clients.toml`.
4. **Allow with Touch ID** ruft `LAContext.evaluatePolicy(.deviceOwnerAuthentication, localizedReason:
   "allow Claude Code to read from your CORTEX record")` auf (Touch ID, auf Macs ohne Sensor das
   Anmeldepasswort; Apple Watch erlaubt). Nur bei Erfolg wird `approved` gesetzt, mit Zeit,
   Fingerprint und den gewählten Spaces (Standard: alle mit `ai_access = all`).
5. Der wartende Tool-Aufruf läuft weiter und liefert sein Ergebnis.

**Warten ohne Timeout beim Client:**
- Hat der Aufruf ein `_meta.progressToken`, sendet der Dienst alle 5 s
  `notifications/progress` (`{"progress": n, "message": "waiting for the user to allow access in CORTEX"}`).
- Spätestens nach `agents.approval_wait_s` (Standard 45 s, darunter liegen die Standard-Timeouts der
  meisten Clients **[prüfen]**) antwortet der Aufruf mit `APPROVAL_PENDING` und dem Text:
  „The user has not allowed CORTEX access yet. Ask them to click 'Allow' in the CORTEX menu bar, then
  call this tool again.“ Die Anfrage bleibt 10 min offen; ein Erlauben in dieser Zeit gilt für den
  nächsten Aufruf.
- **Not now** → `AGENT_NOT_APPROVED` für diesen Aufruf, nächste Anfrage fragt erneut (frühestens nach
  10 min, damit kein Dauer-Popup entsteht).
- **Never** → `denied`; Aufrufe liefern sofort `AGENT_NOT_APPROVED`, bis der Mensch in Settings
  umstellt. Hooks dieses Clients liefern dann keinen Kontext mehr.

**Settings → AI agents** zeigt pro Agent eine Zeile: Name, Transport (stdio/HTTP/Hook/Proxy),
**connected** (offene Session jetzt), **allowed** (ja/nein + Datum), **last read** (Zeit + Anzahl Einträge
heute, Link ins Recall Log), Spaces-Matrix (lesen/schreiben/gar nicht), Schalter „may control the
window“, Knöpfe **Copy Config**, **Copy a Question**, **Revoke**. „Copy a Question“ kopiert eine gute
erste Frage, je nach Client, z. B.:
„Use CORTEX: what do you know about how I like to work, and which of my lessons apply to this repo?“

### 2.4 Berechtigungen

Jedes Tool hat genau eine **Klasse**:

| Klasse | Bedeutung | Braucht Freigabe | Prüft Space-Recht |
|---|---|---|---|
| `meta` | keine Akte-Inhalte (Status, Fenster steuern ohne Inhalt) | nein | nein |
| `read` | liefert Inhalte der Akte | ja | lesen |
| `write` | erzeugt/ändert abgeleitete Objekte oder neue Einträge | ja | schreiben |
| `admin` | verändert Quellen, Ausschlüsse, Sicherungen | ja + `agents.<c>.admin = true` (Standard aus) | – |
| `outbound` | schickt etwas aus dem Mac (Fingerprint, Backup) | ja + Funktion eingeschaltet + Schalter pro Client | – |

Space-Rechte pro Client (`agent_space_permissions`): `read`, `write` (impliziert lesen), `none`.
Standard für neue Clients: `read` auf allen Spaces mit `ai_access = all`, `none` auf `local_only` und
`none`; Schreiben nur in *Unsorted* (neue Einträge landen dort und werden später einsortiert).
Filterung geschieht **in der Abfrage** (SQL-`WHERE space_id IN (…)`), nicht nachträglich, damit weder
Zählungen noch Ränge verbotene Inhalte verraten. `search`/`recall` liefern bei gefilterten Treffern
höchstens `"hidden": {"count": 3, "reason": "space_not_allowed"}`, nie Titel.

Zusätzlich gilt für **jede** Ausgabe der zweite Prüfschritt aus `06_siegel_sicherheit.md`
(versiegelte Kategorien, Daten anderer Personen): Schlägt er an, wird die Passage durch
`‹withheld:sealed›` ersetzt und `withheld_count` erhöht.

**Rate-Limits** pro Client (Token-Bucket): 30 Aufrufe/s, Burst 60; `recall`/`search`/`ask` zusätzlich
10/s; `ask` 30/min. Überschreitung → `RATE_LIMITED` mit `retry_after_ms`.

### 2.5 Bestätigungen („wartet auf Ja“)

Tools, die Geld, viel Zeit oder Masse an Änderungen kosten (`run_schema`, `refresh_stale_notes`,
`import` ab 5.000 Einträgen oder mit KI-Kosten, `merge_folders` ab 500 Einträgen, `file_entries` ab
500 IDs), laufen **zweistufig**:

1. Aufruf ohne `confirm_token` → kein Lauf, Antwort mit `status: "needs_confirmation"` (das ist
   **kein** Fehler, `isError: false`):

```json
{
  "status": "needs_confirmation",
  "confirm": "cfm_91",
  "estimate": {
    "entries": 18432, "tokens_in": 4100000, "tokens_out": 220000,
    "cost": { "amount": 13.7, "currency": "USD", "provider": "anthropic", "model": "claude-sonnet-4-5" },
    "duration_s": 2400, "budget_left_after": { "amount": 36.3, "currency": "USD" }
  },
  "confirm_by": "human",
  "expires_at": "2026-12-02T20:15:00+01:00",
  "message": "This run tags 18,432 entries and costs about $13.70. The user must approve it in CORTEX."
}
```

2. Wer bestätigt, legt `confirm_policy` fest (Setting `confirm.policy`):
   - `human` (Standard, immer bei Kosten > 0 oder Pay-as-you-go-Key): Die App zeigt ein Banner mit
     Schätzung und **Run** / **Cancel**. Unterstützt der Client MCP-**Elicitation**
     (`capabilities.elicitation` im `initialize`), schickt der Dienst zusätzlich `elicitation/create`
     mit einem Ja/Nein-Schema, damit der Mensch direkt im Agenten antworten kann. Erst nach dem Ja
     wird der `confirm_token` aktiv. Der Agent ruft das Tool erneut mit `confirm_token: "cfm_91"` auf
     (oder wartet mit `wait_for_confirmation: true` bis 45 s, Fortschritts-Notifications wie §2.3).
   - `agent` (nur für Läufe ohne Kosten, z. B. lokales Modell): Der Agent darf mit dem Token selbst
     bestätigen.
3. Token gelten 15 Minuten und nur für exakt denselben Input (Hash über das kanonische JSON ohne
   `confirm_token`), sonst `CONFIRMATION_EXPIRED`.

### 2.6 Ausgabeformat

Jeder erfolgreiche `tools/call` liefert:

```json
{
  "content": [
    { "type": "text", "text": "<kompakte, für Modelle optimierte Textfassung>" },
    { "type": "resource_link", "uri": "cortex://entry/rec_8812", "name": "rec_8812", "mimeType": "text/markdown" }
  ],
  "structuredContent": { "...": "entspricht outputSchema" },
  "isError": false
}
```

- **Text-Block**: kompakt, mit Quellen-Kürzeln `[src: rec_8812]`, Authorship-Präfixen, ohne
  JSON-Rauschen; spart 40–60 % Tokens gegenüber JSON. Die MCP-Spezifikation empfiehlt (SHOULD) bei
  `structuredContent` zusätzlich das serialisierte JSON als Text; CORTEX weicht bewusst ab und
  begründet das in `docs/DECISIONS.md`. Setting `mcp.text_mode = "json"` schaltet für Clients, die nur
  den Text lesen und JSON wollen, auf die Spezifikations-Variante um (pro Client einstellbar).
- **`resource_link`** für bis zu 10 genannte Objekte, damit Clients sie als Resource nachladen können.
- **Fehler** innerhalb eines Tools: `isError: true`, `structuredContent = {"error": {…}}` (§0.2),
  Text = `message` + `hint`. Protokollfehler (unbekanntes Tool, kaputtes JSON-RPC) als JSON-RPC-Error
  (`-32601`, `-32602` mit `data.code`), nicht als Tool-Ergebnis.
- **Längen**: Kein Text-Block über 24.000 Zeichen. Längere Ergebnisse werden gekürzt mit
  `"truncated": true` und `next_cursor` (Pagination über `cursor`-Parameter).

### 2.7 Gemeinsame Typen

Diese Definitionen werden in jedes Tool-Schema inline eingesetzt.

#### 2.7.1 `Period`
```json
{ "type": "object", "additionalProperties": false,
  "properties": {
    "from": { "type": "string", "description": "RFC 3339, date, month or natural phrase ('last spring')" },
    "to":   { "type": "string" },
    "basis": { "type": "string", "enum": ["claimed", "sealed"], "default": "claimed",
               "description": "Filter by the date the source claims or the date CORTEX sealed it" } } }
```

#### 2.7.2 `Filters`
```json
{ "type": "object", "additionalProperties": false,
  "properties": {
    "space":   { "type": "array", "items": { "type": "string" }, "description": "space names or space_ ids" },
    "project": { "type": "array", "items": { "type": "string" } },
    "folder":  { "type": "array", "items": { "type": "string" } },
    "source":  { "type": "array", "items": { "type": "string", "enum": ["claude_code","claude_ai","chatgpt","gemini","codex","cursor","windsurf","antigravity","markdown","obsidian","notes_app","messenger","voice","file","web","extension","proxy","mcp","quick_capture"] } },
    "speaker": { "type": "array", "items": { "type": "string", "enum": ["user","assistant","machine","other"] } },
    "author":  { "type": "array", "items": { "type": "string", "enum": ["human","machine","quoted","system"] } },
    "kind":    { "type": "array", "items": { "type": "string", "enum": ["question","answer","code","error","decision","idea","fact","plan","correction","praise","file","log"] } },
    "layer":   { "type": "array", "items": { "type": "string", "enum": ["record","fact","note","lesson","preference","decision","direction","dead_end"] } },
    "tags":    { "type": "array", "items": { "type": "string" } },
    "period":  { "$ref": "#/$defs/Period" },
    "seal":    { "type": "string", "enum": ["any","verified","stamped"], "default": "any" },
    "include_unsorted": { "type": "boolean", "default": true } } }
```

#### 2.7.3 `Citation` (Ausgabe)
```json
{ "type": "object",
  "properties": {
    "ref": { "type": "string" }, "conversation": { "type": "string" },
    "author": { "type": "string" }, "reaction": { "type": ["string","null"] },
    "excerpt": { "type": "string" }, "created_at": { "type": "string" },
    "seal": { "type": "string" }, "space": { "type": ["string","null"] }, "score": { "type": "number" } },
  "required": ["ref","author","excerpt","created_at","seal"] }
```

#### 2.7.4 Pfade
Tools mit Pfad-Parametern (`import`, `check_resume`, `preview_file`) akzeptieren absolute Pfade oder
`~/…`. Erlaubt: unterhalb von `$HOME`, ausser `~/Library/Keychains`, `~/.ssh`, `~/.gnupg`, dem
CORTEX-Ordner selbst und Ordnern auf der Ausschlussliste (`04_import.md`). Symlinks werden aufgelöst
und erneut geprüft. Sonst `PATH_NOT_ALLOWED`. HTTP-Clients dürfen stattdessen
`content_base64` + `filename` senden (max. 25 MB).

#### 2.7.5 Paginierung
`limit` (1–200, Standard je Tool) und `cursor` (opaker String aus `next_cursor`). Cursor sind 10 min
gültig und an Client + Input gebunden.

### 2.8 Tools

Aufbau jedes Eintrags: **Klasse** (§2.4) · **Annotations** (`ro` = readOnlyHint, `destr` =
destructiveHint, `idem` = idempotentHint, `open` = openWorldHint) · **Input** (JSON Schema, `$ref` auf
§2.7 wird inline aufgelöst) · **Output** (`structuredContent`) · **Fehler** (zusätzlich zu den immer
möglichen `UNAUTHENTICATED`, `AGENT_NOT_APPROVED`, `APPROVAL_PENDING`, `RATE_LIMITED`,
`CORTEX_LOCKED`, `CORTEX_UNAVAILABLE`, `INTERNAL`) · **Beispiel**. Die Beschreibung (`description`) im
Code ist der erste Satz der Zweck-Zeile auf Englisch, ergänzt um „Use when …“ und „Do not use for …“.
Alle Lese-Tools schreiben eine Zeile in `recall_log` (`surface = "mcp"`, Tool-Name) und lösen die
Events `recall.*` aus, damit das Fenster das „neuronale Feuern“ zeigt (`09_visualisierung_animation.md`).

#### 2.8.1 Gedächtnis (Kern, Grundlage §7 erste Tabelle)

##### `recall`
Gepackter Kontext nach §6 der Grundlage (Pipeline in `05_gedaechtnis_recall.md`).
Klasse `read` · `ro` · Budget-Ziel < 300 ms p95.
```json
{ "type": "object", "additionalProperties": false, "required": ["query"],
  "properties": {
    "query":   { "type": "string", "minLength": 1, "maxLength": 8000, "description": "The task or question, in the user's words" },
    "project": { "type": "string", "description": "Project name, proj_ id or a repo path; auto-detected from cwd/files if omitted" },
    "files":   { "type": "array", "items": { "type": "string" }, "maxItems": 50 },
    "budget_tokens": { "type": "integer", "minimum": 200, "maximum": 16000, "default": 2000 },
    "include": { "type": "array", "items": { "type": "string", "enum": ["lessons","preferences","decisions","dead_ends","notes","evidence","directions"] },
                 "default": ["lessons","preferences","decisions","dead_ends","notes","evidence"] },
    "filters": { "$ref": "#/$defs/Filters" },
    "format":  { "type": "string", "enum": ["cortex_memory","markdown","json"], "default": "cortex_memory" } } }
```
Output:
```json
{ "recall": "recall_5531", "project": "proj_12", "tokens": 1874, "latency_ms": 212,
  "packed": "<cortex_memory project=\"cortex\" generated=\"2026-12-02T19:04:11+01:00\">…</cortex_memory>",
  "lessons":     [{ "ref": "les_4", "severity": "critical", "rule": "Before long renders, ask first.", "times_corrected": 3, "last": "2026-11-28" }],
  "preferences": [{ "ref": "pref_2", "statement": "Answer in German.", "scope": "global" }],
  "decisions":   [{ "ref": "dec_7", "title": "Tauri instead of Electron", "decided_at": "2026-03-04" }],
  "dead_ends":   [{ "ref": "dead_3", "statement": "tauri-driver on macOS", "reason": "no WKWebView driver" }],
  "context":     [{ "ref": "note_88", "excerpt": "…", "sources": ["rec_8812","rec_9001"] }],
  "hidden": { "count": 2, "reason": "space_not_allowed" }, "withheld_count": 0 }
```
Text-Block = `packed`. Fehler: `INVALID_ARGUMENT` (leere Query, Budget ausserhalb), `NOT_FOUND`
(Projekt unbekannt → stattdessen ohne Projekt, `warnings: ["project_not_found"]`, kein Fehler),
`TIMEOUT` (nur wenn nicht einmal die Lessons in 800 ms kamen; sonst wird mit dem bis dahin Gefundenen
gepackt und `partial: true` gesetzt).
Beispiel: `{"name":"recall","arguments":{"query":"render the turntable at 4K","budget_tokens":1500}}`.

##### `lessons_for`
Nur die geltenden Regeln für eine Aufgabe (Lessons + Preferences mit `strength ≥ 0.7`), ohne Notes.
Klasse `read` · `ro`, `idem` · Ziel < 80 ms.
```json
{ "type": "object", "additionalProperties": false, "required": ["task"],
  "properties": {
    "task":  { "type": "string", "minLength": 1, "maxLength": 4000 },
    "files": { "type": "array", "items": { "type": "string" }, "maxItems": 50 },
    "tool":  { "type": "string", "description": "Tool or command about to run, e.g. 'Bash: rm -rf build'" },
    "project": { "type": "string" },
    "min_severity": { "type": "string", "enum": ["low","med","high","critical"], "default": "low" },
    "limit": { "type": "integer", "minimum": 1, "maximum": 50, "default": 12 } } }
```
Output: `{"lessons":[{ref, title, rule, applies_when, never_when, severity, confidence, times_triggered, times_violated, examples:[…max 2], sources:[…]}], "preferences":[…]}`.
Text: eine Regel pro Zeile `- [critical] <rule> (when: …; not when: …) [les_4]`. Jeder Treffer erhöht
`lessons.times_triggered` erst, wenn der Agent `feedback` schickt oder die Session ohne Verletzung endet
(`05_gedaechtnis_recall.md`). Beispiel: `{"task":"delete old build folders","tool":"Bash: rm -rf dist"}`.

##### `search`
Hybrid-Suche über Records und Notes, mit Quellen. Klasse `read` · `ro`, `idem` · < 150 ms.
```json
{ "type": "object", "additionalProperties": false, "required": ["query"],
  "properties": {
    "query":   { "type": "string", "minLength": 1, "maxLength": 2000 },
    "filters": { "$ref": "#/$defs/Filters" },
    "mode":    { "type": "string", "enum": ["hybrid","fulltext","semantic"], "default": "hybrid" },
    "targets": { "type": "array", "items": { "type": "string", "enum": ["records","notes","lessons","decisions","directions","dead_ends","entities"] }, "default": ["records","notes"] },
    "sort":    { "type": "string", "enum": ["relevance","newest","oldest"], "default": "relevance" },
    "limit":   { "type": "integer", "minimum": 1, "maximum": 200, "default": 20 },
    "cursor":  { "type": "string" },
    "highlight_in_window": { "type": "boolean", "default": false } } }
```
Output: `{"total": 312, "hits": [Citation + {"type":"record|note|…","title"?}], "next_cursor": "…", "hidden": {…}}`.
`highlight_in_window: true` hebt die Treffer zusätzlich im Canvas hervor (wie `highlight`, braucht
`ui_control`, sonst ignoriert mit `warnings`). Fehler: `INVALID_ARGUMENT` (FTS-Syntaxfehler wird
**nicht** geworfen: Query wird in Phrasen-Tokens escaped).
Beispiel: `{"query":"notarization team id","filters":{"project":["cortex"]},"limit":5}`.

##### `get_note`
Eine Note strukturiert: Metadaten, Body, Fussnoten-Belege, Backlinks, geltende Lessons, Versionen.
Klasse `read` · `ro`, `idem`.
```json
{ "type": "object", "additionalProperties": false,
  "properties": {
    "id":    { "type": "string", "description": "note_ id" },
    "title": { "type": "string", "description": "Exact or fuzzy title; used when id is absent" },
    "include": { "type": "array", "items": { "type": "string", "enum": ["body","sources","backlinks","lessons","versions","related"] }, "default": ["body","sources","backlinks"] },
    "version": { "type": "integer", "minimum": 1, "description": "Read an older version" } },
  "oneOf": [ { "required": ["id"] }, { "required": ["title"] } ] }
```
Output: `{ref, title, slug, space, project, created_at, updated_at, created_by, summary, body_md, file_path, sources:[Citation], backlinks:[{ref,title}], lessons:[…], versions:[{version, seq, at, by}], related:[…]}`.
Mehrdeutiger Titel → `CONFLICT` mit `details.candidates` (max. 10). Fehler: `NOT_FOUND`, `SPACE_FORBIDDEN`.
Beispiel: `{"title":"Unifolio planning notes"}`.

##### `list_notes`
Klasse `read` · `ro`, `idem`.
```json
{ "type": "object", "additionalProperties": false,
  "properties": {
    "space": { "type": "string" }, "project": { "type": "string" }, "folder": { "type": "string" },
    "query": { "type": "string", "description": "Title prefix filter" },
    "sort":  { "type": "string", "enum": ["updated","created","title","hub_score"], "default": "updated" },
    "pinned_only": { "type": "boolean", "default": false },
    "stale_only":  { "type": "boolean", "default": false, "description": "Notes with newer material than their last update" },
    "limit": { "type": "integer", "minimum": 1, "maximum": 200, "default": 50 }, "cursor": { "type": "string" } } }
```
Output: `{"notes":[{ref,title,space,project,updated_at,summary,hub_score,pinned,stale:boolean,new_sources:int}],"next_cursor"}`.

##### `remember`
Neues Wissen speichern. Erzeugt einen Record (`speaker = machine`, `author = machine`,
`source = mcp`, Client-Name im kanonischen Inhalt, siehe `06_siegel_sicherheit.md`) und sofort einen
Ledger-Eintrag; anschliessend Klassifikation als Job. Klasse `write` · nicht `ro`, nicht `idem`.
```json
{ "type": "object", "additionalProperties": false, "required": ["text"],
  "properties": {
    "text":    { "type": "string", "minLength": 1, "maxLength": 20000 },
    "kind":    { "type": "string", "enum": ["fact","idea","decision","plan","code","log","question"], "description": "Hint; classifier may refine" },
    "space":   { "type": "string" }, "project": { "type": "string" },
    "about":   { "type": "array", "items": { "type": "string" }, "description": "ObjectRefs this relates to (links rel=relates_to)" },
    "dedupe":  { "type": "boolean", "default": true, "description": "Skip if the same text was remembered in the last 24 h" } } }
```
Output: `{"ref":"rec_120344","seq":812233,"sealed_at":"…","seal":"verified","space":"space_2","duplicate_of":null,"undo":"act_77"}`.
Text: „Stored as rec_120344 (by AI, sealed 19:04). The user sees it under Inbox → From AI.“
Fehler: `WRITE_FORBIDDEN`, `SPACE_FORBIDDEN`, `INVALID_ARGUMENT` (Text enthält nur Secrets → nach
Redaction leer). Redaction (`04_import.md`) läuft vor dem Speichern; ersetzte Stellen werden in
`redacted: [{"type":"api_key","count":1}]` gemeldet.

##### `correct`
Lesson sofort anlegen, wenn der Mensch die KI korrigiert. Klasse `write`.
```json
{ "type": "object", "additionalProperties": false, "required": ["mistake","fix"],
  "properties": {
    "mistake": { "type": "string", "minLength": 3, "maxLength": 2000 },
    "fix":     { "type": "string", "minLength": 3, "maxLength": 2000 },
    "rule":    { "type": "string", "maxLength": 500, "description": "Imperative rule; generated from mistake+fix if omitted" },
    "applies_when": { "type": "string", "maxLength": 500 },
    "never_when":   { "type": "string", "maxLength": 500 },
    "severity": { "type": "string", "enum": ["low","med","high","critical"], "default": "med" },
    "project":  { "type": "string" },
    "evidence": { "type": "array", "items": { "type": "string" }, "description": "rec_ refs of the correction moment" } } }
```
Ablauf: Ähnliche aktive Lesson (Kosinus ≥ 0,86 auf der Regel) → **zusammenführen** statt neu
(`merged_into`), Konfidenz steigt, ab 3 Korrekturen `critical` (`05_gedaechtnis_recall.md`). Ohne
`rule` und im Modus „No AI“: Regel = „Do not: <mistake>. Instead: <fix>.“
Output: `{"lesson":"les_41","created":true,"merged_into":null,"severity":"med","rule":"…","record":"rec_…","seq":…,"undo":"act_…"}`.
Löst Event `lesson.created` aus (pinker Blitz). Beispiel:
`{"mistake":"Started a 4K render without asking","fix":"Ask before any render over 5 minutes","severity":"high"}`.

##### `decide`
Entscheidung festhalten. Klasse `write`.
```json
{ "type": "object", "additionalProperties": false, "required": ["title","decision","reasoning"],
  "properties": {
    "title": { "type": "string", "maxLength": 200 }, "decision": { "type": "string", "maxLength": 4000 },
    "reasoning": { "type": "string", "maxLength": 8000 },
    "alternatives": { "type": "array", "items": { "type": "object", "additionalProperties": false, "required": ["option"],
                      "properties": { "option": { "type": "string" }, "why_not": { "type": "string" } } } },
    "project": { "type": "string" }, "space": { "type": "string" },
    "supersedes": { "type": "string", "description": "dec_ ref this replaces" },
    "decided_at": { "type": "string", "description": "Defaults to now" } } }
```
Output: `{"decision":"dec_19","record":"rec_…","seq":…,"superseded":"dec_7"|null,"undo":"act_…"}`.
`supersedes` setzt beim alten `status = superseded` und Link `supersedes` (nie überschreiben).
Fehler: `NOT_FOUND` (supersedes), `CONFLICT` (bereits superseded).

##### `graph_neighbors`
Zusammenhänge abfragen. Klasse `read` · `ro`, `idem`.
```json
{ "type": "object", "additionalProperties": false, "required": ["id"],
  "properties": {
    "id": { "type": "string", "description": "Any ObjectRef or an entity name" },
    "depth": { "type": "integer", "minimum": 1, "maximum": 3, "default": 1 },
    "rels":  { "type": "array", "items": { "type": "string", "enum": ["mentions","derived_from","contradicts","supersedes","relates_to","part_of","caused","fixed_by"] } },
    "direction": { "type": "string", "enum": ["out","in","both"], "default": "both" },
    "limit": { "type": "integer", "minimum": 1, "maximum": 500, "default": 60 } } }
```
Output: `{"root":{ref,type,label},"nodes":[{ref,type,label,hub_score,space}],"edges":[{from,to,rel,weight}],"truncated":false}`.
Text: Adjazenzliste `note_88 —derived_from→ rec_8812`. Bei `depth` 3 werden pro Ebene die
`limit/depth` stärksten Kanten behalten.

##### `timeline`
Was ist wann passiert – für ein Objekt oder einen Zeitraum (beide Formen der Grundlage in einem Tool).
Klasse `read` · `ro`, `idem`.
```json
{ "type": "object", "additionalProperties": false,
  "properties": {
    "entity":  { "type": "string", "description": "Entity name or ent_ ref" },
    "project": { "type": "string" },
    "from": { "type": "string" }, "to": { "type": "string" },
    "granularity": { "type": "string", "enum": ["event","day","week","month"], "default": "event" },
    "include": { "type": "array", "items": { "type": "string", "enum": ["records","decisions","lessons","directions","outcomes","dead_ends","seals","notes"] }, "default": ["decisions","lessons","directions","outcomes","dead_ends","notes"] },
    "limit": { "type": "integer", "minimum": 1, "maximum": 500, "default": 100 }, "cursor": { "type": "string" } },
  "anyOf": [ { "required": ["entity"] }, { "required": ["project"] }, { "required": ["from"] } ] }
```
Output: `{"resolved_period":{from,to},"events":[{at, type, ref, title, author, seal}],"buckets":[{start, count, by_kind:{…}}]?, "next_cursor"}`.

##### `feedback`
Verstärkung (Grundlage §5.8). Klasse `write` (schreibt nur `recall_log.helpful` und Stärken,
**keinen** Ledger-Eintrag) · `idem`.
```json
{ "type": "object", "additionalProperties": false, "required": ["recall_id","helpful"],
  "properties": {
    "recall_id": { "type": "string", "pattern": "^recall_[0-9]+$" },
    "helpful": { "type": "boolean" },
    "items": { "type": "array", "items": { "type": "object", "additionalProperties": false, "required": ["ref","helpful"],
               "properties": { "ref": { "type": "string" }, "helpful": { "type": "boolean" } } } },
    "violated": { "type": "array", "items": { "type": "string" }, "description": "les_ refs the agent failed to follow" },
    "comment": { "type": "string", "maxLength": 1000 } } }
```
Output: `{"ok":true,"strength_changes":[{ref, from, to}]}`. Fehler: `NOT_FOUND`, `CONFLICT` (Recall
gehört einem anderen Client). Mehrfaches Feedback zum selben Recall überschreibt das vorige.

##### `directions`
Offene Ideen und Hypothesen. Klasse `read` · `ro`, `idem`.
```json
{ "type": "object", "additionalProperties": false,
  "properties": {
    "topic":  { "type": "string" },
    "status": { "type": "array", "items": { "type": "string", "enum": ["open","tested","held","failed","dropped"] }, "default": ["open"] },
    "kind":   { "type": "array", "items": { "type": "string", "enum": ["hypothesis","idea","question","plan"] } },
    "project": { "type": "string" }, "space": { "type": "string" },
    "sort": { "type": "string", "enum": ["relevance","oldest","newest"], "default": "relevance" },
    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "default": 20 } } }
```
Output: `{"directions":[{ref, statement, kind, status, first_seen, first_seq, seal, sources:[Citation], outcomes:[{seq, result, at}]}]}`.
Text pro Zeile: `- [open · since 2026-04-11 · sealed] What if the ledger …  [dir_5]`.

##### `dead_ends`
Was schon versucht wurde und warum es scheiterte. Klasse `read` · `ro`, `idem`.
```json
{ "type": "object", "additionalProperties": false, "required": ["topic"],
  "properties": { "topic": { "type": "string", "minLength": 1 }, "project": { "type": "string" },
                  "limit": { "type": "integer", "minimum": 1, "maximum": 50, "default": 10 } } }
```
Output: `{"dead_ends":[{ref, statement, reason, first_seen, sources:[Citation], similarity}]}`. Text beginnt mit
„Already tried and failed – do not suggest again without a new reason:“.

##### `record_outcome`
Ergebnis einer Direction zurückschreiben (neuer Ledger-Eintrag `op = outcome`, nie Änderung der Idee).
Klasse `write`.
```json
{ "type": "object", "additionalProperties": false, "required": ["direction_id","result"],
  "properties": {
    "direction_id": { "type": "string", "pattern": "^dir_[0-9]+$" },
    "result": { "type": "string", "enum": ["implemented","confirmed","refuted","dropped","partly"] },
    "summary": { "type": "string", "maxLength": 4000 },
    "evidence": { "type": "array", "items": { "type": "string" } },
    "dead_end": { "type": "object", "additionalProperties": false, "properties": { "reason": { "type": "string" } },
                  "description": "With result=refuted/dropped: also create a Dead End with this reason" } } }
```
Output: `{"outcome_seq":…,"direction":{ref,status},"dead_end":"dead_12"|null,"undo":"act_…"}`. Status-Abbildung:
implemented/confirmed → `held`, refuted → `failed`, dropped → `dropped`, partly → `tested`.

##### `prove`
Proof-Paket erzeugen (Format in `06_siegel_sicherheit.md`). Klasse `read` (Ergebnis bleibt lokal;
nichts verlässt den Mac) · nicht `idem` (neue Datei).
```json
{ "type": "object", "additionalProperties": false, "required": ["entry_id"],
  "properties": {
    "entry_id": { "type": "string", "description": "seq_, rec_ or a bare seq number" },
    "reveal_content": { "type": "boolean", "default": false },
    "out_dir": { "type": "string", "description": "Default ~/Downloads" },
    "include_pdf": { "type": "boolean", "default": true } } }
```
Output: `{"path":"~/Downloads/cortex-proof-seq812233.zip","bytes":41212,"seq":812233,"day":"2026-12-02","state":"stamped|sealed|open","stamps":[{service:"opentimestamps",status:"confirmed"},…],"reveals_content":false}`.
Ist der Tag noch offen (nicht versiegelt), wird nicht gewartet: `state: "open"`, Hinweis „proof will be
complete after tonight's seal; run again tomorrow“ — der Export enthält dann nur den Hash-Kettenpfad.
Fehler: `NOT_FOUND`, `NOT_FOUND` mit `forgotten: true` (Tombstone), `PATH_NOT_ALLOWED`.

#### 2.8.2 Suchen & fragen

##### `ask`
Frage nur an die eigene Akte, Antwort mit Belegen (Grundlage §10.8). Klasse `read` · `ro` · `open`
nur mit `world_knowledge`.
```json
{ "type": "object", "additionalProperties": false, "required": ["question"],
  "properties": {
    "question": { "type": "string", "minLength": 2, "maxLength": 4000 },
    "filters": { "$ref": "#/$defs/Filters" },
    "world_knowledge": { "type": "boolean", "default": false },
    "max_sources": { "type": "integer", "minimum": 1, "maximum": 50, "default": 12 },
    "show_in_window": { "type": "boolean", "default": false } } }
```
Ablauf: Recall (Budget 6.000) → Antwortmodell aus Settings (`05_gedaechtnis_recall.md`) → jede Aussage
mit `[n]`-Belegen. Spaces mit `local_only` werden nur an lokale Modelle gegeben. Modus „No AI“:
`mode: "extractive"` – die besten Passagen wörtlich, ohne Synthese.
Output: `{"answer":"…","mode":"generative|extractive","claims":[{text, sources:["rec_…"]}],"used":[Citation],"model":"…","tokens":{in,out},"cost":{…}}`.
Fehler: `BUDGET_EXCEEDED`, `UPSTREAM_ERROR`, `FEATURE_DISABLED` (keine KI und `require_ai`).

##### `find_files`
Dateien in der Akte finden (importierte Dateien, Datei-Records, in Gesprächen erwähnte Pfade).
Klasse `read` · `ro`, `idem`.
```json
{ "type": "object", "additionalProperties": false, "required": ["query"],
  "properties": {
    "query": { "type": "string" },
    "types": { "type": "array", "items": { "type": "string", "enum": ["pdf","docx","md","txt","csv","image","audio","code","other"] } },
    "mentioned": { "type": "boolean", "default": true, "description": "Also paths only mentioned in conversations" },
    "exists_only": { "type": "boolean", "default": false },
    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "default": 20 } } }
```
Output: `{"files":[{ref, path, name, type, bytes?, exists:boolean, first_seen, last_seen, mentions:int, conversations:[…max 5]}]}`.

##### `first_mention`
„Wann habe ich das zum ersten Mal erwähnt?“ Klasse `read` · `ro`, `idem`.
```json
{ "type": "object", "additionalProperties": false, "required": ["topic"],
  "properties": {
    "topic": { "type": "string" },
    "author": { "type": "string", "enum": ["human","any"], "default": "human" },
    "basis": { "type": "string", "enum": ["claimed","sealed"], "default": "claimed" },
    "candidates": { "type": "integer", "minimum": 1, "maximum": 10, "default": 3 } } }
```
Ablauf: semantische Suche (Schwelle 0,78) + FTS, sortiert nach Datum aufsteigend, die frühesten
`candidates` mit Ähnlichkeit. Output: `{"first":{Citation + similarity, seal, provable_since},"also":[…],"note":"Claimed date 2024-05-02 comes from a ChatGPT export; provable since 2026-11-30."}`.

##### `what_next`
„Woran sollte ich als Nächstes arbeiten?“ aus offenen Directions, aktiven Projekten, Fristen, Tasks.
Klasse `read` · `ro`.
```json
{ "type": "object", "additionalProperties": false,
  "properties": { "project": { "type": "string" }, "space": { "type": "string" },
                  "horizon_days": { "type": "integer", "minimum": 1, "maximum": 90, "default": 7 },
                  "limit": { "type": "integer", "minimum": 1, "maximum": 20, "default": 5 } } }
```
Output: `{"suggestions":[{title, why, score, refs:[…], kind:"direction|task|project|deadline|stale_note"}]}`.
Bewertung ohne KI möglich: Score = Frische × offene Belege × Frist-Nähe × (1 − Dead-End-Ähnlichkeit);
mit KI wird nur `why` umformuliert.

#### 2.8.3 Einträge lesen

##### `open_entry`
Klasse `read` · `ro`, `idem`.
```json
{ "type": "object", "additionalProperties": false, "required": ["id"],
  "properties": { "id": { "type": "string" },
                  "context": { "type": "integer", "minimum": 0, "maximum": 20, "default": 2, "description": "Neighbouring messages before/after" },
                  "versions": { "type": "boolean", "default": false },
                  "show_in_window": { "type": "boolean", "default": false } } }
```
Output: `{"entry":{ref, seq, speaker, author, reaction, kind, text, created_at, claimed_at, sealed_at, seal, space, project, conversation, source, redactions:[{type, count}]},"before":[…],"after":[…],"versions":[{seq, op, at, author}]}`.
Bei vergessenen Einträgen: `NOT_FOUND` mit `details: {"forgotten": true, "tombstone_seq": …, "forgotten_at": …}`.

##### `thread`
Ganzer Gesprächsfaden. Klasse `read` · `ro`, `idem`.
```json
{ "type": "object", "additionalProperties": false, "required": ["id"],
  "properties": { "id": { "type": "string", "description": "rec_ or conv_" },
                  "machine_output": { "type": "string", "enum": ["full","short","omit"], "default": "short" },
                  "limit": { "type": "integer", "minimum": 1, "maximum": 500, "default": 200 }, "cursor": { "type": "string" } } }
```
Output: `{"conversation":{ref, title, source, started_at, model, project},"messages":[{ref, speaker, author, reaction, text, created_at}],"next_cursor"}`.
`short` kürzt `machine`-Records (Tool-Ausgaben) auf 300 Zeichen. Text-Form:
`[you 19:02] …` / `[ai:claude-opus · kept] …` / `[tool] …`.

##### `replies`
Was auf einen Eintrag folgte (direkte Antworten und spätere Bezüge). Klasse `read` · `ro`, `idem`.
```json
{ "type": "object", "additionalProperties": false, "required": ["id"],
  "properties": { "id": { "type": "string" },
                  "scope": { "type": "string", "enum": ["thread","everywhere"], "default": "thread" },
                  "limit": { "type": "integer", "minimum": 1, "maximum": 100, "default": 20 } } }
```
Output: `{"replies":[Citation + {relation:"next_in_thread|quoted|links_to|derived"}]}`.

##### `preview_file`
Vorschau einer Datei der Akte (Text-Auszug, Seitenangaben bei PDF). Klasse `read` · `ro`, `idem`.
```json
{ "type": "object", "additionalProperties": false, "required": ["id"],
  "properties": { "id": { "type": "string", "description": "rec_ of a file record, or a path inside the record" },
                  "pages": { "type": "string", "pattern": "^[0-9]+(-[0-9]+)?$" },
                  "max_chars": { "type": "integer", "minimum": 200, "maximum": 20000, "default": 4000 } } }
```
Output: `{"file":{path, type, bytes, pages?},"excerpt":"…","truncated":true}`. Bilder: OCR-Text, kein Binärinhalt.

#### 2.8.4 Einträge ändern

##### `edit_entry`
Neue datierte Version (`op = amend`, `refers_to_seq` = Vorgänger); das Original bleibt
(Grundlage §5.10 Punkt 7). Klasse `write`.
```json
{ "type": "object", "additionalProperties": false, "required": ["id","text"],
  "properties": { "id": { "type": "string" }, "text": { "type": "string", "minLength": 1, "maxLength": 50000 },
                  "reason": { "type": "string", "maxLength": 500 },
                  "expected_seq": { "type": "integer", "description": "Optimistic lock: latest version seq the caller saw" } } }
```
Regeln: Ein Agent darf nur Einträge mit `author = machine` ändern, die **er selbst** geschrieben hat,
oder abgeleitete Objekte. Worte des Menschen ändert ein Agent nie direkt: Der Aufruf auf einen
`human`-Eintrag erzeugt stattdessen einen **Korrekturvorschlag** in der Inbox
(`status: "proposed"`), den der Mensch mit einem Klick übernimmt (dann `amend` mit `author = human`,
`via = <client>`). Talk-to-it in der App („This is wrong, it should say 400“) läuft über denselben
Handler, dort ist der Mensch selbst der Auslöser und die Änderung wird sofort angewendet.
Output: `{"status":"amended|proposed","new_seq":…,"previous_seq":…,"inbox_item":…|null,"undo":"act_…"}`.
Fehler: `CONFLICT` (`expected_seq` veraltet), `LEDGER_IMMUTABLE` (Tombstone), `WRITE_FORBIDDEN`.

#### 2.8.5 Notes, Ordner, Tagging

Ordner, Schemas und Läufe sind Objekte aus `03_datenmodell.md` / `05_gedaechtnis_recall.md`; hier nur
die Türen. Alle Änderungen sind abgeleitete Schichten (die Worte des Menschen bleiben unberührt) und
tragen `created_by = <client>`, Modell, Schema, Lauf.

| Tool | Klasse · Annot. | Input (alle `additionalProperties: false`) | Output | Besondere Fehler |
|---|---|---|---|---|
| `read_note` | read · ro idem | `{path?: string, title?: string, id?: string}` (eins davon; `path` relativ zum Vault) – liest die **Markdown-Datei** wörtlich, auch Notes, die nur im Vault liegen und nie von CORTEX erzeugt wurden | `{path, frontmatter:{…}, body_md, modified_at, ref?: "note_…", authored_by:"human|machine|mixed"}` | `NOT_FOUND`, `PATH_NOT_ALLOWED` (ausserhalb Vault) |
| `propose_folders` | read · ro | `{scope?: Filters, max_folders?: int 3–60 = 20, style?: "projects"|"themes" = "projects"}` | `{proposal:"run_…", folders:[{name, description, entries:int, examples:[Citation ≤3], merges_existing?:[folder_…]}], unfiled_after:int}` – nur Vorschlag, nichts wird angelegt | `BUDGET_EXCEEDED`, `NEEDS_CONFIRMATION` bei KI-Kosten > 0 |
| `make_folder` | write | `{name: string 1–80, description?: string, parent?: folder_…, from_proposal?: {proposal, index}, file_now?: bool = true}` | `{folder:"folder_…", filed:int, undo}` | `CONFLICT` (Name existiert), `WRITE_FORBIDDEN` |
| `file_entries` | write | `{ids: ObjectRef[1–5000], folder: string, mode?: "add"|"move" = "move"}` | `{filed:int, skipped:[{ref, reason}], undo}` | `NEEDS_CONFIRMATION` ab 500, `SPACE_FORBIDDEN` pro ID → `skipped` |
| `merge_folders` | write | `{a: string, b: string, keep_name?: "a"|"b"|string}` | `{folder, moved:int, undo}` – „nichts wird neu abgelegt“: nur Zuordnungen werden umgehängt, Event für die Tropfen-Animation | `CONFLICT` (bereits zusammengeführt), `NEEDS_CONFIRMATION` ab 500 |
| `refresh_stale_notes` | write | `{notes?: note_…[], limit?: int 1–200 = 25, dry_run?: bool = false, confirm_token?, wait_for_confirmation?: bool}` | `{updated:[{ref, new_sources:int, diff_lines:int, version}], skipped:[…], estimate?}` – jede Aktualisierung nennt die Records, aus denen sie stammt | `NEEDS_CONFIRMATION`, `BUDGET_EXCEEDED` |
| `propose_schemas` | read · ro | `{scope?: Filters, max?: int 1–10 = 5}` | `{schemas:[{name, labels:[{label, description}], why, sample_fit:0–1}]}` | `BUDGET_EXCEEDED` |
| `run_schema` | write | `{schema: string (schema_… oder Name oder Inline-Definition {name, labels[]}), scope: Filters, sample?: int 10–500 (Stichprobe statt Volllauf), model?: string, confirm_token?, wait_for_confirmation?: bool}` | erst `needs_confirmation` (§2.5), dann `{run:"run_…", job:"job_…", status:"queued"}`; Fortschritt über `import_status`-artige Abfrage `import_status({job})` | `NEEDS_CONFIRMATION`, `CONFIRMATION_EXPIRED`, `BUDGET_EXCEEDED` |
| `compare_runs` | read · ro idem | `{a: run_…, b: run_…, limit?: int = 50}` | `{agreement:0–1, cohen_kappa, per_label:[{label, a:int, b:int, both:int}], disagreements:[{ref, a_label, b_label, excerpt}]}` | `CONFLICT` (Läufe mit verschiedenen Schemas: nur `per_label` über gemeinsame Labels, `warnings`) |
| `coverage` | read · ro idem | `{schema: string, scope?: Filters}` | `{schema, total:int, tagged:int, percent:82.4, by_label:[{label, count}], untagged_examples:[Citation ≤5]}`; Text „82 % tagged (15,201 of 18,432)“ | `NOT_FOUND` |

`run_schema` ohne `sample` bei einem selbst geschriebenen Schema, das noch nie an einer Stichprobe lief,
liefert `INVALID_ARGUMENT` mit Hinweis „test it on a sample first“ (Grundlage §5.9b).

#### 2.8.6 Fenster steuern

Diese Tools steuern die laufende App über das Event `ui.command` (§1.4). Klasse `meta`, ausser
`highlight`/`read_window` mit Inhalten (`read`). Voraussetzung `agents.<client>.ui_control = true`, sonst
fehlen sie in `tools/list`. Läuft die App nicht und ist `launch_if_closed` (Standard `true`), startet der
Dienst sie mit `open -g -a CORTEX` und wartet bis 5 s auf `ui.ready`; sonst `APP_NOT_RUNNING`.
Jede Aktion erscheint als dünnes Banner oben im Canvas („Claude Code is showing your thesis, last
spring“) mit **Undo** (`08_design_bildschirme.md`) und liefert eine `undo`-ID.

Gültige `view`-Namen (aus Grundlage §10/§11, Feinheiten in `08_design_bildschirme.md` und
`09_visualisierung_animation.md`): Formen `anatomy, grid, ribbon, wheel, spheres, shells, clusters, folders`;
Answers `stream, flow, chord, clock, calendar, returns, lifelines, balance, waves, columns, bars, ranks, quiet, strata, seals, origins, directions`;
Seiten `today, notes, write, lessons, inbox, ledger, timeline, recall_log, memory_inspector, directions_page, collections, canvas, studio, research, reader, tasks, journal, settings`.

| Tool | Input | Output |
|---|---|---|
| `show_view` | `{name: view (enum oben), params?: {dimension?: "2d"|"3d", arrangement?: 0–1, colour?: "none"|"space"|"kind"|"speaker"|"age", size?: "entries"|"links"|"hub", axes?: {around?, rings?, clusters_by?, then_by?, across?, down?, stacked?, order?}, filters?: Filters, select?: ObjectRef}, banner?: string ≤120, launch_if_closed?: bool}` | `{shown: view, undo, banner}` |
| `build_table` | `{across: Axis, down: Axis, filter?: Filters, form?: "table"|"columns"|"bars"|"heatmap"|"waves"|"dots" = "table", scale?: "linear"|"log", smoothing?: 0–1, save_as?: string}`; `Axis` = `"time:month"|"time:week"|"time:day"|"folder"|"project"|"space"|"hub"|"source"|"speaker"|"kind"|"author"|"tag:<schema>"` | `{shown:"table_builder", cells:[[…]] (max 60×60, zusätzlich als Daten für Agenten ohne Fenster), saved_table?: id, undo}` – funktioniert auch bei geschlossenem Fenster (dann nur Daten, `shown: null`) |
| `highlight` | `{query?: string, ids?: ObjectRef[≤5000], mode?: "add"|"replace"|"clear" = "replace", searchlight?: bool = true}` (genau eins von `query`/`ids` ausser bei `clear`) | `{highlighted:int, hidden:int, undo}` |
| `set_period` | `{from: string, to: string, basis?: "claimed"|"sealed"}` – gilt für alle Ansichten | `{resolved_period:{from,to}, entries_in_period:int, undo}` |
| `open_timeline` | `{date: string, project?: string, zoom?: "day"|"week"|"month"}` | `{shown:"timeline", resolved_date, undo}` |
| `read_window` | `{include_visible_ids?: bool = false}` | Zustand aus `PUT /api/ui/state`: `{window:"open|closed|hidden", view, params, period, selection:[ObjectRef ≤50], highlighted:int, panel:"detail|your_ai|none", detail?:{ref, title}, banner?, visible_ids?: [≤2000], updated_at}`; mit Inhalten (Titel/Auszüge) nur nach Freigabe, sonst nur Zahlen/Namen von Ansichten |
| `undo` | `{action?: "act_…", client_scope?: "mine"|"any" = "mine"}` | `{undone: "act_…", kind, restored:{…}, ledger_seq?: int}` |

`undo` ohne `action` macht die letzte rückgängig machbare Aktion **dieses Clients** rückgängig
(`any` nur für die eigene KI der App). Rückgängig machbar (Tabelle `undo_actions`): `show_view`,
`build_table`, `highlight`, `set_period`, `open_timeline`, `make_folder`, `file_entries`,
`merge_folders`, `edit_entry` (neuer `amend` mit dem vorigen Text, das Ledger wächst weiter),
`remember`/`correct`/`decide`/`record_outcome` (innerhalb 24 h: Status `retracted` + Ledger-Eintrag
`amend` „retracted by <client>“; der Inhalt bleibt in der Akte, bis der Mensch „Forget“ wählt),
`mark_not_mine`, `add_exclusion`. **Nicht** rückgängig: `prove`, `backup`, `timestamp`, `import`
(dafür „Forget source“), `run_schema` (dafür Lauf verwerfen in der App) → `NOT_UNDOABLE`.
Die App spielt beim Undo die Animation rückwärts (`09_visualisierung_animation.md`).

#### 2.8.7 Akte pflegen (Klasse `admin`, ausser wo vermerkt)

| Tool | Input | Output | Fehler / Regeln |
|---|---|---|---|
| `import` | `{path?: string, source?: "auto"|"claude_code"|"claude_ai"|"chatgpt"|"gemini"|"codex"|"cursor"|"windsurf"|"antigravity"|"markdown"|"obsidian"|"apple_notes"|"notion"|"evernote"|"day_one"|"kindle"|"readwise"|"whatsapp"|"telegram"|"slack"|"discord"|"voice_memos"|"file"|"url" = "auto", url?: string, content_base64?, filename?, whose_words?: "mine"|"mixed"|"others", watch?: bool = false, process?: "record_only"|"full" = "full", confirm_token?}` | `{job:"job_…", detected_source, estimate:{files, records, duration_s, ai_cost?}, status:"queued"|"needs_confirmation"}` | Parser und Abläufe in `04_import.md`. `PATH_NOT_ALLOWED`; `INVALID_ARGUMENT` bei unbekanntem Format (`details.tried:[…]`); `process: full` mit KI-Kosten → §2.5. Bei `source: url` ist das Tool `open` (holt eine Webseite). |
| `import_status` (Klasse `meta`) | `{job?: "job_…", type?: string, active_only?: bool = true, limit?: int = 20}` | `{jobs:[{job, type, status:"queued|running|paused|done|failed|cancelled", progress:0–1, label, done:int, total:int, eta_s, error?, created_at, started_at, finished_at}]}` | Gilt für alle Jobs (Import, Schema-Lauf, Notes-Refresh, Re-Embedding) |
| `add_exclusion` | `{rule: {type: "source"|"folder"|"project"|"keyword"|"conversation"|"app"|"regex", value: string, scope?: "future"|"future_and_past" = "future"}, reason?: string}` | `{exclusion:"excl_…", affected_existing:int, undo}` | `future_and_past` blendet Bestehendes aus Graph/Suche/Notes aus (wie „Not mine“, kein Löschen; Löschen nur per Forget in der App) |
| `mark_not_mine` | `{conversation: "conv_…" | "rec_…", note?: string}` | `{conversation, hidden_records:int, notes_affected:int, ledger_seq, undo}` | Ledger bekommt eine datierte Notiz (`04_import.md`); Notes werden per Job neu verdichtet |
| `backup` (Klasse `outbound` wenn Ziel ausserhalb des Macs, sonst `admin`) | `{target?: "default"|string (Ordner), include?: ["db","vault","proofs","config"], encrypt?: bool = true}` | `{job, path, bytes_estimate}` | `FEATURE_DISABLED`, solange Backup in Settings aus ist (Grundlage §7: „nur, wenn der Mensch sie eingeschaltet hat“) |
| `timestamp` (Klasse `outbound`) | `{block?: "blk_…" | date, services?: ["opentimestamps","rfc3161"]}` – ohne `block`: alle versiegelten, ungestempelten Blöcke | `{submitted:[{block, service, status:"pending|confirmed"}]}` | `FEATURE_DISABLED` solange Zeitstempel aus; nur der Fingerprint verlässt den Mac (`06_siegel_sicherheit.md`) |

#### 2.8.8 Spezial

##### `check_resume`
Lebenslauf Punkt für Punkt gegen die Akte prüfen. Klasse `read`.
```json
{ "type": "object", "additionalProperties": false,
  "properties": {
    "file": { "type": "string", "description": "Path to PDF, DOCX, MD or TXT" },
    "content_base64": { "type": "string" }, "filename": { "type": "string" },
    "text": { "type": "string", "maxLength": 100000 },
    "suggest_missing": { "type": "boolean", "default": true },
    "show_in_window": { "type": "boolean", "default": false } },
  "oneOf": [ { "required": ["file"] }, { "required": ["content_base64","filename"] }, { "required": ["text"] } ] }
```
Ablauf: Datei lesen (PDF/DOCX-Extraktion aus `04_import.md`), in Aussagen zerlegen (Zeile/Bullet =
Aussage, mit KI besser segmentiert), pro Aussage Hybrid-Suche + (mit KI) Bewertung.
Status: `backed` (≥ 2 unabhängige Belege, mind. einer `human`), `thin` (1 Beleg oder nur Maschine),
`unbacked` (nichts gefunden), plus `missing_from_resume` (häufige, belegte Projekte/Fähigkeiten, die
nicht im Lebenslauf stehen, nur mit `suggest_missing`).
Output: `{"items":[{"claim":"Led migration to Tauri","status":"backed","evidence":[Citation],"earliest":"2026-03-04","provable_since":"…"}],"missing_from_resume":[{"topic","evidence":[…]}],"summary":{"backed":12,"thin":4,"unbacked":3}}`.
Die Datei selbst wird **nicht** importiert, ausser der Mensch tut es ausdrücklich.

### 2.9 Resources

| URI | MIME | Inhalt | Abo |
|---|---|---|---|
| `cortex://lessons` | `text/markdown` | alle aktiven Lessons, nach Schwere, je Zeile Regel + when/not-when + Ref | ja, `notifications/resources/updated` bei neuer/geänderter Lesson |
| `cortex://preferences` | `text/markdown` | aktive Preferences (global + nach Space/Projekt gruppiert) | ja |
| `cortex://project/{name}` (Template) | `text/markdown` | Projekt-Brief: Stand, offene Punkte, Decisions, critical Lessons, Dead Ends, letzte Aktivität (gleiches Format wie der SessionStart-Hook, §3.3) | ja |
| `cortex://note/{id}` (Template) | `text/markdown` | Note-Body mit Frontmatter | ja |
| `cortex://entry/{id}` (Template) | `text/markdown` | ein Eintrag mit Authorship-Kopf | nein |
| `cortex://brief/today` | `text/markdown` | Morning Brief (`02_superset_funktionen.md`) | ja (einmal täglich) |

`resources/list` liefert die festen URIs, `resources/templates/list` die Templates mit
`completions` für `{name}`. Lesen unterliegt Freigabe und Space-Rechten wie `read`-Tools. Abo-Updates
werden mit 2 s Entprellung gesendet. Annotation `audience: ["assistant"]`, `priority: 1.0` für
`cortex://lessons`.

### 2.10 Prompts

| Name | Argumente | Liefert |
|---|---|---|
| `start_with_memory` | `project?` (Completion), `task?` | `messages: [{role:"user", content:{type:"text", text: "<cortex_memory …>…</cortex_memory>\n\nUse the memory above. Follow every LESSON. Do not re-open DECISIONS unless I ask. Task: {task}"}}]` – Kontext aus `recall(task, project)` mit Budget 2.500 |
| `review_against_lessons` | `diff_or_plan` (Pflicht) | Nachricht, die den Plan/Diff gegen `lessons_for` stellt und um eine Prüfung Regel für Regel bittet |
| `wrap_up_session` | `summary?` | Nachricht, die den Agenten bittet, Entscheidungen per `decide`, Korrekturen per `correct` und offene Ideen per `remember(kind:"idea")` abzulegen |

In Claude Code erscheinen Prompts als Slash-Befehle (`/mcp__cortex__start_with_memory`) **[prüfen]**.

### 2.11 Weitere Protokoll-Funktionen

- **Progress**: Lange Tools (`import`, `run_schema` mit `wait`, `prove` bei grossen Tagen, Wartezeit auf
  Freigabe) senden `notifications/progress` mit `progress`, `total`, `message`.
- **Cancellation**: `notifications/cancelled` bricht den laufenden Handler ab (Tokio-`CancellationToken`);
  gestartete Jobs laufen weiter, nur das Warten endet.
- **Logging**: `logging/setLevel` wird akzeptiert; der Server sendet nur `warning`/`error` als
  `notifications/message` (ohne Inhalte der Akte).
- **Ping**: beantwortet; Server pingt HTTP-Sessions alle 60 s über den GET-Strom.
- **Sampling** wird nicht benutzt (CORTEX ruft nie das Modell des Clients auf).

### 2.12 Ein-Klick-Einrichtung und Copy Config

**Erkennung** (Set-Up-Bildschirm §8.9 und Settings → AI agents → „Find agents“):

| Agent | erkannt an | Config-Ziel | Weg |
|---|---|---|---|
| Claude Code | `~/.claude/` existiert oder `claude` im `PATH` | User-Scope | bevorzugt `claude mcp add --scope user …` (CLI schreibt selbst), sonst `~/.claude.json` → `mcpServers` |
| Claude Desktop | `/Applications/Claude.app` | `~/Library/Application Support/Claude/claude_desktop_config.json` | JSON-Merge |
| Codex CLI | `~/.codex/` oder `codex` im `PATH` | `~/.codex/config.toml` | `toml_edit` (Kommentare bleiben) |
| Gemini CLI | `~/.gemini/settings.json` oder `gemini` im `PATH` | `~/.gemini/settings.json` | JSON-Merge |
| Antigravity | `/Applications/Antigravity.app` | `~/.gemini/antigravity/mcp_config.json` **[prüfen]** | JSON-Merge |
| Cursor | `/Applications/Cursor.app` oder `~/.cursor/` | `~/.cursor/mcp.json` | JSON-Merge |
| Windsurf | `/Applications/Windsurf.app` | `~/.codeium/windsurf/mcp_config.json` | JSON-Merge |
| VS Code | `/Applications/Visual Studio Code.app` | `~/Library/Application Support/Code/User/mcp.json` (Schlüssel `servers`) **[prüfen]** | JSONC-Merge (`jsonc-parser`, Kommentare bleiben) |

**Ablauf pro Agent:** (1) Datei lesen (fehlt sie: neu anlegen); (2) Sicherung nach
`backups/config/<client>/<zeit>.bak`; (3) neue Fassung im Speicher erzeugen – nur der Schlüssel
`cortex` wird hinzugefügt/ersetzt, nichts anderes berührt; (4) **Diff anzeigen** (Unified Diff,
`similar`-Crate, im Mono-Look) und auf **Apply** warten; (5) atomar schreiben (Temp-Datei + `rename`,
Rechte der Originaldatei übernehmen); (6) erneut lesen und parsen (Validierung); (7) Eintrag in
`config_installs`. Schlägt (6) fehl: Sicherung zurückspielen, Fehler anzeigen. **Remove** entfernt
genau den eingetragenen Schlüssel (Vergleich mit dem gespeicherten Hash des eingefügten Blocks; hat
der Mensch ihn geändert, wird nachgefragt). Läuft der Agent gerade, zeigt CORTEX „restart Claude
Desktop to connect“.

**Snippets** (Copy Config; `<BIN>` = `~/Library/Application Support/CORTEX/bin/cortex` als absoluter
Pfad ausgeschrieben, `<TOKEN>` = neues Client-Token, `<PORT>` = aktueller API-Port):

Claude Code (stdio, empfohlen):
```bash
claude mcp add --scope user --transport stdio cortex -- "<BIN>" mcp --client claude-code
```
Claude Code (HTTP):
```bash
claude mcp add --scope user --transport http cortex http://127.0.0.1:<PORT>/mcp --header "Authorization: Bearer <TOKEN>"
```
Claude Desktop (`claude_desktop_config.json`):
```json
{ "mcpServers": { "cortex": { "command": "<BIN>", "args": ["mcp", "--client", "claude-desktop"] } } }
```
Codex CLI (`~/.codex/config.toml`):
```toml
[mcp_servers.cortex]
command = "<BIN>"
args = ["mcp", "--client", "codex"]
startup_timeout_sec = 20
tool_timeout_sec = 60
```
Gemini CLI (`~/.gemini/settings.json`) und Antigravity (`mcp_config.json`):
```json
{ "mcpServers": { "cortex": { "command": "<BIN>", "args": ["mcp", "--client", "gemini-cli"], "timeout": 60000 } } }
```
Cursor (`~/.cursor/mcp.json`), stdio oder HTTP:
```json
{ "mcpServers": { "cortex": { "command": "<BIN>", "args": ["mcp", "--client", "cursor"] } } }
{ "mcpServers": { "cortex": { "url": "http://127.0.0.1:<PORT>/mcp", "headers": { "Authorization": "Bearer <TOKEN>" } } } }
```
Windsurf (`mcp_config.json`):
```json
{ "mcpServers": { "cortex": { "command": "<BIN>", "args": ["mcp", "--client", "windsurf"] } } }
```
VS Code (`mcp.json`):
```json
{ "servers": { "cortex": { "type": "stdio", "command": "<BIN>", "args": ["mcp", "--client", "vscode"] } } }
```
Generisch (jeder Client mit Streamable HTTP): URL `http://127.0.0.1:<PORT>/mcp`, Header
`Authorization: Bearer <TOKEN>`. Exakte Feldnamen (`url` vs. `serverUrl` vs. `httpUrl`, Timeout-Felder)
pro Client **[prüfen]**; die Vorlagen liegen als Daten in `crates/cortex-tools/src/clients/templates/`
und haben je einen Golden-File-Test.

Zusätzlich optional: **Claude-Code-Plugin** `cortex` (Ordner `integrations/claude-code-plugin/` mit
`.claude-plugin/plugin.json`, `.mcp.json` und `hooks/hooks.json`), damit Hooks + MCP in einem Schritt per
`/plugin install` kommen, und eine **Claude-Desktop-Erweiterung** (`.mcpb`). Beide **[prüfen]**, Set-Up
benutzt standardmässig den direkten Weg oben.

---

## 3. Claude-Code-Hooks (automatisches Erinnern)

### 3.1 Prinzip

Es gibt **keine Skriptdateien** in Shell, Python oder Node: Jeder Hook ist ein Aufruf des
Rust-Binarys `cortex hook <event>` (Startzeit ≈ 3–5 ms, keine Laufzeitumgebung nötig, signiert wie
die App). Ablauf jedes Hooks:

1. stdin vollständig lesen (max. 1 MB, sonst abbrechen → Exit 0 ohne Ausgabe).
2. JSON parsen (fehlertolerant: unbekannte Felder ignorieren).
3. UDS-Anfrage `POST /api/hooks/<event>` an cortexd mit dem Hook-JSON + `client = "claude-code"`;
   harte Frist auf Client-Seite **250 ms** (Verbindung + Antwort), der Dienst selbst plant mit 200 ms.
4. Antwort des Dienstes ist schon das fertige stdout-JSON → ausgeben, Exit 0.
5. **Bei jedem Fehler** (Dienst aus, Frist, Parse-Fehler, Panik): nichts auf stdout, Exit 0, eine Zeile in
   `~/Library/Logs/CORTEX/hooks.log` (Event, Fehlerart, Dauer – nie Prompt-Inhalt). Panics werden mit
   `std::panic::catch_unwind` abgefangen. Der Hook startet den Dienst **nicht** (das kostet Sekunden),
   sondern schickt nur, wenn er nicht erreichbar ist, ein nicht-blockierendes
   `launchctl kickstart` im Hintergrund (`spawn`, nicht `wait`).

Exit-Code ist **immer 0**. Exit 2 (der in Claude Code blockiert bzw. Prompts verwirft) wird nie benutzt,
`decision: "block"` nie ausgegeben, `continue: false` nie gesetzt. So kann CORTEX die KI nie blockieren
(Grundlage §7.1).

Zeitbudget (p95, gemessen im Test 18): gesamt < 300 ms, davon Recall < 200 ms. Liegt der Recall über
der Frist, liefert der Dienst, was bis dahin gepackt ist (Lessons kommen zuerst, sie liegen in einem
In-Memory-Cache pro Projekt, Aktualisierung bei `lesson.created`).

### 3.2 Eingabe von Claude Code (stdin)

Gemeinsame Felder: `session_id`, `transcript_path`, `cwd`, `hook_event_name`, `permission_mode`.
Ereignisspezifisch: `SessionStart.source` (`startup|resume|clear|compact`), `UserPromptSubmit.prompt`,
`PreToolUse.tool_name`, `.tool_input`, `.tool_use_id`, `Stop.stop_hook_active`, `SessionEnd.reason`
(`clear|logout|prompt_input_exit|other`). Umgebungsvariable `CLAUDE_PROJECT_DIR` wird mitgeschickt,
falls gesetzt. **[prüfen]** Feldliste gegen die aktuelle Hooks-Referenz; der Parser ist mit
`#[serde(default)]` tolerant.

**Projekt-Erkennung** (für alle Hooks gleich): `cwd` → Git-Root (Suche nach `.git` aufwärts, max. 8
Ebenen) → Abgleich mit `projects` (Pfad-Zuordnung aus dem Claude-Code-Import, `04_import.md`), sonst
neues Projekt-Vorschlag in der Inbox, Recall dann ohne Projekt.

### 3.3 `SessionStart` → Projekt-Brief

Dienst baut den Brief (Budget `hooks.session_start.budget_tokens`, Standard 1.500):

```
<cortex_memory project="cortex" generated="2026-12-02T19:04:11+01:00" source="session_start">
PROJECT: cortex — last active 2026-12-01 · 3 open points
LESSONS (must follow):
- [critical] Before long renders, ask first. (corrected 3×, last 2026-11-28) [les_4]
- [high] Never run tauri-driver on macOS; use Playwright against the dev server. [les_19]
DECISIONS: Tauri 2 instead of Electron (2026-03-04) [dec_7] · one writer: the service owns the DB [dec_11]
OPEN: notarization needs an Apple Developer account [dir_22] · …
DEAD ENDS: … [dead_3]
</cortex_memory>
```

stdout:
```json
{ "hookSpecificOutput": { "hookEventName": "SessionStart", "additionalContext": "<cortex_memory …>…</cortex_memory>" } }
```
Bei `source = compact` wird der Brief erneut eingespielt (der Kontext wurde zusammengefasst), bei
`resume` nur, wenn seit dem letzten Brief dieser Session neue critical Lessons dazukamen.
Ist Claude Code noch nicht freigegeben (§2.3): kein Kontext, stattdessen einmal pro Tag
`{"systemMessage": "CORTEX: allow Claude Code in the CORTEX menu bar to use your memory."}` und
Freigabe-Anfrage an die App. **[prüfen]** ob `systemMessage` bei SessionStart angezeigt wird.

### 3.4 `UserPromptSubmit` → Recall zum Prompt

- Übersprungen (leere Ausgabe): Prompt < 12 Zeichen, beginnt mit `/` (Slash-Befehl) oder `#`, oder ist
  identisch mit dem vorigen Prompt der Session.
- `recall(query = prompt, project, budget = hooks.prompt.budget_tokens = 1.200)`.
- **Entdoppeln pro Session**: Der Dienst merkt sich je `session_id` (im Speicher, 24 h) die schon
  eingespielten Refs. Bereits gelieferte Lessons/Decisions werden nicht wiederholt, sondern als eine
  Zeile „(4 lessons from session start still apply)“ erwähnt. Neue Treffer kommen vollständig.
- Leeres Ergebnis → keine Ausgabe (kein leerer Block).
- stdout: `{"hookSpecificOutput":{"hookEventName":"UserPromptSubmit","additionalContext":"<cortex_memory … source=\"prompt\">…</cortex_memory>"}}`.
- Eintrag in `recall_log` mit `surface = "hook"`, `session_id`; Events für das „KI denkt“-Leuchten.
- Maximale Länge des Kontexts 9.000 Zeichen **[prüfen]** Obergrenze für Hook-Ausgaben in Claude Code.

### 3.5 `PreToolUse` (optional, standardmässig aus)

Matcher: `Bash|Write|Edit|MultiEdit|NotebookEdit` (einstellbar). Der Dienst bildet aus
`tool_name` + gekürztem `tool_input` (Befehl, Dateipfad, max. 500 Zeichen) eine Anfrage an
`lessons_for(tool = …, files = …, min_severity = hooks.pre_tool.min_severity = "high")`. Zusätzlich
einfache Regeln ohne Modell: Lessons mit `applies_when` vom Typ `command_pattern` (Regex, z. B.
`\brm\s+-rf\b`) werden direkt gegen den Befehl geprüft (< 1 ms).

Ausgabe nur bei Treffer, Modus `hooks.pre_tool.mode`:
- `context` (Standard): `{"hookSpecificOutput":{"hookEventName":"PreToolUse","additionalContext":"CORTEX lesson [critical]: Never run rm -rf without asking first. [les_4]"}}`
  **[prüfen]** ob `additionalContext` bei PreToolUse unterstützt wird; falls nicht, fällt CORTEX auf
  `permissionDecision: "allow"` mit `permissionDecisionReason` zurück (Grund wird dem Modell gezeigt)
  oder gibt nichts aus – nie `deny`.
- `ask`: `{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"ask","permissionDecisionReason":"CORTEX lesson: …"}}` – der Mensch entscheidet in Claude Code; das ist eine
  Rückfrage, keine Blockade, und nur für Lessons mit `severity = critical`.
Jeder Treffer zählt `lessons.times_triggered` hoch und erzeugt `recall_log`-Zeile.

### 3.6 `Stop`

Bei jedem Ende einer Antwort von Claude: fire-and-forget `POST /api/hooks/stop`
(`{session_id, transcript_path}`), der Dienst liest die Transkriptdatei ab dem gespeicherten
Byte-Offset nach (falls der Watcher sie noch nicht hat) und reiht `lessons.detect` für die letzten
Turns mit niedriger Priorität ein. Keine Ausgabe. Wenn `stop_hook_active = true`: sofort Exit 0.
Ziel < 20 ms.

### 3.7 `SessionEnd`

`POST /api/hooks/session_end` mit `reason`; der Dienst importiert das Transkript vollständig,
reiht `lessons.detect` (ganze Session, hohe Priorität), `directions.detect` und die Prüfung
„Lesson befolgt/verletzt“ ein (`05_gedaechtnis_recall.md`). Keine Ausgabe (wird von Claude Code
ohnehin ignoriert).

### 3.8 Installation und Deinstallation

Knopf in Settings → AI agents → Claude Code → **Install hooks** (auch Teil von Set Up), CLI
`cortex hooks install [--events session-start,prompt,pre-tool,stop,session-end] [--scope user|project] [--yes]`.

Ziel: `~/.claude/settings.json` (Scope `user`) bzw. `<repo>/.claude/settings.json` (Scope `project`).
Einzufügender Block (Pfad ausgeschrieben, in Anführungszeichen wegen Leerzeichen in „Application Support“):

```json
{
  "hooks": {
    "SessionStart":     [ { "matcher": "startup|resume|clear|compact",
                            "hooks": [ { "type": "command", "command": "\"$HOME/Library/Application Support/CORTEX/bin/cortex\" hook session-start", "timeout": 5 } ] } ],
    "UserPromptSubmit": [ { "hooks": [ { "type": "command", "command": "\"$HOME/Library/Application Support/CORTEX/bin/cortex\" hook prompt", "timeout": 3 } ] } ],
    "PreToolUse":       [ { "matcher": "Bash|Write|Edit|MultiEdit|NotebookEdit",
                            "hooks": [ { "type": "command", "command": "\"$HOME/Library/Application Support/CORTEX/bin/cortex\" hook pre-tool", "timeout": 2 } ] } ],
    "Stop":             [ { "hooks": [ { "type": "command", "command": "\"$HOME/Library/Application Support/CORTEX/bin/cortex\" hook stop", "timeout": 2 } ] } ],
    "SessionEnd":       [ { "hooks": [ { "type": "command", "command": "\"$HOME/Library/Application Support/CORTEX/bin/cortex\" hook session-end", "timeout": 5 } ] } ]
  }
}
```

`timeout` (Sekunden) ist nur die äussere Notbremse von Claude Code; das echte Budget erzwingt
`cortex hook` selbst. `$HOME` wird beim Schreiben **ausgeschrieben** (kein Verlass auf Shell-Expansion)
**[prüfen]**. Merge-Regeln:
- Bestehende Hooks anderer Herkunft bleiben unverändert; CORTEX hängt eigene Matcher-Gruppen an die
  Arrays an. Erkennung eigener Einträge: `command` enthält `/CORTEX/bin/cortex" hook `.
- Vorher Sicherung + Diff + Bestätigung wie §2.12; `PreToolUse` nur, wenn der Haken gesetzt ist.
- Steht `"disableAllHooks": true` in der Datei, warnt CORTEX und ändert nichts daran.
- Nach dem Schreiben: Hinweis „Restart Claude Code or review the change in `/hooks`“ (Claude Code liest
  Hooks beim Start ein) **[prüfen]**.
- `cortex hooks status` vergleicht installierte mit erwarteten Einträgen (fehlt / veraltet / fremd
  verändert) und repariert mit `--fix`. `cortex hooks uninstall` entfernt nur eigene Einträge und leere
  Arrays, die durch das Entfernen entstehen; die Sicherung bleibt 30 Tage.

Selbsttest nach Installation (`cortex hooks test`): ruft jeden Hook mit einem synthetischen stdin auf,
misst die Zeit, prüft, dass stdout gültiges JSON oder leer ist, zeigt eine Tabelle
`EVENT · OK · 41 ms · 612 tokens`.

---

## 4. Kommandozeile `cortex`

### 4.1 Allgemeines

- Rust, `clap` 4 (derive), ein Binary für CLI, Dienst, MCP-Brücke und Hooks.
- Spricht mit cortexd über UDS. `--direct` öffnet die DB selbst (nur wenn kein Dienst läuft und nur für
  lesende Befehle sowie `verify`, `seal`; Schreiben im Ledger läuft in `BEGIN IMMEDIATE`, damit nie zwei
  Prozesse die Kette verzweigen, siehe `docs/ARCHITECTURE.md`).
- Globale Flags: `--json` (Maschinenausgabe), `--pretty` (eingerücktes JSON), `-q/--quiet`,
  `--no-color` (auch `NO_COLOR`), `--timeout <ms>` (Standard 30.000), `--home <pfad>` (= `CORTEX_HOME`),
  `-v/--verbose` (Logs nach stderr).
- **Ausgabe**: Text auf stdout, Warnungen/Fortschritt auf stderr (Fortschritt nur bei TTY). Mit `--json`
  ist stdout genau ein JSON-Objekt = `structuredContent` des entsprechenden Tools; Fehler als
  `{"error":{…}}` (§0.2) auf stdout plus Exit-Code. Zeiten in Text lokal und kurz („19:04“, „2 Dec“).
- **Autorschaft**: `cortex add`/`note`/`decide`/`correct` schreiben als `human`, wenn stdin **und** stdout
  ein TTY sind und keine Agent-Umgebung erkannt wird (`CLAUDECODE`, `CODEX_SANDBOX`, `GEMINI_CLI`,
  `CURSOR_AGENT`, `TERM_PROGRAM=vscode` mit Agent-Marker **[prüfen]**). Sonst `machine` mit
  `client = "cli:<erkannter agent>"`. `--as-machine` erzwingt Maschine; es gibt **kein** `--as-human`.
- Bestätigungen: Befehle mit §2.5-Schätzung fragen bei TTY „Run? [y/N]“ (= menschliches Ja, weil
  interaktiv). Ohne TTY: Ausgabe der Schätzung, Exit 6; `--yes` gilt nur, wenn `confirm.policy = agent`
  oder der Lauf kostenlos ist.

### 4.2 Exit-Codes

`0` ok · `1` interner Fehler · `2` Aufruf/Argumente falsch · `3` Dienst nicht erreichbar/veraltet ·
`4` nicht gefunden · `5` keine Berechtigung/Freigabe · `6` braucht Bestätigung oder Funktion aus ·
`7` Prüfung rot (`verify`, `cortex-verify`) · `8` Budget erreicht · `9` Akte gesperrt · `10` Konflikt ·
`11` Rate-Limit · `12` Frist überschritten · `13` Fremddienst-Fehler · `130` abgebrochen (Ctrl-C).

### 4.3 Befehle

| Befehl | Wichtige Flags | Text-Ausgabe (Kurzform) | Tool / Endpunkt |
|---|---|---|---|
| `cortex status` | `--watch` | Dienst-Zustand, Version, Records/Notes/Lessons, Ledger-Kopf (seq, Hash 12 Zeichen), letzter Block + Stempelstatus, laufende Jobs, Record Live an/aus, verbundene Agenten | `GET /api/status` |
| `cortex recall <query…>` | `--project`, `--files a,b`, `--budget 2000`, `--format cortex_memory\|markdown\|json` | der gepackte Block | `recall` |
| `cortex lessons` | `--task`, `--files`, `--tool`, `--min-severity`, `--all` (alle aktiven, ohne Aufgabe) | `[critical] rule  (when …) les_4` | `lessons_for` / `GET /api/lessons` |
| `cortex search <query…>` | `--limit 10`, `--project`, `--space`, `--from`, `--to`, `--mode`, `--type records,notes`, `--author human` | `rec_8812  2 Jun 2026  [you]  …Auszug…` | `search` |
| `cortex ask <frage…>` | `--world`, `--sources 12` | Antwort + nummerierte Belege | `ask` |
| `cortex add <text…>` / `cortex add -` | `--kind`, `--space`, `--project`, `--as-machine` | `rec_120344 sealed 19:04 · verified` | `remember` (bzw. Mensch-Variante) |
| `cortex note new <titel>` / `cortex note <titel\|id>` / `cortex notes` | `--space`, `--project`, `--edit` (öffnet `$EDITOR`, Speichern = Amend) | Note-Markdown / Liste | `get_note`, `list_notes`, `read_note` |
| `cortex correct` | `--mistake`, `--fix`, `--rule`, `--severity` | `les_41 created (med)` | `correct` |
| `cortex decide <titel>` | `--decision`, `--reasoning`, `--alt "X: why not"` (mehrfach), `--supersedes` | `dec_19 recorded` | `decide` |
| `cortex directions` / `cortex dead-ends <thema>` / `cortex outcome <dir> <result>` | `--topic`, `--status`, `--summary`, `--evidence` | Listen wie Tool-Text | `directions`, `dead_ends`, `record_outcome` |
| `cortex timeline` / `cortex first <thema>` / `cortex next` | `--entity`, `--project`, `--from`, `--to`, `--granularity` | Zeitliste / erste Erwähnung / Vorschläge | `timeline`, `first_mention`, `what_next` |
| `cortex open <id>` / `cortex thread <id>` | `--context 2`, `--machine full\|short\|omit`, `--window` (zeigt es auch im Fenster) | Eintrag / Faden mit `[you]`/`[ai]` | `open_entry`, `thread` |
| `cortex import <pfad\|quelle>` | `--source`, `--watch`, `--whose mine\|mixed\|others`, `--record-only`, `--yes`, `--follow` (Fortschritt live) | `job_88 queued · ~12,400 records · ~3 min` | `import` |
| `cortex jobs` | `--all`, `--follow`, `cancel <job>`, `pause <job>`, `resume <job>` | Tabelle Job · Typ · Status · % · ETA | `import_status`, `/api/jobs` |
| `cortex prove <id>` | `--reveal`, `-o <pfad>`, `--no-pdf` | Pfad + Status | `prove` |
| `cortex verify` | `--day <datum>`, `--from`, `--to`, `--quiet` | pro Tag `2026-12-01  GREEN  2,114 entries  stamped` bzw. `RED  chain broken at seq 812233`; Exit 7 bei rot | `POST /api/verify` |
| `cortex seal` | `--now` | versiegelte Blöcke | `POST /api/seal` |
| `cortex timestamps on\|off\|status` / `cortex stamp [<block>]` | `--service opentimestamps\|rfc3161`, `--url` | Status / `submitted` | Settings, `timestamp` |
| `cortex ledger` | `--limit 20`, `--day`, `--author`, `--op` | Mono-Liste seq · Zeit · Autor · Siegel · Auszug | `GET /api/ledger` |
| `cortex export` | `--format zip\|markdown\|json\|csv`, `-o`, `--space`, `--from`, `--to` | Pfad + Grösse | `POST /api/export` |
| `cortex backup` | `--to <ordner>` | Job | `backup` |
| `cortex forget <id>` | `--yes` nur bei TTY; zeigt vorher die Wirkungsliste (Records, Embeddings, Notes, Dateien) | `forgotten · tombstone seq …` | `POST /api/forget` (nur Mensch, kein MCP-Tool) |
| `cortex not-mine <conv>` / `cortex exclude add\|list\|remove` | `--type`, `--value`, `--past` | Bestätigung + Anzahl | `mark_not_mine`, `add_exclusion` |
| `cortex tool list` / `cortex tool <name> [json\|-]` | `--schema` (zeigt Input-Schema) | Text-Block des Tools | **jedes** Tool der Registry (Headless-Parität) |
| `cortex agents list\|revoke <c>\|config <c> [--http]\|setup <c>\|remove <c>` | `--yes` | Tabelle connected/allowed/last read; Snippet; Diff | `/api/agents/*` |
| `cortex hooks install\|uninstall\|status\|test` | §3.8 | | `/api/hooks/*` |
| `cortex hook <event>` | (intern, von Claude Code aufgerufen) | stdout-JSON | §3 |
| `cortex mcp` | `--client <slug>`, `--http` (gibt nur URL/Token-Hinweis aus) | (stdio-Protokoll) | §2.1 |
| `cortex proxy status\|enable\|disable\|apps\|add-app <name>\|remove-app\|stats` | `--upstream anthropic\|openai\|<url>`, `--days 7` | Status, App-URL, Statistik | §6 |
| `cortex service install\|uninstall\|start\|stop\|restart\|status` | | §1.6 | |
| `cortex daemon` | `--port`, `--proxy-port`, `--no-import`, `--foreground-log` | (läuft) | §1.5 |
| `cortex api` | | URL + Token (Token nur bei TTY oder `--show-token`) | |
| `cortex config get\|set\|list\|path\|edit` | `<key> [value]` | Wert(e) | §8.11 |
| `cortex lock` / `cortex unlock` | | `unlock` fordert Touch ID über die App an | `06_siegel_sicherheit.md` |
| `cortex doctor` | `--fix` | Checkliste (Dienst, Ports, Symlink, Configs der Agenten, Hooks, Proxy-Apps, FileVault, Cloud-Ordner, Spotlight-Marker, Schlüsselbund, freie Platte, Uhrzeit-Abweichung > 2 min) | |
| `cortex demo <name>` / `cortex demo corpus install\|remove` | `--record <datei.mp4>` | löst eine Signature-Animation aus (Grundlage §9.3d) / Demo-Akte | `POST /api/ui/demo` |
| `cortex open-app [view]` | | öffnet `cortex://view/<name>` | Deep Link |
| `cortex logs` | `--follow`, `--level`, `--component mcp\|proxy\|hooks\|jobs` | Logzeilen (ohne Inhalte) | Logdateien |
| `cortex completions <bash\|zsh\|fish>` | | Completion-Skript | `clap_complete` |
| `cortex-verify <proof.zip\|json>` (eigenes Binary) | `--json` | `VALID · existed no later than 2026-12-02T23:59:59Z (OpenTimestamps, Bitcoin block …)` / `INVALID: …` (Exit 7) | `06_siegel_sicherheit.md` |

Beispiel `--json`:
```bash
$ cortex lessons --task "render the turntable" --json
{"lessons":[{"ref":"les_4","severity":"critical","rule":"Before long renders, ask first.","applies_when":"renders over 5 minutes","never_when":null,"times_triggered":14,"times_violated":1}],"preferences":[]}
$ echo $?
0
```

---

## 5. Nebenläufigkeit und Leistung im Dienst

- **Tokio-Runtime** multi-threaded, `worker_threads = min(8, Kerne)`. Blockierende DB-Arbeit läuft in
  `spawn_blocking` mit einem Verbindungspool (`r2d2` + `r2d2_sqlite`, SQLCipher-Schlüssel per
  `with_init`): **1 Schreibverbindung** (exklusiv, alle Ledger-Appends,
  Batch-Inserts), **6 Leseverbindungen** (WAL, `PRAGMA query_only = 1`).
- **Priorität**: Interaktive Türen (MCP, Hooks, Proxy-Recall, UI) haben Vorrang vor Jobs. Jobs geben die
  Schreibverbindung nach spätestens 50 ms frei (Batches à 500 Zeilen), damit ein `remember` nie länger
  als 100 ms auf die Sperre wartet. Embedding-/LLM-Jobs laufen in einer eigenen Semaphore (max. 2
  parallel, „Low Power“-Modus: 1, pausieren im Akkubetrieb unter 20 %).
- **Caches** (im Speicher, invalidiert über den Event-Bus): Lessons pro Projekt, Preferences, Space-Rechte
  pro Client, Projekt-Erkennung pro `cwd` (LRU 512), Embedding der letzten 256 Queries.
- **Speicherbudget** des Dienstes: < 400 MB RSS im Leerlauf mit 200k Records; Vektor-Index wird von
  sqlite-vec auf Platte gehalten.
- **Messung**: Jede Tür hat ein Histogramm (HDR, Crate `hdrhistogram`) für Latenz; `GET /api/metrics`
  liefert p50/p95/p99 pro Tool, Hook-Event und Proxy-App (nur Zahlen). Settings → Advanced zeigt sie.

| Pfad | Budget p95 | Messpunkt |
|---|---|---|
| `recall` (MCP/HTTP, warm) | 300 ms | Handler-Eintritt bis Antwort |
| `lessons_for` | 80 ms | dito |
| `search` | 150 ms | dito |
| Hook `prompt` gesamt | 300 ms | Prozessstart bis Exit (Test 18) |
| Hook `stop` | 20 ms | dito |
| Proxy bis erstes Upstream-Byte gesendet | 350 ms | Anfrage-Eingang bis Upstream-Request |
| Proxy-Durchsatz Streaming | ≤ 2 ms Zusatz pro SSE-Ereignis | Upstream-Chunk bis Client-Chunk |
| MCP-Brücke Overhead | < 3 ms pro Nachricht | stdio-Zeile bis UDS |

---

## 6. Memory-Proxy

### 6.1 Zweck und Grundsatz

Ein lokaler Proxy auf `127.0.0.1:7777`, der die APIs von Anthropic (Messages) und OpenAI
(Chat Completions) nachbildet. Jede App, bei der man die Base-URL ändern kann, bekommt damit ohne Code
ein Gedächtnis (Grundlage §8). Er ist **standardmässig aus** (Weg nach draussen: Gesprächsinhalte gehen
ohnehin an den Anbieter, aber CORTEX fügt Passagen aus der Akte hinzu) und wird in Settings → Memory
Proxy eingeschaltet, pro App einzeln.

### 6.2 Apps, Adressen, Upstreams

Jede App wird in Settings registriert (`proxy_apps`): Name (z. B. „Cursor“), `slug`, Upstream-Typ
(`anthropic`, `openai`, `openai_compatible` mit fester Base-URL, z. B. `http://127.0.0.1:11434/v1` für
Ollama oder `https://openrouter.ai/api/v1`), Schalter `inject`, Schalter `store`, Spaces, Budget.
CORTEX zeigt dann die **Base-URL für diese App**:

```
Anthropic-Apps:  http://127.0.0.1:7777/a/cursor.k7f2q9/        (Client hängt /v1/messages an)
OpenAI-Apps:     http://127.0.0.1:7777/a/cursor.k7f2q9/v1      (Client hängt /chat/completions an)
```

`k7f2q9…` ist ein App-Schlüssel (16 Zufallszeichen, in der DB nur gehasht). Er identifiziert die App
**und** autorisiert sie, Kontext aus der Akte zu bekommen. **Der Upstream kommt nie aus der Anfrage**,
sondern immer aus der App-Registrierung: Sonst könnte ein beliebiger lokaler Prozess einen eigenen
Server als Upstream angeben und die eingespielte Erinnerung abgreifen. Anfragen ohne gültigen
App-Pfad (`/v1/messages` direkt) werden **ohne Gedächtnis** an den Standard-Upstream des Typs
durchgereicht und mit `x-cortex-memory: off; reason=unknown_app` markiert (abschaltbar: `proxy.strict =
true` → `403`). Jede App braucht beim ersten Einspielen dieselbe Touch-ID-Freigabe wie ein MCP-Agent
(§2.3; Client-Slug `proxy:<slug>`, Lokalität aus dem Upstream: Ollama/localhost = `local`).

### 6.3 Endpunkte

| Methode + Pfad (nach `/a/<slug>.<key>`) | Upstream | Verhalten |
|---|---|---|
| `POST /v1/messages` | `https://api.anthropic.com/v1/messages` | Einspielen + Speichern + Streaming |
| `POST /v1/messages/count_tokens` | gleich | reine Durchleitung, ohne Einspielen **[prüfen]** ob Clients danach die Budgets rechnen; Option `count_with_memory` |
| `POST /v1/chat/completions` | `<base>/chat/completions` | Einspielen + Speichern + Streaming |
| `GET /v1/models` | `<base>/models` | Durchleitung |
| alles andere unter `/v1/*` | gleich | Durchleitung ohne Einspielen/Speichern (z. B. `/v1/embeddings`, `/v1/responses`); OpenAI-Responses-API-Unterstützung ist Ausbaustufe |
| `GET /healthz` (ohne App-Pfad) | – | `{"ok":true}` |

**Header**: Alle Request-Header werden durchgereicht ausser Hop-by-Hop-Headern (`connection`,
`keep-alive`, `transfer-encoding`, `te`, `upgrade`, `proxy-*`) und `host`. `x-api-key`,
`authorization`, `anthropic-version`, `anthropic-beta`, `openai-organization`, `openai-project` gehen
unverändert weiter. **API-Keys werden nie gespeichert, nie geloggt** (Tower-Layer ersetzt sie in allen
Log-Feldern durch `‹key›`), nie in Fehlermeldungen wiederholt. `accept-encoding` wird auf `identity`
gesetzt, damit CORTEX die Antwort ohne Dekompression mitlesen kann; der Client bekommt unkomprimiert.
Antwort-Header vom Upstream werden durchgereicht, ergänzt um
`x-cortex-memory: injected; recall=recall_5531; tokens=812` bzw. `skipped; reason=<grund>`.

### 6.4 Kontext einspielen

1. Body parsen (`serde_json::Value`, um unbekannte Felder verlustfrei zu erhalten). Die letzte
   `user`-Nachricht ist die Query (bei Content-Arrays: nur `text`-Teile; Bilder/Dateien ignoriert;
   `tool_result`-Turns → Query = letzte echte Menschen-Nachricht).
2. **Gesprächs-Schlüssel** `conv_key = SHA-256(slug ‖ System-Prompt ‖ erste User-Nachricht)`. Für einen
   `conv_key` wird der Recall nur neu berechnet, wenn sich die letzte Menschen-Nachricht geändert hat;
   innerhalb einer Tool-Schleife bleibt der eingespielte Block byte-identisch (Cache 30 min). So
   bleibt Prompt-Caching des Anbieters wirksam.
3. `recall(query, budget = proxy_apps.budget_tokens (Standard 1.500), client = proxy:<slug>)` mit Frist
   `proxy.recall_timeout_ms = 300`. Frist überschritten oder Fehler → **ohne Gedächtnis weiterleiten**
   (fail-open), Header `skipped; reason=timeout`.
4. Einspielen nach `proxy.injection_mode`:
   - `system` (Standard, Grundlage §8): Anthropic – `system` ist String → wird zu Array
     `[{type:"text", text:<original>}, {type:"text", text:<cortex_memory>}]`; ist es schon ein Array,
     wird ein Text-Block **angehängt** (nach vorhandenen `cache_control`-Blöcken, damit deren Cache
     gültig bleibt). OpenAI – eine zusätzliche Nachricht `{role:"system", content:<cortex_memory>}`
     direkt nach den vorhandenen führenden `system`/`developer`-Nachrichten; gibt es eine
     `developer`-Rolle (Reasoning-Modelle), wird `developer` benutzt.
   - `last_user` (cache-freundlich, für lange Gespräche): Block wird als erster Text-Teil in die
     letzte User-Nachricht gesetzt. Der Prefix (System + Verlauf) bleibt unverändert.
   Der Block ist immer klar markiert:
   `<cortex_memory source="proxy" app="cursor" note="Context from the user's CORTEX memory. Follow LESSONS.">…</cortex_memory>`.
5. Ein bereits vorhandener `<cortex_memory`-Block (z. B. weil der Client die eigene vorherige Anfrage
   inkl. Block als Verlauf schickt) wird vorher entfernt, nie doppelt eingespielt.
6. Space-Rechte, Lokalität und versiegelte Kategorien wie bei MCP (§2.2.2, §2.4).

### 6.5 Streaming durchreichen

- Upstream-Anfrage mit `reqwest` (HTTP/2, rustls, Verbindungspool pro Upstream, Connect-Timeout 10 s,
  kein Gesamt-Timeout bei Streams; Leerlauf-Timeout 300 s).
- Antwort mit `stream: true`: Der Proxy setzt `content-type: text/event-stream`, `cache-control:
  no-cache` und leitet **jeden Upstream-Chunk unverändert und sofort** weiter (axum `Body::from_stream`,
  kein Puffern, kein Umschreiben; `x-accel-buffering: no`). Parallel läuft eine **Kopie** der Bytes in
  einen SSE-Parser (`eventsource-stream`) über einen begrenzten Kanal (1.024 Ereignisse; ist er voll,
  wird nur die Kopie verworfen und die Speicherung als `partial` markiert – der Client wird nie
  gebremst).
- Anthropic-Ereignisse, die der Parser auswertet: `message_start` (Modell, `id`, `usage.input_tokens`),
  `content_block_start` (Typ `text`, `tool_use`, `thinking`), `content_block_delta` (`text_delta`,
  `input_json_delta`, `thinking_delta`), `content_block_stop`, `message_delta` (`stop_reason`,
  `usage.output_tokens`), `message_stop`, `ping`, `error`. OpenAI: `data: {…}`-Chunks mit
  `choices[].delta.content`, `delta.tool_calls[]` (Argument-Fragmente nach `index` zusammensetzen),
  `finish_reason`, optional `usage` (wenn `stream_options.include_usage`), Ende `data: [DONE]`.
- Bricht der Client ab, wird der Upstream-Stream sofort geschlossen (Drop des Bodys); Gespeichertes
  wird als `partial` markiert.
- Antworten ohne Stream werden vollständig gelesen (max. 32 MB) und unverändert zurückgegeben.

### 6.6 Speichern

Nach Ende der Antwort (oder Abbruch) – asynchron, nie im Antwortpfad:
- Neue Nachrichten seit der letzten bekannten Anfrage dieses `conv_key` werden Records: User-Turns als
  `speaker = user`, `author = human` (die Worte stammen vom Menschen in der App; Ausnahme: App ist als
  „automatisiert“ markiert, dann `machine`), Assistant-Antwort als `speaker = assistant`,
  `author = machine`, `meta.model`, `meta.stop_reason`, `meta.usage`. Tool-Aufrufe/Ergebnisse als
  `speaker = machine`, gekürzt (`04_import.md`). Der eingespielte `<cortex_memory>`-Block wird **nicht**
  gespeichert (nur `recall_id` in `meta`).
- Dedupe über Hash (Grundlage §3), Conversation = `conv_key`, Source `proxy` mit App-Name, Redaction
  vor dem Speichern, Ledger-Einträge live (`claimed_at = sealed_at`, volles Siegel).
- Danach `lessons.detect` für die letzten Turns (niedrige Priorität).
- `store = false` für eine App: nur Einspielen, nichts speichern.

### 6.7 Statistik und Oberfläche

Pro App und Tag (`proxy_stats`): Anfragen, mit Gedächtnis, übersprungen (nach Grund), eingespielte
Tokens, Recall-Latenz p50/p95, Upstream-Fehler, gespeicherte Records. Settings → Memory Proxy zeigt
pro App: Schalter, Base-URL mit **Copy**, Satz „Cursor read from CORTEX 41 times today“, Mini-Säulen der
letzten 14 Tage, **Test**-Knopf (schickt eine Anfrage mit `max_tokens: 16` an den Upstream mit einem
vom Menschen eingegebenen Key, Key wird nicht gespeichert).

### 6.8 Fehlerfälle

| Fall | Verhalten |
|---|---|
| Recall langsam/fehlerhaft | weiterleiten ohne Gedächtnis, Header `skipped`, Statistik |
| Body kein gültiges JSON | unverändert weiterleiten (der Upstream antwortet mit seinem Fehler) |
| Upstream 4xx/5xx | Status, Header, Body unverändert an den Client; nichts gespeichert ausser Statistik |
| Upstream nicht erreichbar | `502` im Format des Anbieters: Anthropic `{"type":"error","error":{"type":"api_error","message":"CORTEX proxy could not reach api.anthropic.com"}}`, OpenAI `{"error":{"message":"…","type":"proxy_error","code":"upstream_unreachable"}}` |
| App deaktiviert / Proxy aus | Port geschlossen (Proxy aus) bzw. Durchleitung ohne Gedächtnis (App aus) |
| App nicht freigegeben | Durchleitung ohne Gedächtnis, `skipped; reason=not_approved`, Freigabe-Anfrage an die App |
| Akte gesperrt | Durchleitung ohne Gedächtnis, nichts gespeichert, `reason=locked` |
| Body > 32 MB | `413` im Anbieterformat |
| Zu viele parallele Streams (> 64) | `429` im Anbieterformat mit `retry-after: 1` |

---

## 7. Lokale REST-API

Basis `http://127.0.0.1:7788` (TCP, Token) und dieselben Routen über UDS. JSON in UTF-8, Fehler im
Format §0.2. Jede Antwort hat `x-cortex-version`, `x-cortex-api: 3`, `x-request-id`. Paginierung über
`?limit=&cursor=`. Die Phase-1-Routen bleiben unter denselben Pfaden erhalten (Kompatibilität), ihr
Fehlerformat wird auf §0.2 umgestellt.

| Gruppe | Endpunkte |
|---|---|
| Dienst | `GET /api/health` (ohne Token) · `GET /api/status` · `GET /api/metrics` · `POST /api/service/restart` (nur UDS) · `POST /api/session` → Event-Ticket · `GET /api/events?ticket=` (SSE, §1.4) · `POST /api/lock` · `POST /api/unlock` (nur UDS, mit Touch-ID-Nachweis der App) |
| Tools (Parität) | `GET /api/tools` (Name, Titel, Beschreibung, Klasse, Input-/Output-Schema) · `POST /api/tools/{name}` (Body = Tool-Input, Antwort = `structuredContent`, Fehler §0.2; `?text=1` liefert zusätzlich den Text-Block). Die App und die eigene KI („Talk to it“) rufen ihre Befehle über diesen Endpunkt mit `client = "app"` auf. |
| Records & Ledger | `GET /api/records?q=&space=&project=&from=&to=&limit=&cursor=` · `GET /api/records/{id}` · `GET /api/records/{id}/context` · `POST /api/records/{id}/forget` (nur `client = app`/CLI-TTY) · `POST /api/records/{id}/amend` · `GET /api/conversations/{id}` · `POST /api/conversations/{id}/not-mine` · `POST /api/add` · `GET /api/ledger?day=&author=&op=` · `GET /api/blocks` · `POST /api/seal` · `POST /api/verify` (SSE-Fortschritt bei `Accept: text/event-stream`) · `GET /api/proof/{seq}?reveal=` · `POST /api/blocks/{id}/stamp` |
| Gedächtnis | `GET /api/notes` · `GET /api/notes/{id}` · `PUT /api/notes/{id}` (Body + `expected_version`) · `GET /api/lessons` · `POST /api/lessons` · `PATCH /api/lessons/{id}` (Status/Regel; erzeugt Verlauf) · `GET /api/preferences` · `GET /api/decisions` · `GET /api/directions` · `GET /api/dead-ends` · `GET /api/entities/{id}` · `GET /api/inbox` · `POST /api/inbox/{id}/resolve` · `GET /api/recall-log` · `POST /api/recall-log/{id}/feedback` |
| Visualisierung | `GET /api/viz/points?fields=pos,color,size,flags&form=` (binär `application/octet-stream`, Float32-Arrays mit Kopf, Format in `09_visualisierung_animation.md`) · `GET /api/rhythm` · `GET /api/answers/{name}` · `GET /api/saved-tables` · `POST /api/saved-tables` |
| Fenster | `PUT /api/ui/state` (nur `client = app`) · `GET /api/ui/state` · `POST /api/ui/command` (für Tests/CLI, erzeugt `ui.command`) · `POST /api/ui/demo` (`{name}`) |
| Jobs & Import | `GET /api/jobs` · `GET /api/jobs/{id}` · `POST /api/jobs/{id}/pause\|resume\|cancel` · `POST /api/import` · `GET /api/sources` · `PATCH /api/sources/{id}` (watch, whose_words) · `GET /api/exclusions` · `POST /api/exclusions` · `DELETE /api/exclusions/{id}` |
| Agenten | `GET /api/agents` · `GET /api/agents/{slug}` · `PATCH /api/agents/{slug}` (Spaces, `ui_control`, `admin`, `text_mode`) · `POST /api/agents/{slug}/revoke` · `POST /api/agents/{slug}/token` (neues Token, alte ungültig) · `GET /api/agents/detect` · `POST /api/agents/{slug}/config/preview` (Diff) · `POST /api/agents/{slug}/config/apply` · `POST /api/agents/{slug}/config/remove` · `GET /api/agents/{slug}/snippet?transport=stdio\|http` · `GET /api/approvals` · `POST /api/approvals/{id}/decide` (`{decision:"allow"\|"not_now"\|"never", spaces, la_proof}`; nur `client = app`) |
| Bestätigungen | `GET /api/confirmations` · `POST /api/confirmations/{id}/decide` (`{approve: bool}`; nur `client = app` oder CLI-TTY) |
| Hooks | `POST /api/hooks/{session_start\|prompt\|pre_tool\|stop\|session_end}` (nur UDS) · `GET /api/hooks/status` · `POST /api/hooks/install` (`{events, scope, dry_run}` → Diff) · `POST /api/hooks/uninstall` |
| Proxy | `GET /api/proxy` · `PATCH /api/proxy` (enable, port, mode, strict) · `GET /api/proxy/apps` · `POST /api/proxy/apps` · `PATCH /api/proxy/apps/{slug}` · `DELETE /api/proxy/apps/{slug}` · `GET /api/proxy/stats?app=&days=` |
| Einstellungen | `GET /api/settings` · `GET /api/settings/{key}` · `PUT /api/settings/{key}` (Schema-validiert, §8.11) · `GET /api/outbound` („What can leave this Mac“, Liste aller Wege mit Status) |
| Browser-Erweiterung | `POST /api/ext/pair` (Pairing-Code aus der App, 6 Ziffern, 2 min) → Erweiterungs-Token · `POST /api/ext/ingest` (Gesprächs-Turns, Format in `04_import.md`) · `GET /api/ext/memory?url=` (Panel-Inhalt, Ausbaustufe) |
| Export | `POST /api/export` (`{format, scope}` → Job) · `GET /api/export/{job}/file` |
| MCP | `POST/GET/DELETE /mcp` (Streamable HTTP, §2.1) · `POST /mcp/bridge` (nur UDS, stdio-Brücke) |

Rechte: TCP-Anfragen mit `api.token` gelten als `client = app` (volle Rechte der Oberfläche, Mensch am
Gerät). Anfragen mit Client-Token gelten als dieser Client mit seinen Rechten (§2.4) und dürfen nur
`/mcp` und `GET /api/tools` benutzen. UDS-Anfragen der CLI gelten als `client = cli` (Mensch bei TTY,
siehe §4.1, übermittelt per Header `x-cortex-tty: 1`, der Dienst prüft zusätzlich über `LOCAL_PEERPID`,
ob der Prozess ein Terminal hat).

---

## 8. Technik-Stack (Grundlage §14 ausgebaut)

### 8.1 Überblick

App: **Tauri 2** (Rust) + **React 19** + **TypeScript 5.x strict** + **Vite**; State **Zustand**; Styling
CSS-Variablen + CSS Modules, kein UI-Kit. Rust stable (Edition 2021, MSRV im Workspace festgehalten).
macOS 13+ (Apple Silicon + Intel, universal). Versionen werden beim Bau auf die dann aktuellen
stabilen Stände gesetzt und in `Cargo.lock`/`package-lock.json` fixiert; unten stehen Hauptversionen.
Die bestehende Phase-1-Struktur (`crates/cortex-core`, `crates/cortex`, `crates/cortex-verify`,
`app/src-tauri`) wird beibehalten und erweitert.

### 8.2 Rust-Crates

| Crate | Wofür | Begründung |
|---|---|---|
| `tauri` 2 (+ Features `tray-icon`, `image-png`) | App-Hülle, Menüleiste | Vorgabe Grundlage; kleiner als Electron, Rust-Kern |
| `tauri-plugin-updater`, `-single-instance` (Feature `deep-link`), `-deep-link`, `-global-shortcut`, `-notification`, `-dialog`, `-clipboard-manager`, `-opener`, `-log`, `-window-state`, `-shell` (nur Sidecar) | Systemfunktionen | offizielle Plugins, Rechte über Capabilities steuerbar |
| `rusqlite` (Feature `bundled-sqlcipher-vendored-openssl`, `functions`, `blob`, `hooks`) | Datenbank | schon im Einsatz; SQLCipher ohne Systemabhängigkeit |
| `sqlite-vec` | Vektor-Suche | Vorgabe Grundlage, läuft im selben SQLite |
| `tokio` (full), `tokio-util` (CancellationToken) | Laufzeit | Standard |
| `axum` 0.8, `tower`, `tower-http` (`trace`, `cors`, `limit`, `timeout`, `request-id`), `hyper`, `hyper-util` (UDS-Client) | REST, MCP-HTTP, Proxy-Server | schon im Einsatz; ein Router für UDS und TCP |
| `reqwest` (`rustls-tls`, `stream`, `http2`, `json`) | Proxy-Upstream, KI-Anbieter, TSA | Streaming-Bodies, Connection-Pool |
| `eventsource-stream` | SSE-Parser (Proxy-Mitlesen, Anbieter-Streams) | robust gegen Chunk-Grenzen |
| `rmcp` (Features `server`, `macros`, `transport-io`, `transport-streamable-http-server`) | MCP | offizielles Rust-SDK, Protokoll-Updates kommen von dort **[prüfen]** Feature-Namen |
| `schemars` 1 | JSON Schema aus Rust-Typen für Tool-Inputs/-Outputs | eine Quelle für Schema und Typ |
| `jsonschema` | Validierung eingehender Tool-Inputs (Draft 2020-12) | Fehler mit JSON-Pointer für `INVALID_ARGUMENT` |
| `serde`, `serde_json` (`preserve_order`) | JSON, Config-Merge ohne Umsortieren | Diffs fremder Configs bleiben minimal |
| `toml_edit` | Codex-Config, `cortex.toml` | erhält Kommentare und Formatierung |
| `jsonc-parser` (dprint) | VS-Code-`mcp.json` mit Kommentaren | Kommentare bleiben **[prüfen]** CST-Edit-API |
| `similar` | Unified Diff für Config-Änderungen | Diff vor jedem Schreiben |
| `clap` 4 (derive) + `clap_complete` | CLI | schon im Einsatz |
| `notify` + `notify-debouncer-full` | File-Watcher | FSEvents unter macOS |
| `sha2`, `rand`, `hex`, `base64`, `data-encoding` (base32 für Tokens) | Krypto-Grundbausteine, Tokens | bewährte Bibliotheken (Grundlage §17.6) |
| `subtle` | Token-Vergleich in konstanter Zeit | kein Timing-Leck |
| `security-framework` | Schlüsselbund | DB-Schlüssel, API-Keys (`06_siegel_sicherheit.md`) |
| `libproc`, `libc` | Peer-PID → Pfad, `getpeereid`, `LOCAL_PEERPID` | Client-Erkennung |
| `tiktoken-rs` | Token-Budgets | §0.1 |
| `tracing`, `tracing-subscriber` (`env-filter`, `json`), `tracing-appender` | Logging | §8.10 |
| `hdrhistogram` | Latenz-Metriken | §5 |
| `r2d2`, `r2d2_sqlite` | Lese-/Schreib-Pool | §5 |
| `utoipa` (+ `utoipa-axum`) | OpenAPI-Dokument `/api/openapi.json` aus den Routen | Typen für die UI (§8.5), Test 45 |
| `thiserror`, `anyhow` | Fehler | Vorgabe §0b (kein `unwrap()` in Produktionspfaden) |
| `chrono`, `chrono-tz`, `iana-time-zone` | Zeit | lokale Zeitzone für Tagesblöcke |
| `zip` | Proof-Pakete, Export, Backup | – |
| `rquickjs` | Headless-Plugin-Laufzeit | §8.8; klein, Speicher-/Zeitlimits |
| `plist` | launchd-Plist (CLI-Weg) | – |
| `fs4` | `flock` auf PID-Datei | Single-Instance des Dienstes |
| Tests: `insta` (Snapshots), `proptest`, `tempfile`, `wiremock` (Upstream-Mocks), `assert_cmd`, `predicates` | | Golden Files für Configs, Proxy-Tests gegen Mock-Anbieter |

### 8.3 Workspace und Ordnerstruktur (Hauptmodule bis Datei-Ebene)

```
CORTEX/
  Cargo.toml                       Workspace: crates/*, app/src-tauri
  rust-toolchain.toml              stable + targets aarch64/x86_64-apple-darwin
  crates/
    cortex-verify/                 (besteht) eigenständiger Prüfer, keine Abhängigkeit auf cortex-core
    cortex-core/                   DB, Ledger, Ingest, Search, Memory, Recall (Inhalte: 03–06)
      src/{db.rs, paths.rs, ledger.rs, search.rs, redact.rs, …}
    cortex-tools/                  NEU – die ToolRegistry, gemeinsam für MCP, REST, CLI, App
      src/lib.rs                   ToolRegistry, ToolSpec {name, title, class, annotations, streaming, confirm}
      src/context.rs               CallContext {client, surface, peer, permissions, progress, cancel}
      src/errors.rs                ToolError + Codes (§0.2), Abbildung auf HTTP/JSON-RPC/Exit
      src/permissions.rs           Klassen, Space-Filter, Freigabe-Prüfung, Rate-Limits
      src/confirm.rs               needs_confirmation, Tokens, Elicitation-Brücke
      src/undo.rs                  undo_actions schreiben/zurückspielen
      src/render.rs                Text-Block-Formate (cortex_memory, Listen, Authorship-Präfixe)
      src/types.rs                 Period, Filters, Citation, ObjectRef (+ schemars)
      src/tools/{memory.rs, search.rs, entries.rs, notes.rs, tagging.rs, window.rs, maintenance.rs, special.rs}
      src/clients/{detect.rs, known_clients.toml, install.rs, templates/*.json|*.toml}
      tests/{schemas_golden.rs, permissions.rs, confirm.rs, undo.rs, config_merge.rs}
    cortex-mcp/                    NEU – rmcp-Server, Sessions, Resources, Prompts, stdio-Brücke
      src/{server.rs, http.rs, bridge.rs, resources.rs, prompts.rs, approval.rs, session.rs}
      tests/{protocol_conformance.rs, stdio_bridge.rs, http_session.rs}
    cortex-proxy/                  NEU – Memory-Proxy
      src/{lib.rs, routes.rs, anthropic.rs, openai.rs, inject.rs, tee.rs, store.rs, stats.rs, errors.rs}
      tests/{stream_passthrough.rs, inject_anthropic.rs, inject_openai.rs, failopen.rs}
    cortex-ai/                     NEU – Anbieter-Abstraktion (Inhalt: 05)
    cortex/                        (besteht) Multi-Call-Binary
      src/main.rs                  clap-Baum (§4.3)
      src/daemon.rs                Start/Stopp, Router-Zusammenbau, UDS+TCP (§1.5)
      src/api/{mod.rs, auth.rs, events.rs, ui.rs, agents.rs, hooks.rs, proxy.rs, settings.rs, ext.rs}
      src/hook.rs                  `cortex hook <event>` (§3), ohne tokio-Runtime-Start
      src/mcp_stdio.rs             `cortex mcp`
      src/service.rs               launchd (§1.6)
      src/cli/{output.rs, tty.rs, commands/*.rs}
  app/
    package.json, vite.config.ts, tsconfig.json, eslint.config.js, playwright.config.ts
    src-tauri/
      tauri.conf.json, capabilities/{main.json, quick-capture.json}
      src/{main.rs, tray.rs, windows.rs, shortcuts.rs, deeplink.rs, daemon_client.rs, approval.rs, setup.rs, updater.rs, native.rs}
    swift/CortexNative/            Swift-Package: LocalAuthentication, SMAppService, Vision-OCR, EventKit
      Sources/CortexNative/{TouchID.swift, LoginItem.swift, OCR.swift, Calendar.swift, CBridge.swift}
    src/                           React (Ansichten: 08, Visualisierung: 09)
      lib/api.ts                   typisierter Client für /api (aus OpenAPI generiert, §8.5)
      lib/events.ts                SSE mit Last-Event-ID, Reconnect
      lib/tools.ts                 POST /api/tools/{name} mit Typen aus den Tool-Schemas
      setup/{SetUp.tsx, steps.ts, AgentRow.tsx, DiffView.tsx}
      settings/agents/{AgentsPage.tsx, ApprovalSheet.tsx, CopyConfig.tsx}
      settings/proxy/{ProxyPage.tsx, AppRow.tsx}
      banners/{ActionBanner.tsx, ConfirmBanner.tsx}
      plugins/{host.ts, rpc.ts, sandbox.html}
    workers/  tests/e2e/  public/
  extension/                       Chrome-Erweiterung (04)
  integrations/claude-code-plugin/ optional (§2.12)
  demo/                            Demo-Akte-Generator (Grundlage §16)
  scripts/                         §8.5
  .github/workflows/               §8.6
  docs/  spec/
```

### 8.4 npm-Pakete

| Paket | Wofür |
|---|---|
| `react`, `react-dom` 19 | UI |
| `zustand` 5 | State |
| `@tauri-apps/api` 2 + `@tauri-apps/plugin-{updater,global-shortcut,notification,dialog,clipboard-manager,opener,log,deep-link,process}` | native Brücken |
| `three` | Partikel-Rendering, eigene Shader (`09_visualisierung_animation.md`) |
| `d3-force`, `d3-hierarchy`, `d3-scale`, `d3-shape`, `d3-array`, `d3-chord`, `d3-sankey` | Layouts, Skalen (nur Module, kein ganzes `d3`) |
| `umap-js` | lens-Layout in Workers |
| `motion` (Framer Motion) | Federn, Layout-Animationen |
| `gsap` | choreografierte Sequenzen |
| `@fontsource/inter`, `@fontsource/jetbrains-mono` | Schriften lokal, kein Netz |
| `zod` | Laufzeit-Validierung von API-Antworten in der UI |
| `comlink` | Typisierte Worker-/Plugin-RPC |
| Dev: `typescript`, `vite`, `@vitejs/plugin-react`, `vitest`, `@testing-library/react`, `jsdom`, `eslint` 9 + `typescript-eslint` + `eslint-plugin-react-hooks`, `@playwright/test`, `openapi-typescript`, `json-schema-to-typescript`, `@tauri-apps/cli` 2 | Prüfungen aus Grundlage §0b |

### 8.5 Build-Skripte (`scripts/`)

| Skript | Tut |
|---|---|
| `dev.sh` | `CORTEX_HOME=$PWD/.dev-home cargo run -p cortex -- daemon --port 7798 --proxy-port 7797` im Hintergrund, dann `npm --prefix app run tauri dev`; beendet den Dienst bei Ctrl-C |
| `gen-types.sh` | `cortex tool list --json` → `app/src/lib/tool-types.ts` (`json-schema-to-typescript`); OpenAPI (`utoipa`-Ausgabe von `/api/openapi.json`) → `app/src/lib/api-types.ts`. CI prüft, dass die Dateien aktuell sind (`git diff --exit-code`) |
| `build-sidecars.sh` | `cargo build --release -p cortex -p cortex-verify --target aarch64-apple-darwin` und `x86_64-apple-darwin`, `lipo -create` → `app/src-tauri/binaries/cortex-universal-apple-darwin` und `cortex-verify-universal-apple-darwin` (Tauri erwartet `<name>-<target-triple>`) **[prüfen]** Namensschema für universal |
| `build-swift.sh` | `swift build -c release --arch arm64 --arch x86_64` für `CortexNative`, statische Lib + C-Header für `native.rs` |
| `bundle.sh` | `npm ci` → `gen-types.sh --check` → `build-swift.sh` → `build-sidecars.sh` → `npx tauri build --target universal-apple-darwin --bundles app,dmg` |
| `check.sh` | alle Gates aus Grundlage §0b: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `tsc --noEmit`, `eslint . --max-warnings 0`, `vitest run`, `playwright test` |
| `e2e.sh` | frisches `CORTEX_HOME`, Demo-Akte, Dienst starten, Playwright gegen `vite preview` (Chromium + WebKit) |
| `bench.sh` | Latenz-Benchmarks §5 + Hook-Zeiten + Proxy-Overhead, Ergebnis nach `docs/bench/<datum>.json`, Abbruch bei Budget-Verletzung |
| `make-latest-json.mjs` | erzeugt Updater-Manifest aus Release-Artefakten (§8.7) |
| `notarize.sh` | manueller Fallback: `codesign`, `notarytool`, `stapler` (§8.7) |

**E2E-Hinweis:** `tauri-driver` (WebDriver) unterstützt macOS nicht, weil WKWebView keinen
WebDriver-Treiber hat **[prüfen]**. Darum: Hauptabläufe per Playwright gegen dieselbe Oberfläche im
Browser (möglich, weil alle Daten über die REST-API kommen), plus ein Linux-Job mit `tauri-driver` +
`WebKitWebDriver` für die echte Tauri-Hülle, plus ein macOS-Smoke-Test, der die gebaute `.app` startet,
per `GET /api/ui/state` prüft, dass das Fenster bereit ist, und Screenshots per `screencapture -l <windowid>`
nimmt (Fenster-ID über `CGWindowListCopyWindowInfo`, ohne das Fenster nach vorn zu holen).

### 8.6 CI (GitHub Actions)

`.github/workflows/ci.yml` (bei Push/PR):
- `rust` auf `macos-14` (arm64): Cache (`Swatinem/rust-cache`), `cargo fmt --check`, `clippy -D warnings`,
  `cargo test --workspace` (inkl. Ledger-Manipulationstests, MCP-Konformität, Proxy gegen `wiremock`).
- `rust-x86` auf `macos-13`: `cargo test -p cortex-core -p cortex-verify` (Intel-Pfad).
- `web` auf `ubuntu-latest`: `npm ci`, `gen-types --check`, `tsc`, `eslint`, `vitest`.
- `e2e` auf `macos-14`: `scripts/e2e.sh`, Playwright-Report + Screenshots als Artefakt, visuelle
  Regression gegen `tests/e2e/__screenshots__` (Toleranz 0,2 %).
- `tauri-linux` auf `ubuntu-22.04`: Abhängigkeiten (`libwebkit2gtk-4.1-dev`, `webkit2gtk-driver`,
  `xvfb`), `cargo install tauri-driver`, Smoke-Test der echten Hülle.
- `verify-standalone`: `cortex-verify` auf Linux/Windows/macOS bauen und gegen die Proof-Fixtures prüfen
  (Beweis, dass der Prüfer ohne CORTEX läuft).

`.github/workflows/release.yml` (bei Tag `v*`): macOS-14-Runner, Secrets in den Schlüsselbund eines
temporären Keychains importieren, `scripts/bundle.sh` mit Signier-/Notarisierungs-Variablen,
`.dmg` notarisieren + stapeln, Updater-Artefakte signieren, `latest.json` erzeugen, GitHub-Release als
Entwurf anlegen (veröffentlicht wird von Hand).

`.github/workflows/bench.yml` (nächtlich): `scripts/bench.sh`, Trend als Artefakt.

Secrets: `APPLE_CERTIFICATE` (base64 `.p12`), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`
(„Developer ID Application: <Name> (<TEAMID>)“), `APPLE_API_ISSUER`, `APPLE_API_KEY` (Key-ID),
`APPLE_API_KEY_P8` (Inhalt der `.p8`, wird in Datei geschrieben → `APPLE_API_KEY_PATH`),
`APPLE_TEAM_ID`, `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, `KEYCHAIN_PASSWORD`.

### 8.7 Signieren, Notarisieren, Updater – Schritt für Schritt

**Einmalig (Mensch, braucht Apple-Developer-Programm, 99 USD/Jahr):**
1. developer.apple.com → Certificates → „+“ → **Developer ID Application** (nicht „Apple Development“,
   nicht „Mac App Distribution“). CSR mit Schlüsselbundverwaltung erzeugen, Zertifikat laden, doppelklicken.
2. Zertifikat + privaten Schlüssel als `.p12` exportieren (Passwort setzen) → `base64 -i cert.p12` → Secret.
3. App Store Connect → Users and Access → Integrations → **App Store Connect API** → Schlüssel mit Rolle
   „Developer“ anlegen; Issuer-ID, Key-ID und `.p8` sichern → Secrets.
4. `npx tauri signer generate -w ~/.tauri/cortex-updater.key` → privater Schlüssel + Passwort als Secrets,
   öffentlicher Schlüssel in `tauri.conf.json` → `plugins.updater.pubkey`.

**Konfiguration** (`tauri.conf.json`, Ergänzungen):
```json
{
  "bundle": {
    "createUpdaterArtifacts": true,
    "macOS": {
      "minimumSystemVersion": "13.0",
      "hardenedRuntime": true,
      "entitlements": "entitlements.plist",
      "signingIdentity": null,
      "dmg": { "windowSize": { "width": 640, "height": 400 } }
    }
  },
  "plugins": {
    "updater": {
      "pubkey": "<öffentlicher minisign-Schlüssel>",
      "endpoints": ["https://github.com/<org>/cortex/releases/latest/download/latest.json"]
    },
    "deep-link": { "desktop": { "schemes": ["cortex"] } }
  }
}
```
`entitlements.plist`: Hardened Runtime ohne Ausnahmen; nur `com.apple.security.device.audio-input`
(Meetings/Sprache, `02_superset_funktionen.md`). `Info.plist`-Texte: `NSMicrophoneUsageDescription`,
`NSCalendarsFullAccessUsageDescription`, `NSAppleEventsUsageDescription` (Admin-Symlink),
`NSSpeechRecognitionUsageDescription` falls benutzt. **[prüfen]** ob Tauri die Sidecars mit
Hardened Runtime signiert; sonst `codesign --force --options runtime --timestamp --sign "$ID"` für
`cortex`, `cortex-verify` und `CortexNative` vor dem Bundle-Signieren.

**Pro Release (CI, §8.6):**
1. `scripts/bundle.sh` mit `APPLE_SIGNING_IDENTITY`, `APPLE_API_ISSUER`, `APPLE_API_KEY`,
   `APPLE_API_KEY_PATH` gesetzt → Tauri signiert die App und notarisiert sie.
2. `.dmg` signieren: `codesign --sign "$APPLE_SIGNING_IDENTITY" --timestamp CORTEX_<v>_universal.dmg`.
3. `.dmg` notarisieren: `xcrun notarytool submit CORTEX_<v>_universal.dmg --key "$APPLE_API_KEY_PATH"
   --key-id "$APPLE_API_KEY" --issuer "$APPLE_API_ISSUER" --wait` (Ergebnis `Accepted`, sonst
   `notarytool log <id>` ausgeben und abbrechen).
4. Stapeln: `xcrun stapler staple` auf `.app` und `.dmg`, `xcrun stapler validate`.
5. Prüfen: `codesign --verify --deep --strict --verbose=2 CORTEX.app`,
   `spctl --assess --type execute -vv CORTEX.app` (erwartet „source=Notarized Developer ID“),
   `spctl --assess --type open --context context:primary-signature -vv CORTEX.dmg`.
6. Updater: `CORTEX.app.tar.gz` + `.sig` hochladen, `latest.json`
   (`{version, notes, pub_date, platforms: {"darwin-aarch64": {signature, url}, "darwin-x86_64": {…}}}`,
   bei universal zeigen beide auf dasselbe Archiv **[prüfen]**).

**Solange nicht notarisiert** (Grundlage §14): ad-hoc signiert (`codesign -s -`), README-Anleitung:
`.dmg` öffnen, App nach Programme ziehen, beim ersten Öffnen Systemeinstellungen → Datenschutz &
Sicherheit → „Trotzdem öffnen“; Hinweis, dass der erste Start einige Minuten dauern kann (Migration,
Import). Der Updater ist in diesem Zustand aus (ohne stabile Signatur würde jedes Update die
Schlüsselbund-Freigaben brechen).

**Updater-Verhalten:** Prüfung beim Start und alle 6 h (nur Versionsabfrage an GitHub; in „What can
leave this Mac“ gelistet; im Set-Up als sichtbarer Haken „Check for updates“, vom Menschen mit Set Up
bestätigt, jederzeit abschaltbar). Download im Hintergrund, dann dezente Zeile in der Statuszone
„Update 1.2.0 ready · Restart“. Installation nie mitten in einem Ledger-Schreibvorgang: Die App ruft
vorher `POST /api/service/restart?after_update=1`, der Dienst beendet Jobs sauber (§1.5), danach
`app.restart()`; der neue Dienst migriert die DB (vorher automatisches Backup der DB-Datei nach
`backups/pre-update-<version>.db`, 3 werden behalten).

### 8.8 Plugin-Sandbox (Phase 8)

Ein Plugin ist ein Ordner/ZIP mit `cortex-plugin.json`:
```json
{ "id": "com.example.reading-stats", "name": "Reading stats", "version": "1.0.0", "api": 1,
  "ui": "dist/ui.js", "headless": "dist/main.js",
  "permissions": ["read:records", "read:notes", "write:notes", "ui:view", "mcp:tools", "net:api.example.com"],
  "spaces": ["Writing"],
  "contributes": { "views": [{ "id": "reading", "title": "Reading" }], "commands": [{ "id": "refresh", "title": "Refresh reading stats" }],
                   "mcpTools": [{ "name": "reading_summary", "inputSchema": { "type": "object", "properties": {} } }],
                   "importers": [] } }
```
- **Installation**: Dialog zeigt Rechte in Klartext; Hash der Plugin-Dateien wird gespeichert, jede
  Änderung braucht erneutes Ja.
- **UI-Teil**: läuft in einem `<iframe sandbox="allow-scripts">` (opaker Origin) aus dem eigenen
  Protokoll `cortex-plugin://<id>/`, CSP `default-src 'none'; script-src 'self'; style-src 'self'
  'unsafe-inline'; img-src 'self' data:; connect-src 'none'`. Kommunikation nur über `postMessage`-RPC
  (`comlink`); der Host prüft jedes Recht pro Aufruf.
- **Headless-Teil** (Importer, Befehle, MCP-Tools, auch bei geschlossenem Fenster): `rquickjs` im
  Dienst, eine Runtime pro Plugin, Speichergrenze 64 MB, CPU-Grenze 2 s pro Aufruf (Interrupt-Handler),
  keine eingebauten Datei- oder Netz-APIs. Host-Funktionen `cortex.search`, `cortex.notes.*`,
  `cortex.fetch` (nur für in `net:` erlaubte Hosts, über `reqwest`).
- **Schreiben** geht ausschliesslich über die ToolRegistry mit `client = plugin:<id>`; jede Schreibaktion
  ist ein Ledger-Eintrag mit Plugin-Name (Grundlage §14). Plugin-MCP-Tools heissen
  `plugin_<id-kurz>__<name>`, Schemas werden beim Laden validiert, Klasse höchstens `write`.

### 8.9 Menüleisten-App und Set-Up-Bildschirm

**Menüleiste** (Tauri `TrayIconBuilder`, Template-Icon 18×18 @1x/@2x, schwarz/transparent; Zustand
„recording“ als kleiner gefüllter Punkt, „paused“ hohl, „needs approval“ mit Ring):
```
● Record Live                     (CheckMenuItem, ⌥⌘R)
  Recording · 120,344 entries · sealed today 19:04      (deaktiviert, Statuszeile)
  Pause for 1 hour
──────────────
  Quick Capture…                  ⌥⌘K
  Request an Export ▸  ChatGPT · Claude · Gemini
──────────────
  Claude Code wants access…       (nur bei offener Freigabe, öffnet das Approval-Panel)
  Open CORTEX                     ⌘O
  Settings…
──────────────
  Quit window (recording continues)
  Stop CORTEX completely…         (fragt, Pause wird als datierte Lücke vermerkt)
```
Fenster schliessen = verstecken; Aktivierungsrichtlinie `Regular` bei sichtbarem Fenster,
`Accessory` sonst (kein Dock-Symbol). Single-Instance + Deep Links (`cortex://view/<name>`,
`cortex://approve?request=`, `cortex://entry/<ref>`).

**Set-Up-Bildschirm** (erster Start; Gestaltung in `08_design_bildschirme.md`):
1. **Erkennen** (parallel, < 2 s): Agenten (§2.12), Claude-Code-Historie (Grösse), Obsidian-Vaults,
   FileVault, Cloud-Ordner, freie Platte.
2. **Liste „What will be installed“** mit je einer Zeile und Haken: Background service (Pflicht) · An
   empty private record (Pflicht; Ort, Rechte 700, Schlüssel im Schlüsselbund) · Local servers for MCP and
   API on 127.0.0.1 (Pflicht) · The `cortex` command (optional, an) · Claude Code hooks (optional, an,
   wenn Claude Code gefunden) · Chrome extension (optional, aus) · Check for updates (optional, an).
   Darunter **jeder gefundene Agent beim Namen** mit Haken „Connect“ und Link „show change“ (Diff).
3. **Set Up** → Schrittliste mit Live-Status; jeder Schritt ist idempotent, hat einen Prüfschritt und
   einen Rückbau: (a) Record anlegen + Schlüssel, (b) Symlink `bin/cortex`, (c) Dienst registrieren
   (SMAppService) und auf `ready` warten (≤ 10 s), (d) Ports binden prüfen, (e) `cortex` in
   `/usr/local/bin`, (f) Hooks, (g) Agenten-Configs (§2.12), (h) Erweiterung. Pflicht-Schritt schlägt fehl →
   klare Meldung + **Try again**, nichts Halbes bleibt zurück; optionaler Schritt schlägt fehl → gelbe
   Zeile, weiter.
4. Danach Übergang zum Bring-in-Hub und zur Geburt des Gehirns (`04_import.md`,
   `09_visualisierung_animation.md`).
5. `settings.setup.completed_version` wird gesetzt; spätere Starts fragen nichts mehr. Neue
   installierbare Teile in späteren Versionen erscheinen nur als Hinweis in Settings. Bei jedem Start
   läuft still `doctor` (Symlink, Dienst, Ports, Configs) und repariert, was ohne Rückfrage reparierbar ist.

### 8.10 Logging

- `tracing` mit Rolling-Dateien in `~/Library/Logs/CORTEX/`: `cortexd.log`, `app.log` (Rust + Webview über
  `tauri-plugin-log`), `hooks.log`, `proxy.log`, `mcp.log`. JSON-Zeilen
  (`ts, level, component, event, client, duration_ms, request_id, error_code`), täglich rotiert,
  Aufbewahrung 14 Tage oder 200 MB.
- **Keine Inhalte in Logs**: Ein eigener `tracing`-Layer verwirft Felder namens `text`, `prompt`,
  `query`, `body`, `content`, `excerpt`, `authorization`, `x-api-key`, `token` und ersetzt sie durch
  Länge + Hash-Präfix. `log.include_content = true` nur für Fehlersuche, mit Warnbanner, schaltet sich
  nach 1 h selbst ab. Test 38 prüft das.
- Stufen über `CORTEX_LOG` (EnvFilter-Syntax, z. B. `cortex_mcp=debug,info`) oder `log.level`.
- Webview: `window.onerror` und `unhandledrejection` gehen an `app.log`; in Entwicklung zusätzlich
  Konsole. Abnahme verlangt null Einträge auf `error`-Stufe beim Durchklicken (Grundlage §0b).
- Panics: Panic-Hook schreibt `crash-<zeit>.txt` (Backtrace, Version, kein Inhalt) und beendet; launchd
  startet neu. Beim nächsten App-Start: dezenter Hinweis mit „Open log folder“. Keine Telemetrie,
  nichts wird gesendet (Grundlage §12).

### 8.11 Konfiguration

Zwei Ebenen:
1. **`cortex.toml`** (vor dem Öffnen der DB nötig): `[paths] home`, `[api] port = 7788`,
   `[proxy] port = 7777`, `[log] level = "info"`, `retention_days = 14`, `[service] low_power = false`.
   Umgebungsvariablen überschreiben: `CORTEX_HOME`, `CORTEX_LOG`, `CORTEX_API_PORT`, `CORTEX_PROXY_PORT`,
   `CORTEX_DEV=1` (erlaubt Dev-Origin, schaltet Updater aus).
2. **Tabelle `settings`** (alles andere, Schlüssel → JSON). Jeder Schlüssel ist in
   `cortex-tools/src/settings_schema.rs` registriert: Typ, Standard, Validierung, `outbound: bool`
   (erscheint in „What can leave this Mac“), `restart: bool`. Unbekannte Schlüssel werden abgelehnt.

Schlüssel aus dieser Datei:

| Schlüssel | Standard | Bedeutung |
|---|---|---|
| `mcp.http.enabled` | `true` | Streamable HTTP an (nur 127.0.0.1) |
| `mcp.text_mode` | `"compact"` | §2.6, pro Client überschreibbar |
| `agents.approval_wait_s` | `45` | §2.3 |
| `agents.default_ui_control` | `{"claude-code":true,"claude-desktop":true,"*":false}` | Fenster-Tools |
| `confirm.policy` | `"human"` | §2.5 |
| `recall.default_budget_tokens` | `2000` | MCP-Standard |
| `hooks.session_start.budget_tokens` | `1500` | §3.3 |
| `hooks.prompt.budget_tokens` | `1200` | §3.4 |
| `hooks.pre_tool.enabled` / `.mode` / `.min_severity` | `false` / `"context"` / `"high"` | §3.5 |
| `proxy.enabled` | `false` | §6 (outbound) |
| `proxy.injection_mode` | `"system"` | §6.4 |
| `proxy.recall_timeout_ms` | `300` | §6.4 |
| `proxy.strict` | `false` | §6.2 |
| `updates.check` | im Set-Up gewählt | §8.7 (outbound) |
| `cli.symlink` | `"/usr/local/bin/cortex"` | §1.1 |
| `log.include_content` | `false` | §8.10 |

---

## Tests & Abnahme

1. Nur 127.0.0.1: `lsof -nP -iTCP -sTCP:LISTEN` zeigt nur `127.0.0.1:7788` und `127.0.0.1:7777`; eine andere Bind-Adresse ist im Code nicht konfigurierbar.
2. `/api/status` ohne bzw. mit falschem Token → `401 UNAUTHENTICATED`; Token-Vergleich mit `subtle` (Unit-Test).
3. `Host: evil.com` → `421`; `Origin: https://evil.com` → `403`.
4. UDS: Socket-Datei hat Rechte 600; Verbindung eines anderen Benutzers wird abgelehnt (`getpeereid`).
5. `cortex mcp`: `initialize` liefert unterstützte `protocolVersion`, Capabilities tools/resources/prompts/logging, nicht leere `instructions`; stdout enthält ausschliesslich JSON-RPC-Zeilen.
6. MCP Inspector bzw. offizielle Konformitätsprüfung läuft gegen stdio und HTTP ohne Fehler **[prüfen]** verfügbares Werkzeug.
7. `tools/list` (voll berechtigter Client) enthält alle 47 Tools der Grundlage; jedes `inputSchema` ist gültiges JSON Schema 2020-12, `additionalProperties: false`, ohne `$ref`.
8. Snapshot-Test (`insta`) aller Tool-Schemas; jede Änderung ohne Snapshot-Update ist rot.
9. HTTP-Session: `initialize` liefert `Mcp-Session-Id`; Anfrage ohne ID → `400`; `DELETE` → `204`; danach `404`.
10. Aufruf mit `progressToken` über HTTP liefert `text/event-stream` mit Progress vor dem Ergebnis; Wiederaufnahme mit `Last-Event-ID` liefert verpasste Ereignisse.
11. Freigabe: neuer Client ruft `recall` → Approval-Panel erscheint; simuliertes Touch-ID-Ja (`CORTEX_TEST_LA=allow`) → Ergebnis kommt im selben Aufruf.
12. Ohne Reaktion → nach `approval_wait_s` `APPROVAL_PENDING` (retryable); späteres Ja → nächster Aufruf liefert Daten.
13. „Never“ → sofort `AGENT_NOT_APPROVED`; Hooks dieses Clients geben leere Ausgabe.
14. Geänderter Fingerprint (anderer Pfad/Signatur) → neue Freigabe nötig.
15. Medical `local_only`: Cloud-Client sucht einen Medical-Begriff → keine Treffer, `hidden.count ≥ 1`, keine Titel, `total` ohne Medical.
16. Passage einer versiegelten Kategorie erscheint in keiner Tool-Ausgabe (`‹withheld:sealed›`, `withheld_count` > 0).
17. `remember` → Record mit `author = machine`, Client-Name, Ledger-Eintrag, Siegel `verified`; Input mit `author: "human"` → `INVALID_ARGUMENT`.
18. Hook `prompt`: p95 < 300 ms über 200 Aufrufe auf der 50k-Demo-Akte; Hook `stop` < 20 ms.
19. Dienst gestoppt → `cortex hook prompt` Exit 0, stdout leer, < 300 ms, `hooks.log`-Zeile ohne Prompt-Inhalt.
20. SessionStart-Ausgabe ist gültiges JSON mit `hookEventName = SessionStart` und `additionalContext` beginnend mit `<cortex_memory`; Fuzz (1000 zufällige stdin-Eingaben, `proptest`) erzeugt nie Exit ≠ 0 und nie `decision: block`.
21. Zwei Prompts derselben Session → bereits gelieferte Lessons erscheinen beim zweiten nur als Verweiszeile.
22. Ende-zu-Ende in Claude Code: bekannte Lesson der Demo-Akte („Before long renders, ask first“) wird eingespielt und befolgt; Video aufgenommen (Grundlage Phase 4).
23. `cortex hooks install` lässt fremde Hooks unverändert, legt Sicherung an; `uninstall` stellt den semantisch identischen Ausgangszustand wieder her.
24. Config-Merge für alle 8 Clients (Golden Files): andere Server bleiben, Kommentare in TOML/JSONC bleiben, `remove` entfernt nur `cortex`.
25. Jedes Copy-Config-Snippet parst im Zielformat; HTTP-Snippet mit Token verbindet erfolgreich (rmcp-Testclient).
26. `run_schema` ohne Token → `needs_confirmation`, kein Job; Token vor menschlichem Ja → `NEEDS_CONFIRMATION`; nach Ja → Job läuft; geänderter Input → `CONFIRMATION_EXPIRED`.
27. Undo: `file_entries` → `undo` stellt Zuordnung her; `edit_entry` → `undo` erzeugt neuen `amend` mit altem Text (Ledger wächst); `prove` → `undo` → `NOT_UNDOABLE`.
28. `edit_entry` eines Agenten auf einen `human`-Eintrag → `status: proposed`, Inbox-Eintrag, Original unverändert.
29. `show_view("clock")` → `ui/state.view = clock` innerhalb 1 s, Banner sichtbar, `undo` stellt vorige Ansicht her; App geschlossen → wird gestartet; `ui_control = false` → Tool fehlt in `tools/list`.
30. `read_window` ohne Freigabe enthält keine Titel oder Auszüge.
31. Parität: Für jedes Tool liefert `cortex tool <name>` mit dem Beispiel-Input dasselbe `structuredContent` wie MCP und `POST /api/tools/{name}`.
32. CLI-Exit-Codes: Dienst aus → 3, unbekannte ID → 4, `verify` rot → 7, gesperrt → 9, falsches Argument → 2.
33. `--json`: stdout ist genau ein parsebares JSON-Objekt; Fortschritt nur bei TTY auf stderr.
34. `cortex add` im PTY → `human`; über Pipe mit `CLAUDECODE=1` → `machine`, Client `cli:claude-code`; `--as-human` → Exit 2.
35. launchd: nach Set Up läuft der Dienst nach Neuanmeldung; `kill -9` → nach ≤ 10 s wieder da; zweite Instanz endet mit Exit 0.
36. Alter Dienst + neue CLI → Neustart wird ausgelöst, danach gleiche Version.
37. Proxy Anthropic-Streaming gegen `wiremock`: 200 SSE-Ereignisse kommen byte-identisch an, Zusatz ≤ 2 ms p95 pro Ereignis; gespeicherte Records enthalten zusammengesetzten Text und Tool-Use-JSON.
38. Nach der gesamten Testsuite: Suche in allen Logs nach zehn bekannten Prompt-Sätzen und dem Test-API-Key → 0 Treffer.
39. Proxy OpenAI: `tool_calls`-Fragmente korrekt zusammengesetzt, `[DONE]` weitergegeben, `usage` gespeichert.
40. Einspielen: Anthropic-`system`-String wird Array mit angehängtem `<cortex_memory>`-Block, vorhandene `cache_control`-Blöcke unverändert davor; OpenAI nutzt `developer`, wo vorhanden; ein vorhandener `<cortex_memory>`-Block wird entfernt.
41. Recall künstlich 1 s langsam → Anfrage geht ohne Gedächtnis durch, `x-cortex-memory: skipped; reason=timeout`, Zusatzlatenz ≤ 350 ms.
42. API-Key erscheint nie in DB inkl. WAL (Dump-Suche → 0); Anfrage ohne App-Pfad → kein Einspielen; Upstream ist nicht per Header überschreibbar.
43. Upstream-`401` wird unverändert durchgereicht; Upstream nicht erreichbar → `502` im Anbieterformat.
44. Client bricht nach 3 Ereignissen ab → Upstream-Verbindung binnen 100 ms geschlossen, Records als `partial` markiert.
45. `/api/openapi.json` enthält jede Route aus §7; Client-Token auf `/api/records` → `403`.
46. Ein MCP-`recall` erzeugt `recall.started`, `recall.read`, `recall.done` in dieser Reihenfolge; SSE-Reconnect liefert verpasste Ereignisse.
47. 100 `recall`/s von einem Client → `RATE_LIMITED` mit `retry_after_ms`; ein anderer Client bleibt unbeeinträchtigt.
48. `bench.sh`: `recall` p95 < 300 ms, `search` < 150 ms, `lessons_for` < 80 ms auf 50k-Demo und echter Akte.
49. `scripts/check.sh` grün; `lipo -archs` zeigt `arm64 x86_64` für App und Sidecars.
50. Notarisierte Version: `spctl --assess` meldet „Notarized Developer ID“, `stapler validate` ok, Start auf frischem Mac ohne Gatekeeper-Warnung.
51. Updater n → n+1 mit Test-Schlüssel: Signatur ok; manipuliertes Archiv wird abgelehnt; nach Update läuft der neue Dienst, `pre-update`-Sicherung existiert, `cortex verify` grün.
52. Set-Up auf frischem Konto bis zum ersten Nebel < 5 min; alle Ports 7788–7799 belegt → klare Meldung, kein halber Zustand; zweiter Start fragt nichts.
53. Record Live aus → neue Claude-Code-Session erzeugt keine Records; Pause steht als datierte Lücke im Ledger.
54. Plugin ohne `net:` → `fetch` scheitert; Endlosschleife im Headless-Teil wird nach 2 s abgebrochen, Dienst lebt; Plugin-Schreibaktion erzeugt Ledger-Eintrag mit Plugin-Name.
55. Abo auf `cortex://lessons`, dann `correct` → `notifications/resources/updated` innerhalb 3 s.
56. `import("~/.ssh/id_rsa")` und ein Symlink im Home auf `~/.ssh` → `PATH_NOT_ALLOWED`.
57. Dienst-Neustart während einer stdio-Session → offene Anfrage bekommt `CORTEX_UNAVAILABLE`, danach `tools/list_changed`, folgende Aufrufe funktionieren.

---

## Schema-Ergänzungen

```sql
-- Agenten (MCP-Clients, Hooks, Proxy-Apps, Plugins, CLI)
CREATE TABLE agent_clients(
  id INTEGER PRIMARY KEY, slug TEXT NOT NULL UNIQUE, display_name TEXT NOT NULL, vendor TEXT,
  kind TEXT NOT NULL CHECK(kind IN ('mcp','hook','proxy','plugin','cli','app')),
  locality TEXT NOT NULL DEFAULT 'unknown' CHECK(locality IN ('cloud','local','unknown')),
  fingerprint TEXT, approval TEXT NOT NULL DEFAULT 'unknown' CHECK(approval IN ('unknown','pending','approved','denied','revoked')),
  approved_at TEXT, ui_control INTEGER NOT NULL DEFAULT 0, admin INTEGER NOT NULL DEFAULT 0,
  outbound INTEGER NOT NULL DEFAULT 0, text_mode TEXT NOT NULL DEFAULT 'compact',
  first_seen TEXT NOT NULL, last_seen TEXT, last_read_at TEXT);
CREATE TABLE agent_space_permissions(
  client_id INTEGER NOT NULL REFERENCES agent_clients(id) ON DELETE CASCADE,
  space_id INTEGER NOT NULL REFERENCES spaces(id) ON DELETE CASCADE,
  access TEXT NOT NULL CHECK(access IN ('read','write','none')), PRIMARY KEY(client_id, space_id));
CREATE TABLE agent_tokens(
  id INTEGER PRIMARY KEY, client_id INTEGER NOT NULL REFERENCES agent_clients(id) ON DELETE CASCADE,
  token_hash TEXT NOT NULL UNIQUE, created_at TEXT NOT NULL, last_used_at TEXT, revoked_at TEXT);
CREATE TABLE agent_approvals(
  id INTEGER PRIMARY KEY, client_id INTEGER NOT NULL REFERENCES agent_clients(id) ON DELETE CASCADE,
  tool TEXT, requested_at TEXT NOT NULL, expires_at TEXT NOT NULL,
  decision TEXT CHECK(decision IN ('allow','not_now','never','expired')), decided_at TEXT, spaces TEXT);
-- Bestätigungen (§2.5) und Undo (§2.8.6)
CREATE TABLE confirmations(
  id INTEGER PRIMARY KEY, client_id INTEGER REFERENCES agent_clients(id), tool TEXT NOT NULL,
  input_hash TEXT NOT NULL, estimate TEXT NOT NULL, policy TEXT NOT NULL CHECK(policy IN ('human','agent')),
  status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','approved','rejected','expired','used')),
  created_at TEXT NOT NULL, decided_at TEXT, expires_at TEXT NOT NULL);
CREATE TABLE undo_actions(
  id INTEGER PRIMARY KEY, client_id INTEGER REFERENCES agent_clients(id), tool TEXT NOT NULL,
  inverse TEXT NOT NULL, ledger_seq INTEGER, created_at TEXT NOT NULL, undoable_until TEXT, undone_at TEXT);
-- Audit aller Tool-Aufrufe (ohne Inhalte, nur Hash des Inputs)
CREATE TABLE tool_calls(
  id INTEGER PRIMARY KEY, client_id INTEGER REFERENCES agent_clients(id),
  surface TEXT NOT NULL CHECK(surface IN ('mcp','api','cli','hook','proxy','app','plugin')),
  tool TEXT NOT NULL, input_hash TEXT, status TEXT NOT NULL, error_code TEXT,
  latency_ms INTEGER, recall_id INTEGER, created_at TEXT NOT NULL);
CREATE INDEX tool_calls_client_time ON tool_calls(client_id, created_at);
-- Fremde Configs, die CORTEX geändert hat (§2.12, §3.8)
CREATE TABLE config_installs(
  id INTEGER PRIMARY KEY, client_slug TEXT NOT NULL, kind TEXT NOT NULL CHECK(kind IN ('mcp','hooks','plugin','extension')),
  target_path TEXT NOT NULL, block_hash TEXT NOT NULL, backup_path TEXT, installed_at TEXT NOT NULL, removed_at TEXT);
-- Memory-Proxy (§6)
CREATE TABLE proxy_apps(
  id INTEGER PRIMARY KEY, slug TEXT NOT NULL UNIQUE, name TEXT NOT NULL, key_hash TEXT NOT NULL,
  upstream_kind TEXT NOT NULL CHECK(upstream_kind IN ('anthropic','openai','openai_compatible')),
  upstream_base TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 1, inject INTEGER NOT NULL DEFAULT 1,
  store INTEGER NOT NULL DEFAULT 1, automated INTEGER NOT NULL DEFAULT 0, budget_tokens INTEGER NOT NULL DEFAULT 1500,
  client_id INTEGER REFERENCES agent_clients(id), created_at TEXT NOT NULL);
CREATE TABLE proxy_stats(
  app_id INTEGER NOT NULL REFERENCES proxy_apps(id) ON DELETE CASCADE, day TEXT NOT NULL,
  requests INTEGER NOT NULL DEFAULT 0, injected INTEGER NOT NULL DEFAULT 0, skipped TEXT NOT NULL DEFAULT '{}',
  tokens_injected INTEGER NOT NULL DEFAULT 0, recall_p50_ms INTEGER, recall_p95_ms INTEGER,
  upstream_errors INTEGER NOT NULL DEFAULT 0, records_stored INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(app_id, day));
-- Plugins (§8.8) und Browser-Erweiterung (§7)
CREATE TABLE plugins(
  id INTEGER PRIMARY KEY, plugin_id TEXT NOT NULL UNIQUE, name TEXT NOT NULL, version TEXT NOT NULL,
  files_hash TEXT NOT NULL, permissions TEXT NOT NULL, spaces TEXT NOT NULL DEFAULT '[]',
  enabled INTEGER NOT NULL DEFAULT 1, installed_at TEXT NOT NULL);
CREATE TABLE ext_pairings(
  id INTEGER PRIMARY KEY, extension_id TEXT NOT NULL, token_hash TEXT NOT NULL UNIQUE,
  paired_at TEXT NOT NULL, revoked_at TEXT);
-- Erweiterungen bestehender Tabellen
ALTER TABLE recall_log ADD COLUMN client_id INTEGER REFERENCES agent_clients(id);
ALTER TABLE recall_log ADD COLUMN surface TEXT;     -- mcp|hook|proxy|cli|api|app|plugin
ALTER TABLE recall_log ADD COLUMN tool TEXT;
ALTER TABLE recall_log ADD COLUMN session_id TEXT;  -- Claude-Code-Session bzw. MCP-Session
ALTER TABLE recall_log ADD COLUMN conv_key TEXT;    -- Proxy-Gesprächsschlüssel
ALTER TABLE records ADD COLUMN client_id INTEGER REFERENCES agent_clients(id);  -- schreibender Client; ob er in den kanonischen Inhalt eingeht, regelt 06_siegel_sicherheit.md
```

Abstimmungspunkte mit Nachbardateien: Tabellen für Ordner, Schemas, Läufe und Ausschlüsse kommen aus
`03_datenmodell.md` bzw. `04_import.md`; die Aufnahme des Client-Namens in den versiegelten Inhalt
regelt `06_siegel_sicherheit.md`.
