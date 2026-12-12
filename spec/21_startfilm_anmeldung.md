# 21 – Startfilm und Anmeldung

> Nachtrag, Wunsch des Menschen (2026-12-03): **Beim Start von CORTEX zeichnen Code-Linien ein Gehirn. Das Gehirn wird lebendig, aus seinen Gedanken formt sich ein Anmeldefenster mit der Wortmarke „cortex“ wie auf der Website. Man meldet sich mit Benutzername und Passwort oder mit Touch ID an. Danach schreibt sich „Welcome, {Name}“ in Code über den Bildschirm, und erst dann startet die App.**
> Dieser Nachtrag baut auf der Touch-ID-Sperre aus `06` (Abschnitt „Touch-ID-Sperre“, Schlüssel, Passwort-Wrapping), dem Sperrbildschirm `08` §5.38, der Boot-Signatur `09` §9.1 und den RAM-Budgets `20` auf. Wo er etwas anderes sagt, gilt er vor diesen Stellen. Spec 20 (wenig RAM) bleibt über allem.

## 0. Grundsätze

1. **Kein Konto, kein Server.** Benutzername und Passwort existieren nur auf diesem Mac. Die Anmeldung ist die Entsperrung der eigenen Akte (Spec 06), kein Login bei einem Dienst. Die Website verspricht „No cortex account“, und das bleibt wahr. Im Anmeldefenster steht deshalb klein: „Stays on this Mac.“
2. **Vor der Anmeldung ist nichts aus der Akte sichtbar.** Das Gehirn im Startfilm ist die mitgelieferte Atlas-Vorlage (gleiche Form wie Phase 2), nicht die Daten des Menschen: keine Zahlen, keine Namen, keine Titel, keine Farben oder Dichten aus echten Records. Erst nach erfolgreicher Anmeldung werden die echten Daten geladen und die Partikel morphen hinein.
3. **Das Gehirn besteht nur aus Knoten** (Regel D-031). Die Code-Linien sind Zeichen, die das Gehirn *zeichnen*. Am Ende lösen sie sich in Knoten auf. Es bleibt kein sichtbares Netz und keine Fläche.
4. **Echter Code.** Die Linien sind echte Zeilen aus dem eigenen Quellcode von CORTEX (Rust und TypeScript). Sie werden beim Build ausgewählt (§3), es gibt keinen Fake-Code und keinen Lorem-Ipsum-Code.
5. **Ein Grafik-Kontext, keine Videodatei.** Alles läuft im einzigen WebGL2/WebGPU-Kontext der App (Spec 20 §3.3) und wird live gerendert. Es gibt kein vorgerendertes Video.
6. **Überspringbar, aber nie die Anmeldung.** Ein Klick oder eine Taste springt im Film sofort zum Anmeldefenster. Die Anmeldung selbst lässt sich nicht überspringen, solange `security.login_at_start` an ist.

## 1. Wann der Film läuft

| Situation | Was passiert |
|---|---|
| **Kaltstart** der App (Programmstart, nach Neustart/Abmelden des Macs) | ganzer Film: Akt A → B → C → Anmeldung → D → E |
| Fenster wieder öffnen, nachdem es geschlossen war (WebView wurde abgebaut, Spec 20 §3.1) **und die Akte ist noch entsperrt** | kein Film; normaler schneller Wiederaufbau ≤ 400 ms aus `viz_snapshot.bin` |
| Fenster wieder öffnen **und die Akte ist gesperrt** (Leerlauf, Bildschirmsperre, Ruhezustand, `⌘⇧L`) | Kurzfassung: Vorlage-Gehirn steht sofort gedimmt da, Gedanken verdichten sich in 300 ms zum Anmeldefenster; nach Erfolg Akt D (Welcome) und E |
| Sperre bei offenem Fenster | UI-Zustand und GPU-Puffer werden geleert (Spec 06), die Partikel fliegen in die Vorlage-Form zurück (600 ms), dann erscheint das Anmeldefenster wie in Akt C |
| Erster Start überhaupt (noch kein Profil) | ganzer Film, aber Akt C zeigt „Create your cortex“ (§5); nach Akt D folgt das Onboarding aus `08` §5.34 |

Einstellung `start.film`: `full` (Standard) · `short` (A und B zusammen 1,2 s) · `off` (Vorlage-Gehirn blendet in 200 ms ein, Anmeldefenster sofort). Die Modi Calm/Off aus `09` und die macOS-Einstellung „Bewegung reduzieren“ gelten zusätzlich (§7).

