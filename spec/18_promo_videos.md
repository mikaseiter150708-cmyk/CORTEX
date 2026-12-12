# 18 – Promo-Videos (letzte Phase)

> Wenn CORTEX vollständig funktioniert, entsteht daraus eine Serie kurzer Promo-Videos im Stil der Referenzen, die der Mensch geschickt hat: TikTok/Reels/Shorts-Edits, in denen die echte App zu sehen ist, geschnitten auf Musik, mit grosser, fetter Kinetic-Typografie. **Alles wird aus der echten App aufgenommen**, nichts nachgebaut oder gefälscht. Gehört in eine neue **Phase 12 – Launch-Filme**, die erst startet, wenn Phase 7 abgenommen ist (bei Bedarf erneut nach Phase 8–11 für neue Funktionen). Aufnahme-Modus und Demo-Akte: `09_visualisierung_animation.md` (§ Demo-Film), `08_design_bildschirme.md`, Kurzfassung §9.3c, §16.

## 1. Grundsätze

- **Echt:** Jede Einstellung ist eine Aufnahme der laufenden App auf der Demo-Akte (fiktive Person, klar als Demo erkennbar), nie ein nachgebautes Mock-up und nie die echte Akte des Menschen.
- **Ehrlich:** Keine Funktion zeigen, die es nicht gibt; keine erfundenen Nutzerzahlen, Preise oder Zitate echter Personen; keine fremden Marken, Logos oder Personen im Bild. Fremde Produktnamen nur als neutrale Vergleichs-Wörter, wenn überhaupt.
- **Eigene Musik:** nur selbst erzeugte oder ordentlich lizenzierte Musik (Lizenz im Projekt abgelegt), keine Ausschnitte bekannter Songs. Taktgenaue Schnitte über erkannte Beats.
- **Nichts wird automatisch veröffentlicht.** Die Videos landen als Dateien im Ordner `promo/out/`; Posten nur nach ausdrücklichem OK des Menschen pro Video und Plattform.

## 2. Pipeline: „Promo Studio“

Ein Werkzeug im Repo (`promo/`), steuerbar per CLI `cortex promo …`, das aus einer Drehbuch-Datei ein fertiges Video macht.

1. **Drehbuch** (`promo/scripts/<name>.yaml`): Format (9:16 1080×1920, 16:9 1920×1080, 1:1 1080×1080), Länge, Musik-Datei, Liste von **Shots** (App-Ansicht + Kamera-/Interaktions-Anweisungen + Dauer in Beats) und **Text-Karten** (Wort/Satz, Zeitpunkt in Beats, Stil).
2. **Beat-Analyse**: Tempo und Beat-Zeitpunkte aus der Musik (z. B. mit `aubio` oder `librosa`), Ergebnis `beats.json`; alle Schnitte und Texte rasten auf Beats ein.
3. **Aufnahme**: Die App startet im **Aufnahme-Modus** (feste Fenstergrösse passend zum Format, Cursor ausgeblendet oder als eigener sauberer Cursor, Demo-Akte geladen, Animationen deterministisch über festen Zufalls-Seed, Zeit über einen steuerbaren Takt statt der Systemuhr). Jeder Shot wird **Bild für Bild** gerendert (nicht in Echtzeit gefilmt), damit bei 60 fps nichts ruckelt. Steuerung der App über die vorhandenen Fenster-Tools (`show_view`, `highlight`, `set_period`, Kamera-Lesezeichen) und `cortex demo <name>`.
4. **Komposition**: Shots + Text-Karten + Übergänge zusammensetzen (z. B. per FFmpeg-Filtergraph oder eigenem Compositor in der App), Farbe einheitlich, Ausgabe H.264 (Reels/TikTok) und ProRes (Archiv).
5. **Prüfung**: automatisch Schwarzbilder, Ruckler (Frame-Duplikate), Textüberlauf in sicheren Zonen der Plattformen (oben ~14 %, unten ~20 % frei lassen für UI der Apps), Lautheit (−14 LUFS), Länge. Danach **Kritiker-Subagent** mit den Referenz-Beschreibungen aus §3: unter 8/10 nachbessern.
6. **Ausgabe**: `promo/out/<name>_<format>.mp4` + Vorschaubild + Text-Vorschlag für Beschreibung und Hashtags (nur Vorschlag).

## 3. Die Video-Stile (aus den Referenzen, mit eigenen Inhalten)

