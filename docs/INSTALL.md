# Installing CORTEX / CORTEX installieren

(Deutsch weiter unten.)

## English

> **This is the unsigned test build.** It is not signed with a developer certificate and not
> notarised by Apple. It works fully, but it protects less than the signed build will. Read
> "What the unsigned test build protects less" below before you use it with a real record.

1. Open `CORTEX_<version>_aarch64.dmg` (double-click). CORTEX needs an Apple silicon Mac (M1 or
   newer) with macOS 13 Ventura or later.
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
  down), and the onboarding: sources, AI mode, Start. The AI modes are **Built-in AI (offline)**,
  which runs on this Mac, and **No AI**. *Use my AI subscription* is shown as **Later**: this
  version has no place for an AI account's key yet.
- Your password does one more thing: it tells CORTEX that this copy of the app is yours. The
  window gets access to your record only after that. After an update or a reinstall, CORTEX asks
  for the password once more for the same reason, and you find a note about it in the Inbox.

### What the unsigned test build protects less

In the signed build, macOS itself checks that the program asking for your record is the real
CORTEX from its developer. The unsigned test build cannot ask macOS that. Instead:

- The first time you type your password into the window, CORTEX pins this copy of the app (its
  exact code) and a key the app keeps in your login keychain. Only that copy, with that key, opens
  your record. An AI agent or a script on your Mac cannot use the window's access, and a changed
  copy of the app is not let in without your password.
- **Weaker than signed:** a program that is already running on your Mac **before** you first
  open CORTEX could set up a brand-new record first. You would notice: CORTEX would then refuse
  the password you chose. Delete the folder `~/Library/Application Support/CORTEX` and start again.
- **Weaker than signed:** Touch ID confirmations are checked by the app's own code, not by the
  Mac's Secure Enclave.
- **Weaker than signed:** your password is the key to trusting a new copy. Type it only into the
  CORTEX window you opened yourself.
- The app talks only to the background service it came with: the service's exact code is built
  into the app, and the app checks it before it sends anything. In the signed build, Apple's
  certificate names the service instead. On top of that the service proves itself with a key of
  its own, which only the service can read (your login keychain shows it as **CORTEX service
  key**). At your first sign-in the app remembers that key, and from then on everything it sends
  is sealed to it — your password included. A program that gets around the code check
  (`docs/SECURITY.md`, item 10, says how) gets nothing it can read.
- **Weaker than signed:** a new copy of the app (every new `.dmg`) meets the service's key for the
  first time at your first sign-in and trusts it then. Sign in right after you installed it.