## 2. Ablauf (Full, Zeiten in ms ab Fenster sichtbar)

### Akt A – Code zeichnet das Gehirn · 0–2.600

| t | Geschehen |
|---|---|
| 0 | Schwarz (`--bg`). Shader kompilieren parallel (wie `09` §9.1). In der Mitte steht die Wortmarke „cortex“ klein (13 px, `--text-3`) für 300 ms und erlischt. Von ihr aus starten die ersten Linien. |
| 120–2.400 | **Code-Linien:** etwa 180 Pfade (Start 12, gestaffelt bis 180) laufen von der Mitte aus über die Konturen der Atlas-Vorlage: Grosshirn-Windungen, Mittellinie, Kleinhirn, Hirnstamm. Jeder Pfad ist eine Zeile echter Code in JetBrains Mono, die sich Zeichen für Zeichen entlang der Kurve **schreibt** (Schreibkopf 1,5–3 Zeichen pro Frame, heller Kopf `--text`, Schweif klingt über 40 Zeichen auf `--text-3` ab). Die Zeichen stehen tangential zur Kurve, Grösse 7–11 px je nach Tiefe. |
| 300–2.400 | **Verbunden:** Wo zwei Pfade sich treffen oder ein Pfad endet, entsteht ein Knoten. Er blitzt kurz auf (Helligkeit 2× für 120 ms), und von ihm zweigen neue Pfade ab. So wächst das Gehirn als zusammenhängendes Netz aus einem Punkt, nicht als Sammlung einzelner Striche. |
| 0–2.600 | Kamera: langsame Drehung um die Hochachse (12° gesamt), leichter Push-in (Abstand −6 %). Das Gehirn ist von Anfang an im Raum (3D-Pfade, Spec 16 Kamera), nicht flach. |
| 2.200–2.600 | Die letzten Lücken schliessen sich, die Kontur ist vollständig. |

### Akt B – Das Gehirn lebt · 2.600–4.000

| t | Geschehen |
|---|---|
| 2.600–3.200 | **Code wird zu Knoten:** jedes Zeichen zerfällt in einen Partikel, der auf den nächsten Knoten der Vorlage gezogen wird (Feder `morph`). Die Schrift verschwindet von aussen nach innen; übrig bleibt das Gehirn aus Knoten in der vollen Standard-Partikelzahl der Vorlage. |
| 3.000 | Herzschlag: zwei Pulse „lub-dub“ (wie `09` §9.1, Skalierung 1 → 1,04 → 1, Glow-Impuls). |
| 3.000–4.000 | **Gedanken:** Lichtimpulse laufen entlang der Faserbahnen (Signale wie in Phase 2), einzelne Knoten funkeln, die Drehung läuft weiter. Das Gehirn „denkt“. |

### Akt C – Aus Gedanken wird das Anmeldefenster · 4.000–5.000

| t | Geschehen |
|---|---|
| 4.000–4.500 | Aus dem Gehirn lösen sich etwa 3.000 Funken (Partikel im fx-Bereich, wie `09` §9.2) und fliegen auf einem Curl-Feld nach vorne zur Bildmitte. Das Gehirn dimmt auf 35 % und rückt 8 % nach oben. Es atmet und denkt im Hintergrund weiter. |
| 4.300–4.800 | Die Funken verdichten sich zum Umriss des Anmeldefensters: zuerst die 1-px-Rahmenlinie (zeichnet sich wie mit dem Stift, `09` §9.15), dann die Feld-Linien. |
| 4.500–4.900 | Über dem Fenster schreibt sich die **Wortmarke** per Text-Scramble (§4). |
| 4.800–5.000 | Die Funken erlöschen. An ihrer Stelle steht das echte HTML-Fenster (Überblendung 150 ms, pixelgenau an derselben Stelle). Der Fokus liegt im Passwortfeld (oder im Benutzernamen, wenn noch keiner gespeichert ist). |
| ab 5.000 | Ist Touch ID eingerichtet und `security.touch_id_auto_prompt` an, startet die Touch-ID-Abfrage automatisch einmal. |

### Anmeldung

Siehe §5. Während das Fenster steht, läuft das gedimmte Gehirn als Idle weiter (Calm-Stärke, damit die Bewegung nicht vom Tippen ablenkt).

### Akt D – „Welcome, {Name}“ in Code · nach Erfolg, 0–1.800

