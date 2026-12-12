# 16 – Alles drehbar, Anatomie hyperrealistisch

> Nachtrag mit zwei verbindlichen Anforderungen: **(1)** Jede Grafik in CORTEX lässt sich frei drehen und von allen Seiten anschauen. **(2)** Alles, was ein Gehirn oder Nervensystem darstellt, sieht **hyperrealistisch** aus – anatomisch korrekt, mit echter Tiefe, Licht und Material – nicht wie eine stilisierte Punktwolke. Ergänzt und präzisiert `09_visualisierung_animation.md` (bei Widerspruch gilt diese Datei für Drehen und Anatomie). Gehört in Phase 2 (Kamera, Anatomie-Grundlage) und Phase 5/6 (Feinschliff, alle Ansichten drehbar).

## Teil 1 – Alles ist drehbar

### 1.1 Regel

- **Jede** Visualisierung hat eine 3D-Kamera, auch die, die standardmässig flach aussehen (Columns, Calendar, Chord, Clock, Waves, Table builder, Pulse-Kacheln mit Grafik, Constellation, Code Swarm, Mind Map). Flache Ansichten liegen als Ebene im Raum und lassen sich kippen und drehen; dabei bekommen sie Tiefe (Säulen werden zu Quadern aus Partikeln, Linien zu Bändern, Kreise zu Ringen mit Dicke).
- Startansicht bleibt jeweils die „lesbare“ Frontalansicht; Taste `0` oder Doppelklick auf leere Fläche springt mit Federbewegung dorthin zurück.

### 1.2 Bedienung

| Eingabe | Wirkung |
|---|---|
| Ziehen mit Maus / ein Finger auf dem Trackpad (mit Klick) | Orbit um das Zentrum (Yaw/Pitch) |
| Zwei-Finger-Wischen auf dem Trackpad | Orbit (ohne Klick) |
| Pinch / Mausrad | Zoom auf den Punkt unter dem Cursor (nicht auf die Mitte) |
| Zwei-Finger-Drehen (Rotate-Geste) | Rollen um die Blickachse |
| `⇧` + Ziehen / Drei-Finger | Verschieben (Pan) |
| Leertaste halten + Maus | Orbit (bereits in der Kurzfassung) |
| `←` `→` `↑` `↓` | Orbit in 15°-Schritten; mit `⇧` 90° |
| `F` | auf Auswahl fokussieren (Kamera fliegt hin, 700 ms) |
| `T` | Turning an/aus (langsame Eigendrehung, Speed im VIEW-Drawer) |
| `1`–`6` mit `⌥` | feste Blickwinkel: vorne, hinten, links, rechts, oben, unten (anatomisch: anterior, posterior, lateral L/R, superior, inferior) |
| Doppelklick auf Objekt | Fokus + leichtes Heranzoomen |

- **Trägheit:** Nach dem Loslassen dreht die Kamera mit Schwung weiter und bremst weich (Dämpfung so, dass nach ~1,2 s Stillstand); bei Motion Calm halbe Trägheit, bei Off keine.
- **Grenzen:** Pitch auf ±89° begrenzt (kein Überschlag, ausser im Rollen-Modus); Zoom-Grenzen pro Ansicht so, dass man nie „im Nichts“ landet; Kamera kollidiert nicht mit dem Objekt (Mindestabstand zur Hüllkugel).
- **Orientierungs-Würfel:** klein unten rechts im Canvas (eckig, Haarlinien, Achsenbeschriftung), klickbare Seiten für feste Blickwinkel; bei Anatomie mit den Begriffen A/P/L/R/S/I.
- **Labels** drehen nicht mit, sondern bleiben lesbar zur Kamera ausgerichtet und weichen sich gegenseitig aus; verdeckte Labels werden ausgeblendet (Tiefentest gegen Partikeldichte).
- **Performance:** Drehen darf nie ruckeln: während der Bewegung darf der Qualitätsregler Post-Effekte senken, nie die Bildrate.
- **Barrierefreiheit:** alle Drehungen auch per Tastatur; VoiceOver sagt den aktuellen Blickwinkel an.

## Teil 2 – Hyperrealistische Anatomie

### 2.1 Zielbild