- If the window stays at "Connecting to the CORTEX service…" after you reset your keychain (or if
  something removed the service's key), the app no longer knows its service's key and tells it
  nothing. Open Keychain Access, delete the item **CORTEX app key**, quit and reopen CORTEX, and
  sign in with your password.
- The built-in AI's helper program is trusted because the same password step pinned it together
  with the app.
- No updates: this build has no update address. A new test build comes as a new `.dmg`.

### The Chrome extension

The disk image has a folder **Chrome extension**. It saves the page you see and keeps your chats
on claude.ai as you write them. It talks only to CORTEX on this Mac (`127.0.0.1`).

1. Copy the folder **Chrome extension** from the disk image to your Documents (the disk image goes
   away when you eject it).
2. In Chrome, open `chrome://extensions` and turn on **Developer mode** (top right).
3. Click **Load unpacked** and choose the folder **CORTEX-Chrome-extension** inside the copied one.
4. Chrome says the extension can *read and change your data on claude.ai*: it reads your claude.ai
   chats as you write them and sends them to CORTEX on this Mac only. ChatGPT and Gemini are read
   only after you click **Allow** in the extension.
5. In CORTEX: **Settings → Sources → Chrome extension → Show a pairing code**. Click the
   extension's icon in Chrome and type the code and the port shown there (valid for 2 minutes).

### Check the installation

```sh
cortex doctor          # one line per check: OK, WARN, FAIL, SKIP
cortex doctor --fix    # repairs the command link, the Spotlight marker, folder rights
```

### Remove

Quit CORTEX (menu-bar item → Quit CORTEX), then `cortex service uninstall` and move CORTEX to the
Trash. Your record stays in `~/Library/Application Support/CORTEX` until you delete that folder
yourself (make an export or a backup first: `cortex export --format zip`, `cortex backup --to …`).

### Updates

CORTEX asks for updates only while **Check for updates** is on (**Settings → About**; the line
"Check for updates" in Settings → What can leave this Mac shows its state). It is off by default,
and builds that are not signed and notarised — like this test build — have no updater at all. An
update is installed only when its signature matches the key built into CORTEX.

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

> **Dies ist der unsignierte Test-Build.** Er ist nicht mit einem Entwickler-Zertifikat signiert
> und nicht von Apple notarisiert. Er funktioniert vollständig, schützt aber weniger als der
> signierte Build. Lies „Was der unsignierte Test-Build weniger schützt“ weiter unten, bevor du ihn
> mit einer echten Akte nutzt.

1. `CORTEX_<version>_aarch64.dmg` öffnen (Doppelklick). CORTEX braucht einen Mac mit Apple Silicon
   (M1 oder neuer) und macOS 13 Ventura oder neuer.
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
  und das Onboarding: Quellen, KI-Modus, Start. Die KI-Modi sind **Built-in AI (offline)**, die auf
  diesem Mac läuft, und **No AI**. *Use my AI subscription* steht als **Later** da: diese Version hat
  noch keinen Platz für den Schlüssel eines KI-Kontos.
- Dein Passwort sagt CORTEX zusätzlich, dass diese Kopie der App deine ist. Erst danach darf das
  Fenster auf deine Akte zugreifen. Nach einem Update oder einer Neuinstallation fragt CORTEX aus
  demselben Grund noch einmal nach dem Passwort; in der Inbox steht dazu ein Hinweis.

### Was der unsignierte Test-Build weniger schützt

Im signierten Build prüft macOS selbst, dass das Programm, das nach deiner Akte fragt, das echte
CORTEX seines Entwicklers ist. Der unsignierte Test-Build kann macOS das nicht fragen. Stattdessen:

- Beim ersten Passwort im Fenster merkt sich CORTEX genau diese Kopie der App (ihren Code) und einen
  Schlüssel, den die App in deinem Anmelde-Schlüsselbund hält. Nur diese Kopie mit diesem Schlüssel
  öffnet deine Akte. Ein KI-Agent oder ein Skript auf deinem Mac kann den Zugang des Fensters nicht
  nutzen, und eine veränderte Kopie kommt ohne dein Passwort nicht hinein.
- **Schwächer als signiert:** Ein Programm, das schon **vor** deinem ersten Öffnen von CORTEX auf
  dem Mac läuft, könnte eine ganz neue Akte zuerst einrichten. Du würdest es merken: CORTEX würde
  dann dein gewähltes Passwort ablehnen. Lösche den Ordner `~/Library/Application Support/CORTEX`
  und beginne neu.
- **Schwächer als signiert:** Touch-ID-Bestätigungen prüft der Code der App, nicht die Secure
  Enclave des Macs.
- **Schwächer als signiert:** Dein Passwort ist der Schlüssel, um einer neuen Kopie zu vertrauen.
  Tippe es nur in das CORTEX-Fenster, das du selbst geöffnet hast.
- Die App spricht nur mit dem Hintergrunddienst, mit dem sie gekommen ist: der genaue Code des
  Dienstes ist in die App eingebaut, und die App prüft ihn, bevor sie etwas sendet. Im signierten
  Build nennt Apples Zertifikat den Dienst. Dazu weist sich der Dienst mit einem eigenen Schlüssel
  aus, den nur der Dienst lesen kann (dein Anmelde-Schlüsselbund zeigt ihn als **CORTEX service
  key**). Bei deiner ersten Anmeldung merkt sich die App diesen Schlüssel, und von da an ist alles,
  was sie sendet, an ihn versiegelt — auch dein Passwort. Ein Programm, das die Prüfung des Codes
  umgeht (`docs/SECURITY.md`, Punkt 10, sagt wie), bekommt nichts, das es lesen kann.
- **Schwächer als signiert:** Eine neue Kopie der App (jede neue `.dmg`) lernt den Schlüssel des
  Dienstes bei deiner ersten Anmeldung kennen und vertraut ihm dann. Melde dich gleich nach der
  Installation an.
- Bleibt das Fenster nach dem Zurücksetzen deines Schlüsselbunds (oder wenn etwas den Schlüssel
  des Dienstes entfernt hat) bei „Connecting to the CORTEX service…“ stehen, kennt die App den
  Schlüssel ihres Dienstes nicht mehr und sagt ihm nichts. Öffne die Schlüsselbundverwaltung,
  lösche den Eintrag **CORTEX app key**, beende CORTEX, öffne es neu und melde dich mit deinem
  Passwort an.
- Das Hilfsprogramm der eingebauten KI gilt als vertrauenswürdig, weil derselbe Passwort-Schritt es
  zusammen mit der App festgehalten hat.
- Keine Updates: dieser Build hat keine Update-Adresse. Ein neuer Test-Build kommt als neue `.dmg`.

### Die Chrome-Erweiterung

Auf dem Disk-Image liegt der Ordner **Chrome extension**. Er sichert die Seite, die du siehst, und
nimmt deine Chats auf claude.ai beim Schreiben auf. Er spricht nur mit CORTEX auf diesem Mac
(`127.0.0.1`).

1. Den Ordner **Chrome extension** vom Disk-Image in „Dokumente“ kopieren (das Disk-Image ist nach
   dem Auswerfen weg).
2. In Chrome `chrome://extensions` öffnen und oben rechts den **Entwicklermodus** einschalten.
3. **Entpackte Erweiterung laden** klicken und darin den Ordner **CORTEX-Chrome-extension** wählen.
4. Chrome meldet, die Erweiterung könne *deine Daten auf claude.ai lesen und ändern*: Sie liest
   deine claude.ai-Chats beim Schreiben und schickt sie nur an CORTEX auf diesem Mac. ChatGPT und
   Gemini liest sie erst, wenn du in der Erweiterung **Allow** klickst.
5. In CORTEX: **Settings → Sources → Chrome extension → Show a pairing code**. In Chrome auf das
   Symbol der Erweiterung klicken und Code und Port von dort eintippen (2 Minuten gültig).

### Installation prüfen

```sh
cortex doctor          # eine Zeile pro Prüfung: OK, WARN, FAIL, SKIP
cortex doctor --fix    # repariert Befehls-Link, Spotlight-Marker, Ordnerrechte
```

### Entfernen

CORTEX beenden (Menüleiste → Quit CORTEX), dann `cortex service uninstall` und CORTEX in den
Papierkorb legen. Die Akte bleibt in `~/Library/Application Support/CORTEX`, bis du den Ordner
selbst löschst (vorher exportieren oder sichern: `cortex export --format zip`, `cortex backup --to …`).

### Updates

CORTEX fragt nur nach Updates, solange **Check for updates** an ist (**Settings → About**; die Zeile
„Check for updates“ unter Settings → What can leave this Mac zeigt den Stand). Ab Werk ist es aus,
und Builds ohne Signatur und Notarisierung – wie dieser Test-Build – haben gar keinen Updater. Ein
Update wird nur installiert, wenn seine Signatur zum eingebauten Schlüssel passt.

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