| t | Geschehen |
|---|---|
| 0–350 | Das Anmeldefenster zerfällt wieder in Funken, die zurück ins Gehirn fliegen. Das Gehirn hellt auf 100 % auf (Erfolgs-Puls, ein Schlag). |
| 200–1.300 | Quer über die Bildschirmmitte **schreibt sich** `Welcome, {display_name}` in JetBrains Mono, gross (`clamp(40px, 6vw, 88px)`), Zeichen für Zeichen von links nach rechts. Jedes Zeichen erscheint zuerst als 3–5 zufällige Code-Zeichen (`{ } ; < > / = _ 0 1 λ`) und rastet dann auf den richtigen Buchstaben ein (Text-Scramble). Ein Block-Cursor `▌` läuft mit und blinkt am Ende zweimal. |
| 200–1.300 | Hinter dem Schriftzug laufen links und rechts je 6 dünne Code-Zeilen (echter Code, `--text-3`, 10 px) horizontal durchs Bild, wie Datenströme. |
| 1.300–1.800 | Der Schriftzug löst sich in Partikel auf, die ins Gehirn fliegen. |

### Akt E – Die App startet · 1.800–3.400 nach Erfolg

Die echten Daten sind während Akt D im Hintergrund geladen worden (Snapshot-Stream, Spec 20). Die Partikel morphen von der Vorlage in die **zuletzt offene Ansicht** mit den echten Daten. Gleichzeitig laufen die Panel-Linien, das Text-Scramble der UI-Texte und die Zähler wie in `09` §9.1 ab 620 ms (ohne das Zerplatzen aus dem Zentrum: die Partikel sind schon da und morphen direkt). Ist der Snapshot noch nicht fertig, steht oben „Living files are loading.“, und die restlichen Partikel fliegen einzeln ein.

**Gesamtdauer Full:** Film bis Anmeldefenster ≤ 5,0 s, Welcome bis bedienbare App ≤ 3,4 s. **Überspringen** (Klick/Taste in A–C): `fast` wie `09` §9.1, das Anmeldefenster steht in ≤ 180 ms. In D/E springt ein Klick in ≤ 180 ms zur fertigen App.

## 3. Die Code-Zeilen

- `scripts/build_codelines.mjs` läuft beim Build und zieht etwa 600 Zeilen aus `crates/**/*.rs` und `ui/src/**/*.ts(x)`. Bevorzugt werden Zeilen, die nach CORTEX aussehen: Funktionssignaturen, `impl`, `match`-Arme, Shader-Zeilen, Typen wie `Record`, `Lesson`, `seal`, `ledger`, `recall`.
- **Filter (Pflicht):** keine Kommentare mit Namen; keine Pfade mit Benutzernamen; keine URLs, E-Mails oder IP-Adressen; keine Zeichenketten, die wie Schlüssel aussehen (Entropie-Test, `sk-`, `ghp_`, Base64 ≥ 24 Zeichen); keine Testdaten. Höchstens 64 Zeichen pro Zeile, führende Leerzeichen entfernt.
- Ergebnis: `ui/src/boot/codelines.txt` (≤ 40 KB, im Bundle). Der Film zieht zufällige Zeilen mit festem Seed pro Start. Im Aufnahme-Modus ist der Seed fest, damit Filme reproduzierbar sind.
- **Niemals** kommen Inhalte aus der Akte des Menschen in den Film, auch nach der Anmeldung nicht.

## 4. Wortmarke und Anmeldefenster

**Wortmarke genau wie auf der Website** (`website/styles.css` `.wordmark`, `website/index.html`): klein geschrieben „cortex“, Inter, „cor“ 700 und „tex“ 400, `letter-spacing: -0.02em`, `--text`. Im Anmeldefenster 44 px, zentriert, 28 px über dem Fenster. Die Sidebar-Wortmarke (`08` §5, Kopfzeile) wird an dieselbe Gewichtung angeglichen, damit App und Website gleich aussehen.

**Fenster** (im Stil von `08`: schwarz, nur 1-px-Linien, kein Schatten, keine Unschärfe), Breite 360 px:

```
                 cortex
┌────────────────────────────────────┐
│  USERNAME                          │
│  mika_________________________     │
│  PASSWORD                          │
│  ••••••••_____________________     │
│                                    │
│  [        Sign in        ]         │   Primary
│  (◎)  Use Touch ID                 │   Ghost, Fingerabdruck-Icon
│                                    │
│  Forgot password?    Stays on this Mac.
└────────────────────────────────────┘
```