Beim ersten Blick soll man denken: „Das ist ein echtes menschliches Gehirn mit Nervensystem – aber es besteht aus meinen Gedanken.“ Massstab sind hochwertige medizinische 3D-Visualisierungen und wissenschaftliche Illustrationen, nicht Spielgrafik.

Pflichtmerkmale:
- **Anatomisch korrekte Form:** zwei Hemisphären mit echter **Gyri/Sulci-Faltung** (Windungen und Furchen), Längsspalte, Frontal-, Parietal-, Temporal-, Okzipitallappen, Kleinhirn mit feinen Folien, Hirnstamm (Mittelhirn, Pons, Medulla), Rückenmark mit Halsanschwellung und Lendenanschwellung, Cauda equina.
- **Nervensystem:** 31 Spinalnervenpaare, die in der richtigen Höhe austreten, Plexus (Arm-, Lenden-, Kreuzbeinplexus), grosse periphere Nerven (u. a. Nervus medianus, ulnaris, radialis, ischiadicus, femoralis) bis in Hände und Füsse, sich realistisch verzweigend und verjüngend; optional die 12 Hirnnerven.
- **Innere Struktur sichtbar**, wenn man hineinzoomt oder die Transparenz erhöht: Faserbahnen der weissen Substanz (Corpus callosum, Projektionsbahnen), tiefe Kerne angedeutet.

### 2.2 Quelle der Geometrie (Lizenzen beim Bau prüfen)

- Keine Fantasie-Formen. Grundlage ist ein **frei lizenzierter anatomischer Atlas**, z. B.:
  - **Z-Anatomy** (Blender-basierter Open-Source-Atlas, Lizenz CC BY-SA 4.0 – beim Bau prüfen) für Gehirn, Rückenmark und periphere Nerven,
  - **BodyParts3D** (Lizenz CC BY-SA – beim Bau prüfen) als Alternative,
  - ein frei nutzbares Gehirn-Template aus der Bildgebung (z. B. MNI-Vorlagen, Lizenz prüfen) für die Rindenoberfläche.
- Namensnennung gemäss Lizenz im About-Bildschirm und in der README; Share-Alike-Pflichten für die abgeleiteten Modelldateien einhalten (Modelle getrennt vom App-Code im Ordner `assets/anatomy/` mit eigener LICENSE-Datei).
- **Aufbereitung in Blender** (Skript im Repo, reproduzierbar, headless lauffähig): Atlas-Teile importieren → bereinigen, vereinfachen in 3 LOD-Stufen → Rindenoberfläche mit Krümmungs- und Tiefenkarte (Sulcus-Tiefe) backen → Nervenbahnen als Kurven (Mittellinien + Radius) exportieren → alles als komprimiertes glTF (Meshopt/Draco) plus eigene Binärdatei für Kurven.

### 2.3 Darstellung: zwei Ebenen, stufenlos mischbar

**Ebene A – „Tissue“ (Gewebe):** echtes Material auf dem Mesh.
- Physikalisch basiertes Shading mit **Subsurface Scattering** (Haut-ähnliche Lichtstreuung, Rot-Anteil tiefer), leicht feuchter Glanz (geringe Rauheit mit Clearcoat), feine Normal-Details der Windungen, Ambient Occlusion in den Furchen.
- Farben anatomisch plausibel (graue Substanz rosa-grau, weisse Substanz cremig, Nerven gelblich-weiss mit leichtem Perlglanz), aber an das gewählte Theme gekoppelt: im Theme Original dunkel und kontrastreich ausgeleuchtet wie ein Museumsexponat (Studio-Licht, Rim-Light, schwarzer Hintergrund).
- Umgebungslicht über eine dezente HDRI-Umgebung (frei lizenziert, z. B. Poly Haven CC0), dazu Key-/Rim-Licht; weiche Schatten.

