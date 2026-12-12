# 23 – Lese-Freigabe für CLI, Socket und App (Sicherheits-Nachtrag)

> Nachtrag, **verbindlich ab sofort und vor jeder weiteren Arbeit**. Die Lücke wurde am 2026-12-04 bei einer Ideen-Prüfung gefunden: Ein Kritiker hat sie im Code gelesen, und ich habe die Stellen nachgelesen. Ausgenutzt wurde sie nicht.
> Dieser Nachtrag präzisiert `07` §2.3 (Freigabe pro Agent), §2.4 (Rechte), §4.1 (CLI-Autorschaft) und §7 (REST-Rechte) sowie `06` („What can leave this Mac“, Touch ID). Wo er etwas anderes sagt, gilt er vor diesen Stellen.

## 1. Was heute falsch ist (Stand Code 2026-12-04)

| Stelle | Problem | Folge |
|---|---|---|
| `crates/cortex/src/mcp_host.rs`, `own_profile()` (ab Z. ~394) | Jeder Aufruf über den Unix-Socket wird zum Profil `cli`, jeder mit App-Token zu `app`. Beide werden automatisch `approved`, `admin = 1`, `outbound = 1`, `locality = 'local'` gesetzt. | Jeder Prozess des Benutzers liest die ganze Akte, auch eine KI mit Shell (Claude Code, Codex, Cursor), die in Settings abgelehnt wurde. |
| `crates/cortex-tools/src/access.rs` (~Z. 72) | `locality = local` darf `local_only`-Spaces lesen. | Zusammen mit der ersten Zeile: Medical ist für jeden Shell-Agenten lesbar, ohne Touch ID. |
| `crates/cortex/src/mcp_host.rs`, `approval_post()` (Z. ~309) | `allow` wird von **jedem** Socket-Aufrufer angenommen; `la_proof` (verlangt in `07` §7) wird nicht geprüft. | Ein Agent mit Shell kann sich selbst freigeben. |
| `crates/cortex/src/api.rs` (Z. ~303 und ~520) | Der Header `x-cortex-tty: 1` entscheidet über `human`. Er ist frei setzbar; `uds_guard` entfernt nur `x-cortex-client`. | Jeder lokale Prozess schreibt Einträge als „vom Menschen“ und schaltet Wege nach draussen ein (z. B. öffentliche Zeitstempel). |
| `crates/cortex/src/api.rs`, `uds_guard` (Z. ~1058) | Geprüft wird nur die UID. Die in `07` §7 verlangte Terminal-Prüfung über `LOCAL_PEERPID` fehlt. | Die Regel aus 07 steht nur auf dem Papier. |
| `api.token` (Datei, Modus 600) | Jeder Prozess desselben Benutzers kann sie lesen und ist damit `client = app` mit allen Rechten. | Gleiche Wirkung wie die erste Zeile, nur über TCP. |
| `crates/cortex/src/main.rs` (~Z. 690) | Die Agent-Erkennung (`CLAUDECODE` usw.) wirkt nur auf die Autorschaft beim Schreiben, nicht beim Lesen. Ausserdem läuft sie im Client, also in dem Prozess, der geprüft werden soll. | Lesen ist ungeschützt. |

**Grundsatz ab jetzt:** Der Socket und Dateien mit Modus 600 beweisen nur „derselbe macOS-Benutzer“. Sie beweisen **nicht** „der Mensch“. Auf diesem Mac laufen KI-Agenten mit Shell als derselbe Benutzer. Wer ein Aufrufer ist, entscheidet deshalb immer der **Dienst**, nie der Client.

## 2. Wer ruft an? Erkennung im Dienst

Für jede Verbindung auf dem Unix-Socket bestimmt der Dienst die Peer-PID (`getsockopt(LOCAL_PEERPID)`) und untersucht die Prozess-Vorfahren bis `launchd` (`proc_pidinfo`, `PROC_PIDTBSDINFO`):

1. **Code-Signatur** jedes Vorfahren (`SecCodeCopyGuestWithAttributes` mit PID, dann `SecCodeCheckValidity` gegen eine Anforderung):
   - CORTEX.app mit eigener Team-ID und Bundle-ID ergibt Klasse `app`.
   - Debug-Builds ohne Signatur: Pfad unter dem eigenen `target/` **und** Build-Feature `dev-identity`. Gibt es in Release-Builds nicht.
2. **Bekannte Agenten:** Pfad oder Bundle-ID eines Vorfahren aus `crates/cortex-tools/src/clients/known_clients.toml` (Claude Code, Codex, Cursor, Windsurf, VS Code, Gemini CLI, Antigravity …), **oder** eine Agent-Umgebungsvariable eines Vorfahren (`KERN_PROCARGS2`; gleiche Liste wie `07` §4.1).
3. **Terminal:** Hat der direkte Aufrufer ein kontrollierendes Terminal (`PROC_FLAG_CONTROLT`) und ist kein Vorfahre ein bekannter Agent?

Daraus ergibt sich genau eine Klasse:

| Klasse | Bedingung | Rechte |
|---|---|---|
| `app` | Signatur der eigenen App geprüft | wie heute `client = app`; `human`-Schreiben nur aus einer Handlung im Fenster |
| `cli:human` | Terminal, kein Agent unter den Vorfahren | Lesen wie ein lokaler, freigegebener Client; Schreiben als `human` nur bei TTY auf stdin **und** stdout (`07` §4.1) |
| `cli:<agent>` | ein bekannter Agent unter den Vorfahren | **dieselbe Freigabe und dieselben Rechte wie dieser Agent über MCP** (`07` §2.3, §2.4): erstes Lesen wartet auf Touch ID, Space-Rechte, Lokalität laut Katalog (Cloud-Agent = nicht `local`, also kein `local_only`), Recall Log, Ratenlimits. Schreiben immer `machine`. |
| `cli:unknown` | weder Terminal noch bekannter Agent (Skripte, launchd-Jobs, Kurzbefehle „Shell-Skript ausführen“) | ein eigener Client „Scripts“ in Settings → AI agents, Freigabe wie ein Agent (Touch ID beim ersten Lesen), Lokalität `unknown` (wie Cloud), Schreiben `machine` |