- Labels in Versalien `mono-s` `--text-3`, Eingaben als Linie (keine Box), Fokus-Linie `--search-gradient`.
- Passwortfeld `type="password"`, `autocomplete="current-password"`; Benutzername `autocomplete="username"`.
- **Touch ID:** Der Knopf ist nur sichtbar, wenn der Mac Touch ID hat und es für CORTEX eingerichtet ist. Während der Abfrage pulsiert das Fingerabdruck-Icon im Takt der Gehirn-Pulse. macOS zeigt dazu seinen eigenen Touch-ID-Dialog. Der Begründungstext darin lautet: „unlock your cortex“.
- **Fehler:** falsche Daten → „That name and password don't match.“ (gleicher Text bei falschem Namen oder falschem Passwort). Touch ID → „Touch ID didn't match. Try again or use your password.“ (wie `08` §5.38). Bei einem Fehler zittert das Fenster kurz (±6 px, 3 Schwünge, 240 ms), und die Rahmenlinie flackert in `--danger`.
- **Abklingzeit** wie `06`: nach 5 Fehlversuchen exponentiell bis 15 min, Anzeige „Too many tries. Try again in {m:ss}.“ mit rückwärts laufendem Odometer.
- Tastatur: `Tab` Benutzername → Passwort → Sign in → Touch ID → Forgot password; `Enter` meldet an; `Esc` tut nichts. VoiceOver-Labels für alle Elemente; die Film-Ebene ist `aria-hidden`.

## 5. Konten-Logik (lokal)

- **Ein Profil pro macOS-Benutzer.** Die Datei `profile.json` (Modus 600, im Datenordner, unverschlüsselt) enthält nur `username`, `display_name`, `touch_id` (bool) und `created_at`. Sie wird gebraucht, um den Namen vorzubelegen, bevor entsperrt ist. Mehrere Profile auf einem Mac sind ausdrücklich **kein** Ziel dieses Nachtrags.
- **Passwort:** entspricht dem optionalen eigenen Passwort aus `06` (Argon2id t=3, p=4, m=64 MiB, Salt 16 B, XChaCha20-Poly1305-Wrapping des Master-Keys). Es wird nie im Klartext gespeichert oder geloggt, nie in `localStorage` und nie über die Brücke zum Dienst als Klartext-JSON in Logs. Nach dem Ableiten wird der Puffer mit `zeroize` überschrieben. Der Benutzername wird mitgeprüft (Vergleich ohne Gross-/Kleinschreibung, konstante Zeit).
- **Touch ID:** `LAContext` mit `.deviceOwnerAuthenticationWithBiometrics`, `localizedFallbackTitle` = „Use password“ (springt in unser Passwortfeld, nicht zum Mac-Passwort). Im Modus Strict liegt der Master-Key zusätzlich als Schlüsselbund-Eintrag mit `.biometryCurrentSet`; neue Fingerabdrücke machen ihn ungültig, dann ist einmal das Passwort nötig. Gibt es keinen Sensor (Desktop ohne Magic Keyboard mit Touch ID, Laptop zugeklappt), wird der Knopf ausgeblendet.
- **Erster Start („Create your cortex“):** Felder `USERNAME`, `PASSWORD`, `REPEAT PASSWORD` (mindestens 8 Zeichen, Stärkeanzeige als Linie), Schalter „Use Touch ID“ (an, wenn verfügbar). Danach wird der Recovery-Key einmal angezeigt (`06`), mit „I saved it“ bestätigt. Dann folgt Akt D mit dem neuen Namen, danach das Onboarding.
- **Forgot password?:** Im Standard-Modus genügt die Bestätigung als Mac-Besitzer (`.deviceOwnerAuthentication`), danach wird ein neues Passwort gesetzt. Im Modus Strict geht es nur mit dem Recovery-Key. Es gibt keinen anderen Weg und keine Hintertür.
- **Anzeigename:** `display_name` ist anfangs der Benutzername mit grossem Anfangsbuchstaben und ist in Settings → Profile änderbar. Er erscheint in „Welcome, {display_name}“.
- **Anmeldung abschalten:** Settings → Security → „Ask to sign in at start“ (`security.login_at_start`, Standard an; Abschalten nur mit Touch ID oder Passwort). Ist sie aus, läuft der Film A → B → D → E ohne Fenster. Im Modus Strict lässt sie sich nicht abschalten.
- **Hintergrunddienst:** Die Anmeldung entsperrt das Fenster und die Akte nach den Regeln aus `06`. Im Standard-Modus erfasst der Dienst im Hintergrund weiter, auch wenn das Fenster gesperrt ist. Im Strict-Modus schreibt er neue Einträge verschlüsselt in den Spool. Ob KI-Agenten bei Sperre lesen dürfen, regelt weiter `security.agents_read_while_locked`.
- **Entwicklung und Tests:** Debug-Builds kennen ein Cargo-Feature `test-unlock`, das mit einem Test-Passwort aus `fixtures/` entsperrt (für `demo.mjs`, `ramcheck`, Gate). In Release-Builds existiert es nicht. Ein Test prüft, dass das Release-Binary den Code nicht enthält. `.dev-home` und `target/*-home` haben eigene Profile; das echte Profil und der v1-Datensatz werden nie angefasst.