**Ebene B – „Mind“ (Gedanken):** die Daten als Partikel **auf und in** der echten Anatomie.
- Notes sitzen als Punkte auf der Rindenoberfläche, verteilt per Poisson-Sampling **entlang der Windungen** (Dichte folgt der Oberfläche, nicht einer Kugel), gruppiert nach Region: jeder Ordner/Space bekommt eine anatomische Region (Lappen, Gyrus), stabil zugeordnet.
- Originale (rohe Nachrichten/Dateien) fliessen als Partikel-Ströme **entlang der echten Nervenbahnen** und Faserbahnen (Streamlines), Richtung = Zeit; aktive Bereiche leuchten.
- **Neuronales Feuern** (aus `09`): Lichtpulse laufen entlang der tatsächlichen Bahnen statt geraden Linien; bei Recall leuchten die Bahnen zwischen den betroffenen Regionen auf.

**Mischung:** Schieberegler im VIEW-Drawer unter DRAWN: `Tissue ↔ Mind` (0 = nur Gewebe, 1 = nur Partikel, Standard 0,65 = durchscheinendes Gewebe mit leuchtenden Gedanken darin). Zusätzlich `Brain outline` (aus der dritten Referenz) steuert die Deckkraft der Gewebe-Hülle.

### 2.4 Bildqualität

- **Renderer:** WebGPU-Pfad mit physikalisch basiertem Licht, SSS als Screen-Space-Näherung (z. B. separable SSS), Screen-Space-AO, temporales Antialiasing; WebGL2-Pfad mit vereinfachtem Material (vorgebackene Licht-/AO-Texturen), muss immer noch realistisch wirken.
- **Kamera-Optik:** leichte Tiefenunschärfe beim Fokussieren, natürliche Brennweite (~50–85 mm Äquivalent), dezenter Film-Korn, Farbmanagement mit AgX-ähnlicher Tonwertkurve (keine ausgebrannten Lichter).
- **Detail beim Zoomen:** LOD-Wechsel ohne sichtbares Springen (Überblendung), beim nahen Heranzoomen erscheinen Feinheiten (Folien des Kleinhirns, Nervenfaszikel als Bündel feiner Fasern, Partikel als einzelne leuchtende Neuronen-Körper mit kurzen Dendriten-Ansätzen).
- **Budgets (M1, 16 GB):** Gewebe-Mesh ≤ 1,5 Mio Dreiecke in LOD0, ≤ 300k in LOD1; Nervenbahnen ≤ 20.000 Kurvensegmente; 200.000 Daten-Partikel; ≥ 60 fps beim Drehen im Standard-Modus, GPU-Speicher ≤ 600 MB gesamt.
- **Fallback:** Erkennt die App zu schwache Hardware, schaltet sie auf LOD1 + vorgebackenes Licht und sagt es einmal ehrlich in der Statuszeile.

### 2.5 Interaktion mit der Anatomie

- Hover über eine Region: Region hebt sich leicht ab (Rim-Light), Label zeigt anatomischen Namen klein und den zugeordneten Ordner gross („Frontal lobe · Business · 4,049 notes“).
- Klick auf Region: Kamera fliegt hin, Region wird halbtransparent, die Notes darin werden einzeln anklickbar.
- **Schnitt-Ebene (Clipping):** im DRAWN-Bereich ein Schieber „Section“, der das Gehirn wie ein MRT-Schnitt aufschneidet (sagittal/koronal/axial wählbar); die Schnittfläche zeigt graue/weisse Substanz und die Partikel im Inneren.
- **Explosionsansicht:** Taste `X` zieht Lappen, Kleinhirn, Hirnstamm und Rückenmark leicht auseinander (Federbewegung), damit man Zusammenhänge sieht.
- Nervensystem: Klick auf einen Nerv zeigt, welche Quelle/Projekt durch ihn „fliesst“ (z. B. „Claude Code · CORTEX · 1,203 records“).

### 2.6 Abgrenzung

- Gesundheitsbezug ausschliessen: Die Anatomie ist Darstellung, keine Diagnose; keine Aussagen über die echte Gesundheit oder Psyche des Menschen (gleiche Regel wie Selbsterkenntnis).
- Andere Formen (Clusters, Columns usw.) bleiben grafisch-abstrakt im CORTEX-Look; „hyperrealistisch“ gilt für alles, was ausdrücklich Gehirn oder Nervensystem darstellt (Anatomy, Pulse-Szenen mit Neuron-Look, Lern-Vergessenskarte im Gehirn).

## Schema-Ergänzungen

