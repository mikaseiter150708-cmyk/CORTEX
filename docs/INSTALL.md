# Installing CORTEX / CORTEX installieren

(Deutsch weiter unten.)

## English

1. Open `CORTEX_<version>_universal.dmg` (double-click). One file for every Mac with macOS 13
   Ventura or later: Apple silicon and Intel.
2. Drag **CORTEX** onto **Applications**.
3. Open CORTEX from Applications.

### "CORTEX cannot be opened" — Open Anyway

Until CORTEX is notarised by Apple, macOS stops the first start with a message such as *"CORTEX"
cannot be opened because Apple cannot check it for malicious software* (or *"…Not Opened"*).
This happens once:

1. Click **Done** (or **OK**) in that message. Do **not** click *Move to Trash*.
2. Open **System Settings → Privacy & Security**.
3. Scroll down to **Security**. There is a line *"CORTEX" was blocked to protect your Mac.*
4. Click **Open Anyway**, confirm with your password or Touch ID, then click **Open**.

From then on CORTEX opens normally. (On macOS 13 and 14 you can instead Control-click CORTEX in
Applications, choose **Open**, then **Open** again.)

### The first start

- The first start can take a few minutes on a large history (the record is created, then the
  sources you choose are brought in). The window shows what is happening.
- CORTEX sets up: a background service (it starts at login and keeps recording when the window is
  closed), an empty, encrypted record in `~/Library/Application Support/CORTEX` (key in your
  keychain), local servers on `127.0.0.1` for MCP and the API, and optionally the `cortex` command
  and the Claude Code hooks. Each line can be seen before **Set Up** is clicked.
- Then: start film, "Create your cortex" (name, password, Touch ID), your recovery key (write it
  down), and the onboarding: sources, AI mode (`Use my AI subscription | Local | No AI`), Start.

### Check the installation

```sh
cortex doctor          # one line per check: OK, WARN, FAIL, SKIP
cortex doctor --fix    # repairs the command link, the Spotlight marker, folder rights
```

### Remove

Quit CORTEX (menu-bar item → Quit CORTEX), then `cortex service uninstall` and move CORTEX to the
Trash. Your record stays in `~/Library/Application Support/CORTEX` until you delete that folder
yourself (make an export or a backup first: `cortex export --format zip`, `cortex backup --to …`).

### Intel Macs

Everything works the same. The built-in AI (Settings → Models) runs on the processor instead of the
graphics chip, so it is several times slower.

### Updates

CORTEX asks for updates only while **Check for updates** is on (Set-Up, or Settings → What can
leave this Mac). It is off by default, and builds that are not signed and notarised have no updater
at all. An update is installed only when its signature matches the key built into CORTEX.

### Windows

1. Download `CORTEX_<version>_x64-setup.exe` and double-click it.
2. The installer is not signed yet, so Windows SmartScreen shows "Windows protected your PC". Click
   **More info**, check that the app is `CORTEX_<version>_x64-setup.exe`, then click **Run anyway**.
   Windows asks this once for this file.
3. The installer puts CORTEX into `%LOCALAPPDATA%\CORTEX` for your Windows user (no administrator
   rights) with a Start menu entry. If WebView2 is missing (older Windows 10), it is fetched from
   Microsoft during the install.