## 6. Technik

- `ui/src/boot/startfilm.ts` als neue Signatur `startfilm` (Kanal `major`, P1) im Director aus `09`. Sie ersetzt beim Kaltstart `boot` (§9.1), das ab Akt E die bekannten Teile wiederverwendet (`LineDraw`, `TextScramble`, `Odometer`, `ShockwaveSystem`).
- **Glyphen:** MSDF-Atlas von JetBrains Mono (nur die benötigten ASCII-Zeichen + `λ ▌`), eine Textur ≤ 512 × 512 RGBA8 (1 MB). Zeichen sind Instanzen im selben Partikelpuffer (Bereich „fx“) mit Attributen Pfad-ID, Bogenlänge und Zeichen-Index. Gezeichnet wird in einem einzigen Draw-Call.
- **Pfade:** Die Konturen werden einmal offline aus der Atlas-Vorlage abgeleitet (`scripts/build_brain_paths.mjs`: Windungs-Kämme, Mittellinie, Kleinhirn-Folien, Hirnstamm) und als `brain_paths.bin` gespeichert (≤ 300 KB, Float16, Catmull-Rom-Kontrollpunkte). Der Shader wertet die Kurven aus; es gibt keine CPU-Schleife pro Zeichen.
- **Vorlage-Gehirn:** dieselbe Atlas-Form wie Phase 2 (D-033), als mmap-bare Datei im Bundle. Keine Record-Daten, bis die Anmeldung erfolgreich war.
- **Anmeldefenster** ist echtes DOM in `--z-lock` (über `--z-boot`). Die Funken-Verdichtung auf dem Canvas endet exakt auf dem Rechteck des DOM-Fensters (`getBoundingClientRect`, Device-Pixel-gerundet).
- **Sound** (Standard aus, `09` §10): `boot`-Puls in Akt B, leise Schreib-Ticks (je 3 ms Rauschen, −42 dB) beim Welcome, `click` bei Erfolg.
- Nach Akt E werden Glyph-Atlas, Pfad-Puffer und Code-Zeilen freigegeben (Spec 20: CPU-Kopien nach Upload weg, GPU-Ressourcen nach Gebrauch weg).

## 7. Calm, Off, Bewegung reduzieren

- **Calm:** Die Code-Linien schreiben sich ohne Schreibkopf-Glow in halber Anzahl (90). Es gibt keine Funken, das Anmeldefenster blendet in 300 ms ein, und Welcome erscheint als Fade mit Scramble.
- **Off** oder macOS „Bewegung reduzieren“: Das Vorlage-Gehirn blendet in 200 ms ein, das Anmeldefenster ist sofort da, „Welcome, {Name}“ steht 800 ms statisch, dann folgt eine Überblendung zur App.

## 8. RAM und Tempo (Spec 20 gilt)

- Neues ramcheck-Szenario `startfilm`: Spitze während des Films **≤ 300 MB** (Volllast-Budget), 10 s nach Akt E im Ruhe-Budget **≤ 220 MB**. Glyph-Atlas und Pfad-Puffer sind dann nachweislich freigegeben.
- 60 fps im Film auf dem M1 8 GB (Full). Kein Frame > 33 ms nach dem Kompilieren der Shader. Gemessen wird mit den Frame-Statistiken aus Phase 2 auf einem ruhigen Rechner.
- Kaltstart bis zum ersten sichtbaren Linien-Pixel ≤ 400 ms. Das Anmeldefenster ist beim Überspringen nach ≤ 180 ms bedienbar.

## 9. Einstellungen und Schema

Settings-Schlüssel (keine neue Tabelle):