```sql
CREATE TABLE anatomy_regions (
  region_id TEXT PRIMARY KEY,          -- z. B. 'frontal_lobe_l', 'cerebellum', 'n_medianus_r'
  kind TEXT NOT NULL CHECK (kind IN ('cortex_region','deep_structure','spinal_segment','nerve','tract')),
  display_name TEXT NOT NULL,
  mesh_ref TEXT NOT NULL               -- Verweis in assets/anatomy
);
CREATE TABLE anatomy_assignment (
  group_kind TEXT NOT NULL CHECK (group_kind IN ('space','folder','project','source')),
  group_id TEXT NOT NULL,
  region_id TEXT NOT NULL REFERENCES anatomy_regions(region_id),
  pinned INTEGER NOT NULL DEFAULT 0,   -- vom Menschen festgelegt
  PRIMARY KEY (group_kind, group_id)
);
CREATE TABLE camera_bookmarks (
  id TEXT PRIMARY KEY, view TEXT NOT NULL, name TEXT NOT NULL,
  camera_json TEXT NOT NULL, created_at TEXT NOT NULL
);
```

## Tests & Abnahme

1. Jede Ansicht aus `09` und 12–15 lässt sich per Maus, Trackpad und Tastatur drehen; `0` setzt auf Startansicht zurück.
2. Zoom zielt auf den Punkt unter dem Cursor (Abweichung < 2 px nach Zoom).
3. Trägheit: nach Loslassen kommt die Kamera in 1,0–1,5 s zum Stillstand; Motion Off: sofortiger Stillstand.
4. Pitch-Grenze ±89° wird nie überschritten; Kamera dringt nie in die Hüllkugel ein.
5. Orientierungs-Würfel: Klick auf „L“ zeigt die linke Seitenansicht innerhalb 700 ms.
6. Labels bleiben lesbar (nicht gespiegelt) aus jedem Winkel; verdeckte Labels ausgeblendet.
7. Drehen bei 200.000 Partikeln + Gewebe-Mesh: ≥ 60 fps auf M1 im WebGPU-Pfad, ≥ 45 fps im WebGL2-Pfad.
8. Anatomie-Mesh stammt aus dem lizenzierten Atlas; About-Bildschirm nennt Quelle und Lizenz; `assets/anatomy/LICENSE` vorhanden.
9. Blender-Aufbereitungsskript läuft headless reproduzierbar (gleicher Hash der Ausgabedateien bei gleicher Eingabe).
10. Gyri/Sulci sichtbar: Krümmungskarte zeigt Furchen; Kritiker-Vergleich mit medizinischer Referenzabbildung ≥ 8/10 Realismus.
11. 31 Spinalnervenpaare treten an den richtigen Segmenten aus (Stichprobe C5–T1 im Armplexus).
12. Notes liegen auf der Rindenoberfläche (Abstand zur Oberfläche ≤ 1 % der Gehirnbreite), nicht in einer Kugel.
13. Jeder Space hat genau eine Region; Zuordnung bleibt über Neustarts stabil; manuelle Zuordnung (`pinned`) wird respektiert.
14. Partikel-Ströme folgen den Nervenbahn-Kurven (Abweichung ≤ Radius der Bahn).
15. Recall-Feuern läuft entlang der Bahnen zwischen den betroffenen Regionen.
16. `Tissue ↔ Mind` = 0 zeigt nur Gewebe, = 1 nur Partikel, Zwischenwerte stufenlos.
17. Schnitt-Ebene sagittal/koronal/axial zeigt Schnittfläche mit grauer/weisser Substanz und Innen-Partikeln.
18. Explosionsansicht `X` und zurück mit Feder, ohne Überlappung.
19. LOD-Wechsel beim Zoomen ohne sichtbares Springen (Überblendung messbar ≥ 150 ms).
20. Schwache Hardware: automatischer Fallback + einmalige Meldung.
21. Hover über Region zeigt anatomischen Namen und Ordner mit Anzahl.
22. Kamera-Lesezeichen speichern und wiederherstellen exakt (Position, Ziel, Zoom).
23. Keine Gesundheitsaussagen in Labels oder Klartext-Antworten.
24. Blinder Kritiker-Test: 5 Personen sehen einen Standbild-Ausschnitt; ≥ 4 halten ihn für eine realistische 3D-Anatomie-Darstellung.