4. The first start makes your record in `%APPDATA%\CORTEX`. Only your Windows user can open the
   folder; the record's key is kept by Windows Credential Manager. The service starts with Windows
   (an entry under your user's "Run" key; turn it off in Task Manager → Startup apps).
5. Check: open a terminal in the CORTEX folder and run `cortex.exe doctor`.
6. Remove: Settings → Apps → Installed apps → CORTEX → Uninstall. Your record stays in
   `%APPDATA%\CORTEX` until you delete the folder.

## Deutsch

1. `CORTEX_<version>_universal.dmg` öffnen (Doppelklick). Eine Datei für jeden Mac mit macOS 13
   Ventura oder neuer: Apple Silicon und Intel.
2. **CORTEX** auf **Programme** ziehen.
3. CORTEX aus „Programme“ starten.

### „CORTEX kann nicht geöffnet werden“ – Trotzdem öffnen

Solange CORTEX nicht von Apple notarisiert ist, hält macOS den ersten Start an, mit einer Meldung
wie *„CORTEX“ kann nicht geöffnet werden, da Apple darin nicht nach Schadsoftware suchen kann*
(oder *„…nicht geöffnet“*). Das passiert nur einmal:

1. In der Meldung **Fertig** (bzw. **OK**) klicken – **nicht** *In den Papierkorb legen*.
2. **Systemeinstellungen → Datenschutz & Sicherheit** öffnen.
3. Nach unten zu **Sicherheit** scrollen. Dort steht *„CORTEX“ wurde blockiert, um deinen Mac zu
   schützen.*
4. **Trotzdem öffnen** klicken, mit Passwort oder Touch ID bestätigen, dann **Öffnen** klicken.

Danach öffnet sich CORTEX normal. (Unter macOS 13 und 14 geht auch: CORTEX in „Programme“ mit
gedrückter ctrl-Taste anklicken, **Öffnen** wählen, nochmals **Öffnen**.)

### Der erste Start

- Der erste Start kann bei einer grossen Historie einige Minuten dauern (die Akte wird angelegt,
  dann werden die gewählten Quellen eingelesen). Das Fenster zeigt, was gerade passiert.
- CORTEX richtet ein: einen Hintergrunddienst (startet bei der Anmeldung, nimmt weiter auf, wenn das
  Fenster zu ist), eine leere, verschlüsselte Akte in `~/Library/Application Support/CORTEX`
  (Schlüssel im Schlüsselbund), lokale Server auf `127.0.0.1` für MCP und die API, auf Wunsch den
  Befehl `cortex` und die Claude-Code-Hooks. Jede Zeile ist vor **Set Up** sichtbar.
- Danach: Startfilm, „Create your cortex“ (Name, Passwort, Touch ID), der Recovery-Key (aufschreiben)
  und das Onboarding: Quellen, KI-Modus (`Use my AI subscription | Local | No AI`), Start.

### Installation prüfen

```sh
cortex doctor          # eine Zeile pro Prüfung: OK, WARN, FAIL, SKIP
cortex doctor --fix    # repariert Befehls-Link, Spotlight-Marker, Ordnerrechte
```

### Entfernen

CORTEX beenden (Menüleiste → Quit CORTEX), dann `cortex service uninstall` und CORTEX in den
Papierkorb legen. Die Akte bleibt in `~/Library/Application Support/CORTEX`, bis du den Ordner
selbst löschst (vorher exportieren oder sichern: `cortex export --format zip`, `cortex backup --to …`).

### Intel-Macs

Alles funktioniert gleich. Die eingebaute KI (Settings → Models) rechnet auf dem Prozessor statt auf
dem Grafikchip und ist deshalb mehrfach langsamer.

### Updates

CORTEX fragt nur nach Updates, solange **Check for updates** an ist (Set-Up oder Settings → What can
leave this Mac). Ab Werk ist es aus, und Builds ohne Signatur und Notarisierung haben gar keinen
Updater. Ein Update wird nur installiert, wenn seine Signatur zum eingebauten Schlüssel passt.

### Windows

1. `CORTEX_<version>_x64-setup.exe` laden und doppelklicken.
2. Das Installationsprogramm ist noch nicht signiert, darum zeigt Windows SmartScreen „Der Computer
   wurde durch Windows geschützt“. Auf **Weitere Informationen** klicken, prüfen, dass die App
   `CORTEX_<version>_x64-setup.exe` heisst, dann **Trotzdem ausführen** klicken. Windows fragt für
   diese Datei nur einmal.
3. Das Programm installiert CORTEX nach `%LOCALAPPDATA%\CORTEX` für deinen Windows-Benutzer (ohne
   Administratorrechte) mit einem Eintrag im Startmenü. Fehlt WebView2 (älteres Windows 10), wird es
   während der Installation von Microsoft geladen.
4. Der erste Start legt deine Akte in `%APPDATA%\CORTEX` an. Nur dein Windows-Benutzer kann den
   Ordner öffnen; den Schlüssel der Akte verwahrt die Windows-Anmeldeinformationsverwaltung. Der
   Dienst startet mit Windows (ein Eintrag unter dem „Run“-Schlüssel deines Benutzers; abschalten im
   Task-Manager → Autostart-Apps).
5. Prüfen: im CORTEX-Ordner ein Terminal öffnen und `cortex.exe doctor` ausführen.
6. Entfernen: Einstellungen → Apps → Installierte Apps → CORTEX → Deinstallieren. Die Akte bleibt in
   `%APPDATA%\CORTEX`, bis du den Ordner löschst.