| Nr | Stil | Aufbau | Länge |
|---|---|---|---|
| **A** | **Brain Edit** | App-Fenster mittig auf Schwarz (oder Vollbild), schnelle Ansichtswechsel auf jeden Beat: Anatomy (Gehirn aus Nodes, drehend) → Folders → Clock → Chord → Clusters 3D → Columns → Ribbon → Bubbles. Dazwischen grosse weisse Wörter mitten über dem Bild, je 0,5–1,5 s, z. B. eine Gegenstimme, die widerlegt wird („forgets everything“ → „not anymore.“). | 12–22 s |
| **B** | **Nervous System Reveal** | Langsamer Kamera-Flug: ganzes Nervensystem aus Nodes → Gehirn → Lichtimpulse laufen das Rückenmark hinunter → Gehirn zerfällt in Cluster. Wenig Text, eine Zeile am Ende. | 10–15 s |
| **C** | **Pulse / Dashboard** | Kurze Einleitung mit 2–3 Text-Karten über KI-Nutzung (nur mit belegten Zahlen aus `12_pulse_dashboard.md`, sonst ohne Zahlen), dann das Pulse-Dashboard: Kacheln, grosse Zahlen mit Split-Flap, Hero-Szenen Core → Flow → Beams → Terrain → Burst. | 12–15 s |
| **D** | **Council / Agents** | Pipeline-Spalten füllen sich, Constellation mit laufenden Lichtpunkten, Candidates-Fäden werden ausgedünnt, Hypothesen-Baum wächst, Scoreboard mit Serifen-Headline am Ende. | 15–18 s |
| **E** | **Code Swarm** | Retro-CRT-Einstieg mit Start-Brief → Claude-Code-Sitzung (Terminal-Ausschnitt, Demo-Inhalt) → Code Swarm baut sich live auf → Agent Ops „BUILD AT THE SPEED OF THOUGHT.“ im Theme Blueprint → Session Spectrum. | 12–15 s |
| **F** | **Never Again (Lessons)** | Split-Screen: links Korrektur im Chat, rechts entsteht die Lesson (pinker Blitz im Gehirn); „eine Woche später“: dieselbe Situation, die KI macht es richtig; Text-Karten wie „correct it once.“ / „never again.“ | 12–18 s |
| **G** | **Proof** | Ein Gedanke wird geschrieben → Siegel-Kristallisation → Zeitstempel-Lichtstrahl → `proof.zip` wird auf einem zweiten Rechner geprüft („valid“). | 10–12 s |
| **H** | **All in one** | Schnelle Folge: Notes (Write) → Learn-Karte umdrehen → Notebook mit Audio-Übersicht → Research → Canvas → zurück ins Gehirn. Text: „one app. one record.“ | 12–15 s |

Jeder Stil als eigene Drehbuch-Vorlage; Varianten entstehen durch andere Ansichten, Paletten (Default, Lava, Ocean …), Themes (Original, Blueprint, CRT) und Texte.

## 4. Typografie und Schnitt

- **Kinetic-Typo:** Inter/Grotesk fett, weiss, 7–11 % der Bildhöhe, mittig; hartes Einblenden ohne Fade, Scale-Punch 103 % → 100 % in 120 ms; ein Wort oder kurzer Satz pro Beat; Anführungszeichen für Stimmen.
- **Schnitt:** harte Schnitte auf Beats, Ansichtswechsel als echter Morph der App (nicht als Video-Übergang), gelegentlich ein kurzer Glitch-Frame (Scanline-Rauschen der App, ≤ 4 Frames).
- **Ton:** Musik + feine UI-Sounds aus der App (falls Sound an), Ende mit kurzem Ausklang; Lautheit −14 LUFS.
- **Endkarte:** Wortmarke „cortex“, eine Zeile, Hinweis „join the waitlist“ – nur, wenn es tatsächlich eine Warteliste gibt.
- **Sichere Zonen:** Kein Text in den Bereichen, die von App-Oberflächen der Plattformen verdeckt werden.

## 5. Musik

- Bevorzugt: eigene Tracks (vom Menschen geliefert oder mit einem lizenzierten Musik-Werkzeug erstellt), Lizenzdatei in `promo/music/LICENSES.md`.
- Optional: eine eingebaute, prozedurale Musik-Engine (Web Audio / Rust-Synth) für kurze, düstere Elektronik-Beats mit festem Tempo (z. B. 120–150 BPM), deterministisch aus einem Seed – damit sind Videos ohne Lizenzfragen möglich.
- Nie urheberrechtlich geschützte Songs ohne Lizenz einbauen.

## 6. Serienplan (Beispiel)

- Woche 1: A, B, F (je 9:16 + 16:9).
- Woche 2: C, D, E.
- Woche 3: G, H + zwei Varianten der besten (nach Rückmeldung des Menschen).
- Jede Woche ein Bericht `promo/REPORT.md`: welche Videos fertig sind, Kritiker-Note, offene Punkte. Veröffentlichen entscheidet der Mensch.

## 7. Schnittstellen

- `cortex promo list` – Vorlagen; `cortex promo render <script.yaml> [--format 9x16|16x9|1x1]`; `cortex promo check <video.mp4>`.
- MCP-Tool `promo_render(script, format)` (nur lokal, nur Dateien).

## Tests & Abnahme

1. Jede der 8 Vorlagen (A–H) rendert ohne Fehler in 9:16 und 16:9.
2. Alle Shots stammen aus der laufenden App im Aufnahme-Modus (Log enthält für jeden Shot die App-Befehle).
3. Nur die Demo-Akte ist geladen; Test: die echte Akte ist während der Aufnahme gesperrt.
4. Zwei Renders mit gleichem Seed und gleicher Musik ergeben bildgleiche Videos (Hash der Frames).
5. Jeder Schnitt und jede Text-Karte liegt innerhalb ±1 Frame auf einem Beat.
6. Keine Frame-Duplikate/Ruckler bei 60 fps (automatische Prüfung).
7. Kein Text in den unsicheren Zonen (automatische Prüfung je Plattform-Profil).
8. Lautheit −14 LUFS ±1.
9. Musik hat eine Lizenz in `promo/music/LICENSES.md` oder ist prozedural erzeugt.
10. Keine erfundenen Zahlen: jede Zahl in Text-Karten ist entweder aus der Demo-Akte (gekennzeichnet) oder hat eine Quelle in `12_pulse_dashboard.md`.
11. Keine fremden Logos/Marken im Bild (Stichprobe + Kritiker).
12. Kritiker bewertet jedes Video ≥ 8/10 gegen die Stil-Beschreibung in §3.
13. Nichts wird hochgeladen; `promo/out/` enthält Videos, Vorschaubilder und Text-Vorschläge.
14. `cortex promo check` erkennt ein absichtlich eingefügtes Schwarzbild und einen zu leisen Ton.