- Unklare Fälle werden **immer** zur strengeren Klasse.
- Die Erkennung läuft einmal pro Verbindung und wird für deren Dauer gemerkt, aber höchstens 60 s, damit der Aufwand klein bleibt (Spec 20).
- Die client-seitige Erkennung in `main.rs` bleibt nur als Hinweis für Meldungen. Entschieden wird im Dienst.

## 3. Regeln

1. **`x-cortex-tty` wird ignoriert.** `uds_guard` entfernt den Header wie `x-cortex-client`. `human` ergibt sich nur aus der Klasse (§2).
2. **Freigeben nur mit echtem Nachweis.** `allow` (`POST /api/approvals/{id}/decide`, `07` §7) nimmt der Dienst nur von Klasse `app` mit gültigem `la_proof` an. `la_proof` ist ein einmaliger Wert, den der Dienst ausgibt und den die App erst nach erfolgreichem `LAContext.evaluatePolicy` signiert zurückgibt. Der Schlüssel dafür liegt im Schlüsselbund mit Zugriffsgruppe nur für die App.
   - `cortex agents allow …` im Terminal öffnet die Touch-ID-Abfrage **in der App**, statt selbst zu entscheiden.
3. **Wege nach draussen einschalten** (Zeitstempel, KI-Anbieter, Sync, Download … `06`): immer Touch ID über die App mit `la_proof`, auch aus `cli:human`. Ein Terminal allein genügt nicht mehr.
4. **`local_only` lesen** dürfen nur `app`, `cli:human` und Agenten, deren Lokalität im Katalog geprüft `local` ist (z. B. Ollama-basierte). Alles andere sieht diese Spaces als `hidden`.
5. **`api.token` liegt nicht mehr auf der Platte.**
   - Die App holt sich nach ihrem Start über den Socket (Klasse `app`, Signatur geprüft) ein frisches Token für ihr WebView.
   - Das Token lebt nur im Speicher und gilt bis zum Ende der App.
   - Eine vorhandene Datei `api.token` wird beim ersten Start gelöscht.
   - Die CLI benutzt nur noch den Socket, nie TCP.
6. **`own_profile()` setzt nie mehr automatisch `approved`, `admin` oder `outbound`.** Die Rechte kommen aus der Klasse.
7. **MCP-Brücke** (`cortex mcp`, `07` §2.1): Sie wird von einem Agenten gestartet, ist also Klasse `cli:<agent>`. Ihr Client-Token muss zum erkannten Agenten passen; sonst gilt die strengere Klasse.
8. **Fehlermeldungen** an Agenten sagen nur, was der Mensch tun kann („Allow it in CORTEX → Settings → AI agents“), nie, wie man die Prüfung umgeht.

## 4. Rückblick (einmalig)

Ein Skript `scripts/audit_cli_reads.mjs` (nur lesend) zählt im `recall_log` und im `egress_log` seit Beginn:

- alle Lesezugriffe der Profile `cli` und `app`, getrennt nach Tageszeit und Space;
- alle `human`-Einträge, die über den Socket ohne Fenster-Handlung entstanden sind (soweit erkennbar).

Ergebnis nach `docs/SECURITY.md` als Abschnitt „CLI read gap (closed D-…)“ mit Zahlen. Es werden keine Inhalte ins Dokument kopiert. Gibt es verdächtige `human`-Einträge, wird nichts gelöscht; sie werden dem Menschen in der Inbox zur Prüfung gezeigt.

## 5. Abnahmetests

1. Ein Prozess, der als Kind eines Fake-„Claude Code“ läuft (Pfad aus dem Katalog, Test-Fixture), ruft `cortex recall` auf → `NEEDS_APPROVAL` / wartet auf Freigabe. Nach Ablehnung ist das Ergebnis leer, und Medical ist `hidden`.
2. Derselbe Prozess setzt `x-cortex-tty: 1` und ruft `add` → Eintrag ist `machine`, `client = cli:<agent>`.
3. Derselbe Prozess schickt `allow` an `/api/approvals/{id}/decide` → `UNAUTHENTICATED`, ohne `la_proof` und ohne Klasse `app`.
4. Derselbe Prozess versucht, öffentliche Zeitstempel einzuschalten → abgelehnt, auch mit TTY-Header.
5. Ein Skript ohne Terminal (launchd-artig) → Klasse `cli:unknown`, Client „Scripts“ erscheint in Settings und braucht Freigabe.
6. Ein echtes Terminal ohne Agent-Vorfahren → `cli:human`, liest wie bisher. `cortex add` im TTY schreibt `human`.
7. `api.token` existiert nach dem Start nicht auf der Platte. Ein TCP-Aufruf mit dem alten Datei-Token wird abgelehnt.
8. Die App erhält ihr Token nur mit gültiger Signatur. Ein unsignierter Prozess, der sich als App ausgibt, bekommt keines.
9. Release-Build enthält `dev-identity` nicht (Symbol-Test).
10. Alle bestehenden MCP-Vertragstests und Freigabe-Tests aus `07` sind grün. Die Recall-Latenz für freigegebene Clients bleibt p95 < 300 ms (Erkennung wird pro Verbindung gemerkt).
11. Das Rückblick-Skript läuft und schreibt seinen Abschnitt in `docs/SECURITY.md`.
12. RAM-Budgets aus Spec 20 unverändert.