- `start.film` (`full|short|off`, Standard `full`)
- `security.login_at_start` (Standard `true`)
- `security.touch_id` (bool)
- `security.touch_id_auto_prompt` (Standard `true`)
- `profile.display_name`

Den Benutzernamen und das Touch-ID-Flag spiegelt `profile.json` (§5). Neue Dateien:

- `scripts/build_codelines.mjs`
- `scripts/build_brain_paths.mjs`
- `ui/src/boot/startfilm.ts`
- `ui/src/boot/codelines.txt`
- `ui/src/boot/brain_paths.bin`
- `ui/src/boot/LoginPanel.tsx`

Die Sperre in `crates/cortex` wird nach `06` umgesetzt, falls sie noch fehlt.

## 10. Abnahmetests

1. **Reihenfolge:** Ein Kaltstart zeigt A → B → C → Anmeldung → D → E. `node scripts/demo.mjs startfilm --record docs/videos/startfilm/full.mp4` nimmt den Film frame-genau mit festem Seed auf, und zwei Läufe sind identisch (SSIM ≥ 0,99).
2. **Echter Code:** Jede gezeigte Zeile stammt aus `codelines.txt`, und jede Zeile dort existiert wörtlich im Quellcode. Ein Scan auf Schlüssel, URLs, E-Mails und Benutzerpfade findet nichts. Die Datei ist ≤ 40 KB.
3. **Nichts aus der Akte vor der Anmeldung:** Mit einer Test-Akte voller eindeutiger Marker-Wörter erscheinen vor der Anmeldung weder Marker noch Zahlen noch Namen auf dem Bildschirm (OCR über alle Frames), und die GPU-Puffer stammen nachweislich nur aus der Vorlage (Quellen-Flag im `VizStore`).
4. **Nur Knoten:** Nach Akt B ist keine Code-Schrift und kein Netz mehr sichtbar, nur Knoten (Frame-Prüfung des Kritikers und Glyph-Instanzzahl = 0).
5. **Wortmarke wie die Website:** Die gerenderte Wortmarke stimmt bei gleicher Grösse mit der Website überein (SSIM ≥ 0,98).
6. **Überspringen:** Klick oder Taste in A–C → Anmeldefenster in ≤ 180 ms. In D/E → fertige App in ≤ 180 ms. Die Anmeldung lässt sich nicht überspringen.
7. **Passwort:** richtig → Welcome. Falsch → gleicher Fehlertext bei falschem Namen oder Passwort. 5 Fehlversuche → Abklingzeit. Das Passwort erscheint in keinem Log, Crash-Bericht, `localStorage` oder IPC-Mitschnitt.
8. **Touch ID:** Erfolg → Welcome. Abbrechen → bleibt am Fenster. Kein Sensor → Knopf versteckt. Neuer Fingerabdruck im Strict-Modus → Passwort einmal nötig.
9. **Erster Start:** Profil anlegen, Recovery-Key einmal gezeigt, Touch ID angeboten, Welcome mit neuem Namen, danach Onboarding.
10. **Forgot password:** Standard-Modus mit Mac-Besitzer-Bestätigung, Strict-Modus nur mit Recovery-Key.
11. **Welcome:** Der Text lautet genau `Welcome, {display_name}`, schreibt sich in Code-Zeichen und rastet ein. Danach öffnet die zuletzt offene Ansicht mit echten Daten.
12. **Wiederöffnen:** Entsperrtes Fenster wieder öffnen spielt keinen Film (≤ 400 ms, Spec 20). Gesperrt gibt es die Kurzfassung.
13. **Calm, Off und Bewegung reduzieren** verhalten sich wie §7.
14. **RAM:** Szenario `startfilm` hält ≤ 300 MB Spitze und ist nach 10 s ≤ 220 MB. Atlas und Pfade sind freigegeben. Das Gate ist grün.
15. **Tempo:** 60 fps auf dem M1 8 GB, kein Frame > 33 ms nach Shader-Kompilierung, erste Linie ≤ 400 ms nach Kaltstart.
16. **Release ohne Hintertür:** Das Release-Binary enthält `test-unlock` nicht.
17. **Kritiker:** Ein blinder Kritiker bewertet den aufgenommenen Film (Full, 16:9 und 9:16). Look und Bewegung müssen je ≥ 8/10 erreichen. Seine Liste der Fehler geht mit in die nächste Runde (Lehre aus Phase 2). Nach 3 Runden ohne Bestehen fragt der Bau-Chat den Menschen.
